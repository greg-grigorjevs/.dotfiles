#!/usr/bin/env bash
set -euo pipefail

if ! command -v tmux >/dev/null 2>&1; then
  if [[ "${1:-}" == "list" ]]; then
    printf '[]\n'
    exit 0
  fi
  printf 'tmux adapter: tmux not found\n' >&2
  exit 1
fi

cmd=${1:-}
shift || true

case "$cmd" in
  list)
    if ! tmux list-sessions >/dev/null 2>&1; then
      printf '[]\n'
      exit 0
    fi
    tmux list-sessions -F $'#{session_id}\t#{session_name}\t#{session_path}\t#{session_windows}' \
      | /usr/bin/python3 -c '
import json, sys
out = []
for line in sys.stdin:
    line = line.rstrip("\n")
    if not line:
        continue
    parts = line.split("\t")
    sid, name, cwd, tabs = (parts + ["", "", "", "1"])[:4]
    out.append({
        "id": sid,
        "name": name,
        "cwd": cwd,
        "status": None,
        "tabs": int(tabs) if tabs.isdigit() else 1,
        "panes": 1,
    })
print(json.dumps(out))
'
    ;;

  focus|open)
    cwd=${1:?cwd required}
    name=${2:?name required}
    shift 2
    session_name=${name//./_}

    existing=$(tmux list-sessions -F $'#{session_name}\t#{session_path}' 2>/dev/null \
      | awk -F'\t' -v cwd="$cwd" -v name="$session_name" '$2 == cwd || $1 == name { print $1; exit }')

    if [[ -n "$existing" ]]; then
      target="$existing"
    else
      target="$session_name"
      tmux new-session -d -s "$target" -c "$cwd"
    fi

    if [[ "$cmd" == "open" && $# -gt 0 ]]; then
      tmux new-window -t "=$target" -c "$cwd" "$@"
    fi

    if [[ -n "${TMUX:-}" ]]; then
      tmux switch-client -t "=$target"
    fi
    ;;

  close)
    session_id=${1:?session id required}
    tmux kill-session -t "$session_id"
    ;;

  *)
    printf 'Usage: tmux.sh <list|focus <cwd> <name>|open <cwd> <name> <cmd...>|close <id>>\n' >&2
    exit 2
    ;;
esac
