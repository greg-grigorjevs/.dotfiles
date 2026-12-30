-- Lualine theme matching colors/rex-tokyo-night.lua.

local bg_dark = "#0c101a"
local bg_alt = "#1b2234"
local fg = "#fbf9fb"
local fg_dark = "#cbd5e1"
local comment = "#64748b"
local red = "#f87171"
local green = "#34d399"
local yellow = "#fbbf24"
local blue = "#60a5fa"
local magenta = "#c084fc"
local cyan = "#22d3ee"

return {
  normal = {
    a = { bg = blue, fg = bg_dark, gui = "bold" },
    b = { bg = bg_alt, fg = fg },
    c = { bg = bg_dark, fg = fg_dark },
  },
  insert = {
    a = { bg = green, fg = bg_dark, gui = "bold" },
    b = { bg = bg_alt, fg = fg },
  },
  command = {
    a = { bg = yellow, fg = bg_dark, gui = "bold" },
    b = { bg = bg_alt, fg = fg },
  },
  visual = {
    a = { bg = magenta, fg = bg_dark, gui = "bold" },
    b = { bg = bg_alt, fg = fg },
  },
  replace = {
    a = { bg = red, fg = bg_dark, gui = "bold" },
    b = { bg = bg_alt, fg = fg },
  },
  terminal = {
    a = { bg = cyan, fg = bg_dark, gui = "bold" },
    b = { bg = bg_alt, fg = fg },
  },
  inactive = {
    a = { bg = bg_dark, fg = comment },
    b = { bg = bg_dark, fg = comment, gui = "bold" },
    c = { bg = bg_dark, fg = comment },
  },
}
