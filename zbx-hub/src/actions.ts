import type { HubConfig } from "./config.ts";
import {
  closeWorkspace,
  focusWorkspace,
  openInWorkspace,
} from "./sync/workspace.ts";
import type { TaskRecord, WorktreeInfo } from "./types.ts";

export function selectWorktree(
  task: TaskRecord,
  versionIndex: number,
): WorktreeInfo | null {
  if (task.worktrees.length === 0) return null;
  const idx =
    ((versionIndex % task.worktrees.length) + task.worktrees.length) %
    task.worktrees.length;
  return task.worktrees[idx] ?? null;
}

export async function openExternalUrl(url: string): Promise<void> {
  const proc = Bun.spawn(["open", url], {
    stdout: "ignore",
    stderr: "pipe",
  });
  const exitCode = await proc.exited;
  if (exitCode !== 0) {
    const stderr = await new Response(proc.stderr).text();
    throw new Error(stderr.trim() || `Failed to open URL: ${url}`);
  }
}

export async function focusTaskWorkspace(
  config: HubConfig,
  task: TaskRecord,
  versionIndex = 0,
): Promise<string> {
  const wt = selectWorktree(task, versionIndex);
  if (wt) {
    const name = wt.branch.replace(/\./g, "_");
    await focusWorkspace(config, wt.path, name);
    return `Focused ${wt.branch}`;
  }

  const session = task.sessions[0];
  if (session) {
    await focusWorkspace(config, session.cwd || config.originalCwd, session.name);
    return `Focused ${session.name}`;
  }

  throw new Error(`No worktree for ${task.key} — run: zb w ${task.key}`);
}

export async function openLazygitForTask(
  config: HubConfig,
  task: TaskRecord,
  versionIndex = 0,
): Promise<string> {
  const wt = selectWorktree(task, versionIndex);
  if (!wt) {
    throw new Error(`No local worktree for ${task.key}`);
  }
  const name = wt.branch.replace(/\./g, "_");
  await openInWorkspace(config, wt.path, name, ["lazygit"]);
  return `Opened lazygit in ${wt.branch}`;
}

export async function closeTaskSession(
  config: HubConfig,
  sessionId: string,
): Promise<string> {
  await closeWorkspace(config, sessionId);
  return `Closed session ${sessionId}`;
}
