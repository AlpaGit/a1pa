//! The tools an agent keeps a work list with (`prompt::specs`): the same handlers for the local
//! MCP server (a CLI's agent) and for our loop (an API's turns). Each answer is bounded in bytes;
//! a misuse answers how to call the tool, never an error the model can't act on.

use std::sync::{Arc, OnceLock};

use alpaa_core::ToolSpec;
use serde_json::Value;

use super::list::{List, State};
use super::prompt::{self, ADD, ASK, CLAIM, GET, HANDOFF, MOST, NEXT, UPDATE};
use super::{Event, NewItem};
use crate::Inner;

impl Inner {
    /// Tool `name`, called by conversation `caller`'s agent with `input`: what it answers.
    pub(crate) async fn worklist_tool(
        self: &Arc<Self>,
        caller: &str,
        name: &str,
        input: &Value,
    ) -> String {
        // Built once for the process: the schemas each call is mended against (the same in both
        // words, `scoped` only changes the descriptions).
        static SPECS: OnceLock<Vec<ToolSpec>> = OnceLock::new();
        let input = match SPECS
            .get_or_init(|| prompt::specs(true))
            .iter()
            .find(|s| s.name == name)
        {
            // Cloned: the repair owns what it mends (a call's few fields).
            Some(spec) => alpaa_core::repair_input(input.clone(), &spec.schema),
            None => return prompt::NO_LIST.into(),
        };
        let list = match self.list_for(caller, &input) {
            Ok(list) => list,
            Err(said) => return said,
        };
        let said = match name {
            NEXT => self.next_item(&list),
            GET => self.get_item(&list, &input),
            CLAIM => self.claim_item(caller, &list, &input).await,
            UPDATE => self.update_item(caller, &list, &input),
            ADD => self.add_item_tool(caller, &list, &input),
            HANDOFF => self.handoff(caller, &list, &input),
            ASK => self.ask_user(caller, &list, &input),
            _ => prompt::NO_LIST.into(),
        };
        prompt::within(&said, MOST, "the rest is left out").into_owned()
    }

    /// The list a call is about: the one it names, else the one its conversation is tied to, else
    /// the only one of its project. Err: what to answer instead.
    fn list_for(&self, caller: &str, input: &Value) -> Result<String, String> {
        if let Some(id) = field(input, "list") {
            // Its project's lists, or one it holds an item of or coordinates.
            let here = self.lists_here(caller);
            let ours =
                here.iter().any(|(l, _)| l == id) || self.lists_of(caller).iter().any(|l| l == id);
            return match ours {
                // Owned: the id outlives the input.
                true => Ok(id.to_string()),
                false => Err(prompt::no_list(id, &here)),
            };
        }
        let tied = self.lists_of(caller);
        if let [one] = tied.as_slice() {
            // Owned: the id outlives the call's lists.
            return Ok(one.clone());
        }
        let here = self.lists_here(caller);
        match here.as_slice() {
            [] => Err(prompt::NO_LIST.into()),
            // Owned: as above.
            [(one, _)] => Ok(one.clone()),
            more => Err(prompt::which_list(more)),
        }
    }

    /// The live lists of conversation `id`'s project (those without a project for a conversation
    /// without folder): ids and titles.
    fn lists_here(&self, id: &str) -> Vec<(String, String)> {
        // Owned: the folder outlives the list's lock.
        let first = self
            .convs
            .lock()
            .get(id)
            .and_then(|m| m.folders.first().cloned());
        let projects = self.projects.get();
        let project = first.as_deref().map(|f| projects.of(f).to_path_buf());
        self.worklists.each(|l| {
            let same = match (&l.project, &project) {
                (Some(a), Some(b)) => projects.of(a) == b.as_path(),
                (None, None) => true,
                _ => false,
            };
            // Owned: the answer names them.
            (same && !l.trashed).then(|| (l.id.clone(), l.title.clone()))
        })
    }

    fn next_item(&self, list: &str) -> String {
        self.worklists
            .read(list, |l| match l.next_free(|h| self.alive(h)) {
                Some(i) => {
                    // Allocated: the answer, once per call.
                    let mut out = prompt::item_words(l, i);
                    out.push_str(&prompt::list_words(l));
                    out
                }
                None => prompt::NO_FREE.to_string(),
            })
            .unwrap_or_else(|| prompt::NO_LIST.to_string())
    }

    fn get_item(&self, list: &str, input: &Value) -> String {
        let Some(n) = number(input, "item") else {
            return prompt::NEEDS_ITEM.into();
        };
        let notes = input.get("notes").and_then(Value::as_bool) == Some(true);
        self.worklists
            .read(list, |l| match l.item(n) {
                Some(i) => {
                    let mut out = prompt::item_words(l, i);
                    if notes {
                        out.push_str(&prompt::notes_words(i));
                    }
                    out
                }
                None => prompt::no_item(n),
            })
            .unwrap_or_else(|| prompt::NO_LIST.to_string())
    }

    async fn claim_item(self: &Arc<Self>, caller: &str, list: &str, input: &Value) -> String {
        // Where the caller's journal stands: the item's review reads its work from there.
        let from = match self.chat(caller).await {
            Some(chat) => chat.mem.count(),
            None => 0,
        };
        let asked = number(input, "item");
        let said = self.worklists.change(list, |l| {
            claim_in(l, asked, caller, from, |h: &str| self.alive(h))
        });
        self.after_change(list);
        said.unwrap_or_else(|| prompt::NO_LIST.to_string())
    }

    fn update_item(self: &Arc<Self>, caller: &str, list: &str, input: &Value) -> String {
        let Some(n) = number(input, "item") else {
            return prompt::NEEDS_ITEM.into();
        };
        let state = field(input, "state");
        if state.is_some_and(|s| s.eq_ignore_ascii_case("verified")) {
            return prompt::VERIFIED_IS_A1PA.into();
        }
        let state = state.and_then(State::from_word);
        let note = field(input, "note");
        let said = self.worklists.change(list, |l| {
            let Some(i) = l.item(n) else {
                return (Vec::new(), prompt::no_item(n));
            };
            // Its holder keeps it, the list's coordinator too; another chat notes it, and claims
            // it before it changes its state.
            let mine =
                i.holder.as_deref() == Some(caller) || l.coordinator.as_deref() == Some(caller);
            let free = i.holder.as_deref().is_none_or(|h| !self.alive(h));
            if !mine && !free {
                return (Vec::new(), prompt::NOT_YOURS.to_string());
            }
            if !mine && state.is_some() {
                return (Vec::new(), prompt::claim_first(n));
            }
            // Allocated: an event or two, once per call.
            let mut events = Vec::new();
            if let Some(text) = note {
                events.push(Event::Note {
                    item: n,
                    // Owned: the note keeps who wrote it.
                    by: Some(caller.to_string()),
                    text: text.to_string(),
                });
            }
            let said = match state {
                Some(s) => {
                    events.push(Event::State { item: n, state: s });
                    prompt::updated(n, s)
                }
                None => prompt::updated(n, i.state),
            };
            (events, said)
        });
        self.after_change(list);
        said.unwrap_or_else(|| prompt::NO_LIST.to_string())
    }

    fn add_item_tool(self: &Arc<Self>, caller: &str, list: &str, input: &Value) -> String {
        let Some(title) = field(input, "title") else {
            return prompt::NEEDS_TITLE.into();
        };
        let after = input
            .get("after")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
            .collect();
        let item = NewItem {
            // Owned: the event keeps the item's texts.
            title: title.to_string(),
            what: field(input, "what").unwrap_or_default().to_string(),
            done_when: field(input, "done_when").unwrap_or_default().to_string(),
            after,
        };
        // Owned: the item keeps who added it.
        let n = self.add_item(list, item, Some(caller.to_string()));
        self.after_change(list);
        n.map_or_else(|| prompt::NO_LIST.to_string(), prompt::added)
    }

    fn handoff(self: &Arc<Self>, caller: &str, list: &str, input: &Value) -> String {
        let Some(text) = field(input, "text") else {
            return prompt::NEEDS_TEXT.into();
        };
        let ev = Event::Handoff {
            // Owned: the event keeps who wrote it and its words.
            by: Some(caller.to_string()),
            text: text.to_string(),
        };
        self.worklists.change(list, |_| (vec![ev], ()));
        self.emit_worklists();
        prompt::HANDED.into()
    }

    /// A question about the caller's item, as a decision card in the list's coordinator (in the
    /// caller's own conversation when the list has none); its answers go back to the caller.
    fn ask_user(self: &Arc<Self>, caller: &str, list: &str, input: &Value) -> String {
        let item = number(input, "item").or_else(|| {
            self.worklists
                .read(list, |l| l.held_by(caller).next().map(|i| i.id))
                .flatten()
        });
        // The same question as `ask` takes: one, under its list's shape.
        // Allocated: the one question in `ask`'s shape, read once.
        let mut one = serde_json::Map::new();
        for k in ["question", "context", "options", "blocks"] {
            if let Some(v) = input.get(k) {
                // Cloned: the shape `ask` reads owns its fields.
                one.insert(k.to_string(), v.clone());
            }
        }
        let asked = serde_json::json!({ "questions": [Value::Object(one)] });
        let (mut questions, _) = match crate::questions::prompt::read(&asked) {
            Ok(read) => read,
            Err(how) => return how.to_string(),
        };
        let (title, coordinator) = self
            .worklists
            .read(list, |l| {
                let title = item.and_then(|n| l.item(n)).map(|i| i.title.clone());
                (title, l.coordinator.clone())
            })
            .unwrap_or((None, None));
        // The card says what it is about: the item's title.
        if let Some(t) = &title {
            for q in &mut questions {
                // Copied: each card keeps its head.
                q.head = t.clone();
            }
        }
        let place = coordinator
            .filter(|c| self.alive(c) && c != caller)
            // Owned: the place outlives the list's read.
            .unwrap_or_else(|| caller.to_string());
        let routed = place != caller;
        let from = routed.then(|| crate::questions::Asker {
            // Owned: the set keeps where its answers go.
            chat: caller.to_string(),
            list: list.to_string(),
            item,
        });
        // Cloned: the answer names the questions the meta now keeps.
        let Some((n, known)) = self.ask_from(&place, questions.clone(), from) else {
            return crate::questions::prompt::NO_CHAT.into();
        };
        // The item keeps its questions when their answers come back to it (the card in the
        // coordinator); asked in the caller itself, the card is the caller's own.
        if let (Some(item), true) = (item, routed) {
            // Allocated: an event per question and per answer taken at once, a few.
            let mut events: Vec<Event> = questions
                .iter()
                .map(|q| Event::Asked {
                    item,
                    n,
                    // Owned: the item keeps the question.
                    text: q.text.clone(),
                })
                .collect();
            // Answered at once ("Décisions auto"): the item keeps these answers too.
            for (q, a) in questions.iter().zip(&known) {
                if let Some(a) = a {
                    events.push(Event::Answered {
                        item,
                        n,
                        text: match q.secret {
                            // Owned: the item keeps the words, never a secret's.
                            true => crate::questions::prompt::SECRET.to_string(),
                            false => a.words(q),
                        },
                    });
                }
            }
            self.worklists.change(list, |_| (events, ()));
            self.emit_worklists();
        }
        self.emit_conversations();
        crate::questions::prompt::answer(&questions, &known, false)
    }

    /// After an agent's change to list `list`: the interfaces told, the work led on.
    fn after_change(self: &Arc<Self>, list: &str) {
        self.emit_worklists();
        super::foreman::pump(self, list);
    }
}

/// A string field of a tool's input, trimmed; None: absent or empty.
fn field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// A whole number field of a tool's input (a number, or digits in a string).
fn number(input: &Value, key: &str) -> Option<u32> {
    match input.get(key)? {
        Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
        Value::String(s) => s.trim().trim_start_matches('#').parse().ok(),
        _ => None,
    }
}

/// `claim_item` on list `l`, under the book's lock: item `asked` (None: the next free one) taken
/// by `caller`, whose journal stands at `from`, when no live chat holds it. The event and the
/// answer.
pub(super) fn claim_in(
    l: &List,
    asked: Option<u32>,
    caller: &str,
    from: u64,
    alive: impl Fn(&str) -> bool,
) -> (Vec<Event>, String) {
    let found = match asked {
        Some(n) => l.item(n),
        None => l.next_free(&alive),
    };
    let Some(i) = found else {
        return (
            Vec::new(),
            asked.map_or_else(|| prompt::NO_FREE.to_string(), prompt::no_item),
        );
    };
    if i.holder.as_deref() == Some(caller) && !i.state.finished() {
        return (Vec::new(), prompt::claimed(l, i));
    }
    if !l.free(i, &alive) {
        let said = match (&i.holder, i.state) {
            (Some(h), State::Todo | State::Doing) => prompt::held(i.id, h),
            (_, s) => prompt::not_free(i.id, s),
        };
        return (Vec::new(), said);
    }
    let ev = Event::Claimed {
        item: i.id,
        // Owned: the event keeps who took it.
        by: caller.to_string(),
        from,
    };
    // The item as the claim leaves it, for the answer: a copy of its texts, once per claim.
    let mut took = i.clone();
    took.holder = Some(caller.to_string());
    took.state = State::Doing;
    (vec![ev], prompt::claimed(l, &took))
}
