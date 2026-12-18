import fs from "node:fs";
import path from "node:path";
import type { HubConfig } from "../config.ts";
import { parseTicketBranch } from "../ticket-key.ts";
import type { WorktreeInfo } from "../types.ts";

function isZabbixRemoteUrl(url: string): boolean {
  const trimmed = url.trim();
  return (
    /(?:\/|:)(?:zbx|zabbix)\/zabbix(?:\.git)?$/i.test(trimmed)
  );
}

async function runGit(args: readonly string[], cwd?: string): Promise<{ ok: boolean; stdout: string }> {
  const proc = Bun.spawn(["git", "--no-optional-locks", ...args], {
    cwd,
    stdout: "pipe",
    stderr: "pipe",
  });
  const [exitCode, stdout] = await Promise.all([
    proc.exited,
    new Response(proc.stdout).text(),
  ]);
  return { ok: exitCode === 0, stdout };
}

async function resolveZabbixRepoRoot(config: HubConfig): Promise<string | null> {
  const candidates: string[] = [];

  const cwdTop = await runGit(["rev-parse", "--show-toplevel"], config.originalCwd);
  if (cwdTop.ok && cwdTop.stdout.trim()) {
    candidates.push(cwdTop.stdout.trim());
  }

  for (const candidate of config.repoCandidates) {
    if (!candidates.includes(candidate)) {
      candidates.push(candidate);
    }
  }

  for (const candidate of candidates) {
    if (!fs.existsSync(candidate)) continue;
    const remote = await runGit(["-C", candidate, "remote", "get-url", "origin"]);
    if (remote.ok && isZabbixRemoteUrl(remote.stdout)) {
      try {
        return fs.realpathSync(candidate);
      } catch {
        return candidate;
      }
    }
  }

  return null;
}

interface RawWorktreeEntry {
  path: string;
  headSha: string;
  branch: string;
}

function parseWorktreePorcelain(output: string): RawWorktreeEntry[] {
  const entries: RawWorktreeEntry[] = [];
  let currentPath = "";
  let currentHead = "";
  let currentBranch = "";

  const flush = () => {
    if (currentPath && currentBranch) {
      entries.push({
        path: currentPath,
        headSha: currentHead,
        branch: currentBranch,
      });
    }
    currentPath = "";
    currentHead = "";
    currentBranch = "";
  };

  for (const rawLine of output.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) {
      flush();
      continue;
    }
    if (line.startsWith("worktree ")) {
      currentPath = line.slice("worktree ".length).trim();
    } else if (line.startsWith("HEAD ")) {
      currentHead = line.slice("HEAD ".length).trim();
    } else if (line.startsWith("branch ")) {
      const ref = line.slice("branch ".length).trim();
      currentBranch = ref.replace(/^refs\/heads\//, "");
    }
  }
  flush();

  return entries;
}

function parseGitStatus(stdout: string): {
  dirtyFiles: number;
  untrackedFiles: number;
  ahead: number;
  behind: number;
} {
  let dirtyFiles = 0;
  let untrackedFiles = 0;
  let ahead = 0;
  let behind = 0;

  for (const line of stdout.split(/\r?\n/)) {
    if (!line) continue;
    if (line.startsWith("## ")) {
      const aheadMatch = /ahead (\d+)/.exec(line);
      const behindMatch = /behind (\d+)/.exec(line);
      if (aheadMatch) ahead = Number(aheadMatch[1]);
      if (behindMatch) behind = Number(behindMatch[1]);
      continue;
    }
    if (line.startsWith("?? ")) {
      untrackedFiles++;
    } else {
      dirtyFiles++;
    }
  }

  return { dirtyFiles, untrackedFiles, ahead, behind };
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

export async function collectWorktrees(config: HubConfig): Promise<WorktreeInfo[]> {
  const repoRoot = await resolveZabbixRepoRoot(config);
  if (!repoRoot) return [];

  const listRes = await runGit(["-C", repoRoot, "worktree", "list", "--porcelain"]);
  if (!listRes.ok) {
    throw new Error("git worktree list failed");
  }

  const rawEntries = parseWorktreePorcelain(listRes.stdout);
  const ticketEntries = rawEntries
    .map((entry) => ({
      entry,
      parsed: parseTicketBranch(entry.branch),
    }))
    .filter(
      (item): item is { entry: RawWorktreeEntry; parsed: NonNullable<ReturnType<typeof parseTicketBranch>> } =>
        item.parsed !== null && fs.existsSync(item.entry.path),
    );

  return mapLimited(ticketEntries, 6, async ({ entry, parsed }) => {
    const [statusRes, diffRes] = await Promise.all([
      runGit(["-C", entry.path, "status", "--porcelain=v1", "--branch"]),
      runGit(["-C", entry.path, "diff", "--shortstat"]),
    ]);

    const status = statusRes.ok
      ? parseGitStatus(statusRes.stdout)
      : { dirtyFiles: 0, untrackedFiles: 0, ahead: 0, behind: 0 };

    let resolvedPath = entry.path;
    try {
      resolvedPath = fs.realpathSync(entry.path);
    } catch {
      resolvedPath = path.resolve(entry.path);
    }

    return {
      path: resolvedPath,
      branch: entry.branch,
      ticketKey: parsed.ticketKey,
      version: parsed.version,
      dirtyFiles: status.dirtyFiles,
      untrackedFiles: status.untrackedFiles,
      ahead: status.ahead,
      behind: status.behind,
      diffStat: diffRes.ok ? diffRes.stdout.trim() : "",
      headSha: entry.headSha.slice(0, 8),
    };
  });
}
