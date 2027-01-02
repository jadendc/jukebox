-- Shows the cover as a picture, whole and as it is. Returns false while it can't.
local function show_cover(block, frame, path, key, at)
  -- By file, as the song's cover and an artist's photo may both show.
  block.cache.covers = block.cache.covers or {}
  if block.cache.covers[path] ~= key then
    block.cache.covers[path] = key
    -- Each cover is written to the same file, so forget the last one's and look again now.
    local kept = block.cache.rexkit_images and block.cache.rexkit_images[path]
    if kept then
      kept.lines, kept.width, kept.key, kept.error = nil, nil, nil, nil
    end
  end
  -- A smaller picture in a small pane, not a cut one.
  at.width = math.min(at.width, frame.width - at.x + 1)
  at.height = math.min(at.height, frame.height - at.y + 1)
  local ok, columns = pcall(function() return kit.image(block, frame, path, at) end)
  return ok and columns ~= nil
end

-- A cover that is partly scrolled out of view. Every cell of a picture says which part of it it
-- shows, so the whole one is drawn and only the rows in view are printed.
local function show_rows(block, frame, path, key, at, skip, shown)
  local top, back = at.y, at.back
  local function on_screen(row) return top + row - 1 - skip end
  local window = { width = frame.width, height = at.height }
  function window:print(x, row, ...)
    if row > skip and row <= skip + shown then frame:print(x, on_screen(row), ...) end
  end
  local whole = { x = at.x, y = 1, width = at.width, height = at.height }
  if back then
    whole.back = function(row) return back(math.max(top, math.min(on_screen(row), top + shown - 1))) end
  end
  return show_cover(block, window, path, key, whole)
end

-- The same for a small cover, which has a file of its own that never changes.
local function show_thumb(block, frame, path, at)
  local cell = block.cache.rexkit_cell
  local shape = cell and cell.wide .. " " .. cell.tall
  local kept = block.cache.rexkit_images and block.cache.rexkit_images[path]
  -- Fitted to cells of another shape, as before Rex had said theirs, or before a zoom.
  if kept and kept.shape ~= shape then kept.checked = 0 end
  local ok, columns = pcall(function() return kit.image(block, frame, path, at) end)
  -- The kit looks at a picture's file every two seconds while it is drawn, in case it changed.
  -- These never do, so the next look is put off for a minute, which is also when a new size of
  -- cell is heard of. Another size of space is looked at at once.
  kept = block.cache.rexkit_images and block.cache.rexkit_images[path]
  if kept and kept.lines then
    kept.shape = shape
    if kept.checked ~= kept.put_off then
      kept.put_off = kept.checked + 58
      kept.checked = kept.put_off
    end
  end
  return ok and columns ~= nil
end

local function clock(ms)
  local s = math.floor(ms / 1000)
  return string.format("%d:%02d", math.floor(s / 60), s % 60)
end

local function with(span, text)
  return { text = text, style = span.style }
end

-- Takes out the line before a progress bar, and moves the bar on while the song plays.
local function moved(block, spans)
  for at, span in ipairs(spans) do
    local now, long, cells, left, moving, plain =
      (span.text or ""):match("^\1bar (%d+) (%d+) (%d+) (%d) (%d) (%d)$")
    if now then
      local out = {}
      for i, one in ipairs(spans) do
        if i ~= at then out[#out + 1] = one end
      end
      if moving ~= "1" then return out end
      long, cells = tonumber(long), tonumber(cells)
      local since = rex.time.monotonic() - block.cache.drawn_at
      local ms = math.min(long, tonumber(now) + math.floor(since * 1000))
      local whole = clock(long)
      out[at] = with(out[at], string.format("%" .. #whole .. "s ", clock(ms)))
      local last = at + 1
      if cells > 0 then
        local knob = math.floor(ms * (cells - 1) / math.max(long, 1))
        local done, dot, rest = "━", "●", "─"
        if plain == "1" then done, dot, rest = "=", "O", "-" end
        out[at + 1] = with(out[at + 1], string.rep(done, knob) .. dot)
        out[at + 2] = with(out[at + 2], string.rep(rest, cells - 1 - knob))
        last = at + 3
      end
      out[last] = with(out[last], " " .. (left == "1" and "-" .. clock(long - ms) or whole))
      return out
    end
  end
  return spans
end

local FADE_MS = 1500

local function mix(one, other, part)
  local out = "#"
  for at = 2, 6, 2 do
    local a, b = tonumber(one:sub(at, at + 1), 16), tonumber(other:sub(at, at + 1), 16)
    out = out .. string.format("%02x", math.floor(a + (b - a) * part + 0.5))
  end
  return out
end

-- Colors the pane when a line asks for it: from the last cover's color to this one's, paler further
-- down. Returns how a span is styled over its row, or nothing.
local function background(block, frame, ops)
  local from, to, base, text, muted, age, left, right, upper, bottom
  for _, op in ipairs(ops) do
    local first = op.spans and op.spans[1] and op.spans[1].text or ""
    from, to, base, text, muted, age, left, right, upper, bottom =
      first:match("^\1fade (%S+) (%S+) (%S+) (%S+) (%S+) (%d+) (%d+) (%d+) (%d+) (%d+)$")
    if from then break end
  end
  if not from then return end
  left, right, upper, bottom = tonumber(left), tonumber(right), tonumber(upper), tonumber(bottom)
  local since = (rex.time.monotonic() - block.cache.drawn_at) * 1000
  local part = math.min(1, (tonumber(age) + since) / FADE_MS)
  local top = mix(from, to, part)
  if part < 1 and not block.cache.fading then
    block.cache.fading = block:after(0.1, function(self)
      self.cache.fading = nil
      self:redraw()
    end)
  end
  local rows = {}
  local function row(y)
    rows[y] = rows[y] or mix(top, base, 0.8 * (y - upper) / math.max(frame.height - 1, 1))
    return rows[y]
  end
  local blank = string.rep(" ", right - left + 1)
  for y = upper, math.min(bottom, frame.height) do
    frame:print(left, y, build_style({ bg = row(y) })(blank))
  end
  -- Names the colors, once they no longer change, for what is drawn with them to be kept.
  local settled = part >= 1 and table.concat({ top, base, text, muted, left, right, upper, bottom, frame.height }, " ")
  return function(style, x, y)
    if x < left or x > right or y < upper or y > bottom then return style end
    local out = {}
    for key, value in pairs(style or {}) do out[key] = value end
    -- The theme paints its own background everywhere: that one gives way.
    if out.bg and out.bg:lower() ~= base then return out end
    out.bg = row(y)
    if not out.fg then out.fg, out.dim = out.dim and muted or text, false end
    return out
  end, settled
end

-- Lines at the end of a frame say what it changes to later: at each coming line of the lyrics.
-- Returns the frame as it is by now, and asks to be drawn again at the next change.
local function by_now(block, ops)
  local base, changes, at = {}, {}, 1
  while at <= #ops do
    local first = ops[at].spans and ops[at].spans[1] and ops[at].spans[1].text or ""
    local ms, from, drop, count = first:match("^\1later (%d+) (%d+) (%d+) (%d+)$")
    if ms then
      local change = { ms = tonumber(ms), from = tonumber(from), drop = tonumber(drop), ops = {} }
      for n = 1, tonumber(count) do change.ops[n] = ops[at + n] end
      changes[#changes + 1] = change
      at = at + 1 + #change.ops
    else
      -- What the wheel changes is read by `panel_of`, and is no part of the frame.
      local count = first:match("^\1scroll %d+ %d+ %d+ (%d+)$")
      if count then
        at = at + 1 + tonumber(count)
      else
        if not first:match("^\1panel ") then base[#base + 1] = ops[at] end
        at = at + 1
      end
    end
  end
  local function spliced(change)
    local out = {}
    for i = 1, change.from do out[#out + 1] = base[i] end
    for _, op in ipairs(change.ops) do out[#out + 1] = op end
    for i = change.from + change.drop + 1, #base do out[#out + 1] = base[i] end
    return out
  end
  -- Where the wheel has turned it to since this frame was made.
  local turned = block.cache.scroll
  if turned and turned.of == ops and turned.change then return spliced(turned.change) end
  if #changes == 0 then return base end
  local since = (rex.time.monotonic() - block.cache.drawn_at) * 1000
  local due, coming
  for _, change in ipairs(changes) do
    if change.ms <= since then due = change else coming = coming or change.ms end
  end
  if coming then
    local turn = block.cache.drawn_at * 1000 + coming
    if block.cache.turn ~= turn then
      block.cache.turn = turn
      block:after((coming - since) / 1000 + 0.01, function(self) self:redraw() end)
    end
  end
  if not due then return base end
  return spliced(due)
end

-- A line that starts with \1 marks the cover: how many of the next lines draw it with characters,
-- the space for the picture, which cover it is and its file. It is never printed.
local function draw_ops(frame, ops, block)
  local skip = 0
  ops = by_now(block, ops or {})
  local over, colors = background(block, frame, ops)
  -- A line that stays as it is costs nothing to style again: the bar moves each second, the rest
  -- of the pane doesn't.
  if not over then colors = "plain" end
  local done = block.cache.styled
  if not done or done.colors ~= colors then
    done = { colors = colors, lines = setmetatable({}, { __mode = "k" }) }
    block.cache.styled = done
  end
  local edge, held = {}, {} -- what each row has in its first two columns, or a picture there
  local function behind(x)
    return over and function(y)
      local style = over(nil, x, y)
      return style and style.bg
    end
  end
  local function hold(op, rows)
    if op.x > 2 then return end
    for y = op.y, op.y + rows - 1 do held[y] = true end
  end
  for at_op, op in ipairs(ops or {}) do
    local spans = moved(block, op.spans or {})
    local first = spans[1] and spans[1].text or ""
    if first:sub(1, 1) == "\1" then
      local tall, wide, file = first:match("^\1thumb (%d+) (%d+) (.+)$")
      if file then
        local place =
          { x = op.x, y = op.y, width = tonumber(wide), height = tonumber(tall), back = behind(op.x) }
        if show_thumb(block, frame, file, place) then
          skip = tonumber(tall)
          hold(op, skip)
        end
      end
      -- A button or a large name. Where it has clear parts, each row shows through them the color
      -- of the line that it stands in for, which may have a tint of its own.
      local high, broad, under, art = first:match("^\1art (%d+) (%d+) (%S+) (.+)$")
      if art then
        local place = { x = op.x, y = op.y, width = tonumber(broad), height = tonumber(high) }
        if under ~= "-" then
          place.back = function(y)
            local line = ops[at_op + 1 + y - op.y]
            local style = line and line.spans and line.spans[1] and line.spans[1].style
            if over then style = over(style, op.x, y) end
            return style and style.bg or under
          end
        end
        if show_thumb(block, frame, art, place) then
          skip = tonumber(high)
          hold(op, skip)
        end
      end
      local rows, width, height, key, path = first:match("^\1cover (%d+) (%d+) ([%d:]+) (%S+) (.+)$")
      -- "20:4" is a picture 20 rows high of which the first 4 are out of view.
      local full, gone = (height or ""):match("^(%d+):(%d+)$")
      local at = path and { x = op.x, y = op.y, width = tonumber(width), height = tonumber(full or height) }
      if at then at.back = behind(op.x) end
      local function show()
        if not full then return show_cover(block, frame, path, key, at) end
        return show_rows(block, frame, path, key, at, tonumber(gone), tonumber(rows))
      end
      if at and show() then
        skip = tonumber(rows)
        hold(op, skip)
      end
    elseif skip > 0 then
      skip = skip - 1
    else
      -- Only a line that came as it is: a bar's is made anew each time.
      local keep = colors and spans == op.spans
      local rendered = keep and done.lines[op]
      if not rendered then
        rendered = {}
        for _, span in ipairs(spans) do
          local st = build_style(over and over(span.style, op.x, op.y) or span.style)
          rendered[#rendered + 1] = st and st(span.text) or span.text
        end
        if keep then done.lines[op] = rendered end
      end
      frame:print(op.x, op.y, unpack(rendered))
      local x = op.x
      for _, span in ipairs(spans) do
        for char in span.text:gmatch("[^\128-\191][\128-\191]*") do
          if x > 2 then break end
          edge[op.y] = edge[op.y] or {}
          edge[op.y][x], x = { char, span.style }, x + 1
        end
      end
    end
  end
  -- Rex's padding takes the row's color only if the first two columns are printed together, last.
  if over then
    for y = 1, frame.height do
      if not held[y] then
        local cells = {}
        for x = 1, 2 do
          local cell = edge[y] and edge[y][x] or { " " }
          cells[x] = build_style(over(cell[2], x, y) or {})(cell[1])
        end
        frame:print(1, y, unpack(cells))
      end
    end
  end
end
