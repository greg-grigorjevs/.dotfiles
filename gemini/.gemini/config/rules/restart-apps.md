---
trigger: always_on
description: Restart local apps after applying and verifying code changes so the updated build is running.
---
# Restart Apps After Changes

- After applying, building, and verifying changes to a local desktop, menu-bar, or background app, restart the running app instance so the user immediately has the updated build running.
- Prefer the project's built-in bundle/run script when available (e.g., `./scripts/bundle.sh --run`); otherwise stop the existing app process and launch the newly built bundle or binary.
- Verify the restarted process is running before concluding the task.
