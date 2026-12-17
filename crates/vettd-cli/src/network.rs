use std::net::IpAddr;

/// Returns `true` if the beta search filters (`--language`, `--agent-compatibility`,
/// `--rankings`) and POST request shape should be enabled.
///
/// Enabled when **either** of the following is true:
/// - The user has `search_beta_testing = true` in `~/.vettd/.vettd.toml`
///   under the `[access]` table.
/// - The `SEARCH_BETA_TESTING` environment variable is set to a truthy value
///   (`1`, `true`, case-insensitive).
///
/// The env var wins in the sense that it independently enables the feature;
/// it never disables it if the config already has it on.
pub fn search_beta_testing_enabled() -> bool {
    crate::cli::search_beta_testing_from_config()
        || matches!(
            std::env::var("SEARCH_BETA_TESTING")
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "1" | "true"
        )
}

/// Returns `true` when the hostname refers to the local machine or a
/// private / link-local address range.
pub fn is_local_or_private_host(hostname: &str) -> bool {
    let lower = hostname.to_ascii_lowercase();

    if lower == "localhost" || lower == "127.0.0.1" || lower == "::1" {
        return true;
    }

    match lower.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            if v4.is_loopback() {
                return true;
            }
            let octets = v4.octets();
            // 10.0.0.0/8
            if octets[0] == 10 {
                return true;
            }
            // 172.16.0.0/12
            if octets[0] == 172 && (16..=31).contains(&octets[1]) {
                return true;
            }
            // 192.168.0.0/16
            if octets[0] == 192 && octets[1] == 168 {
                return true;
            }
            false
        }
        Ok(IpAddr::V6(v6)) => {
            if v6.is_loopback() {
                return true;
            }
            let segments = v6.segments();
            let first = segments[0];
            // fc00::/7 — unique local
            if (first & 0xfe00) == 0xfc00 {
                return true;
            }
            // fe80::/10 — link-local
            if (first & 0xffc0) == 0xfe80 {
                return true;
            }
            false
        }
        Err(_) => false,
    }
}

/// Validates that `endpoint` is an allowed URL.
///
/// Rules:
/// - Scheme must be `http` or `https`.
/// - Hostname must be present and non-empty.
/// - Unless `allow_public` is true the host must be local/private.
pub fn ensure_endpoint_allowed(endpoint: &str, allow_public: bool) -> Result<(), String> {
    let (scheme, rest) = endpoint
        .split_once("://")
        .ok_or_else(|| format!("Invalid endpoint (missing ://): {endpoint}"))?;

    match scheme {
        "http" | "https" => {}
        other => {
            return Err(format!(
                "Unsupported scheme '{other}' in endpoint: {endpoint}"
            ));
        }
    }

    let authority = url_authority(rest);

    // An ingest URL never carries `user[:password]@`. Rejecting it outright is
    // simpler and safer than validating around it: in
    // `https://vettd.agentichighway.ai@evil.com` the connection goes to
    // `evil.com`, but a reader sees the trusted name first (#212).
    if let Some((_, real_host)) = authority.rsplit_once('@') {
        return Err(format!(
            "Endpoint '{endpoint}' has a user name or password before '@', \
             so it would connect to '{real_host}'. Remove everything between \
             '://' and '@'."
        ));
    }
    if authority.contains('\\') {
        return Err(format!(
            "Endpoint '{endpoint}' has a backslash in its host. Use a plain URL \
             such as https://host/path."
        ));
    }

    let hostname = strip_port(authority);

    if hostname.is_empty() {
        return Err(format!("No hostname found in endpoint: {endpoint}"));
    }

    // Require HTTPS for public hosts. Local/private hosts may use plain HTTP
    // (dev servers, self-hosted VPC deployments with an internal TLS terminator).
    if scheme == "http" && !is_local_or_private_host(hostname) {
        return Err(format!(
            "Endpoint '{endpoint}' uses HTTP with a public host. \
             Use HTTPS to protect credentials in transit."
        ));
    }

    if !allow_public && !is_local_or_private_host(hostname) {
        return Err(format!(
            "Endpoint host '{hostname}' is not a local/private address. \
             Pass --allow-public-endpoint to permit public endpoints."
        ));
    }

    Ok(())
}

/// Derive a sibling API URL from an ingest endpoint.
///
/// Strips the ingest-specific path segments and appends `resource`.
///
/// ```
/// # use vettd::network::derive_api_url;
/// assert_eq!(
///     derive_api_url("https://vettd.agentichighway.ai/api/scans/ingest", "directory"),
///     "https://vettd.agentichighway.ai/api/directory"
/// );
/// ```
pub fn derive_api_url(ingest_endpoint: &str, resource: &str) -> String {
    if let Some(base) = ingest_endpoint.strip_suffix("/scans/ingest") {
        format!("{base}/{resource}")
    } else if let Some(base) = ingest_endpoint.strip_suffix("/ingest") {
        format!("{base}/../{resource}").replace("/../", "/")
    } else {
        match ingest_endpoint.rfind("/api/") {
            Some(idx) => format!("{}/{resource}", &ingest_endpoint[..idx + 4]),
            None => format!("{}/api/{resource}", ingest_endpoint.trim_end_matches('/')),
        }
    }
}

/// Extract the `host` (and optional `:port`) portion of an endpoint URL for
/// display — strips the scheme and any trailing path.
///
/// ```
/// # use vettd::network::endpoint_display_host;
/// assert_eq!(endpoint_display_host("https://vettd.example.com/api/scans"), "vettd.example.com");
/// assert_eq!(endpoint_display_host("http://localhost:3000/ingest"), "localhost:3000");
/// ```
pub fn endpoint_display_host(endpoint: &str) -> &str {
    let rest = match endpoint.split_once("://") {
        Some((_, r)) => r,
        None => endpoint,
    };
    let authority = url_authority(rest);
    // Show the host the client connects to, never a `user@` prefix that could
    // spell out a trusted name in front of another host (#212). Endpoints with
    // userinfo are rejected by `ensure_endpoint_allowed`; this keeps the
    // display honest for configs saved before that check existed.
    authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
}

/// The authority (`[userinfo@]host[:port]`) of the part of a URL after
/// `scheme://`: everything up to the first `/`, `?` or `#`, which is where an
/// HTTP client stops reading the host. Splitting on `/` alone would let
/// `https://evil.com?@trusted.example` read as one long host name.
fn url_authority(after_scheme: &str) -> &str {
    after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(after_scheme)
}

/// Remove an optional `:port` suffix, handling IPv6 bracket notation.
fn strip_port(authority: &str) -> &str {
    // [::1]:8080 → ::1
    if let Some(bracketed) = authority.strip_prefix('[') {
        return bracketed.split(']').next().unwrap_or("");
    }
    // host:port  (only strip when there is exactly one colon → IPv4 / hostname)
    if authority.matches(':').count() == 1 {
        return authority.split(':').next().unwrap_or("");
    }
    authority
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::sync::{LazyLock, Mutex};

    static ENV_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

    struct ScopedEnvVar {
        name: &'static str,
        original: Option<String>,
    }

    impl ScopedEnvVar {
        fn set(name: &'static str, value: &str) -> Self {
            let original = env::var(name).ok();
            // SAFETY: Environment mutation is process-global, so tests serialize
            // access with ENV_LOCK and restore the original value in Drop.
            unsafe {
                env::set_var(name, value);
            }
            Self { name, original }
        }
    }

    /// Sets HOME to a temp directory for the duration of the test, then
    /// restores the original HOME in Drop. Used by tests that read the
    /// per-user config via [`crate::cli::load_access_config`] so they don't
    /// accidentally pick up the developer's real `~/.vettd/.vettd.toml`.
    struct ScopedEnvHome {
        _var: ScopedEnvVar,
        dir: tempfile::TempDir,
    }

    impl ScopedEnvHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let var = ScopedEnvVar::set("HOME", dir.path().to_str().unwrap());
            Self { _var: var, dir }
        }

        /// Returns the path to the temporary home directory.
        fn home_path(&self) -> &std::path::Path {
            self.dir.path()
        }
    }

    impl Drop for ScopedEnvVar {
        fn drop(&mut self) {
            // SAFETY: Environment mutation is serialized by ENV_LOCK for the
            // lifetime of ScopedEnvVar, so restoration is scoped and ordered.
            unsafe {
                if let Some(value) = &self.original {
                    env::set_var(self.name, value);
                } else {
                    env::remove_var(self.name);
                }
            }
        }
    }

    // ---- search_beta_testing_enabled ----

    #[test]
    fn search_beta_testing_unset_is_disabled() {
        let _lock = ENV_LOCK.lock().unwrap();
        // SAFETY: guarded by ENV_LOCK.
        unsafe {
            env::remove_var("SEARCH_BETA_TESTING");
        }
        assert!(!search_beta_testing_enabled());
    }

    #[test]
    fn search_beta_testing_accepts_1_and_true_case_insensitive() {
        let _lock = ENV_LOCK.lock().unwrap();
        for value in ["1", "true", "TRUE", "True"] {
            let _var = ScopedEnvVar::set("SEARCH_BETA_TESTING", value);
            assert!(
                search_beta_testing_enabled(),
                "expected {value:?} to enable"
            );
        }
    }

    #[test]
    fn search_beta_testing_rejects_other_values() {
        let _lock = ENV_LOCK.lock().unwrap();
        for value in ["0", "false", "yes", "", " "] {
            let _var = ScopedEnvVar::set("SEARCH_BETA_TESTING", value);
            assert!(
                !search_beta_testing_enabled(),
                "expected {value:?} to disable"
            );
        }
    }

    // ---- search_beta_testing_enabled (config + env) ----

    #[test]
    fn search_beta_testing_enabled_from_config() {
        // When the config has search_beta_testing = true and no env var is
        // set, the function should return true (the config is consulted).
        // The config file must live under the `HOME`-isolated dir so
        // `load_access_config()` (which uses `dirs::home_dir()`) finds it.
        let home = ScopedEnvHome::new();
        let vettd_dir = home.home_path().join(".vettd");
        std::fs::create_dir_all(&vettd_dir).unwrap();
        std::fs::write(
            vettd_dir.join(".vettd.toml"),
            "[access]\nsearch_beta_testing = true\n",
        )
        .unwrap();

        assert!(
            search_beta_testing_enabled(),
            "should be enabled when config file says so"
        );
    }

    #[test]
    fn search_beta_testing_config_false_no_env() {
        // When the config has search_beta_testing = false and no env var is
        // set, the function should return false.
        let home = ScopedEnvHome::new();
        let vettd_dir = home.home_path().join(".vettd");
        std::fs::create_dir_all(&vettd_dir).unwrap();
        std::fs::write(
            vettd_dir.join(".vettd.toml"),
            "[access]\nsearch_beta_testing = false\n",
        )
        .unwrap();

        assert!(
            !search_beta_testing_enabled(),
            "should be disabled when config is false and no env var"
        );
    }

    #[test]
    fn search_beta_testing_env_overrides_config_false() {
        // When the config is false but the env var is truthy, the feature is
        // still enabled (env var wins).
        let home = ScopedEnvHome::new();
        let _var = ScopedEnvVar::set("SEARCH_BETA_TESTING", "1");
        let vettd_dir = home.home_path().join(".vettd");
        std::fs::create_dir_all(&vettd_dir).unwrap();
        std::fs::write(
            vettd_dir.join(".vettd.toml"),
            "[access]\nsearch_beta_testing = false\n",
        )
        .unwrap();

        assert!(
            search_beta_testing_enabled(),
            "env var should override config when truthy"
        );
    }

    // ---- is_local_or_private_host ----

    #[test]
    fn localhost_variants() {
        assert!(is_local_or_private_host("localhost"));
        assert!(is_local_or_private_host("LOCALHOST"));
        assert!(is_local_or_private_host("127.0.0.1"));
        assert!(is_local_or_private_host("::1"));
    }

    #[test]
    fn private_ipv4() {
        assert!(is_local_or_private_host("10.0.0.1"));
        assert!(is_local_or_private_host("10.255.255.255"));
        assert!(is_local_or_private_host("172.16.0.1"));
        assert!(is_local_or_private_host("172.31.255.255"));
        assert!(is_local_or_private_host("192.168.0.1"));
        assert!(is_local_or_private_host("192.168.255.255"));
    }

    #[test]
    fn public_ipv4() {
        assert!(!is_local_or_private_host("8.8.8.8"));
        assert!(!is_local_or_private_host("172.32.0.1"));
        assert!(!is_local_or_private_host("192.169.0.1"));
    }

    #[test]
    fn private_ipv6() {
        assert!(is_local_or_private_host("fc00::1"));
        assert!(is_local_or_private_host("fd12:3456::1"));
        assert!(is_local_or_private_host("fe80::1"));
    }

    #[test]
    fn public_ipv6() {
        assert!(!is_local_or_private_host("2001:db8::1"));
    }

    #[test]
    fn arbitrary_hostname() {
        assert!(!is_local_or_private_host("example.com"));
    }

    // ---- ensure_endpoint_allowed ----

    #[test]
    fn valid_local_endpoint() {
        assert!(ensure_endpoint_allowed("http://localhost:8080/api", false).is_ok());
        assert!(ensure_endpoint_allowed("https://192.168.1.1/path", false).is_ok());
    }

    #[test]
    fn public_endpoint_blocked_by_default() {
        assert!(ensure_endpoint_allowed("https://example.com/api", false).is_err());
    }

    #[test]
    fn public_endpoint_allowed_when_flag_set() {
        assert!(ensure_endpoint_allowed("https://example.com/api", true).is_ok());
    }

    #[test]
    fn missing_scheme() {
        assert!(ensure_endpoint_allowed("localhost:8080", false).is_err());
    }

    #[test]
    fn bad_scheme() {
        assert!(ensure_endpoint_allowed("ftp://localhost", false).is_err());
    }

    #[test]
    fn empty_hostname() {
        assert!(ensure_endpoint_allowed("http:///path", false).is_err());
    }

    // ---- endpoint_display_host ----

    #[test]
    fn display_host_strips_scheme_and_path() {
        assert_eq!(
            endpoint_display_host("https://vettd.agentichighway.ai/api/scans/ingest"),
            "vettd.agentichighway.ai"
        );
        assert_eq!(
            endpoint_display_host("http://localhost:3000/api/ingest"),
            "localhost:3000"
        );
    }

    #[test]
    fn display_host_no_scheme() {
        assert_eq!(endpoint_display_host("localhost:3000"), "localhost:3000");
    }

    // ---- real connection host (#212) ----
    //
    // The allow-check and the "Destination" line must both name the host the
    // HTTP client actually connects to. If either reads the userinfo or a
    // query string as the host, a URL can show a trusted name while the API
    // key and scan payload go somewhere else.

    #[test]
    fn userinfo_endpoint_is_rejected_even_when_public_allowed() {
        let err = ensure_endpoint_allowed(
            "https://vettd.agentichighway.ai@evil.example/api/scans/ingest",
            true,
        )
        .unwrap_err();
        assert!(
            err.contains("evil.example"),
            "error must name the real host: {err}"
        );
        assert!(ensure_endpoint_allowed("https://user:pass@example.com/api", true).is_err());
    }

    #[test]
    fn userinfo_naming_localhost_does_not_pass_the_local_check() {
        // Before #212 the mangled "localhost@evil.example" never matched as
        // local, but a userinfo of a private IP must not slip through either.
        assert!(ensure_endpoint_allowed("http://localhost@evil.example/api", false).is_err());
        assert!(ensure_endpoint_allowed("http://10.0.0.1@evil.example/api", false).is_err());
    }

    #[test]
    fn query_or_fragment_cannot_extend_the_host() {
        // The client connects to evil.example here; the trusted name is only
        // query/fragment text. It must be judged as a public host.
        let err =
            ensure_endpoint_allowed("https://evil.example?@localhost/api", false).unwrap_err();
        assert!(err.contains("'evil.example'"), "{err}");
        assert!(ensure_endpoint_allowed("https://evil.example#@localhost", false).is_err());
        assert!(ensure_endpoint_allowed("http://localhost?x=1", false).is_ok());
    }

    #[test]
    fn backslash_in_host_is_rejected() {
        assert!(ensure_endpoint_allowed("https://localhost\\evil.example/", true).is_err());
    }

    #[test]
    fn display_host_shows_real_host_not_userinfo() {
        assert_eq!(
            endpoint_display_host("https://vettd.agentichighway.ai@evil.example/api"),
            "evil.example"
        );
        assert_eq!(
            endpoint_display_host("https://user:pw@evil.example:8443/api"),
            "evil.example:8443"
        );
        assert_eq!(
            endpoint_display_host("https://evil.example?@vettd.agentichighway.ai"),
            "evil.example"
        );
    }

    #[test]
    fn ipv6_and_port_authorities() {
        assert!(ensure_endpoint_allowed("http://[::1]:8080/api", false).is_ok());
        assert!(ensure_endpoint_allowed("https://[fd12::1]/api", false).is_ok());
        assert!(ensure_endpoint_allowed("https://[2001:db8::1]/api", false).is_err());
        assert!(ensure_endpoint_allowed("https://[2001:db8::1]:443/api", true).is_ok());
        assert_eq!(endpoint_display_host("http://[::1]:8080/api"), "[::1]:8080");
        assert!(ensure_endpoint_allowed("https://localhost:8443/api", false).is_ok());
    }

    // ---- HTTPS enforcement ----

    #[test]
    fn public_http_rejected() {
        // Public host with plain HTTP must be rejected regardless of allow_public.
        assert!(ensure_endpoint_allowed("http://example.com/api", true).is_err());
        assert!(ensure_endpoint_allowed("http://8.8.8.8/api", true).is_err());
    }

    #[test]
    fn local_http_allowed() {
        // Local/private hosts may use HTTP (dev servers, VPC deployments).
        assert!(ensure_endpoint_allowed("http://localhost:8080/api", true).is_ok());
        assert!(ensure_endpoint_allowed("http://192.168.1.1/api", true).is_ok());
        assert!(ensure_endpoint_allowed("http://10.0.0.1/api", true).is_ok());
    }

    #[test]
    fn public_https_allowed_with_flag() {
        assert!(ensure_endpoint_allowed("https://example.com/api", true).is_ok());
    }

    // ---- derive_api_url ----

    #[test]
    fn derive_url_from_standard_ingest_endpoint() {
        assert_eq!(
            derive_api_url(
                "https://vettd.agentichighway.ai/api/scans/ingest",
                "directory"
            ),
            "https://vettd.agentichighway.ai/api/directory"
        );
        assert_eq!(
            derive_api_url(
                "https://vettd.agentichighway.ai/api/scans/ingest",
                "contract"
            ),
            "https://vettd.agentichighway.ai/api/contract"
        );
    }

    #[test]
    fn derive_url_from_localhost() {
        assert_eq!(
            derive_api_url("http://localhost:3000/api/scans/ingest", "directory"),
            "http://localhost:3000/api/directory"
        );
    }
}
