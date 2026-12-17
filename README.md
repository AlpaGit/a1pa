# a1pa

A native desktop AI chat client, written in Rust with [GPUI](https://www.gpui.rs/), the UI framework of Zed.
Calm, fast, local-first: your conversations stay on your machine, and nothing is sent anywhere but to the
providers you choose.

## What it does

- **Your accounts and keys, side by side.** A ChatGPT account, the OpenAI API, a Claude account, the Anthropic
  API, Google accounts, and coding agents over the Agent Client Protocol. Several accounts per provider, switched
  in one gesture, with their usage visible at a glance and an optional automatic switch past a threshold.
- **A memory that never forgets.** Every message is kept in an append-only journal on disk, compact and
  checksummed. Agents resume their own sessions; a model reads older messages on demand, whole, through a paged
  `recall` tool. Nothing is summarized behind your back.
- **Coding agents at work in your folders.** Claude Code, Codex and ACP agents run in the conversation's folders,
  their steps folded into one calm line, each file change shown under the call that made it.
- **Branches and forks.** Editing or regenerating a message branches the conversation; any conversation can be
  forked, by you or by its agent, and a fork reads its past from the original instead of copying it.
- **Orchestration.** Agents can start sub-conversations, fork themselves, schedule tasks, wake up later, work
  through shared work lists and talk in rooms.
- **Git built in.** Branch, changes and sync state in the title bar; pull, commit, push, conflict resolution and
  pull requests from a side panel.
- **Three interfaces, one engine.** The window, a terminal version (`a1pa-tui`, also a scriptable command line)
  and a phone page paired through an end-to-end encrypted relay, all live on the same conversations.
- **Local dictation**, a shared browser for you and your agents, full-text search across every message, and a
  storage format measured byte by byte.

## Install

Builds are published on the [Releases page](https://github.com/AlpaGit/a1pa/releases):

- `dev`: a pre-release rebuilt from every push to `main`.
- `v*` tags: regular releases.

Each release holds a Windows installer (`a1pa-<version>-windows-x64-setup.exe`, no administrator rights needed),
a portable Windows zip, a Linux archive, and `SHA256SUMS.txt`.

Once installed, a1pa checks the public releases now and then, downloads a newer version in the background,
verifies its checksum and offers to restart into it. This can be turned off in Settings, About.

## Build from source

Requirements: the Rust toolchain pinned in `rust-toolchain.toml` (1.95.0), CMake (for the dictation engine), and
on Linux the ALSA headers.

On Windows, run cargo through the project's wrapper, which loads the MSVC environment (Git Bash's `link` would
otherwise shadow the MSVC linker):

```powershell
powershell -File tools/cargo.ps1 build --release --workspace --bins
powershell -File tools/install.ps1          # builds, then installs for the current user
```

On Linux and macOS:

```sh
cargo build --release --workspace --bins
```

The binaries are `a1pa` (the window) and `a1pa-tui` (the terminal version and command line).

Checks, as the CI runs them:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Layout

| Crate | Role |
|---|---|
| `core` | Shared types: messages, models, capabilities, the `Provider` trait. Pure Rust, no I/O. |
| `memory` | The journal, its index, branches and storage upkeep. |
| `connectors` | One `Provider` per kind of connector (APIs and official CLIs). |
| `git` | The git repository of a conversation's folder, through the installed `git`. |
| `engine` | Conversations, turns, tools, usage, settings, the local host shared by every interface. |
| `ui` | The design system: theme tokens and primitive components on GPUI. |
| `app` | The window. |
| `tui` | The terminal version. |
| `relay` | The phone relay and its end-to-end encryption. |

## Documentation

The project's rules and specifications are written in French:

- [`AGENTS.md`](AGENTS.md): the product, its principles and the rules of work.
- [`docs/MEMORY.md`](docs/MEMORY.md): the journal, sessions and turns.
- [`docs/STORAGE.md`](docs/STORAGE.md): the on-disk format and its measurements.
- [`docs/CONNECTORS.md`](docs/CONNECTORS.md): providers, accounts, coding agents.
- [`docs/INTERFACE.md`](docs/INTERFACE.md): the window, the terminal and their shared behaviors.
- [`docs/GIT.md`](docs/GIT.md), [`docs/MOBILE.md`](docs/MOBILE.md), [`docs/PYTHON.md`](docs/PYTHON.md).
- [`docs/DECISIONS.md`](docs/DECISIONS.md): every structural decision and its reason.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your
option. Unless you explicitly state otherwise, any contribution you submit for inclusion in a1pa, as defined in the
Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.
