local exchange

-- A turn of the wheel comes as many events, and each run of the program costs a process. So those
-- that come close together are sent to one run.
local function turn(block)
  local all = block.cache.wheel
  block.cache.wheel = nil
  if not all or #all == 0 then return end
  local last = table.remove(all)
  exchange(block, rex.json.decode(last), all)
  block.cache.turned = rex.time.monotonic()
  block:redraw()
end

-- The other ways that the last frame's panel can be scrolled, if it says.
local function panel_of(block)
  local ops = block.cache.ops
  if not ops then return nil end
  if block.cache.panel and block.cache.panel.of == ops then return block.cache.panel end
  local panel
  for at, op in ipairs(ops) do
    local text = op.spans and op.spans[1] and op.spans[1].text or ""
    local by, most, left, step = text:match("^\1panel (%d+) (%d+) (%d+) (%d+)$")
    if by then
      panel = { of = ops, by = tonumber(by), at = tonumber(by), most = tonumber(most),
        left = tonumber(left), step = tonumber(step), to = {} }
    end
    local offset, from, drop, count = text:match("^\1scroll (%d+) (%d+) (%d+) (%d+)$")
    if offset and panel then
      local change = { from = tonumber(from), drop = tonumber(drop), ops = {} }
      for n = 1, tonumber(count) do change.ops[n] = ops[at + n] end
      panel.to[tonumber(offset)] = change
    end
  end
  block.cache.panel = panel
  return panel
end

-- Turns the panel with what the last frame holds. Returns false where it holds nothing for this.
local function turned(block, event)
  local panel = panel_of(block)
  if not panel or event.x < panel.left then return false end
  local down, step = event.kind == "scrolldown", panel.step
  local to
  if down then
    to = (math.floor(panel.at / step) + 1) * step
  else
    to = (math.ceil(panel.at / step) - 1) * step
  end
  to = math.max(0, math.min(to, panel.most))
  if to ~= panel.by and not panel.to[to] then return false end
  panel.at = to
  block.cache.scroll = { of = panel.of, change = panel.to[to] }
  -- The program is told only the turns that lead from where it is to here, not each one back and
  -- forth: each costs it time, and Rex stops a handler that takes too long.
  local n, kind = 0, "scrolldown"
  if to > panel.by then
    n = math.ceil(to / step) - math.floor(panel.by / step)
  elseif to < panel.by then
    n, kind = math.ceil(panel.by / step) - math.floor(to / step), "scrollup"
  end
  local line = rex.json.encode({ op = "mouse",
    event = { x = event.x, y = event.y, kind = kind, button = event.button } })
  local turns = {}
  for i = 1, n do turns[i] = line end
  block.cache.wheel = n > 0 and turns or nil
  return true
end

-- The program hears of the turns once the wheel rests.
local function settle(block)
  local count = block.cache.turns
  block.cache.settling = rex.time.monotonic()
  block:after(0.15, function(self)
    if self.cache.turns ~= count then return settle(self) end
    -- Before the run: Rex may stop this handler during it.
    self.cache.settling = nil
    turn(self)
  end)
end

local function scrolled(block, event)
  -- A drag that waits is not one of these turns, and the panel's replace what waits.
  local waiting = block.cache.wheel
  if waiting and waiting[#waiting] == block.cache.dragged then turn(block) end
  if turned(block, event) then
    block.cache.turns = (block.cache.turns or 0) + 1
    -- A wait that is long overdue was lost, and is started again.
    local since = block.cache.settling
    if not since or rex.time.monotonic() - since > 1 then settle(block) end
    return block:redraw()
  end
  local turns = block.cache.wheel or {}
  block.cache.wheel = turns
  turns[#turns + 1] = rex.json.encode({ op = "mouse", event = event })
  -- A timer waits for the events ahead of it, so while the wheel keeps turning it would not run
  -- until it stops. The event that is late enough runs the program itself.
  if rex.time.monotonic() - (block.cache.turned or 0) >= 0.05 then return turn(block) end
  if #turns == 1 then block:after(0.05, turn) end
end

-- A drag comes as many events too, and only where it has got to matters. It waits with the turns,
-- so that a key or the release, which send those first, never overtake it.
local function dragged(block, event)
  local line = rex.json.encode({ op = "mouse", event = event })
  local waiting = block.cache.wheel or {}
  block.cache.wheel = waiting
  local at, first = #waiting, #waiting == 0
  if at == 0 or waiting[at] ~= block.cache.dragged then at = at + 1 end
  waiting[at], block.cache.dragged = line, line
  if rex.time.monotonic() - (block.cache.turned or 0) >= 0.05 then return turn(block) end
  -- Only for the first that waits: the others go with it.
  if first then block:after(0.05, turn) end
end

-- Whether there may be something new: the time the last frame asked for has come, or a
-- background process has changed a file since it was made.
local function fresh(block)
  -- Turns that the program has not heard of would be undone by its frame.
  if block.cache.wheel then return false end
  local due = block.cache.due
  return not due or rex.time.monotonic() >= due - 0.1
    or rex.fs.read(block.cache.stamp_path) ~= block.cache.seen
end

-- Reads the line of the frame that says when to wake. After a key or a click, look again soon.
local function note_wake(block, request, stamp)
  block.cache.drawn_at, block.cache.due = rex.time.monotonic(), nil
  for _, op in ipairs(block.cache.ops) do
    local text = op.spans and op.spans[1] and op.spans[1].text or ""
    local ms, path = text:match("^\1wake (%d+) (.+)$")
    if ms then
      local wait = tonumber(ms) / 1000
      if not (request and request.op == "tick") then wait = math.min(wait, 1) end
      block.cache.due, block.cache.stamp_path = block.cache.drawn_at + wait, path
      block.cache.seen = stamp
    end
  end
end

-- Only the looks after the newest event count, and a look can ask for three more in all.
local function look_soon(block, looked)
  block.cache.more = looked and (block.cache.more or 0) + 1 or 0
  if block.cache.more > 3 then return end
  local turn = (block.cache.looks or 0) + 1
  block.cache.looks = turn
  for _, wait in ipairs({ 0.2, 0.5, 0.9 }) do
    block:after(wait, function(self)
      if self.cache.looks == turn and fresh(self) then
        exchange(self, { op = "tick", elapsed_ms = 0 })
      end
    end)
  end
end
