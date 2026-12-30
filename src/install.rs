//! `rexkit-jukebox install`: the block's plugin, as rexkit-block writes it, and then changed so that
//! the cover can be a real picture. Rex's Lua can't show one, but `RexKit`'s can (`lua/rexkit.lua`,
//! MIT, see `lua/LICENSE`), by way of a helper it starts in place of the plugin: Perl on macOS and
//! Linux, the `rexkit` program on Windows. Where that isn't possible, the block draws as before.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::ui;
use rexkit_block::{BlockLuaOptions, RexBlock};
use std::{fs, path::Path, time::Duration};

/// The argument with which the changed Lua starts the program when Rex can show pictures.
pub(crate) const PICTURES: &str = "--pictures";

/// The program without a console, which is installed beside this one.
const QUIET: &str = "rexkit-jukeboxw.exe";

const KIT: &str = include_str!("../lua/rexkit.lua");

/// What rexkit-block 0.2 writes in `init.lua`, and what goes in its place.
const INIT: [(&str, &str); 1] = [(
    "  rex.plugin{\n",
    "  require(\"rexkit_jukebox.rexkit\").plugin{\n",
)];

/// The same for `block.lua`.
const BLOCK: [(&str, &str); 13] = [
    // What the background processes write shows at the next tick, up to a second later. So after
    // an event that started one, look a few times sooner: as ticks, which also ask for what the
    // answer brings, such as covers. A poll is only sent when it is due, so no request is added.
    // Not after a timed tick, or each poll would cost these looks too. Only on Windows does the
    // Lua see what was started.
    // Only the Lua knows the block's own ID, which the title of the pane needs.
    (
        "      if call.params.session_id == \"rexkit.here\" then",
        "      if call.params.block_id == \"rexkit.this\" then call.params.block_id = block.id end\n      if call.params.session_id == \"rexkit.here\" then",
    ),
    (
        "local exchange\n",
        r#"local exchange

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
"#,
    ),
    (
        "      _, failed = rex.call(\"client.action\", { action = \"rexkit_jukebox_start\", args = call.params })\n",
        "      _, failed = rex.call(\"client.action\", { action = \"rexkit_jukebox_start\", args = call.params })\n      started = true\n",
    ),
    (
        "  local reply = replies[answer]\n",
        r#"  local looked = request and request.elapsed_ms == 0
  if started and (looked or not request or request.op ~= "tick") then look_soon(block, looked) end
  local reply = replies[answer]
"#,
    ),
    // A tick with nothing new starts no program. The stamp is read before the program runs, so that
    // a change made meanwhile is not missed.
    (
        "    exchange(self, { op = \"tick\", elapsed_ms = 1000 })\n",
        "    if fresh(self) then exchange(self, { op = \"tick\", elapsed_ms = 1000 }) end\n",
    ),
    (
        "  local result, err = rex.exec(DAEMON_ARGS, {\n",
        "  local stamp = block.cache.stamp_path and rex.fs.read(block.cache.stamp_path)\n  local result, err = rex.exec(DAEMON_ARGS, {\n",
    ),
    (
        "  block.cache.ops = replies[#replies - 1].ops or {}\n",
        "  block.cache.ops = replies[#replies - 1].ops or {}\n  note_wake(block, request, stamp)\n",
    ),
    // Rex calls the mouse moving with a button held `move`, which rexkit-block drops.
    (
        "  local kind = MOUSE_KINDS[ev.kind]\n",
        "  local kind = MOUSE_KINDS[ev.kind]\n  if ev.kind == \"move\" and ev.button then kind = \"drag\" end\n",
    ),
    (
        "  for _, call in ipairs(replies[#replies].calls or {}) do\n",
        "  local started\n  for _, call in ipairs(replies[#replies].calls or {}) do\n",
    ),
    (
        "local style = rex.tui.style\n",
        "local style = rex.tui.style\nlocal kit = require(\"rexkit_jukebox.rexkit\")\n",
    ),
    // Only then does the program mark where the picture goes.
    (
        "local DAEMON_ARGS = { BINARY }\n",
        "local DAEMON_ARGS = { BINARY, os.getenv(\"REXKIT_IMAGES\") and \"--pictures\" or nil }\n",
    ),
    (
        r"local function draw_ops(frame, ops)
  for _, op in ipairs(ops or {}) do
    local rendered = {}
    for _, span in ipairs(op.spans or {}) do
      local st = build_style(span.style)
      rendered[#rendered + 1] = st and st(span.text) or span.text
    end
    frame:print(op.x, op.y, unpack(rendered))
  end
end
",
        r#"-- Shows the cover as a picture, whole and as it is. Returns false while it can't.
local function show_cover(block, frame, path, key, at)
  if block.cache.cover ~= key then
    block.cache.cover = key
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
"#,
    ),
    (
        "      draw_ops(frame, block.cache.ops)\n",
        "      draw_ops(frame, block.cache.ops, block)\n",
    ),
];

/// How the block's Lua is generated.
pub(crate) fn options() -> BlockLuaOptions {
    BlockLuaOptions::default().tick_interval(Duration::from_secs(1))
}

/// Makes each change once. Fails when rexkit-block writes something else than expected.
fn patch(lua: &str, changes: &[(&str, &str)]) -> Result<String, String> {
    changes.iter().try_fold(lua.to_owned(), |lua, (from, to)| {
        if lua.matches(from).count() == 1 {
            Ok(lua.replacen(from, to, 1))
        } else {
            Err(format!(
                "Installed without pictures: the generated Lua has changed, at `{}`.",
                from.lines().next().unwrap_or_default()
            ))
        }
    })
}

fn patch_file(file: &Path, changes: &[(&str, &str)]) -> Result<(), String> {
    let lua = fs::read_to_string(file).map_err(|err| err.to_string())?;
    fs::write(file, patch(&lua, changes)?).map_err(|err| err.to_string())
}

/// Has the Lua in `file` run `quiet` where it would run `program`.
fn run_instead(file: &Path, program: &Path, quiet: &Path) -> Result<(), String> {
    // As rexkit-block writes a path into the Lua.
    let written = |path: &Path| format!("{:?}", path.display().to_string());
    let lua = fs::read_to_string(file).map_err(|err| err.to_string())?;
    fs::write(file, lua.replace(&written(program), &written(quiet))).map_err(|err| err.to_string())
}

/// Installs the plugin in Rex's configuration directory.
pub(crate) fn install(config_dir: &Path) -> Result<String, String> {
    let spec = ui::Spotify::load().spec();
    let dir =
        rexkit_block::install(&spec, &options(), config_dir).map_err(|err| err.to_string())?;
    fs::write(dir.join("rexkit.lua"), KIT).map_err(|err| err.to_string())?;
    patch_file(&dir.join("init.lua"), &INIT)?;
    patch_file(&dir.join("block.lua"), &BLOCK)?;
    if cfg!(windows) {
        let program = std::env::current_exe().map_err(|err| err.to_string())?;
        let quiet = program.with_file_name(QUIET);
        if quiet.is_file() {
            for file in ["init.lua", "block.lua"] {
                run_instead(&dir.join(file), &program, &quiet)?;
            }
        }
    }
    Ok(format!("Installed in {}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cover, testing, thumbs};
    use rexkit_block::{generate_block_lua_with, generate_init_lua};

    #[test]
    fn changes_what_rexkit_block_generates() {
        let spec = testing::pane().spec();
        let init = patch(&generate_init_lua(&spec), &INIT).unwrap_or_default();
        assert!(init.contains("require(\"rexkit_jukebox.rexkit\").plugin{"));
        assert!(!init.contains("rex.plugin{\n"));

        let block = patch(&generate_block_lua_with(&spec, &options()), &BLOCK).unwrap_or_default();
        // The kit looks for this text to decide whether to handle pictures.
        assert!(block.contains("kit.image("));
        assert!(block.contains("draw_ops(frame, block.cache.ops, block)"));
        assert!(block.contains(PICTURES));
        assert!(block.contains(crate::ui::THIS_BLOCK));
        // Looks soon after work was started, and `started` is a variable of each event's own.
        assert!(block.contains("look_soon(block, looked)"));
        assert!(block.contains("      started = true\n"));
        // Ticks only run the program when there is something new, and the Lua moves the bar.
        assert!(block.contains("if fresh(self) then exchange(self"));
        assert!(block.contains("note_wake(block, request, stamp)"));
        assert!(block.contains(r#""^\1wake (%d+) (.+)$""#));
        assert!(block.contains(r#""^\1bar (%d+) (%d+) (%d+) (%d) (%d) (%d)$""#));
        assert!(block.contains("  local started\n  for _, call in"));
        // A drag reaches the program, and hovering doesn't.
        assert!(block.contains(r#"if ev.kind == "move" and ev.button then kind = "drag" end"#));
        // Lua reads the marker that the pane writes.
        let marker = cover::MARKER.replace('\u{1}', "\\1");
        assert!(block.contains(&format!("\"^{marker} ")));
        let marker = thumbs::MARKER.replace('\u{1}', "\\1");
        assert!(block.contains(&format!("\"^{marker} ")));
    }

    #[test]
    fn a_pane_that_shows_pictures_is_run_with_the_argument() {
        let mut pane = testing::pane();
        assert_eq!(pane.spec().daemon_args, [] as [String; 0]);
        pane.shows_pictures = true;
        assert_eq!(pane.spec().daemon_args, [PICTURES]);
    }

    #[test]
    fn the_lua_can_be_made_to_run_another_program() {
        let file = testing::dir().join("paths.lua");
        assert!(crate::store::write_bytes(&file, br#"return "C:\\a\\one.exe""#).is_ok());
        let paths = (Path::new(r"C:\a\one.exe"), Path::new(r"C:\a\two.exe"));
        assert!(run_instead(&file, paths.0, paths.1).is_ok());
        let lua = fs::read_to_string(&file).unwrap_or_default();
        assert_eq!(lua, r#"return "C:\\a\\two.exe""#);
    }

    #[test]
    fn a_change_that_has_no_place_fails() {
        for lua in ["other", "  rex.plugin{\n  rex.plugin{\n"] {
            assert!(patch(lua, &INIT).is_err_and(|err| err.contains("rex.plugin{")));
        }
    }

    #[test]
    fn writes_the_plugin_and_its_kit() {
        let config = testing::dir().join("config");
        // Twice, as after an update.
        assert!(install(&config).is_ok());
        assert!(install(&config).is_ok());
        let dir = config.join("rexkit_jukebox");
        let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap_or_default();
        assert_eq!(read("rexkit.lua"), KIT);
        assert!(read("init.lua").contains(".plugin{"));
        assert!(read("block.lua").contains("local kit = require"));
        // A file where the plugin's folder should be.
        let taken = testing::dir().join("taken");
        assert!(crate::store::write(&taken, &1).is_ok());
        assert!(install(&taken).is_err());
    }
}
