//! Output dispatch — writes scan results as JSON, human-readable, or file,
//! and handles submission orchestration.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::contract::build_contract_payload;
use crate::contract_sync;
use crate::formatters::{print_human, print_overview, print_summary};
use crate::models::ScanReport;
use crate::submit::{
    load_auth_config, submit_contract_payload, AuthConfig, DEFAULT_PRODUCTION_ENDPOINT,
};

pub fn emit(
    report: &ScanReport,
    scan_duration_ms: u64,
    json_output: bool,
    out: &Option<Option<PathBuf>>,
    summary: bool,
    full: bool,
    cmd_name: &str,
) {
    if json_output {
        let payload = build_contract_payload(report, scan_duration_ms);
        match serde_json::to_string_pretty(&payload) {
            Ok(json) => println!("{json}"),
            Err(e) => eprintln!("Error serializing contract payload: {e}"),
        }
    } else if summary {
        print_summary(report, cmd_name);
    } else if full {
        print_human(report, cmd_name);
    } else {
        print_overview(report, cmd_name);
    }

    if let Some(maybe_path) = out {
        write_json_report(report, scan_duration_ms, maybe_path);
    }
}

pub(crate) fn write_json_report(
    report: &ScanReport,
    scan_duration_ms: u64,
    maybe_path: &Option<PathBuf>,
) {
    let dest = report_destination(maybe_path.as_deref(), "vettd-report.json");
    let payload = build_contract_payload(report, scan_duration_ms);
    match serde_json::to_string_pretty(&payload) {
        Ok(json) => match write_report_file(&dest, &json) {
            Ok(()) => eprintln!("Report written to {}", dest.display()),
            Err(e) => eprintln!("Error: {e}"),
        },
        Err(e) => eprintln!("Error serializing contract payload: {e}"),
    }
}

/// Where a report goes for `--out [PATH]` (or the interactive save prompt).
///
/// No path means `default_name` in the current folder. A path to an existing
/// folder means `default_name` inside it: people pass a folder when they are
/// unsure whether `--out` wants a folder or a file, and writing there is what
/// they meant (#180). Any other path is used as the file name.
pub(crate) fn report_destination(path: Option<&Path>, default_name: &str) -> PathBuf {
    match path {
        None => PathBuf::from(default_name),
        Some(p) if p.is_dir() => p.join(default_name),
        Some(p) => p.to_path_buf(),
    }
}

/// Write a report file, turning the common OS errors into a message that
/// says what to change instead of a bare "No such file or directory".
pub(crate) fn write_report_file(dest: &Path, json: &str) -> Result<(), String> {
    fs::write(dest, json).map_err(|e| {
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let hint = match e.kind() {
            ErrorKind::NotFound => format!(
                "the folder {} does not exist. Create it first or pick another path.",
                parent.display()
            ),
            ErrorKind::PermissionDenied => format!(
                "permission denied. Pick a path in a folder you can write to, such as {}.",
                Path::new(".")
                    .join(dest.file_name().unwrap_or_default())
                    .display()
            ),
            _ => e.to_string(),
        };
        format!("could not write report to {}: {hint}", dest.display())
    })
}

/// Resolve auth (from flags + config file).
///
/// When `submit_flag` contains an explicit URL (i.e. `--submit <URL>`), that URL is
/// validated via [`crate::network::ensure_endpoint_allowed`] and `allow_public`
/// controls whether public (non-local) hosts are permitted.
///
/// When the endpoint comes from the saved config file or the built-in default
/// (no explicit URL flag), it is assumed the user already opted in when they
/// ran `vettd auth` or `vettd setup`, so public hosts are allowed without
/// requiring the flag again.
pub fn resolve_submit_auth(
    submit_flag: &Option<Option<String>>,
    api_key_flag: Option<&str>,
    allow_public: bool,
) -> Result<AuthConfig, String> {
    let saved = load_auth_config();

    let endpoint = match submit_flag {
        Some(Some(url)) => {
            // Explicit URL supplied via --submit <URL> — enforce the flag.
            // The public-host error itself names --allow-public-endpoint;
            // other rejections (bad scheme, userinfo) must not suggest it.
            crate::network::ensure_endpoint_allowed(url, allow_public)?;
            url.clone()
        }
        _ => {
            // From saved config or built-in default — trust the prior opt-in;
            // still validate scheme/hostname format for defence in depth.
            let ep = saved
                .as_ref()
                .map(|c| c.endpoint.clone())
                .unwrap_or_else(|| DEFAULT_PRODUCTION_ENDPOINT.to_string());
            crate::network::ensure_endpoint_allowed(&ep, true)
                .map_err(|e| format!("Saved endpoint is invalid: {e}"))?;
            ep
        }
    };

    let api_key = match api_key_flag {
        Some(k) => k.to_string(),
        None => match saved.as_ref().map(|c| c.api_key.clone()) {
            Some(k) => k,
            None => return Err(
                "No API key provided. Pass --api-key for automation or run `vettd auth` to save credentials.".to_string(),
            ),
        },
    };

    Ok(AuthConfig { endpoint, api_key })
}

fn preflight_submission(auth: &AuthConfig) -> Result<(), String> {
    match contract_sync::sync_contract(&auth.endpoint) {
        Ok(result) => {
            if result.was_updated {
                eprintln!("  Contract cache updated to v{}.", result.remote_version);
            }
            if !result.compiled_matches {
                return Err(format!(
                    "Contract mismatch: server expects v{}, this build produces v{}.\nRun `vettd update` to get a compatible version.",
                    result.remote_version,
                    contract_sync::COMPILED_CONTRACT_VERSION
                ));
            }
            Ok(())
        }
        Err(contract_sync::SyncError::Unreachable(msg)) => Err(format!(
            "Cannot reach contract endpoint to verify compatibility: {msg}\n\
             Refusing to submit credentials to an unverified endpoint."
        )),
        Err(contract_sync::SyncError::ServerError(msg)) => Err(format!(
            "Contract endpoint returned an error: {msg}\n\
             Refusing to submit credentials until the endpoint can be verified."
        )),
    }
}

/// Host only: terminals linkify full URLs, and the POST-only ingest route
/// answers a browser GET with 405 (#259).
fn submit_status_line(endpoint: &str) -> String {
    format!(
        "Submitting scan to {}...",
        crate::network::endpoint_display_host(endpoint)
    )
}

/// POST the payload using the resolved auth config.
pub fn do_submit(payload_json: &str, auth: &AuthConfig) -> Result<(), String> {
    preflight_submission(auth)?;
    eprintln!("{}", submit_status_line(&auth.endpoint));
    match submit_contract_payload(payload_json, auth) {
        Ok(()) => Ok(()),
        Err(e) => Err(format!("Submission failed: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- --out destinations and write errors (#180) ----

    #[test]
    fn report_destination_handles_none_folder_and_file() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            report_destination(None, "vettd-contract.json"),
            PathBuf::from("vettd-contract.json")
        );
        // A folder is where the user wants the report, not a file name: the
        // old code passed it to fs::write and showed "Is a directory".
        assert_eq!(
            report_destination(Some(tmp.path()), "vettd-contract.json"),
            tmp.path().join("vettd-contract.json")
        );
        let file = tmp.path().join("r.json");
        assert_eq!(report_destination(Some(&file), "vettd-contract.json"), file);
    }

    #[test]
    fn write_report_file_names_the_missing_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("no-such-folder").join("r.json");
        let err = write_report_file(&dest, "{}").unwrap_err();
        assert!(err.contains("does not exist"), "{err}");
        assert!(
            err.contains(&tmp.path().join("no-such-folder").display().to_string()),
            "{err}"
        );
    }

    #[test]
    fn write_report_file_writes_the_json() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("r.json");
        write_report_file(&dest, "{\"fixture\":true}").unwrap();
        assert_eq!(fs::read_to_string(dest).unwrap(), "{\"fixture\":true}");
    }

    #[test]
    fn resolve_submit_auth_explicit_public_url_blocked_by_default() {
        let submit_flag = Some(Some("https://example.com/api".to_string()));
        let result = resolve_submit_auth(&submit_flag, Some("ah_test"), false);
        assert!(
            result.is_err(),
            "public URL without --allow-public-endpoint should be rejected"
        );
        let msg = result.unwrap_err();
        assert!(
            msg.contains("allow-public-endpoint"),
            "error should mention --allow-public-endpoint, got: {msg}"
        );
    }

    #[test]
    fn resolve_submit_auth_explicit_public_url_allowed_with_flag() {
        let submit_flag = Some(Some("https://example.com/api".to_string()));
        let result = resolve_submit_auth(&submit_flag, Some("ah_test"), true);
        assert!(
            result.is_ok(),
            "public URL with allow_public=true should pass"
        );
        assert_eq!(result.unwrap().endpoint, "https://example.com/api");
    }

    #[test]
    fn resolve_submit_auth_explicit_local_url_always_allowed() {
        let submit_flag = Some(Some("http://localhost:8080/ingest".to_string()));
        let result = resolve_submit_auth(&submit_flag, Some("ah_test"), false);
        assert!(result.is_ok(), "local URL should pass without flag");
    }

    #[test]
    fn submit_status_line_shows_host_not_ingest_url() {
        // #259: a linkified ingest URL sends users to a 405.
        assert_eq!(
            submit_status_line("https://vettd.agentichighway.ai/api/scans/ingest"),
            "Submitting scan to vettd.agentichighway.ai..."
        );
        assert_eq!(
            submit_status_line("http://localhost:3000/api/scans/ingest"),
            "Submitting scan to localhost:3000..."
        );
    }
}
