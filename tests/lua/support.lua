-- Stands in for Rex. Nothing here touches a real file or starts a program.

TESTS = {}
function test(name, run) TESTS[#TESTS + 1] = { name = name, run = run } end

local function show(value, depth)
  if type(value) ~= "table" then return type(value) == "string" and string.format("%q", value) or tostring(value) end
  if (depth or 0) > 3 then return "{...}" end
  local parts = {}
  for k, v in pairs(value) do parts[#parts + 1] = tostring(k) .. "=" .. show(v, (depth or 0) + 1) end
  table.sort(parts)
  return "{" .. table.concat(parts, ", ") .. "}"
end

local function same(a, b)
  if type(a) ~= "table" or type(b) ~= "table" then return a == b end
  for k, v in pairs(a) do if not same(v, b[k]) then return false end end
  for k in pairs(b) do if a[k] == nil then return false end end
  return true
end

function eq(got, want, message)
  if not same(got, want) then
    error((message or "not equal") .. ": got " .. show(got) .. ", want " .. show(want), 2)
  end
end
function ok(value, message) if not value then error(message or "not true", 2) end return value end

local function copy(value)
  if type(value) ~= "table" then return value end
  local out = {}
  for k, v in pairs(value) do out[k] = copy(v) end
  return out
end

-- Sets up `rex` and returns the world behind it: a clock, timers and files.
function fake()
  local w = { now = 100, files = {}, timers = {} }

  function w.timer(seconds, task)
    local timer = { at = w.now + seconds, task = task }
    w.timers[#w.timers + 1] = timer
    return timer
  end
  -- Lets time pass, and runs what comes due in order.
  function w.advance(seconds)
    local stop = w.now + seconds
    for _ = 1, 1000 do
      local next_at
      for i, timer in ipairs(w.timers) do
        if timer.at <= stop + 1e-9 and (not next_at or timer.at < w.timers[next_at].at) then next_at = i end
      end
      if not next_at then w.now = stop return end
      local timer = table.remove(w.timers, next_at)
      w.now = math.max(w.now, timer.at)
      timer.task()
    end
    error("timers never rest")
  end

  local kept = {}
  rex = {
    time = { monotonic = function() return w.now end },
    fs = { read = function(path) return w.files[path] end },
    json = {
      encode = function(value) kept[#kept + 1] = copy(value) return "json:" .. #kept end,
      decode = function(text) return copy(kept[tonumber(text:match("^json:(%d+)$"))]) end,
    },
    tui = { style = function(style)
      return function(text) return setmetatable({ style = style }, { __tostring = function() return text end }) end
    end },
  }

  -- A block as its own functions see it.
  function w.block()
    local block = { cache = {}, redraws = 0 }
    function block.after(_, seconds, task) return w.timer(seconds, function() task(block) end) end
    function block.redraw() block.redraws = block.redraws + 1 end
    return block
  end

  function w.frame(width, height)
    local frame = { width = width, height = height, printed = {} }
    function frame.print(_, x, y, ...)
      frame.printed[#frame.printed + 1] = { x = x, y = y, parts = { ... } }
    end
    -- The text printed last at a row, from a column.
    function frame.text(y, x)
      for i = #frame.printed, 1, -1 do
        local one = frame.printed[i]
        if one.y == y and (not x or one.x == x) then
          local out = {}
          for j, part in ipairs(one.parts) do out[j] = tostring(part) end
          return table.concat(out), one
        end
      end
    end
    return frame
  end

  return w
end
