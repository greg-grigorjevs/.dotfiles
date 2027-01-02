local M = {}

local TERMINAL_CREATOR = "com.superlogical.terminal"

M.CACHE_MAX_AGE = 60

function M.cache_path()
  local base = os.getenv("XDG_CACHE_HOME")
  if not base or base == "" then
    local home = os.getenv("HOME")
    if not home or home == "" then return nil end
    base = home .. "/.cache"
  end
  return base .. "/rex/git-info.json"
end

function M.read_cache(max_age)
  local path = M.cache_path()
  if not path then return nil end

  local f = io.open(path, "rb")
  if not f then return nil end
  local raw = f:read("*a")
  f:close()
  if not raw or raw == "" then return nil end

  local ok, data = pcall(rex.json.decode, raw)
  if not ok or type(data) ~= "table" or type(data.by_cwd) ~= "table" then
    return nil
  end

  local limit = (max_age == nil) and M.CACHE_MAX_AGE or max_age
  if type(data.updated_at) ~= "number" or (os.time() - data.updated_at) > limit then
    return nil
  end

  return data.by_cwd
end

function M.write_cache(by_cwd)
  local path = M.cache_path()
  if not path then return false end

  local ok, encoded = pcall(rex.json.encode, {
    updated_at = os.time(),
    by_cwd = by_cwd or {},
  })
  if not ok or type(encoded) ~= "string" then return false end

  local tmp = path .. ".tmp"
  local f = io.open(tmp, "wb")
  if not f then
    local dir = path:match("^(.+)/[^/]+$")
    if dir then
      rex.exec({ "mkdir", "-p", dir })
    end
    f = io.open(tmp, "wb")
    if not f then return false end
  end

  f:write(encoded)
  f:close()

  local renamed = os.rename(tmp, path)
  if not renamed then
    os.remove(tmp)
    return false
  end
  return true
end

local function truncate_utf8(s, max_bytes)
  if #s <= max_bytes then return s end
  if max_bytes <= 0 then return "" end
  local i = max_bytes
  while i > 0 do
    local b = s:byte(i + 1)
    if not b or b < 0x80 or b >= 0xC0 then
      break
    end
    i = i - 1
  end
  return s:sub(1, i)
end

local function normalize_name(s)
  return (s:lower():gsub("[%._/]+", "-"))
end

function M.local_host_id()
  local res = rex.call("server.status")
  return res and res.host_id or nil
end

function M.url_decode(str)
  return (str:gsub("%%(%x%x)", function(hex)
    return string.char(tonumber(hex, 16))
  end))
end

function M.block_cwd(session_id, block_id)
  if not block_id then return nil end
  local args = { block_id = block_id }
  if session_id ~= nil then
    args.session_id = session_id
  end

  local proc = rex.block.call(TERMINAL_CREATOR, "process", args)
  if proc then
    if proc.foreground and type(proc.foreground.cwd) == "string" and proc.foreground.cwd ~= "" then
      return proc.foreground.cwd
    end
    for _, a in ipairs(proc.ancestors or {}) do
      if type(a.cwd) == "string" and a.cwd ~= "" then
        return a.cwd
      end
    end
  end

  local pwd_res = rex.block.call(TERMINAL_CREATOR, "pwd", args)
  if pwd_res and type(pwd_res.pwd) == "string" and pwd_res.pwd ~= "" then
    local p = pwd_res.pwd
    if p:sub(1, 7) == "file://" then
      p = M.url_decode(p:gsub("^file://[^/]*", ""))
    end
    if p ~= "" then return p end
  end

  if proc and type(proc.home) == "string" and proc.home ~= "" then
    return proc.home
  end
  return nil
end

function M.session_primary_block(view)
  if not view or not view.windows then return nil end

  local active_win
  for _, w in ipairs(view.windows) do
    if w.window_id == view.active_window_id then
      active_win = w
      break
    end
  end

  if active_win then
    for _, layer in ipairs(active_win.layers or {}) do
      if layer.kind == "tiled" then
        for _, blk in ipairs(layer.blocks or {}) do
          if blk.creator_name == TERMINAL_CREATOR and blk.block_id == active_win.focused_block_id then
            return blk
          end
        end
      end
    end
    for _, layer in ipairs(active_win.layers or {}) do
      if layer.kind == "tiled" then
        for _, blk in ipairs(layer.blocks or {}) do
          if blk.creator_name == TERMINAL_CREATOR then
            return blk
          end
        end
      end
    end
  end

  for _, w in ipairs(view.windows) do
    for _, layer in ipairs(w.layers or {}) do
      if layer.kind == "tiled" then
        for _, blk in ipairs(layer.blocks or {}) do
          if blk.creator_name == TERMINAL_CREATOR then
            return blk
          end
        end
      end
    end
  end

  for _, w in ipairs(view.windows) do
    for _, layer in ipairs(w.layers or {}) do
      for _, blk in ipairs(layer.blocks or {}) do
        if blk.creator_name == TERMINAL_CREATOR then
          return blk
        end
      end
    end
  end

  return nil
end

function M.parse_status(stdout)
  if type(stdout) ~= "string" or stdout == "" then return nil end

  local oid, head, upstream
  local ahead, behind = 0, 0
  local dirty, detached, initial = false, false, false

  for line in (stdout .. "\n"):gmatch("([^\r\n]*)\r?\n") do
    if line ~= "" then
      if line:sub(1, 1) == "#" then
        local v = line:match("^# branch%.oid (.+)$")
        if v then
          oid = v
          if v == "(initial)" then initial = true end
        else
          v = line:match("^# branch%.head (.+)$")
          if v then
            if v == "(detached)" then
              detached = true
            else
              head = v
            end
          else
            v = line:match("^# branch%.upstream (.+)$")
            if v then
              upstream = v
            else
              local a, b = line:match("^# branch%.ab %+(%d+) %-(%d+)$")
              if a then
                ahead = tonumber(a) or 0
                behind = tonumber(b) or 0
              end
            end
          end
        end
      else
        dirty = true
      end
    end
  end

  local branch = detached and ("@" .. (oid and oid:sub(1, 7) or "HEAD")) or head
  if not branch or branch == "" then return nil end

  return {
    branch = branch,
    oid = oid,
    upstream = upstream,
    ahead = ahead,
    behind = behind,
    dirty = dirty,
    detached = detached,
    initial = initial,
  }
end

function M.fetch_many(cwds, timeout_secs)
  local timeout = timeout_secs or 2
  local seen = {}
  local handles = {}
  local results = {}

  for _, cwd in ipairs(cwds or {}) do
    if type(cwd) == "string" and cwd ~= "" and not seen[cwd] then
      seen[cwd] = true
      local h = rex.exec.start(
        { "git", "--no-optional-locks", "status", "--porcelain=v2", "--branch" },
        { cwd = cwd, timeout = timeout, stderr = false }
      )
      if h then
        table.insert(handles, { cwd = cwd, handle = h })
      end
    end
  end

  for _, item in ipairs(handles) do
    local res = item.handle:wait(timeout)
    if res and res.ok then
      local info = M.parse_status(res.stdout)
      if info then
        results[item.cwd] = info
      end
    end
  end

  return results
end

function M.strip_label_suffix(label)
  if type(label) ~= "string" then return "" end
  return (label:gsub(" %[[^%[%]]+%]$", ""))
end

function M.format_label_suffix(info, base_label)
  if not info then return "" end

  local parts = {}
  if not base_label or normalize_name(info.branch) ~= normalize_name(base_label) then
    local br = info.branch
    if #br > 24 then
      br = truncate_utf8(br, 21) .. "…"
    end
    table.insert(parts, br)
  end

  if info.upstream then
    if info.ahead > 0 then
      table.insert(parts, "↑" .. info.ahead)
    end
    if info.behind > 0 then
      table.insert(parts, "↓" .. info.behind)
    end
  elseif not info.detached and not info.initial then
    table.insert(parts, "↑?")
  end

  if info.dirty then
    table.insert(parts, "*")
  end

  if #parts == 0 then return "" end
  return " [" .. table.concat(parts, " ") .. "]"
end

function M.apply_label(base_label, suffix)
  if suffix == "" or suffix == nil then return base_label end
  if #base_label + #suffix > 128 then
    local keep = 128 - #suffix
    if keep < 1 then
      return truncate_utf8(base_label, 128)
    end
    return truncate_utf8(base_label, keep) .. suffix
  end
  return base_label .. suffix
end

function M.format_picker_subtitle(info)
  if not info then return nil end

  local parts = { info.branch }
  if info.upstream then
    local ab = {}
    if info.ahead > 0 then
      table.insert(ab, "↑" .. info.ahead)
    end
    if info.behind > 0 then
      table.insert(ab, "↓" .. info.behind)
    end
    if #ab > 0 then
      table.insert(parts, table.concat(ab, " "))
    end
  elseif not info.detached and not info.initial then
    table.insert(parts, "no upstream")
  end

  if info.dirty then
    table.insert(parts, "*")
  end

  return table.concat(parts, " · ")
end

return M
