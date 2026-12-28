# zbx-hub

Terminal-agnostic task cockpit and local sync cache built with **Rust + Ratatui** (`ratatui` + `rusqlite`). Build with `cargo build --release` (the `bin/zbx-hub` wrapper builds automatically if missing).

Groups all context by **ticket key** (`ZBX-*` / `ZBXNEXT-*`):
- **Jira**: assigned & watched tickets, recent status changes, unread comments
- **Git**: local Zabbix worktrees (`7.0`, `8.0`, `8.2`, trunk), dirty/untracked counts, ahead/behind, diff stats
- **Bitbucket**: open PRs authored or assigned to you for review, approvals/needs-work, comment/task counts
- **Jenkins**: latest build results (`api`, `frontend`, `frontend-phpunit`, `syntax-check`)
- **Workspaces**: open sessions via swappable adapter (`rex`, `tmux`, `plain`)
- **Coding agents**: status files (`~/.local/state/zbx-hub/agents/*.json`), workspace status, and `opencode` / `agy` process fallback

## Commands

```sh
zbx-hub                  # Launch interactive TUI
zbx-hub sync             # Sync all sources into SQLite + snapshot.json
zbx-hub sync --watch     # Sync continuously every 60s
zbx-hub status           # One-line summary + per-source errors
zbx-hub json             # Print HubSnapshot JSON to stdout
zbx-hub mark-read <KEY>  # Mark a ticket's comments/status/PRs read
zbx-hub focus <KEY> [V]  # Focus (or create) workspace for a ticket/version
```

## Keybindings

| Key | Action |
|-----|--------|
| `j` / `k` / `↑` / `↓` | Move selection (`g` / `G` top/bottom) |
| `/` | Fuzzy search across key, summary, status, branches, PRs, agents (`↑`/`↓`, `Tab`, `Ctrl+d`, `Enter` work while typing; `Esc` exits search keeping query) |
| `f` | Cycle filter (`all` → `attention` → `assigned` → `review` → `watched` → `local`) |
| `1` / `2` / `3` / `Tab` | Switch detail tab (`Overview`, `Code`, `Sessions`) |
| `Ctrl+d` / `Ctrl+u` | Scroll detail pane down / up |
| `Enter` | Focus or open workspace for selected worktree |
| `v` | Cycle version worktree (`7.0`, `8.0`, `8.2`) on multi-version tickets |
| `l` | Open `lazygit` in selected worktree |
| `o` | Open app (`zb o`) for selected worktree |
| `i` | Open Jira ticket in browser |
| `p` | Open primary Bitbucket PR in browser |
| `m` | Mark ticket read (clears unread comment & status-change badges) |
| `x` | Close active workspace session for selected ticket |
| `r` | Trigger immediate background sync |
| `q` / `Ctrl+c` | Quit |

## Configuration (Environment Variables)

- `ZBX_JIRA_URL` (default `https://support.zabbix.com`)
- `ZBX_JIRA_USER` (default `ggrigorjevs`)
- `ZBX_JIRA_KEYCHAIN_SERVICE` / `ZBX_JIRA_TOKEN`
- `ZBX_BITBUCKET_URL` (default `https://git.zabbix.com`)
- `ZBX_BITBUCKET_PROJECT` (`ZBX`), `ZBX_BITBUCKET_REPOSITORY` (`zabbix`)
- `ZBX_BITBUCKET_USER`, `ZBX_BITBUCKET_KEYCHAIN_SERVICE` / `ZBX_BITBUCKET_TOKEN`
- `ZBX_JENKINS_URL` (default `https://ci.zabbix.lan`)
- `ZBX_JENKINS_USER`, `ZBX_JENKINS_KEYCHAIN_SERVICE` / `ZBX_JENKINS_TOKEN`
- `ZBX_HUB_INSECURE_TLS` (default `1` for internal Bitbucket/Jenkins certs, set `0` to enforce TLS verification)
- `ZBX_WORKTREE_REPO` (optional override for Zabbix git repo root)
- `ZBX_HUB_ADAPTER` (`auto` | `rex` | `tmux` | `plain` | `/path/to/adapter`)
- `ZBX_HUB_SYNC_INTERVAL_MS` (default `60000`)

## Workspace Adapter Contract

Adapters live in `adapters/` (`rex.sh`, `tmux.sh`, `plain.sh`) and implement:
- `list` → stdout JSON array `[{ "id", "name", "cwd", "status", "tabs", "panes" }]`
- `focus <cwd> <name>` → focus existing session or create one
- `open <cwd> <name> <cmd...>` → open command in that session
- `close <id>` → close session

## Agent Status File Contract

Any coding agent hook/plugin can drop a JSON file at `~/.local/state/zbx-hub/agents/<id>.json`:

```json
{
  "agent": "opencode",
  "cwd": "/Users/grigorijs.grigorjevs/work/zbx/branches/ZBX-27915-7.0",
  "ticketKey": "ZBX-27915",
  "state": "blocked",
  "summary": "Waiting for confirmation before running DB migration",
  "updatedAt": 1766064000000
}
```

Valid `state` values: `"working" | "blocked" | "error" | "done" | "idle"`.
`working` entries expire after 10 minutes; others expire after 60 minutes.

## Optional `launchd` Background Sync

The TUI syncs automatically on launch and every 60s while open. To keep the cache warm even when the TUI is closed:

```sh
ln -sf ~/.dotfiles/zbx-hub/com.local.zbx-hub-sync.plist ~/Library/LaunchAgents/
launchctl load -w ~/Library/LaunchAgents/com.local.zbx-hub-sync.plist
```
