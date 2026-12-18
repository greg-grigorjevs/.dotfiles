import type { HubConfig } from "../config.ts";
import { readSecretToken } from "../keychain.ts";
import type { StatusChange, Ticket, TicketComment } from "../types.ts";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function asString(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback;
}

function fieldName(value: unknown): string {
  if (typeof value === "string") return value;
  if (!isRecord(value)) return "";
  return (
    asString(value.name) ||
    asString(value.displayName) ||
    asString(value.value) ||
    asString(value.key)
  );
}

function cleanJiraText(raw: string, maxChars = 4000): string {
  const cleaned = raw
    .replace(/\r\n/g, "\n")
    .replace(/\{code(?::[^}]*)?\}/g, "```")
    .replace(/\{noformat\}/g, "```")
    .trim();
  if (cleaned.length <= maxChars) return cleaned;
  return `${cleaned.slice(0, maxChars)}\n… [truncated]`;
}

interface SearchHit {
  key: string;
  summary: string;
  status: string;
  issueType: string;
  priority: string;
  assignee: string;
  fixVersions: string[];
  updatedAt: string;
  isAssigned: boolean;
  isWatched: boolean;
}

async function jiraFetchJson(
  url: string,
  token: string,
): Promise<Record<string, unknown>> {
  const response = await fetch(url, {
    headers: {
      Accept: "application/json",
      Authorization: `Bearer ${token}`,
      "User-Agent": "Mozilla/5.0",
    },
    signal: AbortSignal.timeout(12_000),
  });

  if (!response.ok) {
    throw new Error(`Jira HTTP ${response.status}`);
  }

  const data: unknown = await response.json();
  if (!isRecord(data)) {
    throw new Error("Jira returned non-object JSON");
  }
  return data;
}

async function runJqlSearch(
  jiraUrl: string,
  token: string,
  jql: string,
): Promise<Record<string, unknown>[]> {
  const allIssues: Record<string, unknown>[] = [];
  let startAt = 0;

  while (true) {
    const url = new URL(`${jiraUrl}/rest/api/2/search`);
    url.searchParams.set("jql", jql);
    url.searchParams.set(
      "fields",
      "summary,status,issuetype,priority,assignee,fixVersions,updated",
    );
    url.searchParams.set("startAt", String(startAt));
    url.searchParams.set("maxResults", "100");

    const data = await jiraFetchJson(url.toString(), token);
    const issues = Array.isArray(data.issues) ? data.issues : [];
    for (const issue of issues) {
      if (isRecord(issue)) {
        allIssues.push(issue);
      }
    }

    const total = typeof data.total === "number" ? data.total : 0;
    if (issues.length === 0 || allIssues.length >= total) {
      break;
    }
    startAt += issues.length;
  }

  return allIssues;
}

function parseSearchHit(
  issue: Record<string, unknown>,
  flags: { isAssigned: boolean; isWatched: boolean },
): SearchHit | null {
  const key = asString(issue.key).toUpperCase();
  if (!key) return null;
  const fields = isRecord(issue.fields) ? issue.fields : {};

  const fixVersions: string[] = [];
  if (Array.isArray(fields.fixVersions)) {
    for (const v of fields.fixVersions) {
      const name = fieldName(v);
      if (name) fixVersions.push(name);
    }
  }

  return {
    key,
    summary: asString(fields.summary),
    status: fieldName(fields.status) || "Unknown",
    issueType: fieldName(fields.issuetype),
    priority: fieldName(fields.priority),
    assignee: fieldName(fields.assignee) || "Unassigned",
    fixVersions,
    updatedAt: asString(fields.updated),
    isAssigned: flags.isAssigned,
    isWatched: flags.isWatched,
  };
}

function parseComments(fields: Record<string, unknown>): TicketComment[] {
  const commentWrapper = isRecord(fields.comment) ? fields.comment : {};
  const rawComments = Array.isArray(commentWrapper.comments)
    ? commentWrapper.comments
    : [];

  const parsed: TicketComment[] = [];
  for (const c of rawComments) {
    if (!isRecord(c)) continue;
    const id = asString(c.id);
    const created = asString(c.created);
    const body = asString(c.body);
    if (!id) continue;

    const authorObj = isRecord(c.author) ? c.author : {};
    const author =
      asString(authorObj.name) ||
      asString(authorObj.key) ||
      asString(authorObj.displayName) ||
      "unknown";
    const authorDisplayName =
      asString(authorObj.displayName) || author;

    parsed.push({
      id,
      author,
      authorDisplayName,
      created,
      createdMs: Date.parse(created) || 0,
      body: cleanJiraText(body, 2500),
    });
  }

  parsed.sort((a, b) => a.createdMs - b.createdMs);
  return parsed.slice(-25);
}

function parseStatusChangelog(payload: Record<string, unknown>): StatusChange[] {
  const changelog = isRecord(payload.changelog) ? payload.changelog : {};
  const histories = Array.isArray(changelog.histories) ? changelog.histories : [];

  const changes: StatusChange[] = [];
  for (const h of histories) {
    if (!isRecord(h) || !Array.isArray(h.items)) continue;
    const id = asString(h.id);
    const created = asString(h.created);
    const authorObj = isRecord(h.author) ? h.author : {};
    const author =
      asString(authorObj.displayName) ||
      asString(authorObj.name) ||
      "unknown";

    for (const item of h.items) {
      if (!isRecord(item)) continue;
      if (asString(item.field).toLowerCase() !== "status") continue;

      changes.push({
        id: `${id}:${changes.length}`,
        author,
        created,
        createdMs: Date.parse(created) || 0,
        fromStatus: asString(item.fromString, "?"),
        toStatus: asString(item.toString, "?"),
      });
    }
  }

  changes.sort((a, b) => a.createdMs - b.createdMs);
  return changes.slice(-15);
}

async function mapLimited<T, R>(
  items: readonly T[],
  limit: number,
  fn: (item: T) => Promise<R>,
): Promise<R[]> {
  const results = new Array<R>(items.length);
  let nextIndex = 0;

  const workers = Array.from({ length: Math.min(limit, items.length) }, async () => {
    while (nextIndex < items.length) {
      const idx = nextIndex++;
      results[idx] = await fn(items[idx]!);
    }
  });

  await Promise.all(workers);
  return results;
}

export async function collectJiraTickets(
  config: HubConfig,
  existingByKey: ReadonlyMap<string, Ticket>,
  extraKeys: ReadonlySet<string>,
): Promise<Ticket[]> {
  const token = await readSecretToken({
    envVar: "ZBX_JIRA_TOKEN",
    service: config.jiraKeychainService,
    account: config.jiraUser,
  });

  const assignedJql =
    "project IN (ZBX, ZBXNEXT) AND assignee = currentUser() AND (statusCategory != Done OR updated >= -14d) ORDER BY updated DESC";
  const watchedJql =
    "project IN (ZBX, ZBXNEXT) AND watcher = currentUser() AND statusCategory != Done AND updated >= -60d ORDER BY updated DESC";

  const [assignedRaw, watchedRaw] = await Promise.all([
    runJqlSearch(config.jiraUrl, token, assignedJql),
    runJqlSearch(config.jiraUrl, token, watchedJql),
  ]);

  const hitByKey = new Map<string, SearchHit>();

  for (const raw of assignedRaw) {
    const hit = parseSearchHit(raw, { isAssigned: true, isWatched: false });
    if (hit) hitByKey.set(hit.key, hit);
  }

  for (const raw of watchedRaw) {
    const hit = parseSearchHit(raw, { isAssigned: false, isWatched: true });
    if (!hit) continue;
    const prev = hitByKey.get(hit.key);
    if (prev) {
      prev.isWatched = true;
    } else {
      hitByKey.set(hit.key, hit);
    }
  }

  const missingExtra = Array.from(extraKeys).filter((key) => !hitByKey.has(key));
  for (let i = 0; i < missingExtra.length; i += 50) {
    const batch = missingExtra.slice(i, i + 50);
    try {
      const batchRaw = await runJqlSearch(
        config.jiraUrl,
        token,
        `key IN (${batch.join(",")})`,
      );
      for (const raw of batchRaw) {
        const hit = parseSearchHit(raw, { isAssigned: false, isWatched: false });
        if (hit && !hitByKey.has(hit.key)) {
          hitByKey.set(hit.key, hit);
        }
      }
    } catch {
      // Ignore invalid/deleted extra keys so local branches don't break Jira sync
    }
  }

  const now = Date.now();
  const hits = Array.from(hitByKey.values());

  return mapLimited(hits, 5, async (hit) => {
    const existing = existingByKey.get(hit.key);
    if (
      existing &&
      existing.detailsUpdatedAt !== null &&
      existing.detailsUpdatedAt === hit.updatedAt
    ) {
      return {
        ...existing,
        summary: hit.summary,
        status: hit.status,
        issueType: hit.issueType,
        priority: hit.priority,
        assignee: hit.assignee,
        fixVersions: hit.fixVersions,
        isAssigned: hit.isAssigned,
        isWatched: hit.isWatched,
        updatedAt: hit.updatedAt,
        syncedAt: now,
      };
    }

    try {
      const url = new URL(
        `${config.jiraUrl}/rest/api/2/issue/${encodeURIComponent(hit.key)}`,
      );
      url.searchParams.set("expand", "changelog");
      url.searchParams.set("fields", "comment,description");

      const detail = await jiraFetchJson(url.toString(), token);
      const fields = isRecord(detail.fields) ? detail.fields : {};
      const description = cleanJiraText(asString(fields.description), 4000);
      const comments = parseComments(fields);
      const changelog = parseStatusChangelog(detail);

      return {
        key: hit.key,
        summary: hit.summary,
        status: hit.status,
        issueType: hit.issueType,
        priority: hit.priority,
        assignee: hit.assignee,
        fixVersions: hit.fixVersions,
        isAssigned: hit.isAssigned,
        isWatched: hit.isWatched,
        updatedAt: hit.updatedAt,
        detailsUpdatedAt: hit.updatedAt,
        description,
        comments,
        changelog,
        syncedAt: now,
      };
    } catch {
      return {
        key: hit.key,
        summary: hit.summary,
        status: hit.status,
        issueType: hit.issueType,
        priority: hit.priority,
        assignee: hit.assignee,
        fixVersions: hit.fixVersions,
        isAssigned: hit.isAssigned,
        isWatched: hit.isWatched,
        updatedAt: hit.updatedAt,
        detailsUpdatedAt: existing?.detailsUpdatedAt ?? null,
        description: existing?.description ?? "",
        comments: existing?.comments ?? [],
        changelog: existing?.changelog ?? [],
        syncedAt: now,
      };
    }
  });
}
