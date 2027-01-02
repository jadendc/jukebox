local exchange

-- A turn of the wheel comes as many events, and each run of the program costs a process. So those
-- that come close together are sent to one run.
local function scrolled(block, event)
  local turns = block.cache.wheel or {}
  block.cache.wheel = turns
  turns[#turns + 1] = rex.json.encode({ op = "mouse", event = event })
  if #turns > 1 then return end
  block:after(0.03, function(self)
    local all = self.cache.wheel or {}
    self.cache.wheel = nil
    local last = table.remove(all)
    if last then
      exchange(self, rex.json.decode(last), all)
      self:redraw()
    end
  end)
end

-- Whether there may be something new: the time the last frame asked for has come, or a
-- background process has changed a file since it was made.
local function fresh(block)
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
