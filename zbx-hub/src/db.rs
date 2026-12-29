use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::types::{
    now_ms, parse_iso_ms, DataSource, ReadState, SourceSyncStatus, StatusChange, TaskRecord,
    Ticket, TicketAttachment, TicketComment,
};

pub fn open_db(db_path: &Path) -> Result<Connection, String> {
    let conn = if db_path == Path::new(":memory:") {
        Connection::open_in_memory().map_err(|e| format!("open_in_memory failed: {e}"))?
    } else {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create state dir {}: {e}", parent.display()))?;
        }
        Connection::open(db_path)
            .map_err(|e| format!("failed to open {}: {e}", db_path.display()))?
    };

    conn.busy_timeout(Duration::from_millis(5000))
        .map_err(|e| format!("failed to set busy_timeout: {e}"))?;

    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA busy_timeout = 5000;

        CREATE TABLE IF NOT EXISTS tickets (
          key TEXT PRIMARY KEY,
          summary TEXT NOT NULL,
          status TEXT NOT NULL,
          issue_type TEXT NOT NULL,
          priority TEXT NOT NULL,
          assignee TEXT NOT NULL,
          fix_versions_json TEXT NOT NULL,
          affected_versions_json TEXT,
          is_assigned INTEGER NOT NULL,
          is_watched INTEGER NOT NULL,
          created_at TEXT,
          updated_at TEXT NOT NULL,
          details_updated_at TEXT,
          description TEXT NOT NULL,
          comments_json TEXT NOT NULL,
          changelog_json TEXT NOT NULL,
          attachments_json TEXT,
          synced_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS read_state (
          ticket_key TEXT PRIMARY KEY,
          last_seen_status TEXT,
          last_seen_comment_id TEXT,
          last_seen_comment_created_ms INTEGER,
          last_seen_pr_updated INTEGER,
          last_interacted_at INTEGER,
          updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS kv_cache (
          key TEXT PRIMARY KEY,
          value_json TEXT NOT NULL,
          updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS sync_status (
          source TEXT PRIMARY KEY,
          ok INTEGER NOT NULL,
          error TEXT,
          updated_at INTEGER NOT NULL
        );
        ",
    )
    .map_err(|e| format!("failed to initialize database schema: {e}"))?;

    let (has_attachments_col, has_affected_versions_col, has_created_at_col): (bool, bool, bool) = {
        let mut stmt = conn
            .prepare("PRAGMA table_info(tickets)")
            .map_err(|e| format!("failed to inspect tickets schema: {e}"))?;
        let cols = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| format!("failed to read tickets columns: {e}"))?;
        let mut has_attachments = false;
        let mut has_affected_versions = false;
        let mut has_created_at = false;
        for col in cols {
            let name = col.map_err(|e| format!("column read failed: {e}"))?;
            if name == "attachments_json" {
                has_attachments = true;
            } else if name == "affected_versions_json" {
                has_affected_versions = true;
            } else if name == "created_at" {
                has_created_at = true;
            }
        }
        (has_attachments, has_affected_versions, has_created_at)
    };
    if !has_attachments_col {
        conn.execute("ALTER TABLE tickets ADD COLUMN attachments_json TEXT", [])
            .map_err(|e| format!("failed to add attachments_json column: {e}"))?;
    }
    if !has_affected_versions_col {
        conn.execute(
            "ALTER TABLE tickets ADD COLUMN affected_versions_json TEXT",
            [],
        )
        .map_err(|e| format!("failed to add affected_versions_json column: {e}"))?;
    }
    if !has_created_at_col {
        conn.execute("ALTER TABLE tickets ADD COLUMN created_at TEXT", [])
            .map_err(|e| format!("failed to add created_at column: {e}"))?;
    }

    let has_last_interacted_col: bool = {
        let mut stmt = conn
            .prepare("PRAGMA table_info(read_state)")
            .map_err(|e| format!("failed to inspect read_state schema: {e}"))?;
        let cols = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| format!("failed to read read_state columns: {e}"))?;
        let mut found = false;
        for col in cols {
            if col.map_err(|e| format!("column read failed: {e}"))? == "last_interacted_at" {
                found = true;
            }
        }
        found
    };
    if !has_last_interacted_col {
        conn.execute(
            "ALTER TABLE read_state ADD COLUMN last_interacted_at INTEGER",
            [],
        )
        .map_err(|e| format!("failed to add last_interacted_at column: {e}"))?;
    }

    Ok(conn)
}

fn parse_string_array(raw: &str) -> Vec<String> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|v| match v {
            Value::String(s) => Some(s),
            _ => None,
        })
        .collect()
}

fn parse_comments(raw: &str) -> Vec<TicketComment> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let (Some(id), Some(author), Some(created), Some(body)) = (
            obj.get("id").and_then(Value::as_str),
            obj.get("author").and_then(Value::as_str),
            obj.get("created").and_then(Value::as_str),
            obj.get("body").and_then(Value::as_str),
        ) else {
            continue;
        };
        let author_display_name = obj
            .get("authorDisplayName")
            .and_then(Value::as_str)
            .unwrap_or(author)
            .to_string();
        let created_ms = obj
            .get("createdMs")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| parse_iso_ms(created));

        out.push(TicketComment {
            id: id.to_string(),
            author: author.to_string(),
            author_display_name,
            created: created.to_string(),
            created_ms,
            body: body.to_string(),
        });
    }
    out
}

fn parse_changelog(raw: &str) -> Vec<StatusChange> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let (Some(id), Some(author), Some(created), Some(from_status), Some(to_status)) = (
            obj.get("id").and_then(Value::as_str),
            obj.get("author").and_then(Value::as_str),
            obj.get("created").and_then(Value::as_str),
            obj.get("fromStatus").and_then(Value::as_str),
            obj.get("toStatus").and_then(Value::as_str),
        ) else {
            continue;
        };
        let created_ms = obj
            .get("createdMs")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| parse_iso_ms(created));

        out.push(StatusChange {
            id: id.to_string(),
            author: author.to_string(),
            created: created.to_string(),
            created_ms,
            from_status: from_status.to_string(),
            to_status: to_status.to_string(),
        });
    }
    out
}

fn parse_attachments(raw: &str) -> Vec<TicketAttachment> {
    serde_json::from_str::<Vec<TicketAttachment>>(raw).unwrap_or_default()
}

pub fn get_tickets(db: &Connection) -> Result<Vec<Ticket>, String> {
    let mut stmt = db
        .prepare(
            "SELECT key, summary, status, issue_type, priority, assignee,
                    fix_versions_json, is_assigned, is_watched, updated_at,
                    details_updated_at, description, comments_json, changelog_json,
                    attachments_json, synced_at, affected_versions_json, created_at
             FROM tickets",
        )
        .map_err(|e| format!("get_tickets prepare failed: {e}"))?;

    let rows = stmt
        .query_map([], |row| {
            let fix_versions_json: String = row.get(6)?;
            let is_assigned: i64 = row.get(7)?;
            let is_watched: i64 = row.get(8)?;
            let details_updated_at: Option<String> = row.get(10)?;
            let comments_json: String = row.get(12)?;
            let changelog_json: String = row.get(13)?;
            let attachments_json: Option<String> = row.get(14)?;
            let affected_versions_json: Option<String> = row.get(16)?;
            let created_at: Option<String> = row.get(17)?;

            Ok(Ticket {
                key: row.get(0)?,
                summary: row.get(1)?,
                status: row.get(2)?,
                issue_type: row.get(3)?,
                priority: row.get(4)?,
                assignee: row.get(5)?,
                fix_versions: parse_string_array(&fix_versions_json),
                affected_versions: affected_versions_json
                    .as_deref()
                    .map(parse_string_array)
                    .unwrap_or_default(),
                is_assigned: is_assigned == 1,
                is_watched: is_watched == 1,
                created_at: created_at.unwrap_or_default(),
                updated_at: row.get(9)?,
                // Force a one-time detail re-fetch for legacy rows missing attachments_json
                // so they pick up both attachments and full untruncated comment bodies.
                details_updated_at: attachments_json.as_ref().and(details_updated_at),
                description: row.get(11)?,
                comments: parse_comments(&comments_json),
                changelog: parse_changelog(&changelog_json),
                attachments: attachments_json
                    .as_deref()
                    .map(parse_attachments)
                    .unwrap_or_default(),
                synced_at: row.get(15)?,
            })
        })
        .map_err(|e| format!("get_tickets query failed: {e}"))?;

    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| format!("get_tickets row failed: {e}"))?);
    }
    Ok(out)
}

pub fn upsert_tickets(
    db: &mut Connection,
    tickets: &[Ticket],
    max_pr_updated_by_key: Option<&HashMap<String, i64>>,
) -> Result<(), String> {
    let now = now_ms();
    let tx = db
        .transaction()
        .map_err(|e| format!("upsert_tickets tx begin failed: {e}"))?;

    {
        let mut upsert_ticket_stmt = tx
            .prepare(
                "INSERT INTO tickets (
                  key, summary, status, issue_type, priority, assignee,
                  fix_versions_json, is_assigned, is_watched, updated_at,
                  details_updated_at, description, comments_json, changelog_json,
                  attachments_json, synced_at, affected_versions_json, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                ON CONFLICT(key) DO UPDATE SET
                  summary = excluded.summary,
                  status = excluded.status,
                  issue_type = excluded.issue_type,
                  priority = excluded.priority,
                  assignee = excluded.assignee,
                  fix_versions_json = excluded.fix_versions_json,
                  is_assigned = excluded.is_assigned,
                  is_watched = excluded.is_watched,
                  updated_at = excluded.updated_at,
                  details_updated_at = excluded.details_updated_at,
                  description = excluded.description,
                  comments_json = excluded.comments_json,
                  changelog_json = excluded.changelog_json,
                  attachments_json = excluded.attachments_json,
                  synced_at = excluded.synced_at,
                  affected_versions_json = excluded.affected_versions_json,
                  created_at = excluded.created_at",
            )
            .map_err(|e| format!("upsert prepare failed: {e}"))?;

        let mut has_read_state_stmt = tx
            .prepare("SELECT ticket_key FROM read_state WHERE ticket_key = ?1")
            .map_err(|e| format!("has_read_state prepare failed: {e}"))?;

        let mut seed_read_state_stmt = tx
            .prepare(
                "INSERT OR IGNORE INTO read_state (
                  ticket_key, last_seen_status, last_seen_comment_id,
                  last_seen_comment_created_ms, last_seen_pr_updated, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .map_err(|e| format!("seed_read_state prepare failed: {e}"))?;

        for ticket in tickets {
            let fix_json = serde_json::to_string(&ticket.fix_versions)
                .map_err(|e| format!("serialize fix_versions failed: {e}"))?;
            let affected_json = serde_json::to_string(&ticket.affected_versions)
                .map_err(|e| format!("serialize affected_versions failed: {e}"))?;
            let comments_json = serde_json::to_string(&ticket.comments)
                .map_err(|e| format!("serialize comments failed: {e}"))?;
            let changelog_json = serde_json::to_string(&ticket.changelog)
                .map_err(|e| format!("serialize changelog failed: {e}"))?;
            let attachments_json = serde_json::to_string(&ticket.attachments)
                .map_err(|e| format!("serialize attachments failed: {e}"))?;

            upsert_ticket_stmt
                .execute(params![
                    ticket.key,
                    ticket.summary,
                    ticket.status,
                    ticket.issue_type,
                    ticket.priority,
                    ticket.assignee,
                    fix_json,
                    if ticket.is_assigned { 1 } else { 0 },
                    if ticket.is_watched { 1 } else { 0 },
                    ticket.updated_at,
                    ticket.details_updated_at,
                    ticket.description,
                    comments_json,
                    changelog_json,
                    attachments_json,
                    ticket.synced_at,
                    affected_json,
                    ticket.created_at,
                ])
                .map_err(|e| format!("upsert_ticket execute failed: {e}"))?;

            let existing_read_state: Option<String> = has_read_state_stmt
                .query_row(params![ticket.key], |row| row.get(0))
                .optional()
                .map_err(|e| format!("has_read_state query failed: {e}"))?;

            if existing_read_state.is_none() {
                let latest_comment = ticket.comments.last();
                let pr_updated = max_pr_updated_by_key.and_then(|m| m.get(&ticket.key).copied());

                seed_read_state_stmt
                    .execute(params![
                        ticket.key,
                        ticket.status,
                        latest_comment.map(|c| c.id.as_str()),
                        latest_comment.map(|c| c.created_ms),
                        pr_updated,
                        now,
                    ])
                    .map_err(|e| format!("seed_read_state execute failed: {e}"))?;
            }
        }
    }

    tx.commit()
        .map_err(|e| format!("upsert_tickets commit failed: {e}"))
}

pub fn prune_stale_tickets(
    db: &mut Connection,
    active_keys: &HashSet<String>,
) -> Result<(), String> {
    let existing_keys: Vec<String> = {
        let mut stmt = db
            .prepare("SELECT key FROM tickets")
            .map_err(|e| format!("prune select prepare failed: {e}"))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| format!("prune select query failed: {e}"))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| format!("prune row failed: {e}"))?);
        }
        out
    };

    let tx = db
        .transaction()
        .map_err(|e| format!("prune tx begin failed: {e}"))?;
    {
        let mut del_stmt = tx
            .prepare("DELETE FROM tickets WHERE key = ?1")
            .map_err(|e| format!("prune delete prepare failed: {e}"))?;
        for key in existing_keys {
            if !active_keys.contains(&key) {
                del_stmt
                    .execute(params![key])
                    .map_err(|e| format!("prune delete execute failed: {e}"))?;
            }
        }
    }
    tx.commit()
        .map_err(|e| format!("prune tx commit failed: {e}"))
}

pub fn get_read_states(db: &Connection) -> Result<HashMap<String, ReadState>, String> {
    let mut stmt = db
        .prepare(
            "SELECT ticket_key, last_seen_status, last_seen_comment_id,
                    last_seen_comment_created_ms, last_seen_pr_updated,
                    last_interacted_at, updated_at
             FROM read_state",
        )
        .map_err(|e| format!("get_read_states prepare failed: {e}"))?;

    let rows = stmt
        .query_map([], |row| {
            Ok(ReadState {
                ticket_key: row.get(0)?,
                last_seen_status: row.get(1)?,
                last_seen_comment_id: row.get(2)?,
                last_seen_comment_created_ms: row.get(3)?,
                last_seen_pr_updated: row.get(4)?,
                last_interacted_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })
        .map_err(|e| format!("get_read_states query failed: {e}"))?;

    let mut map = HashMap::new();
    for row in rows {
        let state = row.map_err(|e| format!("get_read_states row failed: {e}"))?;
        map.insert(state.ticket_key.clone(), state);
    }
    Ok(map)
}

pub fn touch_task_interacted(
    db: &Connection,
    ticket_key: &str,
    now_ms_val: i64,
) -> Result<(), String> {
    db.execute(
        "INSERT INTO read_state (
          ticket_key, last_interacted_at, updated_at
        ) VALUES (?1, ?2, ?3)
        ON CONFLICT(ticket_key) DO UPDATE SET
          last_interacted_at = excluded.last_interacted_at,
          updated_at = excluded.updated_at",
        params![ticket_key, now_ms_val, now_ms_val],
    )
    .map_err(|e| format!("touch_task_interacted failed: {e}"))?;
    Ok(())
}

pub fn mark_task_read(db: &Connection, task: &TaskRecord, now_ms_val: i64) -> Result<(), String> {
    let latest_comment = task
        .ticket
        .as_ref()
        .and_then(|t| t.comments.last());

    let max_pr_updated = task
        .pull_requests
        .iter()
        .map(|pr| pr.updated_date)
        .max();

    let status_val = if task.status.is_empty() {
        None
    } else {
        Some(task.status.as_str())
    };

    db.execute(
        "INSERT INTO read_state (
          ticket_key, last_seen_status, last_seen_comment_id,
          last_seen_comment_created_ms, last_seen_pr_updated, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
        ON CONFLICT(ticket_key) DO UPDATE SET
          last_seen_status = excluded.last_seen_status,
          last_seen_comment_id = COALESCE(excluded.last_seen_comment_id, read_state.last_seen_comment_id),
          last_seen_comment_created_ms = COALESCE(excluded.last_seen_comment_created_ms, read_state.last_seen_comment_created_ms),
          last_seen_pr_updated = COALESCE(excluded.last_seen_pr_updated, read_state.last_seen_pr_updated),
          updated_at = excluded.updated_at",
        params![
            task.key,
            status_val,
            latest_comment.map(|c| c.id.as_str()),
            latest_comment.map(|c| c.created_ms),
            max_pr_updated,
            now_ms_val,
        ],
    )
    .map_err(|e| format!("mark_task_read failed: {e}"))?;

    Ok(())
}

pub fn set_kv<T: Serialize + ?Sized>(
    db: &Connection,
    key: &str,
    value: &T,
    now_ms_val: i64,
) -> Result<(), String> {
    let json = serde_json::to_string(value).map_err(|e| format!("set_kv serialize failed: {e}"))?;
    db.execute(
        "INSERT INTO kv_cache (key, value_json, updated_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET
           value_json = excluded.value_json,
           updated_at = excluded.updated_at",
        params![key, json, now_ms_val],
    )
    .map_err(|e| format!("set_kv execute failed: {e}"))?;
    Ok(())
}

pub fn get_kv<T: DeserializeOwned>(db: &Connection, key: &str) -> Option<T> {
    let raw: String = db
        .query_row(
            "SELECT value_json FROM kv_cache WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()?;

    serde_json::from_str::<T>(&raw).ok()
}

pub fn get_kv_vec<T: DeserializeOwned>(db: &Connection, key: &str) -> Vec<T> {
    let row: Option<String> = db
        .query_row(
            "SELECT value_json FROM kv_cache WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();

    let Some(raw) = row else {
        return Vec::new();
    };

    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };

    items
        .into_iter()
        .filter_map(|item| serde_json::from_value::<T>(item).ok())
        .collect()
}

pub fn set_sync_status(db: &Connection, status: &SourceSyncStatus) -> Result<(), String> {
    db.execute(
        "INSERT INTO sync_status (source, ok, error, updated_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(source) DO UPDATE SET
           ok = excluded.ok,
           error = excluded.error,
           updated_at = excluded.updated_at",
        params![
            status.source.as_str(),
            if status.ok { 1 } else { 0 },
            status.error,
            status.updated_at,
        ],
    )
    .map_err(|e| format!("set_sync_status failed: {e}"))?;
    Ok(())
}

pub fn get_all_sync_status(db: &Connection) -> Result<Vec<SourceSyncStatus>, String> {
    let mut stmt = db
        .prepare("SELECT source, ok, error, updated_at FROM sync_status ORDER BY source")
        .map_err(|e| format!("get_all_sync_status prepare failed: {e}"))?;

    let rows = stmt
        .query_map([], |row| {
            let source_str: String = row.get(0)?;
            let ok_int: i64 = row.get(1)?;
            let error: Option<String> = row.get(2)?;
            let updated_at: i64 = row.get(3)?;
            Ok((source_str, ok_int, error, updated_at))
        })
        .map_err(|e| format!("get_all_sync_status query failed: {e}"))?;

    let mut out = Vec::new();
    for row in rows {
        let (source_str, ok_int, error, updated_at) =
            row.map_err(|e| format!("get_all_sync_status row failed: {e}"))?;
        let Some(source) = DataSource::parse(&source_str) else {
            continue;
        };
        out.push(SourceSyncStatus {
            source,
            ok: ok_int == 1,
            error,
            updated_at,
        });
    }
    Ok(out)
}

pub fn get_last_sync_time(db: &Connection) -> Option<i64> {
    db.query_row("SELECT MAX(updated_at) AS max_ts FROM sync_status", [], |row| {
        row.get::<_, Option<i64>>(0)
    })
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use crate::config::load_config_from_env;
    use crate::domain::{build_tasks, BuildTasksInput};
    use crate::types::{now_ms, Ticket, TicketComment};

    use super::{get_read_states, get_tickets, mark_task_read, open_db, upsert_tickets};

    fn make_ticket(status: &str, updated_at: &str, comments: Vec<TicketComment>) -> Ticket {
        Ticket {
            key: "ZBX-28001".to_string(),
            summary: "Graph legend overlap".to_string(),
            status: status.to_string(),
            issue_type: "Problem report".to_string(),
            priority: "Major".to_string(),
            assignee: "ggrigorjevs".to_string(),
            fix_versions: vec!["7.0".to_string()],
            affected_versions: vec!["6.0".to_string()],
            is_assigned: true,
            is_watched: false,
            created_at: "2026-12-10T08:00:00.000+0200".to_string(),
            updated_at: updated_at.to_string(),
            details_updated_at: Some(updated_at.to_string()),
            description: "Details".to_string(),
            comments,
            changelog: Vec::new(),
            attachments: Vec::new(),
            synced_at: 1_000,
        }
    }

    fn initial_comment() -> TicketComment {
        TicketComment {
            id: "100".to_string(),
            author: "reviewer".to_string(),
            author_display_name: "Reviewer".to_string(),
            created: "2026-12-18T09:00:00.000+0200".to_string(),
            created_ms: 1_000,
            body: "Initial comment".to_string(),
        }
    }

    #[test]
    fn first_sync_seeds_read_state_with_zero_stale_unread_badges() {
        let mut db = open_db(Path::new(":memory:")).expect("open memory db");
        let config = load_config_from_env(&HashMap::new());

        let ticket = make_ticket(
            "In Progress",
            "2026-12-18T10:00:00.000+0200",
            vec![initial_comment()],
        );
        upsert_tickets(&mut db, &[ticket], None).expect("upsert");

        let read_states = get_read_states(&db).expect("read states");
        let rs = read_states.get("ZBX-28001").expect("seeded read_state");
        assert_eq!(rs.last_seen_status.as_deref(), Some("In Progress"));
        assert_eq!(rs.last_seen_comment_id.as_deref(), Some("100"));

        let tickets = get_tickets(&db).expect("tickets");
        let tasks = build_tasks(BuildTasksInput {
            tickets: &tickets,
            worktrees: &[],
            pull_requests: &[],
            jenkins_builds: &[],
            sessions: &[],
            agents: &[],
            read_states: &read_states,
            config: &config,
        });

        assert_eq!(tasks.len(), 1);
        assert!(tasks[0].unread_comments.is_empty());
        assert!(!tasks[0].status_changed);
    }

    #[test]
    fn subsequent_status_change_and_non_self_comment_trigger_unread_cleared_by_mark_task_read() {
        let mut db = open_db(Path::new(":memory:")).expect("open memory db");
        let config = load_config_from_env(&HashMap::new());

        let t1 = make_ticket(
            "In Progress",
            "2026-12-18T10:00:00.000+0200",
            vec![initial_comment()],
        );
        upsert_tickets(&mut db, &[t1], None).expect("initial upsert");

        let t2 = make_ticket(
            "Need Review",
            "2026-12-18T11:00:00.000+0200",
            vec![
                initial_comment(),
                TicketComment {
                    id: "101".to_string(),
                    author: "ggrigorjevs".to_string(),
                    author_display_name: "Self".to_string(),
                    created: "2026-12-18T10:30:00.000+0200".to_string(),
                    created_ms: 2_000,
                    body: "My own reply should not count as unread".to_string(),
                },
                TicketComment {
                    id: "102".to_string(),
                    author: "HunterCRS".to_string(),
                    author_display_name: "Hunter".to_string(),
                    created: "2026-12-18T11:00:00.000+0200".to_string(),
                    created_ms: 3_000,
                    body: "Please check edge case".to_string(),
                },
            ],
        );
        upsert_tickets(&mut db, &[t2], None).expect("second upsert");

        let tickets = get_tickets(&db).expect("tickets");
        let read_states = get_read_states(&db).expect("read states");
        let tasks_before = build_tasks(BuildTasksInput {
            tickets: &tickets,
            worktrees: &[],
            pull_requests: &[],
            jenkins_builds: &[],
            sessions: &[],
            agents: &[],
            read_states: &read_states,
            config: &config,
        });

        assert!(tasks_before[0].status_changed);
        assert_eq!(
            tasks_before[0].previous_seen_status.as_deref(),
            Some("In Progress")
        );
        let unread_ids: Vec<&str> = tasks_before[0]
            .unread_comments
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(unread_ids, vec!["102"]);

        mark_task_read(&db, &tasks_before[0], now_ms()).expect("mark read");

        let read_states_after = get_read_states(&db).expect("read states after");
        let tasks_after = build_tasks(BuildTasksInput {
            tickets: &tickets,
            worktrees: &[],
            pull_requests: &[],
            jenkins_builds: &[],
            sessions: &[],
            agents: &[],
            read_states: &read_states_after,
            config: &config,
        });

        assert!(!tasks_after[0].status_changed);
        assert!(tasks_after[0].unread_comments.is_empty());
    }

    #[test]
    fn touch_task_interacted_sets_last_interacted_at() {
        let db = open_db(Path::new(":memory:")).expect("open memory db");
        super::touch_task_interacted(&db, "ZBX-28001", 42_000).expect("touch");
        let states = get_read_states(&db).expect("read states");
        let rs = states.get("ZBX-28001").expect("state exists");
        assert_eq!(rs.last_interacted_at, Some(42_000));
    }
}
