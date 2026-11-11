//! Every setting in the palette (`alpaa_engine::setting_list`): a value set at once, or the
//! settings opened on the setting's section. Each is found by its words in French and in
//! English as well as by its label.

use alpaa_core::Mode;
use alpaa_engine::config::{AgentShell, Config};
use alpaa_engine::fold::{self, ThreadView};
use alpaa_engine::lang::LanguageChoice;
use alpaa_engine::palette::{Preset, Signature, signature};
use alpaa_engine::sections::Grouping;
use alpaa_engine::setting_list::{Change, SECTIONS, Setting, about_of, section_of};
use alpaa_engine::shell::said;
use alpaa_ui::{IconName, ThemeMode};

use super::entries::{Does, Entry, entry};
use crate::strings as s;

/// The setting an entry sets or opens.
pub(super) fn setting_of(does: &Does) -> Option<Setting> {
    Some(match does {
        Does::Theme(_) => Setting::Theme,
        Does::TextScale(_) => Setting::TextSize,
        Does::Language(_) => Setting::Language,
        Does::Signature(_) => Setting::Signature,
        Does::Import => Setting::Import,
        Does::Change(Change::PutAway(_)) => Setting::PutAway,
        Does::Change(Change::ListGrouping(_)) => Setting::ListGrouping,
        Does::Change(Change::ThreadView(_)) => Setting::ThreadView,
        Does::Change(Change::AutoSwitch(_)) => Setting::AutoSwitch,
        Does::Change(Change::DefaultMode(_)) => Setting::DefaultMode,
        Does::Change(Change::SmartCompact(_)) => Setting::SmartCompact,
        Does::Change(Change::ResumeTurns(_)) => Setting::ResumeTurns,
        Does::Change(Change::Notifications(_)) => Setting::Notifications,
        Does::Change(Change::AgentShell(_)) => Setting::AgentShell,
        Does::Change(Change::Review(_)) => Setting::Review,
        Does::Change(Change::AutoAnswers(_)) => Setting::AutoAnswers,
        // The terminal's own (its palette sets it): with its other setting.
        Does::Change(Change::TerminalInline(_)) => Setting::TerminalTheme,
        Does::Reveal(setting) => *setting,
        Does::Server(_) | Does::Agent(_) | Does::Registry | Does::Diagnose(_) => {
            Setting::Connectors
        }
        Does::Run(_)
        | Does::Open(_)
        | Does::OpenBeside(_)
        | Does::Decide(_)
        | Does::Pick(_)
        | Does::Optimize(_)
        | Does::OptimizeUndo
        | Does::Speed(_)
        | Does::Profile(_)
        | Does::Preset(_)
        | Does::SavePreset
        | Does::StopWake(_)
        | Does::JobOutput(_)
        | Does::StopJobs(_)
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
fn value(what: &str, value: &str, said: &str, does: Does) -> Entry {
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

/// "Settings: what", opening the settings on it.
/// The adversarial review's state, as its setting says it.
fn review_state(on: bool) -> &'static str {
    match on {
        true => alpaa_engine::skills::said::review_on(),
        false => alpaa_engine::skills::said::review_off(),
    }
}

fn open(what: &str, setting: Setting) -> Entry {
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
    if !cfg.hidden_models.is_empty() {
        out.push(open(s::hidden_models(), Setting::HiddenModels));
    }
    for (mode, name, said) in [
        (ThemeMode::Dark, s::theme_dark(), "sombre dark"),
        (ThemeMode::Light, s::theme_light(), "clair light"),
        (ThemeMode::System, s::theme_system(), "systeme system"),
    ] {
        out.push(value(s::theme(), name, said, Does::Theme(mode)));
    }
    // A theme of one's own: its colors given last, or the first ones.
    let (background, accent) = cfg.custom_theme().unwrap_or(alpaa_engine::palette::FIRST);
    out.push(value(
        s::theme(),
        s::theme_custom(),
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
        (Grouping::Flat, s::list_flat(), "plate flat"),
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
            s::language_system(),
            "systeme system",
        ),
        (
            LanguageChoice::French,
            s::language_french(),
            "francais french",
        ),
        (
            LanguageChoice::English,
            s::language_english(),
            "anglais english",
        ),
    ] {
        out.push(value(s::language(), name, said, Does::Language(choice)));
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
    // The switch's entry says what choosing it does.
    let on = !cfg.switch.enabled;
    out.push(value(
        s::auto_switch(),
        if on { s::on() } else { s::off() },
        if on { "activee on" } else { "desactivee off" },
        Does::Change(Change::AutoSwitch(on)),
    ));
    // Smart-Compact's entry, like the switch's, says what choosing it does.
    let on = !cfg.smart_compact();
    out.push(value(
        s::smart_compact(),
        s::smart_state(on),
        if on { "actif on" } else { "coupe off" },
        Does::Change(Change::SmartCompact(on)),
    ));
    // Resuming cut turns, likewise.
    let on = !cfg.resume_turns();
    out.push(value(
        s::resume_turns(),
        s::smart_state(on),
        if on { "actif on" } else { "coupe off" },
        Does::Change(Change::ResumeTurns(on)),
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
        s::smart_state(on),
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
    for mode in Mode::ALL {
        out.push(value(
            s::coding_agents(),
            s::mode_label(mode),
            mode_said(mode),
            Does::Change(Change::DefaultMode(mode)),
        ));
    }
    out.push(open(s::commit_model(), Setting::CommitModel));
    out.push(open(s::goal_judge(), Setting::GoalJudge));
    out.push(open(s::review_model(), Setting::ReviewModel));
    out.push(open(alpaa_engine::skills::said::title(), Setting::Skills));
    out.push(open(
        alpaa_engine::outside::said::outside_title(),
        Setting::OutsideAgents,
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
    out.push(open(
        alpaa_engine::schedules::said::schedules_title(),
        Setting::Schedules,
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
mod tests {
    use super::*;
    use alpaa_engine::search::fold;
    use alpaa_engine::setting_list::ALL;

    #[test]
    fn every_setting_the_window_shows_has_its_entry() {
        let cfg = Config {
            hidden_models: vec!["c/m".into()],
            ..Config::default()
        };
        let entries = setting_entries(&cfg);
        for about in ALL.iter().filter(|a| a.window) {
            assert!(
                entries
                    .iter()
                    .any(|e| setting_of(&e.does) == Some(about.setting)),
                "{:?} has no entry",
                about.setting
            );
        }
        // Without models hidden, there is no section to open.
        assert!(
            !setting_entries(&Config::default())
                .iter()
                .any(|e| setting_of(&e.does) == Some(Setting::HiddenModels))
        );
    }

    #[test]
    fn a_setting_is_found_by_its_words_in_either_language() {
        let entries = setting_entries(&Config::default());
        let found = |typed: &str| {
            let words: Vec<String> = typed.split_whitespace().map(fold).collect();
            entries
                .iter()
                .filter(|e| words.iter().all(|w| e.key.contains(w.as_str())))
                .filter_map(|e| setting_of(&e.does))
                .collect::<Vec<_>>()
        };
        assert!(found("dark").contains(&Setting::Theme));
        assert!(found("Thème sombre").contains(&Setting::Theme));
        assert!(found("bascule").contains(&Setting::AutoSwitch));
        assert!(found("automatic switch").contains(&Setting::AutoSwitch));
        assert!(found("règles").contains(&Setting::Rules));
        assert!(found("full access").contains(&Setting::DefaultMode));
    }

    /// Found by a value in either language, that value comes first: Enter sets what was typed.
    #[test]
    fn the_value_typed_comes_first() {
        let entries = setting_entries(&Config::default());
        let first = |typed: &str| {
            let words: Vec<String> = typed.split_whitespace().map(fold).collect();
            let mut shown: Vec<&Entry> = entries
                .iter()
                .filter(|e| words.iter().all(|w| e.key.contains(w.as_str())))
                .collect();
            shown.sort_by_key(|e| !words.iter().all(|w| e.strong.contains(w.as_str())));
            shown.first().map(|e| match &e.does {
                Does::Theme(m) => format!("{m:?}"),
                Does::Language(l) => format!("{l:?}"),
                Does::Change(c) => format!("{c:?}"),
                _ => String::new(),
            })
        };
        assert_eq!(first("light").as_deref(), Some("Light"));
        assert_eq!(first("clair").as_deref(), Some("Light"));
        assert!(
            first("personnalisé")
                .as_deref()
                .is_some_and(|m| m.starts_with("Custom")),
            "a theme of one's own, from its first colors"
        );
        assert_eq!(first("english").as_deref(), Some("English"));
        assert_eq!(first("full access").as_deref(), Some("DefaultMode(Full)"));
        assert_eq!(first("jamais").as_deref(), Some("PutAway(0)"));
    }
}
