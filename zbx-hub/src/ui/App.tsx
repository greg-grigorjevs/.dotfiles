import type { ScrollBoxRenderable } from "@opentui/core";
import { useKeyboard, useRenderer } from "@opentui/solid";
import type { Database } from "bun:sqlite";
import { createMemo, createSignal, onCleanup, onMount, Show } from "solid-js";
import {
  closeTaskSession,
  focusTaskWorkspace,
  openExternalUrl,
  openLazygitForTask,
} from "../actions.ts";
import type { HubConfig } from "../config.ts";
import { markTaskRead } from "../db.ts";
import { scoreTask } from "../fuzzy.ts";
import { buildSnapshot, syncAll } from "../sync/index.ts";
import type { HubSnapshot, TaskRecord } from "../types.ts";
import { formatRelativeTime } from "./format.ts";
import { TaskDetail, type DetailTab } from "./TaskDetail.tsx";
import { TaskList } from "./TaskList.tsx";
import { theme } from "./theme.ts";

export type FilterMode =
  | "all"
  | "attention"
  | "assigned"
  | "review"
  | "watched"
  | "local";

const FILTER_ORDER: readonly FilterMode[] = [
  "all",
  "attention",
  "assigned",
  "review",
  "watched",
  "local",
];

const TAB_ORDER: readonly DetailTab[] = ["overview", "code", "sessions"];

export interface AppProps {
  readonly db: Database;
  readonly config: HubConfig;
}

function matchesFilter(task: TaskRecord, filter: FilterMode): boolean {
  switch (filter) {
    case "all":
      return true;
    case "attention":
      return task.needsAttention;
    case "assigned":
      return task.relations.includes("assigned");
    case "review":
      return task.relations.includes("review");
    case "watched":
      return task.relations.includes("watched");
    case "local":
      return task.worktrees.length > 0 || task.sessions.length > 0;
  }
}

export function App(props: AppProps) {
  const renderer = useRenderer();

  const [snapshot, setSnapshot] = createSignal<HubSnapshot>(
    buildSnapshot(props.db, props.config),
  );
  const [query, setQuery] = createSignal("");
  const [searchFocused, setSearchFocused] = createSignal(false);
  const [filterMode, setFilterMode] = createSignal<FilterMode>("all");
  const [activeTab, setActiveTab] = createSignal<DetailTab>("overview");
  const [selectedKey, setSelectedKey] = createSignal<string | null>(
    snapshot().tasks[0]?.key ?? null,
  );
  const [selectedVersionIndex, setSelectedVersionIndex] = createSignal(0);
  const [syncing, setSyncing] = createSignal(false);
  const [nowMs, setNowMs] = createSignal(Date.now());
  const [toast, setToast] = createSignal<string | null>(null);

  let detailScrollRef: ScrollBoxRenderable | undefined;
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  let refreshTimer: ReturnType<typeof setInterval> | undefined;
  let syncTimer: ReturnType<typeof setInterval> | undefined;

  const showToast = (message: string) => {
    setToast(message);
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      setToast(null);
    }, 3000);
  };

  const reloadFromDb = () => {
    setNowMs(Date.now());
    const next = buildSnapshot(props.db, props.config);
    setSnapshot(next);
    if (!selectedKey() && next.tasks.length > 0) {
      setSelectedKey(next.tasks[0]!.key);
    }
  };

  const triggerSync = async (manual = false) => {
    if (syncing()) return;
    setSyncing(true);
    try {
      const next = await syncAll(props.db, props.config);
      setSnapshot(next);
      setNowMs(Date.now());
      if (manual) {
        showToast(`Synced ${next.tasks.length} tasks`);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      showToast(`Sync failed: ${msg}`);
    } finally {
      setSyncing(false);
    }
  };

  const quit = () => {
    if (toastTimer) clearTimeout(toastTimer);
    if (refreshTimer) clearInterval(refreshTimer);
    if (syncTimer) clearInterval(syncTimer);
    try {
      renderer.destroy();
    } catch {
      // ignore
    }
    try {
      props.db.close();
    } catch {
      // ignore
    }
    process.exit(0);
  };

  onMount(() => {
    const lastSync = snapshot().lastSyncAt;
    if (!lastSync || Date.now() - lastSync > props.config.syncIntervalMs) {
      void triggerSync(false);
    }
    refreshTimer = setInterval(reloadFromDb, 3_000);
    syncTimer = setInterval(() => {
      void triggerSync(false);
    }, props.config.syncIntervalMs);
  });

  onCleanup(() => {
    if (toastTimer) clearTimeout(toastTimer);
    if (refreshTimer) clearInterval(refreshTimer);
    if (syncTimer) clearInterval(syncTimer);
  });

  const filteredTasks = createMemo(() => {
    const mode = filterMode();
    const q = query().trim();
    const base = snapshot().tasks.filter((t) => matchesFilter(t, mode));
    if (!q) return base;

    const scored: Array<{ task: TaskRecord; score: number }> = [];
    for (const task of base) {
      const score = scoreTask(q, task);
      if (score !== null) {
        scored.push({ task, score });
      }
    }
    scored.sort((a, b) => {
      if (b.score !== a.score) return b.score - a.score;
      if (b.task.attentionPriority !== a.task.attentionPriority) {
        return b.task.attentionPriority - a.task.attentionPriority;
      }
      return b.task.updatedAtMs - a.task.updatedAtMs;
    });
    return scored.map((entry) => entry.task);
  });

  const selectedTask = createMemo<TaskRecord | null>(() => {
    const list = filteredTasks();
    if (list.length === 0) return null;
    const key = selectedKey();
    if (key) {
      const found = list.find((t) => t.key === key);
      if (found) return found;
    }
    return list[0] ?? null;
  });

  const moveSelection = (delta: number) => {
    const list = filteredTasks();
    if (list.length === 0) return;
    const current = selectedTask();
    const curIdx = current ? list.findIndex((t) => t.key === current.key) : 0;
    const nextIdx = Math.max(0, Math.min(list.length - 1, curIdx + delta));
    const nextTask = list[nextIdx];
    if (nextTask) {
      setSelectedKey(nextTask.key);
      setSelectedVersionIndex(0);
    }
  };

  const runTaskAction = (fn: (task: TaskRecord) => Promise<string>) => {
    const task = selectedTask();
    if (!task) return;
    void fn(task)
      .then((msg) => showToast(msg))
      .catch((err) => {
        const msg = err instanceof Error ? err.message : String(err);
        showToast(`Error: ${msg}`);
      });
  };

  useKeyboard((key) => {
    if (key.ctrl && key.name === "c") {
      key.preventDefault();
      quit();
      return;
    }

    if (searchFocused()) {
      if (key.name === "escape" || key.name === "return") {
        key.preventDefault();
        setSearchFocused(false);
        return;
      }
      if (key.ctrl && key.name === "u") {
        key.preventDefault();
        setQuery("");
        return;
      }
      return;
    }

    if (key.name === "q") {
      key.preventDefault();
      quit();
      return;
    }

    if (key.sequence === "/" || key.name === "/") {
      key.preventDefault();
      setSearchFocused(true);
      return;
    }

    if (key.name === "escape") {
      if (query()) {
        key.preventDefault();
        setQuery("");
      }
      return;
    }

    if (key.name === "j" || key.name === "down") {
      key.preventDefault();
      moveSelection(1);
      return;
    }

    if (key.name === "k" || key.name === "up") {
      key.preventDefault();
      moveSelection(-1);
      return;
    }

    if (key.name === "g" && !key.shift) {
      key.preventDefault();
      const first = filteredTasks()[0];
      if (first) {
        setSelectedKey(first.key);
        setSelectedVersionIndex(0);
      }
      return;
    }

    if (key.name === "g" && key.shift) {
      key.preventDefault();
      const list = filteredTasks();
      const last = list[list.length - 1];
      if (last) {
        setSelectedKey(last.key);
        setSelectedVersionIndex(0);
      }
      return;
    }

    if (key.ctrl && key.name === "d") {
      key.preventDefault();
      detailScrollRef?.scrollBy(8, "step");
      return;
    }

    if (key.ctrl && key.name === "u") {
      key.preventDefault();
      detailScrollRef?.scrollBy(-8, "step");
      return;
    }

    if (key.name === "f") {
      key.preventDefault();
      const idx = FILTER_ORDER.indexOf(filterMode());
      const next = FILTER_ORDER[(idx + 1) % FILTER_ORDER.length]!;
      setFilterMode(next);
      return;
    }

    if (key.name === "1") {
      key.preventDefault();
      setActiveTab("overview");
      return;
    }
    if (key.name === "2") {
      key.preventDefault();
      setActiveTab("code");
      return;
    }
    if (key.name === "3") {
      key.preventDefault();
      setActiveTab("sessions");
      return;
    }
    if (key.name === "tab") {
      key.preventDefault();
      const idx = TAB_ORDER.indexOf(activeTab());
      setActiveTab(TAB_ORDER[(idx + 1) % TAB_ORDER.length]!);
      return;
    }

    if (key.name === "v") {
      key.preventDefault();
      const task = selectedTask();
      if (task && task.worktrees.length > 1) {
        const nextIdx = (selectedVersionIndex() + 1) % task.worktrees.length;
        setSelectedVersionIndex(nextIdx);
        const wt = task.worktrees[nextIdx];
        if (wt) showToast(`Version: ${wt.branch}`);
      }
      return;
    }

    if (key.name === "return") {
      key.preventDefault();
      runTaskAction((task) =>
        focusTaskWorkspace(props.config, task, selectedVersionIndex()),
      );
      return;
    }

    if (key.name === "l") {
      key.preventDefault();
      runTaskAction((task) =>
        openLazygitForTask(props.config, task, selectedVersionIndex()),
      );
      return;
    }

    if (key.name === "o") {
      key.preventDefault();
      runTaskAction(async (task) => {
        await openExternalUrl(task.jiraUrl);
        return `Opened ${task.key} in browser`;
      });
      return;
    }

    if (key.name === "p") {
      key.preventDefault();
      runTaskAction(async (task) => {
        const pr = task.pullRequests[0];
        if (!pr) throw new Error(`No open PR for ${task.key}`);
        await openExternalUrl(pr.url);
        return `Opened PR #${pr.id}`;
      });
      return;
    }

    if (key.name === "m") {
      key.preventDefault();
      const task = selectedTask();
      if (task) {
        markTaskRead(props.db, task);
        reloadFromDb();
        showToast(`Marked ${task.key} read`);
      }
      return;
    }

    if (key.name === "x") {
      key.preventDefault();
      runTaskAction(async (task) => {
        const session = task.sessions[0];
        if (!session) throw new Error(`No active session for ${task.key}`);
        const msg = await closeTaskSession(props.config, session.id);
        await triggerSync(false);
        return msg;
      });
      return;
    }

    if (key.name === "r") {
      key.preventDefault();
      void triggerSync(true);
    }
  });

  const stats = createMemo(() => {
    const all = snapshot().tasks;
    const unread = all.filter(
      (t) => t.unreadComments.length > 0 || t.statusChanged,
    ).length;
    const reviews = all.filter((t) => t.hasPendingReview).length;
    const blocked = all.filter(
      (t) =>
        t.highestAgentState === "blocked" || t.highestAgentState === "error",
    ).length;
    return { total: all.length, unread, reviews, blocked };
  });

  const failedSources = createMemo(() =>
    snapshot()
      .syncStatuses.filter((s) => !s.ok)
      .map((s) => s.source),
  );

  return (
    <box
      flexDirection="column"
      width="100%"
      height="100%"
      backgroundColor={theme.bg}
    >
      {/* Header */}
      <box
        flexDirection="row"
        justifyContent="space-between"
        width="100%"
        height={2}
        flexShrink={0}
        paddingLeft={1}
        paddingRight={1}
        backgroundColor={theme.headerBg}
        border={["bottom"]}
        borderColor={theme.border}
      >
        <box flexDirection="row" gap={2}>
          <text fg={theme.accent}>
            <b>zbx-hub</b>
          </text>
          <text fg={theme.muted}>
            {`${stats().total} tasks`}
          </text>
          <Show when={stats().unread > 0}>
            <text fg={theme.yellow}>{`${stats().unread} unread`}</text>
          </Show>
          <Show when={stats().reviews > 0}>
            <text fg={theme.orange}>{`${stats().reviews} reviews`}</text>
          </Show>
          <Show when={stats().blocked > 0}>
            <text fg={theme.red}>{`${stats().blocked} blocked`}</text>
          </Show>
          <text fg={theme.purple}>{`filter:${filterMode()}`}</text>
        </box>

        <box flexDirection="row" gap={2}>
          <Show when={failedSources().length > 0}>
            <text fg={theme.red}>{`err:${failedSources().join(",")}`}</text>
          </Show>
          <text fg={syncing() ? theme.yellow : theme.dim}>
            {syncing()
              ? "syncing…"
              : `synced ${formatRelativeTime(snapshot().lastSyncAt, nowMs())}`}
          </text>
        </box>
      </box>

      {/* Search bar (shown when focused or query active) */}
      <Show when={searchFocused() || query().length > 0}>
        <box
          flexDirection="row"
          width="100%"
          height={2}
          flexShrink={0}
          paddingLeft={1}
          paddingRight={1}
          border={["bottom"]}
          borderColor={searchFocused() ? theme.focusBorder : theme.border}
          backgroundColor={theme.panelBg}
          gap={1}
        >
          <text fg={theme.accent}>
            <b>/</b>
          </text>
          <input
            flexGrow={1}
            value={query()}
            focused={searchFocused()}
            placeholder="fuzzy search ticket, branch, PR, status, agent…"
            onInput={(value) => setQuery(value)}
            onSubmit={() => setSearchFocused(false)}
          />
        </box>
      </Show>

      {/* Main split pane */}
      <box flexDirection="row" flexGrow={1} width="100%" gap={1} padding={0}>
        <TaskList
          tasks={filteredTasks()}
          selectedKey={selectedTask()?.key ?? null}
          onSelect={(key) => {
            setSelectedKey(key);
            setSelectedVersionIndex(0);
          }}
          widthPercent="42%"
        />
        <TaskDetail
          task={selectedTask()}
          activeTab={activeTab()}
          selectedVersionIndex={selectedVersionIndex()}
          onSelectTab={setActiveTab}
          setScrollRef={(el) => {
            detailScrollRef = el;
          }}
        />
      </box>

      {/* Footer */}
      <box
        flexDirection="row"
        justifyContent="space-between"
        width="100%"
        height={2}
        flexShrink={0}
        paddingLeft={1}
        paddingRight={1}
        backgroundColor={theme.headerBg}
        border={["top"]}
        borderColor={theme.border}
      >
        <text fg={theme.dim} wrapMode="none" truncate={true} flexShrink={1}>
          j/k move · / search · f filter · 1-3 tabs · ⏎ open · v ver · l lazygit · o jira · p pr · m read · x close · r sync · q quit
        </text>
        <Show when={toast()}>
          {(msg) => (
            <text fg={theme.green} wrapMode="none" flexShrink={0} marginLeft={2}>
              <b>{msg()}</b>
            </text>
          )}
        </Show>
      </box>
    </box>
  );
}
