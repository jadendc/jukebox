# Notes for coding agents

Jukebox is a Spotify client block for Rex, in Rust. `README.md` says what it does, `CONTRIBUTING.md` how changes are made.

## Layout

- `src/api/`: requests to Spotify's Web API. All of them go through `exchange` in `mod.rs`.
- `src/ui/`: what the pane shows and does. Each event runs the program anew.
- `src/background.rs`: slow work, in a process of its own.
- `src/store.rs`: the files that processes share.
- `src/install.rs`, `lua/`: the block's Lua. It patches what rexkit-block generates, and a test fails when that changes.
- `src/testing.rs`: stands in for Spotify and the system in tests.

## Rules

- Check with `cargo test`, `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check`. Line coverage stays at 90% or more.
- Add no request to Spotify that isn't needed.
- Never print or log tokens or keys.
- Comments say why, not what.
- Conventional commits.
