-- Shows the cover as a picture, whole and as it is. Returns false while it can't.
local function show_cover(block, frame, path, key, at)
  -- By file, as the song's cover and an artist's photo may both show.
  block.cache.covers = block.cache.covers or {}
  if block.cache.covers[path] ~= key then
    block.cache.covers[path] = key
    -- Each cover is written to the same file, so forget the last one's and look again now.
    local kept = block.cache.rexkit_images and block.cache.rexkit_images[path]
    if kept then kept.lines, kept.width, kept.key, kept.error = nil, nil, nil, nil end
  end
  -- A smaller picture in a small pane, not a cut one.
  at.width = math.min(at.width, frame.width - at.x + 1)
  at.height = math.min(at.height, frame.height - at.y + 1)
  local ok, columns = pcall(function() return kit.image(block, frame, path, at) end)
  return ok and columns ~= nil
end

-- The same for a small cover, which has a file of its own that never changes.
local function show_thumb(block, frame, path, at)
  local ok, columns = pcall(function() return kit.image(block, frame, path, at) end)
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

-- A line that starts with \1 marks the cover: how many of the next lines draw it with characters,
-- the space for the picture, which cover it is and its file. It is never printed.
local function draw_ops(frame, ops, block)
  local skip = 0
  for _, op in ipairs(ops or {}) do
    local spans = moved(block, op.spans or {})
    local first = spans[1] and spans[1].text or ""
    if first:sub(1, 1) == "\1" then
      local tall, wide, file = first:match("^\1thumb (%d+) (%d+) (.+)$")
      if file then
        local place = { x = op.x, y = op.y, width = tonumber(wide), height = tonumber(tall) }
        if show_thumb(block, frame, file, place) then skip = tonumber(tall) end
      end
      local rows, width, height, key, path = first:match("^\1cover (%d+) (%d+) (%d+) (%S+) (.+)$")
      local at = path and { x = op.x, y = op.y, width = tonumber(width), height = tonumber(height) }
      if at and show_cover(block, frame, path, key, at) then skip = tonumber(rows) end
    elseif skip > 0 then
      skip = skip - 1
    else
      local rendered = {}
      for _, span in ipairs(spans) do
        local st = build_style(span.style)
        rendered[#rendered + 1] = st and st(span.text) or span.text
      end
      frame:print(op.x, op.y, unpack(rendered))
    end
  end
end
