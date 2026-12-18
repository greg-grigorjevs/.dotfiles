const BRANCH_RE = /^(?:feature\/)?(ZBX-\d+|ZBXNEXT-\d+)(?:-(\d+\.\d+))?$/i;
const KEY_RE = /\b(ZBX-\d+|ZBXNEXT-\d+)\b/i;

export interface ParsedBranch {
  readonly ticketKey: string;
  readonly version: string | null;
  readonly normalizedBranch: string;
}

export function parseTicketBranch(branch: string): ParsedBranch | null {
  const trimmed = branch.trim();
  const match = BRANCH_RE.exec(trimmed);
  if (!match) return null;

  const ticketKey = match[1]!.toUpperCase();
  const version = match[2] ?? null;
  const normalizedBranch = version ? `${ticketKey}-${version}` : ticketKey;
  return {
    ticketKey,
    version,
    normalizedBranch,
  };
}

export function extractTicketKey(text: string | null | undefined): string | null {
  if (!text) return null;
  const match = KEY_RE.exec(text);
  return match ? match[1]!.toUpperCase() : null;
}

export function normalizeBranchName(branch: string): string {
  return branch.trim().replace(/^feature\//, "");
}
