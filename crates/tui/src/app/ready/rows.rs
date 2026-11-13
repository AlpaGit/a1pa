//! What the ready-made agents' dialog shows and sets (`app::ready`): what an agent takes now, its
//! lines' values in words, the choices a line opens, and a change sent to the host and shown at
//! once. What an agent takes is the engine's to say (`ready::for_new`): nothing here finds it.

use std::borrow::Cow;

use alpaa_core::Mode;
use alpaa_engine::connect::Offering;
use alpaa_engine::effort::level_name;
use alpaa_engine::picks::{filter_words, matches, ordered};
use alpaa_engine::ready::{self, Agent, Changed, said};
use alpaa_engine::search::fold;

use crate::app::{App, mode_detail, mode_label};
use crate::port::Port;
use crate::texts;

/// A line of an agent opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Model,
    Effort,
    Mode,
    When,
    Offered,
    Back,
}

/// The lines in their order, back to default last (always there, inert while nothing changed:
/// nothing moves under the cursor); its effort only where the model it takes takes one.
const LINES: [Field; 6] = [
    Field::Model,
    Field::Effort,
    Field::Mode,
    Field::When,
    Field::Offered,
    Field::Back,
];
const NO_EFFORT: [Field; 5] = [
    Field::Model,
    Field::Mode,
    Field::When,
    Field::Offered,
    Field::Back,
];

impl Field {
    /// Its title, as every interface says it.
    pub fn title(self) -> &'static str {
        match self {
            Field::Model => said::field_model(),
            Field::Effort => said::field_effort(),
            Field::Mode => said::field_mode(),
            Field::When => said::field_when(),
            Field::Offered => said::field_offered(),
            Field::Back => said::back_default(),
        }
    }
}

/// A row of a line's choices: a connector's name over its models (by its place among the
/// connectors), or a value and whether it is the one in force.
pub enum Choice {
    Heading(usize),
    Value(Value, bool),
}

/// What a choice sets.
#[derive(Debug)]
pub enum Value {
    /// Its rule's model (None), or a connector and one of its models.
    Model(Option<(String, String)>),
    /// Its own effort (None: the conversation's, the Worker's), or a level.
    Effort(Option<String>),
    /// The mode that bounds it, Full the conversation's (never freer than the conversation that
    /// starts it, Full runs as that one's).
    Mode(Mode),
}

/// The mode `agent` runs in, as the user set it or its own: Full, the conversation's, for the
/// Worker's own.
fn shown_mode(set: Option<&Changed>, agent: Agent) -> Mode {
    set.and_then(|c| c.mode)
        .or(agent.mode())
        .unwrap_or(Mode::Full)
}

/// A mode in words: Full says the conversation's, which bounds it.
fn mode_words(m: Mode) -> &'static str {
    match m {
        Mode::Full => said::mode_conversation(),
        m => mode_label(m),
    }
}

/// `changed` put in `list` as the host puts it: in its place (found by its name whatever its
/// case), its line gone once it changes nothing.
fn put(list: &mut Vec<Changed>, changed: Changed) {
    let named = |a: &Changed| a.name.trim().eq_ignore_ascii_case(changed.name.trim());
    match list.iter().position(named) {
        Some(at) if changed.is_default() => _ = list.remove(at),
        Some(at) => list[at] = changed,
        None if changed.is_default() => {}
        None => list.push(changed),
    }
}

impl<P: Port> App<P> {
    /// The model the user fixed for `agent`, if any: its connector and its id.
    fn ready_fixed(&self, agent: Agent) -> Option<(&str, &str)> {
        let c = ready::changed(&self.order, agent)?;
        Some((c.connector.as_deref()?, c.model.as_deref()?))
    }

    /// A model of a connector by its name there. Allocated: drawn where it is made.
    fn ready_label(&self, connector: &str, model: &str) -> String {
        match self.connector_view(connector) {
            Some(v) => Offering::of(v).label(model, texts::demo()),
            // Its connector gone since: the model as written (the agent runs on its rule).
            None => texts::model_label(model),
        }
    }

    /// What `agent` takes now for a new conversation, as its row says it: hidden from the
    /// agents, the model fixed, its rule's model, or no connector that can run it.
    pub fn ready_now(&self, agent: Agent) -> Cow<'static, str> {
        if !ready::shown(&self.order, agent) {
            return Cow::Borrowed(said::hidden());
        }
        let Some((pick, _)) = ready::for_new(&self.order, agent, &self.connectors) else {
            return Cow::Borrowed(said::none_can());
        };
        // Allocated: the model's name, once per drawing.
        let name = self.model_name(&pick);
        match self.ready_fixed(agent) {
            Some((c, m)) if c == pick.connector && m == pick.model => Cow::Owned(name),
            // Allocated: the row's words, once per drawing.
            _ => Cow::Owned(said::automatic_now().replace("{model}", &name)),
        }
    }

    /// The lines of `agent` opened: its effort where the model it takes takes one.
    pub fn ready_fields(&self, agent: Agent) -> &'static [Field] {
        let takes = ready::for_new(&self.order, agent, &self.connectors).is_some_and(|(p, _)| {
            self.connector_view(&p.connector)
                .is_some_and(|v| Offering::of(v).takes_efforts(&p.model))
        });
        match takes {
            true => &LINES,
            false => &NO_EFFORT,
        }
    }

    /// Whether `agent` can go back to its defaults: something this version reads changed.
    pub fn ready_back_offered(&self, agent: Agent) -> bool {
        ready::changed(&self.order, agent).is_some_and(Changed::known)
    }

    /// The effort `agent` runs at as set: the user's, else its own (None: the conversation's,
    /// the Worker's own). The model it takes may not take it: the engine then runs it at the
    /// model's own.
    fn ready_effort(&self, agent: Agent) -> Option<&str> {
        ready::changed(&self.order, agent)
            .and_then(|c| c.effort.as_deref())
            .or(agent.effort())
    }

    /// The efforts the model `agent` takes now takes, least first; none while nothing runs it.
    /// Allocated: a few borrowed words, once per key or drawing of its choices.
    fn ready_efforts(&self, agent: Agent) -> Vec<&str> {
        ready::for_new(&self.order, agent, &self.connectors)
            .and_then(|(p, _)| {
                let v = self.connector_view(&p.connector)?;
                Some(Offering::of(v).efforts(&p.model))
            })
            .unwrap_or_default()
    }

    /// Its note in the user's words, else a1pa's, on one line.
    pub fn ready_note_words(&self, agent: Agent) -> Cow<'static, str> {
        let mine = ready::changed(&self.order, agent)
            .and_then(|c| c.when.as_deref())
            .filter(|w| !w.trim().is_empty());
        match mine {
            // Allocated: the user's words on one line, once per drawing.
            Some(w) => Cow::Owned(w.split_whitespace().collect::<Vec<_>>().join(" ")),
            None => Cow::Borrowed(said::note(agent)),
        }
    }

    /// A line's value, in words.
    pub fn ready_value(&self, agent: Agent, field: Field) -> Cow<'static, str> {
        let set = ready::changed(&self.order, agent);
        match field {
            Field::Model => match self.ready_fixed(agent) {
                // Its account too where there are several.
                Some((c, m)) => {
                    match self.connector_view(c).filter(|_| self.connectors.len() > 1) {
                        // Allocated: the line's words, once per drawing.
                        Some(v) => Cow::Owned(format!(
                            "{}, {}",
                            self.ready_label(c, m),
                            alpaa_engine::providers::titled(&v.config)
                        )),
                        None => Cow::Owned(self.ready_label(c, m)),
                    }
                }
                None => match ready::for_new(&self.order, agent, &self.connectors) {
                    // Allocated: the line's words, once per drawing.
                    Some((pick, _)) => Cow::Owned(
                        said::automatic_now().replace("{model}", &self.model_name(&pick)),
                    ),
                    None => Cow::Borrowed(said::automatic()),
                },
            },
            Field::Effort => match self.ready_effort(agent) {
                // Allocated: the level's word, once per drawing.
                Some(level) => Cow::Owned(level_name(level)),
                None => Cow::Borrowed(said::effort_auto()),
            },
            Field::Mode => Cow::Borrowed(mode_words(shown_mode(set, agent))),
            Field::When => self.ready_note_words(agent),
            Field::Offered => Cow::Borrowed(match ready::shown(&self.order, agent) {
                true => alpaa_engine::setting_list::words::setting_on(),
                false => alpaa_engine::setting_list::words::setting_off(),
            }),
            Field::Back => Cow::Borrowed(""),
        }
    }

    /// A choice in words, and what its row says beside it.
    pub fn ready_choice_words(
        &self,
        agent: Agent,
        value: &Value,
    ) -> (Cow<'static, str>, Cow<'static, str>) {
        match value {
            Value::Model(None) => (
                Cow::Borrowed(said::automatic()),
                Cow::Borrowed(said::rule(agent.rule())),
            ),
            // Allocated: the model's name, once per row drawn.
            Value::Model(Some((c, m))) => (Cow::Owned(self.ready_label(c, m)), Cow::Borrowed("")),
            // The Worker's own: the conversation's.
            Value::Effort(None) => (
                Cow::Borrowed(said::effort_auto()),
                Cow::Borrowed(said::mode_conversation()),
            ),
            // Allocated: the level's word, once per row drawn.
            Value::Effort(Some(level)) => (Cow::Owned(level_name(level)), Cow::Borrowed("")),
            Value::Mode(Mode::Full) => (Cow::Borrowed(mode_words(Mode::Full)), Cow::Borrowed("")),
            Value::Mode(m) => (
                Cow::Borrowed(mode_label(*m)),
                Cow::Borrowed(mode_detail(*m)),
            ),
        }
    }

    /// The choices of `field` for `agent`, the one in force marked: Automatic, then the models
    /// under their connector (found by the words `typed`, Automatic by its own); the levels of the
    /// model it takes now (the Worker's own first); the four modes that bound it, then the
    /// conversation's.
    pub fn ready_choices(&self, agent: Agent, field: Field, typed: &str) -> Vec<Choice> {
        let set = ready::changed(&self.order, agent);
        // Allocated: a line's choices, once per key or drawing.
        let mut out = Vec::new();
        match field {
            Field::Model => {
                let fixed = self.ready_fixed(agent);
                // Allocated: the words typed, folded, once per key or drawing.
                let words = filter_words(typed);
                // Allocated: Automatic's words folded, once per key or drawing.
                let auto = fold(&format!(
                    "{} {}",
                    said::automatic(),
                    said::rule(agent.rule())
                ));
                if words.iter().all(|w| auto.contains(w.as_str())) {
                    out.push(Choice::Value(Value::Model(None), fixed.is_none()));
                }
                for (k, v) in self.connectors.iter().enumerate() {
                    let o = Offering::of(v);
                    // Allocated: its models' ids (borrowed) in the picker's order, and each
                    // model's name to find it by, as the picker finds them.
                    let models = o.models();
                    let mut found = ordered(&v.config.id, &models, &self.order)
                        .into_iter()
                        .filter(|m| matches(&words, &o.label(m, texts::demo()), m, &v.config.name))
                        .peekable();
                    if found.peek().is_none() {
                        continue;
                    }
                    out.push(Choice::Heading(k));
                    for m in found {
                        let on = fixed.is_some_and(|(c, f)| c == v.config.id && o.same(f, m));
                        // Owned: the choice keeps what it sets.
                        let value = Value::Model(Some((v.config.id.clone(), m.to_string())));
                        out.push(Choice::Value(value, on));
                    }
                }
            }
            Field::Effort => {
                // The one set, never what a new conversation would take (its own is the
                // conversation's for the Worker); the levels, those the model it takes takes.
                let now = self.ready_effort(agent);
                if agent.effort().is_none() {
                    out.push(Choice::Value(Value::Effort(None), now.is_none()));
                }
                for level in self.ready_efforts(agent) {
                    let on = now == Some(level);
                    // Owned: the choice keeps the level it sets.
                    out.push(Choice::Value(Value::Effort(Some(level.to_string())), on));
                }
            }
            Field::Mode => {
                let now = shown_mode(set, agent);
                for m in Mode::ALL {
                    out.push(Choice::Value(Value::Mode(m), m == now));
                }
            }
            Field::When | Field::Offered | Field::Back => {}
        }
        out
    }

    /// `value` set for `agent`: what equals its own default is kept as none, so that nothing is
    /// written while nothing differs.
    pub(super) fn ready_set(&mut self, agent: Agent, value: Value) {
        let mut c = self.ready_base(agent);
        match value {
            Value::Model(None) => {
                c.connector = None;
                c.model = None;
            }
            Value::Model(Some((connector, model))) => {
                c.connector = Some(connector);
                c.model = Some(model);
            }
            Value::Effort(level) => c.effort = level.filter(|l| Some(l.as_str()) != agent.effort()),
            // A mode a newer version wrote gives way to the one chosen here: the host settles it.
            Value::Mode(m) => c.mode = (m != agent.mode().unwrap_or(Mode::Full)).then_some(m),
        }
        self.ready_put(c);
    }

    /// `changed` sent to the host, and shown here at once as the host keeps it: what the host
    /// had, for an undo.
    pub(crate) fn ready_put(&mut self, changed: Changed) -> Option<Changed> {
        // Copied: one travels to the host, one shows here until the settings are read again.
        put(&mut self.order.agents, changed.clone());
        self.port.set_ready_agent(changed)
    }
}
