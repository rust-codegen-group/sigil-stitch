local function printf(fmt, ...)
  local args = { ... }
  print(string.format(fmt, ...))
end
