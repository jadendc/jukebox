# Contributing to Jukebox

Fork the repository, make a branch, and open a pull request against `main`. A pull request is merged by a code owner once the checks pass.

## Before you open one

- For a larger change, open an issue first.
- Keep it to one change, with tests.
- Say what changed for users under "Unreleased" in [CHANGELOG.md](CHANGELOG.md).
- Run the checks:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

`./coverage.sh` (Windows: `./coverage.ps1`) fails when tests cover less than 90% of the lines. It needs [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov).

`cargo test` also runs the tests of `lua/draw.lua` and `lua/wake.lua` (`tests/lua/`), and fails when they run less than 95% of either file's lines. `cargo test --test lua -- --nocapture` shows which. `lua/rexkit.lua` is RexKit's, so it isn't tested here.

## What to keep in mind

- Little CPU and memory: the block runs a program for each event.
- Spotify limits how often it may be asked. Don't add requests without a need.
- Tests answer in place of Spotify (`src/testing.rs`). No test needs an account.
- Rust 1.88 or later, and no `unsafe`.
- Use [conventional commits](https://www.conventionalcommits.org).

## Releases

For maintainers. Under Actions, run **Release** on `main` and pick patch, minor or major. It moves the "Unreleased" notes under the new version on a `release/` branch. Open its pull request from the run's summary. Once that is merged, the version is tagged and published with those notes.

Using AI tools is fine if you understand what you submit. See [AI_POLICY.md](AI_POLICY.md).
