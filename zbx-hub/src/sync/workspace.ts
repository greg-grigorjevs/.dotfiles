import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import type { HubConfig } from "../config.ts";
import { extractTicketKey } from "../ticket-key.ts";
import type { AgentState, WorkspaceSession } from "../types.ts";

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

function findRexBinary(): boolean {
  const candidates = [
    process.env.REX_BIN_DIR ? path.join(process.env.REX_BIN_DIR, "rex") : "",
    path.join(
      os.homedir(),
      "Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex",
    ),
    "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex",
  ];
  for (const c of candidates) {
    if (c && fs.existsSync(c)) return true;
  }
  return Boolean(Bun.which("rex"));
}

export function resolveAdapterPath(config: HubConfig): string {
  const adaptersDir = path.join(config.hubDir, "adapters");
  const mode = config.adapter;

  if (mode === "rex") return path.join(adaptersDir, "rex.sh");
  if (mode === "tmux") return path.join(adaptersDir, "tmux.sh");
  if (mode === "plain") return path.join(adaptersDir, "plain.sh");

  if (mode !== "auto") {
    return mode;
  }

  if (
    process.env.REX_BLOCK ||
    process.env.REX_SERVER ||
    process.env.TERM_PROGRAM === "rex"
  ) {
    return path.join(adaptersDir, "rex.sh");
  }
  if (process.env.TMUX) {
    return path.join(adaptersDir, "tmux.sh");
  }
  if (findRexBinary()) {
    return path.join(adaptersDir, "rex.sh");
  }
  if (Bun.which("tmux")) {
    return path.join(adaptersDir, "tmux.sh");
  }
  return path.join(adaptersDir, "plain.sh");
}

async function runAdapter(
  adapterPath: string,
  args: readonly string[],
  timeoutMs: number,
): Promise<{ exitCode: number; stdout: string; stderr: string }> {
  const proc = Bun.spawn([adapterPath, ...args], {
    stdout: "pipe",
    stderr: "pipe",
  });

  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    try {
      proc.kill();
    } catch {
      // ignore
    }
  }, timeoutMs);

  try {
    const [exitCode, stdout, stderr] = await Promise.all([
      proc.exited,
      new Response(proc.stdout).text(),
      new Response(proc.stderr).text(),
    ]);
    if (timedOut) {
      throw new Error(`Workspace adapter timed out after ${timeoutMs}ms`);
    }
    return { exitCode, stdout, stderr };
  } finally {
    clearTimeout(timer);
  }
}

export async function listWorkspaceSessions(
  config: HubConfig,
): Promise<WorkspaceSession[]> {
  const adapterPath = resolveAdapterPath(config);
  if (!fs.existsSync(adapterPath)) return [];

  let res: { exitCode: number; stdout: string; stderr: string };
  try {
    res = await runAdapter(adapterPath, ["list"], 3_000);
  } catch {
    return [];
  }

  if (res.exitCode !== 0 || !res.stdout.trim()) {
    return [];
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(res.stdout);
  } catch {
    return [];
  }

  if (!Array.isArray(parsed)) return [];

  const sessions: WorkspaceSession[] = [];
  for (const item of parsed) {
    if (!isRecord(item)) continue;
    const id = typeof item.id === "string" ? item.id : "";
    const name = typeof item.name === "string" ? item.name : "";
    const cwd = typeof item.cwd === "string" ? item.cwd : "";
    if (!id && !name) continue;

    sessions.push({
      id: id || name,
      name: name || id,
      cwd,
      status: parseAgentState(item.status),
      tabs: typeof item.tabs === "number" ? item.tabs : 1,
      panes: typeof item.panes === "number" ? item.panes : 1,
      ticketKey: extractTicketKey(cwd) ?? extractTicketKey(name),
    });
  }

  return sessions;
}

export async function focusWorkspace(
  config: HubConfig,
  cwd: string,
  name: string,
): Promise<void> {
  const adapterPath = resolveAdapterPath(config);
  const res = await runAdapter(adapterPath, ["focus", cwd, name], 8_000);
  if (res.exitCode !== 0) {
    throw new Error(res.stderr.trim() || `focus failed (${res.exitCode})`);
  }
}

export async function openInWorkspace(
  config: HubConfig,
  cwd: string,
  name: string,
  cmd: readonly string[],
): Promise<void> {
  const adapterPath = resolveAdapterPath(config);
  const res = await runAdapter(adapterPath, ["open", cwd, name, ...cmd], 8_000);
  if (res.exitCode !== 0) {
    throw new Error(res.stderr.trim() || `open failed (${res.exitCode})`);
  }
}

export async function closeWorkspace(
  config: HubConfig,
  sessionId: string,
): Promise<void> {
  const adapterPath = resolveAdapterPath(config);
  const res = await runAdapter(adapterPath, ["close", sessionId], 5_000);
  if (res.exitCode !== 0) {
    throw new Error(res.stderr.trim() || `close failed (${res.exitCode})`);
  }
}
