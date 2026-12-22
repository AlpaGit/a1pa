//! What the models read of wake-ups, in English, written once: the two tools (fixed from every
//! conversation's first turn on), their answers, and the message a wake-up brings back, kind
//! `work`, starting "[Wake name]" (docs/MEMORY.md §7.5).

use std::sync::Arc;

use alpaa_core::ToolSpec;
use serde_json::{Value, json};

use super::{Asked, Every, Refused, Wake};
use crate::Inner;

pub const SET: &str = "set_wake";
pub const REMOVE: &str = "remove_wake";

/// Whether `name` is one of these tools.
pub fn is_ours(name: &str) -> bool {
    matches!(name, SET | REMOVE)
}

/// The tools, in a fixed order: the same bytes in every prefix (docs/MEMORY.md §6).
pub fn specs() -> Vec<ToolSpec> {
    // Allocated: the list, once per call that lists the tools.
    vec![
        ToolSpec {
            name: SET.into(),
            description: "Wake this chat up later on its own: at each time of the cadence, your instruction comes back to you as a message starting \"[Wake name]\" that opens a turn. One due while you work waits for your turn's end, and never piles up. Use it to watch a build or a CI until it passes, or to move a long job on by small steps; end your turn meanwhile. Setting a name again replaces that wake-up.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "name": { "type": "string", "description": "A short name for it." },
                    "every": { "type": "string", "description": "10m, 2h, 1d, or a cron line of five fields (minute hour day month weekday) in local time." },
                    "instruction": { "type": "string", "description": "What to do at each wake-up, written to stand on its own." },
                    "runs": { "type": "integer", "minimum": 1, "description": "How many times at most." },
                    "until": { "type": "string", "description": "No wake-up after this local time: HH:MM (the next one), or YYYY-MM-DD HH:MM." }
                },
                "required": ["name", "every", "instruction"]
            }),
        },
        ToolSpec {
            name: REMOVE.into(),
            description: "Remove one of this chat's wake-ups by its name.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "name": { "type": "string" } },
                "required": ["name"]
            }),
        },
    ]
}

/// The pieces of the message a wake-up brings back, as the interfaces read it
/// (`subchats::said::read`): `HEAD`, its name, `DUE`, its cadence, `INSTRUCTION`, its words.
pub(crate) const HEAD: &str = "[Wake ";
pub(crate) const DUE: &str = "] This chat's wake-up is due (";
pub(crate) const INSTRUCTION: &str = "). Its instruction:\n\n";

/// The message wake-up `w` brings back, as it is logged.
pub fn message(w: &Wake) -> String {
    // Allocated: a few words, once per run.
    let left = match w.left {
        Some(0 | 1) => ", the last one".to_string(),
        Some(n) => format!(", {} more after this one", n - 1),
        None => String::new(),
    };
    // Allocated: the logged text, once per run.
    format!(
        "{HEAD}{}{DUE}{}{left}{INSTRUCTION}{}",
        w.name,
        cadence_words(&w.every),
        w.text
    )
}

/// A cadence in English words.
pub(crate) fn cadence_words(every: &Every) -> String {
    // Allocated: a few words, once per message or answer.
    match every {
        Every::Minutes(m) if m % (60 * 24) == 0 => match m / (60 * 24) {
            1 => "every day".into(),
            d => format!("every {d} days"),
        },
        Every::Minutes(m) if m % 60 == 0 => match m / 60 {
            1 => "every hour".into(),
            h => format!("every {h} hours"),
        },
        Every::Minutes(1) => "every minute".into(),
        Every::Minutes(m) => format!("every {m} minutes"),
        Every::Cron(line) => format!("cron {line}"),
    }
}

/// A local time in a model's words, `YYYY-MM-DD HH:MM`.
pub(crate) fn local_words(at: i64) -> String {
    use super::cadence::Zone as _;
    super::cadence::System
        .local(at)
        .format("%Y-%m-%d %H:%M")
        .to_string()
}

/// Reads the end a model gave: `HH:MM` (the next such time), or `YYYY-MM-DD HH:MM`, local.
fn until_of(text: &str, now: i64) -> Option<i64> {
    use super::cadence::Zone as _;
    let zone = super::cadence::System;
    let t = text.trim();
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M") {
        return zone.utc(dt);
    }
    let time = chrono::NaiveTime::parse_from_str(t, "%H:%M").ok()?;
    let today = zone.local(now).date();
    // Past today, or in the hour the clock skips today: tomorrow's.
    match zone.utc(today.and_time(time)) {
        Some(at) if at > now => Some(at),
        _ => zone.utc(today.succ_opt()?.and_time(time)),
    }
}

/// The count a model gave: a whole number above zero, as a number or in a string (`2`, `2.0`,
/// `"2"`); None when there is none; Err for one that is no such count.
pub(crate) fn runs_of(input: &Value) -> Result<Option<u32>, ()> {
    let n = match input.get("runs") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(s)) => s.trim().parse::<f64>().map_err(|_| ())?,
        Some(v) => v.as_f64().ok_or(())?,
    };
    if n >= 1.0 && n.fract() == 0.0 && n <= f64::from(u32::MAX) {
        // INVARIANT: a whole number from 1 to u32::MAX, checked just above.
        Ok(Some(n as u32))
    } else {
        Err(())
    }
}

impl Inner {
    /// Tool `name`, called by conversation `id`'s agent with `input`: what it answers. A misuse
    /// answers how to call it, never an error the model can't act on.
    pub(crate) fn wake_tool(self: &Arc<Self>, id: &str, name: &str, input: &Value) -> String {
        let field = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
        match name {
            REMOVE => match field("name").trim() {
                "" => self.no_wake(id, "remove_wake takes a name"),
                name => match self.remove_wake(id, name) {
                    Some(_) => "Removed.".into(),
                    // Allocated: the answer's head, once per call.
                    None => self.no_wake(id, &format!("No wake-up {name}")),
                },
            },
            _ => {
                let now = crate::conversations::now_ms();
                const UNTIL: &str = "until takes HH:MM or YYYY-MM-DD HH:MM, in local time.";
                let until = match input.get("until") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(t)) if t.trim().is_empty() => None,
                    Some(Value::String(t)) => match until_of(t.trim(), now) {
                        Some(u) => Some(u),
                        None => return UNTIL.into(),
                    },
                    Some(_) => return UNTIL.into(),
                };
                let Ok(runs) = runs_of(input) else {
                    return "runs takes a whole number from 1, or leave it out for no count."
                        .into();
                };
                let asked = Asked {
                    name: field("name"),
                    every: field("every"),
                    text: field("instruction"),
                    runs,
                    until,
                };
                match self.set_wake(id, &asked, super::Setter::Agent) {
                    // The user paused the one it replaces: it stays so, and the agent knows.
                    Ok(w) if w.paused => format!(
                        "Wake-up \"{}\" set, {}, but it stays paused: the user paused it, and it comes back only once they resume it.",
                        w.name,
                        cadence_words(&w.every),
                    ),
                    Ok(w) => format!(
                        "Wake-up \"{}\" set, {}; the next at {}. Its instruction comes back to you as a message starting \"[Wake {}]\": end your turn meanwhile.",
                        w.name,
                        cadence_words(&w.every),
                        local_words(w.next),
                        w.name
                    ),
                    Err(why) => refused(&why).into(),
                }
            }
        }
    }

    /// The answer for a wake-up not found, after `head`: the names there are.
    fn no_wake(&self, id: &str, head: &str) -> String {
        let names: Vec<String> = self
            .convs
            .lock()
            .get(id)
            // Copied: the names, a few, past the list's lock.
            .map(|m| m.wakes.iter().map(|w| w.name.clone()).collect())
            .unwrap_or_default();
        match names.is_empty() {
            true => format!("{head}: this chat has none."),
            false => format!("{head}: this chat has {}.", names.join(", ")),
        }
    }
}

/// Why a wake-up was not set, for the model.
fn refused(why: &Refused) -> &'static str {
    match why {
        Refused::NoName => "set_wake takes a name.",
        Refused::NoText => "set_wake takes an instruction.",
        Refused::Cadence => {
            "every takes 10m, 2h, 1d, or a cron line of five fields (minute hour day month weekday)."
        }
        Refused::Never => {
            "That wake-up would never come: its cadence, runs or until leave no time."
        }
        Refused::NoChat => "This chat is gone.",
    }
}
