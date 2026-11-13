//! The connectors against fake servers, in one binary: each file directly under `tests/` would
//! be one more binary to link. The CLI connectors keep theirs (`tests/cli.rs`): it runs again as
//! the fake CLI.

mod anthropic;
mod common;
mod images;
mod keys;
mod models;
mod openai;
mod opencode;
mod server;
