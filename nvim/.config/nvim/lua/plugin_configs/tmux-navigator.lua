local function find_rex()
  if vim.env.REX_BIN_DIR then
    local candidate = vim.env.REX_BIN_DIR .. '/rex'
    if vim.fn.executable(candidate) == 1 then
      return candidate
    end
  end
  if vim.fn.executable('rex') == 1 then
    return 'rex'
  end
  return '/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex'
end

local function navigate(direction, window_direction, tmux_command)
  return function()
    if vim.env.REX_BLOCK then
      local window = vim.api.nvim_get_current_win()
      vim.cmd.wincmd(window_direction)
      if vim.api.nvim_get_current_win() == window then
        vim.system({ find_rex(), 'focus', direction })
      end
      return
    end

    if not vim.env.HERDR_PANE_ID then
      vim.cmd(tmux_command)
      return
    end

    local window = vim.api.nvim_get_current_win()
    vim.cmd.wincmd(window_direction)
    if vim.api.nvim_get_current_win() == window then
      local herdr = vim.env.HERDR_BIN_PATH
      if not herdr or vim.fn.executable(herdr) == 0 then
        herdr = 'herdr'
      end
      vim.system({ herdr, 'pane', 'focus', '--pane', vim.env.HERDR_PANE_ID, '--direction', direction })
    end
  end
end

return {
  "christoomey/vim-tmux-navigator",
  cmd = {
    "TmuxNavigateLeft",
    "TmuxNavigateDown",
    "TmuxNavigateUp",
    "TmuxNavigateRight",
  },
  keys = {
    { "<C-Left>",  navigate('left', 'h', 'TmuxNavigateLeft') },
    { "<C-Down>",  navigate('down', 'j', 'TmuxNavigateDown') },
    { "<C-Up>",    navigate('up', 'k', 'TmuxNavigateUp') },
    { "<C-Right>", navigate('right', 'l', 'TmuxNavigateRight') },
  },
}
