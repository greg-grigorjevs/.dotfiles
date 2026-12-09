-- Rex configuration migrated from tmux, Herdr, zellij, and kitty.

-- Shared helper action for zellij bindings that run an action then return to normal mode.
rex.action{
  name  = "then_normal",
  title = "Run an action and return to normal mode",
  args  = { action = "string", args = "object?" },
  run   = function(ctx, args)
    rex.client.queue(args.action, args.args or {})
    rex.client.queue("client.mode.exit_all")
  end,
}

-- =============================================================================
-- tmux (non-conflicting bindings and repeat mode)
-- =============================================================================
rex.mode("repeat", { exclusive = true })
rex.bind("ctrl+a>ctrl+r", "client.mode.enter", { name = "repeat" })
rex.bind("repeat/enter", "client.mode.exit")
rex.bind("repeat/escape", "client.mode.exit")
rex.bind("repeat/n", "client.tab.next")
rex.bind("repeat/p", "client.tab.previous")

rex.bind("ctrl+a>o", "pane.close_others")
rex.bind("ctrl+a>shift+o", "client.tab.close_others")
rex.bind("ctrl+a>ctrl+a", "pane.send_key", { key = "ctrl+a" })

-- =============================================================================
-- Herdr
-- =============================================================================
rex.mode("resize", { exclusive = true })
rex.bind("resize/enter", "client.mode.exit")
rex.bind("resize/escape", "client.mode.exit")

-- Panes
rex.bind("ctrl+a>left", "pane.focus", { direction = "left" })
rex.bind("ctrl+a>down", "pane.focus", { direction = "down" })
rex.bind("ctrl+a>up", "pane.focus", { direction = "up" })
rex.bind("ctrl+a>right", "pane.focus", { direction = "right" })
rex.bind("ctrl+a>x", "pane.close")
rex.bind("ctrl+a>z", "pane.zoom")
rex.bind("ctrl+a>r", "client.mode.enter", { name = "resize" })
rex.bind("resize/left", "pane.resize", { direction = "left" })
rex.bind("resize/down", "pane.resize", { direction = "down" })
rex.bind("resize/up", "pane.resize", { direction = "up" })
rex.bind("resize/right", "pane.resize", { direction = "right" })
rex.bind("ctrl+a>shift+k", "pane.move", { direction = "up" })
rex.bind("ctrl+a>shift+[", "pane.move", { direction = "up" })
rex.bind("ctrl+a>shift+j", "pane.move", { direction = "down" })
rex.bind("ctrl+a>shift+]", "pane.move", { direction = "down" })
rex.bind("alt+shift+left", "pane.resize", { direction = "left" })
rex.bind("alt+shift+right", "pane.resize", { direction = "right" })
rex.bind("alt+shift+up", "pane.resize", { direction = "up" })
rex.bind("alt+shift+down", "pane.resize", { direction = "down" })
rex.bind("ctrl+a>v", "pane.split", { direction = "right" })
rex.bind("ctrl+a>shift+5", "pane.split", { direction = "right" })
rex.bind("ctrl+a>-", "pane.split", { direction = "down" })
rex.bind("ctrl+a>'", "pane.split", { direction = "down" })

-- Tabs
rex.bind("ctrl+a>c", "client.tab.new")
rex.bind("ctrl+alt+n", "client.tab.new")
rex.bind("ctrl+a>shift+x", "client.tab.close")
rex.bind("ctrl+alt+d", "client.tab.close")
rex.bind("ctrl+a>shift+7", "client.tab.close")
rex.bind("ctrl+alt+backspace", "client.tab.close")
rex.bind("ctrl+a>n", "client.tab.next")
rex.bind("shift+right", "client.tab.next")
rex.bind("ctrl+a>p", "client.tab.previous")
rex.bind("shift+left", "client.tab.previous")
rex.bind("ctrl+a>shift+p", "client.tab.move", { direction = "backward" })
rex.bind("ctrl+a>shift+n", "client.tab.move", { direction = "forward" })
rex.bind("ctrl+a>shift+t", "client.tab.rename")
rex.bind("ctrl+a>,", "client.tab.rename")

-- Workspaces (Sessions)
rex.bind("ctrl+a>w", "session.switch")
rex.bind("ctrl+a>s", "session.switch")
rex.bind("ctrl+a>shift+c", "session.new")
rex.bind("ctrl+a>shift+w", "session.rename")
rex.bind("ctrl+a>shift+d", "session.close")
rex.bind("ctrl+a>shift+9", "session.previous")
rex.bind("shift+up", "session.previous")
rex.bind("ctrl+a>ctrl+n", "session.next")
rex.bind("ctrl+a>shift+0", "session.next")
rex.bind("shift+down", "session.next")

-- Session / Global
rex.bind("ctrl+a>ctrl+s", "client.config.reload")
rex.bind("ctrl+a>shift+r", "client.config.reload")
rex.bind("ctrl+a>shift+s", "client.settings")
rex.bind("ctrl+a>shift+e", "pane.rename")
rex.bind("ctrl+a>g", "session.switch")
rex.bind("ctrl+a>b", "client.sidebar.toggle")
for i = 1, 9 do
  rex.bind("ctrl+a>" .. i, "client.tab.goto", { index = i })
end

-- =============================================================================
-- zellij (clear-defaults=true)
-- =============================================================================
local zellij_modes = { "locked", "pane", "tab", "move", "scroll", "session", "tmux" }
for _, m in ipairs(zellij_modes) do
  rex.mode(m, { exclusive = true })
end

local function bind_modes(modes, key, action, args)
  for _, m in ipairs(modes) do
    local target = (m == "") and key or (m .. "/" .. key)
    if args ~= nil then
      rex.bind(target, action, args)
    else
      rex.bind(target, action)
    end
  end
end

-- shared_except "locked" (top-level + all non-locked modes)
local all_except_locked = { "", "pane", "tab", "resize", "move", "scroll", "session", "tmux" }
bind_modes(all_except_locked, "ctrl+g", "client.mode.enter", { name = "locked" })
bind_modes(all_except_locked, "alt+i", "client.tab.move", { direction = "backward" })
bind_modes(all_except_locked, "alt+n", "pane.split.auto")
bind_modes(all_except_locked, "alt+o", "client.tab.move", { direction = "forward" })

-- shared_except "locked" "move"
bind_modes({ "", "pane", "tab", "resize", "scroll", "session", "tmux" }, "ctrl+h", "client.mode.enter", { name = "move" })

-- shared_except "locked" "session"
bind_modes({ "", "pane", "tab", "resize", "move", "scroll", "tmux" }, "ctrl+o", "client.mode.enter", { name = "session" })

-- shared_except "locked" "scroll" (alt+left/alt+right skipped at top-level; kitty won)
local shared_nav_modes = { "pane", "tab", "resize", "move", "session", "tmux" }
bind_modes(shared_nav_modes, "alt+left", "pane.focus", { direction = "left" })
bind_modes(shared_nav_modes, "alt+right", "pane.focus", { direction = "right" })
local shared_nav_all = { "", "pane", "tab", "resize", "move", "session", "tmux" }
bind_modes(shared_nav_all, "alt+down", "pane.focus", { direction = "down" })
bind_modes(shared_nav_all, "alt+up", "pane.focus", { direction = "up" })
bind_modes(shared_nav_all, "alt+h", "pane.focus", { direction = "left" })
bind_modes(shared_nav_all, "alt+j", "pane.focus", { direction = "down" })
bind_modes(shared_nav_all, "alt+k", "pane.focus", { direction = "up" })
bind_modes(shared_nav_all, "alt+l", "pane.focus", { direction = "right" })

-- shared_except "locked" "scroll" "search" "tmux"
bind_modes({ "", "pane", "tab", "resize", "move", "session" }, "ctrl+b", "client.mode.enter", { name = "tmux" })

-- shared_except "locked" "scroll" "search"
bind_modes({ "", "pane", "tab", "resize", "move", "session", "tmux" }, "ctrl+s", "client.mode.enter", { name = "scroll" })

-- shared_except "locked" "tab"
bind_modes({ "", "pane", "resize", "move", "scroll", "session", "tmux" }, "ctrl+t", "client.mode.enter", { name = "tab" })

-- shared_except "locked" "pane"
bind_modes({ "", "tab", "resize", "move", "scroll", "session", "tmux" }, "ctrl+p", "client.mode.enter", { name = "pane" })

-- shared_except "locked" "resize"
bind_modes({ "", "pane", "tab", "move", "scroll", "session", "tmux" }, "ctrl+n", "client.mode.enter", { name = "resize" })

-- shared_except "normal" "locked" "entersearch" (resize excluded; Herdr won resize/enter)
bind_modes({ "pane", "tab", "move", "scroll", "session", "tmux" }, "enter", "client.mode.exit_all")

-- shared_except "normal" "locked" "entersearch" "renametab" "renamepane" (resize excluded; Herdr won resize/escape)
bind_modes({ "pane", "tab", "move", "scroll", "session", "tmux" }, "esc", "client.mode.exit_all")

-- locked mode
rex.bind("locked/ctrl+g", "client.mode.exit_all")

-- pane mode
rex.bind("pane/left", "pane.focus", { direction = "left" })
rex.bind("pane/down", "pane.focus", { direction = "down" })
rex.bind("pane/up", "pane.focus", { direction = "up" })
rex.bind("pane/right", "pane.focus", { direction = "right" })
rex.bind("pane/c", "then_normal", { action = "pane.rename" })
rex.bind("pane/d", "then_normal", { action = "pane.split", args = { direction = "down" } })
rex.bind("pane/f", "then_normal", { action = "pane.zoom" })
rex.bind("pane/h", "pane.focus", { direction = "left" })
rex.bind("pane/j", "pane.focus", { direction = "down" })
rex.bind("pane/k", "pane.focus", { direction = "up" })
rex.bind("pane/l", "pane.focus", { direction = "right" })
rex.bind("pane/n", "then_normal", { action = "pane.split", args = { direction = "auto" } })
rex.bind("pane/p", "pane.focus_next")
rex.bind("pane/ctrl+p", "client.mode.exit_all")
rex.bind("pane/r", "then_normal", { action = "pane.split", args = { direction = "right" } })
rex.bind("pane/x", "then_normal", { action = "pane.close" })

-- tab mode
rex.bind("tab/left", "client.tab.previous")
rex.bind("tab/down", "client.tab.next")
rex.bind("tab/up", "client.tab.previous")
rex.bind("tab/right", "client.tab.next")
for i = 1, 9 do
  rex.bind("tab/" .. i, "then_normal", { action = "client.tab.goto", args = { index = i } })
end
rex.bind("tab/b", "then_normal", { action = "pane.move_to_new_tab" })
rex.bind("tab/h", "client.tab.previous")
rex.bind("tab/j", "client.tab.next")
rex.bind("tab/k", "client.tab.previous")
rex.bind("tab/l", "client.tab.next")
rex.bind("tab/n", "then_normal", { action = "client.tab.new" })
rex.bind("tab/r", "then_normal", { action = "client.tab.rename" })
rex.bind("tab/ctrl+t", "client.mode.exit_all")
rex.bind("tab/x", "then_normal", { action = "client.tab.close" })

-- resize mode (non-conflicting with Herdr)
rex.bind("resize/h", "pane.resize", { direction = "left" })
rex.bind("resize/j", "pane.resize", { direction = "down" })
rex.bind("resize/k", "pane.resize", { direction = "up" })
rex.bind("resize/l", "pane.resize", { direction = "right" })
rex.bind("resize/ctrl+n", "client.mode.exit_all")

-- move mode
rex.bind("move/left", "pane.move", { direction = "left" })
rex.bind("move/down", "pane.move", { direction = "down" })
rex.bind("move/up", "pane.move", { direction = "up" })
rex.bind("move/right", "pane.move", { direction = "right" })
rex.bind("move/h", "pane.move", { direction = "left" })
rex.bind("move/ctrl+h", "client.mode.exit_all")
rex.bind("move/j", "pane.move", { direction = "down" })
rex.bind("move/k", "pane.move", { direction = "up" })
rex.bind("move/l", "pane.move", { direction = "right" })

-- scroll mode
rex.bind("scroll/alt+left", "then_normal", { action = "pane.focus", args = { direction = "left" } })
rex.bind("scroll/alt+down", "then_normal", { action = "pane.focus", args = { direction = "down" } })
rex.bind("scroll/alt+up", "then_normal", { action = "pane.focus", args = { direction = "up" } })
rex.bind("scroll/alt+right", "then_normal", { action = "pane.focus", args = { direction = "right" } })
rex.bind("scroll/alt+h", "then_normal", { action = "pane.focus", args = { direction = "left" } })
rex.bind("scroll/alt+j", "then_normal", { action = "pane.focus", args = { direction = "down" } })
rex.bind("scroll/alt+k", "then_normal", { action = "pane.focus", args = { direction = "up" } })
rex.bind("scroll/alt+l", "then_normal", { action = "pane.focus", args = { direction = "right" } })
rex.bind("scroll/pagedown", "client.scroll.page_down")
rex.bind("scroll/pageup", "client.scroll.page_up")
rex.bind("scroll/left", "client.scroll.page_up")
rex.bind("scroll/down", "client.scroll.lines", { count = 1 })
rex.bind("scroll/up", "client.scroll.lines", { count = -1 })
rex.bind("scroll/right", "client.scroll.page_down")
rex.bind("scroll/ctrl+b", "client.scroll.page_up")
rex.bind("scroll/ctrl+c", "then_normal", { action = "client.scroll.bottom" })
rex.bind("scroll/d", "client.scroll.pages", { count = 0.5 })
rex.bind("scroll/ctrl+f", "client.scroll.page_down")
rex.bind("scroll/h", "client.scroll.page_up")
rex.bind("scroll/j", "client.scroll.lines", { count = 1 })
rex.bind("scroll/k", "client.scroll.lines", { count = -1 })
rex.bind("scroll/l", "client.scroll.page_down")
rex.bind("scroll/ctrl+s", "client.mode.exit_all")
rex.bind("scroll/u", "client.scroll.pages", { count = -0.5 })

-- session mode
rex.bind("session/ctrl+o", "client.mode.exit_all")

-- tmux mode
rex.bind("tmux/left", "then_normal", { action = "pane.focus", args = { direction = "left" } })
rex.bind("tmux/down", "then_normal", { action = "pane.focus", args = { direction = "down" } })
rex.bind("tmux/up", "then_normal", { action = "pane.focus", args = { direction = "up" } })
rex.bind("tmux/right", "then_normal", { action = "pane.focus", args = { direction = "right" } })
rex.bind("tmux/shift+'", "then_normal", { action = "pane.split", args = { direction = "down" } })
rex.bind("tmux/shift+5", "then_normal", { action = "pane.split", args = { direction = "right" } })
rex.bind("tmux/,", "then_normal", { action = "client.tab.rename" })
rex.bind("tmux/[", "client.mode.enter", { name = "scroll" })
rex.bind("tmux/ctrl+b", "then_normal", { action = "pane.send_key", args = { key = "ctrl+b" } })
rex.bind("tmux/c", "then_normal", { action = "client.tab.new" })
rex.bind("tmux/h", "then_normal", { action = "pane.focus", args = { direction = "left" } })
rex.bind("tmux/j", "then_normal", { action = "pane.focus", args = { direction = "down" } })
rex.bind("tmux/k", "then_normal", { action = "pane.focus", args = { direction = "up" } })
rex.bind("tmux/l", "then_normal", { action = "pane.focus", args = { direction = "right" } })
rex.bind("tmux/n", "then_normal", { action = "client.tab.next" })
rex.bind("tmux/o", "pane.focus_next")
rex.bind("tmux/p", "then_normal", { action = "client.tab.previous" })
rex.bind("tmux/x", "then_normal", { action = "pane.close" })
rex.bind("tmux/z", "then_normal", { action = "pane.zoom" })

-- =============================================================================
-- kitty
-- =============================================================================
rex.bind("alt+c", "pane.send_key", { key = "alt+c" })
rex.bind("alt+left", "pane.send_key", { key = "alt+left" })
rex.bind("alt+right", "pane.send_key", { key = "alt+right" })
rex.bind("cmd+left", "pane.send_key", { key = "home" })
rex.bind("cmd+right", "pane.send_key", { key = "end" })
