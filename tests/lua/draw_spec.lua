-- `draw.lua`: what is printed from the program's lines.

-- `pictures` says which files can be shown; the calls are kept.
local function setup(pictures)
  local w = fake()
  w.images = {}
  kit = { image = function(block, frame, path, at)
    w.images[#w.images + 1] = { path = path, at = at, frame = frame }
    if pictures == "raises" then error("no pictures") end
    if pictures == "none" then return nil, "loading" end
    return at.width
  end }
  build_style = function(style)
    if not style then return nil end
    return function(text) return rex.tui.style(style)(text) end
  end
  local draw = source("draw.lua", "return { draw_ops = draw_ops, show_rows = show_rows, mix = mix }")()
  local block = w.block()
  block.cache.drawn_at = w.now
  return w, draw, block, w.frame(20, 6)
end

local function op(x, y, ...)
  local spans = {}
  for i, span in ipairs({ ... }) do spans[i] = type(span) == "string" and { text = span } or span end
  return { x = x, y = y, spans = spans }
end

test("prints each line, with its style where it has one", function()
  local _, draw, block, frame = setup()
  draw.draw_ops(frame, { op(3, 1, "plain", { text = "bold", style = { bold = true } }) }, block)
  local text, printed = frame.text(1)
  eq(text, "plainbold")
  eq(printed.parts[1], "plain")
  eq(printed.parts[2].style, { bold = true })
  draw.draw_ops(frame, nil, block)
  eq(#frame.printed, 1)
end)

test("a cover takes the place of the lines that draw it", function()
  local w, draw, block, frame = setup()
  local ops = { op(3, 1, "\1cover 2 8 4 key1 /c.png"), op(3, 1, "art1"), op(3, 2, "art2"), op(3, 3, "after") }
  draw.draw_ops(frame, ops, block)
  eq(#frame.printed, 1)
  eq(frame.text(3), "after")
  eq(w.images[1].at.width, 8)
  eq(w.images[1].at.height, 4)
  eq(w.images[1].path, "/c.png")
end)

test("the drawn art is printed when the picture can't be shown", function()
  for _, why in ipairs({ "none", "raises" }) do
    local _, draw, block, frame = setup(why)
    draw.draw_ops(frame, { op(3, 1, "\1cover 1 8 4 k /c.png"), op(3, 1, "art") }, block)
    eq(frame.text(1), "art", why)
  end
end)

test("a new cover forgets what was kept for the file", function()
  local _, draw, block, frame = setup()
  block.cache.rexkit_images = { ["/c.png"] = { lines = 1, width = 2, key = 3, error = 4, id = 5 } }
  draw.draw_ops(frame, { op(3, 1, "\1cover 0 30 30 k1 /c.png") }, block)
  eq(block.cache.rexkit_images["/c.png"], { id = 5 })
  -- The same cover again is left alone, and one too large is made to fit.
  block.cache.rexkit_images["/c.png"].lines = 9
  draw.draw_ops(frame, { op(3, 2, "\1cover 0 30 30 k1 /c.png") }, block)
  eq(block.cache.rexkit_images["/c.png"].lines, 9)
end)

test("a cover partly scrolled away prints only the rows in view", function()
  local w, draw, block, frame = setup()
  draw.draw_ops(frame, { op(3, 2, "\1cover 3 8 5:2 k /c.png") }, block)
  local window, at = w.images[1].frame, w.images[1].at
  eq({ at.y, at.height, window.height }, { 1, 5, 5 })
  for row = 1, 5 do window:print(3, row, "r" .. row) end
  eq(#frame.printed, 3)
  eq({ (frame.text(2)), (frame.text(3)), (frame.text(4)) }, { "r3", "r4", "r5" })
  eq(at.back, nil)
end)

test("behind a scrolled cover is the color of the row on screen", function()
  local w, draw, _, frame = setup()
  local block = w.block()
  local asked = {}
  draw.show_rows(block, frame, "/c.png", "k", { x = 1, y = 2, width = 4, back = function(y) asked[#asked + 1] = y return "#111111" end, height = 5 }, 2, 3)
  local back = w.images[1].at.back
  eq({ back(1), back(3), back(5) }, { "#111111", "#111111", "#111111" })
  eq(asked, { 2, 2, 4 })
end)

test("a small cover holds the first columns of its rows", function()
  local w, draw, block, frame = setup()
  draw.draw_ops(frame, { op(1, 1, "\1thumb 2 4 /t.png"), op(1, 1, "a"), op(1, 2, "b"), op(1, 3, "c") }, block)
  eq({ w.images[1].path, w.images[1].at.width, w.images[1].at.height }, { "/t.png", 4, 2 })
  eq(frame.text(3), "c")
  local w2, draw2, block2, frame2 = setup("none")
  draw2.draw_ops(frame2, { op(1, 1, "\1thumb 1 4 /t.png"), op(1, 1, "a") }, block2)
  eq(frame2.text(1), "a")
  eq(#w2.images, 1)
end)

test("a button's clear parts show the color of the line it stands in for", function()
  local w, draw, block, frame = setup()
  draw.draw_ops(frame, { op(3, 2, "\1art 1 2 - /a.png") }, block)
  eq(w.images[1].at.back, nil)
  draw.draw_ops(frame, { op(3, 2, "\1art 2 2 #010203 /a.png"), op(3, 2, { text = "x", style = { bg = "#ff0000" } }), op(3, 3, "y") }, block)
  local back = w.images[2].at.back
  eq(back(2), "#ff0000")
  eq(back(3), "#010203")
  eq(back(9), "#010203")
end)

test("a button over a fading background takes its color", function()
  local w, draw, block, frame = setup()
  local fade = op(1, 1, "\1fade #000000 #000000 #000000 #ffffff #888888 0 1 20 1 6")
  draw.draw_ops(frame, { fade, op(3, 2, "\1art 1 2 #010203 /a.png"), op(3, 2, "x"), op(3, 3, "\1cover 0 2 2 k /c.png") }, block)
  eq(w.images[1].at.back(2), "#000000")
  eq(w.images[2].at.back(3), "#000000")
end)

test("colors mix in parts", function()
  local _, draw = setup()
  eq(draw.mix("#000000", "#ffffff", 0), "#000000")
  eq(draw.mix("#000000", "#ff8040", 0.5), "#804020")
  eq(draw.mix("#102030", "#ffffff", 1), "#ffffff")
end)

test("the background fades from the last color to this one", function()
  local w, draw, block, frame = setup()
  local ops = {
    op(1, 1, "\1fade #000000 #ff0000 #000000 #ffffff #888888 0 1 10 1 99"),
    op(3, 1, "title", { text = "dim", style = { dim = true } }, { text = "own", style = { bg = "#123456" } }),
    op(3, 2, { text = "base", style = { bg = "#000000", fg = "#eeeeee" } }),
    op(15, 2, "outside"),
  }
  draw.draw_ops(frame, ops, block)
  ok(block.cache.fading, "a redraw is asked for")
  local _, line = frame.text(1, 3)
  eq(line.parts[1].style, { bg = "#000000", fg = "#ffffff", dim = false })
  eq(line.parts[2].style, { bg = "#000000", fg = "#888888", dim = false })
  eq(line.parts[3].style, { bg = "#123456" })
  local _, outside = frame.text(2, 15)
  eq(outside.parts[1], "outside")
  -- The first two columns of every row are printed last, together.
  local last = frame.printed[#frame.printed]
  eq({ last.x, last.y, #last.parts }, { 1, 6, 2 })
  w.advance(0.1)
  eq(block.redraws, 1)
  eq(block.cache.fading, nil)
  w.advance(2)
  draw.draw_ops(frame, ops, block)
  eq(block.cache.fading, nil)
  local _, done = frame.text(1, 3)
  eq(done.parts[1].style.bg, "#ff0000")
end)

test("the edge keeps what was printed there", function()
  local _, draw, block, frame = setup()
  local fade = op(1, 1, "\1fade #000000 #000000 #000000 #ffffff #888888 9999 1 20 1 6")
  draw.draw_ops(frame, { fade, op(1, 2, "é│z"), op(1, 3, "\1thumb 1 2 /t.png") }, block)
  local edge, held
  for _, one in ipairs(frame.printed) do
    if one.x == 1 and one.y == 2 then edge = one end
    if one.x == 1 and one.y == 3 and #one.parts == 2 then held = one end
  end
  eq({ tostring(edge.parts[1]), tostring(edge.parts[2]) }, { "é", "│" })
  eq(held, nil, "a row with a picture is left alone")
end)

local function bar(moving, cells, left, plain, now, long)
  return op(3, 1, "\1bar " .. (now or 1000) .. " " .. (long or 10000) .. " " .. cells .. " " .. left .. " " .. moving .. " " .. plain,
    "0:01 ", "a", "b", " 0:10")
end

test("a paused progress bar is only stripped of its marker", function()
  local _, draw, block, frame = setup()
  draw.draw_ops(frame, { bar(0, 5, 0, 0) }, block)
  eq(frame.text(1), "0:01 ab 0:10")
end)

test("a playing progress bar moves on", function()
  local w, draw, block, frame = setup()
  w.now = w.now + 4
  draw.draw_ops(frame, { bar(1, 5, 0, 0) }, block)
  eq(frame.text(1), "0:05 ━━●── 0:10")
  draw.draw_ops(frame, { bar(1, 5, 1, 1) }, block)
  eq(frame.text(1), "0:05 ==O-- -0:05")
  w.now = w.now + 100
  draw.draw_ops(frame, { op(3, 1, "\1bar 0 61000 0 0 1 0", "x", "y") }, block)
  eq(frame.text(1), "1:01  1:01")
end)

local function later(ms, from, drop, count) return op(1, 1, "\1later " .. ms .. " " .. from .. " " .. drop .. " " .. count) end

test("lines for later take their turn", function()
  local w, draw, block, frame = setup()
  local ops = { op(3, 1, "one"), op(3, 2, "two"), op(3, 3, "three"),
    later(1000, 1, 1, 1), op(3, 2, "second"), later(2000, 1, 1, 1), op(3, 2, "third"),
    op(1, 1, "\1panel 0 0 0 1"), op(1, 1, "\1scroll 1 0 0 1"), op(3, 5, "not printed") }
  local function shown()
    frame.printed = {}
    draw.draw_ops(frame, ops, block)
    return frame.text(2)
  end
  eq(shown(), "two")
  eq(frame.text(5), nil)
  eq(shown(), "two")
  eq(#w.timers, 1, "one redraw is asked for each change")
  w.advance(1.02)
  eq(block.redraws, 1)
  eq(shown(), "second")
  w.advance(1)
  eq(shown(), "third")
  eq(frame.text(3), "three")
end)

test("what the wheel turned to replaces the frame's lines", function()
  local _, draw, block, frame = setup()
  local ops = { op(3, 1, "one"), op(3, 2, "two") }
  block.cache.scroll = { of = ops, change = { from = 0, drop = 1, ops = { op(3, 1, "turned") } } }
  draw.draw_ops(frame, ops, block)
  eq({ (frame.text(1)), (frame.text(2)) }, { "turned", "two" })
  block.cache.scroll = { of = {}, change = block.cache.scroll.change }
  draw.draw_ops(frame, ops, block)
  eq(frame.text(1), "one")
end)

test("a line that stays is styled once, and a bar each time", function()
  local _, draw, block, frame = setup()
  local styled = 0
  build_style = function()
    styled = styled + 1
    return function(text) return text end
  end
  local ops = { op(3, 1, { text = "kept", style = { bold = true } }) }
  draw.draw_ops(frame, ops, block)
  draw.draw_ops(frame, ops, block)
  eq(styled, 1)
  draw.draw_ops(frame, { op(3, 1, { text = "anew", style = { bold = true } }) }, block)
  eq(styled, 2)
end)

test("a small picture that is ready is not looked at again", function()
  local _, draw, block, frame = setup()
  block.cache.rexkit_images = { ["/t.png"] = { lines = { "x" }, checked = 1 }, ["/u.png"] = { checked = 1 } }
  draw.draw_ops(frame, { op(3, 1, "\1thumb 1 2 /t.png"), op(3, 2, "\1thumb 1 2 /u.png") }, block)
  local ready = block.cache.rexkit_images["/t.png"]
  eq(ready.checked, 59)
  eq(block.cache.rexkit_images["/u.png"].checked, 1)
  -- Put off once, not further each time it is drawn.
  draw.draw_ops(frame, { op(3, 1, "\1thumb 1 2 /t.png") }, block)
  eq(ready.checked, 59)
  -- Looked at again at once where the cells turn out to be of another shape.
  block.cache.rexkit_cell = { wide = 10, tall = 21 }
  draw.draw_ops(frame, { op(3, 1, "\1thumb 1 2 /t.png") }, block)
  eq(ready.checked, 58)
end)
