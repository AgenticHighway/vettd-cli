//! Transforms a [`ScanReport`] into the scanner data contract (v2).
//!
//! The contract defines the exact payload shape the ingestion endpoint
//! expects:  `scanMeta`, `prompts`, `skills`, `mcpServers`, `agents`,
//! and `agenticApps`.

mod agents;
mod apps;
mod disclosure;
mod helpers;
mod identity;
mod invocations;
mod mcp;
pub(crate) use mcp::redacted_command;
#[cfg(test)]
mod parity;
mod prompts;
mod repo_context;
#[cfg(test)]
mod repo_context_tests;
mod skill_scan;
pub(crate) use skill_scan::{assess, run_skill_scanner, SkillScanOutput};
pub(crate) use skills::build_skills;
mod skills;
pub mod types;

pub use disclosure::*;
pub use types::*;

use crate::models::ScanReport;
use crate::network_evidence::{self, HostNetworkInfo};

pub fn build_contract_payload(report: &ScanReport, scan_duration_ms: u64) -> ContractPayload {
    build_contract_payload_impl(
        report,
        scan_duration_ms,
        network_evidence::gather_host_network(),
        true,
    )
}

/// Like [`build_contract_payload`] but builds a payload for the consent
/// disclosure with NO side effects on user files or host state:
/// - skips [`network_evidence::gather_host_network`] (spawns subprocesses), and
/// - skips [`network_evidence::scan_mcp_logs`] (reads application log files).
///
/// Use this to show the disclosure before the user consents — no log files or
/// other user files may be read (or host subprocesses run) before consent
/// (issue #196 AC #3). The payload is structurally the same as the real one
/// (same MCP servers, prompts, etc.), differing only in that the
/// log-derived network evidence is empty because it has not yet been read.
pub(crate) fn build_contract_payload_for_disclosure(
    report: &ScanReport,
    scan_duration_ms: u64,
) -> ContractPayload {
    build_contract_payload_impl(report, scan_duration_ms, HostNetworkInfo::default(), false)
}

fn build_contract_payload_impl(
    report: &ScanReport,
    scan_duration_ms: u64,
    host_network: HostNetworkInfo,
    scan_logs: bool,
) -> ContractPayload {
    let hostname = hostname::get()
        .ok()
        .and_then(|h| h.into_string().ok())
        .unwrap_or_else(|| "unknown".to_string());

    let scan_meta = ScanMeta {
        scan_id: uuid::Uuid::new_v4().to_string(),
        endpoint_hostname: hostname,
        scanned_at: report.timestamp.clone(),
        scanner_version: env!("CARGO_PKG_VERSION").to_string(),
        scan_duration_ms,
        scan_roots: vec![report.scanned_path.clone()],
        host_network,
    };

    // Partition artifacts by type
    let (prompt_artifacts, mcp_artifacts, container_artifacts, agent_artifacts) =
        partition_artifacts(report);

    let prompts_out = prompts::build_prompts(&prompt_artifacts);
    let mut coverage: Vec<ScannerCoverage> = Vec::new();
    let agents_out = agents::build_agents(&agent_artifacts, &mcp_artifacts, &mut coverage);
    let skills_out = skills::build_skills(&report.artifacts, &agents_out);
    let agentic_apps = apps::build_agentic_apps(&container_artifacts, &agents_out);

    let mcp_servers = build_mcp_with_links(&mcp_artifacts, &agents_out, scan_logs, &mut coverage);

    // MCP configs are read on both the server path and the agent-link path;
    // collapse identical warnings and sort so the output is deterministic.
    coverage.sort_by(|a, b| (&a.rule_id, &a.detail).cmp(&(&b.rule_id, &b.detail)));
    coverage.dedup_by(|a, b| a.rule_id == b.rule_id && a.detail == b.detail);

    ContractPayload {
        scan_meta,
        prompts: prompts_out,
        skills: skills_out,
        mcp_servers,
        agents: agents_out,
        agentic_apps,
        coverage,
    }
}

type ArtifactPartition<'a> = (
    Vec<&'a crate::models::ArtifactReport>,
    Vec<&'a crate::models::ArtifactReport>,
    Vec<&'a crate::models::ArtifactReport>,
    Vec<&'a crate::models::ArtifactReport>,
);

fn partition_artifacts(report: &ScanReport) -> ArtifactPartition<'_> {
    let mut prompts = Vec::new();
    let mut mcps = Vec::new();
    let mut containers = Vec::new();
    let mut agents = Vec::new();

    for artifact in &report.artifacts {
        match artifact.artifact_type.as_str() {
            "cursor_rules" | "prompt_config" => prompts.push(artifact),
            "agents_md" => {
                prompts.push(artifact);
                agents.push(artifact);
            }
            "mcp_config" => mcps.push(artifact),
            "container_config" | "container_candidate" => containers.push(artifact),
            _ => {}
        }
    }

    (prompts, mcps, containers, agents)
}

fn build_mcp_with_links(
    mcp_artifacts: &[&crate::models::ArtifactReport],
    agents_out: &[Agent],
    scan_logs: bool,
    coverage: &mut Vec<ScannerCoverage>,
) -> Vec<McpServer> {
    // Map: MCP server name → agent IDs that reference it
    let mut agent_ids_by_mcp: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for agent in agents_out {
        for tool in &agent.tools {
            if tool.tool_type == "mcp" {
                agent_ids_by_mcp
                    .entry(tool.name.clone())
                    .or_default()
                    .push(agent.id.clone());
            }
        }
    }

    let mut servers = mcp::build_mcp_servers(mcp_artifacts, coverage);
    for server in &mut servers {
        if let Some(ids) = agent_ids_by_mcp.get(&server.name) {
            let mut seen = std::collections::HashSet::new();
            server.dependent_agents = ids
                .iter()
                .filter(|id| seen.insert((*id).clone()))
                .cloned()
                .collect();
        }
    }

    // Extend each server's network_evidence with URLs observed in application
    // logs (VS Code, Cursor, Claude). Each log entry is matched to the server
    // whose config-based evidence shares the same URL authority; unmatched
    // entries are dropped (no contract field exists for host-level log URLs).
    //
    // On the consent-disclosure path (`scan_logs == false`) the log files are
    // NOT read — no user files may be opened before consent (issue #196 #AC3).
    // The real payload built after consent reads them here.
    if scan_logs {
        let log_evidence = network_evidence::scan_mcp_logs();
        for entry in log_evidence {
            let Some(log_url) = entry.url.as_deref() else {
                continue;
            };
            let log_host = url_authority(log_url);
            for server in &mut servers {
                if server
                    .network_evidence
                    .iter()
                    .any(|e| e.url.as_deref().map(url_authority) == Some(log_host))
                {
                    server.network_evidence.push(entry.clone());
                    break;
                }
            }
        }
    }

    servers
}

/// Extracts the authority (host + optional port) from a URL for matching.
fn url_authority(url: &str) -> &str {
    let start = url.find("://").map(|i| i + 3).unwrap_or(0);
    let rest = &url[start..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    &rest[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ArtifactReport, ScanReport};

    fn make_artifact(atype: &str) -> ArtifactReport {
        ArtifactReport::new(atype, 0.8)
    }

    fn make_report(artifacts: Vec<ArtifactReport>) -> ScanReport {
        ScanReport {
            scanned_path: "/tmp/test".to_string(),
            run_id: "test-run".to_string(),
            timestamp: "2026-01-01T00:00:00Z".to_string(),
            artifacts,
            examined_roots: Vec::new(),
        }
    }

    #[test]
    fn partition_prompt_config() {
        let report = make_report(vec![make_artifact("prompt_config")]);
        let (prompts, mcps, containers, agents) = partition_artifacts(&report);
        assert_eq!(prompts.len(), 1);
        assert!(mcps.is_empty());
        assert!(containers.is_empty());
        assert!(agents.is_empty());
    }

    #[test]
    fn partition_cursor_rules_as_prompt() {
        let report = make_report(vec![make_artifact("cursor_rules")]);
        let (prompts, _, _, agents) = partition_artifacts(&report);
        assert_eq!(prompts.len(), 1);
        assert!(agents.is_empty());
    }

    #[test]
    fn partition_agents_md_goes_to_both() {
        let report = make_report(vec![make_artifact("agents_md")]);
        let (prompts, _, _, agents) = partition_artifacts(&report);
        assert_eq!(prompts.len(), 1);
        assert_eq!(agents.len(), 1);
    }

    #[test]
    fn partition_mcp_config() {
        let report = make_report(vec![make_artifact("mcp_config")]);
        let (prompts, mcps, _, _) = partition_artifacts(&report);
        assert!(prompts.is_empty());
        assert_eq!(mcps.len(), 1);
    }

    #[test]
    fn partition_container_types() {
        let report = make_report(vec![
            make_artifact("container_config"),
            make_artifact("container_candidate"),
        ]);
        let (_, _, containers, _) = partition_artifacts(&report);
        assert_eq!(containers.len(), 2);
    }

    #[test]
    fn partition_unknown_type_ignored() {
        let report = make_report(vec![make_artifact("unknown_type")]);
        let (prompts, mcps, containers, agents) = partition_artifacts(&report);
        assert!(prompts.is_empty());
        assert!(mcps.is_empty());
        assert!(containers.is_empty());
        assert!(agents.is_empty());
    }

    #[test]
    fn partition_mixed_artifacts() {
        let report = make_report(vec![
            make_artifact("prompt_config"),
            make_artifact("agents_md"),
            make_artifact("mcp_config"),
            make_artifact("container_config"),
            make_artifact("browser_footprint"),
        ]);
        let (prompts, mcps, containers, agents) = partition_artifacts(&report);
        assert_eq!(prompts.len(), 2); // prompt_config + agents_md
        assert_eq!(mcps.len(), 1);
        assert_eq!(containers.len(), 1);
        assert_eq!(agents.len(), 1);
    }
}
