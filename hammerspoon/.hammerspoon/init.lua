Hyper     = { 'cmd', 'ctrl', 'alt', 'shift' }
local meh = { 'ctrl', 'alt', 'shift' }

-- hs.loadSpoon('EmmyLua')
hs.loadSpoon('SpoonInstall')

spoon.SpoonInstall:andUse('EmmyLua')

-- spoon.SpoonInstall:andUse('AppWindowSwitcher', {
--   hotkeys = {
--     ["Google Chrome"] = { Hyper, "h" },
--     ['Music'] = { Hyper, "m" },
--     ['Microsoft Teams'] = { Hyper, 'c' },
--     ['TablePlus'] = { Hyper, 'd' },
--     ['kitty'] = { Hyper, 't' },
--     ['Obsidian'] = { Hyper, 'o' },
--   }
-- })

-- screenshot current window and copy it to clipbaard
hs.hotkey.bind({ "cmd", "shift" }, "7", function()
  local windowId = hs.window.focusedWindow():id()
  hs.task.new('/usr/sbin/screencapture', nil, { '-l' .. windowId, '-c' }):start()
end)

-- Input source sync for Kanata layer switching
hs.hotkey.bind({}, "f18", function()
  hs.keycodes.currentSourceID("com.apple.keylayout.ABC")
end)

hs.hotkey.bind({}, "f19", function()
  hs.keycodes.currentSourceID("com.apple.keylayout.RussianWin")
end)

local function find_rex_bin()
  local candidates = {
    os.getenv("HOME") .. "/Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex",
    "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex",
  }
  for _, path in ipairs(candidates) do
    if hs.fs.attributes(path, "mode") == "file" then
      return path
    end
  end
  return nil
end

hs.hotkey.bind(Hyper, "z", function()
  local rex_bin = find_rex_bin()
  if not rex_bin then
    hs.alert.show("Rex CLI not found")
    return
  end

  local front = hs.application.frontmostApplication()
  local rex_frontmost = front and front:name() == "Rex"
  local args = { "do", "toggle_zbx_hub" }
  if not rex_frontmost then
    table.insert(args, "mode=focus")
    hs.application.launchOrFocus("Rex")
  end
  hs.task.new(rex_bin, nil, args):start()
end)

-- require('window-management')

spoon.SpoonInstall:andUse('ReloadConfiguration', {
  config = {
    watch_paths = { os.getenv("HOME") .. "/.dotfiles/hammerspoon/.hammerspoon/" },
  },
  start = true
})
