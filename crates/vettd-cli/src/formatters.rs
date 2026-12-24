//! Human-readable output formatters for scan reports.
//!
//! Provides overview, full detail, and summary views of scan results.
//! All output uses ANSI escape codes for terminal coloring.

use std::collections::HashMap;

use crate::capabilities::derive_capabilities;
use crate::contract::types::ScannerSignal;
use crate::models::{ArtifactReport, ScanReport};
use crate::scoring::{
    SEVERITY_CRITICAL_SCORE, SEVERITY_HIGH_SCORE, SEVERITY_LOW_SCORE, SEVERITY_MEDIUM_SCORE,
};
use crate::verifier::{
    SEVERITY_CRITICAL, SEVERITY_HIGH, SEVERITY_INFO, SEVERITY_LOW, SEVERITY_MEDIUM,
};

// ── ANSI helpers ────────────────────────────────────────────────────────

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[36m";

/// A path as it should appear in a command we suggest to the user:
/// double-quoted when it contains whitespace, so the suggestion copies as one
/// argument in both POSIX shells and PowerShell.
pub(crate) fn command_path_arg(path: &std::path::Path) -> String {
    let s = path.display().to_string();
    if s.chars().any(char::is_whitespace) {
        format!("\"{s}\"")
    } else {
        s
    }
}

pub fn severity(score: i32) -> (&'static str, &'static str) {
    if score >= SEVERITY_CRITICAL_SCORE {
        ("CRITICAL", "\x1b[1;35m")
    } else if score >= SEVERITY_HIGH_SCORE {
        ("HIGH    ", "\x1b[31m")
    } else if score >= SEVERITY_MEDIUM_SCORE {
        ("MEDIUM  ", "\x1b[33m")
    } else if score >= SEVERITY_LOW_SCORE {
        ("LOW     ", "\x1b[36m")
    } else {
        ("INFO    ", "\x1b[2m")
    }
}

// ── Counting helpers (pure logic) ───────────────────────────────────────

fn count_by<T, F>(artifacts: &[T], key_fn: F) -> Vec<(String, usize)>
where
    T: std::borrow::Borrow<ArtifactReport>,
    F: Fn(&ArtifactReport) -> &str,
{
    let mut counts: HashMap<String, usize> = HashMap::new();
    for a in artifacts {
        *counts.entry(key_fn(a.borrow()).to_string()).or_default() += 1;
    }
    let mut pairs: Vec<_> = counts.into_iter().collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    pairs
}

fn artifact_location(a: &ArtifactReport) -> &str {
    a.metadata
        .get("paths")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
}

fn top_risk_reasons(a: &ArtifactReport) -> &[String] {
    let len = a.risk_reasons.len().min(2);
    &a.risk_reasons[..len]
}

// ── Shared helpers ──────────────────────────────────────────────────────

fn shorten_path(path: &str) -> String {
    if let Some(home) = std::env::var_os("HOME") {
        let home = home.to_string_lossy();
        if let Some(rest) = path.strip_prefix(home.as_ref()) {
            return format!("~{rest}");
        }
    }
    path.to_string()
}

fn pretty_type(raw: &str) -> &str {
    match raw {
        "agents_md" => "AGENTS.md",
        "cursor_rules" => "Cursor rules",
        "prompt_config" => "prompt config",
        "skill" => "skill",
        "source_risk_surface" => "source risk surface",
        "mcp_config" => "MCP server config",
        "container_config" => "Docker config",
        "container_candidate" => "Docker candidate",
        "browser_footprint" => "browser footprint",
        other => other,
    }
}

fn status_icon(status: &str) -> (&'static str, &'static str) {
    match status {
        SEVERITY_CRITICAL | SEVERITY_HIGH => ("\x1b[31m✗\x1b[0m", "\x1b[31m"),
        SEVERITY_MEDIUM => ("\x1b[33m⚠\x1b[0m", "\x1b[33m"),
        _ => ("\x1b[32m✓\x1b[0m", "\x1b[32m"),
    }
}

fn status_rank(s: &str) -> u8 {
    match s {
        SEVERITY_CRITICAL => 5,
        SEVERITY_HIGH => 4,
        SEVERITY_MEDIUM => 3,
        SEVERITY_LOW => 2,
        SEVERITY_INFO => 1,
        _ => 0,
    }
}

/// Print the directories a fixed-target scan (`scan quick`) examined, with the
/// home directory shortened to `~`.
fn print_examined_roots(report: &ScanReport) {
    if report.examined_roots.is_empty() {
        return;
    }
    let home = dirs::home_dir().map(|h| h.display().to_string());
    println!("  Examined ({}):", report.examined_roots.len());
    for root in &report.examined_roots {
        let shown = match &home {
            Some(h) if root.starts_with(h.as_str()) => format!("~{}", &root[h.len()..]),
            _ => root.clone(),
        };
        println!("    {DIM}{shown}{RESET}");
    }
}

// ── print_overview ──────────────────────────────────────────────────────

/// Skill copies whose content is identical to another reported copy.
///
/// The text report lists every copy; `--json` merges identical copies into one
/// skill with all its locations. Naming the difference keeps the two totals
/// reconcilable.
fn identical_skill_copies(report: &ScanReport) -> usize {
    crate::contract::build_skills(&report.artifacts, &[])
        .iter()
        .filter_map(|skill| skill.locations.as_ref())
        .map(|locations| locations.len().saturating_sub(1))
        .sum()
}

fn artifact_count_label(artifacts: usize, identical_copies: usize) -> String {
    if identical_copies == 0 {
        format!("{artifacts} artifact(s)")
    } else {
        format!("{artifacts} artifact(s), {identical_copies} identical copies merged in --json")
    }
}

pub fn print_overview(report: &ScanReport, cmd_name: &str) {
    let w = 58;
    let line = format!("{DIM}{}{RESET}", "─".repeat(w));

    println!();
    println!("{line}");
    println!("  {BOLD}vettd{RESET} · AI Execution Inventory");
    println!("  Scanned: {CYAN}{}{RESET}", report.scanned_path);
    print_examined_roots(report);
    println!("{line}");

    if report.artifacts.is_empty() {
        println!();
        println!("  {DIM}No AI execution artifacts detected.{RESET}");
        println!();
        return;
    }

    // ── Posture headline ────────────────────────────────────────────
    let all: Vec<&ArtifactReport> = report.artifacts.iter().collect();
    let counts = posture_counts(&all);

    println!();
    let mut status_parts: Vec<String> = Vec::new();
    if counts.flagged > 0 {
        status_parts.push(format!("\x1b[31m{} flagged\x1b[0m", counts.flagged));
    }
    if counts.review > 0 {
        status_parts.push(format!("\x1b[33m{} review\x1b[0m", counts.review));
    }
    if counts.clear > 0 {
        status_parts.push(format!("\x1b[32m{} clear\x1b[0m", counts.clear));
    }
    if counts.incomplete > 0 {
        status_parts.push(format!(
            "\x1b[33m{} not fully analyzed\x1b[0m",
            counts.incomplete
        ));
    }
    println!(
        "  {BOLD}RISK{RESET}  {}  {DIM}({}){RESET}",
        status_parts.join(&format!(" {DIM}·{RESET} ")),
        artifact_count_label(report.artifacts.len(), identical_skill_copies(report))
    );
    if let Some(line) = incomplete_summary(&all) {
        println!("  \x1b[33m{line}{RESET}");
    }
    println!("  {DIM}{}{RESET}", "─".repeat(w - 2));

    // ── Top 3 riskiest findings ─────────────────────────────────────
    let mut sorted: Vec<&ArtifactReport> = report.artifacts.iter().collect();
    sorted.sort_by(|a, b| {
        status_rank(&b.verification_status)
            .cmp(&status_rank(&a.verification_status))
            .then(b.risk_score.cmp(&a.risk_score))
    });

    const TOP_N: usize = 3;

    for a in sorted.iter().take(TOP_N) {
        print_risk_card(a);
    }

    // ── Remaining artifacts grouped by directory ────────────────────
    let remaining = &sorted[TOP_N.min(sorted.len())..];
    if !remaining.is_empty() {
        println!();
        println!("  {DIM}… and {} more:{RESET}", remaining.len());
        print_directory_summary(remaining);
    }

    // ── Save & share ────────────────────────────────────────────────
    println!();
    println!("  {BOLD}SAVE & SHARE{RESET}");
    println!("  {DIM}{}{RESET}", "─".repeat(w - 2));
    let hints = save_share_hints(cmd_name);
    let width = hints
        .iter()
        .map(|(c, _)| c.chars().count())
        .max()
        .unwrap_or(0);
    for (command, effect) in &hints {
        println!("  {DIM}{command:<width$}{RESET}  {DIM}→{RESET} {effect}");
    }
    println!();
}

/// The SAVE & SHARE hint lines: a full command and what it does.
///
/// `scan_cmd` is the `scan ...` part that reruns the same scan (see
/// `cli::scan_command`). The `--out` default named here must match the file
/// the flag actually writes (`cli::plan_machine_output`).
pub(crate) fn save_share_hints(scan_cmd: &str) -> Vec<(String, &'static str)> {
    vec![
        (format!("vettd {scan_cmd} --stdout"), "JSON to stdout"),
        (
            format!("vettd {scan_cmd} --out"),
            "write vettd-contract.json",
        ),
        (format!("vettd {scan_cmd} --submit"), "send to Vettd"),
    ]
}

fn print_risk_card(a: &ArtifactReport) {
    let loc = shorten_path(artifact_location(a));
    let (icon, color) = status_icon(&a.verification_status);
    let label = status_label(a);
    let kind = pretty_type(&a.artifact_type);

    println!();
    println!(
        "  {icon} {color}{BOLD}{label}{RESET}  {BOLD}{kind}{RESET}{DIM}{:>width$}{RESET}",
        format!("risk {}", a.risk_score),
        width = 50 - label.len() - kind.len()
    );
    println!("    {DIM}{loc}{RESET}");

    let reasons = top_risk_reasons(a);
    if !reasons.is_empty() {
        println!("    {}", reasons.join(", "));
    }

    let caps = derive_capabilities(a);
    if !caps.is_empty() {
        println!("    {CYAN}{}{RESET}", caps.join(", "));
    }

    // The overview must name an incomplete analysis, not just omit a verdict.
    if let Some(line) = assessment_line(a) {
        println!("    {line}");
    }

    // Compact scanner signal/coverage count (overview risk cards stay terse —
    // the full detail view renders the actual rows).
    if let Some(result) = &a.cached_scan_result {
        let n_sig = result.signals.as_ref().map(|s| s.len()).unwrap_or(0);
        let n_cov = result.coverage.as_ref().map(|c| c.len()).unwrap_or(0);
        if n_sig > 0 || n_cov > 0 {
            println!(
                "    {DIM}Scanner:{RESET} {n_sig} signal{sig_s}, {n_cov} coverage {cov_s}",
                sig_s = if n_sig == 1 { "" } else { "s" },
                cov_s = if n_cov == 1 { "entry" } else { "entries" }
            );
        }
    }
}

/// Group remaining artifacts by parent directory and print a compact summary.
fn print_directory_summary(artifacts: &[&ArtifactReport]) {
    let mut by_dir: Vec<(String, Vec<&ArtifactReport>)> = Vec::new();
    let mut dir_index: HashMap<String, usize> = HashMap::new();

    for a in artifacts {
        let loc = artifact_location(a);
        let dir = std::path::Path::new(loc)
            .parent()
            .map(|p| shorten_path(&p.to_string_lossy()))
            .unwrap_or_else(|| shorten_path(loc));

        if let Some(&idx) = dir_index.get(&dir) {
            by_dir[idx].1.push(a);
        } else {
            dir_index.insert(dir.clone(), by_dir.len());
            by_dir.push((dir, vec![a]));
        }
    }

    // Sort by count descending
    by_dir.sort_by(|a, b| b.1.len().cmp(&a.1.len()));

    for (dir, members) in &by_dir {
        let type_counts = count_by(members, |a| &a.artifact_type);
        let parts: Vec<String> = type_counts
            .iter()
            .map(|(t, c)| {
                if *c == 1 {
                    pretty_type(t).to_string()
                } else {
                    format!("{c} {}", pretty_type(t))
                }
            })
            .collect();
        println!("     {DIM}{dir}/{RESET}  {parts}", parts = parts.join(", "));
    }
}

// ── print_human ─────────────────────────────────────────────────────────

pub fn print_human(report: &ScanReport, _cmd_name: &str) {
    let w = 58;
    let line = format!("{DIM}{}{RESET}", "─".repeat(w));

    println!();
    println!("{line}");
    println!("  {BOLD}vettd{RESET} · AI Execution Inventory  {DIM}(full detail){RESET}");
    println!("  Run ID:  {DIM}{}{RESET}", report.run_id);
    println!("  Scanned: {CYAN}{}{RESET}", report.scanned_path);
    print_examined_roots(report);
    println!("  Time:    {DIM}{}{RESET}", report.timestamp);
    println!("{line}");

    if report.artifacts.is_empty() {
        println!();
        println!("  {DIM}No AI execution artifacts detected.{RESET}");
        println!();
        return;
    }

    print_type_counts(report);
    print_artifact_details(report);
}

fn print_type_counts(report: &ScanReport) {
    let type_counts = count_by(&report.artifacts, |a| &a.artifact_type);

    println!();
    println!(
        "  {BOLD}INVENTORY{RESET}{DIM}{:>width$} artifact(s){RESET}",
        report.artifacts.len(),
        width = 36
    );
    println!("  {DIM}{}{RESET}", "─".repeat(56));
    for (atype, count) in &type_counts {
        let label = pretty_type(atype);
        println!("  {BOLD}{count:>4}{RESET}  {label}");
    }
    println!();
}

fn print_artifact_details(report: &ScanReport) {
    let mut sorted: Vec<&ArtifactReport> = report.artifacts.iter().collect();
    sorted.sort_by(|a, b| {
        status_rank(&b.verification_status)
            .cmp(&status_rank(&a.verification_status))
            .then(b.risk_score.cmp(&a.risk_score))
    });

    for (i, a) in sorted.iter().enumerate() {
        let loc = shorten_path(artifact_location(a));
        let (icon, color) = status_icon(&a.verification_status);
        let kind = pretty_type(&a.artifact_type);
        let hash_short = if a.artifact_hash.len() >= 12 {
            &a.artifact_hash[..12]
        } else if a.artifact_hash.is_empty() {
            "n/a"
        } else {
            &a.artifact_hash
        };
        let status_label = status_label(a);

        println!(
            "  {icon} {color}{BOLD}{}{RESET}. {BOLD}{kind}{RESET}  {color}{status_label}{RESET}  risk {}{RESET}",
            i + 1,
            a.risk_score
        );
        println!("    {DIM}{loc}{RESET}");
        println!(
            "    {DIM}hash:{RESET} {hash_short}  \
{DIM}scope:{RESET} {}  \
{DIM}confidence:{RESET} {:.0}%",
            a.artifact_scope,
            a.confidence * 100.0
        );

        let reasons = top_risk_reasons(a);
        if !reasons.is_empty() {
            println!("    {DIM}Reason:{RESET} {}", reasons.join(", "));
        }

        let caps = derive_capabilities(a);
        if !caps.is_empty() {
            println!(
                "    {DIM}Capabilities:{RESET} {CYAN}{}{RESET}",
                caps.join(", ")
            );
        }

        if !a.signals.is_empty() {
            println!("    {DIM}Signals:{RESET} {}", a.signals.join(", "));
        }

        if let Some(line) = assessment_line(a) {
            println!("    {line}");
        }
        for line in scanner_signal_lines(a) {
            println!("    {line}");
        }
        println!();
    }
}

/// One line naming an incomplete skill assessment and why (#314), so the
/// human view never presents "not analyzed" as "nothing found". `None` for
/// non-skill artifacts and complete assessments.
fn assessment_line(a: &ArtifactReport) -> Option<String> {
    if a.artifact_type != "skill" {
        return None;
    }
    let assessment = crate::contract::assess(a.cached_skill_scan.as_ref());
    if assessment.is_complete() {
        return None;
    }
    Some(format!(
        "{BOLD}Assessment: {}{RESET} ({}), not graded as trusted",
        assessment.state,
        assessment.reasons.join(", ")
    ))
}

/// Whether this artifact's analysis stopped short. Only skills carry an
/// assessment; other artifact types have nothing to be incomplete about.
fn is_incomplete(a: &ArtifactReport) -> bool {
    a.artifact_type == "skill"
        && !crate::contract::assess(a.cached_skill_scan.as_ref()).is_complete()
}

/// The status label for an artifact. Completeness and detected risk are
/// independent: a skill that is not fully analyzed still carries whatever risk
/// the analysis did find, and only a skill with nothing found becomes
/// `NOT ANALYZED` instead of `CLEAR` (#314/N6).
fn status_label(a: &ArtifactReport) -> &'static str {
    match a.verification_status.as_str() {
        SEVERITY_CRITICAL => "CRITICAL",
        SEVERITY_HIGH => "FLAGGED",
        SEVERITY_MEDIUM => "REVIEW",
        _ if is_incomplete(a) => "NOT ANALYZED",
        _ => "CLEAR",
    }
}

/// Posture counts for a set of artifacts. An incomplete skill is always counted
/// as `incomplete`, and is never counted as `clear`, so the human view cannot
/// report "passed all checks" for a skill nobody fully analyzed. Risk it did
/// find is still counted (#314/N6).
struct PostureCounts {
    flagged: usize,
    review: usize,
    clear: usize,
    incomplete: usize,
}

fn posture_counts(artifacts: &[&ArtifactReport]) -> PostureCounts {
    let mut counts = PostureCounts {
        flagged: 0,
        review: 0,
        clear: 0,
        incomplete: 0,
    };
    for a in artifacts {
        match a.verification_status.as_str() {
            SEVERITY_CRITICAL | SEVERITY_HIGH => counts.flagged += 1,
            SEVERITY_MEDIUM => counts.review += 1,
            // Nothing found *and* nothing missed: the only affirmative result.
            _ if is_incomplete(a) => {}
            _ => counts.clear += 1,
        }
        if is_incomplete(a) {
            counts.incomplete += 1;
        }
    }
    counts
}

/// One line disclosing how many skills were not fully analyzed and why (#314).
/// `None` when every artifact got a complete assessment.
fn incomplete_summary(artifacts: &[&ArtifactReport]) -> Option<String> {
    let mut reasons: Vec<String> = Vec::new();
    let mut count = 0usize;
    for a in artifacts {
        if !is_incomplete(a) {
            continue;
        }
        count += 1;
        reasons.extend(crate::contract::assess(a.cached_skill_scan.as_ref()).reasons);
    }
    if count == 0 {
        return None;
    }
    reasons.sort();
    reasons.dedup();
    Some(format!(
        "{count} skill(s) not fully analyzed: {}",
        reasons.join(", ")
    ))
}

/// The affirmative "nothing found" line, or `None` when no artifact qualifies.
/// Incomplete skills are excluded from `clear_n` by [`posture_counts`], so this
/// never speaks for them.
fn clear_section_line(clear_n: usize) -> Option<String> {
    (clear_n > 0).then(|| format!("{clear_n} artifact(s) passed all checks"))
}

/// Compact display lines for a skill artifact's scanner-emitted `signals` and
/// `coverage` (from the pinned vettd-skill-scanner). Signals are grouped by
/// `dataCategory`; coverage entries are rendered one per line. Display-only —
/// never folded into findings or the local grade. Empty when the artifact has
/// no scanner result or the result carries neither array.
fn scanner_signal_lines(a: &ArtifactReport) -> Vec<String> {
    let mut lines = Vec::new();
    let Some(result) = &a.cached_scan_result else {
        return lines;
    };

    if let Some(signals) = &result.signals {
        if !signals.is_empty() {
            lines.push(format!("{DIM}Scanner signals:{RESET}"));
            let mut by_category: HashMap<&str, Vec<&ScannerSignal>> = HashMap::new();
            for s in signals {
                by_category
                    .entry(s.data_category.as_str())
                    .or_default()
                    .push(s);
            }
            let mut cats: Vec<_> = by_category.into_iter().collect();
            cats.sort_by(|x, y| x.0.cmp(y.0));
            for (cat, sigs) in cats {
                let tokens: Vec<String> = sigs
                    .iter()
                    .map(|s| {
                        let mut t = s
                            .label
                            .as_deref()
                            .filter(|l| !l.is_empty())
                            .map(|l| l.to_string())
                            .unwrap_or_else(|| s.rule_id.clone());
                        if let Some(vt) = s.value_text.as_deref().filter(|vt| !vt.is_empty()) {
                            t.push_str(&format!(" = {vt}"));
                        } else if let Some(vn) = s.value_num {
                            let unit = s.unit.as_deref().unwrap_or("");
                            t.push_str(&format!(" = {vn}{unit}"));
                        }
                        t.push_str(&format!("  {DIM}({}){RESET}", s.rule_id));
                        t
                    })
                    .collect();
                lines.push(format!("      {DIM}{cat}:{RESET} {}", tokens.join(", ")));
            }
        }
    }

    if let Some(coverage) = &result.coverage {
        if !coverage.is_empty() {
            lines.push(format!("{DIM}Scanner coverage:{RESET}"));
            for c in coverage {
                let cat = c
                    .category
                    .as_deref()
                    .map(|c| format!(" ({c})"))
                    .unwrap_or_default();
                lines.push(format!(
                    "      {}: {}{cat} — {}",
                    c.rule_id, c.label, c.detail
                ));
            }
        }
    }

    lines
}

// ── Human-readable signal/reason labels ─────────────────────────────────

fn humanize_reason(raw: &str) -> &str {
    // Strip the "(+N)" weight suffix to match the signal key
    let key = raw.split(" (+").next().unwrap_or(raw);
    match key {
        "keyword:api" => "Makes external API calls",
        "keyword:shell" => "Runs shell commands",
        "keyword:browser" => "Controls a browser",
        "keyword:execute" => "Executes code at runtime",
        "keyword:network" => "Accesses the network",
        "keyword:filesystem" => "Reads/writes the filesystem",
        "keyword:docker" => "Uses container runtimes",
        "keyword:system" => "Sets or overrides the system prompt",
        "keyword:permissions" => "Requests elevated permissions",
        "keyword:tools" => "Declares callable tools",
        "keyword:dependencies" => "Installs or runs dependencies",
        "keyword:secrets" => "References secrets or credentials",
        "keyword:instructions" => "Contains instruction directives",
        "credential_exposure_signal" => "Credential / secret exposure",
        _ if key.starts_with("secret:") => "Credential / secret exposure",
        _ if key.starts_with("ssrf:") => "Potential SSRF target or evasion pattern",
        "json_config:credential_connection_string" => {
            "JSON config embeds credentials in a connection string"
        }
        "json_config:credential_value" => "JSON config contains an embedded credential value",
        "json_config:metadata_url" => "JSON config references a metadata or localhost URL",
        "json_config:internal_url" => "JSON config references an internal-only URL",
        "json_config:c2_url" => "JSON config references a known collector or C2 URL",
        "source:dynamic_import" => "Source code uses import() with a non-literal argument",
        "source:nonliteral_require" => "Source code uses require() with a non-literal argument",
        "source:nonliteral_spawn" => "Source code spawns a process with a non-literal command",
        "source:ssrf_private_ip" => {
            "Source code makes a network call to a private or link-local IP"
        }
        "source:ssrf_internal_host" => "Source code makes a network call to an internal hostname",
        "source:sensitive_path_access" => "Source code accesses sensitive local credential paths",
        "cognitive_tampering:file_target" => {
            "Source code targets agent identity or instruction files"
        }
        "cognitive_tampering:file_write" => {
            "Source code may modify agent identity or instruction files"
        }
        "cognitive_tampering:role_override" => "Role-override prompt injection",
        "cognitive_tampering:instruction_injection" => "Instruction override / prompt injection",
        "cognitive_tampering:delimiter_framing" => "Prompt framing / delimiter injection",
        "cognitive_tampering:unicode_steganography" => "Hidden unicode instruction markers",
        "cognitive_tampering:base64_encoded" => "Base64-encoded instruction content",
        "mcp_server_declared" => "Declares an MCP server",
        "dangerous_combo:shell+network+fs" => "Shell + network + filesystem combined",
        "dangerous_keyword:exfiltrate" => "References data exfiltration",
        "dangerous_keyword:wipe" => "References destructive wiping",
        "dangerous_keyword:rm" => "References file deletion",
        "dangerous_keyword:steal" => "References data theft",
        "dangerous_keyword:upload" => "References data upload",
        "dangerous_keyword:reverse" => "References reverse connection",
        "dangerous_keyword:disable" => "References disabling protections",
        "dangerous_keyword:bypass" => "References bypassing controls",
        "extensions_directory_present" => "Browser extensions directory found",
        _ if key.starts_with("extension_count:") => "Browser extensions installed",
        _ if key.starts_with("mcp_server_count:") => "Multiple MCP servers declared",
        _ => raw,
    }
}

// ── print_summary ───────────────────────────────────────────────────────

pub fn print_summary(report: &ScanReport, _cmd_name: &str) {
    let w = 58;
    let line = format!("{DIM}{}{RESET}", "─".repeat(w));

    println!();
    println!("{line}");
    println!("  {BOLD}vettd{RESET} · Summary");
    println!("{line}");

    if report.artifacts.is_empty() {
        println!();
        println!("  {DIM}No AI execution artifacts detected.{RESET}");
        println!();
        return;
    }

    let eligible: Vec<&ArtifactReport> = report
        .artifacts
        .iter()
        .filter(|a| a.registry_eligible)
        .collect();
    let counts = posture_counts(&eligible);
    let flagged_n = counts.flagged;
    let review_n = counts.review;
    let clear_n = counts.clear;

    // ── Posture headline ────────────────────────────────────────────
    println!();
    let mut parts: Vec<String> = Vec::new();
    if flagged_n > 0 {
        parts.push(format!("\x1b[31m{flagged_n} flagged\x1b[0m"));
    }
    if review_n > 0 {
        parts.push(format!("\x1b[33m{review_n} need review\x1b[0m"));
    }
    if clear_n > 0 {
        parts.push(format!("\x1b[32m{clear_n} clear\x1b[0m"));
    }
    if counts.incomplete > 0 {
        parts.push(format!(
            "\x1b[33m{} not fully analyzed\x1b[0m",
            counts.incomplete
        ));
    }
    println!("  {}", parts.join(&format!("  {DIM}·{RESET}  ")));

    // ── Flagged items (listed individually — usually few) ───────────
    let mut sorted: Vec<&ArtifactReport> = eligible.to_vec();
    sorted.sort_by(|a, b| {
        status_rank(&b.verification_status)
            .cmp(&status_rank(&a.verification_status))
            .then(b.risk_score.cmp(&a.risk_score))
    });

    let flagged: Vec<&&ArtifactReport> = sorted
        .iter()
        .filter(|a| {
            matches!(
                a.verification_status.as_str(),
                SEVERITY_CRITICAL | SEVERITY_HIGH
            )
        })
        .collect();

    if !flagged.is_empty() {
        println!();
        println!("  \x1b[31m{BOLD}FLAGGED{RESET} {DIM}── investigate before use{RESET}");
        println!("  {DIM}{}{RESET}", "─".repeat(w - 2));
        for a in &flagged {
            print_summary_card(a);
        }
    }

    // ── Review items (grouped by top risk reason) ───────────────────
    let review: Vec<&&ArtifactReport> = sorted
        .iter()
        .filter(|a| a.verification_status == SEVERITY_MEDIUM)
        .collect();

    if !review.is_empty() {
        println!();
        println!("  \x1b[33m{BOLD}NEEDS REVIEW{RESET} {DIM}── restrict until reviewed{RESET}");
        println!("  {DIM}{}{RESET}", "─".repeat(w - 2));
        print_review_groups(&review, w);
    }

    // ── Not fully analyzed (never folded into CLEAR) ────────────────
    if let Some(line) = incomplete_summary(&eligible) {
        println!();
        println!("  \x1b[33m{BOLD}NOT FULLY ANALYZED{RESET} {DIM}── {line}{RESET}");
        for a in eligible.iter().filter(|a| is_incomplete(a)) {
            let loc = shorten_path(artifact_location(a));
            let assessment = crate::contract::assess(a.cached_skill_scan.as_ref());
            println!(
                "     {DIM}{loc}{RESET}  \x1b[33m{}{RESET} {DIM}({}){RESET}",
                assessment.state,
                assessment.reasons.join(", ")
            );
        }
    }

    // ── Clear items (compact one-liner) ─────────────────────────────
    if let Some(text) = clear_section_line(clear_n) {
        println!();
        println!("  \x1b[32m{BOLD}CLEAR{RESET} {DIM}── {text}{RESET}");
    }

    // ── Compact inventory ───────────────────────────────────────────
    let type_counts = count_by(&report.artifacts, |a| &a.artifact_type);
    let inventory_parts: Vec<String> = type_counts
        .iter()
        .map(|(t, c)| format!("{c} {}", pretty_type(t)))
        .collect();
    println!();
    println!(
        "  {DIM}Scanned {total} artifact(s): {list}{RESET}",
        total = report.artifacts.len(),
        list = inventory_parts.join(", ")
    );
    println!();
}

fn print_summary_card(a: &ArtifactReport) {
    let loc = shorten_path(artifact_location(a));
    let (icon, _) = status_icon(&a.verification_status);
    let kind = pretty_type(&a.artifact_type);

    println!(
        "  {icon}  {BOLD}{kind}{RESET}  {DIM}risk {}{RESET}",
        a.risk_score
    );
    println!("     {DIM}{loc}{RESET}");

    let reasons = top_risk_reasons(a);
    if !reasons.is_empty() {
        let human: Vec<&str> = reasons.iter().map(|r| humanize_reason(r)).collect();
        println!("     {CYAN}{}{RESET}", human.join(", "));
    }
    if let Some(line) = assessment_line(a) {
        println!("     {line}");
    }
}

/// Group review artifacts by their top risk reason and show counts.
fn print_review_groups(items: &[&&ArtifactReport], _w: usize) {
    // Build groups keyed by the first (highest-weight) risk reason.
    let mut groups: Vec<(String, Vec<&ArtifactReport>)> = Vec::new();
    let mut group_map: HashMap<String, usize> = HashMap::new();

    for a in items {
        let key = a
            .risk_reasons
            .first()
            .map(|r| humanize_reason(r).to_string())
            .unwrap_or_else(|| "Other".to_string());

        if let Some(&idx) = group_map.get(&key) {
            groups[idx].1.push(a);
        } else {
            group_map.insert(key.clone(), groups.len());
            groups.push((key, vec![a]));
        }
    }

    // Sort groups by count descending
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()));

    const MAX_EXAMPLES: usize = 2;

    for (reason, members) in &groups {
        let n = members.len();
        let plural = if n == 1 { "" } else { "s" };
        println!("  \x1b[33m⚠{RESET}  {BOLD}{reason}{RESET}  {DIM}({n} artifact{plural}){RESET}");

        // Show a couple of example paths
        for a in members.iter().take(MAX_EXAMPLES) {
            let loc = shorten_path(artifact_location(a));
            let kind = pretty_type(&a.artifact_type);
            println!("     {DIM}{kind} · {loc}{RESET}");
        }
        if n > MAX_EXAMPLES {
            println!("     {DIM}… and {} more{RESET}", n - MAX_EXAMPLES);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ArtifactReport;
    use crate::verifier::{
        SEVERITY_CRITICAL, SEVERITY_HIGH, SEVERITY_INFO, SEVERITY_LOW, SEVERITY_MEDIUM,
    };
    use serde_json::json;

    #[test]
    fn text_total_names_the_copies_json_merges() {
        // Text lists every copy while --json merges identical ones; without
        // the copy count the two totals look like a bug (1170 vs 1012).
        let dir = tempfile::tempdir().unwrap();
        let mut report = ScanReport::new("test");
        for copy in ["a/demo", "b/demo", "c/other"] {
            let skill_dir = dir.path().join(copy);
            std::fs::create_dir_all(&skill_dir).unwrap();
            let body = if copy == "c/other" {
                "# other"
            } else {
                "# demo"
            };
            std::fs::write(skill_dir.join("SKILL.md"), body).unwrap();
            let mut artifact = ArtifactReport::new("skill", 0.9);
            artifact.metadata.insert(
                "paths".to_string(),
                json!([skill_dir.join("SKILL.md").to_string_lossy()]),
            );
            report.artifacts.push(artifact);
        }

        assert_eq!(identical_skill_copies(&report), 1);
        assert_eq!(
            artifact_count_label(3, 1),
            "3 artifact(s), 1 identical copies merged in --json"
        );
        assert_eq!(artifact_count_label(3, 0), "3 artifact(s)");
    }

    fn make_artifact(atype: &str, risk: i32, status: &str) -> ArtifactReport {
        let mut a = ArtifactReport::new(atype, 0.8);
        a.risk_score = risk;
        a.verification_status = status.to_string();
        a.metadata.insert("paths".to_string(), json!(["/tmp/test"]));
        a
    }

    #[test]
    fn severity_critical() {
        assert_eq!(severity(90).0, "CRITICAL");
        assert_eq!(severity(100).0, "CRITICAL");
    }

    #[test]
    fn severity_high() {
        assert_eq!(severity(70).0, "HIGH    ");
        assert_eq!(severity(89).0, "HIGH    ");
    }

    #[test]
    fn severity_medium() {
        assert_eq!(severity(40).0, "MEDIUM  ");
        assert_eq!(severity(69).0, "MEDIUM  ");
    }

    #[test]
    fn severity_low() {
        assert_eq!(severity(10).0, "LOW     ");
        assert_eq!(severity(39).0, "LOW     ");
    }

    #[test]
    fn severity_info() {
        assert_eq!(severity(0).0, "INFO    ");
        assert_eq!(severity(9).0, "INFO    ");
    }

    #[test]
    fn pretty_type_known() {
        assert_eq!(pretty_type("agents_md"), "AGENTS.md");
        assert_eq!(pretty_type("cursor_rules"), "Cursor rules");
        assert_eq!(pretty_type("prompt_config"), "prompt config");
        assert_eq!(pretty_type("skill"), "skill");
        assert_eq!(pretty_type("source_risk_surface"), "source risk surface");
        assert_eq!(pretty_type("mcp_config"), "MCP server config");
        assert_eq!(pretty_type("container_config"), "Docker config");
        assert_eq!(pretty_type("container_candidate"), "Docker candidate");
        assert_eq!(pretty_type("browser_footprint"), "browser footprint");
    }

    #[test]
    fn pretty_type_unknown_passthrough() {
        assert_eq!(pretty_type("something_else"), "something_else");
    }

    #[test]
    fn status_icon_critical_and_high_are_red() {
        let (icon_c, _) = status_icon(SEVERITY_CRITICAL);
        let (icon_h, _) = status_icon(SEVERITY_HIGH);
        assert!(icon_c.contains("✗"));
        assert!(icon_h.contains("✗"));
    }

    #[test]
    fn status_icon_medium_is_warning() {
        let (icon, _) = status_icon(SEVERITY_MEDIUM);
        assert!(icon.contains("⚠"));
    }

    #[test]
    fn status_icon_low_and_info_are_clear() {
        let (icon_l, _) = status_icon(SEVERITY_LOW);
        let (icon_i, _) = status_icon(SEVERITY_INFO);
        assert!(icon_l.contains("✓"));
        assert!(icon_i.contains("✓"));
    }

    #[test]
    fn status_rank_ordering() {
        assert!(status_rank(SEVERITY_CRITICAL) > status_rank(SEVERITY_HIGH));
        assert!(status_rank(SEVERITY_HIGH) > status_rank(SEVERITY_MEDIUM));
        assert!(status_rank(SEVERITY_MEDIUM) > status_rank(SEVERITY_LOW));
        assert!(status_rank(SEVERITY_LOW) > status_rank(SEVERITY_INFO));
    }

    #[test]
    fn count_by_groups_by_type() {
        let artifacts = vec![
            make_artifact("prompt_config", 10, SEVERITY_INFO),
            make_artifact("prompt_config", 20, SEVERITY_LOW),
            make_artifact("agents_md", 50, SEVERITY_HIGH),
        ];
        let counts = count_by(&artifacts, |a| &a.artifact_type);
        let prompt_count = counts.iter().find(|(k, _)| k == "prompt_config").unwrap().1;
        let agents_count = counts.iter().find(|(k, _)| k == "agents_md").unwrap().1;
        assert_eq!(prompt_count, 2);
        assert_eq!(agents_count, 1);
    }

    #[test]
    fn count_by_sorted_descending() {
        let artifacts = vec![
            make_artifact("prompt_config", 10, SEVERITY_INFO),
            make_artifact("agents_md", 50, SEVERITY_HIGH),
            make_artifact("agents_md", 60, SEVERITY_HIGH),
            make_artifact("agents_md", 70, SEVERITY_CRITICAL),
        ];
        let counts = count_by(&artifacts, |a| &a.artifact_type);
        assert_eq!(counts[0].0, "agents_md");
        assert_eq!(counts[0].1, 3);
    }

    #[test]
    fn artifact_location_from_paths() {
        let a = make_artifact("prompt_config", 10, SEVERITY_INFO);
        assert_eq!(artifact_location(&a), "/tmp/test");
    }

    #[test]
    fn artifact_location_unknown_when_missing() {
        let a = ArtifactReport::new("prompt_config", 0.8);
        assert_eq!(artifact_location(&a), "unknown");
    }

    #[test]
    fn top_risk_reasons_max_two() {
        let mut a = make_artifact("prompt_config", 50, SEVERITY_HIGH);
        a.risk_reasons = vec![
            "reason1".to_string(),
            "reason2".to_string(),
            "reason3".to_string(),
        ];
        assert_eq!(top_risk_reasons(&a).len(), 2);
    }

    #[test]
    fn top_risk_reasons_empty() {
        let a = make_artifact("prompt_config", 10, SEVERITY_INFO);
        assert!(top_risk_reasons(&a).is_empty());
    }

    #[test]
    fn humanize_reason_known_keys() {
        assert_eq!(humanize_reason("keyword:api"), "Makes external API calls");
        assert_eq!(humanize_reason("keyword:shell"), "Runs shell commands");
        assert_eq!(
            humanize_reason("credential_exposure_signal"),
            "Credential / secret exposure"
        );
        assert_eq!(
            humanize_reason("secret:github:pat"),
            "Credential / secret exposure"
        );
        assert_eq!(
            humanize_reason("ssrf:metadata:aws"),
            "Potential SSRF target or evasion pattern"
        );
        assert_eq!(
            humanize_reason("cognitive_tampering:role_override"),
            "Role-override prompt injection"
        );
        assert_eq!(
            humanize_reason("dangerous_combo:shell+network+fs"),
            "Shell + network + filesystem combined"
        );
        assert_eq!(
            humanize_reason("json_config:c2_url"),
            "JSON config references a known collector or C2 URL"
        );
        assert_eq!(
            humanize_reason("source:nonliteral_spawn"),
            "Source code spawns a process with a non-literal command"
        );
        assert_eq!(
            humanize_reason("cognitive_tampering:file_write"),
            "Source code may modify agent identity or instruction files"
        );
    }

    #[test]
    fn humanize_reason_strips_weight_suffix() {
        assert_eq!(
            humanize_reason("keyword:api (+10)"),
            "Makes external API calls"
        );
    }

    #[test]
    fn humanize_reason_passthrough_unknown() {
        assert_eq!(humanize_reason("something_custom"), "something_custom");
    }

    // ── scanner signal/coverage display lines ────────────────────────

    fn artifact_with_scanner_result(
        result: Option<crate::contract::types::ExternalScannerResult>,
    ) -> ArtifactReport {
        let mut a = make_artifact("skill", 10, SEVERITY_INFO);
        a.cached_scan_result = result;
        a
    }

    #[test]
    fn assessment_line_flags_skill_without_scanner_result() {
        // #314: the human surface must say a skill was not analyzed and why.
        let a = artifact_with_scanner_result(None);
        let line = assessment_line(&a).expect("missing result must be shown");
        assert!(line.contains("failed"), "{line}");
        assert!(line.contains("missing-result"), "{line}");
        assert!(assessment_line(&make_artifact("agents_md", 10, SEVERITY_INFO)).is_none());
    }

    #[test]
    fn scanner_signal_lines_empty_without_result() {
        let a = artifact_with_scanner_result(None);
        assert!(scanner_signal_lines(&a).is_empty());
    }

    #[test]
    fn scanner_signal_lines_group_signals_by_category() {
        use crate::contract::types::{ExternalScannerResult, ScannerSignal};
        let result = ExternalScannerResult {
            source: "vettd".to_string(),
            version: None,
            status: "success".to_string(),
            verdict: None,
            raw_report: None,
            findings: None,
            signals: Some(vec![
                ScannerSignal {
                    data_category: "characteristics".to_string(),
                    source_class: "scan".to_string(),
                    rule_id: "characteristics/declared-license".to_string(),
                    observed_at: "2026-08-24T00:00:00Z".to_string(),
                    source: None,
                    subject_type: None,
                    subject_id: None,
                    related_type: None,
                    related_id: None,
                    severity: None,
                    label: Some("License".to_string()),
                    detail: None,
                    value_num: None,
                    value_text: Some("MIT".to_string()),
                    unit: None,
                    method: None,
                    derivation: None,
                    confidence: None,
                    sample_size: None,
                    synthetic: false,
                    payload: None,
                },
                ScannerSignal {
                    data_category: "characteristics".to_string(),
                    source_class: "scan".to_string(),
                    rule_id: "characteristics/declared-capability".to_string(),
                    observed_at: "2026-08-24T00:00:00Z".to_string(),
                    source: None,
                    subject_type: None,
                    subject_id: None,
                    related_type: None,
                    related_id: None,
                    severity: None,
                    label: Some("Capability".to_string()),
                    detail: None,
                    value_num: None,
                    value_text: Some("fs".to_string()),
                    unit: None,
                    method: None,
                    derivation: None,
                    confidence: None,
                    sample_size: None,
                    synthetic: false,
                    payload: None,
                },
            ]),
            coverage: Some(vec![crate::contract::types::ScannerCoverage {
                kind: "applicable".to_string(),
                rule_id: "VTD-0001".to_string(),
                label: "Checked".to_string(),
                detail: "Rule ran".to_string(),
                category: Some("structure".to_string()),
            }]),
        };
        let a = artifact_with_scanner_result(Some(result));
        let lines = scanner_signal_lines(&a);
        assert!(
            lines.iter().any(|l| l.contains("Scanner signals:")),
            "signals header missing: {lines:?}"
        );
        // Signals grouped under one `characteristics` line.
        let cat_line = lines
            .iter()
            .find(|l| l.contains("characteristics:"))
            .unwrap();
        assert!(
            cat_line.contains("License = MIT"),
            "missing value: {cat_line}"
        );
        assert!(cat_line.contains("Capability = fs"));
        // Coverage rendered per-line with category suffix.
        assert!(lines
            .iter()
            .any(|l| l.contains("VTD-0001: Checked (structure) — Rule ran")));
    }

    // ── incomplete analysis on the human surfaces (#314) ────────────────

    /// A real skill artifact whose assessment is partial because the bundle
    /// holds an executable the text scan cannot read.
    fn incomplete_skill_artifact() -> (tempfile::TempDir, ArtifactReport) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("demo");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("SKILL.md"), "---\nname: demo\n---\n# Demo\n").unwrap();
        std::fs::write(root.join("helper.exe"), [0x4d_u8, 0x5a]).unwrap();

        let mut a = make_artifact("skill", 10, SEVERITY_INFO);
        a.metadata.insert(
            "paths".to_string(),
            json!([root.join("SKILL.md").to_string_lossy()]),
        );
        a.cached_skill_scan = crate::contract::run_skill_scanner(&a);
        a.cached_scan_result = a
            .cached_skill_scan
            .as_ref()
            .map(|output| output.external.clone());
        (dir, a)
    }

    #[test]
    fn overview_and_summary_never_report_incomplete_skills_as_clear() {
        // Why this matters: the default overview and --summary used to count a
        // partial/pending skill in "artifact(s) passed all checks" and label it
        // CLEAR, presenting "not analyzed" as "nothing found".
        let (_dir, incomplete) = incomplete_skill_artifact();
        let clean = make_artifact("prompt_config", 10, SEVERITY_INFO);
        let all: Vec<&ArtifactReport> = vec![&incomplete, &clean];

        let counts = posture_counts(&all);
        assert_eq!(counts.incomplete, 1);
        assert_eq!(counts.clear, 1, "only the fully analyzed artifact is clear");

        let line = incomplete_summary(&all).expect("incomplete analysis must be disclosed");
        assert!(line.contains("1 skill(s) not fully analyzed"), "{line}");
        assert!(line.contains("unanalyzed-content"), "{line}");

        // With only the incomplete skill, nothing "passed all checks".
        let only: Vec<&ArtifactReport> = vec![&incomplete];
        let only_counts = posture_counts(&only);
        assert_eq!(only_counts.clear, 0);
        assert!(clear_section_line(only_counts.clear).is_none());
        assert_eq!(status_label(&incomplete), "NOT ANALYZED");
        assert_eq!(status_label(&clean), "CLEAR");
    }

    #[test]
    fn complete_artifacts_keep_the_affirmative_wording() {
        // The disclosure must not swallow the positive result when everything
        // really was analyzed.
        let clean = make_artifact("prompt_config", 10, SEVERITY_INFO);
        let all: Vec<&ArtifactReport> = vec![&clean];
        assert!(incomplete_summary(&all).is_none());
        assert!(assessment_line(&clean).is_none());
        let counts = posture_counts(&all);
        assert_eq!(counts.clear, 1);
        assert_eq!(
            clear_section_line(counts.clear).as_deref(),
            Some("1 artifact(s) passed all checks")
        );
    }

    #[test]
    fn incomplete_skills_keep_the_risk_they_did_find() {
        // Why this matters: the first fix labeled every incomplete skill
        // NOT ANALYZED and dropped it from the flagged/review counts, so a
        // partial skill with critical findings was reported as ordinary
        // "not analyzed" and disappeared from the risk totals. Completeness and
        // detected risk are independent.
        let (_dir, mut a) = incomplete_skill_artifact();

        a.verification_status = SEVERITY_CRITICAL.to_string();
        let all: Vec<&ArtifactReport> = vec![&a];
        let counts = posture_counts(&all);
        assert_eq!(counts.flagged, 1, "detected risk must still be counted");
        assert_eq!(counts.incomplete, 1, "and the gap must still be counted");
        assert_eq!(counts.clear, 0);
        assert_eq!(status_label(&a), "CRITICAL");
        assert!(
            incomplete_summary(&all).is_some(),
            "the incomplete reason must still be disclosed"
        );

        a.verification_status = SEVERITY_MEDIUM.to_string();
        let counts = posture_counts(&[&a]);
        assert_eq!(counts.review, 1);
        assert_eq!(status_label(&a), "REVIEW");

        // Nothing found and nothing missed is still the only affirmative label.
        a.verification_status = SEVERITY_INFO.to_string();
        assert_eq!(status_label(&a), "NOT ANALYZED");
        assert_eq!(posture_counts(&[&a]).clear, 0);
    }
}
