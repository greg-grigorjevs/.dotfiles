-- Right half
hs.hotkey.bind({ "cmd", "ctrl" }, "l", function()
  local win = hs.window.focusedWindow()
  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()

  f.x = max.w / 2
  f.y = max.y
  f.w = max.w / 2
  f.h = max.h
  win:setFrame(f, 0)
end)

-- Left half
hs.hotkey.bind({ "cmd", "ctrl" }, "h", function()
  local win = hs.window.focusedWindow()
  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()


  f.x = max.x
  f.y = max.y
  f.w = max.w / 2
  f.h = max.h
  win:setFrame(f, 0)
end)

-- Maximize
local previousFrames = {}

hs.hotkey.bind({ "cmd", "ctrl" }, "k", function()
  local win = hs.window.focusedWindow()
  if not win then return end

  local windowId = win:id()
  if not previousFrames[windowId] then
    previousFrames[windowId] = win:frame()
  end

  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()

  f.x = max.x
  f.y = max.y
  f.w = max.w
  f.h = max.h
  win:setFrame(f, 0)
end)

-- Restore the window's size and position from before maximizing
hs.hotkey.bind({ "cmd", "ctrl" }, "delete", function()
  local win = hs.window.focusedWindow()
  if not win then return end

  local windowId = win:id()
  local previousFrame = previousFrames[windowId]
  if not previousFrame then
    hs.alert.show("No previous window size to restore")
    return
  end

  win:setFrame(previousFrame, 0)
  previousFrames[windowId] = nil
end)

-- Center 75%
hs.hotkey.bind({ "cmd", "ctrl" }, "return", function()
  local win = hs.window.focusedWindow()
  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()

  f.w = max.w * 0.80
  f.h = max.h * 0.80
  f.x = (max.w - f.w) / 2
  f.y = (max.h - f.h) / 2
  win:setFrame(f, 0)
end)


-- Center
hs.hotkey.bind({ "cmd", "ctrl" }, "j", function()
  local win = hs.window.focusedWindow()
  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()

  f.x = (max.w - f.w) / 2
  f.y = (max.h - f.h) / 2
  -- f.w = max.w
  -- f.h = max.h
  win:setFrame(f, 0)
end)

-- Bottom left
hs.hotkey.bind({ "cmd", "ctrl" }, "/", function()
  local win = hs.window.focusedWindow()
  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()

  f.x = 0
  f.y = max.y + (max.h / 2) + 1
  f.w = max.w / 2
  f.h = max.h / 2
  win:setFrame(f, 0)
end)

-- Left 2/3 or 3/4
hs.hotkey.bind({ "cmd", "ctrl" }, "b", function()
  local win = hs.window.focusedWindow()
  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()

  if math.abs(f.w - max.w * 0.66) < 2 then
    f.w = max.w * 0.75
  else
    f.w = max.w * 0.66
  end

  f.x = 0
  f.y = max.y
  f.h = max.h
  win:setFrame(f, 0)
end)

hs.hotkey.bind({ "cmd", "ctrl" }, "right", function()
  local win = hs.window.focusedWindow()
  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()

  f.x = f.x + 20
  win:setFrame(f, 0)
end)

hs.hotkey.bind({ "cmd", "ctrl" }, "left", function()
  local win = hs.window.focusedWindow()
  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()

  f.x = f.x - 20
  win:setFrame(f, 0)
end)

hs.hotkey.bind({ "cmd", "ctrl" }, "up", function()
  local win = hs.window.focusedWindow()
  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()

  f.w = f.w + 20
  f.x = f.x - 10
  win:setFrame(f, 0)
end)

hs.hotkey.bind({ "cmd", "ctrl" }, "down", function()
  local win = hs.window.focusedWindow()
  local f = win:frame()
  local screen = win:screen()
  local max = screen:frame()

  f.w = f.w - 20
  f.x = f.x + 10
  win:setFrame(f, 0)
end)


hs.hotkey.bind({ "cmd", "ctrl" }, "d", function()
  local laptopScreen = "Built-in Retina Display"
  local windowLayout = {
    { 'Google Chrome', nil, laptopScreen, hs.layout.right50, nil, nil },
    { 'kitty',         nil, laptopScreen, hs.layout.left50,  nil, nil },
  }

  for _, layout in ipairs(windowLayout) do
    local app = hs.application.get(layout[1])
    if app then app:unhide() end
  end

  hs.layout.apply(windowLayout)
end)

hs.hotkey.bind({ "cmd", "ctrl" }, "a", function()
  local focused = hs.application.frontmostApplication()
  if not focused then return end
  local focusedPid = focused:pid()

  for _, app in ipairs(hs.application.runningApplications()) do
    if app:pid() ~= focusedPid and app:kind() == 1 and not app:isHidden() then
      app:hide()
    end
  end
end)
