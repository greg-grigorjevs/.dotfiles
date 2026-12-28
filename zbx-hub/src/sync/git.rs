use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use regex::Regex;

use crate::config::HubConfig;
use crate::sync::map_limited;
use crate::ticket_key::parse_ticket_branch;
use crate::types::WorktreeInfo;

fn is_zabbix_remote_url(url: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)(?:/|:)(?:zbx|zabbix)/zabbix(?:\.git)?$").expect("valid remote regex")
    });
    re.is_match(url.trim())
}

fn run_git(args: &[&str], cwd: Option<&Path>) -> (bool, String) {
    let mut cmd = Command::new("git");
    cmd.arg("--no-optional-locks");
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    match cmd.output() {
        Ok(out) => (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        ),
        Err(_) => (false, String::new()),
    }
}

pub fn resolve_zabbix_repo_root(config: &HubConfig) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if config.original_cwd.exists() {
        let (ok, stdout) = run_git(&["rev-parse", "--show-toplevel"], Some(&config.original_cwd));
        let top = stdout.trim();
        if ok && !top.is_empty() {
            candidates.push(PathBuf::from(top));
        }
    }

    for candidate in &config.repo_candidates {
        if !candidates.contains(candidate) {
            candidates.push(candidate.clone());
        }
    }

    for candidate in candidates {
        if !candidate.exists() {
            continue;
        }
        let cand_str = candidate.to_string_lossy();
        let (ok, stdout) = run_git(&["-C", &cand_str, "remote", "get-url", "origin"], None);
        if ok && is_zabbix_remote_url(&stdout) {
            return Some(fs::canonicalize(&candidate).unwrap_or(candidate));
        }
    }

    None
}

struct RawWorktreeEntry {
    path: String,
    head_sha: String,
    branch: String,
}

fn parse_worktree_porcelain(output: &str) -> Vec<RawWorktreeEntry> {
    let mut entries = Vec::new();
    let mut current_path = String::new();
    let mut current_head = String::new();
    let mut current_branch = String::new();

    let flush = |entries: &mut Vec<RawWorktreeEntry>,
                 current_path: &mut String,
                 current_head: &mut String,
                 current_branch: &mut String| {
        if !current_path.is_empty() && !current_branch.is_empty() {
            entries.push(RawWorktreeEntry {
                path: std::mem::take(current_path),
                head_sha: std::mem::take(current_head),
                branch: std::mem::take(current_branch),
            });
        } else {
            current_path.clear();
            current_head.clear();
            current_branch.clear();
        }
    };

    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            flush(
                &mut entries,
                &mut current_path,
                &mut current_head,
                &mut current_branch,
            );
            continue;
        }
        if let Some(rest) = line.strip_prefix("worktree ") {
            current_path = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("HEAD ") {
            current_head = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("branch ") {
            let reference = rest.trim();
            current_branch = reference
                .strip_prefix("refs/heads/")
                .unwrap_or(reference)
                .to_string();
        }
    }
    flush(
        &mut entries,
        &mut current_path,
        &mut current_head,
        &mut current_branch,
    );

    entries
}

struct GitStatusCounts {
    dirty_files: usize,
    untracked_files: usize,
    ahead: usize,
    behind: usize,
}

fn parse_git_status(stdout: &str) -> GitStatusCounts {
    static AHEAD_RE: OnceLock<Regex> = OnceLock::new();
    static BEHIND_RE: OnceLock<Regex> = OnceLock::new();
    let ahead_re = AHEAD_RE.get_or_init(|| Regex::new(r"ahead (\d+)").expect("valid ahead regex"));
    let behind_re =
        BEHIND_RE.get_or_init(|| Regex::new(r"behind (\d+)").expect("valid behind regex"));

    let mut dirty_files = 0usize;
    let mut untracked_files = 0usize;
    let mut ahead = 0usize;
    let mut behind = 0usize;

    for line in stdout.lines() {
        if line.is_empty() {
            continue;
        }
        if line.starts_with("## ") {
            if let Some(caps) = ahead_re.captures(line) {
                if let Some(m) = caps.get(1) {
                    ahead = m.as_str().parse().unwrap_or(0);
                }
            }
            if let Some(caps) = behind_re.captures(line) {
                if let Some(m) = caps.get(1) {
                    behind = m.as_str().parse().unwrap_or(0);
                }
            }
            continue;
        }
        if line.starts_with("?? ") {
            untracked_files += 1;
        } else {
            dirty_files += 1;
        }
    }

    GitStatusCounts {
        dirty_files,
        untracked_files,
        ahead,
        behind,
    }
}

pub fn collect_worktrees(config: &HubConfig) -> Result<Vec<WorktreeInfo>, String> {
    let Some(repo_root) = resolve_zabbix_repo_root(config) else {
        return Ok(Vec::new());
    };

    let root_str = repo_root.to_string_lossy();
    let (ok, list_stdout) = run_git(&["-C", &root_str, "worktree", "list", "--porcelain"], None);
    if !ok {
        return Err("git worktree list failed".to_string());
    }

    let raw_entries = parse_worktree_porcelain(&list_stdout);
    let ticket_entries: Vec<_> = raw_entries
        .into_iter()
        .filter_map(|entry| {
            let parsed = parse_ticket_branch(&entry.branch)?;
            if !Path::new(&entry.path).exists() {
                return None;
            }
            Some((entry, parsed))
        })
        .collect();

    let worktrees = map_limited(&ticket_entries, 6, |(entry, parsed)| {
        let ((status_ok, status_out), (diff_ok, diff_out), (log_ok, log_out)) =
            std::thread::scope(|s| {
                let h1 = s.spawn(|| {
                    run_git(
                        &["-C", &entry.path, "status", "--porcelain=v1", "--branch"],
                        None,
                    )
                });
                let h2 = s.spawn(|| run_git(&["-C", &entry.path, "diff", "--shortstat"], None));
                let h3 = s.spawn(|| run_git(&["-C", &entry.path, "log", "-1", "--format=%ct"], None));
                (
                    h1.join().unwrap_or((false, String::new())),
                    h2.join().unwrap_or((false, String::new())),
                    h3.join().unwrap_or((false, String::new())),
                )
            });

        let status = if status_ok {
            parse_git_status(&status_out)
        } else {
            GitStatusCounts {
                dirty_files: 0,
                untracked_files: 0,
                ahead: 0,
                behind: 0,
            }
        };

        let last_commit_at_ms = if log_ok {
            log_out
                .trim()
                .parse::<i64>()
                .map(|secs| secs.saturating_mul(1000))
                .unwrap_or(0)
        } else {
            0
        };

        let resolved_path = fs::canonicalize(&entry.path)
            .unwrap_or_else(|_| PathBuf::from(&entry.path))
            .to_string_lossy()
            .into_owned();

        let head_sha: String = entry.head_sha.chars().take(8).collect();

        WorktreeInfo {
            path: resolved_path,
            branch: entry.branch.clone(),
            ticket_key: parsed.ticket_key.clone(),
            version: parsed.version.clone(),
            dirty_files: status.dirty_files,
            untracked_files: status.untracked_files,
            ahead: status.ahead,
            behind: status.behind,
            diff_stat: if diff_ok {
                diff_out.trim().to_string()
            } else {
                String::new()
            },
            head_sha,
            last_commit_at_ms,
        }
    });

    Ok(worktrees)
}
