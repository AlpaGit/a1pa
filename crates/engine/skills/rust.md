---
name: rust
description: Use when writing, changing or reviewing Rust code: ownership, borrowing, allocation, cloning, shared pointers, errors, unsafe, hot paths and crate structure.
---

# Rust

Write Rust a reviewer can trust at a glance: one owner, borrows everywhere else, nothing allocated or copied without
a reason.

## Ownership and allocation
- Prefer a single owner and borrows. Reach for `&T`, `&mut T`, slices (`&[T]`, `&str`), indices, `Copy` types and
  `Cow` before owning or copying.
- Every allocation, `clone()`, `Arc` or `Rc` needs a reason. Allocation means `Vec`, `String`, `Box`, `HashMap`,
  `format!`, `to_vec`, `to_owned`, `to_string`, `collect` and anything that hides one. Leave a short comment that says
  why it is needed (shared across threads, must outlive the borrow, built once at load) and what you considered
  instead (borrow, `Copy`, slice, index, `Cow`, a reused buffer, the allocation moved out of the loop). If one of
  those is better, use it.
- A `#[derive(Clone)]` on your own type says why the type needs to be copied.
- `Arc` only to share across threads, `Rc` only to share on one thread; otherwise one owner and borrows. Write a share
  as `Arc::clone(&x)` or `Rc::clone(&x)`, never `x.clone()`, so it reads differently from a copy
  (`clippy::clone_on_ref_ptr`).
- Hot paths (per frame, per event, per message, inner loops): no allocation, no blocking call, no lock held across
  work. Reuse buffers, preallocate with `with_capacity`, move work out of the loop.

## Correctness
- No `unwrap()` or `expect()` outside tests, except for an invariant proven on the spot and commented
  `// INVARIANT: ...`.
- No `unsafe` without a `// SAFETY:` comment that justifies every condition.
- Never invent a value: an `unwrap_or_default()` or a silent fallback on data that must be there hides a bug instead
  of showing it. Keep a fallback only when the data is truly optional.
- Let types carry the domain: newtypes for ids and units instead of bare integers; an enum that a newer peer may extend
  gets an `Unknown(raw)` variant, kept and logged rather than dropped.
- Convert external data (wire, files, FFI) into domain types once, at the boundary, and reject contract violations
  there. Avoid generated getters that turn a missing or unknown value into a default without a word.
- Errors: `thiserror` in libraries, `anyhow` only in binaries. Logs through `tracing`, never `println!`.

## Structure
- Keep pure crates pure: no I/O, no clock, no globals. Time and randomness come in as parameters, which also keeps
  tests fast and deterministic.
- Respect the crate dependency direction. Platform-specific code (`#[cfg(...)]`) lives in a dedicated module, never in
  the middle of logic.
- Small, focused modules. Comments explain why, not what. No commented-out code.

## Build size and compile time
- Debug info is most of a debug build's disk and link time. Set `debug = "line-tables-only"` in `[profile.dev]`
  (backtraces keep file and line) and `debug = false` under `[profile.dev.package."*"]`: on a large GUI workspace a
  clean build with tests went from 534 s to 163 s and from 12.9 to 5.1 GB. For a stepping session, turn full debug info
  on with `CARGO_PROFILE_DEV_DEBUG=true` in a separate target dir, never in `Cargo.toml`.
- A small edit mostly pays for linking: every test binary above the changed crate relinks. On Windows MSVC, link with
  the LLD that ships with Rust (`linker = "rust-lld.exe"` under `[target.x86_64-pc-windows-msvc]` in
  `.cargo/config.toml`, so other platforms keep theirs) and check the binary's manifest and resources after the switch.
  One `tests/` binary per crate, with modules, links once instead of once per file.
- Measure `incremental` instead of assuming it. There, builds were faster without it (a one-line edit rebuilt in 18 to
  29 s instead of 30 to 51 s) and its cache was a third of the target dir, while `clippy` and `check` were faster with
  it: `incremental = false` in the profile and `CARGO_INCREMENTAL=1` for check commands gets both.
- Each feature set of a dependency is a separate build of it and of everything above it. `cargo build -p app`,
  `cargo test -p lib` and `cargo test --workspace` usually resolve different features (dev-dependencies, crates only
  one member pulls in), so alternating them rebuilds the tree and keeps every copy on disk. Run the same selection
  every time (`cargo build --workspace --all-targets`, `cargo test --workspace`, `cargo clippy --workspace
  --all-targets`) and narrow tests with a filter or `--test <name>`, not `-p`. Where `-p` must stay, unify features
  with a workspace-hack crate (`cargo hakari`). `cargo tree -e features -i <crate>` shows who turns what on.
- One target dir per checkout. A second one for parallel builds doubles disk and compile time: delete it when done.
- Cargo never removes anything from the target dir: old hashes, incremental sessions and objects from interrupted
  builds pile up. Prune what no recent build depends on, following the dependencies cargo records in `.fingerprint`,
  while holding the build lock (`<target>/debug/.cargo-lock`). Never by file age alone: an up-to-date dependency's
  `.rlib` is read by every build and never rewritten, so deleting it rebuilds everything above it.
- A no-op build compiles nothing and takes about a second. Check it, and time the wrapper scripts too: a build script
  with `rerun-if-env-changed` on a variable that differs between shells reruns every time, and loading a toolchain
  environment (`vcvars64.bat`) can cost more than the build itself.

## Before you hand back
- For every element you added or kept, ask two questions. Why is it here? A real need, not "just in case", or it goes.
  Can it be done better: simpler, faster, less code, fewer dependencies? If yes, do it now.
- `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and the tests pass. A performance claim comes with numbers
  before and after.
- On Windows, run cargo through the project's wrapper script when it has one: Git Bash's `link` can shadow the MSVC
  linker.
