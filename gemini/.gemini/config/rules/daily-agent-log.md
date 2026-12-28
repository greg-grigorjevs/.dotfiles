---
trigger: always_on
description: Log completed agentic tasks and later rework to today's Obsidian daily note.
---
# Daily Agent Log

- Log completed, verified tasks and changes to today's Obsidian daily note using `~/.dotfiles/bin/log-agent-work`.
- Do **not** log tasks that are still in progress, failed attempts, or pure Q&A.
- When a task or change is finished and verified, add an entry with a concise summary, context (repo or ticket if applicable), and optional undernotes for key decisions or caveats:
  - `~/.dotfiles/bin/log-agent-work add --context "<repo-or-ticket>" --summary "<what was done>"` (repeat `--note "<text>"` if needed).
  - Keep `--summary` short, simple, and informal (a few plain words, e.g., `"Added deep links for tickets"`, `"Cached daily log reads"`). Put technical details into `--note` — brief and readable (a short sentence per bullet, enough to recall what changed without turning into a wall of text).
  - For changes inside `~/.dotfiles`, include the specific subfolder(s) in `--context` (e.g., `dotfiles/zbx-hub`, `dotfiles/bin`, `dotfiles/rex`, `dotfiles/gemini`) instead of just `dotfiles`.
- When a previously logged task needs to be reworked or redone later, add a timestamped undernote to that entry explaining what changed and why (run `log-agent-work list` first if unsure of the entry text):
  - `~/.dotfiles/bin/log-agent-work rework --match "<substring>" --what "<what changed>" --why "<why>"`
- If sandbox permissions block writing to the Obsidian vault, re-run the `log-agent-work` command with `BypassSandbox: true`.
