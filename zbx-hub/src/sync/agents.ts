import fs from "node:fs";
import path from "node:path";
import type { HubConfig } from "../config.ts";
import { extractTicketKey } from "../ticket-key.ts";
import type {
  AgentState,
  AgentStatus,
  WorkspaceSession,
  WorktreeInfo,
} from "../types.ts";

const WORKING_TTL_MS = 10 * 60 * 1000;
const OTHER_TTL_MS = 60 * 60 * 1000;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseAgentState(raw: unknown): AgentState | null {
  if (
    raw === "working" ||
    raw === "blocked" ||
    raw === "error" ||
    raw === "done" ||
    raw === "idle"
  ) {
    return raw;
  }
  return null;
}

function normalizePath(p: string): string {
  if (!p) return "";
  try {
    return fs.realpathSync(p);
  } catch {
    return path.resolve(p);
  }
}

function readAgentStatusFiles(
  agentsDir: string,
  nowMs: number,
): AgentStatus[] {
  if (!fs.existsSync(agentsDir)) return [];

  let entries: string[];
  try {
    entries = fs.readdirSync(agentsDir).filter((name) => name.endsWith(".json"));
  } catch {
    return [];
  }

  const out: AgentStatus[] = [];
  for (const file of entries) {
    const fullPath = path.join(agentsDir, file);
    try {
      const rawText = fs.readFileSync(fullPath, "utf8");
      const parsed: unknown = JSON.parse(rawText);
      if (!isRecord(parsed)) continue;

      const agent = typeof parsed.agent === "string" ? parsed.agent.trim() : "";
      const cwd = typeof parsed.cwd === "string" ? normalizePath(parsed.cwd) : "";
      const state = parseAgentState(parsed.state);
      const updatedAt =
        typeof parsed.updatedAt === "number" ? parsed.updatedAt : 0;

      if (!agent || !cwd || !state || updatedAt <= 0) continue;

      const age = nowMs - updatedAt;
      const ttl = state === "working" ? WORKING_TTL_MS : OTHER_TTL_MS;
      if (age > ttl) continue;

      const rawTicket =
        typeof parsed.ticketKey === "string"
          ? extractTicketKey(parsed.ticketKey)
          : null;

      out.push({
        agent,
        cwd,
        ticketKey: rawTicket ?? extractTicketKey(cwd),
        state,
        summary: typeof parsed.summary === "string" ? parsed.summary : "",
        source: "file",
        updatedAt,
      });
    } catch {
      // Ignore malformed status files
    }
  }

  return out;
}

async function detectProcessAgents(
  worktrees: readonly WorktreeInfo[],
  nowMs: number,
): Promise<AgentStatus[]> {
  const psProc = Bun.spawn(["ps", "-eo", "pid=,comm=,args="], {
    stdout: "pipe",
    stderr: "pipe",
  });
  const [psExit, psOut] = await Promise.all([
    psProc.exited,
    new Response(psProc.stdout).text(),
  ]);
  if (psExit !== 0 || !psOut.trim()) return [];

  const matchedPids: Array<{ pid: number; agent: string }> = [];
  for (const rawLine of psOut.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    const match = /^(\d+)\s+(\S+)\s+(.*)$/.exec(line);
    if (!match) continue;

    const pid = Number(match[1]);
    const comm = match[2] ?? "";
    const args = match[3] ?? "";
    const base = path.basename(comm).toLowerCase();

    if (base === "opencode" || /\bopencode\b/.test(args)) {
      matchedPids.push({ pid, agent: "opencode" });
    } else if (base === "agy" || /\bagy\b/.test(args)) {
      matchedPids.push({ pid, agent: "agy" });
    }
  }

  if (matchedPids.length === 0) return [];

  const pidList = matchedPids.map((p) => String(p.pid)).join(",");
  const lsofProc = Bun.spawn(["lsof", "-a", "-p", pidList, "-d", "cwd", "-Fn"], {
    stdout: "pipe",
    stderr: "pipe",
  });
  const [lsofExit, lsofOut] = await Promise.all([
    lsofProc.exited,
    new Response(lsofProc.stdout).text(),
  ]);
  if (lsofExit !== 0 || !lsofOut.trim()) return [];

  const pidToAgent = new Map<number, string>(
    matchedPids.map((item) => [item.pid, item.agent]),
  );
  const worktreePaths = new Set(worktrees.map((wt) => normalizePath(wt.path)));

  const results: AgentStatus[] = [];
  let currentPid: number | null = null;

  for (const line of lsofOut.split(/\r?\n/)) {
    if (line.startsWith("p")) {
      currentPid = Number(line.slice(1));
    } else if (line.startsWith("n") && currentPid !== null) {
      const cwd = normalizePath(line.slice(1));
      const agent = pidToAgent.get(currentPid);
      if (!agent || !cwd) continue;

      const ticketKey = extractTicketKey(cwd);
      if (!ticketKey && !worktreePaths.has(cwd)) continue;

      results.push({
        agent,
        cwd,
        ticketKey,
        state: "working",
        summary: `PID ${currentPid}`,
        source: "process",
        updatedAt: nowMs,
        pid: currentPid,
      });
    }
  }

  return results;
}

export async function collectAgents(
  config: HubConfig,
  sessions: readonly WorkspaceSession[],
  worktrees: readonly WorktreeInfo[],
): Promise<AgentStatus[]> {
  const nowMs = Date.now();
  const fileAgents = readAgentStatusFiles(config.agentsDir, nowMs);

  const seenCwd = new Set<string>();
  const combined: AgentStatus[] = [];

  for (const item of fileAgents) {
    seenCwd.add(item.cwd);
    combined.push(item);
  }

  for (const session of sessions) {
    if (!session.status || !session.cwd) continue;
    const normalizedCwd = normalizePath(session.cwd);
    if (seenCwd.has(normalizedCwd)) continue;
    seenCwd.add(normalizedCwd);
    combined.push({
      agent: "terminal",
      cwd: normalizedCwd,
      ticketKey: session.ticketKey ?? extractTicketKey(normalizedCwd),
      state: session.status,
      summary: `Session ${session.name}`,
      source: "workspace",
      updatedAt: nowMs,
    });
  }

  try {
    const procAgents = await detectProcessAgents(worktrees, nowMs);
    for (const proc of procAgents) {
      if (seenCwd.has(proc.cwd)) continue;
      seenCwd.add(proc.cwd);
      combined.push(proc);
    }
  } catch {
    // Process detection is best-effort fallback
  }

  return combined;
}
