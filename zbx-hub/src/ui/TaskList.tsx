import type { ScrollBoxRenderable } from "@opentui/core";
import { createEffect, For, Show } from "solid-js";
import type { TaskRecord } from "../types.ts";
import {
  agentStateColor,
  ciSummaryBadge,
  prSummaryBadge,
  taskMarker,
  truncate,
} from "./format.ts";
import { theme } from "./theme.ts";

export interface TaskListProps {
  readonly tasks: readonly TaskRecord[];
  readonly selectedKey: string | null;
  readonly onSelect: (key: string) => void;
  readonly widthPercent?: `${number}%`;
}

export function TaskList(props: TaskListProps) {
  let scrollRef: ScrollBoxRenderable | undefined;

  createEffect(() => {
    const key = props.selectedKey;
    if (key && scrollRef) {
      scrollRef.scrollChildIntoView(`task-row-${key}`, { align: "nearest" });
    }
  });

  return (
    <box
      flexDirection="column"
      width={props.widthPercent ?? "42%"}
      flexShrink={0}
      height="100%"
      border={true}
      borderStyle="rounded"
      borderColor={theme.border}
      backgroundColor={theme.panelBg}
      title={` Tasks (${props.tasks.length}) `}
      titleColor={theme.accent}
    >
      <Show
        when={props.tasks.length > 0}
        fallback={
          <box padding={1}>
            <text fg={theme.muted}>No matching tasks.</text>
          </box>
        }
      >
        <scrollbox
          ref={(el: ScrollBoxRenderable) => {
            scrollRef = el;
          }}
          flexGrow={1}
          scrollY={true}
          paddingLeft={1}
          paddingRight={1}
        >
          <box flexDirection="column">
            <For each={props.tasks}>
              {(task) => {
                const isSelected = () => props.selectedKey === task.key;
                const marker = () => taskMarker(task);
                const ci = () => ciSummaryBadge(task.jenkinsBuilds);
                const pr = () => prSummaryBadge(task.pullRequests);
                const versionPills = () =>
                  task.worktrees
                    .map((wt) => wt.version ?? "trunk")
                    .slice(0, 4)
                    .join(" ");
                const dirtyCount = () =>
                  task.worktrees.reduce(
                    (acc, wt) => acc + wt.dirtyFiles + wt.untrackedFiles,
                    0,
                  );

                return (
                  <box
                    id={`task-row-${task.key}`}
                    flexDirection="column"
                    paddingLeft={1}
                    paddingRight={1}
                    marginBottom={0}
                    backgroundColor={
                      isSelected() ? theme.selectedBg : "transparent"
                    }
                    onMouseDown={() => props.onSelect(task.key)}
                  >
                    <box
                      flexDirection="row"
                      justifyContent="space-between"
                      width="100%"
                      height={1}
                    >
                      <box flexDirection="row" gap={1}>
                        <text fg={marker().color}>
                          <b>{marker().symbol}</b>
                        </text>
                        <text
                          fg={isSelected() ? theme.text : theme.accent}
                        >
                          <b>{task.key}</b>
                        </text>
                        <Show when={versionPills().length > 0}>
                          <text fg={theme.muted}>{versionPills()}</text>
                        </Show>
                        <Show when={dirtyCount() > 0}>
                          <text fg={theme.yellow}>{`*${dirtyCount()}`}</text>
                        </Show>
                      </box>

                      <box flexDirection="row" gap={1}>
                        <Show when={task.unreadComments.length > 0}>
                          <text fg={theme.yellow}>
                            {`+${task.unreadComments.length}c`}
                          </text>
                        </Show>
                        <Show when={task.statusChanged}>
                          <text fg={theme.yellow}>Δst</text>
                        </Show>
                        <Show when={pr()}>
                          {(badge) => (
                            <text fg={badge().color}>{badge().label}</text>
                          )}
                        </Show>
                        <Show when={ci()}>
                          {(badge) => (
                            <text fg={badge().color}>{badge().label}</text>
                          )}
                        </Show>
                        <Show when={task.highestAgentState}>
                          {(state) => (
                            <text fg={agentStateColor(state())}>
                              {`@${state()}`}
                            </text>
                          )}
                        </Show>
                        <Show when={task.sessions.length > 0}>
                          <text fg={theme.green}>
                            {`[${task.sessions.length}s]`}
                          </text>
                        </Show>
                      </box>
                    </box>

                    <box
                      flexDirection="row"
                      justifyContent="space-between"
                      width="100%"
                      height={1}
                      paddingLeft={2}
                    >
                      <text
                        fg={isSelected() ? theme.text : theme.muted}
                        wrapMode="none"
                        truncate={true}
                        flexGrow={1}
                        flexShrink={1}
                      >
                        {task.summary.replace(/\s+/g, " ").trim()}
                      </text>
                      <text
                        fg={task.statusChanged ? theme.yellow : theme.dim}
                        wrapMode="none"
                        flexShrink={0}
                        marginLeft={1}
                      >
                        {truncate(task.status, 16)}
                      </text>
                    </box>
                  </box>
                );
              }}
            </For>
          </box>
        </scrollbox>
      </Show>
    </box>
  );
}
