//! What the models read of scheduled tasks, in English, written once: the two tools (fixed from
//! the first turn of each conversation that begins with them, `Meta::prompt`), and their answers.
//! A run of a task an agent scheduled is that conversation's child: its task comes as a child's
//! does (`subchats::prompt::task`), and its report goes back there.

use std::sync::Arc;

use alpaa_core::{Mode, ToolSpec};
use serde_json::{Value, json};

use super::when::{Days, day_time};
use super::{Refused, Schedule};
use crate::Inner;
use crate::wake::cadence;

pub const SCHEDULE: &str = "schedule_chat";
pub const UNSCHEDULE: &str = "unschedule_chat";

/// Whether `name` is one of these tools.
pub fn is_ours(name: &str) -> bool {
    matches!(name, SCHEDULE | UNSCHEDULE)
}

/// The tools, in a fixed order: the same bytes in every prefix (docs/MEMORY.md §6).
pub fn specs() -> Vec<ToolSpec> {
    // Allocated: the list, once per call that lists the tools.
    vec![
        ToolSpec {
            name: SCHEDULE.into(),
            description: "Schedule a task: at each of its times, a new chat starts with the task, as a child of this one (like start_chat), and its report comes back to you as a message starting \"[Title]\". It runs while a1pa is open; a time missed while it was closed runs once when it opens. Use it for a job at fixed times (sort the issues each morning, a summary each Friday); for this chat to come back on its own, use set_wake. Scheduling a name again replaces that task. Never wait for a run: end your turn.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "name": { "type": "string", "description": "A short name; each run's chat is titled with it and the date." },
                    "every": { "type": "string", "description": "When it runs, in local time: \"every day at 09:00\", \"weekdays at 08:30\", \"every monday at 09:00\", 10m, 2h, 1d, or a cron line of five fields (minute hour day month weekday)." },
                    "task": { "type": "string", "description": "What each run does, written to stand on its own: the run starts with nothing else." },
                    "connector": { "type": "string", "description": "A connector's id from list_models; this chat's by default." },
                    "model": { "type": "string", "description": "A model of that connector; this chat's by default." },
                    "effort": { "type": "string", "description": "A reasoning effort the model takes." },
                    "mode": { "type": "string", "enum": ["plan", "supervised", "edits", "auto", "full"], "description": "How freely each run acts in its folders: never more freely than this chat (a freer mode runs as this chat's)." },
                    "folders": { "type": "array", "items": { "type": "string" }, "description": "Absolute paths; this chat's by default." },
                    "runs": { "type": "integer", "minimum": 1, "description": "How many runs at most." },
                    "until": { "type": "string", "description": "No run after this local day or time: YYYY-MM-DD, or YYYY-MM-DD HH:MM." }
                },
                "required": ["name", "every", "task"]
            }),
        },
        ToolSpec {
            name: UNSCHEDULE.into(),
            description: "Remove a task this chat scheduled, by its name. Its runs' chats stay.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "name": { "type": "string" } },
                "required": ["name"]
            }),
        },
    ]
}

/// A task's times in English words.
fn every_words(s: &Schedule) -> String {
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    // Allocated: a few words, once per answer.
    match day_time(&s.every) {
        Some((Days::Every, t)) => format!("every day at {}", t.format("%H:%M")),
        Some((Days::Weekdays, t)) => format!("on weekdays at {}", t.format("%H:%M")),
        Some((Days::One(d), t)) => format!("every {} at {}", DAYS[d % 7], t.format("%H:%M")),
        None => crate::wake::prompt::cadence_words(&s.every),
    }
}

/// Reads the end a model gave: `YYYY-MM-DD` (the end of that day) or `YYYY-MM-DD HH:MM`, local.
fn until_of(text: &str) -> Option<i64> {
    use cadence::Zone as _;
    let zone = cadence::System;
    let t = text.trim();
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M") {
        return zone.utc(dt);
    }
    let day = chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok()?;
    zone.utc(day.and_hms_opt(23, 59, 0)?)
}

/// A string field of a tool's input, trimmed; None: absent or empty.
fn field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

impl Inner {
    /// Tool `name`, called by conversation `caller`'s agent with `input`: what it answers. A
    /// misuse answers how to call it, never an error the model can't act on.
    pub(crate) async fn schedule_tool(
        self: &Arc<Self>,
        caller: &str,
        name: &str,
        input: &Value,
    ) -> String {
        if name == UNSCHEDULE {
            return self.unschedule(caller, field(input, "name"));
        }
        let (Some(task_name), Some(every), Some(task)) = (
            field(input, "name"),
            field(input, "every"),
            field(input, "task"),
        ) else {
            return "schedule_chat takes a name, every (when it runs) and the task.".into();
        };
        // Copied: what a run takes of this chat outlives the list's lock.
        // Copied: the folders and the mode a task takes of this chat, past the list's lock.
        let Some((parent_folders, parent_own_mode)) = self
            .convs
            .lock()
            .get(caller)
            .map(|m| (m.folders.clone(), m.mode))
        else {
            return "This chat is gone.".into();
        };
        let pick = match self.child_pick(caller, input) {
            Ok(pick) => pick,
            Err(said) => return said,
        };
        // Never freer than this chat: an agent asked before it acts never schedules one that is
        // not. A mode that does not read is this chat's.
        let parent_mode = self.mode_of(caller);
        let rank = |m: Mode| Mode::ALL.iter().position(|x| *x == m);
        let mode = match field(input, "mode").and_then(|m| serde_json::from_value(m.into()).ok()) {
            Some(m) if rank(m) <= rank(parent_mode) => m,
            _ => parent_mode,
        };
        let folders = match input.get("folders").and_then(Value::as_array) {
            Some(list) if !list.is_empty() => {
                // Owned: the task keeps them.
                let mut folders = Vec::with_capacity(list.len());
                for f in list.iter().filter_map(Value::as_str) {
                    let path = std::path::PathBuf::from(f.trim());
                    if !path.is_absolute() {
                        return format!(
                            "{f} is not an absolute path: give absolute paths of folders, or leave folders out for this chat's."
                        );
                    }
                    if self.pretend.get().is_none() {
                        crate::coding::ensure_dir("schedule_chat", &path, None).await;
                    }
                    folders.push(path);
                }
                folders
            }
            _ => parent_folders,
        };
        let until = match field(input, "until") {
            None => None,
            Some(t) => match until_of(t) {
                Some(u) => Some(u),
                None => return "until takes YYYY-MM-DD or YYYY-MM-DD HH:MM, in local time.".into(),
            },
        };
        let Ok(runs) = crate::wake::prompt::runs_of(input) else {
            return "runs takes a whole number from 1, or leave it out for no count.".into();
        };
        let now = crate::conversations::now_ms();
        let zone = cadence::System;
        let w = match super::when::read(every, now, &zone) {
            Some((w, head, rest)) if rest.trim().is_empty() => (w, head),
            _ => return "every takes \"every day at 09:00\", \"weekdays at 08:30\", \"every monday at 09:00\", 10m, 2h, 1d, or a cron line of five fields.".into(),
        };
        let (mut when, head) = w;
        when.runs = runs.or(when.runs);
        when.until = until.or(when.until);
        let mut s = Schedule {
            id: crate::conversations::new_id(),
            // Owned: the task keeps its name and its instruction.
            name: task_name.to_string(),
            when: String::new(),
            every: cadence::Every::Minutes(60),
            text: task.to_string(),
            folders,
            pick: Some(pick),
            mode: if mode == parent_mode {
                parent_own_mode
            } else {
                Some(mode)
            },
            left: None,
            until: None,
            next: None,
            paused: false,
            settle: true,
            // Owned: the task keeps who scheduled it.
            by: Some(caller.to_string()),
            late: false,
        };
        if let Err(why) = super::take_when(&mut s, when, head, now, &zone) {
            return refused(&why).into();
        }
        let s = self.put_task(s);
        self.emit_schedules();
        format!(
            "Scheduled \"{}\" ({}), {}; the next run at {}. Each run starts a new chat with the task, as a child of this one: its report comes back to you as a message starting \"[{}, ...]\". End your turn meanwhile; unschedule_chat removes it.",
            s.name,
            s.id,
            every_words(&s),
            s.next
                .map_or_else(String::new, crate::wake::prompt::local_words),
            s.name
        )
    }

    /// Removes the task named `name` this chat scheduled: what it answers.
    fn unschedule(&self, caller: &str, name: Option<&str>) -> String {
        let mine: Vec<(String, String)> = self
            .schedules
            .get()
            .into_iter()
            .filter(|s| s.by.as_deref() == Some(caller))
            .map(|s| (s.id, s.name))
            .collect();
        let found = name.and_then(|n| mine.iter().find(|(_, m)| m == n));
        if let Some((id, _)) = found {
            let gone = self
                .schedules
                .change(|list| match list.iter().position(|s| s.id == *id) {
                    Some(at) => {
                        list.remove(at);
                        (true, true)
                    }
                    None => (false, false),
                });
            if gone {
                self.emit_schedules();
                return "Removed.".into();
            }
        }
        let head = match name {
            Some(n) => format!("No task {n} scheduled by this chat"),
            None => "unschedule_chat takes a name".into(),
        };
        match mine.is_empty() {
            true => format!("{head}: it has scheduled none."),
            false => {
                // Allocated: the names, a few, once per answer.
                let names: Vec<&str> = mine.iter().map(|(_, n)| n.as_str()).collect();
                format!("{head}: it has scheduled {}.", names.join(", "))
            }
        }
    }
}

/// The task a run of `s`, due at `at`, hands its conversation, as a child of the conversation
/// that scheduled it (titled `owner`, id `by`): the head a child's task takes, so its report
/// goes back there and it is never read as a compaction.
pub(crate) fn run_task(owner: &str, by: &str, s: &Schedule) -> String {
    crate::subchats::prompt::task(owner, by, &s.text, None)
}

/// Why a task was not scheduled, for the model.
fn refused(why: &Refused) -> &'static str {
    match why {
        Refused::When => {
            "every takes \"every day at 09:00\", \"weekdays at 08:30\", 10m, 2h, 1d, or a cron line of five fields."
        }
        Refused::Never => "That task would never run: its times, runs or until leave none.",
        Refused::NoText => "schedule_chat takes the task.",
    }
}
