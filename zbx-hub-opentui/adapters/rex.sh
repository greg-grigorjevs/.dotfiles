#!/usr/bin/env bash
set -euo pipefail

find_rex() {
  local candidate
  for candidate in \
    "${REX_BIN_DIR:-}/rex" \
    "$(command -v rex 2>/dev/null || true)" \
    "$HOME/Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex" \
    "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex"
  do
    if [[ -n "$candidate" && -x "$candidate" ]]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

cmd=${1:-}
shift || true

rex_bin=$(find_rex || true)
if [[ -z "$rex_bin" ]]; then
  if [[ "$cmd" == "list" ]]; then
    printf '[]\n'
    exit 0
  fi
  printf 'rex adapter: rex CLI not found\n' >&2
  exit 1
fi

case "$cmd" in
  list)
    lua_script='
      local listed = rex.call("session.list")
      if not listed or not listed.sessions then return {} end
      local prio = { blocked = 5, error = 4, working = 3, done = 2, idle = 1 }
      local out = {}
      for _, s in ipairs(listed.sessions) do
        local v = rex.session.view { session_id = s.session_id }
        local cwd = ""
        local tabs = 0
        local panes = 0
        local best_status = nil
        local best_prio = 0
        if v then
          tabs = #(v.windows or {})
          for _, w in ipairs(v.windows or {}) do
            for _, layer in ipairs(w.layers or {}) do
              for _, blk in ipairs(layer.blocks or {}) do
                panes = panes + 1
                if blk.creator_name == "com.superlogical.terminal" then
                  if cwd == "" then
                    local proc = rex.block.call("com.superlogical.terminal", "process", {
                      session_id = s.session_id,
                      block_id = blk.block_id,
                    })
                    if proc and proc.foreground and type(proc.foreground.cwd) == "string" and proc.foreground.cwd ~= "" then
                      cwd = proc.foreground.cwd
                    elseif proc and proc.ancestors then
                      for _, a in ipairs(proc.ancestors) do
                        if type(a.cwd) == "string" and a.cwd ~= "" then
                          cwd = a.cwd
                          break
                        end
                      end
                    end
                    if cwd == "" then
                      local pwd_res = rex.block.call("com.superlogical.terminal", "pwd", {
                        session_id = s.session_id,
                        block_id = blk.block_id,
                      })
                      if pwd_res and type(pwd_res.pwd) == "string" and pwd_res.pwd ~= "" then
                        cwd = (pwd_res.pwd:gsub("^file://[^/]*", ""))
                      end
                    end
                  end
                  local st = rex.block.call("com.superlogical.terminal", "program_status", {
                    session_id = s.session_id,
                    block_id = blk.block_id,
                  })
                  if st and st.records then
                    for _, r in ipairs(st.records) do
                      local p = prio[r.state] or 0
                      if p > best_prio then
                        best_prio = p
                        best_status = r.state
                      end
                    end
                  end
                end
              end
            end
          end
        end
        local clean_name = (s.label or ""):gsub(" %[[^%[%]]+%]$", "")
        table.insert(out, {
          id = s.session_id,
          name = clean_name,
          cwd = cwd,
          status = best_status,
          tabs = tabs,
          panes = panes,
        })
      end
      return out
    '
    raw=$("$rex_bin" do --autostart=false --json -e "$lua_script" 2>/dev/null || true)
    if [[ -z "$raw" ]]; then
      printf '[]\n'
      exit 0
    fi
    if command -v jq >/dev/null 2>&1; then
      printf '%s\n' "$raw" | jq -c 'if type == "array" then . elif (.result | type) == "array" then .result elif (.value | type) == "array" then .value else [] end' 2>/dev/null || printf '[]\n'
    else
      printf '%s\n' "$raw"
    fi
    ;;

  focus|open)
    cwd=${1:?cwd required}
    name=${2:?name required}
    shift 2

    sessions_json=$("$0" list 2>/dev/null || printf '[]')
    session_id=""
    if command -v jq >/dev/null 2>&1; then
      session_id=$(printf '%s\n' "$sessions_json" | jq -r --arg cwd "$cwd" --arg name "$name" '
        ([.[] | select(.cwd == $cwd)][0].id)
        // ([.[] | select(.name == $name)][0].id)
        // empty
      ')
    fi

    if [[ -z "$session_id" ]]; then
      created=$("$rex_bin" new "$name" -c "$cwd" --json)
      session_id=$(printf '%s\n' "$created" | jq -er '.session_id')
    fi

    "$rex_bin" do session.select "session_id=$session_id" >/dev/null 2>&1 || true

    if [[ "$cmd" == "open" && $# -gt 0 ]]; then
      tab_label=$(basename "$1")
      "$rex_bin" window new "$tab_label" -s "$session_id" -c "$cwd" -- "$@" >/dev/null
    fi

    open -a Rex >/dev/null 2>&1 || true
    ;;

  close)
    session_id=${1:?session id required}
    "$rex_bin" kill "$session_id" >/dev/null
    ;;

  *)
    printf 'Usage: rex.sh <list|focus <cwd> <name>|open <cwd> <name> <cmd...>|close <id>>\n' >&2
    exit 2
    ;;
esac
