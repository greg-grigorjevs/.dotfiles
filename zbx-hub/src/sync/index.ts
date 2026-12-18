import type { Database } from "bun:sqlite";
import fs from "node:fs";
import path from "node:path";
import type { HubConfig } from "../config.ts";
import {
  getAllSyncStatus,
  getKv,
  getLastSyncTime,
  getReadStates,
  getTickets,
  pruneStaleTickets,
  setKv,
  setSyncStatus,
  upsertTickets,
} from "../db.ts";
import { buildTasks } from "../domain/tasks.ts";
import { normalizeBranchName } from "../ticket-key.ts";
import type {
  AgentStatus,
  DataSource,
  HubSnapshot,
  JenkinsBuildInfo,
  PullRequestInfo,
  WorkspaceSession,
  WorktreeInfo,
} from "../types.ts";
import { collectAgents } from "./agents.ts";
import { collectBitbucketPrs } from "./bitbucket.ts";
import { collectWorktrees } from "./git.ts";
import { collectJenkinsBuilds } from "./jenkins.ts";
import { collectJiraTickets } from "./jira.ts";
import { listWorkspaceSessions } from "./workspace.ts";

function parseArray<T>(raw: unknown): T[] {
  return Array.isArray(raw) ? (raw as T[]) : [];
}

function errorMessage(err: unknown): string {
  if (err instanceof Error) return err.message;
  return String(err);
}

export function buildSnapshot(db: Database, config: HubConfig): HubSnapshot {
  const tickets = getTickets(db);
  const worktrees = getKv<WorktreeInfo[]>(db, "worktrees", parseArray, []);
  const pullRequests = getKv<PullRequestInfo[]>(db, "pull_requests", parseArray, []);
  const jenkinsBuilds = getKv<JenkinsBuildInfo[]>(db, "jenkins_builds", parseArray, []);
  const sessions = getKv<WorkspaceSession[]>(db, "workspace_sessions", parseArray, []);
  const agents = getKv<AgentStatus[]>(db, "agents", parseArray, []);
  const readStates = getReadStates(db);
  const syncStatuses = getAllSyncStatus(db);
  const lastSyncAt = getLastSyncTime(db);

  const tasks = buildTasks({
    tickets,
    worktrees,
    pullRequests,
    jenkinsBuilds,
    sessions,
    agents,
    readStates,
    config,
  });

  return {
    generatedAt: Date.now(),
    lastSyncAt,
    syncStatuses,
    tasks,
  };
}

function writeSnapshotAtomic(snapshotPath: string, snapshot: HubSnapshot): void {
  fs.mkdirSync(path.dirname(snapshotPath), { recursive: true });
  const tmpPath = `${snapshotPath}.tmp.${process.pid}`;
  fs.writeFileSync(tmpPath, JSON.stringify(snapshot, null, 2), "utf8");
  fs.renameSync(tmpPath, snapshotPath);
}

export async function syncAll(
  db: Database,
  config: HubConfig,
): Promise<HubSnapshot> {
  const existingTickets = getTickets(db);
  const existingByKey = new Map(existingTickets.map((t) => [t.key, t]));
  const existingTrackedKeys = new Set(existingTickets.map((t) => t.key));

  const recordStatus = (
    source: DataSource,
    ok: boolean,
    error: string | null = null,
  ) => {
    setSyncStatus(db, {
      source,
      ok,
      error,
      updatedAt: Date.now(),
    });
  };

  // Stage 1: local git, workspace sessions, and Bitbucket PRs
  const [gitRes, sessionsRes] = await Promise.allSettled([
    collectWorktrees(config),
    listWorkspaceSessions(config),
  ]);

  const worktrees =
    gitRes.status === "fulfilled"
      ? gitRes.value
      : getKv<WorktreeInfo[]>(db, "worktrees", parseArray, []);

  if (gitRes.status === "fulfilled") {
    setKv(db, "worktrees", worktrees);
    recordStatus("git", true);
  } else {
    recordStatus("git", false, errorMessage(gitRes.reason));
  }

  const sessions =
    sessionsRes.status === "fulfilled"
      ? sessionsRes.value
      : getKv<WorkspaceSession[]>(db, "workspace_sessions", parseArray, []);

  if (sessionsRes.status === "fulfilled") {
    setKv(db, "workspace_sessions", sessions);
    recordStatus("workspace", true);
  } else {
    recordStatus("workspace", false, errorMessage(sessionsRes.reason));
  }

  const trackedForBitbucket = new Set<string>(existingTrackedKeys);
  for (const wt of worktrees) trackedForBitbucket.add(wt.ticketKey);
  for (const s of sessions) {
    if (s.ticketKey) trackedForBitbucket.add(s.ticketKey);
  }

  const [bbRes, agentsRes] = await Promise.allSettled([
    collectBitbucketPrs(config, trackedForBitbucket),
    collectAgents(config, sessions, worktrees),
  ]);

  const pullRequests =
    bbRes.status === "fulfilled"
      ? bbRes.value
      : getKv<PullRequestInfo[]>(db, "pull_requests", parseArray, []);

  if (bbRes.status === "fulfilled") {
    setKv(db, "pull_requests", pullRequests);
    recordStatus("bitbucket", true);
  } else {
    recordStatus("bitbucket", false, errorMessage(bbRes.reason));
  }

  if (agentsRes.status === "fulfilled") {
    setKv(db, "agents", agentsRes.value);
    recordStatus("agents", true);
  } else {
    recordStatus("agents", false, errorMessage(agentsRes.reason));
  }

  const extraTicketKeys = new Set<string>();
  const trackedBranches = new Set<string>();

  for (const wt of worktrees) {
    extraTicketKeys.add(wt.ticketKey);
    trackedBranches.add(normalizeBranchName(wt.branch));
  }
  for (const pr of pullRequests) {
    if (pr.ticketKey) extraTicketKeys.add(pr.ticketKey);
    if (pr.fromBranch) trackedBranches.add(normalizeBranchName(pr.fromBranch));
  }

  const maxPrUpdatedByKey = new Map<string, number>();
  for (const pr of pullRequests) {
    if (!pr.ticketKey) continue;
    const prev = maxPrUpdatedByKey.get(pr.ticketKey) ?? 0;
    if (pr.updatedDate > prev) maxPrUpdatedByKey.set(pr.ticketKey, pr.updatedDate);
  }

  // Stage 2: Jira & Jenkins
  const [jiraRes, jenkinsRes] = await Promise.allSettled([
    collectJiraTickets(config, existingByKey, extraTicketKeys),
    collectJenkinsBuilds(config, trackedBranches),
  ]);

  if (jiraRes.status === "fulfilled") {
    upsertTickets(db, jiraRes.value, maxPrUpdatedByKey);
    const activeKeys = new Set(jiraRes.value.map((t) => t.key));
    for (const k of extraTicketKeys) activeKeys.add(k);
    pruneStaleTickets(db, activeKeys);
    recordStatus("jira", true);
  } else {
    recordStatus("jira", false, errorMessage(jiraRes.reason));
  }

  if (jenkinsRes.status === "fulfilled") {
    setKv(db, "jenkins_builds", jenkinsRes.value);
    recordStatus("jenkins", true);
  } else {
    recordStatus("jenkins", false, errorMessage(jenkinsRes.reason));
  }

  const snapshot = buildSnapshot(db, config);
  writeSnapshotAtomic(config.snapshotPath, snapshot);
  return snapshot;
}
