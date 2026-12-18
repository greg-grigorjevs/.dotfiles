use std::process::{Command, Stdio};

use crate::config::HubConfig;
use crate::sync::workspace::{close_workspace, focus_workspace, open_in_workspace};
use crate::types::{TaskRecord, WorktreeInfo};

pub fn select_worktree(task: &TaskRecord, version_index: usize) -> Option<&WorktreeInfo> {
    if task.worktrees.is_empty() {
        return None;
    }
    let idx = version_index % task.worktrees.len();
    task.worktrees.get(idx)
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    let output = Command::new("open")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed to launch open: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("Failed to open URL: {url}")
        } else {
            stderr
        });
    }
    Ok(())
}

pub fn focus_task_workspace(
    config: &HubConfig,
    task: &TaskRecord,
    version_index: usize,
) -> Result<String, String> {
    if let Some(wt) = select_worktree(task, version_index) {
        let name = wt.branch.replace('.', "_");
        focus_workspace(config, &wt.path, &name)?;
        return Ok(format!("Focused {}", wt.branch));
    }

    if let Some(session) = task.sessions.first() {
        let cwd = if session.cwd.is_empty() {
            config.original_cwd.to_string_lossy().into_owned()
        } else {
            session.cwd.clone()
        };
        focus_workspace(config, &cwd, &session.name)?;
        return Ok(format!("Focused {}", session.name));
    }

    Err(format!("No worktree for {} — run: zb w {}", task.key, task.key))
}

pub fn open_lazygit_for_task(
    config: &HubConfig,
    task: &TaskRecord,
    version_index: usize,
) -> Result<String, String> {
    let Some(wt) = select_worktree(task, version_index) else {
        return Err(format!("No local worktree for {}", task.key));
    };
    let name = wt.branch.replace('.', "_");
    open_in_workspace(config, &wt.path, &name, &["lazygit"])?;
    Ok(format!("Opened lazygit in {}", wt.branch))
}

pub fn close_task_session(config: &HubConfig, session_id: &str) -> Result<String, String> {
    close_workspace(config, session_id)?;
    Ok(format!("Closed session {session_id}"))
}
