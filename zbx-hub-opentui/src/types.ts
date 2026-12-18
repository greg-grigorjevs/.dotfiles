export type TicketRelation = "assigned" | "watched" | "review" | "local";

export type AgentState = "working" | "blocked" | "error" | "done" | "idle";

export type ReviewStatus = "APPROVED" | "NEEDS_WORK" | "UNAPPROVED";

export type BuildResult =
  | "SUCCESS"
  | "FAILURE"
  | "UNSTABLE"
  | "ABORTED"
  | "BUILDING"
  | "UNKNOWN";

export type JenkinsJobName =
  | "api"
  | "frontend"
  | "frontend-phpunit"
  | "syntax-check";

export type DataSource =
  | "git"
  | "bitbucket"
  | "jira"
  | "jenkins"
  | "workspace"
  | "agents";

export type AdapterMode = "auto" | "rex" | "tmux" | "plain" | (string & {});

export interface TicketComment {
  readonly id: string;
  readonly author: string;
  readonly authorDisplayName: string;
  readonly created: string;
  readonly createdMs: number;
  readonly body: string;
}

export interface StatusChange {
  readonly id: string;
  readonly author: string;
  readonly created: string;
  readonly createdMs: number;
  readonly fromStatus: string;
  readonly toStatus: string;
}

export interface Ticket {
  readonly key: string;
  readonly summary: string;
  readonly status: string;
  readonly issueType: string;
  readonly priority: string;
  readonly assignee: string;
  readonly fixVersions: readonly string[];
  readonly isAssigned: boolean;
  readonly isWatched: boolean;
  readonly updatedAt: string;
  readonly detailsUpdatedAt: string | null;
  readonly description: string;
  readonly comments: readonly TicketComment[];
  readonly changelog: readonly StatusChange[];
  readonly syncedAt: number;
}

export interface WorktreeInfo {
  readonly path: string;
  readonly branch: string;
  readonly ticketKey: string;
  readonly version: string | null;
  readonly dirtyFiles: number;
  readonly untrackedFiles: number;
  readonly ahead: number;
  readonly behind: number;
  readonly diffStat: string;
  readonly headSha: string;
}

export interface PullRequestInfo {
  readonly id: number;
  readonly title: string;
  readonly url: string;
  readonly ticketKey: string | null;
  readonly fromBranch: string;
  readonly toBranch: string;
  readonly author: string;
  readonly isAuthor: boolean;
  readonly isReviewer: boolean;
  readonly myReviewStatus: ReviewStatus | null;
  readonly approvals: number;
  readonly needsWork: number;
  readonly commentCount: number;
  readonly openTaskCount: number;
  readonly updatedDate: number;
}

export interface JenkinsBuildInfo {
  readonly branch: string;
  readonly ticketKey: string | null;
  readonly job: JenkinsJobName;
  readonly buildNumber: number;
  readonly building: boolean;
  readonly result: BuildResult;
  readonly timestamp: number;
  readonly url: string;
}

export interface WorkspaceSession {
  readonly id: string;
  readonly name: string;
  readonly cwd: string;
  readonly status: AgentState | null;
  readonly tabs: number;
  readonly panes: number;
  readonly ticketKey: string | null;
}

export interface AgentStatus {
  readonly agent: string;
  readonly cwd: string;
  readonly ticketKey: string | null;
  readonly state: AgentState;
  readonly summary: string;
  readonly source: "file" | "workspace" | "process";
  readonly updatedAt: number;
  readonly pid?: number;
}

export interface SourceSyncStatus {
  readonly source: DataSource;
  readonly ok: boolean;
  readonly error: string | null;
  readonly updatedAt: number;
}

export interface ReadState {
  readonly ticketKey: string;
  readonly lastSeenStatus: string | null;
  readonly lastSeenCommentId: string | null;
  readonly lastSeenCommentCreatedMs: number | null;
  readonly lastSeenPrUpdated: number | null;
  readonly updatedAt: number;
}

export interface TaskRecord {
  readonly key: string;
  readonly summary: string;
  readonly status: string;
  readonly issueType: string;
  readonly priority: string;
  readonly assignee: string;
  readonly fixVersions: readonly string[];
  readonly relations: readonly TicketRelation[];
  readonly jiraUrl: string;
  readonly ticket: Ticket | null;
  readonly worktrees: readonly WorktreeInfo[];
  readonly pullRequests: readonly PullRequestInfo[];
  readonly jenkinsBuilds: readonly JenkinsBuildInfo[];
  readonly sessions: readonly WorkspaceSession[];
  readonly agents: readonly AgentStatus[];
  readonly unreadComments: readonly TicketComment[];
  readonly statusChanged: boolean;
  readonly previousSeenStatus: string | null;
  readonly prUpdated: boolean;
  readonly hasPendingReview: boolean;
  readonly hasNeedsWork: boolean;
  readonly hasFailedBuild: boolean;
  readonly highestAgentState: AgentState | null;
  readonly needsAttention: boolean;
  readonly attentionPriority: number;
  readonly updatedAtMs: number;
}

export interface HubSnapshot {
  readonly generatedAt: number;
  readonly lastSyncAt: number | null;
  readonly syncStatuses: readonly SourceSyncStatus[];
  readonly tasks: readonly TaskRecord[];
}
