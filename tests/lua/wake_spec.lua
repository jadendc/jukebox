-- `wake.lua`: when the program is run.

local function setup()
  local w = fake()
  local wake = source("wake.lua", [[return { turn = turn, panel_of = panel_of, turned = turned, scrolled = scrolled, dragged = dragged,
    fresh = fresh, note_wake = note_wake, look_soon = look_soon, set_exchange = function(f) exchange = f end }]])()
  local runs = {}
  wake.set_exchange(function(block, request, before)
    runs[#runs + 1] = { request = request, before = before }
  end)
  return w, wake, w.block(), runs
end

local function line(text) return { spans = { { text = text } } } end

local function wheel(kind, x) return { x = x or 10, y = 2, kind = kind or "scrolldown", button = "none" } end

-- A panel at `by` of `most`, turned `step` at a time, with the frames for `offsets`.
local function panel(by, offsets)
  local ops = { {}, line("\1panel " .. by .. " 10 5 3") }
  for _, offset in ipairs(offsets) do
    ops[#ops + 1] = line("\1scroll " .. offset .. " 0 1 1")
    ops[#ops + 1] = line("at " .. offset)
  end
  return ops
end

test("turns of the wheel that come close together go to one run", function()
  local w, wake, block, runs = setup()
  block.cache.turned = w.now
  wake.scrolled(block, wheel())
  wake.scrolled(block, wheel("scrollup"))
  eq(#runs, 0)
  w.advance(0.05)
  eq(#runs, 1)
  eq(runs[1].request.event.kind, "scrollup")
  eq(#runs[1].before, 1)
  eq(block.redraws, 1)
  eq(block.cache.wheel, nil)
  wake.turn(block)
  eq(#runs, 1, "nothing left to send")
end)

test("a turn that is late enough runs the program itself", function()
  local _, wake, block, runs = setup()
  wake.scrolled(block, wheel())
  eq(#runs, 1)
end)

test("a panel is read from the frame once", function()
  local _, wake, block = setup()
  eq(wake.panel_of(block), nil)
  block.cache.ops = panel(0, { 3 })
  local first = wake.panel_of(block)
  eq({ first.by, first.at, first.most, first.left, first.step }, { 0, 0, 10, 5, 3 })
  eq(first.to[3].ops[1], line("at 3"))
  ok(wake.panel_of(block) == first)
end)

test("the panel turns with what the frame holds", function()
  local _, wake, block = setup()
  block.cache.ops = panel(3, { 0, 6 })
  ok(not wake.turned(block, wheel("scrolldown", 4)), "left of the panel")
  ok(wake.turned(block, wheel()))
  eq(block.cache.scroll.change.ops[1], line("at 6"))
  eq(#block.cache.wheel, 1)
  ok(not wake.turned(block, wheel()), "no frame for 9")
  ok(wake.turned(block, wheel("scrollup")), "back to where the program is")
  eq(block.cache.wheel, nil)
  ok(wake.turned(block, wheel("scrollup")))
  eq(#block.cache.wheel, 1)
  eq(rex.json.decode(block.cache.wheel[1]).event.kind, "scrollup")
  ok(wake.turned(block, wheel("scrollup")), "stays at the top")
  block.cache.ops = nil
  ok(not wake.turned(block, wheel()))
end)

test("the program hears of turned panels once the wheel rests", function()
  local w, wake, block, runs = setup()
  block.cache.ops = panel(0, { 3, 6, 9 })
  wake.scrolled(block, wheel())
  w.advance(0.1)
  wake.scrolled(block, wheel())
  eq(#runs, 0)
  w.advance(0.05)
  eq(#runs, 0, "turned again meanwhile")
  w.advance(0.2)
  eq(#runs, 1)
  eq(#runs[1].before, 1)
  eq(block.cache.settling, nil)
end)

test("a wait that was lost is started again", function()
  local w, wake, block = setup()
  block.cache.ops = panel(0, { 3, 6 })
  wake.scrolled(block, wheel())
  w.timers = {}
  w.now = w.now + 2
  wake.scrolled(block, wheel())
  eq(#w.timers, 1)
end)

test("a frame is fresh when its time has come or its file changed", function()
  local w, wake, block = setup()
  ok(wake.fresh(block), "no frame yet")
  w.files["/stamp"] = "1"
  block.cache.due, block.cache.stamp_path, block.cache.seen = w.now + 5, "/stamp", "1"
  ok(not wake.fresh(block))
  w.files["/stamp"] = "2"
  ok(wake.fresh(block))
  w.files["/stamp"], w.now = "1", w.now + 4.95
  ok(wake.fresh(block))
  block.cache.wheel = { "a" }
  ok(not wake.fresh(block), "turns not yet sent")
end)

test("the frame says when to wake", function()
  local w, wake, block = setup()
  block.cache.ops = { {}, line("\1wake 5000 /stamp") }
  wake.note_wake(block, { op = "tick" }, "s1")
  eq({ block.cache.drawn_at, block.cache.due, block.cache.stamp_path, block.cache.seen }, { w.now, w.now + 5, "/stamp", "s1" })
  wake.note_wake(block, { op = "key" }, "s2")
  eq(block.cache.due, w.now + 1, "soon after a key")
  block.cache.ops = {}
  wake.note_wake(block, nil, "s3")
  eq(block.cache.due, nil)
end)

test("looks again soon after an event, three more times at most", function()
  local w, wake, block, runs = setup()
  wake.look_soon(block, false)
  w.advance(1)
  eq(#runs, 3)
  eq(runs[1].request, { op = "tick", elapsed_ms = 0 })
  for _ = 1, 3 do wake.look_soon(block, true) end
  eq(block.cache.more, 3)
  local timers = #w.timers
  wake.look_soon(block, true)
  eq(#w.timers, timers)
  -- Only the looks after the newest event count.
  w.advance(1)
  eq(#runs, 6)
end)

test("a drag goes to the program as it is by then, and before what follows it", function()
  local w, wake, block, runs = setup()
  block.cache.turned = w.now
  local function drag(x) return { x = x, y = 2, kind = "drag", button = "left" } end
  wake.dragged(block, drag(3))
  wake.dragged(block, drag(4))
  wake.dragged(block, drag(5))
  eq(#runs, 0)
  eq(#block.cache.wheel, 1)
  w.advance(0.05)
  eq(#runs, 1)
  eq(runs[1].request.event.x, 5)
  eq(#runs[1].before, 0)
  -- One that is late enough runs the program itself.
  w.advance(0.1)
  wake.dragged(block, drag(6))
  eq(#runs, 2)
  eq(block.cache.wheel, nil)
end)

test("a turn of the wheel sends a drag that waits before its own", function()
  local w, wake, block, runs = setup()
  block.cache.turned = w.now
  wake.dragged(block, { x = 3, y = 2, kind = "drag", button = "left" })
  wake.scrolled(block, wheel())
  eq(runs[1].request.event.kind, "drag")
end)
