import { Database } from "bun:sqlite";
import fs from "node:fs";
import path from "node:path";
import type {
  DataSource,
  ReadState,
  SourceSyncStatus,
  StatusChange,
  TaskRecord,
  Ticket,
  TicketComment,
} from "./types.ts";

interface TicketRow {
  key: string;
  summary: string;
  status: string;
  issue_type: string;
  priority: string;
  assignee: string;
  fix_versions_json: string;
  is_assigned: number;
  is_watched: number;
  updated_at: string;
  details_updated_at: string | null;
  description: string;
  comments_json: string;
  changelog_json: string;
  synced_at: number;
}

interface ReadStateRow {
  ticket_key: string;
  last_seen_status: string | null;
  last_seen_comment_id: string | null;
  last_seen_comment_created_ms: number | null;
  last_seen_pr_updated: number | null;
  updated_at: number;
}

interface SyncStatusRow {
  source: string;
  ok: number;
  error: string | null;
  updated_at: number;
}

interface KvRow {
  value_json: string;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseJsonSafe(raw: string): unknown {
  try {
    return JSON.parse(raw);
  } catch {
    return null;
  }
}

function parseStringArray(raw: string): string[] {
  const parsed = parseJsonSafe(raw);
  if (!Array.isArray(parsed)) return [];
  return parsed.filter((item): item is string => typeof item === "string");
}

function parseComments(raw: string): TicketComment[] {
  const parsed = parseJsonSafe(raw);
  if (!Array.isArray(parsed)) return [];
  const out: TicketComment[] = [];
  for (const item of parsed) {
    if (!isRecord(item)) continue;
    if (
      typeof item.id === "string" &&
      typeof item.author === "string" &&
      typeof item.created === "string" &&
      typeof item.body === "string"
    ) {
      out.push({
        id: item.id,
        author: item.author,
        authorDisplayName:
          typeof item.authorDisplayName === "string"
            ? item.authorDisplayName
            : item.author,
        created: item.created,
        createdMs:
          typeof item.createdMs === "number"
            ? item.createdMs
            : Date.parse(item.created) || 0,
        body: item.body,
      });
    }
  }
  return out;
}

function parseChangelog(raw: string): StatusChange[] {
  const parsed = parseJsonSafe(raw);
  if (!Array.isArray(parsed)) return [];
  const out: StatusChange[] = [];
  for (const item of parsed) {
    if (!isRecord(item)) continue;
    if (
      typeof item.id === "string" &&
      typeof item.author === "string" &&
      typeof item.created === "string" &&
      typeof item.fromStatus === "string" &&
      typeof item.toStatus === "string"
    ) {
      out.push({
        id: item.id,
        author: item.author,
        created: item.created,
        createdMs:
          typeof item.createdMs === "number"
            ? item.createdMs
            : Date.parse(item.created) || 0,
        fromStatus: item.fromStatus,
        toStatus: item.toStatus,
      });
    }
  }
  return out;
}

const VALID_SOURCES = new Set<string>([
  "git",
  "bitbucket",
  "jira",
  "jenkins",
  "workspace",
  "agents",
]);

function isDataSource(value: string): value is DataSource {
  return VALID_SOURCES.has(value);
}

export function openDb(dbPath: string): Database {
  if (dbPath !== ":memory:") {
    fs.mkdirSync(path.dirname(dbPath), { recursive: true });
  }

  const db = new Database(dbPath, { create: true });
  db.run("PRAGMA journal_mode = WAL;");
  db.run("PRAGMA busy_timeout = 5000;");

  db.run(`
    CREATE TABLE IF NOT EXISTS tickets (
      key TEXT PRIMARY KEY,
      summary TEXT NOT NULL,
      status TEXT NOT NULL,
      issue_type TEXT NOT NULL,
      priority TEXT NOT NULL,
      assignee TEXT NOT NULL,
      fix_versions_json TEXT NOT NULL,
      is_assigned INTEGER NOT NULL,
      is_watched INTEGER NOT NULL,
      updated_at TEXT NOT NULL,
      details_updated_at TEXT,
      description TEXT NOT NULL,
      comments_json TEXT NOT NULL,
      changelog_json TEXT NOT NULL,
      synced_at INTEGER NOT NULL
    );
  `);

  db.run(`
    CREATE TABLE IF NOT EXISTS read_state (
      ticket_key TEXT PRIMARY KEY,
      last_seen_status TEXT,
      last_seen_comment_id TEXT,
      last_seen_comment_created_ms INTEGER,
      last_seen_pr_updated INTEGER,
      updated_at INTEGER NOT NULL
    );
  `);

  db.run(`
    CREATE TABLE IF NOT EXISTS kv_cache (
      key TEXT PRIMARY KEY,
      value_json TEXT NOT NULL,
      updated_at INTEGER NOT NULL
    );
  `);

  db.run(`
    CREATE TABLE IF NOT EXISTS sync_status (
      source TEXT PRIMARY KEY,
      ok INTEGER NOT NULL,
      error TEXT,
      updated_at INTEGER NOT NULL
    );
  `);

  return db;
}

export function getTickets(db: Database): Ticket[] {
  const rows = db
    .query<TicketRow, []>(
      `SELECT key, summary, status, issue_type, priority, assignee,
              fix_versions_json, is_assigned, is_watched, updated_at,
              details_updated_at, description, comments_json, changelog_json, synced_at
       FROM tickets`,
    )
    .all();

  return rows.map((row) => ({
    key: row.key,
    summary: row.summary,
    status: row.status,
    issueType: row.issue_type,
    priority: row.priority,
    assignee: row.assignee,
    fixVersions: parseStringArray(row.fix_versions_json),
    isAssigned: row.is_assigned === 1,
    isWatched: row.is_watched === 1,
    updatedAt: row.updated_at,
    detailsUpdatedAt: row.details_updated_at,
    description: row.description,
    comments: parseComments(row.comments_json),
    changelog: parseChangelog(row.changelog_json),
    syncedAt: row.synced_at,
  }));
}

export function upsertTickets(
  db: Database,
  tickets: readonly Ticket[],
  maxPrUpdatedByKey?: ReadonlyMap<string, number>,
): void {
  const upsertTicketStmt = db.prepare(`
    INSERT INTO tickets (
      key, summary, status, issue_type, priority, assignee,
      fix_versions_json, is_assigned, is_watched, updated_at,
      details_updated_at, description, comments_json, changelog_json, synced_at
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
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
      synced_at = excluded.synced_at
  `);

  const hasReadStateStmt = db.prepare< { ticket_key: string }, [string] >(
    `SELECT ticket_key FROM read_state WHERE ticket_key = ?`,
  );

  const seedReadStateStmt = db.prepare(`
    INSERT OR IGNORE INTO read_state (
      ticket_key, last_seen_status, last_seen_comment_id,
      last_seen_comment_created_ms, last_seen_pr_updated, updated_at
    ) VALUES (?, ?, ?, ?, ?, ?)
  `);

  const now = Date.now();

  const tx = db.transaction((items: readonly Ticket[]) => {
    for (const ticket of items) {
      upsertTicketStmt.run(
        ticket.key,
        ticket.summary,
        ticket.status,
        ticket.issueType,
        ticket.priority,
        ticket.assignee,
        JSON.stringify(ticket.fixVersions),
        ticket.isAssigned ? 1 : 0,
        ticket.isWatched ? 1 : 0,
        ticket.updatedAt,
        ticket.detailsUpdatedAt,
        ticket.description,
        JSON.stringify(ticket.comments),
        JSON.stringify(ticket.changelog),
        ticket.syncedAt,
      );

      const existingReadState = hasReadStateStmt.get(ticket.key);
      if (!existingReadState) {
        const latestComment =
          ticket.comments.length > 0
            ? ticket.comments[ticket.comments.length - 1]
            : null;
        const prUpdated = maxPrUpdatedByKey?.get(ticket.key) ?? null;

        seedReadStateStmt.run(
          ticket.key,
          ticket.status,
          latestComment?.id ?? null,
          latestComment?.createdMs ?? null,
          prUpdated,
          now,
        );
      }
    }
  });

  tx(tickets);
}

export function pruneStaleTickets(db: Database, activeKeys: ReadonlySet<string>): void {
  const existing = db.query<{ key: string }, []>(`SELECT key FROM tickets`).all();
  const delStmt = db.prepare(`DELETE FROM tickets WHERE key = ?`);
  const tx = db.transaction(() => {
    for (const row of existing) {
      if (!activeKeys.has(row.key)) {
        delStmt.run(row.key);
      }
    }
  });
  tx();
}

export function getReadStates(db: Database): Map<string, ReadState> {
  const rows = db
    .query<ReadStateRow, []>(
      `SELECT ticket_key, last_seen_status, last_seen_comment_id,
              last_seen_comment_created_ms, last_seen_pr_updated, updated_at
       FROM read_state`,
    )
    .all();

  const map = new Map<string, ReadState>();
  for (const row of rows) {
    map.set(row.ticket_key, {
      ticketKey: row.ticket_key,
      lastSeenStatus: row.last_seen_status,
      lastSeenCommentId: row.last_seen_comment_id,
      lastSeenCommentCreatedMs: row.last_seen_comment_created_ms,
      lastSeenPrUpdated: row.last_seen_pr_updated,
      updatedAt: row.updated_at,
    });
  }
  return map;
}

export function markTaskRead(db: Database, task: TaskRecord, nowMs = Date.now()): void {
  const comments = task.ticket?.comments ?? [];
  const latestComment =
    comments.length > 0 ? comments[comments.length - 1] : null;

  let maxPrUpdated: number | null = null;
  for (const pr of task.pullRequests) {
    if (maxPrUpdated === null || pr.updatedDate > maxPrUpdated) {
      maxPrUpdated = pr.updatedDate;
    }
  }

  db.prepare(
    `
    INSERT INTO read_state (
      ticket_key, last_seen_status, last_seen_comment_id,
      last_seen_comment_created_ms, last_seen_pr_updated, updated_at
    ) VALUES (?, ?, ?, ?, ?, ?)
    ON CONFLICT(ticket_key) DO UPDATE SET
      last_seen_status = excluded.last_seen_status,
      last_seen_comment_id = COALESCE(excluded.last_seen_comment_id, read_state.last_seen_comment_id),
      last_seen_comment_created_ms = COALESCE(excluded.last_seen_comment_created_ms, read_state.last_seen_comment_created_ms),
      last_seen_pr_updated = COALESCE(excluded.last_seen_pr_updated, read_state.last_seen_pr_updated),
      updated_at = excluded.updated_at
  `,
  ).run(
    task.key,
    task.status || null,
    latestComment?.id ?? null,
    latestComment?.createdMs ?? null,
    maxPrUpdated,
    nowMs,
  );
}

export function setKv<T>(db: Database, key: string, value: T, nowMs = Date.now()): void {
  db.prepare(
    `
    INSERT INTO kv_cache (key, value_json, updated_at)
    VALUES (?, ?, ?)
    ON CONFLICT(key) DO UPDATE SET
      value_json = excluded.value_json,
      updated_at = excluded.updated_at
  `,
  ).run(key, JSON.stringify(value), nowMs);
}

export function getKv<T>(
  db: Database,
  key: string,
  parse: (raw: unknown) => T,
  fallback: T,
): T {
  const row = db
    .query<KvRow, [string]>(`SELECT value_json FROM kv_cache WHERE key = ?`)
    .get(key);
  if (!row) return fallback;
  const parsed = parseJsonSafe(row.value_json);
  if (parsed === null) return fallback;
  return parse(parsed);
}

export function setSyncStatus(db: Database, status: SourceSyncStatus): void {
  db.prepare(
    `
    INSERT INTO sync_status (source, ok, error, updated_at)
    VALUES (?, ?, ?, ?)
    ON CONFLICT(source) DO UPDATE SET
      ok = excluded.ok,
      error = excluded.error,
      updated_at = excluded.updated_at
  `,
  ).run(status.source, status.ok ? 1 : 0, status.error, status.updatedAt);
}

export function getAllSyncStatus(db: Database): SourceSyncStatus[] {
  const rows = db
    .query<SyncStatusRow, []>(
      `SELECT source, ok, error, updated_at FROM sync_status ORDER BY source`,
    )
    .all();

  const out: SourceSyncStatus[] = [];
  for (const row of rows) {
    if (!isDataSource(row.source)) continue;
    out.push({
      source: row.source,
      ok: row.ok === 1,
      error: row.error,
      updatedAt: row.updated_at,
    });
  }
  return out;
}

export function getLastSyncTime(db: Database): number | null {
  const row = db
    .query<{ max_ts: number | null }, []>(
      `SELECT MAX(updated_at) AS max_ts FROM sync_status`,
    )
    .get();
  return row?.max_ts ?? null;
}
