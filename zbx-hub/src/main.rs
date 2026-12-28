mod actions;
mod agent_log;
mod config;
mod db;
mod domain;
mod fuzzy;
mod http;
mod keychain;
mod sync;
mod ticket_key;
mod types;
mod ui;

use std::env;
use std::io::{self, ErrorKind, Write};
use std::process;
use std::thread;
use std::time::Duration;

use crate::actions::focus_task_workspace;
use crate::config::load_config;
use crate::db::{mark_task_read, open_db};
use crate::sync::{build_snapshot, sync_all};
use crate::types::now_ms;
use crate::ui::format::format_relative_time;

fn write_stdout(text: &str) {
    let mut out = io::stdout().lock();
    if let Err(err) = out.write_all(text.as_bytes()).and_then(|_| out.flush()) {
        if err.kind() == ErrorKind::BrokenPipe {
            process::exit(0);
        }
        eprintln!("zbx-hub stdout error: {err}");
        process::exit(1);
    }
}

fn print_help() {
    write_stdout(
        "Usage: zbx-hub [command]\n\n\
Commands:\n\
  (none)              Launch interactive Ratatui task cockpit\n\
  sync [--watch]      Sync Jira, Bitbucket, Jenkins, git, workspaces, and agents\n\
  json                Print current HubSnapshot JSON to stdout\n\
  status              Print one-line summary of cached tasks and sync health\n\
  mark-read <KEY>     Mark ticket comments/status/PRs as read\n\
  open <KEY>          Launch TUI with a ticket pre-selected\n\
  focus <KEY> [VER]   Focus (or create) workspace for a ticket\n\
  -h, --help          Show this help\n",
    );
}

fn run() -> i32 {
    let args: Vec<String> = env::args().skip(1).collect();
    let subcommand = args.first().map(String::as_str);

    if matches!(subcommand, Some("-h" | "--help" | "help")) {
        print_help();
        return 0;
    }

    let config = load_config();
    let mut db = match open_db(&config.db_path) {
        Ok(db) => db,
        Err(err) => {
            eprintln!("zbx-hub: {err}");
            return 1;
        }
    };

    let Some(cmd) = subcommand else {
        if let Err(err) = ui::run_tui(&db, &config, None) {
            eprintln!("zbx-hub: {err}");
            return 1;
        }
        return 0;
    };

    match cmd {
        "sync" => {
            let watch = args.iter().any(|a| a == "--watch");
            let run_once = |conn: &mut rusqlite::Connection| -> Result<(), String> {
                let snapshot = sync_all(conn, &config)?;
                let unread = snapshot
                    .tasks
                    .iter()
                    .filter(|t| !t.unread_comments.is_empty() || t.status_changed)
                    .count();
                let errors: Vec<String> = snapshot
                    .sync_statuses
                    .iter()
                    .filter(|s| !s.ok)
                    .map(|s| {
                        format!(
                            "{}: {}",
                            s.source.as_str(),
                            s.error.as_deref().unwrap_or("error")
                        )
                    })
                    .collect();
                let summary = format!("zbx-hub: synced {} tasks ({unread} unread)", snapshot.tasks.len());
                if errors.is_empty() {
                    write_stdout(&format!("{summary}\n"));
                } else {
                    write_stdout(&format!("{summary} [errors: {}]\n", errors.join("; ")));
                }
                Ok(())
            };

            if let Err(err) = run_once(&mut db) {
                eprintln!("zbx-hub sync error: {err}");
                return 1;
            }

            if watch {
                loop {
                    thread::sleep(Duration::from_millis(config.sync_interval_ms));
                    if let Err(err) = run_once(&mut db) {
                        eprintln!("zbx-hub sync error: {err}");
                    }
                }
            }
            0
        }
        "json" => {
            let snapshot = match build_snapshot(&db, &config) {
                Ok(s) => s,
                Err(err) => {
                    eprintln!("zbx-hub: {err}");
                    return 1;
                }
            };
            match serde_json::to_string_pretty(&snapshot) {
                Ok(json) => {
                    write_stdout(&format!("{json}\n"));
                    0
                }
                Err(err) => {
                    eprintln!("zbx-hub: failed to serialize JSON: {err}");
                    1
                }
            }
        }
        "status" => {
            let snapshot = match build_snapshot(&db, &config) {
                Ok(s) => s,
                Err(err) => {
                    eprintln!("zbx-hub: {err}");
                    return 1;
                }
            };
            let unread = snapshot
                .tasks
                .iter()
                .filter(|t| !t.unread_comments.is_empty() || t.status_changed)
                .count();
            let reviews = snapshot
                .tasks
                .iter()
                .filter(|t| t.has_pending_review)
                .count();
            let blocked = snapshot
                .tasks
                .iter()
                .filter(|t| {
                    matches!(
                        t.highest_agent_state,
                        Some(types::AgentState::Blocked | types::AgentState::Error)
                    )
                })
                .count();
            let errors: Vec<String> = snapshot
                .sync_statuses
                .iter()
                .filter(|s| !s.ok)
                .map(|s| {
                    format!(
                        "{}: {}",
                        s.source.as_str(),
                        s.error.as_deref().unwrap_or("error")
                    )
                })
                .collect();
            let synced = format_relative_time(snapshot.last_sync_at, now_ms());
            let err_part = if errors.is_empty() {
                String::new()
            } else {
                format!(" · errors({})", errors.join("; "))
            };
            write_stdout(&format!(
                "{} tasks · {unread} unread · {reviews} reviews · {blocked} blocked · synced {synced}{err_part}\n",
                snapshot.tasks.len()
            ));
            0
        }
        "mark-read" => {
            let Some(key) = args.get(1).map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty())
            else {
                eprintln!("Usage: zbx-hub mark-read <KEY>");
                return 2;
            };
            let snapshot = match build_snapshot(&db, &config) {
                Ok(s) => s,
                Err(err) => {
                    eprintln!("zbx-hub: {err}");
                    return 1;
                }
            };
            let Some(task) = snapshot.tasks.iter().find(|t| t.key == key) else {
                eprintln!("zbx-hub: task not found in cache: {key}");
                return 1;
            };
            if let Err(err) = mark_task_read(&db, task, now_ms()) {
                eprintln!("zbx-hub: {err}");
                return 1;
            }
            write_stdout(&format!("Marked {key} read\n"));
            0
        }
        "open" => {
            let Some(key) = args.get(1).map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty())
            else {
                eprintln!("Usage: zbx-hub open <KEY>");
                return 2;
            };
            if let Err(err) = ui::run_tui(&db, &config, Some(&key)) {
                eprintln!("zbx-hub: {err}");
                return 1;
            }
            0
        }
        "focus" => {
            let Some(key) = args.get(1).map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty())
            else {
                eprintln!("Usage: zbx-hub focus <KEY> [VERSION]");
                return 2;
            };
            let ver = args.get(2).map(|s| s.trim()).filter(|s| !s.is_empty());
            let snapshot = match build_snapshot(&db, &config) {
                Ok(s) => s,
                Err(err) => {
                    eprintln!("zbx-hub: {err}");
                    return 1;
                }
            };
            let Some(task) = snapshot.tasks.iter().find(|t| t.key == key) else {
                eprintln!("zbx-hub: task not found in cache: {key}");
                return 1;
            };
            let mut version_index = 0usize;
            if let Some(v) = ver {
                let suffix = format!("-{v}");
                let found = task.worktrees.iter().position(|wt| {
                    wt.version.as_deref() == Some(v) || wt.branch.ends_with(&suffix)
                });
                let Some(idx) = found else {
                    eprintln!("zbx-hub: version '{v}' not found for {key}");
                    return 1;
                };
                version_index = idx;
            }
            match focus_task_workspace(&config, task, version_index) {
                Ok(msg) => {
                    write_stdout(&format!("{msg}\n"));
                    0
                }
                Err(err) => {
                    eprintln!("zbx-hub: {err}");
                    1
                }
            }
        }
        other => {
            eprintln!("zbx-hub: unknown command '{other}'\n");
            print_help();
            2
        }
    }
}

fn main() {
    let code = run();
    if code != 0 {
        process::exit(code);
    }
}
