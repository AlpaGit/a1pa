//! What floats over the screen for a moment: the model picker, the palette (actions,
//! conversations, the messages found), the keys, the coding agent's modes, the signature colors.

mod action;

use std::time::{Duration, Instant};

use alpaa_core::{Mode, Pick};
use alpaa_engine::conversations::Meta;
use alpaa_engine::palette::{Preset, Signature};
use alpaa_engine::search::{Found, Hit, fold};

pub use super::picker::{PickRow, Picker};
use crate::composer::Composer;
use crate::{items, texts};
pub use action::Action;

/// How long the user pauses before the messages are searched.
const PAUSE: Duration = Duration::from_millis(150);
/// Conversations shown at most by the palette.
const CONVERSATIONS: usize = 6;

pub enum Overlay {
    Browser(super::browser::BrowserDialog),
    Bench(super::bench::BenchDialog),
    /// The model's panel: its speed, its effort, its name (`panel`).
    Panel,
    Picker(Picker),
    Palette(Palette),
    /// The keys, scrolled down by this many rows where they do not all fit.
    Help(usize),
    Modes(Modes),
    Signatures(Signatures),
    /// A server of the user's own being added (`server`).
    Server(super::server::ServerDialog),
    /// A side question beside the conversation shown (`side`).
    Side(super::side::SideDialog),
    /// A fresh start from the conversation shown, its brief in a field (`fresh`).
    Fresh(super::fresh::FreshDialog),
    /// The agents' shell, on Windows (`shells`).
    Shells(super::shells::Shells),
    /// The providers, one row each (`providers`).
    Providers(super::providers::Providers),
    /// Another conversation's context being picked, and the folders the conversation works in
    /// (`adds`).
    Context(super::adds::ContextPick),
    Folders(super::adds::Folders),
    /// "Connect a phone": the pairing's QR code (`phone`).
    Phone(super::phone::PhoneDialog),
    /// The Usage and Analytics pages (`usage`).
    Usage(super::usage::UsageDialog),
    /// The automatic switch's settings (`switch`).
    Switch(super::switch::SwitchDialog),
    /// Permanent model redirections (`redirects`).
    Redirects(super::redirects::RedirectsDialog),
    /// The skills (`skills`).
    Skills(super::skills::SkillsDialog),
    /// The user's MCP servers (`mcp`).
    Mcp(super::mcp::McpDialog),
    /// The project's scripts and services (`scripts`).
    Scripts(super::scripts::ScriptsDialog),
    /// The conversation's goal (`goal`).
    Goal(super::goal::GoalDialog),
    /// Where the conversation's context goes (`view::spread`), scrolled down by this many rows
    /// where it does not all fit, for the kind of call chosen.
    Spread(usize, alpaa_engine::context::Call),
    Analytics(super::usage::AnalyticsDialog),
    /// "Import conversations": the conversations picked one by one (`imports`).
    Import(super::imports::ImportPick),
    /// A connector's own settings (`instance`).
    Instance(Box<super::instance::InstanceDialog>),
    /// The ACP registry's agents (`registry`).
    Registry(Box<super::registry::RegistryDialog>),
    /// The track of the conversation shown's children (`track`).
    Track(super::track::TrackDialog),
    /// A CLI's own subagent's thread, read only (`subagents`).
    Agent(super::subagents::AgentDialog),
    /// The scheduled tasks (`tasks`).
    Tasks(super::tasks::TasksDialog),
    /// The work lists of the project shown (`worklists`).
    Worklists(super::worklists::WorklistsDialog),
    /// The thread's links, one to open (`link_list`).
    Links(super::link_list::LinkList),
    /// What is left to do in the folders of the conversation shown (`unfinished`).
    Unfinished(super::unfinished::UnfinishedList),
    /// The agent's questions to the user (`decisions`).
    Decisions(super::decisions::DecisionsDialog),
    /// The history of the messages sent and the texts cleared (`recall`).
    Recall(super::recall::RecallDialog),
    /// The conversation shown, exported (`export`).
    Export(super::export::ExportDialog),
    /// The messages sent in the conversation shown, to go to one (`goto`), and one of them
    /// edited, sent again on a branch.
    Goto(super::goto::GotoDialog),
    EditSent(super::goto::EditDialog),
    /// The user's presets, each applied, changed or removed (`presets`).
    Presets(super::presets::PresetsDialog),
    /// The settings: the list of the sections, or one section's lines (`settings`).
    Settings(super::settings::SettingsDialog),
    SubagentLimits(super::subagent_limits::Dialog),
    /// The ready-made agents, each one's model, effort, mode and note changed (`ready`).
    Ready(super::ready::ReadyDialog),
    /// The agents' processes, by conversation (`machine`).
    Machine(super::machine::MachineDialog),
}

/// One result of the palette.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Action(Action),
    /// Another model of the conversation's connector, and the palette's words for it.
    Pick(Pick, String),
    /// A speed of the model shown (None: normal), and the palette's words for it.
    Speed(Option<String>, String),
    /// A profile of the shown conversation's agent (`alpaa_engine::profile`), by its id, and the
    /// palette's words for it.
    Profile(String, String),
    /// A preset applied, by its name (None: the conversation's choice saved as one), and the
    /// palette's words for it (`alpaa_engine::presets`).
    Preset(Option<String>, String),
    /// A wake-up of the conversation shown to stop, by its name, and the palette's words.
    Wake(String, String),
    /// A wake-up of the conversation shown to pause (true) or resume (false), by its name, and
    /// the palette's words.
    PauseWake(String, bool, String),
    /// What to do with the work the conversation shown runs in the background, and the
    /// palette's words.
    Job(super::jobs::JobAct, String),
    /// What to do with a script of the shown conversation's project, and the palette's words.
    Script(super::scripts::ScriptAct, String),
    /// An account's or an agent's own settings, by the connector's id, and the palette's words.
    Instance(String, String),
    Conversation(Box<Meta>),
    Message(Hit),
    /// One of a1pa's `/` commands (`alpaa_engine::slash`), and the words typed after its name.
    Slash(alpaa_engine::slash::Cmd, String),
    /// An account out of the automatic switch or back in it, the project of the conversation
    /// shown tied to a connector or untied (`alpaa_engine::rotation`), and its words.
    Rotation(alpaa_engine::rotation::Gesture, String),
    /// The conversation's instructions optimized on another agent than the first, and its words.
    Optimize(Pick, String),
    /// Rules the conversation's folders keep in one tool only, added to their shared files
    /// (`alpaa_engine::tool_rules`), its words, and whether it shows with nothing typed (all of
    /// them at once).
    Rules(Vec<alpaa_engine::tool_rules::ToolRule>, String, bool),
    /// A gesture on the rooms (`alpaa_engine::rooms::gesture`), and its words.
    Room(alpaa_engine::rooms::gesture::Gesture, String),
    /// The order the connectors that make images are asked in (empty: automatic), and its
    /// words (`alpaa_engine::image_gen`).
    ImageOrder(Vec<String>, String),
    /// The model that writes commit messages (None: automatic), and its words.
    CommitModel(Option<Pick>, String),
}

pub struct Palette {
    pub input: Composer,
    pub sel: usize,
    /// The messages found for `sent`.
    pub found: Option<Found>,
    /// The query last asked of the engine.
    pub sent: String,
    /// When the user last typed: the query goes once they pause.
    typed: Option<Instant>,
}

impl Palette {
    pub fn new() -> Palette {
        Palette {
            input: Composer::default(),
            sel: 0,
            found: None,
            sent: String::new(),
            typed: None,
        }
    }

    pub fn query(&self) -> &str {
        self.input.text.trim()
    }

    /// The user typed: the selection goes back to the top, the messages are asked for after a
    /// pause.
    pub fn typed(&mut self, now: Instant) {
        self.sel = 0;
        self.typed = Some(now);
    }

    pub fn due_at(&self) -> Option<Instant> {
        self.typed.map(|t| t + PAUSE)
    }

    /// The query to ask now, if the pause is over.
    pub fn due(&mut self, now: Instant) -> Option<String> {
        let at = self.due_at()?;
        if now < at {
            return None;
        }
        self.typed = None;
        let q = self.query().to_string();
        if q == self.sent {
            return None;
        }
        self.sent = q.clone();
        // What was found for the query before is not what this one finds.
        self.found = None;
        if q.is_empty() {
            return None;
        }
        Some(q)
    }

    /// The actions whose name holds every word typed, the conversations whose title does (the
    /// most recent ones when nothing is typed), then the messages found. `rows`: one conversation
    /// per family, the branch its row shows (`App::family_rows`).
    pub fn entries(&self, rows: &[Meta], actions: &[Action], models: &[Entry]) -> Vec<Entry> {
        // A query that starts with `/` lists the field's commands its first word names, from
        // the one registry, and nothing else.
        if let Some((cmds, words)) = alpaa_engine::slash::in_palette(self.query()) {
            return cmds
                .into_iter()
                // Copied: each line keeps the words typed after the name.
                .map(|cmd| Entry::Slash(cmd, words.to_string()))
                .collect();
        }
        let words: Vec<String> = self.query().split_whitespace().map(fold).collect();
        let holds = |text: &str| {
            let text = fold(text);
            words.iter().all(|w| text.contains(w.as_str()))
        };
        let mut out: Vec<Entry> = actions
            .iter()
            // A setting set once in a while (the agents' shell, the ready-made agents), or an
            // agent added once (one entry per preset), shows only once typed: the list at rest
            // stays short.
            .filter(|a| {
                !(words.is_empty()
                    && matches!(
                        a,
                        Action::AgentShell
                            | Action::AddAgent(_)
                            | Action::Registry
                            | Action::ReadyAgents
                            | Action::ReadyAgent(_)
                    ))
            })
            .filter(|a| holds(&a.words()))
            .map(|a| Entry::Action(*a))
            .collect();
        // An action whose name starts with the first word typed comes first: "Réglages" opens
        // the settings before the presets ("Préréglages") hold it too. A stable sort: the others
        // keep their order.
        if let Some(first) = words.first() {
            // Folded once per action (allocated: a name's words), not at each comparison.
            out.sort_by_cached_key(|e| match e {
                Entry::Action(a) => !fold(&a.words()).starts_with(first.as_str()),
                _ => true,
            });
        }
        // The model's speeds and the connector's other models, found by their words once some
        // are typed: one per model and per speed would crowd the palette opened empty.
        out.extend(
            models
                .iter()
                .filter(|e| match e {
                    Entry::Pick(_, said)
                    | Entry::Speed(_, said)
                    | Entry::Profile(_, said)
                    | Entry::Preset(_, said)
                    | Entry::Wake(_, said)
                    | Entry::PauseWake(_, _, said)
                    | Entry::Job(_, said)
                    | Entry::Script(_, said)
                    | Entry::Instance(_, said)
                    | Entry::Rotation(_, said)
                    | Entry::Room(_, said)
                    | Entry::ImageOrder(_, said)
                    | Entry::CommitModel(_, said)
                    | Entry::Optimize(_, said) => !words.is_empty() && holds(said),
                    Entry::Rules(_, said, at_rest) => {
                        (*at_rest || !words.is_empty()) && holds(said)
                    }
                    Entry::Action(a) => !words.is_empty() && holds(&a.words()),
                    // The children of the conversation shown, its track: there at rest too.
                    Entry::Conversation(m) => holds(&items::title(m)),
                    _ => false,
                })
                .cloned(),
        );
        out.extend(
            rows.iter()
                // A room is no row of the list: the palette opened empty leaves it out too, and
                // finds it by its name.
                .filter(|m| m.room.is_none() || !words.is_empty())
                .filter(|m| holds(&items::title(m)))
                .take(CONVERSATIONS)
                // Cloned: the entry keeps the row's meta past the palette's borrow.
                .map(|m| Entry::Conversation(Box::new(m.clone()))),
        );
        if !self.query().is_empty()
            && self.sent == self.query()
            && let Some(found) = &self.found
        {
            out.extend(found.hits.iter().cloned().map(Entry::Message));
        }
        out
    }

    pub fn step(&mut self, by: isize, n: usize) {
        if n > 0 {
            self.sel = (self.sel as isize + by).clamp(0, n as isize - 1) as usize;
        }
    }
}

impl Default for Palette {
    fn default() -> Palette {
        Palette::new()
    }
}

/// The coding agent's modes, from the most supervised to the freest.
pub struct Modes {
    /// Agent tools and delegation have a separate menu from permissions.
    pub agent: bool,
    /// Present only where the existing review controls apply; whether it is enabled.
    pub review: Option<bool>,
    /// Present in the Agent menu beside the usual tools: whether the conversation's Auto
    /// decisions are on (its agent's questions take their recommended choice at once).
    pub auto: Option<bool>,
    pub python_only: bool,
    /// The modes the conversation's agent works in, from the most supervised to the freest;
    /// then, once the conversation picked one, None: back to what the settings say.
    pub list: Vec<Option<Mode>>,
    pub sel: usize,
}

impl Modes {
    /// Opens on the mode in effect; `picked`: the conversation chose it (else the settings').
    pub fn new(current: Mode, modes: Vec<Mode>, picked: bool) -> Modes {
        let mut list: Vec<Option<Mode>> = modes.into_iter().map(Some).collect();
        if picked {
            list.push(None);
        }
        let sel = list.iter().position(|m| *m == Some(current)).unwrap_or(0);
        Modes {
            agent: false,
            review: None,
            auto: None,
            list,
            sel,
            python_only: false,
        }
    }

    pub fn step(&mut self, by: isize) {
        let n = self.rows() as isize;
        if n > 0 {
            self.sel = (self.sel as isize + by).clamp(0, n - 1) as usize;
        }
    }

    pub fn rows(&self) -> usize {
        if self.agent {
            if self.python_only {
                1
            } else {
                2 + usize::from(self.review.is_some()) + usize::from(self.auto.is_some())
            }
        } else {
            self.list.len()
        }
    }
}

/// The signature colors to choose from: the presets, then none (a color of one's own is typed
/// in the window's settings, and shown here first when it is the one in use).
pub struct Signatures {
    pub list: Vec<Signature>,
    pub sel: usize,
    /// The one in use.
    pub current: usize,
}

impl Signatures {
    /// Opens on the one in use.
    pub fn new(current: &Signature) -> Signatures {
        let mut list: Vec<Signature> = Preset::ALL.into_iter().map(Signature::Preset).collect();
        list.push(Signature::Off);
        let current = match current {
            Signature::Other(_) => Signature::default(),
            other => other.clone(),
        };
        if !list.contains(&current) {
            list.insert(0, current.clone());
        }
        let sel = list.iter().position(|s| *s == current).unwrap_or(0);
        Signatures {
            list,
            sel,
            current: sel,
        }
    }

    pub fn step(&mut self, by: isize) {
        let n = self.list.len() as isize;
        if n > 0 {
            self.sel = (self.sel as isize + by).clamp(0, n - 1) as usize;
        }
    }
}

/// A mode as the screen names it.
pub fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Plan => texts::mode_plan(),
        Mode::Supervised => texts::mode_supervised(),
        Mode::Edits => texts::mode_edits(),
        Mode::Auto => texts::mode_auto(),
        Mode::Full => texts::mode_full(),
    }
}

/// What a mode lets the agent do, in a few words.
pub fn mode_detail(mode: Mode) -> &'static str {
    match mode {
        Mode::Plan => texts::mode_plan_detail(),
        Mode::Supervised => texts::mode_supervised_detail(),
        Mode::Edits => texts::mode_edits_detail(),
        Mode::Auto => texts::mode_auto_detail(),
        Mode::Full => texts::mode_full_detail(),
    }
}
