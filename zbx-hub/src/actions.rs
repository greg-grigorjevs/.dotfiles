use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::config::HubConfig;
use crate::http::download_file;
use crate::keychain::{read_secret_token, TokenLookup};
use crate::sync::git::resolve_zabbix_repo_root;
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

pub fn open_app_for_task(task: &TaskRecord, version_index: usize) -> Result<String, String> {
    let Some(wt) = select_worktree(task, version_index) else {
        return Err(format!("No local worktree for {}", task.key));
    };
    let output = Command::new("zb")
        .arg("o")
        .current_dir(&wt.path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed to run zb o: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("Failed to open app for {}", wt.branch)
        } else {
            stderr
        });
    }
    Ok(format!("Opened app for {}", wt.branch))
}

pub fn close_task_session(config: &HubConfig, session_id: &str) -> Result<String, String> {
    close_workspace(config, session_id)?;
    Ok(format!("Closed session {session_id}"))
}

pub fn parse_zbx_conf_versions(content: &str) -> Vec<String> {
    let mut release = Vec::new();
    let mut dev = Vec::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val
            .trim()
            .trim_matches('\'')
            .trim_matches('"')
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        match key {
            "release_versions" => release = val,
            "development_versions" => dev = val,
            _ => {}
        }
    }

    let mut out = Vec::new();
    for v in release.into_iter().chain(dev.into_iter()) {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

pub fn load_supported_versions() -> Vec<String> {
    let path = std::env::var("ZBX_CONF")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".dotfiles/zbx/zbx_conf")));

    let Some(path) = path else {
        return Vec::new();
    };
    let Ok(content) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    parse_zbx_conf_versions(&content)
}

pub fn normalize_version_series(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let (major, rest) = trimmed.split_once('.')?;
    if major.is_empty() || !major.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minor_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if minor_len == 0 {
        return None;
    }
    let after = &rest[minor_len..];
    if !after.is_empty() && !after.starts_with(['.', '-', ' ']) {
        return None;
    }
    Some(format!("{major}.{}", &rest[..minor_len]))
}

pub fn worktree_version_options(fix_versions: &[String], supported: &[String]) -> (Vec<String>, bool) {
    let mut from_ticket = Vec::new();
    for raw in fix_versions {
        let Some(series) = normalize_version_series(raw) else {
            continue;
        };
        if !supported.is_empty() && !supported.contains(&series) {
            continue;
        }
        if !from_ticket.contains(&series) {
            from_ticket.push(series);
        }
    }

    if !from_ticket.is_empty() {
        (from_ticket, false)
    } else {
        (supported.to_vec(), true)
    }
}

pub fn run_zb_worktree_versions<F>(
    config: &HubConfig,
    ticket_key: &str,
    versions: &[String],
    mut on_line: F,
) -> Result<(), String>
where
    F: FnMut(String),
{
    use std::io::{BufRead, BufReader};
    use std::sync::mpsc;
    use std::thread;

    let repo_root = resolve_zabbix_repo_root(config);

    for version in versions {
        on_line(format!("$ zb w {ticket_key} {version}"));
        let mut cmd = Command::new("zb");
        cmd.args(["w", ticket_key, version])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        if let Some(ref root) = repo_root {
            cmd.current_dir(root);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to run zb w {ticket_key} {version}: {e}"))?;

        let (line_tx, line_rx) = mpsc::channel::<String>();
        let stdout_handle = child.stdout.take().map(|out| {
            let tx = line_tx.clone();
            thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    let _ = tx.send(line);
                }
            })
        });
        let stderr_handle = child.stderr.take().map(|err| {
            let tx = line_tx.clone();
            thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    let _ = tx.send(line);
                }
            })
        });
        drop(line_tx);

        for line in line_rx {
            on_line(line);
        }

        if let Some(h) = stdout_handle {
            let _ = h.join();
        }
        if let Some(h) = stderr_handle {
            let _ = h.join();
        }

        let status = child
            .wait()
            .map_err(|e| format!("Failed waiting for zb w {ticket_key} {version}: {e}"))?;
        if !status.success() {
            return Err(format!(
                "zb w {ticket_key} {version} exited with status {}",
                status
                    .code()
                    .map_or_else(|| "signal".to_string(), |c| c.to_string())
            ));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{normalize_version_series, parse_zbx_conf_versions, worktree_version_options};

    #[test]
    fn parses_zbx_conf_supported_versions() {
        let conf = "\
# Comment line
release_versions='7.0 8.0'
development_versions='8.2'
";
        assert_eq!(
            parse_zbx_conf_versions(conf),
            vec!["7.0".to_string(), "8.0".to_string(), "8.2".to_string()]
        );
    }

    #[test]
    fn resolves_version_options_from_ticket_or_supported_fallback() {
        let supported = vec!["7.0".to_string(), "8.0".to_string(), "8.2".to_string()];

        assert_eq!(normalize_version_series("7.0.12"), Some("7.0".to_string()));
        assert_eq!(normalize_version_series("8.0 (master)"), Some("8.0".to_string()));
        assert_eq!(normalize_version_series("not-a-version"), None);

        let (opts, fallback) = worktree_version_options(&["7.0.5".to_string(), "6.0".to_string()], &supported);
        assert_eq!(opts, vec!["7.0".to_string()]);
        assert!(!fallback);

        let (opts, fallback) = worktree_version_options(&[], &supported);
        assert_eq!(opts, supported);
        assert!(fallback);

        let (opts, fallback) = worktree_version_options(&["6.0".to_string()], &supported);
        assert_eq!(opts, supported);
        assert!(fallback);
    }
}
