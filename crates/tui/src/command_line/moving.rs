//! `hand-over` and `take-back` (`alpaa_engine::moving`): another app on this computer takes
//! a1pa's work, or gives it back. In JSON, one line each time what a1pa still does changes, so
//! that app shows it; the last line says how it ended.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_engine::command_line::args::HandOver;
use alpaa_engine::command_line::{hosted, said};
use alpaa_engine::host::{self, Claim, Front, LinkState, Who};
use alpaa_engine::moving::{self, Back, Leave, Working};
use serde_json::json;

use super::watch::{Watch, linked};
use super::{out, say};

/// How long the running a1pa is waited for, and one answer of its.
const LINK: Duration = Duration::from_secs(15);
/// How often what still works is looked at: well within the time a1pa stays held.
const LOOK: Duration = Duration::from_millis(500);
/// How long a1pa is given to quit: its turns stop in a few seconds, its files are written.
const QUIT: Duration = Duration::from_secs(60);

/// How it ended, as the last line says it.
fn ended(json: bool, state: &str, words: &str) -> i32 {
    let done = matches!(state, "moved" | "released" | "back");
    match json {
        true => out(&json!({ "state": state, "said": words })),
        false if done => say(words),
        false => tell!("{words}"),
    }
    i32::from(!done)
}

/// Another app takes the work: a1pa holds what is new until nothing works, then quits and stays
/// closed. `open`: what shows that app; `back`: what has it give the work back.
pub(super) fn hand_over(
    data: &Path,
    how: HandOver,
    (open, back): (Vec<String>, Vec<String>),
    json: bool,
) -> i32 {
    match how {
        HandOver::Cancel => return cancel(data, json),
        // The mark, whether a1pa is still letting go or not.
        HandOver::Look if moving::moved(data).is_some() => {
            return ended(json, "moved", said::moved());
        }
        HandOver::Look if !host::held(data) => {
            out(&json!({ "state": "working", "working": Working::default() }));
            return 0;
        }
        _ => {}
    }
    if moving::moved(data).is_some() && !host::held(data) {
        return ended(json, "moved", said::moved());
    }
    // No a1pa runs: the mark is put under the lock it would take.
    match host::claim(data, Who::Terminal) {
        Claim::Host(seat) => {
            return match moving::mark(data, open, back) {
                Ok(()) => {
                    drop(seat);
                    ended(json, "moved", said::moved())
                }
                Err(e) => ended(json, "failed", &e.to_string()),
            };
        }
        Claim::Moved => return ended(json, "moved", said::moved()),
        Claim::Alone => return ended(json, "failed", said::not_reached()),
        Claim::Client | Claim::Shown => {}
    }
    let (front, watch) = client(data);
    if !watch.until(LINK, |h| linked(&h.link)) {
        front.quit();
        // Copied: the version's words outlive the lock.
        let theirs = match &watch.heard().link {
            Some(LinkState::OtherBuild { theirs }) => Some(theirs.clone()),
            _ => None,
        };
        return match theirs {
            // Allocated: the line said, once.
            Some(theirs) => ended(
                json,
                "other_build",
                &said::other_build().replace("{arg}", &theirs),
            ),
            None => ended(json, "no_answer", said::not_reached()),
        };
    }
    if how == HandOver::Look {
        let working = front.working();
        front.quit();
        return match working {
            Some(working) => {
                out(&json!({ "state": "working", "working": working }));
                0
            }
            None => ended(json, "no_answer", said::not_reached()),
        };
    }
    let mut shown: Option<Working> = None;
    let mut heard = Instant::now();
    loop {
        match front.hold() {
            Some(working) => {
                heard = Instant::now();
                let rests = working.turns.is_empty()
                    && working.left_running.iter().all(|left| left.goes_on);
                let ready = how == HandOver::Now || rests;
                if json && shown.as_ref() != Some(&working) {
                    out(&json!({ "state": "waiting", "working": &working }));
                    shown = Some(working);
                }
                if ready {
                    break;
                }
            }
            None if heard.elapsed() > LINK => {
                front.quit();
                return ended(json, "no_answer", said::not_reached());
            }
            None => {}
        }
        std::thread::sleep(LOOK);
    }
    let leave = match how {
        HandOver::Now => Leave::AtOnce,
        _ => Leave::AfterWindows,
    };
    let asked = front.move_out(open, back, leave);
    if let Some(Err(why)) = asked {
        front.quit();
        return ended(json, "failed", &why);
    }
    // No answer: a1pa may have quit before it gave it. The mark and the lock say what happened.
    let start = Instant::now();
    while start.elapsed() < QUIT && (host::held(data) || moving::moved(data).is_none()) {
        std::thread::sleep(Duration::from_millis(50));
    }
    front.quit();
    match (moving::moved(data).is_some(), host::held(data)) {
        (true, false) => ended(json, "moved", said::moved()),
        // The mark stands: a1pa starts nothing more, and lets go once its windows close.
        (true, true) => ended(json, "leaving", said::still_leaving()),
        (false, _) => ended(json, "no_answer", said::not_reached()),
    }
}

/// The move is given up before a1pa quit: what it held begins at once.
fn cancel(data: &Path, json: bool) -> i32 {
    if host::held(data) && moving::moved(data).is_none() {
        release(data);
    }
    ended(json, "released", said::released())
}

/// The a1pa that runs begins again what it held.
fn release(data: &Path) {
    let (front, watch) = client(data);
    if watch.until(LINK, |h| linked(&h.link)) {
        front.release();
        // The answer to the next ask follows it: it was taken in.
        let _ = front.debug_state();
    }
    front.quit();
}

/// a1pa takes its work back. The other app gives it, once all of it is still (`went_on` names the
/// file of what went on there): typed by hand, the command has it do so, and waits. `alone`: that
/// app cannot start; a1pa goes on from what it kept, under the lock that app would hold.
pub(super) fn take_back(data: &Path, went_on: Option<PathBuf>, alone: bool, json: bool) -> i32 {
    let moved = moving::moved(data).is_some();
    let (back, _held) = match went_on {
        Some(file) => (read_back(&file), None),
        None if moved && alone => match moving::lock_work(data) {
            Some(held) => (Ok(Back::default()), Some(held)),
            None => return ended(json, "failed", said::back_held()),
        },
        None if moved => {
            return match moving::ask_back(data) {
                true => ended(json, "back", said::back()),
                false => ended(json, "failed", said::back_from_there()),
            };
        }
        None => (Ok(Back::default()), None),
    };
    if moved {
        let taken = back.and_then(|back| moving::come_back(data, back).map_err(|e| e.to_string()));
        if let Err(e) = taken {
            return ended(json, "failed", &e);
        }
        // It had not quit yet, its agents' windows still open: nothing else would free it.
        if host::held(data) {
            release(data);
        }
    }
    // Until a1pa has its folder, whoever gives the work back keeps the other app from it.
    let start = Instant::now();
    let opened = hosted::open() || hosted::start(data);
    while opened && !host::held(data) && start.elapsed() < LINK {
        std::thread::sleep(Duration::from_millis(50));
    }
    match (host::held(data), alone && moved) {
        (true, false) => ended(json, "back", said::back()),
        (true, true) => ended(json, "back", said::back_alone()),
        (false, _) => ended(json, "failed", said::not_reached()),
    }
}

fn read_back(file: &Path) -> Result<Back, String> {
    let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", file.display()))
}

fn client(data: &Path) -> (Front, Arc<Watch>) {
    alpaa_engine::logs::install(data, false);
    // Shared with the front end's sink, which tells it what the engine says.
    let watch = Arc::new(Watch::default());
    let heard = Arc::clone(&watch);
    let front = Front::client(data, move |ev| heard.hear(ev));
    (front, watch)
}
