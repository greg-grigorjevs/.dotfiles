import { describe, expect, test } from "bun:test";
import { loadConfig } from "../src/config.ts";
import { fuzzyMatch, scoreTask } from "../src/fuzzy.ts";
import type { TaskRecord } from "../src/types.ts";

function makeTask(overrides: Partial<TaskRecord> = {}): TaskRecord {
  const config = loadConfig({});
  return {
    key: "ZBX-27915",
    summary: "Fix dashboard widget refresh interval",
    status: "In Progress",
    issueType: "Problem report",
    priority: "Major",
    assignee: config.jiraUser,
    fixVersions: ["7.0", "8.0"],
    relations: ["assigned", "local"],
    jiraUrl: "https://support.zabbix.com/browse/ZBX-27915",
    ticket: null,
    worktrees: [],
    pullRequests: [],
    jenkinsBuilds: [],
    sessions: [],
    agents: [],
    unreadComments: [],
    statusChanged: false,
    previousSeenStatus: null,
    prUpdated: false,
    hasPendingReview: false,
    hasNeedsWork: false,
    hasFailedBuild: false,
    highestAgentState: null,
    needsAttention: false,
    attentionPriority: 25,
    updatedAtMs: 1000,
    ...overrides,
  };
}

describe("fuzzyMatch", () => {
  test("empty query matches everything with score 0", () => {
    expect(fuzzyMatch("", "ZBX-27915")).toEqual({ matched: true, score: 0 });
  });

  test("case-insensitive substring and subsequence matching", () => {
    const exact = fuzzyMatch("widget", "Fix dashboard widget refresh");
    const subseq = fuzzyMatch("fdwr", "Fix dashboard widget refresh");
    const miss = fuzzyMatch("zzzz", "Fix dashboard widget refresh");

    expect(exact.matched).toBe(true);
    expect(subseq.matched).toBe(true);
    expect(exact.score).toBeGreaterThan(subseq.score);
    expect(miss.matched).toBe(false);
  });

  test("prefix match scores higher than mid-string match", () => {
    const prefix = fuzzyMatch("279", "27915 dashboard");
    const mid = fuzzyMatch("279", "dashboard 27915");
    expect(prefix.matched).toBe(true);
    expect(mid.matched).toBe(true);
    expect(prefix.score).toBeGreaterThan(mid.score);
  });
});

describe("scoreTask", () => {
  test("matches multi-term queries across ticket key, summary, and branches", () => {
    const task = makeTask({
      worktrees: [
        {
          path: "/tmp/ZBX-27915-7.0",
          branch: "ZBX-27915-7.0",
          ticketKey: "ZBX-27915",
          version: "7.0",
          dirtyFiles: 1,
          untrackedFiles: 0,
          ahead: 0,
          behind: 0,
          diffStat: "",
          headSha: "abc1234",
        },
      ],
    });

    expect(scoreTask("27915 7.0", task)).not.toBeNull();
    expect(scoreTask("widget progress", task)).not.toBeNull();
    expect(scoreTask("nonexistent", task)).toBeNull();
  });

  test("exact key match outranks summary-only match", () => {
    const byKey = makeTask({ key: "ZBX-12345", summary: "Unrelated" });
    const bySummary = makeTask({ key: "ZBX-99999", summary: "Follow up on 12345" });

    const scoreKey = scoreTask("12345", byKey);
    const scoreSummary = scoreTask("12345", bySummary);
    expect(scoreKey).not.toBeNull();
    expect(scoreSummary).not.toBeNull();
    expect(scoreKey!).toBeGreaterThan(scoreSummary!);
  });
});
