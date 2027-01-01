//! Every setting in the palette (`alpaa_engine::setting_list`): a value set at once, or the
//! settings opened on the setting's section. Each is found by its words in French and in
//! English as well as by its label.

use alpaa_core::Mode;
use alpaa_engine::config::{AgentShell, Config};
use alpaa_engine::fold::{self, ThreadView};
use alpaa_engine::lang::LanguageChoice;
use alpaa_engine::palette::{Preset, Signature, signature};
use alpaa_engine::sections::Grouping;
use alpaa_engine::setting_list::{Change, SECTIONS, Setting, about_of, section_of, words};
use alpaa_engine::shell::said;
use alpaa_ui::{IconName, ThemeMode};

use super::entries::{Does, Entry, entry};
use crate::strings as s;

/// The setting an entry sets or opens.
pub(super) fn setting_of(does: &Does) -> Option<Setting> {
    Some(match does {
        Does::Theme(_) | Does::Change(Change::Theme(_)) => Setting::Theme,
        Does::TextScale(_) => Setting::TextSize,
        Does::Language(_) | Does::Change(Change::Language(_)) => Setting::Language,
        Does::Signature(_) => Setting::Signature,
        Does::Import => Setting::Import,
        Does::Change(Change::PutAway(_)) => Setting::PutAway,
        Does::Change(Change::TrashSettled(_)) => Setting::TrashSettled,
        Does::Change(Change::ListGrouping(_)) => Setting::ListGrouping,
        Does::Change(Change::ThreadView(_)) => Setting::ThreadView,
        Does::Change(Change::AutoSwitch(_)) => Setting::AutoSwitch,
        Does::Redirect(_) => Setting::ModelRedirects,
        Does::Change(Change::DefaultMode(_)) => Setting::DefaultMode,
        Does::Change(Change::Subagents(_)) => Setting::Subagents,
        Does::Change(Change::ResumeTurns(_)) => Setting::ResumeTurns,
        Does::Change(Change::LongCache(_)) => Setting::LongCache,
        Does::Change(Change::AutoUpdate(_)) => Setting::AutoUpdate,
        Does::Change(Change::Notifications(_)) => Setting::Notifications,
        Does::Change(Change::AgentShell(_)) => Setting::AgentShell,
        Does::Change(Change::AgentApps(_)) => Setting::AgentApps,
        Does::Change(Change::Review(_)) => Setting::Review,
        Does::Change(Change::AutoAnswers(_)) => Setting::AutoAnswers,
        Does::Change(Change::TidyCopies(_)) => Setting::TidyCopies,
        // The terminal's own (its palette sets it): with its other setting.
        Does::Change(Change::TerminalInline(_)) => Setting::TerminalTheme,
        Does::ImageOrder(_) => Setting::ImageModel,
        Does::Reveal(setting) => *setting,
        Does::Ready(_) => Setting::ReadyAgents,
        Does::Server(_) | Does::Agent(_) | Does::Registry | Does::Diagnose(_) => {
            Setting::Connectors
        }
        Does::Run(_)
        | Does::Open(_)
        | Does::OpenBranch(_)
        | Does::OpenBeside(_)
        | Does::Decide(_)
        | Does::Pick(_)
        | Does::Optimize(_)
        | Does::OptimizeUndo
        | Does::AddRules(_)
        | Does::Speed(_)
        | Does::RunPlanIn(_)
        | Does::Profile(_)
        | Does::Preset(_)
        | Does::SavePreset
        | Does::StopWake(_)
        | Does::PauseWake(..)
        | Does::Folder(_)
        | Does::Editor(_)
        | Does::JobOutput(_)
        | Does::StopJobs(_)
        | Does::Script(_)
        | Does::Task(_)
        | Does::Rotation(_)
        | Does::Room(_)
        | Does::Worklist(_)
        | Does::WorklistDo(_)
        | Does::Always(..)
        | Does::Slash(_) => {
            return None;
        }
    })
}

/// "Setting: what, value", setting the value at once; `said`: the value in both languages,
/// found as surely as the label.
pub(super) fn value(what: &str, value: &str, said: &str, does: Does) -> Entry {
    let mut e = entry(
        IconName::Settings,
        s::palette_setting()
            .replace("{what}", what)
            .replace("{value}", value),
        None,
        does,
    );
    if !said.is_empty() {
        e.strong.push(' ');
        e.strong.push_str(said);
        e.key.push(' ');
        e.key.push_str(said);
    }
    e
}

/// A mode in both languages.
fn mode_said(mode: Mode) -> &'static str {
    match mode {
        Mode::Plan => "plan",
        Mode::Supervised => "supervise supervised",
        Mode::Edits => "modifications acceptees accept edits",
        Mode::Auto => "auto",
        Mode::Full => "acces complet full access",
    }
}

/// The adversarial review's state, as its setting says it.
fn review_state(on: bool) -> &'static str {
    match on {
        true => alpaa_engine::skills::said::review_on(),
        false => alpaa_engine::skills::said::review_off(),
    }
}

/// "Settings: what", opening the settings on it.
pub(super) fn open(what: &str, setting: Setting) -> Entry {
    entry(
        IconName::Settings,
        s::palette_setting_open().replace("{what}", what),
        None,
        Does::Reveal(setting),
    )
}

/// The settings' entries, in the settings page's order (its sections').
pub(super) fn setting_entries(cfg: &Config) -> Vec<Entry> {
    let mut out = vec![open(s::connectors(), Setting::Connectors)];
    out.push(open(s::browser_title(), Setting::Browser));
    // A server to add, from each preset or from nothing (docs/CONNECTORS.md §1.3).
    out.extend(alpaa_engine::servers::PRESETS.iter().map(|p| {
        entry(
            IconName::Server,
            s::server_palette().replace("{name}", p.name),
            None,
            Does::Server(Some(p)),
        )
    }));
    out.push(entry(
        IconName::Server,
        s::server_palette_custom().to_string(),
        None,
        Does::Server(None),
    ));
    // A coding agent to add, from each preset (docs/CONNECTORS.md §1.4).
    out.extend(alpaa_engine::agents::PRESETS.iter().map(|p| {
        entry(
            IconName::Sparkles,
            s::acp_palette().replace("{name}", p.name),
            None,
            Does::Agent(p),
        )
    }));
    out.push(entry(
        IconName::Sparkles,
        s::registry_read().to_string(),
        None,
        Does::Registry,
    ));
    // What a1pa sees of each connector's program: an account's CLI, an agent's command.
    out.extend(
        cfg.connectors
            .iter()
            .filter(|c| alpaa_engine::providers::seen::has_program(c))
            .map(|c| {
                entry(
                    IconName::Stethoscope,
                    alpaa_engine::providers::said::seen_palette().replace("{name}", &c.name),
                    None,
                    // Owned: the entry keeps the connector it names.
                    Does::Diagnose(c.id.clone()),
                )
            }),
    );
    out.push(open(
        alpaa_engine::presets::presets_title(),
        Setting::Presets,
    ));
    // As the page shows them: a model of a connector removed since hides nothing.
    let shown = |(c, _): (&str, &str)| cfg.connectors.iter().any(|x| x.id == c);
    let mut hidden = cfg
        .hidden_models
        .iter()
        .filter_map(|k| alpaa_engine::picks::split_key(k));
    if hidden.any(shown) {
        out.push(open(s::hidden_models(), Setting::HiddenModels));
    }
    for (mode, name, said) in [
        (ThemeMode::Dark, words::theme_dark(), "sombre dark"),
        (ThemeMode::Light, words::theme_light(), "clair light"),
        (ThemeMode::System, words::theme_system(), "systeme system"),
    ] {
        out.push(value(words::theme(), name, said, Does::Theme(mode)));
    }
    // A theme of one's own: its colors given last, or the first ones.
    let (background, accent) = cfg.custom_theme().unwrap_or(alpaa_engine::palette::FIRST);
    out.push(value(
        words::theme(),
        words::theme_custom(),
        "personnalise custom couleurs colors",
        Does::Theme(ThemeMode::Custom(background, accent)),
    ));
    for percent in [90, 100, 110, 125] {
        out.push(value(
            s::text_size(),
            &s::percent(percent),
            "",
            Does::TextScale(percent),
        ));
    }
    out.push(open(s::meter_setting(), Setting::MachineMeter));
    for days in [3u32, 7, 30, 0] {
        let label = match days {
            0 => s::inactive_never().to_string(),
            n => s::inactive_after().replace("{n}", &n.to_string()),
        };
        out.push(value(
            s::inactive_setting(),
            &label,
            if days == 0 {
                "jamais never"
            } else {
                "jours days"
            },
            Does::Change(Change::PutAway(days)),
        ));
    }
    for days in [7u32, 30, 90, 0] {
        let label = match days {
            0 => s::inactive_never().to_string(),
            n => s::inactive_after().replace("{n}", &n.to_string()),
        };
        out.push(value(
            s::trash_settled_setting(),
            &label,
            if days == 0 {
                "jamais never corbeille trash"
            } else {
                "jours days corbeille trash"
            },
            Does::Change(Change::TrashSettled(days)),
        ));
    }
    for (v, label, said) in [
        (
            ThreadView::Full,
            fold::thread_full(),
            "complet full entier whole",
        ),
        (
            ThreadView::Turns,
            fold::thread_turns(),
            "tours replies turns folded",
        ),
    ] {
        out.push(value(
            fold::thread_setting(),
            label,
            said,
            Does::Change(Change::ThreadView(v)),
        ));
    }
    for (g, label, said) in [
        (
            Grouping::Projects,
            s::list_by_project(),
            "par projet by project projets projects",
        ),
        (
            Grouping::Status,
            s::list_by_status(),
            "par état etat by status statut",
        ),
    ] {
        out.push(value(
            s::list_grouping(),
            label,
            said,
            Does::Change(Change::ListGrouping(g)),
        ));
    }
    for (choice, name, said) in [
        (
            LanguageChoice::System,
            words::language_system(),
            "systeme system",
        ),
        (
            LanguageChoice::French,
            words::language_french(),
            "francais french",
        ),
        (
            LanguageChoice::English,
            words::language_english(),
            "anglais english",
        ),
    ] {
        out.push(value(words::language(), name, said, Does::Language(choice)));
    }
    // The signature color, each preset and none (a color of one's own is typed in the settings).
    for choice in Preset::ALL
        .into_iter()
        .map(Signature::Preset)
        .chain([Signature::Off])
    {
        out.push(value(
            signature::names::title(),
            &choice.label(),
            "",
            Does::Signature(choice),
        ));
    }
    out.push(open(s::instructions(), Setting::Rules));
    // The switch's entry says what choosing it does; it has nothing to move between without a
    // connector, and the page shows it with one only.
    let on = !cfg.switch.enabled;
    if !cfg.connectors.is_empty() {
        out.push(value(
            s::auto_switch(),
            if on { s::on() } else { s::off() },
            if on { "activee on" } else { "desactivee off" },
            Does::Change(Change::AutoSwitch(on)),
        ));
        out.push(open(
            alpaa_engine::redirect::said::title(),
            Setting::ModelRedirects,
        ));
    }
    // Resuming interrupted turns.
    let state = |on| {
        if on {
            words::setting_on()
        } else {
            words::setting_off()
        }
    };
    let on = !cfg.resume_turns();
    out.push(value(
        s::resume_turns(),
        state(on),
        if on { "actif on" } else { "coupe off" },
        Does::Change(Change::ResumeTurns(on)),
    ));
    // The API keys' cache kept an hour, likewise.
    let on = !cfg.long_cache();
    out.push(value(
        alpaa_engine::setting_list::said::long_cache(),
        state(on),
        if on { "actif on" } else { "coupe off" },
        Does::Change(Change::LongCache(on)),
    ));
    // Working copies tidied once merged, likewise (`copies`).
    let on = !cfg.tidy_copies();
    out.push(value(
        alpaa_engine::copies::said::tidy(),
        state(on),
        if on { "actif on" } else { "coupe off" },
        Does::Change(Change::TidyCopies(on)),
    ));
    // The coding agents' adversarial review, likewise (`adversarial-review`).
    let on = !cfg.review();
    out.push(value(
        alpaa_engine::skills::said::review_title(),
        review_state(on),
        if on { "actif on" } else { "coupe off" },
        Does::Change(Change::Review(on)),
    ));
    // The Auto mode of agents' questions, likewise (`questions`).
    let on = !cfg.auto_answers();
    out.push(value(
        alpaa_engine::questions::said::decisions_setting(),
        state(on),
        if on { "actif on" } else { "coupe off" },
        Does::Change(Change::AutoAnswers(on)),
    ));
    // The system's notifications, likewise.
    let on = !cfg.notifications();
    out.push(value(
        s::notifications(),
        s::notifications_state(on),
        if on { "actif on" } else { "coupe off" },
        Does::Change(Change::Notifications(on)),
    ));
    // The agents' shell, on Windows only (elsewhere it is the CLI's own): its section, where the
    // lines on Codex and Git Bash are, and each value.
    if cfg!(windows) {
        out.push(open(said::agent_shell(), Setting::AgentShell));
        for (shell, name, words) in [
            (AgentShell::Bash, "Bash", "bash git"),
            (AgentShell::PowerShell, "PowerShell", "powershell"),
        ] {
            out.push(value(
                said::agent_shell(),
                name,
                words,
                Does::Change(Change::AgentShell(shell)),
            ));
        }
    }
    out.push(open(alpaa_engine::bench::said::apps(), Setting::AgentApps));
    if alpaa_engine::bench::available() {
        for (desktop, name) in [
            (false, alpaa_engine::bench::said::in_bench()),
            (true, alpaa_engine::bench::said::on_desktop()),
        ] {
            out.push(value(
                alpaa_engine::bench::said::apps(),
                name,
                "banc bench bureau desktop",
                Does::Change(Change::AgentApps(desktop)),
            ));
        }
    }
    out.push(value(
        s::coding_agents(),
        s::mode_label(Mode::Full),
        mode_said(Mode::Full),
        Does::Change(Change::DefaultMode(Mode::Full)),
    ));
    // The background tasks' models, while a connector can run them: the page shows their card
    // only then.
    if !cfg.connectors.is_empty() {
        out.push(open(s::commit_model(), Setting::CommitModel));
        out.push(open(s::goal_judge(), Setting::GoalJudge));
        out.push(open(s::review_model(), Setting::ReviewModel));
    }
    super::images::images(cfg, &mut out);
    out.push(open(alpaa_engine::skills::said::title(), Setting::Skills));
    out.push(open(
        alpaa_engine::subchats::limits::said::settings(),
        Setting::Subagents,
    ));
    out.push(open(
        alpaa_engine::ready::said::ready_title(),
        Setting::ReadyAgents,
    ));
    // Each ready-made agent, opened in its card.
    out.extend(alpaa_engine::ready::Agent::ALL.map(|agent| {
        use alpaa_engine::ready::said;
        entry(
            IconName::Sparkles,
            said::palette_entry().replace("{name}", said::name(agent)),
            None,
            Does::Ready(agent),
        )
    }));
    out.push(open(
        alpaa_engine::outside::said::outside_title(),
        Setting::OutsideAgents,
    ));
    out.push(open(
        alpaa_engine::user_mcp::said::mcp_title(),
        Setting::McpServers,
    ));
    // The conversations to pick one by one, and the settings' import of everything.
    out.push(entry(
        IconName::Download,
        s::import_title().to_string(),
        None,
        Does::Import,
    ));
    out.push(open(s::import_title(), Setting::Import));
    out.push(open(s::phones_title(), Setting::Phone));
    out.push(open(s::dictation_title(), Setting::Dictation));
    // Every scheduled task and wake-up, together, under their own name: what is planned is
    // found without knowing it lives in the settings.
    out.push(entry(
        IconName::Clock,
        // Owned: the entry keeps its label.
        alpaa_engine::schedules::said::schedules_title().to_string(),
        None,
        Does::Reveal(Setting::Schedules),
    ));
    out.push(open(
        alpaa_engine::setting_list::said::section_keys(),
        Setting::Keys,
    ));
    out.push(open(
        alpaa_engine::setting_list::said::section_about(),
        Setting::About,
    ));
    // a1pa's own updates, likewise (`update`).
    let on = !cfg.auto_update();
    out.push(value(
        alpaa_engine::update::said::auto(),
        state(on),
        if on { "actif on" } else { "coupe off" },
        Does::Change(Change::AutoUpdate(on)),
    ));
    // In the page's order: by section, each keeping its place in it.
    let place = |e: &Entry| {
        setting_of(&e.does)
            .map(section_of)
            .and_then(|s| SECTIONS.iter().position(|x| *x == s))
    };
    out.sort_by_key(place);
    // Found by their words in both languages too, beyond the label.
    for e in &mut out {
        if let Some(about) = setting_of(&e.does).and_then(about_of) {
            e.key.push(' ');
            e.key.push_str(about.words);
        }
    }
    out
}

#[cfg(test)]
mod tests;
