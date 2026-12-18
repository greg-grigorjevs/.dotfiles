import { describe, expect, test } from "bun:test";
import { loadConfig } from "../src/config.ts";
import { buildTasks } from "../src/domain/tasks.ts";
import type {
  AgentStatus,
  JenkinsBuildInfo,
  PullRequestInfo,
  ReadState,
  Ticket,
  WorkspaceSession,
  WorktreeInfo,
} from "../src/types.ts";

describe("buildTasks domain joining and sorting", () => {
  test("groups multi-version worktrees, PRs, Jenkins, sessions, and agents under one ticket", () => {
    const config = loadConfig({});
    const tickets: Ticket[] = [
      {
        key: "ZBX-27000",
        summary: "Assigned idle ticket",
        status: "Open",
        issueType: "Problem report",
        priority: "Minor",
        assignee: "ggrigorjevs",
        fixVersions: ["7.0"],
        isAssigned: true,
        isWatched: false,
        updatedAt: "2026-12-18T10:00:00Z",
        detailsUpdatedAt: "2026-12-18T10:00:00Z",
        description: "",
        comments: [],
        changelog: [],
        syncedAt: 1000,
      },
      {
        key: "ZBX-27001",
        summary: "Blocked agent ticket",
        status: "In Progress",
        issueType: "Problem report",
        priority: "Major",
        assignee: "ggrigorjevs",
        fixVersions: ["7.0", "8.0"],
        isAssigned: true,
        isWatched: false,
        updatedAt: "2026-12-17T10:00:00Z",
        detailsUpdatedAt: "2026-12-17T10:00:00Z",
        description: "",
        comments: [],
        changelog: [],
        syncedAt: 1000,
      },
    ];

    const worktrees: WorktreeInfo[] = [
      {
        path: "/work/ZBX-27001-7.0",
        branch: "ZBX-27001-7.0",
        ticketKey: "ZBX-27001",
        version: "7.0",
        dirtyFiles: 2,
        untrackedFiles: 1,
        ahead: 1,
        behind: 0,
        diffStat: "1 file changed",
        headSha: "11111111",
      },
      {
        path: "/work/ZBX-27001-8.0",
        branch: "ZBX-27001-8.0",
        ticketKey: "ZBX-27001",
        version: "8.0",
        dirtyFiles: 0,
        untrackedFiles: 0,
        ahead: 0,
        behind: 0,
        diffStat: "",
        headSha: "22222222",
      },
    ];

    const pullRequests: PullRequestInfo[] = [
      {
        id: 42,
        title: "ZBX-27002 Fix something",
        url: "https://git.zabbix.com/projects/ZBX/repos/zabbix/pull-requests/42",
        ticketKey: "ZBX-27002",
        fromBranch: "feature/ZBX-27002-7.0",
        toBranch: "release/7.0",
        author: "teammate",
        isAuthor: false,
        isReviewer: true,
        myReviewStatus: "UNAPPROVED",
        approvals: 0,
        needsWork: 0,
        commentCount: 2,
        openTaskCount: 0,
        updatedDate: 5000,
      },
    ];

    const jenkinsBuilds: JenkinsBuildInfo[] = [
      {
        branch: "ZBX-27001-7.0",
        ticketKey: "ZBX-27001",
        job: "frontend-phpunit",
        buildNumber: 901,
        building: false,
        result: "FAILURE",
        timestamp: 4000,
        url: "https://ci.zabbix.lan/job/zabbix-dev/job/frontend-phpunit/901/",
      },
    ];

    const sessions: WorkspaceSession[] = [
      {
        id: "s1",
        name: "ZBX-27001-7_0",
        cwd: "/work/ZBX-27001-7.0",
        status: "blocked",
        tabs: 2,
        panes: 3,
        ticketKey: "ZBX-27001",
      },
    ];

    const agents: AgentStatus[] = [
      {
        agent: "opencode",
        cwd: "/work/ZBX-27001-7.0",
        ticketKey: "ZBX-27001",
        state: "blocked",
        summary: "Waiting for input",
        source: "file",
        updatedAt: 5000,
      },
    ];

    const readStates = new Map<string, ReadState>();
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

    expect(tasks.map((t) => t.key)).toEqual([
      "ZBX-27001",
      "ZBX-27002",
      "ZBX-27000",
    ]);

    const blockedTask = tasks[0]!;
    expect(blockedTask.worktrees).toHaveLength(2);
    expect(blockedTask.jenkinsBuilds).toHaveLength(1);
    expect(blockedTask.hasFailedBuild).toBe(true);
    expect(blockedTask.sessions).toHaveLength(1);
    expect(blockedTask.agents).toHaveLength(1);
    expect(blockedTask.highestAgentState).toBe("blocked");

    const reviewTask = tasks[1]!;
    expect(reviewTask.relations).toEqual(["review"]);
    expect(reviewTask.hasPendingReview).toBe(true);
    expect(reviewTask.needsAttention).toBe(true);
  });
});
