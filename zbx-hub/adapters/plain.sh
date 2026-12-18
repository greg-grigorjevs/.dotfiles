#!/usr/bin/env bash
set -euo pipefail

cmd=${1:-}
shift || true

case "$cmd" in
  list)
    printf '[]\n'
    ;;
  focus|open)
    cwd=${1:?cwd required}
    open -a Terminal "$cwd"
    ;;
  close)
    exit 0
    ;;
  *)
    printf 'Usage: plain.sh <list|focus <cwd> <name>|open <cwd> <name> <cmd...>|close <id>>\n' >&2
    exit 2
    ;;
esac
