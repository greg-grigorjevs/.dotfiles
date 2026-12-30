-- Colorscheme derived from custom palette built on tokyonight.nvim highlight groups.

local p = {
  bg = "#111622",
  bg_dark = "#0c101a",
  bg_highlight = "#1b2234",
  bg_visual = "#263554",
  fg = "#fbf9fb",
  fg_dark = "#cbd5e1",
  fg_gutter = "#334155",
  comment = "#64748b",
  keyword = "#c084fc",
  string = "#34d399",
  func = "#60a5fa",
  number = "#fb923c",
  type = "#22d3ee",
  red = "#f87171",
  yellow = "#fbbf24",
}

require("tokyonight").load({
  style = "night",
  cache = false,
  terminal_colors = true,
  on_colors = function(colors)
    colors.bg = p.bg
    colors.bg_dark = p.bg_dark
    colors.bg_dark1 = p.bg_dark
    colors.bg_float = p.bg_dark
    colors.bg_popup = p.bg_dark
    colors.bg_sidebar = p.bg_dark
    colors.bg_statusline = p.bg_dark
    colors.bg_highlight = p.bg_highlight
    colors.bg_visual = p.bg_visual
    colors.fg = p.fg
    colors.fg_dark = p.fg_dark
    colors.fg_float = p.fg
    colors.fg_sidebar = p.fg_dark
    colors.fg_gutter = p.fg_gutter
    colors.comment = p.comment
    colors.red = p.red
    colors.green = p.string
    colors.yellow = p.yellow
    colors.orange = p.number
    colors.blue = p.func
    colors.magenta = p.keyword
    colors.purple = p.keyword
    colors.cyan = p.type
    colors.teal = p.string
    colors.terminal_black = p.fg_gutter
    colors.terminal = {
      black = p.bg_dark,
      red = p.red,
      green = p.string,
      yellow = p.yellow,
      blue = p.func,
      magenta = p.keyword,
      cyan = p.type,
      white = p.fg_dark,
      black_bright = p.comment,
      red_bright = p.red,
      green_bright = p.string,
      yellow_bright = p.yellow,
      blue_bright = p.func,
      magenta_bright = p.keyword,
      cyan_bright = p.type,
      white_bright = p.fg,
    }
  end,
  on_highlights = function(hl)
    hl.Normal = { fg = p.fg, bg = p.bg }
    hl.NormalNC = { fg = p.fg, bg = p.bg }
    hl.Visual = { fg = p.fg, bg = p.bg_visual }
    hl.Cursor = { fg = p.bg, bg = p.fg }
    hl.TermCursor = { fg = p.bg, bg = p.fg }
    hl.lCursor = { link = "Cursor" }
    hl.CursorIM = { link = "Cursor" }

    hl.Comment = { fg = p.comment, italic = true }
    hl["@comment"] = { fg = p.comment, italic = true }

    hl.Keyword = { fg = p.keyword, italic = true }
    hl.Statement = { fg = p.keyword }
    hl.Conditional = { fg = p.keyword }
    hl.Repeat = { fg = p.keyword }
    hl.Exception = { fg = p.keyword }
    hl.Include = { fg = p.keyword }
    hl.PreProc = { fg = p.keyword }
    hl["@keyword"] = { fg = p.keyword, italic = true }
    hl["@keyword.function"] = { fg = p.keyword, italic = true }
    hl["@keyword.return"] = { fg = p.keyword, italic = true }
    hl["@keyword.conditional"] = { fg = p.keyword }
    hl["@keyword.repeat"] = { fg = p.keyword }
    hl["@keyword.import"] = { fg = p.keyword }

    hl.String = { fg = p.string }
    hl.Character = { fg = p.string }
    hl["@string"] = { fg = p.string }
    hl["@string.escape"] = { fg = p.type }

    hl.Function = { fg = p.func }
    hl["@function"] = { fg = p.func }
    hl["@function.call"] = { fg = p.func }
    hl["@function.builtin"] = { fg = p.func }
    hl["@function.method"] = { fg = p.func }
    hl["@function.method.call"] = { fg = p.func }

    hl.Number = { fg = p.number }
    hl.Float = { fg = p.number }
    hl.Boolean = { fg = p.number }
    hl.Constant = { fg = p.number }
    hl["@number"] = { fg = p.number }
    hl["@number.float"] = { fg = p.number }
    hl["@boolean"] = { fg = p.number }
    hl["@constant"] = { fg = p.number }
    hl["@constant.builtin"] = { fg = p.number }

    hl.Type = { fg = p.type }
    hl.Structure = { fg = p.type }
    hl.StorageClass = { fg = p.type }
    hl.Typedef = { fg = p.type }
    hl["@type"] = { fg = p.type }
    hl["@type.builtin"] = { fg = p.type }
    hl["@constructor"] = { fg = p.type }
  end,
})

vim.g.colors_name = "rex-tokyo-night"
