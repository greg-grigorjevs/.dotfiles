---
trigger: always_on
description: Commit completed work for easy rollback, and amend unpushed commits on follow-up fixes.
---
# Commit Workflow

- After completing and verifying a task in a git repository, commit your changes with a clear, concise commit message so the user can easily roll back.
- If follow-up fixes or adjustments are requested for work in the latest commit — and that commit has not been pushed to a remote — amend the commit (`git commit --amend`) instead of creating extra fixup commits.
- Only stage files belonging to the current task; leave unrelated pre-existing uncommitted changes untouched.
- Never amend a commit that has already been pushed, and do not push unless explicitly asked.
