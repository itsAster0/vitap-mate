# Contributing

Pull requests for new features, bug fixes, security fixes and docs are welcome. Report a vulnerability privately as [SECURITY.md](SECURITY.md) describes, not in an issue.

## Setup

1. Install [mise](https://mise.jdx.dev), Rust (rustup installs the pinned nightly and `rust-src` from `rust/rust-toolchain.toml`), `boltffi_cli` (`cargo install boltffi_cli --version 0.32.1 --locked`), and the Android SDK and NDK.
2. Run `mise install`.
3. Run `mise run rust-android`.
4. Run `./kotlin build`.
5. Run `./kotlin test` (runs `core`, `design` and `features` tests), or `mise run check` for everything CI runs. `mise run check-changed` runs only the checks for the parts you changed.

The Development section of the [README](README.md) shows how to run the app on an emulator or a phone.

## Where code goes

Each screen is its own module in `features/<name>/` and depends only on `design`. A feature never imports another one; shared UI goes in `design/`, Android home-screen widgets in `widgets/`, and shared data and host ports in `core/`. Domain logic and calculations live in Rust: a new VTOP read page adds a parser, machine and `PageSpec` in `rust/vtop-proto` (`src/spec.rs`), pure calculations/view models in `rust/vtop-analytics`, cached/fetch methods in `rust/vmate-core` (`src/pages/` and `src/sync/watch.rs`), and typed BoltFFI exports in `rust/vmate-ffi` (`src/pages.rs`); `vtop-client` runs every spec via `VtopClient::fetch`, so a read page needs nothing in `vtop-client` or `vtop-engine`. `AGENTS.md` has the full table, and `rust/ARCHITECTURE.md` explains the 13 Rust crates, invariants and the server.

## Pull requests

- Keep one change per pull request, with a small diff.
- Keep the look of the app the same unless the change is about the look. Use Material 3 Expressive components and theme colours.
- For a bug, write the steps that show it.
- Test on an emulator or a phone, not only with a build, and say what you tested.
- Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo deny check` in `rust/` (or `mise run check-rust`) when you change Rust.
- Never log cookies, passwords, OTPs, CSRF tokens or keys.
- Write commit messages as Conventional Commits (`feat:`, `fix:`, `docs:`), with a subject under 72 characters.
