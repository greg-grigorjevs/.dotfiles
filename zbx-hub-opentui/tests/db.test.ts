import { describe, expect, test } from "bun:test";
import { loadConfig } from "../src/config.ts";
import {
  getReadStates,
  getTickets,
  markTaskRead,
  openDb,
  upsertTickets,
} from "../src/db.ts";
import { buildTasks } from "../src/domain/tasks.ts";
import type { Ticket } from "../src/types.ts";

function makeTicket(overrides: Partial<Ticket> = {}): Ticket {
  return {
    key: "ZBX-28001",
    summary: "Graph legend overlap",
    status: "In Progress",
    issueType: "Problem report",
    priority: "Major",
    assignee: "ggrigorjevs",
    fixVersions: ["7.0"],
    isAssigned: true,
    isWatched: false,
    updatedAt: "2026-12-18T10:00:00.000+0200",
    detailsUpdatedAt: "2026-12-18T10:00:00.000+0200",
    description: "Details",
    comments: [
      {
        id: "100",
        author: "reviewer",
        authorDisplayName: "Reviewer",
        created: "2026-12-18T09:00:00.000+0200",
        createdMs: 1_000,
        body: "Initial comment",
      },
    ],
    changelog: [],
    syncedAt: 1_000,
    ...overrides,
  };
}

describe("SQLite read-state & unread detection", () => {
  test("first sync seeds read_state with zero stale unread badges", () => {
    const db = openDb(":memory:");
    const config = loadConfig({});

    upsertTickets(db, [makeTicket()]);

    const readStates = getReadStates(db);
    expect(readStates.get("ZBX-28001")?.lastSeenStatus).toBe("In Progress");
    expect(readStates.get("ZBX-28001")?.lastSeenCommentId).toBe("100");

    const tasks = buildTasks({
      tickets: getTickets(db),
      worktrees: [],
      pullRequests: [],
      jenkinsBuilds: [],
      sessions: [],
      agents: [],
      readStates,
      config,
    });

    expect(tasks).toHaveLength(1);
    expect(tasks[0]!.unreadComments).toHaveLength(0);
    expect(tasks[0]!.statusChanged).toBe(false);
    db.close();
  });

  test("subsequent status change & new non-self comment trigger unread, cleared by markTaskRead", () => {
    const db = openDb(":memory:");
    const config = loadConfig({});

    upsertTickets(db, [makeTicket()]);

    upsertTickets(db, [
      makeTicket({
        status: "Need Review",
        updatedAt: "2026-12-18T11:00:00.000+0200",
        comments: [
          {
            id: "100",
            author: "reviewer",
            authorDisplayName: "Reviewer",
            created: "2026-12-18T09:00:00.000+0200",
            createdMs: 1_000,
            body: "Initial comment",
          },
          {
            id: "101",
            author: "ggrigorjevs",
            authorDisplayName: "Self",
            created: "2026-12-18T10:30:00.000+0200",
            createdMs: 2_000,
            body: "My own reply should not count as unread",
          },
          {
            id: "102",
            author: "HunterCRS",
            authorDisplayName: "Hunter",
            created: "2026-12-18T11:00:00.000+0200",
            createdMs: 3_000,
            body: "Please check edge case",
          },
        ],
      }),
    ]);

    const tasksBefore = buildTasks({
      tickets: getTickets(db),
      worktrees: [],
      pullRequests: [],
      jenkinsBuilds: [],
      sessions: [],
      agents: [],
      readStates: getReadStates(db),
      config,
    });

    expect(tasksBefore[0]!.statusChanged).toBe(true);
    expect(tasksBefore[0]!.previousSeenStatus).toBe("In Progress");
    expect(tasksBefore[0]!.unreadComments.map((c) => c.id)).toEqual(["102"]);

    markTaskRead(db, tasksBefore[0]!);

    const tasksAfter = buildTasks({
      tickets: getTickets(db),
      worktrees: [],
      pullRequests: [],
      jenkinsBuilds: [],
      sessions: [],
      agents: [],
      readStates: getReadStates(db),
      config,
    });

    expect(tasksAfter[0]!.statusChanged).toBe(false);
    expect(tasksAfter[0]!.unreadComments).toHaveLength(0);
    db.close();
  });
});
