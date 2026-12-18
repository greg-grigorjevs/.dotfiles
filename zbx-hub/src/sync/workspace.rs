use std::env;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use wait_timeout::ChildExt;

use crate::config::HubConfig;
use crate::ticket_key::extract_ticket_key;
use crate::types::{AgentState, WorkspaceSession};

fn which(bin: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_rex_binary() -> bool {
    let home = env::var("HOME").unwrap_or_default();
    let mut candidates = Vec::new();
    if let Ok(rex_bin_dir) = env::var("REX_BIN_DIR") {
        if !rex_bin_dir.is_empty() {
            candidates.push(PathBuf::from(rex_bin_dir).join("rex"));
        }
    }
    if !home.is_empty() {
        candidates.push(
            PathBuf::from(&home)
                .join("Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex"),
        );
    }
    candidates.push(PathBuf::from(
        "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex",
    ));

    if candidates.iter().any(|c| c.exists()) {
        return true;
    }
    which("rex").is_some()
}

pub fn resolve_adapter_path(config: &HubConfig) -> PathBuf {
    let adapters_dir = config.hub_dir.join("adapters");
    let mode = config.adapter.as_str();

    match mode {
        "rex" => return adapters_dir.join("rex.sh"),
        "tmux" => return adapters_dir.join("tmux.sh"),
        "plain" => return adapters_dir.join("plain.sh"),
        "auto" => {}
        other => return PathBuf::from(other),
    }

    if env::var("REX_BLOCK").is_ok_and(|v| !v.is_empty())
        || env::var("REX_SERVER").is_ok_and(|v| !v.is_empty())
        || env::var("TERM_PROGRAM").is_ok_and(|v| v == "rex")
    {
        return adapters_dir.join("rex.sh");
    }
    if env::var("TMUX").is_ok_and(|v| !v.is_empty()) {
        return adapters_dir.join("tmux.sh");
    }
    if find_rex_binary() {
        return adapters_dir.join("rex.sh");
    }
    if which("tmux").is_some() {
        return adapters_dir.join("tmux.sh");
    }
    adapters_dir.join("plain.sh")
}

struct AdapterOutput {
    exit_code: i32,
    stdout: String,
    stderr: String,
}

fn run_adapter(
    adapter_path: &Path,
    args: &[&str],
    timeout_ms: u64,
) -> Result<AdapterOutput, String> {
    let mut child = Command::new(adapter_path)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn {}: {e}", adapter_path.display()))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_thread = thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut r) = stdout_pipe {
            let _ = r.read_to_string(&mut buf);
        }
        buf
    });
    let stderr_thread = thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut r) = stderr_pipe {
            let _ = r.read_to_string(&mut buf);
        }
        buf
    });

    let wait_res = child
        .wait_timeout(Duration::from_millis(timeout_ms))
        .map_err(|e| format!("Adapter wait failed: {e}"))?;

    let Some(status) = wait_res else {
        let _ = child.kill();
        let _ = child.wait();
        let _ = stdout_thread.join();
        let _ = stderr_thread.join();
        return Err(format!("Workspace adapter timed out after {timeout_ms}ms"));
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();

    Ok(AdapterOutput {
        exit_code: status.code().unwrap_or(-1),
        stdout,
        stderr,
    })
}

pub fn list_workspace_sessions(config: &HubConfig) -> Result<Vec<WorkspaceSession>, String> {
    let adapter_path = resolve_adapter_path(config);
    if !adapter_path.exists() {
        return Ok(Vec::new());
    }

    let Ok(res) = run_adapter(&adapter_path, &["list"], 3_000) else {
        return Ok(Vec::new());
    };

    if res.exit_code != 0 || res.stdout.trim().is_empty() {
        return Ok(Vec::new());
    }

    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&res.stdout) else {
        return Ok(Vec::new());
    };

    let mut sessions = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let cwd = obj
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        if id.is_empty() && name.is_empty() {
            continue;
        }

        let resolved_id = if id.is_empty() { name.clone() } else { id };
        let resolved_name = if name.is_empty() {
            resolved_id.clone()
        } else {
            name
        };

        let status = obj
            .get("status")
            .and_then(Value::as_str)
            .and_then(AgentState::parse);

        let tabs = obj
            .get("tabs")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .unwrap_or(1);
        let panes = obj
            .get("panes")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .unwrap_or(1);

        let ticket_key = extract_ticket_key(Some(&cwd))
            .or_else(|| extract_ticket_key(Some(&resolved_name)));

        sessions.push(WorkspaceSession {
            id: resolved_id,
            name: resolved_name,
            cwd,
            status,
            tabs,
            panes,
            ticket_key,
        });
    }

    Ok(sessions)
}

pub fn focus_workspace(config: &HubConfig, cwd: &str, name: &str) -> Result<(), String> {
    let adapter_path = resolve_adapter_path(config);
    let res = run_adapter(&adapter_path, &["focus", cwd, name], 8_000)?;
    if res.exit_code != 0 {
        let msg = res.stderr.trim();
        return Err(if msg.is_empty() {
            format!("focus failed ({})", res.exit_code)
        } else {
            msg.to_string()
        });
    }
    Ok(())
}

pub fn open_in_workspace(
    config: &HubConfig,
    cwd: &str,
    name: &str,
    cmd: &[&str],
) -> Result<(), String> {
    let adapter_path = resolve_adapter_path(config);
    let mut args = vec!["open", cwd, name];
    args.extend_from_slice(cmd);
    let res = run_adapter(&adapter_path, &args, 8_000)?;
    if res.exit_code != 0 {
        let msg = res.stderr.trim();
        return Err(if msg.is_empty() {
            format!("open failed ({})", res.exit_code)
        } else {
            msg.to_string()
        });
    }
    Ok(())
}

pub fn close_workspace(config: &HubConfig, session_id: &str) -> Result<(), String> {
    let adapter_path = resolve_adapter_path(config);
    let res = run_adapter(&adapter_path, &["close", session_id], 5_000)?;
    if res.exit_code != 0 {
        let msg = res.stderr.trim();
        return Err(if msg.is_empty() {
            format!("close failed ({})", res.exit_code)
        } else {
            msg.to_string()
        });
    }
    Ok(())
}
