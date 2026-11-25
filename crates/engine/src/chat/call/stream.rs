//! What streams out of a call as it runs (`on_event`): words and thoughts to the interfaces,
//! entries to the log, usage to the tally, plan windows and retries to the turn's state.

use std::sync::Arc;

use alpaa_core::{Event, Kind, Pick, Usage};
use alpaa_memory::NewMsg;
use alpaa_memory::text::clip_output;

use crate::chat::turns::log_entries;
use crate::chat::{Chat, TurnState};
use crate::conversations::now_ms;
use crate::limits::Told;
use crate::{EngineEvent, Inner};

/// What a call told so far.
#[derive(Default)]
pub(super) struct Seen {
    /// It logged an entry: asking it again would do what it did twice.
    pub(super) logged: bool,
    /// It showed words: asking it again would show them twice.
    pub(super) streamed: bool,
    /// It is retrying after an outage: the waiting state ends when it streams again.
    pub(super) retrying: bool,
    /// The plan windows it told.
    pub(super) told: Vec<Told>,
    /// The context of its last request, in tokens (what it read and wrote of its prefix).
    pub(super) context: u64,
    /// What its provider counted for its first request and its last (`context`).
    first: Option<Usage>,
    last: Option<Usage>,
    pub(super) traffic: alpaa_core::Traffic,
    /// The speed its provider said it ran at (None: not told), and why when slower than asked:
    /// it prices the usage that follows, and is said again only when it changes.
    pub(super) ran: Option<(Option<String>, Option<String>)>,
    /// The agent's own list as it told it last: told again only when it changes.
    todos: Option<Vec<alpaa_core::Todo>>,
}

impl Seen {
    /// What its provider counted for its first request and its last, once it counted.
    pub(super) fn counts(&self) -> Option<(&Usage, &Usage, alpaa_core::Traffic)> {
        Some((self.first.as_ref()?, self.last.as_ref()?, self.traffic))
    }
}

/// What streams out of a call.
pub(super) fn on_event(
    inner: &Arc<Inner>,
    chat: &Arc<Chat>,
    pick: &Pick,
    ev: Event,
    seen: &mut Seen,
) {
    let id = chat.id.clone();
    let retrying = &mut seen.retrying;
    match ev {
        Event::Text(text) | Event::Thought(text) if text.is_empty() => {}
        Event::Text(text) => {
            running_again(inner, &id, retrying);
            seen.streamed = true;
            inner.emit(EngineEvent::Delta {
                id,
                thought: false,
                text,
            });
        }
        Event::Thought(text) => {
            running_again(inner, &id, retrying);
            inner.emit(EngineEvent::Delta {
                id,
                thought: true,
                text,
            });
        }
        Event::Entry { kind, text } => {
            if kind == Kind::Echo {
                inner.browser_discover(&chat.id, &text);
            }
            running_again(inner, &id, retrying);
            seen.logged = true;
            let mut msg = NewMsg::new(kind, text);
            if kind == Kind::Echo {
                // The journal keeps no path of this machine's: a kept file as a message names it;
                // an image a1pa made, in the record's images too (docs/MEMORY.md §7.14).
                let named = inner.files.shrink(&msg.text);
                msg.images = crate::image_gen::kept_ids(&named);
                msg.text = clip_output(&named);
            }
            log_entries(inner, chat, vec![msg]);
        }
        Event::Usage(u) => {
            seen.traffic.see(u);
            seen.context = u.prefix();
            seen.first.get_or_insert(u);
            seen.last = Some(u);
            // At the speed it ran at, when its provider said (a fast request served at the
            // normal speed costs the normal price).
            let speed = match &seen.ran {
                Some((ran, _)) => ran.as_deref(),
                None => pick.speed.as_deref(),
            };
            let micros = inner.cost_at(pick, speed, &u);
            let about = crate::tally::About {
                conversation: Some(&chat.id),
                purpose: crate::tally::Purpose::Turn,
            };
            inner.count(pick, speed, u, micros, about);
            inner.save_usage();
            inner.emit_connectors();
        }
        Event::Speed { ran, why } => {
            let told = (ran, why);
            if seen.ran.as_ref() != Some(&told) {
                if pick.speed.is_some() || told.0.is_some() {
                    inner.emit(EngineEvent::SpeedRan {
                        id: id.clone(),
                        // Cloned: the pick stays the call's; the event goes to every interface.
                        asked: pick.speed.clone(),
                        ran: told.0.clone(),
                        why: told.1.clone(),
                    });
                }
                seen.ran = Some(told);
            }
        }
        Event::Window {
            name,
            used,
            resets_in,
        } => {
            if inner.told_window(pick, &name, used, resets_in, &mut seen.told) {
                inner.save_usage();
                inner.emit_connectors();
            }
        }
        // The agent's own list, as it stands: to the interfaces, its words as they show words,
        // once per change (an agent tells the same plan again and again).
        Event::Todos(todos) => {
            // Compared as the agent said it: a plan told again as it was costs nothing more.
            if seen.todos.as_ref() != Some(&todos) {
                chat.todos_told
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                // Allocated: the words as the interfaces show words, once per change; the call
                // keeps the list as the agent said it.
                let shown = todos
                    .iter()
                    .map(|t| alpaa_core::Todo {
                        text: crate::words::plain(&t.text),
                        state: t.state,
                        doing: t.doing.as_deref().map(crate::words::plain),
                    })
                    .collect();
                seen.todos = Some(todos);
                inner.emit(EngineEvent::Todos { id, todos: shown });
            }
        }
        Event::Retry { why, wait_ms } => {
            *retrying = true;
            inner.emit(EngineEvent::Restream { id: id.clone() });
            inner.turn_state(
                &id,
                TurnState::Waiting {
                    why,
                    until: Some(now_ms() + i64::try_from(wait_ms).unwrap_or(i64::MAX / 2)),
                    limit: false,
                    in_call: true,
                    folder: None,
                },
            );
        }
    }
}

/// The call streams again after a retry: the waiting state ends.
fn running_again(inner: &Inner, id: &str, retrying: &mut bool) {
    if std::mem::take(retrying) {
        inner.turn_state(id, TurnState::Running);
    }
}
