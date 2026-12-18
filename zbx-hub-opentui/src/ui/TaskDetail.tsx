import type { ScrollBoxRenderable } from "@opentui/core";
import { For, Show } from "solid-js";
import type { TaskRecord } from "../types.ts";
import {
  agentStateColor,
  formatRelativeTime,
  truncate,
} from "./format.ts";
import { theme } from "./theme.ts";

export type DetailTab = "overview" | "code" | "sessions";

export interface TaskDetailProps {
  readonly task: TaskRecord | null;
  readonly activeTab: DetailTab;
  readonly selectedVersionIndex: number;
  readonly onSelectTab: (tab: DetailTab) => void;
  readonly setScrollRef: (el: ScrollBoxRenderable) => void;
}

function buildResultColor(result: string): string {
  switch (result) {
    case "SUCCESS":
      return theme.green;
    case "FAILURE":
      return theme.red;
    case "UNSTABLE":
      return theme.orange;
    case "BUILDING":
      return theme.yellow;
    default:
      return theme.muted;
  }
}

export function TaskDetail(props: TaskDetailProps) {
  return (
    <box
      flexDirection="column"
      flexGrow={1}
      height="100%"
      border={true}
      borderStyle="rounded"
      borderColor={theme.border}
      backgroundColor={theme.panelBg}
      title={props.task ? ` ${props.task.key} ` : " Detail "}
      titleColor={theme.accent}
    >
      <Show
        when={props.task}
        fallback={
          <box padding={1}>
            <text fg={theme.muted}>Select a task to inspect details.</text>
          </box>
        }
      >
        {(task) => {
          const activeWorktree = () => {
            const list = task().worktrees;
            if (list.length === 0) return null;
            const idx =
              ((props.selectedVersionIndex % list.length) + list.length) %
              list.length;
            return list[idx] ?? null;
          };

          const unreadIds = () =>
            new Set(task().unreadComments.map((c) => c.id));

          const orderedComments = () => {
            const comments = task().ticket?.comments ?? [];
            const unread = unreadIds();
            const newComments = comments
              .filter((c) => unread.has(c.id))
              .slice()
              .reverse();
            const readComments = comments
              .filter((c) => !unread.has(c.id))
              .slice(-8)
              .reverse();
            return [...newComments, ...readComments];
          };

          const recentChanges = () =>
            (task().ticket?.changelog ?? []).slice(-6).reverse();

          return (
            <box flexDirection="column" flexGrow={1} height="100%">
              {/* Summary & metadata */}
              <box
                flexDirection="column"
                flexShrink={0}
                paddingLeft={1}
                paddingRight={1}
                paddingTop={0}
                border={["bottom"]}
                borderColor={theme.border}
              >
                <text fg={theme.text} wrapMode="word" flexShrink={0}>
                  <b>{task().summary}</b>
                </text>
                <box flexDirection="row" gap={2} height={1} flexShrink={0}>
                  <text fg={task().statusChanged ? theme.yellow : theme.cyan}>
                    {task().statusChanged && task().previousSeenStatus
                      ? `${task().previousSeenStatus} → ${task().status}`
                      : task().status}
                  </text>
                  <Show when={task().priority}>
                    <text fg={theme.muted}>{task().priority}</text>
                  </Show>
                  <Show when={task().assignee}>
                    <text fg={theme.muted}>{`@${task().assignee}`}</text>
                  </Show>
                  <Show when={task().relations.length > 0}>
                    <text fg={theme.purple}>
                      {task().relations.join(", ")}
                    </text>
                  </Show>
                  <Show when={activeWorktree()}>
                    {(wt) => (
                      <text fg={theme.green}>
                        {`wt:${wt().version ?? wt().branch}${
                          task().worktrees.length > 1
                            ? ` (${(props.selectedVersionIndex % task().worktrees.length) + 1}/${task().worktrees.length})`
                            : ""
                        }`}
                      </text>
                    )}
                  </Show>
                </box>

                {/* Tab bar */}
                <box flexDirection="row" gap={2} height={1} flexShrink={0}>
                  <box onMouseDown={() => props.onSelectTab("overview")}>
                    <text
                      fg={
                        props.activeTab === "overview"
                          ? theme.accent
                          : theme.dim
                      }
                    >
                      <b>[1] Overview</b>
                    </text>
                  </box>
                  <box onMouseDown={() => props.onSelectTab("code")}>
                    <text
                      fg={
                        props.activeTab === "code" ? theme.accent : theme.dim
                      }
                    >
                      <b>
                        {`[2] Code (${task().worktrees.length}wt · ${task().pullRequests.length}pr · ${task().jenkinsBuilds.length}ci)`}
                      </b>
                    </text>
                  </box>
                  <box onMouseDown={() => props.onSelectTab("sessions")}>
                    <text
                      fg={
                        props.activeTab === "sessions"
                          ? theme.accent
                          : theme.dim
                      }
                    >
                      <b>
                        {`[3] Sessions (${task().sessions.length}s · ${task().agents.length}a)`}
                      </b>
                    </text>
                  </box>
                </box>
              </box>

              {/* Tab content */}
              <scrollbox
                ref={(el: ScrollBoxRenderable) => props.setScrollRef(el)}
                flexGrow={1}
                scrollY={true}
                padding={1}
              >
                <Show when={props.activeTab === "overview"}>
                  <box flexDirection="column" gap={1}>
                    <Show when={task().fixVersions.length > 0}>
                      <text fg={theme.muted}>
                        {`Fix versions: ${task().fixVersions.join(", ")}`}
                      </text>
                    </Show>

                    <Show when={recentChanges().length > 0}>
                      <box flexDirection="column">
                        <text fg={theme.accent}>
                          <b>Recent Status Changes</b>
                        </text>
                        <For each={recentChanges()}>
                          {(ch) => (
                            <text fg={theme.muted} wrapMode="word">
                              {`  ${formatRelativeTime(ch.createdMs)} · ${ch.fromStatus} → ${ch.toStatus} (${ch.author})`}
                            </text>
                          )}
                        </For>
                      </box>
                    </Show>

                    <box flexDirection="column">
                      <text fg={theme.accent}>
                        <b>
                          {`Comments (${task().unreadComments.length} unread)`}
                        </b>
                      </text>
                      <Show
                        when={orderedComments().length > 0}
                        fallback={<text fg={theme.dim}>  No comments.</text>}
                      >
                        <For each={orderedComments()}>
                          {(comment) => {
                            const isUnread = () => unreadIds().has(comment.id);
                            return (
                              <box
                                flexDirection="column"
                                marginTop={0}
                                marginBottom={1}
                                paddingLeft={1}
                                border={["left"]}
                                borderColor={
                                  isUnread() ? theme.yellow : theme.border
                                }
                              >
                                <text
                                  fg={isUnread() ? theme.yellow : theme.cyan}
                                >
                                  <b>
                                    {`${isUnread() ? "● NEW · " : ""}${comment.authorDisplayName} · ${formatRelativeTime(comment.createdMs)}`}
                                  </b>
                                </text>
                                <text fg={theme.text} wrapMode="word">
                                  {truncate(comment.body, 700)}
                                </text>
                              </box>
                            );
                          }}
                        </For>
                      </Show>
                    </box>

                    <Show when={(task().ticket?.description ?? "").length > 0}>
                      <box flexDirection="column">
                        <text fg={theme.accent}>
                          <b>Description</b>
                        </text>
                        <text fg={theme.muted} wrapMode="word">
                          {truncate(task().ticket?.description ?? "", 1200)}
                        </text>
                      </box>
                    </Show>
                  </box>
                </Show>

                <Show when={props.activeTab === "code"}>
                  <box flexDirection="column" gap={1}>
                    <box flexDirection="column">
                      <text fg={theme.accent}>
                        <b>{`Worktrees (${task().worktrees.length})`}</b>
                      </text>
                      <Show
                        when={task().worktrees.length > 0}
                        fallback={
                          <text fg={theme.dim}>
                            {`  No local worktrees. Run: zb w ${task().key}`}
                          </text>
                        }
                      >
                        <For each={task().worktrees}>
                          {(wt, idx) => {
                            const isTarget = () =>
                              activeWorktree()?.path === wt.path;
                            return (
                              <box
                                flexDirection="column"
                                paddingLeft={1}
                                border={["left"]}
                                borderColor={
                                  isTarget() ? theme.green : theme.border
                                }
                                marginBottom={1}
                              >
                                <text
                                  fg={isTarget() ? theme.green : theme.text}
                                >
                                  <b>
                                    {`${isTarget() ? "▸ " : ""}${wt.branch} (${wt.headSha})`}
                                  </b>
                                </text>
                                <text fg={theme.muted} wrapMode="word">
                                  {`${wt.path} · dirty:${wt.dirtyFiles} untracked:${wt.untrackedFiles} ↑${wt.ahead} ↓${wt.behind}`}
                                </text>
                                <Show when={wt.diffStat.length > 0}>
                                  <text fg={theme.yellow} wrapMode="word">
                                    {wt.diffStat}
                                  </text>
                                </Show>
                              </box>
                            );
                          }}
                        </For>
                      </Show>
                    </box>

                    <box flexDirection="column">
                      <text fg={theme.accent}>
                        <b>
                          {`Bitbucket Pull Requests (${task().pullRequests.length})`}
                        </b>
                      </text>
                      <Show
                        when={task().pullRequests.length > 0}
                        fallback={
                          <text fg={theme.dim}>  No open pull requests.</text>
                        }
                      >
                        <For each={task().pullRequests}>
                          {(pr) => (
                            <box
                              flexDirection="column"
                              paddingLeft={1}
                              border={["left"]}
                              borderColor={
                                pr.needsWork > 0
                                  ? theme.red
                                  : pr.myReviewStatus === "UNAPPROVED" &&
                                      pr.isReviewer
                                    ? theme.orange
                                    : theme.cyan
                              }
                              marginBottom={1}
                            >
                              <text fg={theme.text} wrapMode="word">
                                <b>{`#${pr.id} ${pr.title}`}</b>
                              </text>
                              <text fg={theme.muted} wrapMode="word">
                                {`${pr.fromBranch} → ${pr.toBranch} · by ${pr.author} · ${formatRelativeTime(pr.updatedDate)}`}
                              </text>
                              <text fg={theme.cyan}>
                                {`approvals:${pr.approvals} needsWork:${pr.needsWork} comments:${pr.commentCount} tasks:${pr.openTaskCount}${
                                  pr.isReviewer && pr.myReviewStatus
                                    ? ` · myReview:${pr.myReviewStatus}`
                                    : ""
                                }`}
                              </text>
                            </box>
                          )}
                        </For>
                      </Show>
                    </box>

                    <box flexDirection="column">
                      <text fg={theme.accent}>
                        <b>
                          {`Jenkins Builds (${task().jenkinsBuilds.length})`}
                        </b>
                      </text>
                      <Show
                        when={task().jenkinsBuilds.length > 0}
                        fallback={
                          <text fg={theme.dim}>
                            {"  No recent Jenkins builds matched."}
                          </text>
                        }
                      >
                        <For each={task().jenkinsBuilds}>
                          {(b) => (
                            <box flexDirection="row" gap={1} paddingLeft={1}>
                              <text fg={buildResultColor(b.result)}>
                                <b>{b.result.padEnd(8)}</b>
                              </text>
                              <text fg={theme.text}>{b.job}</text>
                              <text fg={theme.muted}>
                                {`#${b.buildNumber} (${b.branch}) · ${formatRelativeTime(b.timestamp)}`}
                              </text>
                            </box>
                          )}
                        </For>
                      </Show>
                    </box>
                  </box>
                </Show>

                <Show when={props.activeTab === "sessions"}>
                  <box flexDirection="column" gap={1}>
                    <box flexDirection="column">
                      <text fg={theme.accent}>
                        <b>
                          {`Workspace Sessions (${task().sessions.length})`}
                        </b>
                      </text>
                      <Show
                        when={task().sessions.length > 0}
                        fallback={
                          <text fg={theme.dim}>
                            {"  No active terminal session for this ticket. Press Enter to open."}
                          </text>
                        }
                      >
                        <For each={task().sessions}>
                          {(s) => (
                            <box
                              flexDirection="column"
                              paddingLeft={1}
                              border={["left"]}
                              borderColor={
                                s.status
                                  ? agentStateColor(s.status)
                                  : theme.green
                              }
                              marginBottom={1}
                            >
                              <text fg={theme.text}>
                                <b>
                                  {`${s.name} (${s.tabs} tabs · ${s.panes} panes)${
                                    s.status ? ` · ${s.status}` : ""
                                  }`}
                                </b>
                              </text>
                              <text fg={theme.muted} wrapMode="word">
                                {`${s.cwd || "(no cwd)"} · id:${s.id}`}
                              </text>
                            </box>
                          )}
                        </For>
                      </Show>
                    </box>

                    <box flexDirection="column">
                      <text fg={theme.accent}>
                        <b>{`Coding Agents (${task().agents.length})`}</b>
                      </text>
                      <Show
                        when={task().agents.length > 0}
                        fallback={
                          <text fg={theme.dim}>
                            {"  No coding agents detected for this ticket."}
                          </text>
                        }
                      >
                        <For each={task().agents}>
                          {(a) => (
                            <box
                              flexDirection="column"
                              paddingLeft={1}
                              border={["left"]}
                              borderColor={agentStateColor(a.state)}
                              marginBottom={1}
                            >
                              <text fg={agentStateColor(a.state)}>
                                <b>
                                  {`${a.agent} · ${a.state.toUpperCase()} (${a.source}) · ${formatRelativeTime(a.updatedAt)}`}
                                </b>
                              </text>
                              <text fg={theme.muted} wrapMode="word">
                                {a.summary || a.cwd}
                              </text>
                            </box>
                          )}
                        </For>
                      </Show>
                    </box>
                  </box>
                </Show>
              </scrollbox>
            </box>
          );
        }}
      </Show>
    </box>
  );
}
