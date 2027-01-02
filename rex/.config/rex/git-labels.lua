local cfg_dir = (os.getenv("XDG_CONFIG_HOME") or (os.getenv("HOME") .. "/.config")) .. "/rex"
package.path = cfg_dir .. "/?.lua" .. (package.path ~= "" and (";" .. package.path) or "")

local ok_git, git_info = pcall(require, "git_info")
if not ok_git then
  git_info = nil
end
local session_mru = require("session_mru")

local last_focused_sid = nil
local order_sync_timer = nil
local git_cache = {}
local session_cwd = {}

local function sync_session_order(sessions, views_by_sid)
  if not sessions then
    local listed = rex.call("session.list")
    if not listed or not listed.sessions then return end
    sessions = listed.sessions
  end

  local alive = {}
  local cur = {}
  for i, s in ipairs(sessions) do
    alive[s.session_id] = true
    cur[i] = s.session_id
  end

  local order = session_mru.read()
  local mru_sessions = session_mru.sort_sessions(sessions, order)
  local seen_receipts = session_mru.read_seen_receipts()

  local items = {}
  local picker_by_sid = {}
  for i, s in ipairs(mru_sessions) do
    local v = views_by_sid and views_by_sid[s.session_id] or rex.session.view { session_id = s.session_id }
    local status = session_mru.session_best_status(v, s.session_id, seen_receipts)
    local tabs_str, panes_str = session_mru.count_tabs_panes(v)
    local cwd = session_cwd[s.session_id]
    local git_sub = (git_info and cwd and git_cache[cwd] and git_info.format_picker_subtitle(git_cache[cwd])) or ""
    picker_by_sid[s.session_id] = {
      tabs = tabs_str,
      panes = panes_str,
      status = status or "",
      git = (git_sub or ""):gsub("[\t\r\n]+", " "),
    }
    items[i] = {
      session_id = s.session_id,
      status = status,
    }
  end

  session_mru.write_picker_cache(picker_by_sid)

  if #sessions <= 1 then return end

  local focused = (last_focused_sid and alive[last_focused_sid]) and last_focused_sid or nil
  session_mru.sort_by_switcher(items, {
    current_session_id = focused,
    current_position = "top",
  })

  for i, item in ipairs(items) do
    local id = item.session_id
    if cur[i] ~= id then
      local before_id = cur[i]
      local _, merr = rex.call("session.move", {
        session_id = id,
        before_session_id = before_id,
      })
      if merr ~= nil then
        rex.log("warn", "session.move failed for " .. id .. ": " .. tostring(merr))
        return
      end
      for j = i + 1, #cur do
        if cur[j] == id then
          table.remove(cur, j)
          break
        end
      end
      table.insert(cur, i, id)
    end
  end
end

local function schedule_order_sync(delay)
  if order_sync_timer then
    order_sync_timer:cancel()
  end
  order_sync_timer = rex.after(delay, function()
    order_sync_timer = nil
    sync_session_order()
  end)
end

local function sync_focused_session()
  local sid = session_mru.focused_session_id()
  if sid and sid ~= last_focused_sid then
    last_focused_sid = sid
    session_mru.touch(sid)
    sync_session_order()
  end
end

local state = {}
local pending_timers = {}
local local_host_id = git_info and git_info.local_host_id() or nil
local consecutive_errors = 0

local scope = rex.args.once and "session" or "all"
local att, aerr = rex.call("session.attach_all", { event_scope = scope })
if not att then
  rex.log("error", "session.attach_all failed: " .. tostring(aerr))
  rex.stop(1)
  return
end

local function resolve_base(sid, current_label)
  local st = state[sid]
  if st and current_label == st.last_written then
    return st.base
  end

  local stripped
  if st and st.last_suffix and st.last_suffix ~= ""
     and #current_label >= #st.last_suffix
     and current_label:sub(-#st.last_suffix) == st.last_suffix then
    stripped = current_label:sub(1, #current_label - #st.last_suffix)
  else
    stripped = git_info and git_info.strip_label_suffix(current_label) or current_label
  end

  local base = stripped:match("^%s*(.-)%s*$") or ""
  state[sid] = st or {}
  state[sid].base = base
  return base
end

local function update_sessions(target_sid)
  if git_info and not local_host_id then
    local_host_id = git_info.local_host_id()
  end

  local targets = {}
  if target_sid then
    local v = rex.session.view { session_id = target_sid }
    if not v then return end
    table.insert(targets, { session_id = target_sid, label = v.label, view = v })
  else
    local listed = rex.call("session.list")
    if not listed or not listed.sessions then
      consecutive_errors = consecutive_errors + 1
      if consecutive_errors >= 3 then
        rex.stop(1)
      end
      return
    end
    consecutive_errors = 0

    local alive = {}
    for _, s in ipairs(listed.sessions) do
      alive[s.session_id] = true
      table.insert(targets, { session_id = s.session_id, label = s.label })
    end

    for sid in pairs(state) do
      if not alive[sid] then
        state[sid] = nil
        session_cwd[sid] = nil
        if pending_timers[sid] then
          pending_timers[sid]:cancel()
          pending_timers[sid] = nil
        end
      end
    end
    for sid in pairs(session_cwd) do
      if not alive[sid] then
        session_cwd[sid] = nil
      end
    end
    session_mru.prune(alive)
  end

  local resolved = {}
  local views_by_sid = {}
  local cwds = {}
  for _, t in ipairs(targets) do
    local v = t.view or rex.session.view { session_id = t.session_id }
    if v then
      views_by_sid[t.session_id] = v
      local current_label = v.label or t.label or ""
      local cwd = nil
      if git_info then
        local primary = git_info.session_primary_block(v)
        if primary and (not local_host_id or primary.host_id == local_host_id) then
          cwd = git_info.block_cwd(t.session_id, primary.block_id)
          if cwd then
            table.insert(cwds, cwd)
          end
        end
      end
      session_cwd[t.session_id] = cwd
      table.insert(resolved, {
        session_id = t.session_id,
        current_label = current_label,
        cwd = cwd,
      })
    end
  end

  if git_info then
    local git_by_cwd = git_info.fetch_many(cwds, 2)

    if target_sid == nil then
      local next_cache = {}
      for _, cwd in ipairs(cwds) do
        next_cache[cwd] = git_by_cwd[cwd] or false
      end
      git_cache = next_cache
    else
      for _, cwd in ipairs(cwds) do
        git_cache[cwd] = git_by_cwd[cwd] or false
      end
    end
    git_info.write_cache(git_cache)

    for _, entry in ipairs(resolved) do
      local base = resolve_base(entry.session_id, entry.current_label)
      if base ~= "" then
        local suffix = entry.cwd and git_info.format_label_suffix(git_by_cwd[entry.cwd], base) or ""
        local new_label = git_info.apply_label(base, suffix)
        state[entry.session_id] = {
          base = base,
          last_written = new_label,
          last_suffix = suffix,
        }
        if new_label ~= entry.current_label then
          local _, serr = rex.session.set_label {
            session_id = entry.session_id,
            label = new_label,
          }
          if serr ~= nil then
            rex.log("warn", "set_label failed for " .. entry.session_id .. ": " .. tostring(serr))
            state[entry.session_id].last_written = entry.current_label
          end
        end
      end
    end
  end

  if target_sid == nil then
    sync_session_order(targets, views_by_sid)
  end
end

local function schedule(sid, delay)
  if pending_timers[sid] then
    pending_timers[sid]:cancel()
  end
  pending_timers[sid] = rex.after(delay, function()
    pending_timers[sid] = nil
    update_sessions(sid)
  end)
end

last_focused_sid = session_mru.focused_session_id()
if last_focused_sid then
  session_mru.touch(last_focused_sid)
end

update_sessions(nil)

if rex.args.once then
  return
end

rex.on("session_created", function(ctx, ev)
  local sid = (ev.session and ev.session.session_id) or ctx.session_id
  if sid then
    session_mru.touch(sid)
    schedule(sid, 0.3)
    schedule_order_sync(0.4)
  end
end)

rex.on("session_destroyed", function(ctx, ev)
  local sid = ev.session_id or ctx.session_id
  if sid then
    session_mru.remove(sid)
    if last_focused_sid == sid then
      last_focused_sid = nil
    end
    if pending_timers[sid] then
      pending_timers[sid]:cancel()
      pending_timers[sid] = nil
    end
    state[sid] = nil
    session_cwd[sid] = nil
    schedule_order_sync(0.2)
  end
end)

rex.on("session_label_changed", function(ctx, ev)
  local sid = ctx.session_id
  local st = sid and state[sid]
  if sid and (not st or ev.label ~= st.last_written) then
    resolve_base(sid, ev.label or "")
    schedule(sid, 0.1)
  end
end)

rex.on("active_window_changed", function(ctx, ev)
  sync_focused_session()
  if ctx.session_id then schedule(ctx.session_id, 0.3) end
end)

rex.on("terminal.pwd_changed", function(ctx, ev)
  if ctx.session_id then schedule(ctx.session_id, 0.3) end
end)

rex.on("terminal.process_changed", function(ctx, ev)
  if ctx.session_id then schedule(ctx.session_id, 0.5) end
end)

rex.on("terminal.program_status_changed", function(ctx, ev)
  if ctx.session_id then schedule(ctx.session_id, 0.5) end
  schedule_order_sync(0.5)
end)

rex.every(5, function()
  update_sessions(nil)
end)

rex.every(1, sync_focused_session)
