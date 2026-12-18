import type { HubConfig } from "../config.ts";
import { normalizeBranchName } from "../ticket-key.ts";
import type {
  AgentState,
  AgentStatus,
  JenkinsBuildInfo,
  PullRequestInfo,
  ReadState,
  TaskRecord,
  Ticket,
  TicketComment,
  TicketRelation,
  WorkspaceSession,
  WorktreeInfo,
} from "../types.ts";

const AGENT_PRIORITY: Record<AgentState, number> = {
  blocked: 5,
  error: 4,
  working: 3,
  done: 2,
  idle: 1,
};

function compareCommentIds(a: string, b: string): number {
  const numA = Number(a);
  const numB = Number(b);
  if (Number.isFinite(numA) && Number.isFinite(numB)) {
    return numA - numB;
  }
  return a.localeCompare(b);
}

function computeUnreadComments(
  comments: readonly TicketComment[],
  readState: ReadState | undefined,
  jiraUser: string,
): TicketComment[] {
  if (!readState) return [];
  const userLower = jiraUser.toLowerCase();

  return comments.filter((comment) => {
    if (comment.author.toLowerCase() === userLower) {
      return false;
    }
    if (readState.lastSeenCommentCreatedMs !== null) {
      if (comment.createdMs > readState.lastSeenCommentCreatedMs) {
        return true;
      }
      if (
        comment.createdMs === readState.lastSeenCommentCreatedMs &&
        readState.lastSeenCommentId !== null
      ) {
        return compareCommentIds(comment.id, readState.lastSeenCommentId) > 0;
      }
      return false;
    }
    if (readState.lastSeenCommentId !== null) {
      return compareCommentIds(comment.id, readState.lastSeenCommentId) > 0;
    }
    return true;
  });
}

function computeAttentionPriority(params: {
  highestAgentState: AgentState | null;
  unreadCount: number;
  statusChanged: boolean;
  hasPendingReview: boolean;
  hasNeedsWork: boolean;
  hasFailedBuild: boolean;
  sessionsCount: number;
  worktreesCount: number;
  isAssigned: boolean;
  status: string;
}): number {
  if (
    params.highestAgentState === "blocked" ||
    params.highestAgentState === "error"
  ) {
    return 100;
  }
  if (params.unreadCount > 0 || params.statusChanged) {
    return 85;
  }
  if (params.hasPendingReview || params.hasNeedsWork || params.hasFailedBuild) {
    return 70;
  }
  if (params.sessionsCount > 0 || params.highestAgentState === "working") {
    return 55;
  }
  if (params.worktreesCount > 0) {
    return 40;
  }
  if (params.isAssigned && params.status.toLowerCase() !== "closed") {
    return 25;
  }
  return 10;
}

export interface BuildTasksInput {
  readonly tickets: readonly Ticket[];
  readonly worktrees: readonly WorktreeInfo[];
  readonly pullRequests: readonly PullRequestInfo[];
  readonly jenkinsBuilds: readonly JenkinsBuildInfo[];
  readonly sessions: readonly WorkspaceSession[];
  readonly agents: readonly AgentStatus[];
  readonly readStates: ReadonlyMap<string, ReadState>;
  readonly config: HubConfig;
}

export function buildTasks(input: BuildTasksInput): TaskRecord[] {
  const keys = new Set<string>();
  const ticketByKey = new Map<string, Ticket>();
  const worktreesByKey = new Map<string, WorktreeInfo[]>();
  const prsByKey = new Map<string, PullRequestInfo[]>();
  const buildsByKey = new Map<string, JenkinsBuildInfo[]>();
  const sessionsByKey = new Map<string, WorkspaceSession[]>();
  const agentsByKey = new Map<string, AgentStatus[]>();

  for (const t of input.tickets) {
    keys.add(t.key);
    ticketByKey.set(t.key, t);
  }

  const cwdToKey = new Map<string, string>();
  const branchToKey = new Map<string, string>();

  for (const wt of input.worktrees) {
    keys.add(wt.ticketKey);
    cwdToKey.set(wt.path, wt.ticketKey);
    branchToKey.set(normalizeBranchName(wt.branch), wt.ticketKey);
    const list = worktreesByKey.get(wt.ticketKey) ?? [];
    list.push(wt);
    worktreesByKey.set(wt.ticketKey, list);
  }

  for (const pr of input.pullRequests) {
    const key = pr.ticketKey ?? `PR-${pr.id}`;
    keys.add(key);
    if (pr.ticketKey) {
      branchToKey.set(normalizeBranchName(pr.fromBranch), pr.ticketKey);
    }
    const list = prsByKey.get(key) ?? [];
    list.push(pr);
    prsByKey.set(key, list);
  }

  for (const build of input.jenkinsBuilds) {
    const key = build.ticketKey ?? branchToKey.get(build.branch) ?? null;
    if (!key) continue;
    const list = buildsByKey.get(key) ?? [];
    list.push(build);
    buildsByKey.set(key, list);
  }

  for (const session of input.sessions) {
    const key = session.ticketKey ?? cwdToKey.get(session.cwd) ?? null;
    if (!key) continue;
    keys.add(key);
    const list = sessionsByKey.get(key) ?? [];
    list.push(session);
    sessionsByKey.set(key, list);
  }

  for (const agent of input.agents) {
    const key = agent.ticketKey ?? cwdToKey.get(agent.cwd) ?? null;
    if (!key) continue;
    keys.add(key);
    const list = agentsByKey.get(key) ?? [];
    list.push(agent);
    agentsByKey.set(key, list);
  }

  const tasks: TaskRecord[] = [];

  for (const key of keys) {
    const ticket = ticketByKey.get(key) ?? null;
    const worktrees = worktreesByKey.get(key) ?? [];
    const pullRequests = prsByKey.get(key) ?? [];
    const jenkinsBuilds = buildsByKey.get(key) ?? [];
    const sessions = sessionsByKey.get(key) ?? [];
    const agents = agentsByKey.get(key) ?? [];
    const readState = input.readStates.get(key);

    worktrees.sort((a, b) => a.branch.localeCompare(b.branch));

    const relations: TicketRelation[] = [];
    if (ticket?.isAssigned) relations.push("assigned");
    if (ticket?.isWatched) relations.push("watched");
    if (pullRequests.some((pr) => pr.isReviewer)) relations.push("review");
    if (worktrees.length > 0) relations.push("local");

    const status = ticket?.status ?? (pullRequests.length > 0 ? "PR Open" : "Local");
    const summary =
      ticket?.summary ||
      pullRequests[0]?.title ||
      worktrees[0]?.branch ||
      key;

    const unreadComments = ticket
      ? computeUnreadComments(ticket.comments, readState, input.config.jiraUser)
      : [];

    const statusChanged =
      Boolean(ticket) &&
      readState?.lastSeenStatus !== undefined &&
      readState.lastSeenStatus !== null &&
      readState.lastSeenStatus !== status;

    const prUpdated =
      readState?.lastSeenPrUpdated !== undefined &&
      readState.lastSeenPrUpdated !== null &&
      pullRequests.some((pr) => pr.updatedDate > readState.lastSeenPrUpdated!);

    const hasPendingReview = pullRequests.some(
      (pr) => pr.isReviewer && pr.myReviewStatus === "UNAPPROVED",
    );
    const hasNeedsWork = pullRequests.some(
      (pr) => pr.isAuthor && pr.needsWork > 0,
    );
    const hasFailedBuild = jenkinsBuilds.some(
      (b) => b.result === "FAILURE" || b.result === "UNSTABLE",
    );

    let highestAgentState: AgentState | null = null;
    let bestPrio = 0;
    for (const agent of agents) {
      const p = AGENT_PRIORITY[agent.state];
      if (p > bestPrio) {
        bestPrio = p;
        highestAgentState = agent.state;
      }
    }

    const needsAttention =
      highestAgentState === "blocked" ||
      highestAgentState === "error" ||
      unreadComments.length > 0 ||
      statusChanged ||
      hasPendingReview ||
      hasNeedsWork ||
      hasFailedBuild;

    const attentionPriority = computeAttentionPriority({
      highestAgentState,
      unreadCount: unreadComments.length,
      statusChanged,
      hasPendingReview,
      hasNeedsWork,
      hasFailedBuild,
      sessionsCount: sessions.length,
      worktreesCount: worktrees.length,
      isAssigned: ticket?.isAssigned ?? false,
      status,
    });

    const ticketUpdatedMs = ticket?.updatedAt ? Date.parse(ticket.updatedAt) || 0 : 0;
    const prUpdatedMs = pullRequests.reduce(
      (max, pr) => (pr.updatedDate > max ? pr.updatedDate : max),
      0,
    );
    const updatedAtMs = Math.max(ticketUpdatedMs, prUpdatedMs);

    const jiraUrl = key.startsWith("PR-")
      ? pullRequests[0]?.url ?? input.config.bitbucketUrl
      : `${input.config.jiraUrl}/browse/${encodeURIComponent(key)}`;

    tasks.push({
      key,
      summary,
      status,
      issueType: ticket?.issueType ?? (key.startsWith("PR-") ? "Pull Request" : ""),
      priority: ticket?.priority ?? "",
      assignee: ticket?.assignee ?? "",
      fixVersions: ticket?.fixVersions ?? [],
      relations,
      jiraUrl,
      ticket,
      worktrees,
      pullRequests,
      jenkinsBuilds,
      sessions,
      agents,
      unreadComments,
      statusChanged,
      previousSeenStatus: statusChanged ? (readState?.lastSeenStatus ?? null) : null,
      prUpdated,
      hasPendingReview,
      hasNeedsWork,
      hasFailedBuild,
      highestAgentState,
      needsAttention,
      attentionPriority,
      updatedAtMs,
    });
  }

  tasks.sort((a, b) => {
    if (b.attentionPriority !== a.attentionPriority) {
      return b.attentionPriority - a.attentionPriority;
    }
    if (b.updatedAtMs !== a.updatedAtMs) {
      return b.updatedAtMs - a.updatedAtMs;
    }
    return a.key.localeCompare(b.key);
  });

  return tasks;
}
