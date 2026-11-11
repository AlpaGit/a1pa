//! What the palette can do beside opening a conversation: each action, its words and its key.

use alpaa_engine::palette::signature;

use crate::app::models;
use crate::texts;

/// What the palette can do, beside opening a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Where the conversation's context goes (`view::spread`).
    Spread,
    /// The Analytics and Usage pages (`usage`).
    Analytics,
    Usage,
    /// A banked reset of the ChatGPT account at its limit in the conversation shown.
    UseReset,
    New,
    Model,
    /// The conversation's recent models: the next one, or the one before.
    NextModel,
    PreviousModel,
    /// The next model of the conversation's connector, or the one before.
    StepModel,
    StepBackModel,
    /// The speed of the model shown: the next one it runs at, then normal.
    CycleSpeed,
    Mode,
    List,
    Previous,
    Next,
    Bottom,
    Reconnect,
    Help,
    /// The terminal's own colors, or a1pa's.
    TerminalColors,
    OwnColors,
    /// The terminal in its own scrollback, or on a screen of its own (`inline`).
    Inline,
    FullScreen,
    /// Carries out the plan a turn in Plan mode answered.
    RunPlan,
    /// The signature color, chosen among the presets and none.
    Signature,
    /// A server of the user's own, from a preset or from nothing (docs/CONNECTORS.md §1.3).
    AddServer,
    /// A coding agent of the user's own, from the preset of this index in
    /// `alpaa_engine::agents::PRESETS` (docs/CONNECTORS.md §1.4).
    AddAgent(usize),
    /// The ACP registry's agents, read on this gesture.
    Registry,
    /// Smart-Compact for the conversation shown: off, on, or as the settings say; and in the
    /// settings (docs/MEMORY.md §9 bis).
    SmartOffHere,
    SmartOnHere,
    SmartAsSettings,
    SmartOffEverywhere,
    SmartOnEverywhere,
    /// The adversarial review for the conversation shown (where its agent gets a1pa's skills):
    /// off, on, or as the settings say; and in the settings.
    ReviewOffHere,
    ReviewOnHere,
    ReviewAsSettings,
    ReviewOffEverywhere,
    ReviewOnEverywhere,
    /// The conversation shown's family pinned at the top of the list, or unpinned.
    Pin,
    Unpin,
    /// The conversation shown snoozed until a preset's time, or woken; settled, or brought back
    /// (`alpaa_engine::sections`).
    Snooze(alpaa_engine::sections::Snooze),
    Wake,
    Settle,
    Unsettle,
    /// The conversation shown marked unread (`alpaa_engine::unseen`), until it is opened again.
    MarkUnread,
    /// The threads' finished turns folded, or shown whole (the setting "Thread").
    ThreadTurns,
    ThreadFull,
    /// In the project of the conversation shown: a new conversation; the project pinned among
    /// the projects, or unpinned.
    NewInProject,
    PinProject,
    UnpinProject,
    /// The turns' steps unfolded (each call, what it changed), or folded again.
    UnfoldSteps,
    /// The last reply of the conversation shown, as written (its Markdown), to the clipboard.
    CopyReply,
    /// The thread's links on screen, opened from the keyboard (`link_list`).
    OpenLinks,
    /// A side question beside the conversation shown, in its dialog.
    SideChat,
    /// The conversation's instructions optimized on the agent offered first, or the files of
    /// the work shown put back (`alpaa_engine::optimize`).
    Optimize,
    OptimizeUndo,
    /// The conversation's goal (`alpaa_engine::goal`): set one (the field takes `/goal `), see it
    /// in its dialog, pause, resume or clear it.
    SetGoal,
    ShowGoal,
    /// The agent's questions (`decisions`): their dialog, every recommendation taken, and the
    /// conversation's Auto mode on or off.
    Decisions,
    AcceptDecisions,
    AutoAnswersOn,
    AutoAnswersOff,
    PauseGoal,
    ResumeGoal,
    ClearGoal,
    /// What is selected in the editor open beside a1pa, joined to the draft
    /// (`alpaa_engine::editor`).
    AttachEditor,
    /// Dictation, with the machine's microphone (`dictation`).
    Dictate,
    /// Another conversation's context joined to the draft, the folders the conversation works
    /// in, and Plan mode (`alpaa_engine::plus`).
    AttachContext,
    Folders,
    Plan,
    FoldSteps,
    /// The account of a CLI found on the machine, while no connector is set up: signed in, it
    /// works at once; else its login runs.
    UseAccount(alpaa_engine::config::ConnectorKind),
    /// The same, for a CLI installed and not signed in yet: its login runs.
    SignIn(alpaa_engine::config::ConnectorKind),
    /// The CLI of the conversation's connector, at a version a1pa cannot work with, updated by
    /// its manager.
    UpdateCli,
    /// The shell coding agents run their commands in, on Windows, chosen in its dialog.
    AgentShell,
    /// The providers, one row each, in their dialog.
    Providers,
    /// The automatic switch's settings, in their dialog.
    Switch,
    /// The skills, in their dialog.
    Skills,
    /// "Connect a phone": the pairing's QR code, in its dialog.
    Phone,
    /// "Import conversations": the conversations picked one by one, in their dialog.
    Import,
    /// The next conversation whose turn ended while another one showed.
    NextUnseen,
    /// The track of the conversation shown (`alpaa_engine::subchats::track`): the one that
    /// started it, shown; the one shown detached; its finished children tidied; it and its
    /// children stopped.
    OpenParent,
    Detach,
    TidyChildren,
    StopChildren,
    /// The track's dialog: each child, what it does.
    Track,
    /// The scheduled tasks' dialog (`tasks`).
    Tasks,
    /// The work lists' dialog (`worklists`).
    Worklists,
    Quit,
}

impl Action {
    /// What the palette shows and finds it by: its label, and for an agent to add, its name.
    pub fn words(self) -> std::borrow::Cow<'static, str> {
        match self {
            Action::AddAgent(k) => match alpaa_engine::agents::PRESETS.get(k) {
                // Built for the rows the palette shows: a few words each.
                Some(p) => texts::action_add_agent_named()
                    .replace("{name}", p.name)
                    .into(),
                None => self.label().into(),
            },
            // Built for the row the palette shows, the CLI's name in it.
            Action::UseAccount(kind) | Action::SignIn(kind) => {
                self.label().replace("{cli}", texts::cli_name(kind)).into()
            }
            _ => self.label().into(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::New => texts::action_new(),
            Action::Model => texts::pick_model(),
            Action::NextModel => texts::recent_model_next(),
            Action::PreviousModel => texts::recent_model_previous(),
            Action::StepModel => texts::step_model_next(),
            Action::StepBackModel => texts::step_model_previous(),
            Action::CycleSpeed => texts::speed_next(),
            Action::Mode => texts::action_mode(),
            Action::List => texts::action_list(),
            Action::Previous => texts::action_previous(),
            Action::Next => texts::action_next(),
            Action::Bottom => texts::action_bottom(),
            Action::Reconnect => texts::action_reconnect(),
            Action::Help => texts::action_help(),
            Action::TerminalColors => texts::action_terminal_colors(),
            Action::OwnColors => texts::action_own_colors(),
            Action::Inline => texts::action_inline(),
            Action::RunPlan => alpaa_engine::plus::plan_run(),
            Action::FullScreen => texts::action_full_screen(),
            Action::Signature => signature::names::title(),
            Action::AddServer => texts::action_add_server(),
            Action::AddAgent(_) => texts::action_add_agent(),
            Action::SmartOffHere => texts::action_smart_off_here(),
            Action::SmartOnHere => texts::action_smart_on_here(),
            Action::SmartAsSettings => texts::action_smart_as_settings(),
            Action::SmartOffEverywhere => texts::action_smart_off_everywhere(),
            Action::SmartOnEverywhere => texts::action_smart_on_everywhere(),
            Action::ReviewOffHere => alpaa_engine::skills::said::review_turn_off_here(),
            Action::ReviewOnHere => alpaa_engine::skills::said::review_turn_on_here(),
            Action::ReviewAsSettings => alpaa_engine::skills::said::review_follow(),
            Action::ReviewOffEverywhere => alpaa_engine::skills::said::review_turn_off_settings(),
            Action::ReviewOnEverywhere => alpaa_engine::skills::said::review_turn_on_settings(),
            Action::Pin => texts::action_pin(),
            Action::Unpin => texts::action_unpin(),
            Action::Snooze(preset) => texts::snooze_action(preset),
            Action::Wake => texts::wake(),
            Action::Settle => texts::settle(),
            Action::Unsettle => texts::unsettle(),
            Action::MarkUnread => alpaa_engine::sections::said::mark_unread(),
            Action::ThreadTurns => texts::action_thread_turns(),
            Action::ThreadFull => texts::action_thread_full(),
            Action::NewInProject => texts::project_new_conversation(),
            Action::PinProject => texts::project_pin(),
            Action::UnpinProject => texts::project_unpin(),
            Action::UnfoldSteps => texts::action_unfold_steps(),
            Action::CopyReply => texts::action_copy_reply(),
            Action::OpenLinks => texts::action_open_links(),
            Action::SideChat => alpaa_engine::side::said::side_title(),
            Action::Optimize => alpaa_engine::optimize::said::optimize(),
            Action::OptimizeUndo => alpaa_engine::optimize::said::optimize_undo(),
            Action::SetGoal => alpaa_engine::goal::said::goal_set(),
            Action::ShowGoal => alpaa_engine::goal::said::goal_show(),
            Action::Decisions => alpaa_engine::questions::said::decisions_answer_entry(),
            Action::AcceptDecisions => alpaa_engine::questions::said::decisions_accept_entry(),
            Action::AutoAnswersOn => alpaa_engine::questions::said::decisions_auto_on(),
            Action::AutoAnswersOff => alpaa_engine::questions::said::decisions_auto_off(),
            Action::PauseGoal => alpaa_engine::goal::said::goal_pause_it(),
            Action::ResumeGoal => alpaa_engine::goal::said::goal_resume_it(),
            Action::ClearGoal => alpaa_engine::goal::said::goal_clear_it(),
            Action::AttachEditor => texts::attach_editor(),
            Action::Dictate => texts::dictate(),
            Action::AttachContext => alpaa_engine::plus::plus_context(),
            Action::Folders => alpaa_engine::plus::plus_folder(),
            Action::Plan => alpaa_engine::plus::plus_plan(),
            Action::FoldSteps => texts::action_fold_steps(),
            Action::UseAccount(_) => texts::action_use_account(),
            Action::SignIn(_) => texts::action_sign_in_cli(),
            Action::UpdateCli => texts::action_update_cli(),
            Action::AgentShell => alpaa_engine::shell::said::agent_shell(),
            Action::Registry => texts::action_registry(),
            Action::Providers => texts::action_providers(),
            Action::Switch => alpaa_engine::rotation::said::auto_switch(),
            Action::Skills => alpaa_engine::skills::said::title(),
            Action::Spread => alpaa_engine::context::said::title(),
            Action::Analytics => alpaa_engine::tally::said::title(),
            Action::Usage => alpaa_engine::usage::said::title(),
            Action::UseReset => alpaa_engine::usage::said::use_reset(),
            Action::Phone => alpaa_engine::phone::said::connect_phone(),
            Action::Import => alpaa_engine::import::said::pick_title(),
            Action::NextUnseen => texts::action_next_unseen(),
            Action::OpenParent => alpaa_engine::subchats::said::subchat_open_parent(),
            Action::Detach => alpaa_engine::subchats::track::track_detach(),
            Action::TidyChildren => alpaa_engine::subchats::track::track_tidy(),
            Action::StopChildren => alpaa_engine::subchats::track::track_stop_all(),
            Action::Track => alpaa_engine::subchats::track::track_title(),
            Action::Tasks => alpaa_engine::schedules::said::schedules_title(),
            Action::Worklists => alpaa_engine::worklists::said::title(),
            Action::Quit => texts::action_quit(),
        }
    }

    /// Its key, as the help and the palette show it.
    pub fn key(self) -> &'static str {
        match self {
            Action::New => "Ctrl+N",
            Action::Model => "Ctrl+P",
            Action::NextModel => "Alt+M",
            Action::PreviousModel => texts::key_alt_shift_m(),
            Action::StepModel => models::STEP_KEY,
            Action::StepBackModel => models::STEP_BACK_KEY,
            Action::CycleSpeed => models::SPEED_KEY,
            Action::Mode => texts::key_shift_tab(),
            Action::List => "Ctrl+B",
            Action::Previous => "Alt+↑",
            Action::Next => "Alt+↓",
            Action::Bottom => texts::key_ctrl_end(),
            Action::Reconnect => "Ctrl+R",
            Action::NextUnseen => "Ctrl+L",
            Action::Help => "F1",
            Action::UnfoldSteps | Action::FoldSteps => "Ctrl+O",
            Action::CopyReply => "Alt+C",
            Action::AttachEditor => "Ctrl+E",
            Action::Dictate => "Alt+D",
            Action::Folders => "Ctrl+D",
            // No key of their own: the palette reaches them.
            Action::TerminalColors
            | Action::OwnColors
            | Action::Inline
            | Action::FullScreen
            | Action::RunPlan
            | Action::Signature
            | Action::AddServer
            | Action::AddAgent(_)
            | Action::Providers
            | Action::Switch
            | Action::Skills
            | Action::Spread
            | Action::OpenLinks
            | Action::Analytics
            | Action::Usage
            | Action::UseReset
            | Action::Phone
            | Action::Import
            | Action::SmartOffHere
            | Action::SmartOnHere
            | Action::SmartAsSettings
            | Action::SmartOffEverywhere
            | Action::SmartOnEverywhere
            | Action::ReviewOffHere
            | Action::ReviewOnHere
            | Action::ReviewAsSettings
            | Action::ReviewOffEverywhere
            | Action::ReviewOnEverywhere
            | Action::Pin
            | Action::Unpin
            | Action::Snooze(_)
            | Action::Wake
            | Action::Settle
            | Action::Unsettle
            | Action::MarkUnread
            | Action::ThreadTurns
            | Action::ThreadFull
            | Action::NewInProject
            | Action::PinProject
            | Action::UnpinProject
            | Action::UseAccount(_)
            | Action::SignIn(_)
            | Action::UpdateCli
            | Action::AgentShell
            | Action::Registry
            | Action::AttachContext
            | Action::Plan
            | Action::SetGoal
            | Action::ShowGoal
            | Action::Decisions
            | Action::AcceptDecisions
            | Action::AutoAnswersOn
            | Action::AutoAnswersOff
            | Action::PauseGoal
            | Action::ResumeGoal
            | Action::ClearGoal
            | Action::SideChat
            | Action::Optimize
            | Action::OptimizeUndo
            | Action::OpenParent
            | Action::Detach
            | Action::TidyChildren
            | Action::StopChildren
            | Action::Track
            | Action::Tasks
            | Action::Worklists => "",
            Action::Quit => "Ctrl+Q",
        }
    }
}
