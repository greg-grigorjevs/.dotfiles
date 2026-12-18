use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::config::HubConfig;
use crate::ticket_key::extract_ticket_key;
use crate::types::{now_ms, AgentSource, AgentState, AgentStatus, WorkspaceSession, WorktreeInfo};

const WORKING_TTL_MS: i64 = 10 * 60 * 1000;
const OTHER_TTL_MS: i64 = 60 * 60 * 1000;

fn normalize_path(p: &str) -> String {
    if p.is_empty() {
        return String::new();
    }
    fs::canonicalize(p)
        .unwrap_or_else(|_| PathBuf::from(p))
        .to_string_lossy()
        .into_owned()
}

fn read_agent_status_files(agents_dir: &Path, now_ms_val: i64) -> Vec<AgentStatus> {
    if !agents_dir.exists() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(agents_dir) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw_text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&raw_text) else {
            continue;
        };

        let agent = obj
            .get("agent")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let cwd = obj
            .get("cwd")
            .and_then(Value::as_str)
            .map(normalize_path)
            .unwrap_or_default();
        let Some(state) = obj
            .get("state")
            .and_then(Value::as_str)
            .and_then(AgentState::parse)
        else {
            continue;
        };
        let updated_at = obj.get("updatedAt").and_then(Value::as_i64).unwrap_or(0);

        if agent.is_empty() || cwd.is_empty() || updated_at <= 0 {
            continue;
        }

        let age = now_ms_val - updated_at;
        let ttl = if state == AgentState::Working {
            WORKING_TTL_MS
        } else {
            OTHER_TTL_MS
        };
        if age > ttl {
            continue;
        }

        let raw_ticket = obj
            .get("ticketKey")
            .and_then(Value::as_str)
            .and_then(|s| extract_ticket_key(Some(s)));
        let summary = obj
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        out.push(AgentStatus {
            agent,
            ticket_key: raw_ticket.or_else(|| extract_ticket_key(Some(&cwd))),
            cwd,
            state,
            summary,
            source: AgentSource::File,
            updated_at,
            pid: None,
        });
    }

    out
}

fn detect_process_agents(worktrees: &[WorktreeInfo], now_ms_val: i64) -> Vec<AgentStatus> {
    static PS_RE: OnceLock<Regex> = OnceLock::new();
    static OPENCODE_RE: OnceLock<Regex> = OnceLock::new();
    static AGY_RE: OnceLock<Regex> = OnceLock::new();

    let ps_re = PS_RE.get_or_init(|| Regex::new(r"^(\d+)\s+(\S+)\s+(.*)$").expect("ps regex"));
    let opencode_re =
        OPENCODE_RE.get_or_init(|| Regex::new(r"\bopencode\b").expect("opencode regex"));
    let agy_re = AGY_RE.get_or_init(|| Regex::new(r"\bagy\b").expect("agy regex"));

    let Ok(ps_out) = Command::new("ps").args(["-eo", "pid=,comm=,args="]).output() else {
        return Vec::new();
    };
    if !ps_out.status.success() {
        return Vec::new();
    }
    let ps_str = String::from_utf8_lossy(&ps_out.stdout);
    if ps_str.trim().is_empty() {
        return Vec::new();
    }

    let mut matched_pids: Vec<(u32, &'static str)> = Vec::new();
    for raw_line in ps_str.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(caps) = ps_re.captures(line) else {
            continue;
        };
        let Ok(pid) = caps.get(1).map(|m| m.as_str()).unwrap_or("").parse::<u32>() else {
            continue;
        };
        let comm = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let args = caps.get(3).map(|m| m.as_str()).unwrap_or("");
        let base = Path::new(comm)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase();

        if base == "opencode" || opencode_re.is_match(args) {
            matched_pids.push((pid, "opencode"));
        } else if base == "agy" || agy_re.is_match(args) {
            matched_pids.push((pid, "agy"));
        }
    }

    if matched_pids.is_empty() {
        return Vec::new();
    }

    let pid_list = matched_pids
        .iter()
        .map(|(pid, _)| pid.to_string())
        .collect::<Vec<_>>()
        .join(",");

    let Ok(lsof_out) = Command::new("lsof")
        .args(["-a", "-p", &pid_list, "-d", "cwd", "-Fn"])
        .output()
    else {
        return Vec::new();
    };
    if !lsof_out.status.success() {
        return Vec::new();
    }
    let lsof_str = String::from_utf8_lossy(&lsof_out.stdout);
    if lsof_str.trim().is_empty() {
        return Vec::new();
    }

    let pid_to_agent: HashMap<u32, &'static str> = matched_pids.into_iter().collect();
    let worktree_paths: HashSet<String> = worktrees
        .iter()
        .map(|wt| normalize_path(&wt.path))
        .collect();

    let mut results = Vec::new();
    let mut current_pid: Option<u32> = None;

    for line in lsof_str.lines() {
        if let Some(rest) = line.strip_prefix('p') {
            current_pid = rest.parse::<u32>().ok();
        } else if let Some(rest) = line.strip_prefix('n') {
            let Some(pid) = current_pid else {
                continue;
            };
            let cwd = normalize_path(rest);
            let Some(&agent) = pid_to_agent.get(&pid) else {
                continue;
            };
            if cwd.is_empty() {
                continue;
            }
            let ticket_key = extract_ticket_key(Some(&cwd));
            if ticket_key.is_none() && !worktree_paths.contains(&cwd) {
                continue;
            }

            results.push(AgentStatus {
                agent: agent.to_string(),
                cwd,
                ticket_key,
                state: AgentState::Working,
                summary: format!("PID {pid}"),
                source: AgentSource::Process,
                updated_at: now_ms_val,
                pid: Some(pid),
            });
        }
    }

    results
}

pub fn collect_agents(
    config: &HubConfig,
    sessions: &[WorkspaceSession],
    worktrees: &[WorktreeInfo],
) -> Result<Vec<AgentStatus>, String> {
    let now = now_ms();
    let file_agents = read_agent_status_files(&config.agents_dir, now);

    let mut seen_cwd = HashSet::<String>::new();
    let mut combined = Vec::new();

    for item in file_agents {
        seen_cwd.insert(item.cwd.clone());
        combined.push(item);
    }

    for session in sessions {
        let Some(status) = session.status else {
            continue;
        };
        if session.cwd.is_empty() {
            continue;
        }
        let normalized_cwd = normalize_path(&session.cwd);
        if !seen_cwd.insert(normalized_cwd.clone()) {
            continue;
        }
        combined.push(AgentStatus {
            agent: "terminal".to_string(),
            ticket_key: session
                .ticket_key
                .clone()
                .or_else(|| extract_ticket_key(Some(&normalized_cwd))),
            cwd: normalized_cwd,
            state: status,
            summary: format!("Session {}", session.name),
            source: AgentSource::Workspace,
            updated_at: now,
            pid: None,
        });
    }

    for proc_agent in detect_process_agents(worktrees, now) {
        if seen_cwd.insert(proc_agent.cwd.clone()) {
            combined.push(proc_agent);
        }
    }

    Ok(combined)
}
