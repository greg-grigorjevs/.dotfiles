import {
  focusTaskWorkspace,
} from "./actions.ts";
import { loadConfig } from "./config.ts";
import { markTaskRead, openDb } from "./db.ts";
import { buildSnapshot, syncAll } from "./sync/index.ts";
import { formatRelativeTime } from "./ui/format.ts";

function printHelp(): void {
  process.stdout.write(`Usage: zbx-hub [command]

Commands:
  (none)              Launch interactive OpenTUI task cockpit
  sync [--watch]      Sync Jira, Bitbucket, Jenkins, git, workspaces, and agents
  json                Print current HubSnapshot JSON to stdout
  status              Print one-line summary of cached tasks and sync health
  mark-read <KEY>     Mark ticket comments/status/PRs as read
  focus <KEY> [VER]   Focus (or create) workspace for a ticket
  -h, --help          Show this help
`);
}

async function main(): Promise<void> {
  process.stdout.on("error", (err: unknown) => {
    if (
      typeof err === "object" &&
      err !== null &&
      "code" in err &&
      err.code === "EPIPE"
    ) {
      process.exit(0);
    }
  });

  const args = process.argv.slice(2);
  const subcommand = args[0];

  if (subcommand === "-h" || subcommand === "--help" || subcommand === "help") {
    printHelp();
    return;
  }

  const config = loadConfig();
  const db = openDb(config.dbPath);

  if (!subcommand) {
    const { runTui } = await import("./ui/index.tsx");
    await runTui(db, config);
    return;
  }

  try {
    switch (subcommand) {
      case "sync": {
        const watch = args.includes("--watch");
        const runOnce = async () => {
          const snapshot = await syncAll(db, config);
          const unread = snapshot.tasks.filter(
            (t) => t.unreadComments.length > 0 || t.statusChanged,
          ).length;
          const errors = snapshot.syncStatuses
            .filter((s) => !s.ok)
            .map((s) => `${s.source}: ${s.error ?? "error"}`);
          const summary = `zbx-hub: synced ${snapshot.tasks.length} tasks (${unread} unread)`;
          process.stdout.write(
            errors.length > 0
              ? `${summary} [errors: ${errors.join("; ")}]\n`
              : `${summary}\n`,
          );
        };

        await runOnce();
        if (watch) {
          setInterval(() => {
            void runOnce().catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              process.stderr.write(`zbx-hub sync error: ${msg}\n`);
            });
          }, config.syncIntervalMs);
          await new Promise(() => {});
        }
        return;
      }

      case "json": {
        const snapshot = buildSnapshot(db, config);
        process.stdout.write(`${JSON.stringify(snapshot, null, 2)}\n`);
        return;
      }

      case "status": {
        const snapshot = buildSnapshot(db, config);
        const unread = snapshot.tasks.filter(
          (t) => t.unreadComments.length > 0 || t.statusChanged,
        ).length;
        const reviews = snapshot.tasks.filter((t) => t.hasPendingReview).length;
        const blocked = snapshot.tasks.filter(
          (t) =>
            t.highestAgentState === "blocked" ||
            t.highestAgentState === "error",
        ).length;
        const errors = snapshot.syncStatuses
          .filter((s) => !s.ok)
          .map((s) => `${s.source}: ${s.error ?? "error"}`);
        const synced = formatRelativeTime(snapshot.lastSyncAt);
        const errPart = errors.length > 0 ? ` · errors(${errors.join("; ")})` : "";
        process.stdout.write(
          `${snapshot.tasks.length} tasks · ${unread} unread · ${reviews} reviews · ${blocked} blocked · synced ${synced}${errPart}\n`,
        );
        return;
      }

      case "mark-read": {
        const key = args[1]?.trim().toUpperCase();
        if (!key) {
          process.stderr.write("Usage: zbx-hub mark-read <KEY>\n");
          process.exitCode = 2;
          return;
        }
        const snapshot = buildSnapshot(db, config);
        const task = snapshot.tasks.find((t) => t.key === key);
        if (!task) {
          process.stderr.write(`zbx-hub: task not found in cache: ${key}\n`);
          process.exitCode = 1;
          return;
        }
        markTaskRead(db, task);
        process.stdout.write(`Marked ${key} read\n`);
        return;
      }

      case "focus": {
        const key = args[1]?.trim().toUpperCase();
        const ver = args[2]?.trim();
        if (!key) {
          process.stderr.write("Usage: zbx-hub focus <KEY> [VERSION]\n");
          process.exitCode = 2;
          return;
        }
        const snapshot = buildSnapshot(db, config);
        const task = snapshot.tasks.find((t) => t.key === key);
        if (!task) {
          process.stderr.write(`zbx-hub: task not found in cache: ${key}\n`);
          process.exitCode = 1;
          return;
        }
        let versionIndex = 0;
        if (ver) {
          const foundIdx = task.worktrees.findIndex(
            (wt) => wt.version === ver || wt.branch.endsWith(`-${ver}`),
          );
          if (foundIdx === -1) {
            process.stderr.write(
              `zbx-hub: version '${ver}' not found for ${key}\n`,
            );
            process.exitCode = 1;
            return;
          }
          versionIndex = foundIdx;
        }
        const msg = await focusTaskWorkspace(config, task, versionIndex);
        process.stdout.write(`${msg}\n`);
        return;
      }

      default:
        process.stderr.write(`zbx-hub: unknown command '${subcommand}'\n\n`);
        printHelp();
        process.exitCode = 2;
    }
  } finally {
    if (subcommand) {
      db.close();
    }
  }
}

await main();
