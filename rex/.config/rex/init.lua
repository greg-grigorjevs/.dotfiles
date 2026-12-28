-- Rex configuration migrated from tmux, Herdr, zellij, and kitty.

-- Shared helper action for zellij bindings that run an action then return to normal mode.
rex.action {
  name  = "then_normal",
  title = "Run an action and return to normal mode",
  args  = { action = "string", args = "object?" },
  run   = function(ctx, args)
    rex.client.queue(args.action, args.args or {})
    rex.client.queue("client.mode.exit_all")
  end,
}

-- =============================================================================
-- tmux (non-conflicting bindings)
-- =============================================================================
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
rex.bind("ctrl+a>[", "pane.copy_mode.enter")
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
rex.bind("ctrl+a>w", "session_picker")
rex.bind("ctrl+a>s", "session_picker")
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
rex.bind("ctrl+a>g", "session_picker")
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
-- bind_modes({ "", "pane", "tab", "resize", "move", "scroll", "tmux" }, "ctrl+o", "client.mode.enter", { name = "session" })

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

-- =============================================================================
-- Custom commands (migrated from Herdr)
-- =============================================================================
local git_info = require("git_info")
local VIM_NAMES = { nvim = true, vim = true, view = true, nvimdiff = true, vimdiff = true }
local STATUS_PRIORITY = { blocked = 5, error = 4, working = 3, done = 2, idle = 1 }
local session_mru = require("session_mru")

local function basename(p)
  if type(p) ~= "string" or p == "" then return nil end
  p = p:gsub("/+$", "")
  if p == "" then return "/" end
  return p:match("([^/]+)$")
end

local function proc_matches_any(proc_entry, names)
  if type(proc_entry) ~= "table" then return false end
  for _, field in ipairs({ "name", "argv0", "invoked_path", "script" }) do
    local val = proc_entry[field]
    if type(val) == "string" and val ~= "" then
      local b = basename(val)
      if field == "argv0" and b then
        b = b:gsub("^%-", "")
      end
      if b and names[b] then
        return true
      end
    end
  end
  return false
end

local function terminal_call(block_id, method, extra)
  local call_args = { block_id = block_id }
  if extra then
    for k, v in pairs(extra) do
      call_args[k] = v
    end
  end
  return rex.block.call("com.superlogical.terminal", method, call_args)
end

local function is_vim_block(block_id)
  local proc = terminal_call(block_id, "process")
  return proc ~= nil and proc.foreground ~= nil and proc_matches_any(proc.foreground, VIM_NAMES)
end

local function url_decode(str)
  return (str:gsub("%%(%x%x)", function(hex)
    return string.char(tonumber(hex, 16))
  end))
end

local function block_cwd(block_id)
  local home = os.getenv("HOME")
  if not block_id then return home end
  local proc = terminal_call(block_id, "process")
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
  local pwd_res = terminal_call(block_id, "pwd")
  if pwd_res and type(pwd_res.pwd) == "string" and pwd_res.pwd ~= "" then
    local p = pwd_res.pwd
    if p:sub(1, 7) == "file://" then
      p = url_decode(p:gsub("^file://[^/]*", ""))
    end
    if p ~= "" then return p end
  end
  return (proc and proc.home) or home
end

rex.action {
  name  = "focus_app",
  title = "Focus or Open App",
  args  = { app = "string" },
  run   = function(ctx, args)
    local targets = { [args.app] = true }
    if args.app == "nvim" then targets.nvimdiff = true end

    local view = rex.session.view {}
    if not view then return end

    local ordered_windows = {}
    for _, w in ipairs(view.windows or {}) do
      if w.window_id == view.active_window_id then
        table.insert(ordered_windows, 1, w)
      else
        table.insert(ordered_windows, w)
      end
    end

    for _, w in ipairs(ordered_windows) do
      for _, layer in ipairs(w.layers or {}) do
        for _, blk in ipairs(layer.blocks or {}) do
          if blk.creator_name == "com.superlogical.terminal" then
            local proc = terminal_call(blk.block_id, "process")
            if proc then
              local matched = proc.foreground ~= nil and proc_matches_any(proc.foreground, targets)
              if not matched then
                for _, a in ipairs(proc.ancestors or {}) do
                  if proc_matches_any(a, targets) then
                    matched = true
                    break
                  end
                end
              end
              if matched then
                local _, ferr = rex.session.focus_block { block_id = blk.block_id }
                if ferr ~= nil then error(ferr, 0) end
                return
              end
            end
          end
        end
      end
    end

    local cwd = block_cwd(ctx.block_id)
    local _, werr = rex.session.new_window {
      focus = true,
      layout = rex.layout.block {
        flavor = "com.superlogical.terminal.shell",
        options = {
          cwd = cwd,
          env = { REX_START_APP = args.app },
        },
      },
    }
    if werr ~= nil then error(werr, 0) end
  end,
}

rex.bind("ctrl+alt+v", "focus_app", { app = "nvim" })
rex.bind("ctrl+alt+o", "focus_app", { app = "opencode" })

rex.action {
  name  = "toggle_lazygit",
  title = "Toggle Lazygit",
  run   = function(ctx, args)
    local view = rex.session.view {}
    if not view or not view.active_window_id then return end

    local win
    for _, w in ipairs(view.windows or {}) do
      if w.window_id == view.active_window_id then
        win = w
        break
      end
    end
    if not win then return end

    local lazygit_layer
    for _, layer in ipairs(win.layers or {}) do
      if layer.kind == "floating" then
        for _, blk in ipairs(layer.blocks or {}) do
          if blk.label == "lazygit" then
            lazygit_layer = layer
            break
          end
        end
        if lazygit_layer then break end
      end
    end

    if lazygit_layer then
      if lazygit_layer.state == "minimized" then
        local _, serr = rex.session.set_layer_state {
          layer_id = lazygit_layer.layer_id,
          state = "normal",
          focus = true,
        }
        if serr ~= nil then error(serr, 0) end
      else
        local focused_in_lazygit = false
        for _, blk in ipairs(lazygit_layer.blocks or {}) do
          if blk.block_id == win.focused_block_id then
            focused_in_lazygit = true
            break
          end
        end
        if focused_in_lazygit then
          local _, serr = rex.session.set_layer_state {
            layer_id = lazygit_layer.layer_id,
            state = "minimized",
          }
          if serr ~= nil then error(serr, 0) end
        else
          local _, serr = rex.session.set_layer_state {
            layer_id = lazygit_layer.layer_id,
            state = "normal",
            focus = true,
          }
          if serr ~= nil then error(serr, 0) end
        end
      end
      return
    end

    local cwd = block_cwd(ctx.block_id)
    local _, lerr = rex.session.new_layer {
      window_id = win.window_id,
      bounds = { 0.1, 0.1, 0.8, 0.8 },
      focus = true,
      layout = rex.layout.block {
        flavor = "com.superlogical.terminal.shell",
        label = "lazygit",
        options = {
          cwd = cwd,
          command = {
            "/bin/sh",
            "-c",
            'export PATH="$HOME/.nix-profile/bin:/opt/homebrew/bin:/usr/local/bin:$HOME/.dotfiles/bin:$HOME/.local/bin:$PATH" XDG_CONFIG_HOME="$HOME/.config"; exec lazygit',
          },
        },
      },
    }
    if lerr ~= nil then error(lerr, 0) end
  end,
}

rex.bind("ctrl+alt+l", "toggle_lazygit")

rex.action {
  name  = "navigate",
  title = "Navigate Pane (Neovim/Rex)",
  args  = { direction = "string" },
  run   = function(ctx, args)
    if ctx.block_id and is_vim_block(ctx.block_id) then
      rex.client.queue("pane.send_key", { key = "ctrl+" .. args.direction })
    else
      rex.client.queue("pane.focus", { direction = args.direction })
    end
  end,
}

rex.bind("ctrl+left", "navigate", { direction = "left" })
rex.bind("ctrl+down", "navigate", { direction = "down" })
rex.bind("ctrl+up", "navigate", { direction = "up" })
rex.bind("ctrl+right", "navigate", { direction = "right" })

rex.action {
  name  = "toggle_scratch",
  title = "Toggle Scratch Terminal",
  run   = function(ctx, args)
    local view = rex.session.view {}
    if not view or not view.active_window_id then return end

    local win
    for _, w in ipairs(view.windows or {}) do
      if w.window_id == view.active_window_id then
        win = w
        break
      end
    end
    if not win then return end

    local scratch_layer
    for _, layer in ipairs(win.layers or {}) do
      if layer.kind == "floating" then
        for _, blk in ipairs(layer.blocks or {}) do
          if blk.label == "scratch" then
            scratch_layer = layer
            break
          end
        end
        if scratch_layer then break end
      end
    end

    if scratch_layer then
      if scratch_layer.state == "minimized" then
        local _, serr = rex.session.set_layer_state {
          layer_id = scratch_layer.layer_id,
          state = "normal",
          focus = true,
        }
        if serr ~= nil then error(serr, 0) end
      else
        local focused_in_scratch = false
        for _, blk in ipairs(scratch_layer.blocks or {}) do
          if blk.block_id == win.focused_block_id then
            focused_in_scratch = true
            break
          end
        end
        if focused_in_scratch then
          local _, serr = rex.session.set_layer_state {
            layer_id = scratch_layer.layer_id,
            state = "minimized",
          }
          if serr ~= nil then error(serr, 0) end
        else
          local _, serr = rex.session.set_layer_state {
            layer_id = scratch_layer.layer_id,
            state = "normal",
            focus = true,
          }
          if serr ~= nil then error(serr, 0) end
        end
      end
      return
    end

    local cwd = block_cwd(ctx.block_id)
    local _, lerr = rex.session.new_layer {
      window_id = win.window_id,
      bounds = { 0.1, 0.1, 0.8, 0.8 },
      focus = true,
      layout = rex.layout.block {
        flavor = "com.superlogical.terminal.shell",
        label = "scratch",
        options = { cwd = cwd },
      },
    }
    if lerr ~= nil then error(lerr, 0) end
  end,
}

rex.bind("ctrl+\\", "toggle_scratch")

local function switch_to_last_session(current_session_id)
  local listed = rex.call("session.list")
  local alive = nil
  if listed and listed.sessions then
    alive = {}
    for _, s in ipairs(listed.sessions) do
      alive[s.session_id] = true
    end
  end

  local target_id = session_mru.previous(current_session_id, alive)
  if target_id then
    if current_session_id and (alive == nil or alive[current_session_id]) then
      session_mru.touch(current_session_id, alive)
    end
    session_mru.touch(target_id, alive)
    rex.client.queue("session.select", { session_id = target_id })
    return
  end

  local res = rex.call("focus_history.reverse", { not_session_id = current_session_id })
  if res and res.reversed and res.session_id then
    if current_session_id and (alive == nil or alive[current_session_id]) then
      session_mru.touch(current_session_id, alive)
    end
    session_mru.touch(res.session_id, alive)
    rex.client.queue("session.select", {
      session_id = res.session_id,
      window_id = res.window_id,
    })
  end
end

rex.action {
  name  = "toggle_zbx_hub",
  title = "Toggle zbx-hub",
  args  = { mode = "string?" },
  run   = function(ctx, args)
    local listed = rex.call("session.list")
    local hub_id = nil
    for _, s in ipairs((listed and listed.sessions) or {}) do
      if git_info.strip_label_suffix(s.label or "") == "zbx-hub" then
        hub_id = s.session_id
        break
      end
    end

    local mode = (args and args.mode) or "toggle"
    if hub_id and mode ~= "focus" and ctx.session_id == hub_id then
      switch_to_last_session(ctx.session_id)
      return
    end

    if not hub_id then
      local created, cerr = rex.call("session.create", {
        label = "zbx-hub",
        initial_windows = {
          {
            layout = rex.layout.block {
              flavor = "com.superlogical.terminal.shell",
              label = "zbx-hub",
              options = {
                cwd = os.getenv("HOME"),
                env = { REX_START_APP = "zbx-hub" },
              },
            },
          },
        },
      })
      if cerr ~= nil then error(cerr, 0) end
      hub_id = created.session_id
    end

    if ctx.session_id then
      session_mru.touch(ctx.session_id)
    end
    session_mru.touch(hub_id)
    rex.client.queue("session.select", { session_id = hub_id })
  end,
}

rex.action {
  name  = "last_session",
  title = "Switch to Last Session",
  run   = function(ctx, args)
    switch_to_last_session(ctx.session_id)
  end,
}

rex.bind("ctrl+a>ctrl+l", "last_session")

rex.action {
  name  = "restart_nvim",
  title = "Restart Neovim",
  run   = function(ctx, args)
    if not ctx.block_id then return end
    local proc = terminal_call(ctx.block_id, "process")
    if not proc then return end

    local pids = {}
    local seen = {}
    local function collect_if_nvim(entry)
      if type(entry) ~= "table" or not entry.pid or seen[entry.pid] then return end
      for _, field in ipairs({ "name", "argv0", "invoked_path" }) do
        local val = entry[field]
        local bname = basename(val)
        if bname and bname:find("nvim", 1, true) then
          seen[entry.pid] = true
          table.insert(pids, entry.pid)
          return
        end
      end
    end

    collect_if_nvim(proc.foreground)
    for _, a in ipairs(proc.ancestors or {}) do
      collect_if_nvim(a)
    end

    if #pids > 0 then
      for _, pid in ipairs(pids) do
        rex.exec({ "kill", "-9", tostring(pid) })
      end
      terminal_call(ctx.block_id, "write", { data = "nvim\r" })
    end
  end,
}

rex.bind("ctrl+a>ctrl+r", "restart_nvim")

rex.action {
  name  = "sessionizer",
  title = "Sessionizer…",
  run   = function(ctx, args)
    local view = rex.session.view {}
    if not view or not view.active_window_id then return end

    local win
    for _, w in ipairs(view.windows or {}) do
      if w.window_id == view.active_window_id then
        win = w
        break
      end
    end
    if not win then return end

    for _, layer in ipairs(win.layers or {}) do
      if layer.kind == "floating" then
        for _, blk in ipairs(layer.blocks or {}) do
          if blk.label == "sessionizer" then
            local _, serr = rex.session.set_layer_state {
              layer_id = layer.layer_id,
              state = "normal",
              focus = true,
            }
            if serr ~= nil then error(serr, 0) end
            return
          end
        end
      end
    end

    local home = os.getenv("HOME")
    local env = {}
    if ctx.session_id then
      env.REX_PREV_SESSION_ID = ctx.session_id
    end
    local _, lerr = rex.session.new_layer {
      window_id = win.window_id,
      bounds = { 0.1, 0.1, 0.8, 0.8 },
      focus = true,
      layout = rex.layout.block {
        flavor = "com.superlogical.terminal.shell",
        label = "sessionizer",
        options = {
          command = { home .. "/.dotfiles/bin/rex-sessionizer" },
          env = env,
        },
      },
    }
    if lerr ~= nil then error(lerr, 0) end
  end,
}

rex.bind("ctrl+a>f", "sessionizer")

rex.action {
  name  = "session_picker",
  title = "Switch Session…",
  run   = function(ctx, args)
    local view = rex.session.view {}
    if not view or not view.active_window_id then return end

    local win
    for _, w in ipairs(view.windows or {}) do
      if w.window_id == view.active_window_id then
        win = w
        break
      end
    end
    if not win then return end

    for _, layer in ipairs(win.layers or {}) do
      if layer.kind == "floating" then
        for _, blk in ipairs(layer.blocks or {}) do
          if blk.label == "session_picker" then
            local _, serr = rex.session.set_layer_state {
              layer_id = layer.layer_id,
              state = "normal",
              focus = true,
            }
            if serr ~= nil then error(serr, 0) end
            return
          end
        end
      end
    end

    local listed = rex.call("session.list")
    if not listed or not listed.sessions then return end

    local alive = {}
    for _, s in ipairs(listed.sessions) do
      alive[s.session_id] = true
    end
    local order
    if ctx.session_id and alive[ctx.session_id] then
      order = session_mru.touch(ctx.session_id, alive)
    else
      order = session_mru.read()
    end
    listed.sessions = session_mru.sort_sessions(listed.sessions, order)

    local function parse_rfc3339_utc(str)
      if type(str) ~= "string" then return nil end
      local y, mo, d, h, mi, s, rest = str:match("^(%d%d%d%d)%-(%d%d)%-(%d%d)[T ](%d%d):(%d%d):(%d%d)(.*)$")
      if not y then return nil end
      y, mo, d, h, mi, s = tonumber(y), tonumber(mo), tonumber(d), tonumber(h), tonumber(mi), tonumber(s)
      local tz = rest:match("([Zz%+%-][%d:]*)$") or "Z"
      local offset = 0
      if tz ~= "Z" and tz ~= "z" and tz ~= "" then
        local sign, th, tm = tz:match("^([%+%-])(%d%d):?(%d%d)$")
        if sign then
          offset = (tonumber(th) * 3600 + tonumber(tm) * 60) * ((sign == "+") and 1 or -1)
        end
      end
      local yy = y - (mo <= 2 and 1 or 0)
      local era = math.floor(yy / 400)
      local yoe = yy - era * 400
      local doy = math.floor((153 * (mo + (mo > 2 and -3 or 9)) + 2) / 5) + d - 1
      local doe = yoe * 365 + math.floor(yoe / 4) - math.floor(yoe / 100) + doy
      local days = era * 146097 + doe - 719468
      return days * 86400 + h * 3600 + mi * 60 + s - offset
    end

    local function read_seen_receipts()
      local seen = {}
      local res = rex.exec(
        { "/bin/sh", "-c", "defaults export com.superlogical.rex - | plutil -extract 'Workspace\\.programActivitySeen.receipts' xml1 -o - -" },
        { timeout = 1, stderr = false }
      )
      if not res or not res.ok or type(res.stdout) ~= "string" then
        return seen
      end
      for dict in res.stdout:gmatch("<dict>(.-)</dict>") do
        local blk = dict:match("<key>block</key>%s*<string>(.-)</string>")
        local dt = dict:match("<key>date</key>%s*<date>(.-)</date>")
        local rec = dict:match("<key>record</key>%s*<string>(.-)</string>") or ""
        if blk and dt then
          local ep = parse_rfc3339_utc(dt)
          if ep then
            local k = blk .. "\0" .. rec
            if not seen[k] or ep > seen[k] then
              seen[k] = ep
            end
          end
        end
      end
      return seen
    end

    local seen_receipts = read_seen_receipts()
    local host_id = git_info.local_host_id()
    local entries = {}
    local cwds = {}

    for _, s in ipairs(listed.sessions) do
      local prefix = (s.session_id == ctx.session_id) and "* " or "  "
      local label = (s.label ~= nil and s.label ~= "") and s.label or "(unnamed)"

      local tabs_str = ""
      local panes_str = ""
      local status_str = ""
      local cwd = nil
      local v = rex.session.view { session_id = s.session_id }
      if v then
        local tabs = #(v.windows or {})
        local panes = 0
        local best_status = nil
        local best_prio = 0
        for _, w in ipairs(v.windows or {}) do
          for _, layer in ipairs(w.layers or {}) do
            for _, blk in ipairs(layer.blocks or {}) do
              panes = panes + 1
              if blk.creator_name == "com.superlogical.terminal" then
                local st = rex.block.call("com.superlogical.terminal", "program_status", {
                  session_id = s.session_id,
                  block_id = blk.block_id,
                })
                if st and st.records then
                  for _, r in ipairs(st.records) do
                    local state = r.state
                    local prio = STATUS_PRIORITY[state] or 0
                    if state == "done" then
                      local updated_ep = parse_rfc3339_utc(r.updated_at)
                      local seen_ep = seen_receipts[blk.block_id .. "\0" .. (r.id or "")]
                      if updated_ep and (not seen_ep or updated_ep > seen_ep) then
                        state = "done ●"
                        prio = 2.5
                      end
                    end
                    if prio > best_prio then
                      best_prio = prio
                      best_status = state
                    end
                  end
                end
              end
            end
          end
        end
        tabs_str = string.format("%d %s", tabs, (tabs == 1) and "tab" or "tabs")
        panes_str = string.format("%d %s", panes, (panes == 1) and "pane" or "panes")
        status_str = best_status or ""

        local primary = git_info.session_primary_block(v)
        if primary and (not host_id or primary.host_id == host_id) then
          cwd = git_info.block_cwd(s.session_id, primary.block_id)
          if cwd then
            table.insert(cwds, cwd)
          end
        end
      end

      table.insert(entries, {
        id = s.session_id,
        title = (prefix .. git_info.strip_label_suffix(label)):gsub("[\t\r\n]+", " "),
        tabs = tabs_str,
        panes = panes_str,
        status = status_str,
        cwd = cwd,
      })
    end

    for i, e in ipairs(entries) do
      e.orig_idx = i
      if e.id == ctx.session_id then
        e.bucket = 3
      elseif e.status == "done ●" or e.status == "blocked" then
        e.bucket = 1
      else
        e.bucket = 2
      end
    end
    table.sort(entries, function(a, b)
      if a.bucket ~= b.bucket then
        return a.bucket < b.bucket
      end
      return a.orig_idx < b.orig_idx
    end)

    local git_by_cwd = git_info.read_cache()
    if not git_by_cwd then
      git_by_cwd = git_info.fetch_many(cwds, 0.25)
    end

    local function utf8_width(str)
      if utf8 and utf8.len then
        return utf8.len(str) or #str
      end
      local _, count = str:gsub("[^\128-\191]", "")
      return count
    end

    local function pad_right(str, width)
      local w = utf8_width(str)
      if w >= width then return str end
      return str .. string.rep(" ", width - w)
    end

    local h_title, h_git, h_tabs, h_panes, h_status = "  SESSION", "GIT", "TABS", "PANES", "STATUS"
    local has_git, has_tabs, has_panes, has_status = false, false, false, false
    local w_title, w_git, w_tabs, w_panes = utf8_width(h_title), 0, 0, 0
    for _, e in ipairs(entries) do
      local subtitle = e.cwd and git_info.format_picker_subtitle(git_by_cwd[e.cwd]) or ""
      e.git = (subtitle or ""):gsub("[\t\r\n]+", " ")
      if e.git ~= "" then has_git = true end
      if e.tabs ~= "" then has_tabs = true end
      if e.panes ~= "" then has_panes = true end
      if e.status ~= "" then has_status = true end
      w_title = math.max(w_title, utf8_width(e.title))
      w_git = math.max(w_git, utf8_width(e.git))
      w_tabs = math.max(w_tabs, utf8_width(e.tabs))
      w_panes = math.max(w_panes, utf8_width(e.panes))
    end
    if has_git then w_git = math.max(w_git, utf8_width(h_git)) end
    if has_tabs then w_tabs = math.max(w_tabs, utf8_width(h_tabs)) end
    if has_panes then w_panes = math.max(w_panes, utf8_width(h_panes)) end

    local STATUS_COLORS = {
      blocked  = "\27[33m",
      error    = "\27[31m",
      working  = "\27[36m",
      ["done ●"] = "\27[1;32m",
      done     = "\27[32m",
      idle     = "\27[90m",
    }

    local function format_row(title, git, tabs, panes, status, colorize)
      local git_cell = pad_right(git, w_git)
      if colorize then
        git_cell = git_cell:gsub("(↑%d+)", "\27[32m%1\27[0m")
        git_cell = git_cell:gsub("(%*)", "\27[33m%1\27[0m")
      end
      local cols = { pad_right(title, w_title) }
      if has_git then
        table.insert(cols, git_cell)
      end
      if has_tabs then
        table.insert(cols, pad_right(tabs, w_tabs))
      end
      if has_panes then
        table.insert(cols, pad_right(panes, w_panes))
      end
      if has_status and status ~= "" then
        local color = colorize and STATUS_COLORS[status] or nil
        if color then
          table.insert(cols, color .. status .. "\27[0m")
        else
          table.insert(cols, status)
        end
      end
      return table.concat(cols, "   "):gsub("%s+$", "")
    end

    local lines = { format_row(h_title, h_git, h_tabs, h_panes, h_status, false) .. "\t" }
    for _, e in ipairs(entries) do
      table.insert(lines, format_row(e.title, e.git, e.tabs, e.panes, e.status, true) .. "\t" .. e.id)
    end

    local tmp = os.tmpname()
    local f, ferr = io.open(tmp, "wb")
    if not f then error(ferr or "failed to create temp file", 0) end
    f:write(table.concat(lines, "\n") .. "\n")
    f:close()

    local home = os.getenv("HOME")
    local _, lerr = rex.session.new_layer {
      window_id = win.window_id,
      bounds = { 0.1, 0.1, 0.8, 0.8 },
      focus = true,
      layout = rex.layout.block {
        flavor = "com.superlogical.terminal.shell",
        label = "session_picker",
        options = {
          command = { home .. "/.dotfiles/bin/rex-session-picker", tmp },
        },
      },
    }
    if lerr ~= nil then
      os.remove(tmp)
      error(lerr, 0)
    end
  end,
}

rex.bind("ctrl+tab", "session_picker")

rex.action {
  name  = "close_all_sessions",
  title = "Close All Sessions…",
  run   = function(ctx, args)
    local listed, lerr = rex.call("session.list")
    if lerr ~= nil then error(lerr, 0) end
    local sessions = (listed and listed.sessions) or {}
    local count = #sessions
    if count == 0 then return end

    local prompt_title = (count == 1) and "Close 1 session?" or string.format("Close all %d sessions?", count)
    local confirm_title = (count == 1) and "Close 1 Session" or string.format("Close All %d Sessions", count)
    local choice = rex.ui.pick {
      title = prompt_title,
      placeholder = "Confirm closing all sessions…",
      items = {
        { id = "cancel", title = "Cancel" },
        { id = "confirm", title = confirm_title },
      },
    }
    if choice ~= "confirm" then return end

    local ids = {}
    local current_id = nil
    for _, s in ipairs(sessions) do
      if s.session_id == ctx.session_id then
        current_id = s.session_id
      else
        table.insert(ids, s.session_id)
      end
    end
    if current_id ~= nil then
      table.insert(ids, current_id)
    end

    local first_err = nil
    for _, id in ipairs(ids) do
      local _, derr = rex.call("session.destroy", { session_id = id, undoable = true })
      if derr ~= nil and tostring(derr):find("code=conflict", 1, true) then
        local _, aerr = rex.call("session.attach", { session_id = id })
        if aerr == nil then
          _, derr = rex.call("session.destroy", { session_id = id, undoable = true })
        else
          derr = aerr
        end
      end
      if derr ~= nil and not tostring(derr):find("code=session_not_found", 1, true) then
        first_err = first_err or derr
      end
    end
    if first_err ~= nil then error(first_err, 0) end
  end,
}
