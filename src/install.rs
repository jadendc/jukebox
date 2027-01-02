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

/// When to run the program again. Goes after `local exchange`.
const WAKE: &str = include_str!("../lua/wake.lua");
/// `draw_ops` with pictures and a moving progress bar, in place of rexkit-block's.
const DRAW: &str = include_str!("../lua/draw.lua");
const KIT: &str = include_str!("../lua/rexkit.lua");

/// What rexkit-block 0.2 writes in `init.lua`, and what goes in its place.
const INIT: [(&str, &str); 1] = [(
    "  rex.plugin{\n",
    "  require(\"rexkit_jukebox.rexkit\").plugin{\n",
)];

/// The same for `block.lua`.
const BLOCK: [(&str, &str); 15] = [
    // A key or a click is for what is on screen, so the turns that wait go first.
    (
        "    exchange(block, { op = \"key\", event = key_event(ev) })\n",
        "    turn(block)\n    exchange(block, { op = \"key\", event = key_event(ev) })\n",
    ),
    // The turns of the wheel that wait go before the last of them.
    (
        "  if before then lines[#lines + 1] = before end\n",
        "  for _, line in ipairs(type(before) == \"table\" and before or { before }) do lines[#lines + 1] = line end\n",
    ),
    (
        "      if event then exchange(block, { op = \"mouse\", event = event }) end\n",
        "      if event and ev.kind == \"wheel\" then\n        scrolled(block, event)\n      elseif event and event.kind == \"drag\" then\n        dragged(block, event)\n      elseif event then\n        turn(block)\n        exchange(block, { op = \"mouse\", event = event })\n      end\n",
    ),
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
        WAKE,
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
    // Each run leaves its whole reply behind as garbage. Cleared at once, Rex's Lua process holds
    // about 9 MB less.
    (
        "  block.cache.ops = replies[#replies - 1].ops or {}\n",
        "  block.cache.ops = replies[#replies - 1].ops or {}\n  note_wake(block, request, stamp)\n  if collectgarbage then collectgarbage() end\n",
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
        DRAW,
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
    fn what_is_installed_is_lua_that_loads() {
        // A method named after a word of Lua's, such as `repeat`, keeps Rex from loading the block.
        let spec = testing::pane().spec();
        let lua = mlua::Lua::new();
        for (name, text) in [
            (
                "init.lua",
                patch(&generate_init_lua(&spec), &INIT).unwrap_or_default(),
            ),
            (
                "block.lua",
                patch(&generate_block_lua_with(&spec, &options()), &BLOCK).unwrap_or_default(),
            ),
            ("rexkit.lua", KIT.to_owned()),
        ] {
            let loaded = lua.load(text).set_name(name).into_function();
            assert!(loaded.is_ok(), "{name}: {:?}", loaded.err());
        }
    }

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
        assert!(block.contains("collectgarbage()"));
        assert!(block.contains(r#""^\1wake (%d+) (.+)$""#));
        assert!(block.contains(r#""^\1bar (%d+) (%d+) (%d+) (%d) (%d) (%d)$""#));
        assert!(block.contains("  local started\n  for _, call in"));
        // A drag reaches the program, and hovering doesn't.
        assert!(block.contains(r#"if ev.kind == "move" and ev.button then kind = "drag" end"#));
        let later = crate::ui::LATER.replace('\u{1}', "\\1");
        assert!(block.contains(&later), "{later}");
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
