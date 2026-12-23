local M = {}

M.MAX_ENTRIES = 200

local rand_counter = 0
do
  local addr = tostring({}):match("(%x+)$")
  local seed = os.time() + ((addr and tonumber(addr:sub(-7), 16)) or 0)
  math.randomseed(seed)
end

local B64_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
local B64_MAP = {}
for i = 1, #B64_CHARS do
  B64_MAP[B64_CHARS:byte(i)] = i - 1
end

local function base64_decode(input)
  if type(input) ~= "string" then return nil end
  local out = {}
  local vals = {}
  local n = 0

  for i = 1, #input do
    local b = input:byte(i)
    if b == 61 then -- '='
      break
    end
    local v = B64_MAP[b]
    if v ~= nil then
      n = n + 1
      vals[n] = v
      if n == 4 then
        local num = vals[1] * 262144 + vals[2] * 4096 + vals[3] * 64 + vals[4]
        local c1 = math.floor(num / 65536) % 256
        local c2 = math.floor(num / 256) % 256
        local c3 = num % 256
        table.insert(out, string.char(c1, c2, c3))
        n = 0
      end
    elseif b ~= 32 and b ~= 9 and b ~= 10 and b ~= 13 then
      return nil
    end
  end

  if n == 2 then
    local num = vals[1] * 262144 + vals[2] * 4096
    local c1 = math.floor(num / 65536) % 256
    table.insert(out, string.char(c1))
  elseif n == 3 then
    local num = vals[1] * 262144 + vals[2] * 4096 + vals[3] * 64
    local c1 = math.floor(num / 65536) % 256
    local c2 = math.floor(num / 256) % 256
    table.insert(out, string.char(c1, c2))
  elseif n == 1 then
    return nil
  end

  return table.concat(out)
end

function M.state_path()
  local base = os.getenv("XDG_STATE_HOME")
  if not base or base == "" then
    local home = os.getenv("HOME")
    if not home or home == "" then return nil end
    base = home .. "/.local/state"
  end
  return base .. "/rex/session-mru.json"
end

function M.read()
  local path = M.state_path()
  if not path then return {} end

  local f = io.open(path, "rb")
  if not f then return {} end
  local raw = f:read("*a")
  f:close()
  if not raw or raw == "" then return {} end

  local ok, data = pcall(rex.json.decode, raw)
  if not ok or type(data) ~= "table" or type(data.order) ~= "table" then
    return {}
  end

  local order = {}
  local seen = {}
  for _, id in ipairs(data.order) do
    if type(id) == "string" and id ~= "" and not seen[id] then
      seen[id] = true
      table.insert(order, id)
      if #order >= M.MAX_ENTRIES then break end
    end
  end

  return order
end

function M.write(order)
  local path = M.state_path()
  if not path then return false end

  local ok, encoded = pcall(rex.json.encode, {
    updated_at = os.time(),
    order = order or {},
  })
  if not ok or type(encoded) ~= "string" then return false end

  rand_counter = rand_counter + 1
  local tmp = string.format("%s.%d.%d.%d.tmp", path, os.time(), rand_counter, math.random(100000, 999999))
  local f = io.open(tmp, "wb")
  if not f then
    local dir = path:match("^(.+)/[^/]+$")
    if dir then
      rex.exec({ "mkdir", "-p", dir })
    end
    f = io.open(tmp, "wb")
    if not f then return false end
  end

  local wrote = f:write(encoded)
  local closed = f:close()
  if not wrote or not closed then
    os.remove(tmp)
    return false
  end

  local renamed = os.rename(tmp, path)
  if not renamed then
    os.remove(tmp)
    return false
  end
  return true
end

local function orders_equal(a, b)
  if #a ~= #b then return false end
  for i = 1, #a do
    if a[i] ~= b[i] then return false end
  end
  return true
end

function M.touch(session_id, alive_set)
  local order = M.read()
  if type(session_id) ~= "string" or session_id == "" then
    return order
  end

  if order[1] == session_id and alive_set == nil then
    return order
  end

  local next_order = { session_id }
  for _, id in ipairs(order) do
    if id ~= session_id and (alive_set == nil or alive_set[id]) then
      table.insert(next_order, id)
      if #next_order >= M.MAX_ENTRIES then break end
    end
  end

  if not orders_equal(order, next_order) then
    M.write(next_order)
  end
  return next_order
end

function M.previous(current_session_id, alive_set)
  local order = M.read()
  for _, id in ipairs(order) do
    if id ~= current_session_id and (alive_set == nil or alive_set[id]) then
      return id
    end
  end
  return nil
end

function M.remove(session_id)
  local order = M.read()
  if type(session_id) ~= "string" or session_id == "" then
    return order
  end

  local next_order = {}
  local changed = false
  for _, id in ipairs(order) do
    if id == session_id then
      changed = true
    else
      table.insert(next_order, id)
    end
  end

  if changed then
    M.write(next_order)
  end
  return next_order
end

function M.prune(alive_set)
  local order = M.read()
  if type(alive_set) ~= "table" then
    return order
  end

  local next_order = {}
  for _, id in ipairs(order) do
    if alive_set[id] then
      table.insert(next_order, id)
    end
  end

  if #next_order ~= #order then
    M.write(next_order)
  end
  return next_order
end

function M.sort_sessions(sessions, order)
  if type(sessions) ~= "table" then return {} end

  local mru = order or M.read()
  local rank = {}
  for i, id in ipairs(mru) do
    rank[id] = i
  end

  local sorted = {}
  local orig_idx = {}
  for i, s in ipairs(sessions) do
    sorted[i] = s
    orig_idx[s] = i
  end

  table.sort(sorted, function(a, b)
    local ra = rank[a.session_id]
    local rb = rank[b.session_id]
    if ra and rb then
      return ra < rb
    elseif ra then
      return true
    elseif rb then
      return false
    end
    return orig_idx[a] < orig_idx[b]
  end)

  return sorted
end

function M.focused_session_id()
  local res = rex.exec(
    { "/usr/bin/defaults", "export", "com.superlogical.rex", "-" },
    { timeout = 1, stderr = false }
  )
  if not res or not res.ok or type(res.stdout) ~= "string" then
    return nil
  end

  local b64 = res.stdout:match("<key>Workspace%.lastFocusedSession</key>%s*<data>(.-)</data>")
  if not b64 or b64 == "" then
    return nil
  end

  local decoded = base64_decode(b64)
  if not decoded or decoded == "" then
    return nil
  end

  local ok, data = pcall(rex.json.decode, decoded)
  if not ok or type(data) ~= "table" then
    return nil
  end

  local sid = data.sessionID
  if type(sid) == "string" and sid ~= "" then
    return sid
  end
  return nil
end

return M
