use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::config::HubConfig;
use crate::http::download_file;
use crate::keychain::{read_secret_token, TokenLookup};
use crate::sync::workspace::{close_workspace, focus_workspace, open_in_workspace};
use crate::types::{TaskRecord, TicketAttachment, WorktreeInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentOpenMode {
    DefaultApp,
    QuickLook,
    Browser,
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches('.').trim();
    if trimmed.is_empty() {
        "attachment".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn attachment_cache_path(
    config: &HubConfig,
    ticket_key: &str,
    attachment: &TicketAttachment,
) -> PathBuf {
    let safe_key = sanitize_filename(ticket_key);
    let safe_id = sanitize_filename(&attachment.id);
    let safe_name = sanitize_filename(&attachment.filename);
    config
        .attachments_dir
        .join(safe_key)
        .join(format!("{safe_id}-{safe_name}"))
}

pub fn ensure_attachment_downloaded(
    config: &HubConfig,
    ticket_key: &str,
    attachment: &TicketAttachment,
) -> Result<PathBuf, String> {
    let path = attachment_cache_path(config, ticket_key, attachment);
    if path.is_file() {
        return Ok(path);
    }

    let token = read_secret_token(&TokenLookup {
        env_var: "ZBX_JIRA_TOKEN",
        service: &config.jira_keychain_service,
        account: &config.jira_user,
    })?;
    let auth_header = format!("Bearer {token}");
    download_file(
        &attachment.content_url,
        &[
            ("Authorization", &auth_header),
            ("User-Agent", "Mozilla/5.0"),
        ],
        &path,
        60,
        false,
        "Jira attachment",
    )?;
    Ok(path)
}

pub fn ensure_attachment_preview_image(
    config: &HubConfig,
    ticket_key: &str,
    attachment: &TicketAttachment,
) -> Result<PathBuf, String> {
    let path = ensure_attachment_downloaded(config, ticket_key, attachment)?;
    if attachment.is_image() {
        return Ok(path);
    }

    let safe_key = sanitize_filename(ticket_key);
    let thumb_dir = config.attachments_dir.join(safe_key).join(".thumbs");
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid attachment path".to_string())?;
    let thumb_path = thumb_dir.join(format!("{file_name}.png"));
    if thumb_path.is_file() {
        return Ok(thumb_path);
    }

    std::fs::create_dir_all(&thumb_dir)
        .map_err(|e| format!("Failed to create thumbnail dir: {e}"))?;

    let output = Command::new("qlmanage")
        .args(["-t", "-s", "1024", "-o"])
        .arg(&thumb_dir)
        .arg(&path)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed to run qlmanage: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("No inline preview available for {}", attachment.filename)
        } else {
            stderr
        });
    }

    if !thumb_path.is_file() {
        return Err(format!("No inline preview available for {}", attachment.filename));
    }

    Ok(thumb_path)
}

pub fn open_attachment(
    config: &HubConfig,
    ticket_key: &str,
    attachment: &TicketAttachment,
    mode: AttachmentOpenMode,
) -> Result<String, String> {
    if mode == AttachmentOpenMode::Browser {
        open_external_url(&attachment.content_url)?;
        return Ok(format!("Opened {} in browser", attachment.filename));
    }

    let path = ensure_attachment_downloaded(config, ticket_key, attachment)?;
    match mode {
        AttachmentOpenMode::DefaultApp => {
            let output = Command::new("open")
                .arg(&path)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output()
                .map_err(|e| format!("Failed to launch open: {e}"))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err(if stderr.is_empty() {
                    format!("Failed to open {}", attachment.filename)
                } else {
                    stderr
                });
            }
            Ok(format!("Opened {}", attachment.filename))
        }
        AttachmentOpenMode::QuickLook => {
            Command::new("qlmanage")
                .arg("-p")
                .arg(&path)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("Failed to launch Quick Look: {e}"))?;
            Ok(format!("Previewing {}", attachment.filename))
        }
        AttachmentOpenMode::Browser => unreachable!(),
    }
}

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
