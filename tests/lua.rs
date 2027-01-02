//! Tests of Jukebox's own Lua in `lua/`, run in Lua 5.1 as Rex's is, with Rex and the system stood in
//! for by `tests/lua/support.lua`. It also measures which lines ran, since `cargo llvm-cov` only sees
//! the Rust.

// A broken harness should stop the test where it broke.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use mlua::{Function, HookTriggers, Lua, Table, VmState};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// The least share of each file's lines that the tests have to run.
const LEAST: f64 = 95.0;

// `rexkit.lua` is RexKit's, copied unchanged, so it is tested there and not here.
const FILES: [(&str, &str); 2] = [
    ("draw.lua", include_str!("../lua/draw.lua")),
    ("wake.lua", include_str!("../lua/wake.lua")),
];

const SUPPORT: &str = include_str!("lua/support.lua");

const SPECS: [(&str, &str); 2] = [
    ("draw", include_str!("lua/draw_spec.lua")),
    ("wake", include_str!("lua/wake_spec.lua")),
];

type Hits = Arc<Mutex<BTreeMap<String, BTreeSet<usize>>>>;

/// A new Lua with the stand-ins and one file of tests, which records the lines of `lua/` that run.
fn load(spec: (&str, &str), hits: &Hits) -> mlua::Result<Lua> {
    let lua = Lua::new();
    let seen = Arc::clone(hits);
    lua.set_hook(HookTriggers::EVERY_LINE, move |_, debug| {
        let source = debug.source().source.map(std::borrow::Cow::into_owned);
        let file = source
            .as_deref()
            .and_then(|name| name.strip_prefix("@lua/"));
        if let (Some(file), Some(line), Ok(mut seen)) = (file, debug.current_line(), seen.lock()) {
            seen.entry(file.to_owned()).or_default().insert(line);
        }
        Ok(VmState::Continue)
    })?;
    // `source(name, more)` compiles a file of `lua/`, with `more` after it to hand out its locals.
    let source = lua.create_function(|lua, (name, more): (String, Option<String>)| {
        let text = FILES
            .iter()
            .find(|(file, _)| *file == name)
            .map(|(_, text)| *text)
            .ok_or_else(|| mlua::Error::runtime(format!("no such file: {name}")))?;
        let chunk = format!("{text}\n{}", more.unwrap_or_default());
        lua.load(chunk)
            .set_name(format!("@lua/{name}"))
            .into_function()
    })?;
    lua.globals().set("source", source)?;
    lua.load(SUPPORT).set_name("@support.lua").exec()?;
    lua.load(spec.1)
        .set_name(format!("@{}_spec.lua", spec.0))
        .exec()?;
    Ok(lua)
}

/// The lines that have code, read from the compiled chunk: Lua 5.1 keeps the line of each
/// instruction, for every function in the file.
struct Dump<'a> {
    bytes: &'a [u8],
    int: usize,
    size: usize,
    instruction: usize,
    number: usize,
}

impl<'a> Dump<'a> {
    fn take(&mut self, count: usize) -> &'a [u8] {
        let (head, rest) = self.bytes.split_at(count);
        self.bytes = rest;
        head
    }

    fn read(&mut self, width: usize) -> usize {
        let mut value = [0; 8];
        value[..width].copy_from_slice(self.take(width));
        usize::try_from(u64::from_le_bytes(value)).unwrap()
    }

    fn int(&mut self) -> usize {
        self.read(self.int)
    }

    fn string(&mut self) {
        let length = self.read(self.size);
        self.take(length);
    }

    fn function(&mut self, lines: &mut BTreeSet<usize>) {
        self.string();
        self.take(2 * self.int + 4);
        let code = self.int();
        self.take(code * self.instruction);
        for _ in 0..self.int() {
            match self.take(1)[0] {
                1 => {
                    self.take(1);
                }
                3 => {
                    self.take(self.number);
                }
                4 => self.string(),
                _ => {}
            }
        }
        for _ in 0..self.int() {
            self.function(lines);
        }
        for _ in 0..self.int() {
            lines.insert(self.int());
        }
        for _ in 0..self.int() {
            self.string();
            self.take(2 * self.int);
        }
        for _ in 0..self.int() {
            self.string();
        }
    }
}

/// The lines of a file that a test could run. A line that only closes a block is left out: Lua
/// gives a function's last `end` a return of its own, which nothing reaches after a `return`.
fn lines_with_code(text: &str) -> BTreeSet<usize> {
    let lua = Lua::new();
    let chunk: Function = lua.load(text).into_function().unwrap();
    let dump = chunk.dump(false);
    let mut reader = Dump {
        bytes: &dump[12..],
        int: dump[7].into(),
        size: dump[8].into(),
        instruction: dump[9].into(),
        number: dump[10].into(),
    };
    let mut lines = BTreeSet::new();
    reader.function(&mut lines);
    let text: Vec<&str> = text.lines().collect();
    lines.retain(|&line| {
        let line = text
            .get(line.wrapping_sub(1))
            .map_or("", |line| line.trim());
        !matches!(line, "" | "end" | "end)" | "end," | "}" | "})" | "},")
    });
    lines
}

#[test]
fn the_lua_works_and_is_covered() {
    let hits = Hits::default();
    let mut failed = Vec::new();
    let mut ran = 0;
    for spec in SPECS {
        let count: usize = load(spec, &hits)
            .and_then(|lua| lua.globals().get::<Table>("TESTS")?.len())
            .map_or_else(|err| panic!("{}: {err}", spec.0), |n| n.try_into().unwrap());
        for index in 1..=count {
            // Each test gets a Lua of its own, so that none sees what another left behind.
            let lua = load(spec, &hits).unwrap();
            let test: Table = lua
                .globals()
                .get::<Table>("TESTS")
                .unwrap()
                .get(index)
                .unwrap();
            let name: String = test.get("name").unwrap();
            if let Err(err) = test.get::<Function>("run").unwrap().call::<()>(()) {
                failed.push(format!("{}: {name}\n{err}", spec.0));
            }
            ran += 1;
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {ran} Lua tests failed:\n\n{}",
        failed.len(),
        failed.join("\n\n")
    );

    let hits = hits.lock().unwrap().clone();
    let mut short = Vec::new();
    println!("{ran} Lua tests. Lines run:");
    for (file, text) in FILES {
        let lines = lines_with_code(text);
        let seen = hits.get(file).cloned().unwrap_or_default();
        let missed: Vec<String> = lines.difference(&seen).map(ToString::to_string).collect();
        let covered = lines.len() - missed.len();
        #[allow(clippy::cast_precision_loss)]
        let percent = 100.0 * covered as f64 / lines.len() as f64;
        println!(
            "  {file:12} {percent:6.2}% ({covered}/{}), missed: {}",
            lines.len(),
            missed.join(" ")
        );
        if percent < LEAST {
            short.push(file);
        }
    }
    assert!(
        short.is_empty(),
        "under {LEAST}% covered: {short:?}. Run with --nocapture to see the lines."
    );
}
