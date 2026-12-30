return {
  "folke/snacks.nvim",
  priority = 1000,
  lazy = false,
  config = function(_, opts)
    require('snacks').setup(opts)
    _G.dd = function(...)
      Snacks.debug.inspect(...)
    end
  end,
  opts = {
    -- image support is needed for SwiftUI/UIKit previews in xcodebuild.nvim
    image = { enabled = true },
    picker = {
      enabled = true,
      layout = {
        layout = {
          width = 0.95,
          height = 0.95,
        },
      },
      sources = {
        colorschemes = {
          finder = function(_, ctx)
            local items = require("snacks.picker.source.vim").colorschemes()
            table.sort(items, function(a, b)
              return a.text < b.text
            end)
            local current = vim.g.colors_name
            if current then
              for idx, item in ipairs(items) do
                if item.text == current then
                  ctx.picker.list:set_target(idx, nil, { force = true })
                  break
                end
              end
            end
            return items
          end,
          preview = function(ctx)
            local state = ctx.preview.state
            if not state.colorscheme then
              state.colorscheme = vim.g.colors_name or "default"
              state.background = vim.o.background
              ctx.preview.win:on("WinClosed", function()
                vim.schedule(function()
                  if not state.colorscheme then
                    return
                  end
                  if state.background then
                    vim.o.background = state.background
                  end
                  vim.cmd("colorscheme " .. state.colorscheme)
                end)
              end, { win = true })
            end

            local target = ctx.item.text
            local orig_bg = state.background
            state.pending = target
            vim.schedule(function()
              if state.pending ~= target or not state.colorscheme then
                return
              end
              if orig_bg then
                vim.o.background = orig_bg
              end
              vim.cmd("colorscheme " .. target)
            end)
            Snacks.picker.preview.file(ctx)
          end,
          confirm = function(picker, item)
            local state = picker.preview.state
            local orig_bg = state.background
            state.colorscheme = nil
            state.pending = nil
            picker:close()
            if item then
              vim.schedule(function()
                if orig_bg then
                  vim.o.background = orig_bg
                end
                vim.cmd("colorscheme " .. item.text)
              end)
            end
          end,
        },
        files = {
          actions = {
            create_file = function(picker)
              require('custom.create_file').from_picker(picker:dir(), function()
                picker:close()
              end)
            end,
          },
          win = {
            input = {
              keys = {
                ['<M-n>'] = { 'create_file', mode = { 'i', 'n' }, desc = 'Create file or directory' },
              },
            },
          },
        },
      },
    },
    -- your configuration comes here
    -- or leave it empty to use the default settings
    -- refer to the configuration section below
    -- bigfile = { enabled = true },
    -- notifier = { enabled = true },
    -- quickfile = { enabled = true },
    -- statuscolumn = { enabled = true },
    -- words = { enabled = true },
  },
}
