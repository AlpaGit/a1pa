//! What the palette tells the window once an entry is chosen.

use alpaa_engine::lang::LanguageChoice;
use alpaa_ui::ThemeMode;
use gpui::Action;

use super::entries::Does;
use super::{ScriptDoes, TaskDoes, WorklistDo};

pub enum PaletteEvent {
    Dismiss,
    Open(String),
    OpenBranch(String),
    TrashBranch(String),
    /// A conversation opened beside those shown (the panes side by side).
    OpenBeside(String),
    /// A conversation opened on the agent's question waiting there, its card focused.
    Decide(String),
    Theme(ThemeMode),
    /// The text size, in percent.
    TextScale(u32),
    Language(LanguageChoice),
    /// The signature color.
    Signature(alpaa_engine::palette::Signature),
    /// A setting's value, set at once.
    Change(alpaa_engine::setting_list::Change),
    /// The order the connectors that make images are asked in (empty: automatic).
    ImageOrder(Vec<String>),
    /// The settings, opened on a setting's section.
    Reveal(alpaa_engine::setting_list::Setting),
    /// The settings, a ready-made agent opened in its card.
    Ready(alpaa_engine::ready::Agent),
    /// "Import conversations": the dialog that picks them one by one.
    Import,
    /// The settings, a server being added from a preset (None: from nothing).
    Server(Option<&'static alpaa_engine::servers::Preset>),
    /// The settings, a coding agent added from a preset.
    Agent(&'static alpaa_engine::agents::Preset),
    /// The ACP registry's agents, read and listed in the settings.
    Registry,
    /// A connector's program as a1pa sees it, in its row of the settings (by its id).
    Diagnose(String),
    /// Another model for the conversation shown, picked as the picker would.
    Pick(alpaa_core::Pick),
    /// "Optimize the instructions" on an agent (None: the one offered first), or the files of
    /// the work shown put back.
    Optimize(Option<alpaa_core::Pick>),
    OptimizeUndo,
    /// Rules a project keeps in one tool only, added to their shared files.
    AddRules(Vec<alpaa_engine::tool_rules::ToolRule>),
    /// A speed for the model shown (None: normal).
    Speed(Option<String>),
    /// The plan of the conversation shown carried out in another mode.
    RunPlanIn(alpaa_core::Mode),
    /// A profile of the shown conversation's agent, by its id.
    Profile(String),
    /// A preset applied to the conversation shown, by its name; the conversation's choice saved
    /// as one.
    Preset(String),
    SavePreset,
    /// A wake-up of the conversation shown to stop, by its name.
    StopWake(String),
    /// A wake-up of the conversation shown to pause (true) or resume (false), by its name.
    PauseWake(String, bool),
    /// A folder opened with the system's file manager.
    Folder(std::path::PathBuf),
    /// The shown conversation's folder opened in an editor.
    Editor(&'static alpaa_engine::editors::Editor),
    /// A background job of the conversation shown: its output to show, it (or all) to stop.
    JobOutput(String),
    StopJobs(Option<String>),
    /// A script of the shown conversation's project run, stopped, or its output shown.
    Script(ScriptDoes),
    /// A scheduled task made, run, paused or resumed, removed.
    Task(TaskDoes),
    /// One of a1pa's `/` commands, with the words typed after its name.
    Slash(alpaa_engine::slash::Cmd, String),
    /// The switch's rotation changed, or a project tied to a connector.
    Rotation(alpaa_engine::rotation::Gesture),
    /// A permanent model redirect changed.
    Redirect(alpaa_engine::redirect::RedirectChange),
    /// "Always" on an answered question of the conversation shown.
    Always(u32, usize),
    /// A gesture on the rooms.
    Room(alpaa_engine::rooms::gesture::Gesture),
    /// A work list shown in its panel, or a new one (None).
    Worklist(Option<String>),
    /// A gesture on a work list: run, pause, export, import.
    WorklistDo(WorklistDo),
    /// An action, run as its shortcut would once the palette is gone.
    Run(Box<dyn Action>),
    /// A message found: its conversation opens on it, the words looked for shown there.
    Found {
        id: String,
        index: u64,
        words: String,
    },
}

/// What choosing an entry that does `does` tells the window; `typed`: the palette's field (the
/// words after a `/` command's name).
pub(super) fn of(does: &Does, typed: &str) -> PaletteEvent {
    match does {
        Does::Run(a) => PaletteEvent::Run(a.boxed_clone()),
        Does::Theme(mode) => PaletteEvent::Theme(*mode),
        Does::TextScale(p) => PaletteEvent::TextScale(*p),
        Does::Language(choice) => PaletteEvent::Language(*choice),
        Does::Signature(choice) => PaletteEvent::Signature(choice.clone()),
        Does::Open(id) => PaletteEvent::Open(id.clone()),
        // Owned: selection outlives the palette's row.
        Does::OpenBranch(branch) => PaletteEvent::OpenBranch(branch.id.clone()),
        Does::OpenBeside(id) => PaletteEvent::OpenBeside(id.clone()),
        Does::Decide(id) => PaletteEvent::Decide(id.clone()),
        Does::Import => PaletteEvent::Import,
        Does::Change(change) => PaletteEvent::Change(*change),
        // Owned: the event carries the order past the palette.
        Does::ImageOrder(order) => PaletteEvent::ImageOrder(order.clone()),
        Does::Reveal(setting) => PaletteEvent::Reveal(*setting),
        Does::Server(preset) => PaletteEvent::Server(*preset),
        Does::Agent(preset) => PaletteEvent::Agent(preset),
        Does::Ready(agent) => PaletteEvent::Ready(*agent),
        Does::Registry => PaletteEvent::Registry,
        // Owned: the event carries the connector it names.
        Does::Diagnose(id) => PaletteEvent::Diagnose(id.clone()),
        Does::Pick(pick) => PaletteEvent::Pick(pick.clone()),
        Does::Optimize(pick) => PaletteEvent::Optimize(pick.clone()),
        Does::OptimizeUndo => PaletteEvent::OptimizeUndo,
        // Owned: the event carries the rules past the palette.
        Does::AddRules(rules) => PaletteEvent::AddRules(rules.clone()),
        Does::Speed(speed) => PaletteEvent::Speed(speed.clone()),
        Does::RunPlanIn(mode) => PaletteEvent::RunPlanIn(*mode),
        Does::Profile(id) => PaletteEvent::Profile(id.clone()),
        Does::Preset(name) => PaletteEvent::Preset(name.clone()),
        Does::SavePreset => PaletteEvent::SavePreset,
        Does::StopWake(name) => PaletteEvent::StopWake(name.clone()),
        // Owned: the event carries the name past the palette.
        Does::PauseWake(name, paused) => PaletteEvent::PauseWake(name.clone(), *paused),
        // Owned: the event carries the folder past the palette.
        Does::Folder(path) => PaletteEvent::Folder(path.clone()),
        Does::Editor(editor) => PaletteEvent::Editor(editor),
        // Copied: the event carries the job past the palette.
        Does::JobOutput(job) => PaletteEvent::JobOutput(job.clone()),
        Does::StopJobs(job) => PaletteEvent::StopJobs(job.clone()),
        // Copied: the event carries the script past the palette.
        Does::Script(does) => PaletteEvent::Script(does.clone()),
        Does::Task(does) => PaletteEvent::Task(does.clone()),
        Does::Rotation(g) => PaletteEvent::Rotation(g.clone()),
        Does::Redirect(change) => PaletteEvent::Redirect(change.clone()),
        Does::Room(does) => PaletteEvent::Room(does.clone()),
        Does::Worklist(id) => PaletteEvent::Worklist(id.clone()),
        Does::WorklistDo(does) => PaletteEvent::WorklistDo(does.clone()),
        Does::Always(n, k) => PaletteEvent::Always(*n, *k),
        Does::Slash(cmd) => {
            let words = alpaa_engine::slash::in_palette(typed).map_or("", |(_, w)| w);
            // Owned: the event carries the words past the palette.
            PaletteEvent::Slash(*cmd, words.to_string())
        }
    }
}
