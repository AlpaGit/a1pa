//! a1pa in a terminal: the same engine, data and settings as the window (AGENTS.md §6: tui
//! depends on engine and core). The screen's state (`app`) only talks to the engine through a
//! `Port`, and the screen (`view`) is drawn from that state alone, so every screen is testable
//! without a terminal or an engine.

pub mod app;
pub mod composer;
pub mod inline;
pub mod items;
pub mod look;
pub mod markdown;
pub mod port;
pub mod replies;
pub mod term;
pub mod texts;
pub mod theme;
pub mod view;
pub mod wrap;
