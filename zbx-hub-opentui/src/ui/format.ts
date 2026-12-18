import type {
  AgentState,
  JenkinsBuildInfo,
  PullRequestInfo,
  TaskRecord,
} from "../types.ts";
import { theme } from "./theme.ts";

export function formatRelativeTime(timestampMs: number | null, nowMs = Date.now()): string {
  if (!timestampMs || timestampMs <= 0) return "never";
  const diffSec = Math.max(0, Math.floor((nowMs - timestampMs) / 1000));
  if (diffSec < 5) return "now";
  if (diffSec < 60) return `${diffSec}s ago`;
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin}m ago`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `${diffHr}h ago`;
  const diffDays = Math.floor(diffHr / 24);
  return `${diffDays}d ago`;
}

export function truncate(text: string, maxLen: number): string {
  if (maxLen <= 0) return "";
  const singleLine = text.replace(/\s+/g, " ").trim();
  if (singleLine.length <= maxLen) return singleLine;
  if (maxLen === 1) return "…";
  return `${singleLine.slice(0, maxLen - 1)}…`;
}

export function agentStateColor(state: AgentState | null): string {
  switch (state) {
    case "blocked":
    case "error":
      return theme.red;
    case "working":
      return theme.green;
    case "done":
      return theme.cyan;
    case "idle":
      return theme.muted;
    case null:
      return theme.dim;
  }
}

export function taskMarker(task: TaskRecord): { symbol: string; color: string } {
  if (
    task.highestAgentState === "blocked" ||
    task.highestAgentState === "error"
  ) {
    return { symbol: "!", color: theme.red };
  }
  if (task.unreadComments.length > 0 || task.statusChanged) {
    return { symbol: "●", color: theme.yellow };
  }
  if (task.hasPendingReview || task.hasNeedsWork || task.hasFailedBuild) {
    return { symbol: "◆", color: theme.orange };
  }
  if (task.sessions.length > 0 || task.highestAgentState === "working") {
    return { symbol: "▸", color: theme.green };
  }
  return { symbol: "·", color: theme.dim };
}

export function ciSummaryBadge(
  builds: readonly JenkinsBuildInfo[],
): { label: string; color: string } | null {
  if (builds.length === 0) return null;
  if (builds.some((b) => b.result === "FAILURE")) {
    return { label: "CI✗", color: theme.red };
  }
  if (builds.some((b) => b.result === "UNSTABLE")) {
    return { label: "CI!", color: theme.orange };
  }
  if (builds.some((b) => b.building || b.result === "BUILDING")) {
    return { label: "CI…", color: theme.yellow };
  }
  if (builds.every((b) => b.result === "SUCCESS")) {
    return { label: "CI✓", color: theme.green };
  }
  return { label: "CI", color: theme.muted };
}

export function prSummaryBadge(
  prs: readonly PullRequestInfo[],
): { label: string; color: string } | null {
  if (prs.length === 0) return null;
  if (prs.some((pr) => pr.isReviewer && pr.myReviewStatus === "UNAPPROVED")) {
    return { label: "REV", color: theme.orange };
  }
  if (prs.some((pr) => pr.isAuthor && pr.needsWork > 0)) {
    return { label: "NW", color: theme.red };
  }
  if (prs.every((pr) => pr.approvals > 0 && pr.needsWork === 0)) {
    return { label: "PR✓", color: theme.green };
  }
  return { label: "PR", color: theme.cyan };
}
