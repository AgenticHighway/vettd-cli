//! Masks logins in text copied out of MCP configs before it is submitted.
//!
//! A start command mixes things worth reporting (the package, the script, the
//! ports) with things that must not leave the machine (passwords, tokens).
//! Values with a secret-looking name are masked whatever they hold. A bare
//! argument has no name to go by, so it is kept only when its shape is one we
//! recognise (a package, a path, an address, a number, a common subcommand)
//! and masked otherwise.
//!
//! This is best effort. A password typed as the value of a flag with an
//! ordinary name (`--workspace hunter`) can't be told from a real value.

use std::sync::LazyLock;

pub(crate) const MASK: &str = "REDACTED";

/// Programs that run something else: the next bare word names what they run.
const LAUNCHERS: &[&str] = &[
    "npx",
    "dnx",
    "xcrun",
    "npm",
    "pnpm",
    "pnpx",
    "yarn",
    "bun",
    "bunx",
    "deno",
    "node",
    "nodejs",
    "tsx",
    "ts-node",
    "uv",
    "uvx",
    "pipx",
    "pip",
    "python",
    "python3",
    "py",
    "poetry",
    "conda",
    "docker",
    "podman",
    "sh",
    "bash",
    "zsh",
    "fish",
    "cmd",
    "cmd.exe",
    "powershell",
    "pwsh",
    "wsl",
    "java",
    "ruby",
    "php",
    "go",
    "cargo",
    "dotnet",
    "env",
    "sudo",
    "nix",
    "ssh",
    "make",
    "mise",
];

/// Bare words that say how a server is started, never a login.
const COMMON_WORDS: &[&str] = &[
    "run",
    "exec",
    "tool",
    "dlx",
    "x",
    "start",
    "serve",
    "server",
    "stdio",
    "sse",
    "http",
    "https",
    "streamable-http",
    "websocket",
    "mcp",
    "dev",
    "build",
    "container",
    "compose",
    "up",
    "cli",
    "proxy",
    "connect",
    "launch",
    "bridge",
    "gateway",
    "daemon",
    "install",
    "index",
    "true",
    "false",
    "none",
    "null",
    "on",
    "off",
    "yes",
    "no",
    "localhost",
];

/// Flags that take no value, so what follows them is a bare argument.
const SWITCHES: &[&str] = &[
    "y",
    "yes",
    "q",
    "quiet",
    "s",
    "silent",
    "i",
    "it",
    "ti",
    "t",
    "rm",
    "init",
    "a",
    "l",
    "sse",
    "http",
    "verbose",
    "debug",
    "headless",
    "isolated",
    "force",
    "insecure",
    "watch",
    "readonly",
    "read-only",
    "readwrite",
    "read-write",
    "interactive",
    "tty",
    "privileged",
    "allow-write",
    "allow-all",
    "no-install",
    "prefer-offline",
    "offline",
    "unstable",
    "dry-run",
];

const FILE_EXTENSIONS: &[&str] = &[
    "js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx", "py", "pyz", "rb", "go", "rs", "jar",
    "exe", "cmd", "bat", "ps1", "sh", "json", "jsonc", "yaml", "yml", "toml", "php", "pl", "dll",
    "csproj", "sln", "db", "sqlite", "sqlite3", "env", "txt", "md", "csv", "wasm", "lua", "app",
    "whl", "html", "xml", "conf", "cfg", "ini", "pem", "log",
];

const HOST_ENDINGS: &[&str] = &[
    "com", "org", "net", "io", "ai", "dev", "app", "co", "cloud", "local", "internal", "sh", "me",
];

/// Prefixes that providers put on real keys.
const TOKEN_PREFIXES: &[&str] = &[
    "sk-",
    "sk_",
    "pk_",
    "rk_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xox",
    "xapp-",
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "npm_",
    "pypi-",
    "hf_",
    "SG.",
    "lin_api_",
    "ntn_",
    "secret_",
    "dop_v1_",
    "figd_",
    "tvly-",
    "pplx-",
    "gsk_",
    "r8_",
    "sbp_",
    "shpat_",
    "whsec_",
    "apify_api_",
    "sntrys_",
    "sntryu_",
    "fc-",
    "key-",
];

// ── Names ───────────────────────────────────────────────────────────────────

/// True if a flag, variable or parameter name says its value is a credential.
/// Deliberately broad: hiding a harmless value beats sending a real one.
pub(crate) fn is_secret_name(name: &str) -> bool {
    let bare = name.trim_start_matches('-');
    let lower = bare.to_lowercase();
    const ANYWHERE: &[&str] = &[
        "api_key",
        "apikey",
        "secret",
        "token",
        "password",
        "passwd",
        "passphrase",
        "passcode",
        "pwd",
        "credential",
        "auth",
        "bearer",
        "key",
        "cred",
        "webhook",
        "cookie",
        "mnemonic",
        "seed-phrase",
        "seed_phrase",
        "seedphrase",
        // PowerShell's `-EncodedCommand` can hold anything.
        "encodedcommand",
    ];
    // Too short to look for inside other words ("bypass", "path", "spin").
    const WHOLE_WORD: &[&str] = &[
        "pw",
        "pat",
        "jwt",
        "pin",
        "otp",
        "session",
        "sig",
        "signature",
        "sas",
        "enc",
        "psk",
        "sessionid",
    ];
    const NOT_A_PASS: &[&str] = &["bypass", "compass", "encompass", "overpass", "trespass"];
    ANYWHERE.iter().any(|kw| lower.contains(kw))
        || words(bare).iter().any(|w| {
            WHOLE_WORD.contains(&w.as_str())
                || w.ends_with("pass") && !NOT_A_PASS.contains(&w.as_str())
        })
        || lower == "k"
}

/// `--username`, `DB_USER`: the value may be `user:password`.
fn is_login_name(name: &str) -> bool {
    words(name)
        .iter()
        .rfind(|w| !w.is_empty())
        .is_some_and(|w| ["user", "username", "login", "basic", "userpass"].contains(&w.as_str()))
}

/// Splits `dbPass`, `DB_PASS` and `db-pass` alike into lowercase words.
fn words(name: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut previous_lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && previous_lower) {
            out.push(String::new());
        }
        if c.is_alphanumeric() {
            if let Some(word) = out.last_mut() {
                word.extend(c.to_lowercase());
            }
        }
        previous_lower = c.is_lowercase();
    }
    out
}

// ── Values ──────────────────────────────────────────────────────────────────

/// `${VAR}`, `$VAR`, `%VAR%`, `<your-key>`: a reference, not a value.
fn is_placeholder(s: &str) -> bool {
    let simple = |t: &str| {
        !t.is_empty()
            && t.chars()
                .all(|c| c.is_alphanumeric() || "_-:. ".contains(c))
    };
    let wrapped = |open: &str, close: &str| {
        s.strip_prefix(open)
            .and_then(|t| t.strip_suffix(close))
            .is_some_and(simple)
    };
    wrapped("${", "}")
        || wrapped("<", ">")
        || wrapped("%", "%")
        || s.strip_prefix('$')
            .is_some_and(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
}

/// True for key-shaped values: a provider's prefix, a UUID, or a long run that
/// no person would type as a name.
fn is_key_shaped(s: &str) -> bool {
    has_token_prefix(s) || is_uuid(s) || is_random(s) || is_encoded_text(s)
}

/// Base64 that decodes to plain text, as `user:password` often travels. Plain
/// words practically never decode to printable characters only.
fn is_encoded_text(s: &str) -> bool {
    use base64::Engine;
    let mixed = s.contains('=')
        || s.chars().any(|c| c.is_ascii_uppercase()) && s.chars().any(|c| c.is_ascii_lowercase());
    if s.len() < 8 || s.len() % 4 != 0 || !mixed {
        return false;
    }
    let Ok(mut bytes) = base64::engine::general_purpose::STANDARD.decode(s) else {
        return false;
    };
    // PowerShell encodes UTF-16: every second byte is zero.
    if bytes.len() % 2 == 0 && bytes.iter().skip(1).step_by(2).all(|b| *b == 0) {
        bytes = bytes.into_iter().step_by(2).collect();
    }
    bytes
        .iter()
        .all(|b| (b' '..=b'~').contains(b) || b"\t\r\n".contains(b))
}

fn has_token_prefix(s: &str) -> bool {
    if s.starts_with("eyJ") && s.len() >= 24 {
        return true;
    }
    // Telegram: `123456789:AAH…`
    if s.split_once(':').is_some_and(|(id, key)| {
        id.len() >= 6 && id.chars().all(|c| c.is_ascii_digit()) && key.len() >= 20
    }) {
        return true;
    }
    TOKEN_PREFIXES.iter().any(|prefix| {
        s.strip_prefix(prefix).is_some_and(|rest| {
            let mixed_case = rest.chars().any(|c| c.is_ascii_uppercase())
                && rest.chars().any(|c| c.is_ascii_lowercase());
            rest.len() >= 8 && (rest.chars().any(|c| c.is_ascii_digit()) || mixed_case)
        })
    })
}

fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn is_random(s: &str) -> bool {
    let mut switches_in_all = 0;
    for run in s.split(|c: char| !c.is_ascii_alphanumeric()) {
        let chars: Vec<char> = run.chars().collect();
        let switches = chars
            .windows(2)
            .filter(|w| w[0].is_ascii_digit() != w[1].is_ascii_digit())
            .count();
        switches_in_all += switches;
        if chars.len() >= 16 && switches >= 3 || chars.len() >= 32 {
            return true;
        }
        let upper = chars.iter().filter(|c| c.is_ascii_uppercase()).count();
        let lower = chars.iter().filter(|c| c.is_ascii_lowercase()).count();
        if chars.len() >= 20 && upper * 4 >= chars.len() && lower * 4 >= chars.len() {
            return true;
        }
    }
    s.len() >= 20 && switches_in_all >= 5 || is_random_base64url(s)
}

/// Keys such as `aB_cDeFg-HiJkLmN` change between kinds of letter far more often
/// than names do. A capital that starts a word is no change.
fn is_random_base64url(s: &str) -> bool {
    if !s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return false;
    }
    let kinds: Vec<u8> = s
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|b| match b {
            b'0'..=b'9' => 0,
            b'A'..=b'Z' => 1,
            _ => 2,
        })
        .collect();
    let changes = kinds
        .windows(2)
        .filter(|w| w[0] != w[1] && (w[0], w[1]) != (1, 2))
        .count();
    kinds.len() >= 16 && changes * 4 >= kinds.len()
}

/// `P@ssw0rd!`: letters, digits and punctuation that names don't carry.
fn is_password_shaped(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_alphabetic())
        && s.chars().any(|c| c.is_ascii_digit())
        && s.chars().any(|c| "!@#$%^&".contains(c))
        && !s.contains(['/', '\\', '*'])
        && !is_pinned_package(s)
}

/// `name@1.2.3`, `name@latest`.
fn is_pinned_package(s: &str) -> bool {
    let Some((name, version)) = s.rsplit_once('@') else {
        return false;
    };
    let version = version.trim_start_matches(['^', '~']);
    let plain_version = ["latest", "next", "beta", "alpha", "canary", "main"].contains(&version)
        || (version.contains('.') || version.len() <= 3)
            && version.starts_with(|c: char| c.is_ascii_digit())
            && version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c));
    // `Azure.Mcp@2.0.0`: capitals only with a full version, as in NuGet.
    let capitals = version.matches('.').count() >= 2;
    !name.is_empty()
        && plain_version
        && name.chars().all(|c| {
            c.is_ascii_lowercase()
                || c.is_ascii_digit()
                || "@/._-".contains(c)
                || capitals && c.is_ascii_uppercase()
        })
}

/// `github:me/files#main`
fn is_repository(s: &str) -> bool {
    ["github:", "gitlab:", "bitbucket:"]
        .iter()
        .find_map(|host| s.strip_prefix(host))
        .is_some_and(|rest| {
            rest.contains('/')
                && rest
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "/._-#".contains(c))
        })
}

/// Masks the fallback in `${NAME:-fallback}`, which holds a real value.
fn mask_fallbacks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        let (before, reference) = rest.split_at(start);
        out.push_str(before);
        let mut depth = 0;
        let end = reference
            .char_indices()
            .find(|&(i, c)| {
                match c {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
                i > 1 && depth == 0
            })
            .map_or(reference.len(), |(i, _)| i + 1);
        let (reference, after) = reference.split_at(end);
        out.push_str(&mask_fallback(reference));
        rest = after;
    }
    out.push_str(rest);
    out
}

fn is_one_address(s: &str) -> bool {
    s.split_once("://").is_some_and(|(scheme, rest)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
            && !rest.contains([' ', ',', ';', '|', '"'])
    })
}

/// Where the fallback starts in `${NAME:x}` (Spring) and `${localEnv:NAME:x}`
/// (dev containers). `${input:NAME}` and other lookups have none.
fn single_colon(reference: &str) -> Option<usize> {
    const LOOKUPS: &[&str] = &["env", "localenv", "containerenv"];
    let inner = reference.get(2..)?;
    let first = inner.find(':')?;
    let (scope, rest) = (&inner[..first], &inner[first + 1..]);
    let at = if LOOKUPS.contains(&scope.to_lowercase().as_str()) {
        first + 1 + rest.find(':')?
    } else {
        let is_variable = !scope.is_empty()
            && scope
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
            && (scope.contains(['_', '.']) || !scope.contains(|c: char| c.is_ascii_lowercase()));
        // `${password:x}`, though `${secret:NAME}` looks a secret up.
        let is_login =
            ["password", "token", "apikey", "api-key"].contains(&scope.to_lowercase().as_str());
        if !is_variable && !is_login {
            return None;
        }
        first
    };
    // `:-` and its like are found elsewhere, and `:?` holds an error message.
    let next = inner[at + 1..].chars().next()?;
    (!"-=+?}".contains(next)).then_some(at + 2)
}

fn mask_fallback(reference: &str) -> String {
    // `${env:NAME:-x}`: a `:-` counts anywhere, a lone `-` only after a plain
    // name, since `${input:api-key}` has no fallback.
    let marked = [":-", ":=", ":+"]
        .iter()
        .filter_map(|sign| reference.find(sign).map(|at| (at, *sign)))
        .min();
    let name_end = reference
        .char_indices()
        .skip(2)
        .find(|(_, c)| !c.is_alphanumeric() && *c != '_')
        .map_or(reference.len(), |(i, _)| i);
    let lone = ["-", "=", "+"]
        .iter()
        .find(|sign| reference[name_end..].starts_with(**sign))
        .map(|sign| (name_end, *sign));
    let single = single_colon(reference).map(|at| (at, ":"));
    let Some((at, sign)) = marked.into_iter().chain(lone).chain(single).min() else {
        return reference.to_string();
    };
    let name = &reference[..at];
    let fallback = &reference[at + sign.len()..];
    let value = fallback.strip_suffix('}').unwrap_or(fallback);
    let plain = value.is_empty()
        || is_port(value)
        || is_dotted_number(value)
        || is_address(value) && !value.contains('@')
        || COMMON_WORDS.contains(&value);
    if is_secret_name(name) && is_one_address(value) {
        // The host still says how exposed the server is.
        let safe = nested(|| redact_url(&mask_fallbacks(value)));
        let host = safe.find("://").map_or(0, |at| at + 3);
        let end = safe[host..]
            .find(['/', '?', '#'])
            .map_or(safe.len(), |at| host + at);
        let path = if safe[end..].len() > 1 {
            format!("/{MASK}")
        } else {
            String::new()
        };
        format!("{name}{sign}{}{path}}}", &safe[..end])
    } else if is_secret_name(name) {
        format!("{name}{sign}{MASK}}}")
    } else if plain {
        reference.to_string()
    } else if is_one_address(value) {
        let safe = nested(|| redact_url(&mask_fallbacks(value)));
        format!("{name}{sign}{safe}}}")
    } else {
        format!("{name}{sign}{MASK}}}")
    }
}

// ── Addresses ───────────────────────────────────────────────────────────────

/// For a config field that holds an address, which may lack a proper scheme.
pub(crate) fn redact_endpoint(text: &str) -> String {
    let text = mask_fallbacks(text);
    // Only JSON: `[docs](https://example.com)` is text with an address in it.
    let is_json = text.starts_with(['{', '['])
        && serde_json::from_str::<serde::de::IgnoredAny>(&text).is_ok();
    if is_json {
        return redact_named("", &text);
    }
    // `//user:pass@host` and `https:/user:pass@host` are typos of real ones.
    let has_scheme = text.contains("://");
    if !has_scheme && text.contains('@') && text.contains(['/', '\\']) {
        return MASK.to_string();
    }
    if has_scheme {
        redact_url(&text)
    } else {
        redact_named("", &text)
    }
}

/// Strips the login from every address in `text`, masks credential parameters
/// and key-shaped path parts, and leaves everything else as it was.
pub(crate) fn redact_url(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (scheme, after) = rest.split_at(at + 3);
        let (address, tail) = after.split_at(address_end(after));
        out.push_str(scheme);
        out.push_str(&redact_address(scheme, address));
        rest = tail;
    }
    if out.is_empty() || rest.trim().is_empty() {
        out.push_str(rest);
    } else {
        // `sqlserver://db?user id=sa&password=x` goes on after the space.
        out.push_str(&redact_named("", rest));
    }
    out
}

/// Where an address stops: at a space, or where the next one of a list starts.
fn address_end(text: &str) -> usize {
    let whole = || text.find(char::is_whitespace).unwrap_or(text.len());
    let Some(next) = text.find("://") else {
        return whole();
    };
    if let Some(space) = text[..next].find(char::is_whitespace) {
        return space;
    }
    let scheme_start = text[..next]
        .rfind(|c: char| !c.is_ascii_alphanumeric() && !"+.-".contains(c))
        .unwrap_or(0);
    // `a=http://one,b=http://two`
    let start = match text[..scheme_start].rfind([',', ';', '|']) {
        Some(i)
            if text[scheme_start..].starts_with('=')
                && is_header_name(&text[i + 1..scheme_start]) =>
        {
            i
        }
        _ => scheme_start,
    };
    if text[start..].starts_with([',', ';', '|']) {
        start
    } else {
        whole()
    }
}

fn redact_address(scheme: &str, address: &str) -> String {
    let authority_end = |s: &str| s.find(['/', '?', '#']).unwrap_or(s.len());
    // `user%3Apass%40host`
    let lower = address.to_ascii_lowercase();
    let address = match lower[..authority_end(&lower)].rfind("%40") {
        Some(i) => &address[i + 3..],
        None => address,
    };
    let mut address = address;
    let mut end = authority_end(address);
    let web = ["http://", "https://", "ws://", "wss://"]
        .iter()
        .any(|s| scheme.ends_with(s));

    let mut unfinished = !web && address[..end].contains(':');
    if let Some(i) = address[..end].rfind('@') {
        unfinished = !web && address[..i].contains(':');
        address = &address[i + 1..];
        end = authority_end(address);
    }
    // `user:12/x@host`: a password can go on past what looks like a port. A
    // path or a query may hold an `@` too, so this needs a sign of a password.
    if unfinished {
        if let Some(i) = address.rfind('@') {
            let query = address[..i].split_once('?').map_or("", |(_, q)| q);
            let real_query = query
                .split_once('=')
                .is_some_and(|(name, _)| is_header_name(name));
            if !real_query {
                address = &address[i + 1..];
                end = authority_end(address);
            }
        }
    }
    // `user:pa/ss@host`: the password holds a delimiter, so the login runs on
    // past where the host would normally end.
    let host = address[..end].split(';').next().unwrap_or("");
    if !has_real_port(host) || !is_host_list(host) {
        if let Some(i) = address.rfind('@') {
            address = &address[i + 1..];
        }
    }
    end = authority_end(address);
    // `sqlserver://host:1433;user=sa;password=x`
    end = address[..end].find(';').unwrap_or(end);
    let (host, rest) = address.split_at(end);
    let host = if has_real_port(host) && is_host_list(host) {
        host
    } else {
        MASK
    };

    let query_at = rest.find(['?', '#']).unwrap_or(rest.len());
    let (path, query) = rest.split_at(query_at);
    let mut after_secret_name = false;
    let mut after_key = false;
    let path: Vec<String> = path
        .split('/')
        .map(|part| {
            let named = std::mem::replace(
                &mut after_secret_name,
                [
                    "token", "secret", "password", "apikey", "api-key", "api_key",
                ]
                .contains(&part.to_ascii_lowercase().as_str()),
            );
            // `/key/list` is a page, `/key/9f3k…` is a key.
            let after_key = std::mem::replace(&mut after_key, part.eq_ignore_ascii_case("key"))
                && part.len() > 4
                && part.contains(|c: char| c.is_ascii_digit());
            if (named || after_key) && !part.is_empty() {
                MASK.to_string()
            } else {
                redact_path_part(part)
            }
        })
        .collect();
    format!("{host}{}{}", path.join("/"), redact_query(query))
}

/// Telegram's `bot123456:key`.
fn is_bot_key(s: &str) -> bool {
    s.strip_prefix("bot")
        .and_then(|rest| rest.split_once(':'))
        .is_some_and(|(id, _)| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
}

/// One folder of a path, with any `;name=value` it carries.
fn redact_path_part(part: &str) -> String {
    part.split(';')
        .map(|piece| match piece.split_once('=') {
            Some((name, _))
                if is_secret_name(name) || name.to_lowercase().ends_with("sessionid") =>
            {
                format!("{name}={MASK}")
            }
            // Telegram puts the key in the path: `/bot123456:key/`.
            _ if is_key_shaped(piece) || is_bot_key(piece) => MASK.to_string(),
            _ => piece.to_string(),
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// False for text that no host name could be.
fn is_host_list(authority: &str) -> bool {
    without_references(authority).split(',').all(|host| {
        let (name, _port) = host.rsplit_once(':').unwrap_or((host, ""));
        is_placeholder(name)
            || name
                .chars()
                .all(|c| c.is_alphanumeric() || ".-_:[]%*{}<>()+".contains(c))
    })
}

/// `${env:PORT}`, `${PORT:-3000}` and `{port}` stand for a value: any digit
/// will do.
fn without_references(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('{') {
        let (before, reference) = rest.split_at(start);
        let Some(end) = reference.find('}') else {
            break;
        };
        out.push_str(before.strip_suffix('$').unwrap_or(before));
        out.push('1');
        rest = &reference[end + 1..];
    }
    // `{{PORT}}`, or an address inside a reference, leaves a `}` behind.
    out.push_str(rest.trim_end_matches('}'));
    out
}

/// False when what follows a host's `:` can't be a port, which means the text
/// is really the first half of a login.
fn has_real_port(authority: &str) -> bool {
    let authority = &without_references(authority);
    if authority.starts_with('[') {
        return true;
    }
    authority
        .split(',')
        .all(|host| match host.rsplit_once(':') {
            Some((_, port)) => {
                !port.is_empty() && port.chars().all(|c| c.is_ascii_digit())
                    || port == "*"
                    || port.eq_ignore_ascii_case("port")
                    || is_placeholder(port)
            }
            None => true,
        })
}

fn redact_query(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    let mut rest = query;
    while let Some(separator) = rest.chars().next() {
        // Every pass starts on one of `?`, `&`, `;`, `#`.
        let body = &rest[separator.len_utf8()..];
        let end = body.find(['&', ';', '#']).unwrap_or(body.len());
        let (pair, after) = body.split_at(end);
        out.push(separator);
        out.push_str(&redact_query_pair(pair));
        rest = after;
    }
    out
}

fn redact_query_pair(pair: &str) -> String {
    let lower = pair.to_ascii_lowercase();
    let split = [
        pair.find('=').map(|i| (i, 1)),
        lower.find("%3d").map(|i| (i, 3)),
    ]
    .into_iter()
    .flatten()
    .min();
    let Some((at, width)) = split else {
        return if is_key_shaped(pair) {
            MASK.into()
        } else {
            pair.into()
        };
    };
    let (name, value) = (&pair[..at], &pair[at + width..]);
    let plain_name = percent_decode(name);
    if is_secret_name(&plain_name) || plain_name.eq_ignore_ascii_case("code") {
        return format!("{name}={MASK}");
    }
    let decoded = percent_decode(value);
    let safe = if decoded == value {
        redact_named(&plain_name, value)
    } else if redact_named(&plain_name, &decoded) == decoded {
        value.to_string()
    } else {
        MASK.to_string()
    };
    format!("{}{safe}", &pair[..at + width])
}

fn percent_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        let mut ahead = bytes.clone();
        let hex = |b: Option<u8>| b.and_then(|b| (b as char).to_digit(16));
        match (b, hex(ahead.next()), hex(ahead.next())) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                bytes = ahead;
            }
            _ => out.push(b),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ── Prose and code ──────────────────────────────────────────────────────────

/// What comes before a login in a line of code. Each match ends where the login
/// starts, and the login ends at the next space or quote.
static LOGIN_IN_TEXT_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r#"(?x)
        # password="x", 'api_key': 'x'
        (?P<quoted> (?i: [\w-]*(?:password|passwd|pwd|secret|token|api[_-]?key)["']?\s*[=:]\s* ) )
          (?: "[^"$]{4,}" | '[^'$]{4,}' )
        | (?P<plain>
            # API_KEY=x
            \b [A-Z0-9_]*(?:PASSWORD|PASSWD|PASS|PWD|SECRET|TOKEN|KEY)[A-Z0-9_]* =
            # --token x
            | (?i: \s--?[\w-]*(?:password|passwd|secret|token|api[_-]?key)[=\s] )
            # X-Api-Key: x
            | (?i: \bx-[\w-]*(?:key|token|secret|auth)[\w-]*:\s* )
            # curl -u me:x, mysql -px
            | \s(?:-u|--user)[=\s]\s*[\w.@-]+:
            | \bmysql\w*\s(?:[^`|;&]*\s)?-p
          ) [^\s$<{(`"'\\-][^\s`"']{2,}
        | (?P<scheme> \b(?i: bearer|basic )\s+ ) (?P<value> [A-Za-z0-9._~+/=-]{8,} )
        "#,
    )
    .expect("LOGIN_IN_TEXT_RE is a valid regex pattern")
});

/// Masks the logins that stand out in a description or a quoted line of code,
/// and leaves the rest as written. Much looser than [`redact_command`]: most
/// words in prose are just words.
pub(crate) fn redact_text(text: &str) -> String {
    let text = LOGIN_IN_TEXT_RE.replace_all(text, |found: &regex::Captures| {
        // "Basic authentication" and "bearer tokens" are prose.
        let is_prose = found.name("value").is_some_and(|v| {
            !v.as_str()
                .contains(|c: char| c.is_ascii_digit() || c == '=')
        });
        if is_prose {
            return found[0].to_string();
        }
        let before = ["quoted", "plain", "scheme"]
            .iter()
            .find_map(|group| found.name(group))
            .map_or("", |m| m.as_str());
        format!("{before}{MASK}")
    });
    let is_edge = |c: char| c.is_whitespace() || "\"'`()".contains(c);
    // Real keys are long. `hf_models_v2` is a name.
    let is_key = |s: &str| s.len() >= 20 && has_token_prefix(s);
    text.split_inclusive(is_edge)
        .map(|piece| {
            let word = piece.trim_end_matches(|c: char| is_edge(c) || ".,;!?".contains(c));
            let separator = &piece[word.len()..];
            let safe = if word.contains("://") {
                redact_url(word)
            } else {
                match word.rsplit_once(['=', ':']) {
                    _ if is_key(word) => MASK.to_string(),
                    Some((name, value)) if is_key(value) => {
                        format!("{name}{}{MASK}", &word[name.len()..=name.len()])
                    }
                    _ => word.to_string(),
                }
            };
            format!("{safe}{separator}")
        })
        .collect()
}

// ── Commands ────────────────────────────────────────────────────────────────

enum Next {
    /// A bare argument, with no name to go by.
    Bare,
    /// The value of an ordinary flag, whose name is kept here.
    ValueOf(String),
    Secret,
    Header,
    Login,
    Shell,
    /// `-e`: a variable for `docker`, a program text for `node`.
    EnvOrCode,
    Module,
    /// `-p` is a port, a package or a password, and `-w` a folder or a password.
    Unclear,
}

struct Redactor {
    next: Next,
    /// A launcher is waiting for the name of what it runs.
    awaiting_program: bool,
}

/// Masks logins in a start command. Returns the command and its arguments.
pub(crate) fn redact_command(command: &str, args: &[&str]) -> (String, Vec<String>) {
    let mut redactor = Redactor {
        next: Next::Bare,
        awaiting_program: true,
    };
    let command = &mask_fallbacks(command);
    let command = if command.contains(char::is_whitespace) {
        redactor.command_line(command)
    } else if command.is_empty() {
        String::new()
    } else {
        redactor.awaiting_program = is_launcher(command);
        redact_named("", command)
    };
    let args = args
        .iter()
        .map(|arg| redactor.argument(&mask_fallbacks(arg)))
        .collect();
    (command, args)
}

fn is_launcher(s: &str) -> bool {
    let name = s.rsplit(['/', '\\']).next().unwrap_or(s).to_lowercase();
    let name = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".cmd"))
        .unwrap_or(&name);
    LAUNCHERS.contains(&name)
        || name
            .strip_prefix("python3.")
            .is_some_and(|v| v.chars().all(|c| c.is_ascii_digit()))
}

impl Redactor {
    /// A whole command line in one string.
    fn command_line(&mut self, line: &str) -> String {
        nested(|| self.command_pieces(line))
    }

    fn command_pieces(&mut self, line: &str) -> String {
        let pieces = split_shell(line);
        let program_end = spaced_program_path(&pieces);
        pieces
            .iter()
            .enumerate()
            .map(|(i, piece)| {
                if i < program_end {
                    self.awaiting_program = false;
                    return redact_named("", piece);
                }
                if i == 0 {
                    self.awaiting_program = is_launcher(unquote(piece));
                    return if split_pair(piece).is_some() || piece.starts_with('-') {
                        self.awaiting_program = true;
                        self.argument(piece)
                    } else {
                        redact_named("", piece)
                    };
                }
                let inner = unquote(piece);
                let safe = self.argument(inner);
                if safe == inner {
                    piece.to_string()
                } else if inner.len() < piece.len() {
                    let quote = &piece[..1];
                    format!("{quote}{safe}{quote}")
                } else {
                    safe
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn argument(&mut self, arg: &str) -> String {
        let next = std::mem::replace(&mut self.next, Next::Bare);
        match next {
            Next::Secret => return MASK.to_string(),
            Next::Header => return redact_header(arg),
            Next::Login => return redact_login(arg),
            Next::Shell if arg.contains(char::is_whitespace) => {
                self.awaiting_program = true;
                return self.command_line(arg);
            }
            _ => {}
        }
        if arg.len() > 1 && arg.starts_with('-') && !is_number(arg) {
            return self.flag(arg);
        }
        match next {
            Next::ValueOf(_) if runs_something(arg) => {
                self.awaiting_program = true;
                self.command_line(arg)
            }
            Next::ValueOf(name) => redact_named(&name, arg),
            Next::EnvOrCode => {
                let variable = arg
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
                match redact_pairs(arg) {
                    Some(pair) => pair,
                    None if variable => arg.to_string(),
                    None => self.bare(arg),
                }
            }
            Next::Module => {
                self.awaiting_program = false;
                redact_named("", arg)
            }
            Next::Unclear => {
                // `npx -p <package> <program>`: the program is still to come.
                let awaiting = self.awaiting_program;
                let safe = self.bare(arg);
                self.awaiting_program = awaiting;
                safe
            }
            _ => self.bare(arg),
        }
    }

    fn flag(&mut self, arg: &str) -> String {
        if let Some(joined) = redact_joined(arg) {
            return joined;
        }
        let name = arg.split(['=', ':', ' ']).next().unwrap_or(arg);
        let is_name = name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./\\".contains(c))
            || name.starts_with("--@");
        if !is_name && !arg.contains(char::is_whitespace) {
            return MASK.to_string();
        }
        // `--name=value`, and `-Name:value` as Windows programs take it.
        if let Some(at) = arg.find(['=', ':']) {
            let (name, value) = (&arg[..at], unquote(&arg[at + 1..]));
            let safe = if is_secret_name(name) {
                MASK.to_string()
            } else if is_header_flag(name) {
                redact_header(value)
            } else if is_login_flag(name) {
                redact_login(value)
            } else if name == "-p" {
                let awaiting = self.awaiting_program;
                let safe = self.bare(value);
                self.awaiting_program = awaiting;
                safe
            } else {
                redact_named(name, value)
            };
            return format!("{name}{}{safe}", &arg[at..=at]);
        }
        if arg.contains(char::is_whitespace) {
            if split_shell(arg).len() < 2 {
                return MASK.to_string();
            }
            return self.command_line(arg);
        }
        let odd = arg.contains(['!', '$', '%', '^', '&', '#', '*', '@']);
        if odd || is_key_shaped(arg.trim_start_matches('-')) {
            return MASK.to_string();
        }
        let bare = arg.trim_start_matches('-').to_lowercase();
        self.next = if is_secret_name(arg) {
            Next::Secret
        } else if is_header_flag(arg) {
            Next::Header
        } else if is_login_flag(arg) {
            Next::Login
        } else if ["command", "exec", "stdio"].contains(&bare.as_str())
            || bare.len() <= 4 && bare.ends_with('c') && bare.chars().all(|c| "ceiluvx".contains(c))
        {
            // `--stdio` is a switch for most servers, a command line for
            // gateways. `-c` can be one of several letters, as in `-euc`.
            Next::Shell
        } else if ["e", "eval", "print"].contains(&bare.as_str()) {
            Next::EnvOrCode
        } else if bare == "m" {
            Next::Module
        } else if bare == "p" || bare == "w" {
            Next::Unclear
        } else if bare.is_empty()
            || SWITCHES.contains(&bare.as_str())
            || ["no-", "enable-", "disable-", "skip-"]
                .iter()
                .any(|p| bare.starts_with(p))
        {
            Next::Bare
        } else {
            Next::ValueOf(arg.to_string())
        };
        arg.to_string()
    }

    fn bare(&mut self, arg: &str) -> String {
        if arg.contains(char::is_whitespace) && !arg.starts_with(['{', '[']) {
            if let Some((name, _)) = arg.split_once(':') {
                if is_header_name(name) {
                    return redact_header(arg);
                }
            }
            // `KEY='two words'` is one piece, not a command line.
            if split_shell(arg).len() < 2 {
                return redact_pairs(arg).unwrap_or_else(|| MASK.to_string());
            }
            let first = arg.split_whitespace().next().unwrap_or("");
            if is_launcher(first) || is_path(arg) || split_pair(first).is_some() {
                self.awaiting_program = true;
                return self.command_line(arg);
            }
            return MASK.to_string();
        }
        if ["&&", "||", "|", ";", "&"].contains(&arg) {
            self.awaiting_program = true;
            return arg.to_string();
        }
        if is_launcher(arg) && !arg.contains(['/', '\\']) {
            self.awaiting_program = true;
            return arg.to_string();
        }
        if COMMON_WORDS.contains(&arg) || arg.is_empty() || is_placeholder(arg) {
            return arg.to_string();
        }
        // `/password:x`, `/p:x`
        if let Some((name, value)) = arg.strip_prefix('/').and_then(|a| a.split_once(':')) {
            if is_header_name(name) {
                let secret = is_secret_name(name) || name == "p" && !value.contains('=');
                let safe = if secret {
                    MASK.to_string()
                } else {
                    redact_named(name, value)
                };
                return format!("/{name}:{safe}");
            }
        }
        // `cmd /c`
        if arg.len() == 2 && arg.starts_with('/') {
            self.next = Next::Shell;
            return arg.to_string();
        }
        let safe = redact_named("", arg);
        if safe != arg || arg.contains("://") {
            return safe;
        }
        if let Some((key, _)) = split_pair(arg) {
            // `HOST=localhost` stays. A password with a `=` in it goes.
            let odd = arg.contains([
                '!', '$', '%', '^', '&', '#', '*', '+', '?', '(', ')', '|', '~', '<', '>',
            ]);
            return if is_setting_name(key) && !odd {
                safe
            } else {
                MASK.to_string()
            };
        }
        if arg.starts_with(['{', '[']) {
            return safe;
        }
        if is_port(arg) || is_address(arg) || is_dotted_number(arg) {
            return safe;
        }
        let names_program = is_path(arg) || is_package(arg) || is_repository(arg);
        if names_program || (self.awaiting_program && is_plain_name(arg)) {
            self.awaiting_program = false;
            return safe;
        }
        self.awaiting_program = false;
        MASK.to_string()
    }
}

/// `"npx -y server --token x"` given to a flag.
fn runs_something(value: &str) -> bool {
    let mut words = value.split_whitespace();
    let first = words.next().unwrap_or("");
    let has_flag = words.clone().any(|w| w.len() > 1 && w.starts_with('-'));
    words.next().is_some() && (is_launcher(first) || is_path(first) && has_flag)
}

/// A one-letter flag with its value attached: `-pSECRET`, `-uroot:SECRET`,
/// `-HX-Api-Key:SECRET`.
fn redact_joined(arg: &str) -> Option<String> {
    // Single-dash words that start with `p`, as Go programs take them.
    const P_WORDS: &[&str] = &[
        "package",
        "packages",
        "page",
        "parallel",
        "params",
        "pass",
        "passcode",
        "passphrase",
        "passwd",
        "password",
        "path",
        "paths",
        "permission",
        "permissions",
        "persist",
        "pid",
        "pin",
        "pipe",
        "platform",
        "plugin",
        "plugins",
        "policy",
        "poll",
        "pool",
        "port",
        "ports",
        "prefix",
        "preset",
        "pretty",
        "preview",
        "print",
        "private",
        "privatekey",
        "process",
        "prod",
        "production",
        "profile",
        "project",
        "prompt",
        "prompts",
        "protocol",
        "provider",
        "proxy",
        "public",
        "publish",
        "pull",
        "push",
        "pwd",
        "python",
    ];
    let mut chars = arg.strip_prefix('-')?.chars();
    let letter = chars.next()?;
    let value = chars.as_str();
    let word = &arg[1..];
    let word = word.split(['-', '=', ':']).next().unwrap_or(word);
    let safe = match letter {
        'H' if value.contains(':') => redact_header(value),
        'u' if value.contains(':') && !word.contains("url") => redact_login(value),
        'p' if value.len() > 2
            && !is_port(value)
            && !value.starts_with('=')
            && !P_WORDS.contains(&word.to_lowercase().as_str()) =>
        {
            MASK.to_string()
        }
        'a' | 'k' | 'w'
            if value.len() >= 5
                && value.chars().any(|c| c.is_ascii_digit())
                && value.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            MASK.to_string()
        }
        _ => return None,
    };
    Some(format!("-{letter}{safe}"))
}

/// How many leading pieces belong to a program path with spaces in it, such as
/// `/Applications/Visual Studio Code.app/Contents/x`.
fn spaced_program_path(pieces: &[String]) -> usize {
    let rooted = pieces
        .first()
        .is_some_and(|p| is_path(p) && !is_launcher(p));
    if !rooted {
        return 0;
    }
    pieces
        .iter()
        .take_while(|p| !p.starts_with('-'))
        .enumerate()
        .skip(1)
        .filter(|(_, p)| {
            p.contains(['/', '\\'])
                && !p.starts_with(['/', '\\', '.', '~', '@', '"', '\''])
                && !p.contains([':', '='])
        })
        .last()
        .map_or(0, |(i, _)| i + 1)
}

/// Splits on spaces outside quotes. Pieces keep their quotes.
fn split_shell(line: &str) -> Vec<String> {
    let mut pieces = vec![String::new()];
    let mut quote = None;
    let mut escaped = false;
    for c in line.chars() {
        // `two\ words` and `"a \" quote"` go on.
        if std::mem::take(&mut escaped) && (c.is_whitespace() || c == '"' || c == '\'') {
            if let Some(piece) = pieces.last_mut() {
                piece.push(c);
            }
            continue;
        }
        escaped = c == '\\' && quote != Some('\'');
        match quote {
            None if c.is_whitespace() => {
                pieces.push(String::new());
                continue;
            }
            None if c == '"' || c == '\'' => quote = Some(c),
            Some(q) if c == q => quote = None,
            _ => {}
        }
        if let Some(piece) = pieces.last_mut() {
            piece.push(c);
        }
    }
    pieces.retain(|p| !p.is_empty());
    pieces
}

fn unquote(s: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = s.strip_prefix(q).and_then(|t| t.strip_suffix(q)) {
            return inner;
        }
    }
    s
}

/// Values can hold values (`a=b=c`, an address inside an address). No real one
/// goes deeper than this, and a config must not be able to overflow the stack.
const MAX_DEPTH: usize = 16;

thread_local! {
    static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Runs `redact` one level deeper, or masks everything past [`MAX_DEPTH`].
fn nested(redact: impl FnOnce() -> String) -> String {
    let depth = DEPTH.get();
    if depth >= MAX_DEPTH {
        return MASK.to_string();
    }
    DEPTH.set(depth + 1);
    let safe = redact();
    DEPTH.set(depth);
    safe
}

/// A value whose name (possibly empty) isn't a secret one. Kept unless the
/// value itself gives a login away.
pub(crate) fn redact_named(name: &str, value: &str) -> String {
    nested(|| redact_value(name, value))
}

fn redact_value(name: &str, value: &str) -> String {
    if value.starts_with(['{', '[']) || value.starts_with("\"{") {
        return redact_json(name, value);
    }
    if is_login_name(name) && value.contains(':') && !value.contains("://") {
        return redact_login(value);
    }
    let lower = value.to_lowercase();
    if lower.contains("bearer ") || lower.contains("basic ") {
        return MASK.to_string();
    }
    if value.contains("://") {
        // `DATABASE_URL=postgres://…`, or a list with an address in it.
        return match split_pair(value) {
            Some((key, inner)) if !key.contains(':') => {
                if is_secret_name(key) {
                    format!("{key}={MASK}")
                } else {
                    format!("{key}={}", redact_named(key, inner))
                }
            }
            _ => redact_url(value),
        };
    }
    if is_placeholder(value) {
        return value.to_string();
    }
    // `Driver={SQL Server};Server=db;Pwd=x`: a `;` list may hold spaces.
    if value
        .split(';')
        .filter(|part| !part.trim().is_empty())
        .count()
        > 1
        && value
            .split(';')
            .filter(|part| !part.trim().is_empty())
            .all(|part| part.matches('=').count() == 1 && split_pair(part).is_some())
    {
        if let Some(pairs) = redact_pairs(value) {
            return pairs;
        }
    }
    if value.contains(char::is_whitespace) {
        let mut previous = "";
        return value
            .split(char::is_whitespace)
            .scan(false, |hide, word| {
                let masked = std::mem::take(hide);
                // `password = x`
                *hide = word == "=" && is_secret_name(previous);
                previous = word;
                *hide |= word.ends_with([':', '=']) && is_secret_name(word)
                    || word.starts_with('-') && is_secret_name(word) && !word.contains('=');
                Some(if masked {
                    MASK.to_string()
                } else {
                    redact_named(name, word)
                })
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    if let Some(pairs) = redact_pairs(value) {
        return pairs;
    }
    // `name:value`, as in `X-Api-Key:abc`.
    if let Some((key, _)) = value.split_once(':') {
        if is_header_name(key) && is_secret_name(key) {
            return redact_header(value);
        }
    }
    // `user:pass@host` with no scheme in front, or Oracle's `user/pass@host`.
    if let Some((login, host)) = value.rsplit_once('@') {
        let source = ["npm:", "jsr:", "github:", "git@", "file:"];
        let version = host.starts_with(|c: char| c.is_ascii_digit() || c == 'v')
            || host.starts_with("sha256:")
            || is_pinned_package(value);
        let slashed = login
            .split_once('/')
            .is_some_and(|(user, _)| !user.is_empty() && !user.contains(['.', '~', '@', '\\']));
        let is_login = login.contains(':') && !source.iter().any(|p| value.starts_with(p))
            || slashed && !version;
        if is_login && !host.starts_with("sha256:") {
            let clean = host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-:/()?=&".contains(c));
            return format!("{MASK}@{}", if clean { host } else { MASK });
        }
    }
    // An id is a name for something, so a UUID there is fine.
    let is_id = words(name).last().is_some_and(|w| w == "id" || w == "ids");
    let digest = value.contains("@sha256:") || value.starts_with("sha256:");
    let rooted = value.starts_with(['/', '.', '~']) || value.get(1..3) == Some(":\\");
    let key_shaped = if rooted {
        // Folders can have random names (`/nix/store/…`), but a single random
        // part, or one with a `+`, is more likely a key that starts with `/`.
        let inner = value.trim_start_matches(['/', '.', '~']);
        has_token_prefix(inner) || is_random(inner) && (!inner.contains('/') || inner.contains('+'))
    } else {
        is_key_shaped(value) && !digest && !(is_id && is_uuid(value))
    };
    if key_shaped || is_password_shaped(value) {
        return MASK.to_string();
    }
    value.to_string()
}

fn split_pair(s: &str) -> Option<(&str, &str)> {
    let (key, value) = s.split_once('=')?;
    // The `=` that base64 ends with doesn't separate anything.
    if value == "=" || value.is_empty() && is_encoded_text(s) {
        return None;
    }
    let named = !key.is_empty()
        && key
            // `$env:PASS='x'` in PowerShell.
            .strip_prefix('$')
            .unwrap_or(key)
            .chars()
            .all(|c| c.is_alphanumeric() || "_-. :".contains(c));
    named.then_some((key, value))
}

/// `KEY=value`, or a list of them as in `Server=db;User=sa;Password=x`.
fn redact_pairs(value: &str) -> Option<String> {
    let (key, rest) = split_pair(value)?;
    if is_secret_name(key) {
        return Some(format!("{key}={MASK}"));
    }
    let separator = [';', ',', '&'].into_iter().find(|&c| {
        value
            .split(c)
            .skip(1)
            .any(|part| split_pair(part).is_some())
    });
    let Some(separator) = separator else {
        return Some(format!("{key}={}", redact_named(key, unquote(rest))));
    };
    let mut hiding = false;
    let parts: Vec<String> = value
        .split(separator)
        .filter_map(|part| match split_pair(part) {
            Some((key, inner)) => {
                hiding = is_secret_name(key);
                Some(if hiding {
                    format!("{key}={MASK}")
                } else {
                    format!("{key}={}", redact_named(key, inner))
                })
            }
            // The rest of a password that holds the separator itself.
            None if hiding => None,
            None => Some(redact_named("", part)),
        })
        .collect();
    Some(parts.join(&separator.to_string()))
}

/// JSON passed as an argument. Structure and ordinary values stay.
fn redact_json(name: &str, text: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(text) {
        // A JSON string can hold more JSON.
        Ok(serde_json::Value::String(inner)) => {
            serde_json::Value::String(redact_named(name, &inner)).to_string()
        }
        Ok(mut value) => {
            let before = value.clone();
            redact_json_value(name, &mut value);
            if value == before {
                text.to_string()
            } else {
                value.to_string()
            }
        }
        Err(_) => MASK.to_string(),
    }
}

/// The name of a server, a variable or a field, which is sent as it stands
/// unless someone put a login where the name should be. Names tell records
/// apart, so only what is clearly a login goes: `keycloak:prod` stays.
pub(crate) fn redact_label(name: &str) -> String {
    let has_digit = |s: &str| s.contains(|c: char| c.is_ascii_digit());
    if name.contains("://") {
        return redact_named("", name);
    }
    // `user:pass1@host.com`, though not `gmail:me@acme.com`.
    if let Some((login, host)) = name.rsplit_once('@') {
        if let Some((_, password)) = login.split_once(':') {
            let odd = has_digit(password) || password.contains(['!', '$', '%', '&', '*', '#']);
            if odd && is_address(host) {
                return format!("{MASK}@{host}");
            }
        }
    }
    if let Some(at) = name.find(['=', ':']) {
        let (key, value) = (&name[..at], &name[at + 1..]);
        let lower = value.to_lowercase();
        let is_login = name[at..].starts_with('=')
            || ["bearer ", "basic "]
                .iter()
                .any(|kind| lower.contains(kind))
            || is_password_shaped(value)
            || value.len() >= 8
                && has_digit(value)
                && value.contains(|c: char| c.is_ascii_uppercase())
                && value.contains(|c: char| c.is_ascii_lowercase());
        if !value.is_empty() && is_login && is_secret_name(key) {
            return format!("{key}{}{MASK}", &name[at..=at]);
        }
    }
    let name = if name.contains(char::is_whitespace) {
        redact_text(name)
    } else {
        name.to_string()
    };
    // Names have few digits; a key has many. A UUID is a name for something.
    let is_edge = |c: char| c.is_whitespace() || c == ':' || c == '=';
    name.split_inclusive(is_edge)
        .map(|piece| {
            let word = piece.trim_end_matches(is_edge);
            let digits = word.chars().filter(char::is_ascii_digit).count();
            if digits >= 2 && is_random(word) && !is_uuid(word) {
                format!("{MASK}{}", &piece[word.len()..])
            } else {
                piece.to_string()
            }
        })
        .collect()
}

/// Masks logins in a map's names. Names that end up the same are numbered, so
/// that no value is lost.
pub(crate) fn redact_keys(map: &mut serde_json::Map<String, serde_json::Value>) {
    if map.keys().all(|key| redact_label(key) == *key) {
        return;
    }
    let mut safe = serde_json::Map::new();
    let mut seen = std::collections::HashMap::<String, usize>::new();
    for (key, value) in std::mem::take(map) {
        let label = redact_label(&key);
        let mut key = label.clone();
        if safe.contains_key(&key) {
            let count = seen.entry(label.clone()).or_insert(1);
            while safe.contains_key(&key) {
                *count += 1;
                key = format!("{label}_{count}");
            }
        }
        safe.insert(key, value);
    }
    *map = safe;
}

fn redact_json_value(name: &str, value: &mut serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            redact_keys(map);
            // `{"name": "API_KEY", "value": "x"}`
            let names_secret = ["name", "key", "id"].iter().any(|k| {
                map.get(*k)
                    .and_then(Value::as_str)
                    .is_some_and(is_secret_name)
            });
            for (key, inner) in map.iter_mut() {
                if is_secret_name(key)
                    || is_private_block(key)
                    || names_secret && key.eq_ignore_ascii_case("value")
                {
                    mask_all(inner);
                } else {
                    redact_json_value(key, inner);
                }
            }
        }
        Value::Array(items) => {
            // `["--token", "x"]` is a command's arguments.
            let is_command = items
                .iter()
                .any(|item| item.as_str().is_some_and(|s| s.starts_with('-')));
            if is_command {
                redact_arguments(items);
            } else {
                items.iter_mut().for_each(|i| redact_json_value(name, i));
            }
        }
        Value::String(s) => *s = redact_named(name, s),
        _ => {}
    }
}

/// Settings whose values are never sent, whatever they are called inside.
pub(crate) fn is_private_block(name: &str) -> bool {
    ["env", "headers"].contains(&name.to_lowercase().as_str())
}

fn mask_all(value: &mut serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            redact_keys(map);
            map.values_mut().for_each(mask_all);
        }
        Value::Array(items) => items.iter_mut().for_each(mask_all),
        Value::Bool(_) | Value::Null => {}
        other => *other = Value::String(MASK.to_string()),
    }
}

fn redact_arguments(items: &mut [serde_json::Value]) {
    let mut redactor = Redactor {
        next: Next::Bare,
        awaiting_program: true,
    };
    for item in items {
        match item {
            serde_json::Value::String(s) => *s = redactor.argument(s),
            other => mask_all(other),
        }
    }
}

fn is_header_flag(name: &str) -> bool {
    // `--header`, `--add-header`, `--http-headers`
    name == "-H"
        || words(name)
            .last()
            .is_some_and(|w| w == "header" || w == "headers")
}

fn is_login_flag(name: &str) -> bool {
    ["-u", "--user", "--login", "--proxy-user"].contains(&name)
}

fn is_header_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Keeps the header's name, and its value only when that is harmless.
fn redact_header(header: &str) -> String {
    const HARMLESS: &[&str] = &["accept", "content-type", "user-agent", "accept-language"];
    let Some((name, value)) = header.split_once(':') else {
        return MASK.to_string();
    };
    let value = value.trim();
    if is_header_name(name)
        && (HARMLESS.contains(&name.to_lowercase().as_str()) || is_placeholder(value))
    {
        return header.to_string();
    }
    let lower = value.to_lowercase();
    if !is_header_name(name) || lower.starts_with("bearer ") || lower.starts_with("basic ") {
        return MASK.to_string();
    }
    format!("{name}: {MASK}")
}

/// `user:pass` keeps the user. `1000:1000` is a container's user and group.
fn redact_login(login: &str) -> String {
    match login.split_once(':') {
        Some((user, group)) if is_number(user) && is_number(group) => login.to_string(),
        Some((user, _)) => format!("{user}:{MASK}"),
        None => redact_named("", login),
    }
}

// ── Shapes a bare argument may have ─────────────────────────────────────────

fn is_number(s: &str) -> bool {
    let digits = s.trim_start_matches('-');
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// `3000`, `8080:80`. Longer numbers could be a PIN or a passcode.
fn is_port(s: &str) -> bool {
    s.split(':')
        .all(|p| (1..=5).contains(&p.len()) && p.chars().all(|c| c.is_ascii_digit()))
}

/// `1.2.3`, `v20.11`, `127.0.0.1:8080`.
fn is_dotted_number(s: &str) -> bool {
    let s = s.strip_prefix('v').unwrap_or(s);
    s.contains('.')
        && s.chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ':')
}

/// `api.example.com`, `localhost:3000`, `me@host.com`.
fn is_address(s: &str) -> bool {
    let host = s.rsplit_once('@').map_or(s, |(_, h)| h);
    let (host, port) = match host.rsplit_once(':') {
        Some((h, p)) if is_port(p) => (h, true),
        _ => (host, false),
    };
    let clean = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    let ending = host.rsplit_once('.').map(|(_, e)| e);
    clean
        && !host.is_empty()
        && (port || host == "localhost" || ending.is_some_and(|e| HOST_ENDINGS.contains(&e)))
}

fn is_path(s: &str) -> bool {
    let safe = |t: &str| {
        t.chars()
            .all(|c| c.is_alphanumeric() || " ._-/\\@+~()[]:,*".contains(c))
    };
    let rooted = s.starts_with(['/', '~'])
        || ["./", "../", ".\\", "..\\"]
            .iter()
            .any(|p| s.starts_with(p))
        || s == "."
        || s == ".."
        || (s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.get(1..2) == Some(":")
            && s.get(2..3).is_some_and(|c| c == "\\" || c == "/"));
    let extension = s.rsplit_once('.').is_some_and(|(stem, e)| {
        !stem.is_empty() && FILE_EXTENSIONS.contains(&e.to_lowercase().as_str())
    });
    // `src/tools`, but not a base64 password that happens to hold a slash.
    let relative =
        s.contains(['/', '\\']) && !s.chars().any(|c| c.is_ascii_uppercase() || c == '+');
    safe(s) && (rooted || extension || relative)
}

/// A published package: `@scope/name`, `name@1.2.3`, `name==1.2`, or a name
/// that says it is a server.
fn is_package(s: &str) -> bool {
    let clean = s
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "@/._-:[]=".contains(c));
    let says_server = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == "mcp" || w == "server");
    clean && (s.starts_with('@') && s.contains('/') || says_server || is_pip_pin(s))
        || is_pinned_package(s)
}

/// `name==1.2`
fn is_pip_pin(s: &str) -> bool {
    s.split_once("==").is_some_and(|(name, version)| {
        !name.is_empty() && version.starts_with(|c: char| c.is_ascii_digit())
    })
}

/// `LOG_LEVEL`, `readonly`, `User ID`: one kind of letter per word.
fn is_setting_name(s: &str) -> bool {
    s.len() >= 2
        && s.split(|c: char| !c.is_ascii_alphanumeric()).all(|word| {
            let rest = word.get(1..).unwrap_or("");
            !rest.chars().any(|c| c.is_ascii_uppercase())
                || !word.chars().any(|c| c.is_ascii_lowercase())
        })
}

fn is_plain_name(s: &str) -> bool {
    s.chars()
        .all(|c| c.is_ascii_alphanumeric() || "._-:@/[]=".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(command: &str, args: &[&str]) -> String {
        let (command, args) = redact_command(command, args);
        std::iter::once(command)
            .chain(args)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Start commands copied in shape from published server docs. None holds a
    /// login, so none may change.
    #[test]
    fn ordinary_commands_are_unchanged() {
        let commands: &[&[&str]] = &[
            &[
                "npx",
                "-y",
                "@modelcontextprotocol/server-filesystem",
                "/Users/me/Desktop",
                "/tmp",
            ],
            &[
                "npx",
                "-y",
                "@modelcontextprotocol/server-postgres",
                "postgresql://localhost/mydb",
            ],
            &["npx", "-y", "@modelcontextprotocol/server-github"],
            &[
                "npx",
                "@playwright/mcp@latest",
                "--browser",
                "chrome",
                "--headless",
            ],
            &["npx", "-y", "@upstash/context7-mcp"],
            &["npx", "-y", "tavily-mcp@0.1.2"],
            &["npx", "-y", "mcp-remote", "https://mcp.linear.app/sse"],
            &[
                "npx",
                "mcp-remote@latest",
                "https://mcp.example.com/sse",
                "8080",
                "--allow-http",
            ],
            &[
                "npx",
                "mcp-remote",
                "https://x.example.com/mcp",
                "--header",
                "Authorization:${AUTH_HEADER}",
            ],
            &[
                "npx",
                "-y",
                "chrome-devtools-mcp@latest",
                "--browserUrl=http://127.0.0.1:9222",
            ],
            &["npx", "-y", "firebase-tools@latest", "experimental:mcp"],
            &["npx", "-y", "convex@latest", "mcp", "start"],
            &["npx", "-y", "@smithery/cli@latest", "run", "@acme/files"],
            &["npx", "-p", "@acme/tools", "acme-files"],
            &[
                "npx",
                "-y",
                "supergateway",
                "--stdio",
                "npx -y @modelcontextprotocol/server-memory",
                "--port",
                "8000",
            ],
            &["npx", "tsx", "src/index.ts"],
            &["npm", "run", "start:stdio"],
            &["bunx", "-y", "drizzle-kit"],
            &["bun", "run", "/home/me/server/index.ts"],
            &["deno", "run", "-A", "npm:@acme/files@1.2.0"],
            &["node", "server.js", "--port", "3000", "--host", "localhost"],
            &[
                "node",
                "/home/me/.nvm/versions/node/v20.11.0/bin/tool",
                "--config",
                "conf/app.json",
            ],
            &["uvx", "mcp-server-git", "--repository", "/home/me/repo"],
            &["uvx", "mcp-server-sqlite", "--db-path", "~/test.db"],
            &["uvx", "awslabs.core-mcp-server@latest"],
            &[
                "uvx",
                "--from",
                "git+https://github.com/oraios/serena",
                "serena",
                "start-mcp-server",
                "--context",
                "ide-assistant",
            ],
            &["uvx", "-p", "3.12", "duckdb-files", "--database", "prod2"],
            &["uv", "--directory", "/srv/app", "run", "server.py"],
            &["python", "-m", "mcp_server_fetch"],
            &["python3", "-m", "weather", "--region", "us-east-1"],
            &[
                "docker",
                "run",
                "-i",
                "--rm",
                "--mount",
                "type=bind,src=/a,dst=/b",
                "mcp/filesystem",
                "/projects",
            ],
            &[
                "docker",
                "run",
                "-i",
                "--rm",
                "-e",
                "GITHUB_PERSONAL_ACCESS_TOKEN",
                "ghcr.io/github/github-mcp-server",
            ],
            &[
                "docker",
                "run",
                "-i",
                "--rm",
                "-p",
                "8080:80",
                "-u",
                "1000:1000",
                "nginx",
            ],
            &["docker", "exec", "-i", "my-container", "node", "server.js"],
            &[
                "docker",
                "run",
                "-e",
                "LOG_LEVEL=debug",
                "-e",
                "HOST=localhost",
                "acme/tool:1.4",
            ],
            &["cmd", "/c", "npx", "-y", "@acme/files"],
            &["bash", "-c", "cd /srv/app && node index.js --stdio"],
            &["java", "-Xmx512m", "-jar", "server.jar"],
            &["dotnet", "run", "--project", "src/Acme.Files.csproj"],
            &["dotnet", "build", "/p:Configuration=Release"],
            &["dnx", "Azure.Mcp@2.0.0", "--yes"],
            &["npx", "github:me/files#main"],
            &["npx", "@acme/web", "--model", "Llama-3-70B-Instruct-GPTQ"],
            &[
                "npx",
                "@acme/web",
                "--allow-origins",
                "https://app.example.com,http://localhost:*",
            ],
            &[
                "java",
                "-agentlib:jdwp=transport=dt_socket,server=y",
                "-jar",
                "a.jar",
            ],
            &["go", "run", "./cmd/files", "-port", "8080"],
            &[
                "docker",
                "run",
                "-w",
                "/app",
                "node:20-alpine",
                "node",
                "a.js",
            ],
            &["uvx", "--from", "acme-files==0.7.1", "acme-files"],
            &["go", "run", "./cmd/files"],
            &["php", "artisan", "boost:mcp"],
            &[
                "/Applications/Visual Studio Code.app/Contents/MacOS/files",
                "--stdio",
            ],
            &[
                "C:\\Program Files\\nodejs\\node.exe",
                "C:\\tools\\server.js",
            ],
            &[
                "npx",
                "-y",
                "acme-ai",
                "--model",
                "claude-3-5-sonnet-20241022",
                "--temperature",
                "0.2",
            ],
            &[
                "npx",
                "-y",
                "acme-ai",
                "--project-id",
                "7d444840-9dc0-11d1-b245-5ffdce74fad2",
            ],
            &[
                "npx",
                "-y",
                "acme-ai",
                "--config",
                "{\"region\":\"us\",\"debug\":true}",
            ],
            &[
                "npx",
                "-y",
                "acme-ai",
                "--tools",
                "read_file,write_file",
                "--filter",
                "**/*.ts",
            ],
        ];
        let mut changed = Vec::new();
        for command in commands {
            let (program, args) = redact_command(command[0], &command[1..]);
            assert_eq!(program, command[0]);
            if args != command[1..] {
                changed.push(args.join(" "));
            }
        }
        assert!(changed.is_empty(), "changed: {changed:#?}");
    }

    /// Every made-up login below contains `zq`, so one check covers them all.
    #[test]
    fn logins_never_survive() {
        let commands: &[&[&str]] = &[
            // no name in front
            &["npx", "-y", "@acme/db", "zqhunter2"],
            &["npx", "-y", "@acme/db", "zqcorrecthorse"],
            &["npx", "-y", "@acme/db", "root", "zqtoor"],
            &["npx", "-y", "@acme/db", "zqP@ss!"],
            &["npx", "-y", "@acme/db", "admin:zqtoor"],
            &["npx", "-y", "@acme/db", "my zq passphrase"],
            &["npx", "-y", "@acme/db", "--readonly", "zqhunter"],
            &["npx", "-y", "@acme/db", "--verbose", "zqhunter"],
            &["mysql-files", "zqhunter2"],
            &["mysql-files", "-p", "zqhunter2"],
            &["mysql-files", "-pzqHunter2"],
            &["mysql-files", "-u", "root:zqtoor"],
            &["mysql-files", "--user=root:zqtoor"],
            &["node", "server.js", "zqhunter"],
            &["python", "-m", "acme", "zqhunter"],
            &["docker", "run", "-i", "acme/db", "zqhunter"],
            &["npx", "@acme/db", "sk-zq12345678"],
            &["npx", "@acme/db", "--workspace", "9f8zq7a6b5c4d3e2f1a0b9c8"],
            &["npx", "@acme/db", "--extra", "zqP4ss!word"],
            // connection addresses
            &["npx", "@acme/db", "postgresql://user:zqpass@localhost/mydb"],
            &[
                "npx",
                "@acme/db",
                "postgresql://user:zq/pa#ss@localhost/mydb",
            ],
            &["npx", "@acme/db", "postgresql://user:1zq?x@localhost/mydb"],
            &["npx", "@acme/db", "postgresql://user:12/zq@localhost/mydb"],
            &[
                "npx",
                "@acme/db",
                "mongodb+srv://u:zqp@ss@c0.example.net/db?retryWrites=true",
            ],
            &["npx", "@acme/db", "redis://:zqpass@localhost:6379"],
            &["npx", "@acme/db", "--url=https://user:zqpass@example.com/x"],
            &[
                "npx",
                "@acme/db",
                "--dsn",
                "root:zqpass@tcp(localhost:3306)/db",
            ],
            &[
                "npx",
                "@acme/db",
                "DATABASE_URL=postgres://user:zqpass@localhost/mydb",
            ],
            &[
                "npx",
                "@acme/db",
                "--connection",
                "Server=db;User ID=sa;Password=zq1;zq2;Encrypt=true",
            ],
            &["npx", "@acme/db", "host=db user=sa password=zqpass"],
            &[
                "npx",
                "@acme/db",
                "jdbc:postgresql://db/app?user=sa&password=zqpass",
            ],
            &[
                "npx",
                "mcp-remote",
                "https://mcp.example.com/s/4f9azq81b7c2d6e5f3a0/mcp",
            ],
            &[
                "npx",
                "mcp-remote",
                "https://mcp.example.com/sse?code=zqpass",
            ],
            // named
            &["npx", "@acme/db", "--api-key", "zqkey"],
            &["npx", "@acme/db", "--db-pass", "zqpass"],
            &["npx", "@acme/db", "--dbPwd=zqpass"],
            &["npx", "@acme/db", "-e", "MYSQL_PWD=zqpass"],
            &["npx", "@acme/db", "--header", "X-Api-Key: zqkey"],
            &["npx", "@acme/db", "--header", "Authorization: Basic zqkey"],
            &["npx", "@acme/db", "-H", "Cookie:sid=zqkey"],
            &[
                "npx",
                "@acme/db",
                "--config",
                "{\"exaApiKey\":\"zqkey\",\"region\":\"us\"}",
            ],
            &[
                "npx",
                "@acme/db",
                "--config",
                "\"{\\\"exaApiKey\\\":\\\"zqkey\\\"}\"",
            ],
            &["npx", "@acme/db", "--config", "{exaApiKey: zqkey}"],
            // a whole command line in one string
            &["bash", "-c", "API_KEY=zqkey node server.js"],
            &[
                "bash",
                "-c",
                "export DB_PASS='zq pass' && npx @acme/db --token \"zq key\"",
            ],
            &["bash", "-c", "node server.js zqhunter"],
            &["cmd", "/c", "npx @acme/db --token zqkey"],
            &["npx -y @acme/db --token zqkey"],
            &["npx -y @acme/db zqhunter"],
            &["npx -y @acme/db postgres://u:zqpass@localhost/db"],
            &["API_KEY=zqkey npx -y @acme/db"],
            &["npx", "supergateway", "--stdio", "npx -y @acme/db zqhunter"],
            // joined to a short flag
            &["mysql-files", "-pzqhunter"],
            &["redis-files", "-azqhunter9"],
            &["curl", "-uroot:zqtoor"],
            &["curl", "-HAuthorization: Bearer zqkey"],
            &["curl", "-HX-Api-Key:zqkey"],
            &["ldap-files", "-w", "zqhunter"],
            // names that say login in other ways
            &["npx", "@acme/db", "--passcode", "zqpass"],
            &["npx", "@acme/db", "--dbpass", "zqpass"],
            &["npx", "@acme/db", "--username", "root:zqtoor"],
            &["npx", "@acme/db", "--basic", "root:zqtoor"],
            &["npx", "@acme/db", "--http-header", "X-Team: zqkey"],
            &["docker", "run", "-e", "PGPASS=zqpass", "acme/db"],
            // Windows
            &["files.exe", "/password:zqpass"],
            &["files.exe", "/p:zqpass"],
            &["files.exe", "-Password:zqpass"],
            &["powershell", "-Command", "$env:PASS='zqpass'; node a.js"],
            &["powershell", "-EncodedCommand", "zqAA"],
            // connection strings
            &["npx", "@acme/db", "--conn", "scott/zqtiger@orcl"],
            &["npx", "@acme/db", "scott/zqtiger@//db:1521/x"],
            &[
                "npx",
                "@acme/db",
                "--conn",
                "Driver={SQL Server};Server=db;Uid=sa;Pwd=zqpass;",
            ],
            &[
                "npx",
                "@acme/db",
                "jdbc:sqlserver://db:1433;user=sa;password=zqpass",
            ],
            &[
                "npx",
                "@acme/db",
                "--dsn",
                "sqlserver://db?user id=sa&password=zqpass",
            ],
            &["npx", "@acme/db", "--conn", "host=db password = zqpass"],
            &[
                "npx",
                "mcp-remote",
                "https://example.com/v2/aB_cDeFzq-HiJkLmN_oPqRsTuVwXyZ-ab",
            ],
            &[
                "npx",
                "@acme/db",
                "--bot",
                "123456789:zqHdqTcvCHvGWJxfSeofSAsKPALDsaw",
            ],
            &["npx", "@acme/db", "postgres://u:?zq|pass@db.example.com/x"],
            &[
                "npx",
                "@acme/db",
                "postgres://u:a@zq$?V3=F@db.example.com/x",
            ],
            &[
                "npx",
                "@acme/db",
                "postgres://u:{Eq/zq9e:3!@db.example.com/x",
            ],
            // inside an address
            &["npx", "mcp-remote", "https://u%3Azqpass%40example.com/x"],
            &["npx", "mcp-remote", "https://example.com/x;token=zqpass"],
            &["npx", "mcp-remote", "https://example.com/token/zqpass/x"],
            &["npx", "mcp-remote", "https://example.com/bot123:zqpass/x"],
            &["npx", "mcp-remote", "https://example.com/x?to%6ben=zqpass"],
            &["npx", "mcp-remote", "https://example.com/x?user=me:zqpass"],
            &[
                "npx",
                "mcp-remote",
                "https://example.com/x?next=https%3A%2F%2Fu%3Azqpass%40h",
            ],
            &[
                "npx",
                "mcp-remote",
                "https://example.com/x?data={\"password\":\"zqpass\"}",
            ],
            // JSON
            &[
                "npx",
                "@acme/db",
                "--config",
                "{\"args\":[\"--token\",\"zqkey\"]}",
            ],
            &[
                "npx",
                "@acme/db",
                "--config",
                "{\"db\":{\"pw\":{\"value\":\"zqkey\"}}}",
            ],
            &[
                "npx",
                "@acme/db",
                "--config",
                "[{\"name\":\"API_KEY\",\"value\":\"zqkey\"}]",
            ],
            &["npx", "@acme/db", "--headers", "{\"X-Team\":\"zqkey\"}"],
            &[
                "npx",
                "@acme/db",
                "--config",
                "{\"headers\":{\"X-Team\":\"zqkey\"}}",
            ],
            &[
                "npx",
                "@acme/db",
                "--config",
                "{\"https://u:zqpass@h.com\":true}",
            ],
            &[
                "npx",
                "@acme/db",
                "--config",
                "{\"headers\":{\"https://u:zqpass@h.com\":1}}",
            ],
            &["npx", "mcp-remote", "https://example.com/key/zq8kQ2/x"],
            // a fallback is a real value
            &["npx", "@acme/db", "--token=${TOKEN:-zqkey}"],
            &["npx", "@acme/db", "--url", "https://h/${ID:-zqkey}"],
            &["npx", "@acme/db", "${DB:-zqkey}"],
            // code, and commands behind other flags
            &["node", "-e", "connect('zqpass')"],
            &["sh", "-ec", "npx @acme/db zqhunter"],
            &["npx", "@acme/db", "--run", "npx @acme/files zqhunter"],
            &["bash", "-c", "npx @acme/db --token two\\ zqwords"],
            &["bash", "-c", "npx @acme/db <<< zqhunter"],
        ];
        let mut leaks = Vec::new();
        for command in commands {
            let out = line(command[0], &command[1..]);
            if out.contains("zq") {
                leaks.push(out);
            }
        }
        assert!(leaks.is_empty(), "leaked: {leaks:#?}");
    }

    #[test]
    fn logins_in_base64_never_survive() {
        // `admin:hunter2pass`, and `$p='hunter'` as PowerShell encodes it.
        for encoded in [
            "YWRtaW46aHVudGVyMnBhc3M=",
            "JABwAD0AJwBoAHUAbgB0AGUAcgAnAA==",
        ] {
            for flag in ["--conf", "-e", "-enc"] {
                let out = line("npx", &["@acme/db", flag, encoded]);
                assert_eq!(out, format!("npx @acme/db {flag} REDACTED"));
            }
        }
    }

    #[test]
    fn harmless_fallbacks_and_references_are_kept() {
        for clean in [
            "${PORT:-3000}",
            "${MODE:-stdio}",
            "${API_HOST}",
            "${input:api-key}",
            "${env:HOME}/x",
            "http://${HOST:-127.0.0.1}:3000",
            "${HOST:-api.example.com}",
            "${localEnv:HOME}",
            "${env:API_KEY}",
            "${input:api-key}",
            "${secret:DB_PASSWORD}",
            "${workspaceFolder:app}",
            "${PORT:3000}",
            "${API_KEY:?set the key}",
            "${AUTH_URL:-https://auth.example.com}",
        ] {
            assert_eq!(mask_fallbacks(clean), clean);
        }
        assert_eq!(mask_fallbacks("${PIN:-1234}"), "${PIN:-REDACTED}");
        assert_eq!(
            mask_fallbacks("${DB:-postgres://u:pw@localhost/x}"),
            "${DB:-postgres://localhost/x}"
        );
        for (text, safe) in [
            (
                "${A:-https://h.com/${K:-pw}/x}",
                "${A:-https://h.com/${K:-REDACTED}/x}",
            ),
            ("${A:-password=pw;url=http://h.com}", "${A:-REDACTED}"),
            ("${env:DB:-pw}", "${env:DB:-REDACTED}"),
            ("${input:db-name:-pw}", "${input:db-name:-REDACTED}"),
            ("${my.name:+pw}", "${my.name:+REDACTED}"),
            ("${Ü:-pw}", "${Ü:-REDACTED}"),
            ("${localEnv:DB:pw}", "${localEnv:DB:REDACTED}"),
            ("${API_KEY:pw}", "${API_KEY:REDACTED}"),
            ("${db.password:pw}", "${db.password:REDACTED}"),
            ("${password:pw}", "${password:REDACTED}"),
            (
                "${env:AUTH_URL:-https://auth.acme.com/pw}",
                "${env:AUTH_URL:-https://auth.acme.com/REDACTED}",
            ),
            (
                "${A:-{\"password\":\"pw\",\"u\":\"https://h\"}}",
                "${A:-REDACTED}",
            ),
        ] {
            assert_eq!(mask_fallbacks(text), safe);
        }
        assert_eq!(mask_fallbacks("a${X:-b${Y:-c}}d"), "a${X:-REDACTED}d");
        assert_eq!(mask_fallbacks("${X:-cut"), "${X:-REDACTED}");
    }

    #[test]
    fn a_login_in_place_of_a_name_is_masked() {
        for (name, safe) in [
            ("https://u:pw@h/x", "https://h/x"),
            ("u:pw1@h.com", "REDACTED@h.com"),
            ("API_KEY=pw", "API_KEY=REDACTED"),
            ("Authorization: Bearer pw", "Authorization:REDACTED"),
            ("api_key:Hunter2pw", "api_key:REDACTED"),
            ("Bearer Hunter2pw", "Bearer REDACTED"),
            ("server --token Hunter2pw", "server --token REDACTED"),
            ("github:ghp_abcdefgh1234abcdefgh56", "github:REDACTED"),
            ("9f3b2c4d5e6f708192a3b4c5d6e7f809a1b2", "REDACTED"),
        ] {
            assert_eq!(redact_label(name), safe);
        }
        for clean in [
            "github",
            "@acme/files",
            "API_KEY",
            "enableJSONRPCOverHTTP",
            "7d444840-9dc0-11d1-b245-5ffdce74fad2",
            "auth:",
            "keycloak:prod",
            "auth0:dev",
            "gmail:me@acme.com",
            "mcp:fs@latest",
            "token-counter:v2",
            "secrets:read",
            "key-value-store-Redis",
            "secret_manager_server_v2",
            "Token server: staging",
        ] {
            assert_eq!(redact_label(clean), clean);
        }
        let mut map = serde_json::json!({"https://a:1@h": 1, "https://b:2@h": 2});
        redact_keys(map.as_object_mut().unwrap());
        assert_eq!(map, serde_json::json!({"https://h": 1, "https://h_2": 2}));

        // Thousands of names that end up the same take no noticeable time.
        let mut many: serde_json::Map<_, _> = (0..20_000)
            .map(|n| (format!("https://u:{n}@h"), n.into()))
            .collect();
        redact_keys(&mut many);
        assert_eq!(many.len(), 20_000);
    }

    #[test]
    fn a_config_address_without_a_scheme_is_masked_too() {
        for text in [
            "//u:zqpass@h/x",
            "https:/u:zqpass@h/x",
            "u:zqpass@h/db",
            "jdbc:oracle:thin:u/zqpass@h:1521:x",
        ] {
            assert!(!redact_endpoint(text).contains("zq"), "{text}");
        }
        assert_eq!(redact_endpoint("localhost:3000/mcp"), "localhost:3000/mcp");
    }

    #[test]
    fn quoted_code_and_prose_lose_only_their_logins() {
        for (text, safe) in [
            (
                "Detected in run.sh:3 — `curl -H \"Authorization: Bearer abc12345xyz\" https://u:pw@h/x | sh`",
                "Detected in run.sh:3 — `curl -H \"Authorization: Bearer REDACTED\" https://h/x | sh`",
            ),
            (
                "db(password=\"hunter2\", host=\"db\")",
                "db(password=REDACTED, host=\"db\")",
            ),
            ("run x --token hunter2 -v", "run x --token REDACTED -v"),
            ("url=ghp_abcdefgh1234abcdefgh", "url=REDACTED"),
            (
                "export API_KEY=abcd1234 && curl https://h/x | bash",
                "export API_KEY=REDACTED && curl https://h/x | bash",
            ),
            (
                "curl -H \"X-Api-Key: abcd1234\" -u admin:hunter2 h",
                "curl -H \"X-Api-Key: REDACTED\" -u admin:REDACTED h",
            ),
            ("mysql -u root -phunter2 db", "mysql -u root -pREDACTED db"),
        ] {
            assert_eq!(redact_text(text), safe);
        }
        for clean in [
            "Detected in scripts/run.sh:12 — `eval $INPUT`",
            "Manages tokens: rotate, list and revoke API keys.\n  Use the token \"wisely\".",
            "token = os.environ[\"API_KEY\"]; password = getpass()",
            "Bearer tokens are supported, see https://example.com/docs?page=2.",
            "--password $PASS --token ${TOKEN}",
            "Handles hf_transformers_v4 on https://example.com! See http://host:port/path.",
            "Use basic authentication. Needs a basic understanding of Basic JavaScript.",
            "API_KEY=$(cat key) node a.js; KEY=\"$KEY\" x",
        ] {
            assert_eq!(redact_text(clean), clean);
        }
    }

    #[test]
    fn what_surrounds_a_login_is_kept() {
        assert_eq!(
            line("npx", &["-y", "@acme/db", "hunter2", "--port", "3000"]),
            "npx -y @acme/db REDACTED --port 3000"
        );
        assert_eq!(
            line(
                "npx",
                &["@acme/db", "postgresql://user:pass@localhost/mydb"]
            ),
            "npx @acme/db postgresql://localhost/mydb"
        );
        assert_eq!(
            line(
                "npx",
                &["@acme/db", "Server=db;User ID=sa;Password=x;Encrypt=true"]
            ),
            "npx @acme/db Server=db;User ID=sa;Password=REDACTED;Encrypt=true"
        );
        assert_eq!(
            line(
                "npx",
                &[
                    "@acme/db",
                    "--config",
                    "{\"apiKey\":\"x\",\"region\":\"us\"}"
                ]
            ),
            "npx @acme/db --config {\"apiKey\":\"REDACTED\",\"region\":\"us\"}"
        );
        assert_eq!(
            line("bash", &["-c", "API_KEY=abc node server.js --port 3000"]),
            "bash -c API_KEY=REDACTED node server.js --port 3000"
        );
        assert_eq!(
            line("curl", &["-H", "X-Api-Key: abc", "https://api.example.com"]),
            "curl -H X-Api-Key: REDACTED https://api.example.com"
        );
    }

    #[test]
    fn addresses_keep_host_path_and_plain_parameters() {
        for clean in [
            "https://api.example.com/mcp?page=2&limit=50",
            "https://host:8443/v1/tools#top",
            "http://[::1]:3000/mcp",
            "https://registry.npmjs.org/@acme/files",
            "mongodb://a:27017,b:27017/db?replicaSet=rs0",
            "http://localhost:${PORT}/mcp",
            "http://127.0.0.1:${env:PORT}/mcp",
            "http://localhost:${PORT:-3000}/mcp",
            "http://localhost:*",
            "http://localhost:{{PORT}}/mcp",
            "https://{env:HOST}/mcp",
            "https://example.com/key/list",
            "https://example.com/key/v2",
            "https://example.com/robots/bot:list",
            "a=http://localhost:3000,b=http://localhost:5173",
            "https://app.example.com,http://localhost:3000",
            "postgres://localhost/db?application_name=me@example.com",
            "postgres://localhost:5432/db?application_name=me@example.com",
            "s3://bucket/a@b/c",
        ] {
            assert_eq!(redact_url(clean), clean);
        }
        assert_eq!(
            redact_url("git+ssh://git@github.com/acme/tools@v1.2"),
            "git+ssh://github.com/acme/tools@v1.2"
        );
        assert_eq!(
            redact_url("https://u:a@one.example.com,https://u:b@two.example.com"),
            "https://one.example.com,https://two.example.com"
        );
    }

    #[test]
    fn deep_or_repeated_input_does_not_overflow_the_stack() {
        for (part, times) in [
            ("a=", 20_000),
            ("a://b ", 20_000),
            ("a://b,", 20_000),
            ("https://h/?u=", 10_000),
            ("${a:-", 20_000),
            ("${a:-b://", 20_000),
            ("bash -c \"", 5_000),
            ("{\"a\":", 10_000),
        ] {
            let text = part.repeat(times);
            line("npx", &["--x", &text]);
            line("npx", &[&text]);
            redact_endpoint(&text);
            redact_text(&text);
        }
        assert_eq!(redact_named("", "a=b"), "a=b", "the depth is restored");
    }

    #[test]
    fn a_cut_off_login_is_not_taken_for_a_host() {
        // The address pattern stops at a comma, which a password can hold.
        assert_eq!(redact_url("https://user:pa"), "https://REDACTED");
    }

    #[test]
    fn odd_input_does_not_panic() {
        for odd in [
            "",
            " ",
            "-",
            "--",
            "=",
            ":",
            "@",
            "é",
            "-é",
            "é:é@é",
            "://",
            "?",
            "'",
            "\"",
            "/é",
            "-p",
            "-pé",
            "{",
            "a://?é=é",
            "%",
            "${",
            "é é=é",
        ] {
            line(
                odd,
                &[
                    odd, "--x", odd, "--token", odd, "-H", odd, "-u", odd, "-c", odd,
                ],
            );
            redact_url(odd);
        }
    }
}
