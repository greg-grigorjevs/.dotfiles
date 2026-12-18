pub mod agents;
pub mod bitbucket;
pub mod git;
pub mod jenkins;
pub mod jira;
pub mod workspace;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

use rusqlite::Connection;

use crate::config::HubConfig;
use crate::db::{
    get_all_sync_status, get_kv_vec, get_last_sync_time, get_read_states, get_tickets,
    prune_stale_tickets, set_kv, set_sync_status, upsert_tickets,
};
use crate::domain::{build_tasks, BuildTasksInput};
use crate::ticket_key::normalize_branch_name;
use crate::types::{
    now_ms, AgentStatus, DataSource, HubSnapshot, JenkinsBuildInfo, PullRequestInfo,
    SourceSyncStatus, Ticket, WorkspaceSession, WorktreeInfo,
};

pub fn map_limited<T, R, F>(items: &[T], limit: usize, f: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    if items.is_empty() {
        return Vec::new();
    }
    let worker_count = limit.max(1).min(items.len());
    let next_idx = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<R>>> =
        Mutex::new((0..items.len()).map(|_| None).collect());

    thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| loop {
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= items.len() {
                    break;
                }
                let val = f(&items[idx]);
                if let Ok(mut guard) = results.lock() {
                    guard[idx] = Some(val);
                }
            });
        }
    });

    results
        .into_inner()
        .expect("map_limited mutex poisoned")
        .into_iter()
        .map(|opt| opt.expect("every slot populated"))
        .collect()
}

pub fn build_snapshot(db: &Connection, config: &HubConfig) -> Result<HubSnapshot, String> {
    let tickets = get_tickets(db)?;
    let worktrees: Vec<WorktreeInfo> = get_kv_vec(db, "worktrees");
    let pull_requests: Vec<PullRequestInfo> = get_kv_vec(db, "pull_requests");
    let jenkins_builds: Vec<JenkinsBuildInfo> = get_kv_vec(db, "jenkins_builds");
    let sessions: Vec<WorkspaceSession> = get_kv_vec(db, "workspace_sessions");
    let agents: Vec<AgentStatus> = get_kv_vec(db, "agents");
    let read_states = get_read_states(db)?;
    let sync_statuses = get_all_sync_status(db)?;
    let last_sync_at = get_last_sync_time(db);

    let tasks = build_tasks(BuildTasksInput {
        tickets: &tickets,
        worktrees: &worktrees,
        pull_requests: &pull_requests,
        jenkins_builds: &jenkins_builds,
        sessions: &sessions,
        agents: &agents,
        read_states: &read_states,
        config,
    });

    Ok(HubSnapshot {
        generated_at: now_ms(),
        last_sync_at,
        sync_statuses,
        tasks,
    })
}

fn write_snapshot_atomic(snapshot_path: &Path, snapshot: &HubSnapshot) -> Result<(), String> {
    if let Some(parent) = snapshot_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create snapshot dir {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        "{}.tmp.{}",
        snapshot_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("snapshot.json"),
        std::process::id()
    );
    let tmp_path = snapshot_path.with_file_name(tmp_name);
    let json = serde_json::to_string_pretty(snapshot)
        .map_err(|e| format!("snapshot serialization failed: {e}"))?;
    fs::write(&tmp_path, json)
        .map_err(|e| format!("failed to write {}: {e}", tmp_path.display()))?;
    fs::rename(&tmp_path, snapshot_path).map_err(|e| {
        format!(
            "failed to rename {} -> {}: {e}",
            tmp_path.display(),
            snapshot_path.display()
        )
    })?;
    Ok(())
}

fn record_status(db: &Connection, source: DataSource, ok: bool, error: Option<String>) {
    let _ = set_sync_status(
        db,
        &SourceSyncStatus {
            source,
            ok,
            error,
            updated_at: now_ms(),
        },
    );
}

pub fn sync_all(db: &mut Connection, config: &HubConfig) -> Result<HubSnapshot, String> {
    let existing_tickets = get_tickets(db)?;
    let existing_by_key: HashMap<String, Ticket> = existing_tickets
        .iter()
        .map(|t| (t.key.clone(), t.clone()))
        .collect();
    let existing_tracked_keys: HashSet<String> =
        existing_tickets.iter().map(|t| t.key.clone()).collect();

    // Stage 1a: local git & workspace sessions
    let (git_res, sessions_res) = thread::scope(|scope| {
        let git_handle = scope.spawn(|| git::collect_worktrees(config));
        let sessions_handle = scope.spawn(|| workspace::list_workspace_sessions(config));
        (
            git_handle.join().unwrap_or_else(|_| Err("git thread panicked".to_string())),
            sessions_handle
                .join()
                .unwrap_or_else(|_| Err("workspace thread panicked".to_string())),
        )
    });

    let worktrees = match git_res {
        Ok(val) => {
            let _ = set_kv(db, "worktrees", &val, now_ms());
            record_status(db, DataSource::Git, true, None);
            val
        }
        Err(err) => {
            record_status(db, DataSource::Git, false, Some(err));
            get_kv_vec(db, "worktrees")
        }
    };

    let sessions = match sessions_res {
        Ok(val) => {
            let _ = set_kv(db, "workspace_sessions", &val, now_ms());
            record_status(db, DataSource::Workspace, true, None);
            val
        }
        Err(err) => {
            record_status(db, DataSource::Workspace, false, Some(err));
            get_kv_vec(db, "workspace_sessions")
        }
    };

    // Stage 1b: Bitbucket PRs & coding agents
    let mut tracked_for_bitbucket = existing_tracked_keys;
    for wt in &worktrees {
        tracked_for_bitbucket.insert(wt.ticket_key.clone());
    }
    for s in &sessions {
        if let Some(tk) = &s.ticket_key {
            tracked_for_bitbucket.insert(tk.clone());
        }
    }

    let (bb_res, agents_res) = thread::scope(|scope| {
        let bb_handle =
            scope.spawn(|| bitbucket::collect_bitbucket_prs(config, &tracked_for_bitbucket));
        let agents_handle =
            scope.spawn(|| agents::collect_agents(config, &sessions, &worktrees));
        (
            bb_handle
                .join()
                .unwrap_or_else(|_| Err("bitbucket thread panicked".to_string())),
            agents_handle
                .join()
                .unwrap_or_else(|_| Err("agents thread panicked".to_string())),
        )
    });

    let pull_requests = match bb_res {
        Ok(val) => {
            let _ = set_kv(db, "pull_requests", &val, now_ms());
            record_status(db, DataSource::Bitbucket, true, None);
            val
        }
        Err(err) => {
            record_status(db, DataSource::Bitbucket, false, Some(err));
            get_kv_vec(db, "pull_requests")
        }
    };

    match agents_res {
        Ok(val) => {
            let _ = set_kv(db, "agents", &val, now_ms());
            record_status(db, DataSource::Agents, true, None);
        }
        Err(err) => {
            record_status(db, DataSource::Agents, false, Some(err));
        }
    }

    let mut extra_ticket_keys = HashSet::<String>::new();
    let mut tracked_branches = HashSet::<String>::new();

    for wt in &worktrees {
        extra_ticket_keys.insert(wt.ticket_key.clone());
        tracked_branches.insert(normalize_branch_name(&wt.branch));
    }
    for pr in &pull_requests {
        if let Some(tk) = &pr.ticket_key {
            extra_ticket_keys.insert(tk.clone());
        }
        if !pr.from_branch.is_empty() {
            tracked_branches.insert(normalize_branch_name(&pr.from_branch));
        }
    }

    let mut max_pr_updated_by_key = HashMap::<String, i64>::new();
    for pr in &pull_requests {
        let Some(tk) = &pr.ticket_key else {
            continue;
        };
        let entry = max_pr_updated_by_key.entry(tk.clone()).or_insert(0);
        if pr.updated_date > *entry {
            *entry = pr.updated_date;
        }
    }

    // Stage 2: Jira & Jenkins
    let (jira_res, jenkins_res) = thread::scope(|scope| {
        let jira_handle = scope.spawn(|| {
            jira::collect_jira_tickets(config, &existing_by_key, &extra_ticket_keys)
        });
        let jenkins_handle =
            scope.spawn(|| jenkins::collect_jenkins_builds(config, &tracked_branches));
        (
            jira_handle
                .join()
                .unwrap_or_else(|_| Err("jira thread panicked".to_string())),
            jenkins_handle
                .join()
                .unwrap_or_else(|_| Err("jenkins thread panicked".to_string())),
        )
    });

    match jira_res {
        Ok(tickets) => {
            upsert_tickets(db, &tickets, Some(&max_pr_updated_by_key))?;
            let mut active_keys: HashSet<String> =
                tickets.iter().map(|t| t.key.clone()).collect();
            for k in &extra_ticket_keys {
                active_keys.insert(k.clone());
            }
            prune_stale_tickets(db, &active_keys)?;
            record_status(db, DataSource::Jira, true, None);
        }
        Err(err) => {
            record_status(db, DataSource::Jira, false, Some(err));
        }
    }

    match jenkins_res {
        Ok(builds) => {
            let _ = set_kv(db, "jenkins_builds", &builds, now_ms());
            record_status(db, DataSource::Jenkins, true, None);
        }
        Err(err) => {
            record_status(db, DataSource::Jenkins, false, Some(err));
        }
    }

    let snapshot = build_snapshot(db, config)?;
    write_snapshot_atomic(&config.snapshot_path, &snapshot)?;
    Ok(snapshot)
}
