//! What the palettes offer of the automatic switch and of a project's account
//! (docs/CONNECTORS.md §4), the same in both interfaces: while the switch is on, one entry per
//! account of its list to take it out of the rotation or put it back (a key: to let it in as a
//! last resort, or not), the thresholds (the five hours', the week's, each account's own); for
//! the conversation shown, if it works in a project, one entry per connector the switch weighs
//! to tie the project to it, or untie it.

use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::projects::{ProjectState, Projects};
use crate::setting_list::SwitchChange;

/// The automatic switch's words, in both languages: its settings (in the window's page and the
/// terminal's dialog), the palettes' entries, a project's account.
pub mod said {
    crate::texts! {
        auto_switch { fr: "Bascule automatique", en: "Automatic switch" }
        switch_on { fr: "Activée", en: "On" }
        switch_off { fr: "Désactivée", en: "Off" }
        switch_strategy { fr: "Stratégie", en: "Strategy" }
        switch_most_room { fr: "Le plus de marge", en: "Most room" }
        switch_week_first { fr: "Semaine d'abord", en: "Week first" }
        switch_my_order { fr: "Mon ordre", en: "My order" }
        switch_expires_first { fr: "Ce qui expire d'abord", en: "Expires first" }
        switch_most_room_body {
            fr: "Reste sur le compte tant qu'il est sous ses seuils, puis va sur celui qui a nettement plus de marge.",
            en: "Stays on the account while it is under its thresholds, then goes to the one with clearly more room.",
        }
        switch_week_first_body {
            fr: "Part au même moment que Le plus de marge, puis va vers le compte dont la semaine se réinitialise le plus tôt.",
            en: "Leaves when Most room would, then goes to the account whose week resets first.",
        }
        switch_my_order_body {
            fr: "Prend le premier compte de la liste qui est sous ses seuils, et remonte dès qu'un compte plus haut l'est.",
            en: "Takes the first account in the list that is under its thresholds, and moves back up as soon as one higher is.",
        }
        switch_expires_first_body {
            fr: "Va vers le compte dont la semaine se réinitialise le plus tôt, même sous le seuil, pour ne pas perdre ce qui reste.",
            en: "Goes to the account whose week resets first, even under the threshold, so what is left is not lost.",
        }
        switch_lines { fr: "Seuils de bascule", en: "Switch thresholds" }
        switch_line_short { fr: "5 heures", en: "5 hours" }
        switch_line_long { fr: "Semaine", en: "Week" }
        /// The week's line follows the five hours' one.
        switch_week_follows { fr: "Comme les 5 heures", en: "Same as 5 hours" }
        /// An account's own threshold, on its row: the switch's when none.
        switch_own_line { fr: "Seuil {pct} %", en: "Threshold {pct}%" }
        switch_own_follows { fr: "Seuil de la bascule", en: "Switch's threshold" }
        /// A threshold's value on its own.
        switch_pct { fr: "{pct} %", en: "{pct}%" }
        switch_own_about {
            fr: "Le seuil d'un compte remplace celui des 5 heures pour lui (et celui de la semaine quand elle suit les 5 heures).",
            en: "An account's threshold replaces the five hours' one for it (and the week's when the week follows the five hours).",
        }
        switch_in { fr: "Dans la bascule", en: "In rotation" }
        switch_out { fr: "Hors bascule", en: "Out of rotation" }
        /// In an account's own menu, which names it already.
        switch_take_out { fr: "Sortir de la bascule", en: "Take out of rotation" }
        switch_put_back { fr: "Remettre dans la bascule", en: "Put back in rotation" }
        switch_move_up { fr: "Monter dans l'ordre", en: "Move up in the order" }
        switch_move_down { fr: "Descendre dans l'ordre", en: "Move down in the order" }
        switch_key_in { fr: "En dernier recours", en: "As a last resort" }
        switch_key_out { fr: "Jamais prise", en: "Never taken" }
        key_in_switch { fr: "Bascule automatique : prendre {name} en dernier recours", en: "Automatic switch: take {name} as a last resort" }
        key_out_of_switch { fr: "Bascule automatique : ne plus prendre {name}", en: "Automatic switch: never take {name}" }
        switch_move { fr: "déplacer dans l'ordre", en: "move in the order" }
        /// The keys' hint on an account's row in the terminal: its own threshold.
        switch_threshold { fr: "seuil du compte", en: "account's threshold" }
        out_of_switch { fr: "Sortir {name} de la bascule", en: "Take {name} out of the switch" }
        into_switch { fr: "Remettre {name} dans la bascule", en: "Put {name} back in the switch" }
        line_short_at { fr: "Bascule automatique : seuil des 5 heures à {pct} %", en: "Automatic switch: five-hour threshold at {pct}%" }
        line_week_at { fr: "Bascule automatique : seuil de la semaine à {pct} %", en: "Automatic switch: weekly threshold at {pct}%" }
        line_week_follows { fr: "Bascule automatique : seuil de la semaine comme celui des 5 heures", en: "Automatic switch: weekly threshold same as the five hours" }
        own_line_at { fr: "Bascule automatique : seuil de {name} à {pct} %", en: "Automatic switch: {name}'s threshold at {pct}%" }
        own_line_none { fr: "Bascule automatique : {name} suit le seuil de la bascule", en: "Automatic switch: {name} follows the switch's threshold" }
        tie_project { fr: "Lier le projet {project} à {name}", en: "Tie the project {project} to {name}" }
        untie_project { fr: "Délier le projet {project} de {name}", en: "Untie the project {project} from {name}" }
        /// The same, in a project's own menu, which names the project already.
        project_tie_here { fr: "Lier à {name}", en: "Tie to {name}" }
        project_untie_here { fr: "Délier de {name}", en: "Untie from {name}" }
        /// Said once the project is tied: new conversations there take the account.
        project_tied { fr: "Le projet {project} utilise {name} par défaut", en: "The project {project} uses {name} by default" }
        project_untied { fr: "Le projet {project} n'est plus lié à {name}", en: "The project {project} is no longer tied to {name}" }
    }

    /// A strategy's name, and what it does.
    pub fn strategy(s: crate::chat::Strategy) -> (&'static str, &'static str) {
        use crate::chat::Strategy;
        match s {
            Strategy::MostRoom => (switch_most_room(), switch_most_room_body()),
            Strategy::WeekFirst => (switch_week_first(), switch_week_first_body()),
            Strategy::MyOrder => (switch_my_order(), switch_my_order_body()),
            Strategy::ExpiresFirst => (switch_expires_first(), switch_expires_first_body()),
        }
    }
}

use said::*;

/// The strategies, in their order on screen.
pub const STRATEGIES: [crate::chat::Strategy; 4] = [
    crate::chat::Strategy::MostRoom,
    crate::chat::Strategy::WeekFirst,
    crate::chat::Strategy::ExpiresFirst,
    crate::chat::Strategy::MyOrder,
];

/// The thresholds offered for the five hours, then for the week (besides following the five
/// hours'), then for an account of its own (besides following the switch's), in percent.
pub const SHORT_LINES: [u8; 5] = [70, 80, 85, 90, 95];
pub const LONG_LINES: [u8; 4] = [90, 95, 97, 99];
pub const OWN_LINES: [u8; 5] = [70, 80, 85, 90, 95];

/// A share of a window as the percent the settings show.
pub fn pct(share: f32) -> u8 {
    (share * 100.0).round().clamp(0.0, 100.0) as u8
}

/// What an entry does.
#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    Switch(SwitchChange),
    /// Project `key` as it will be, its account tied or untied.
    Project {
        key: PathBuf,
        state: ProjectState,
    },
}

/// An entry of a palette.
#[derive(Clone, Debug, PartialEq)]
pub struct Offered {
    pub label: String,
    pub gesture: Gesture,
}

/// The entries for the settings `cfg` and, when the conversation shown works in folders, the
/// project of its first `folder`.
pub fn offered(cfg: &Config, projects: &Projects, folder: Option<&Path>) -> Vec<Offered> {
    // Allocated: a few entries, once each time a palette opens.
    let mut out = Vec::new();
    let weighed = crate::chat::switch_list(cfg);
    if cfg.switch.enabled {
        for id in &weighed {
            let Some(c) = cfg.connector(id) else {
                continue;
            };
            // A key is let in as a last resort, or not; an account is in rotation, or out.
            let (label, change) = if c.kind.costs_money() {
                let paid = cfg.switch.paid.iter().any(|p| p == id);
                let label = if paid {
                    key_out_of_switch()
                } else {
                    key_in_switch()
                };
                // Owned: the entry keeps the connector it acts on.
                let change = SwitchChange::Paid {
                    connector: id.to_string(),
                    paid: !paid,
                };
                (label, change)
            } else {
                let is_out = cfg.switch.out.iter().any(|o| o == id);
                let label = if is_out {
                    into_switch()
                } else {
                    out_of_switch()
                };
                // Owned: as above.
                let change = SwitchChange::Out {
                    connector: id.to_string(),
                    out: !is_out,
                };
                (label, change)
            };
            out.push(Offered {
                label: label.replace("{name}", &c.name),
                gesture: Gesture::Switch(change),
            });
        }
        // The thresholds, each value the settings offer but the one set: the five hours', the
        // week's (or following the five hours'), and each account's own.
        let short = pct(cfg.switch.short_line);
        for p in SHORT_LINES.into_iter().filter(|p| *p != short) {
            out.push(Offered {
                label: line_short_at().replace("{pct}", &p.to_string()),
                gesture: Gesture::Switch(SwitchChange::Line {
                    short: true,
                    pct: p,
                }),
            });
        }
        let week = cfg.switch.week_line.map(pct);
        for p in LONG_LINES.into_iter().filter(|p| Some(*p) != week) {
            out.push(Offered {
                label: line_week_at().replace("{pct}", &p.to_string()),
                gesture: Gesture::Switch(SwitchChange::Line {
                    short: false,
                    pct: p,
                }),
            });
        }
        if week.is_some() {
            out.push(Offered {
                label: line_week_follows().to_string(),
                gesture: Gesture::Switch(SwitchChange::WeekFollows),
            });
        }
        for id in &weighed {
            let Some(c) = cfg.connector(id).filter(|c| c.kind.is_account()) else {
                continue;
            };
            let own = cfg.switch.window.get(*id).copied().map(pct);
            for p in OWN_LINES.into_iter().filter(|p| Some(*p) != own) {
                out.push(Offered {
                    label: own_line_at()
                        .replace("{name}", &c.name)
                        .replace("{pct}", &p.to_string()),
                    gesture: Gesture::Switch(SwitchChange::Own {
                        // Owned: the entry keeps the connector it acts on.
                        connector: id.to_string(),
                        pct: Some(p),
                    }),
                });
            }
            if own.is_some() {
                out.push(Offered {
                    label: own_line_none().replace("{name}", &c.name),
                    gesture: Gesture::Switch(SwitchChange::Own {
                        // Owned: as above.
                        connector: id.to_string(),
                        pct: None,
                    }),
                });
            }
        }
    }
    let Some(folder) = folder else {
        return out;
    };
    let key = projects.of(folder);
    let project = projects.name(key);
    let state = projects.state(key);
    for id in weighed {
        let Some(c) = cfg.connector(id) else {
            continue;
        };
        let tied = state.account.as_deref() == Some(id);
        let label = if tied { untie_project() } else { tie_project() };
        out.push(Offered {
            label: label
                .replace("{project}", &project)
                .replace("{name}", &c.name),
            gesture: Gesture::Project {
                key: key.to_path_buf(),
                state: ProjectState {
                    // Owned: the state kept with the project names its connector.
                    account: (!tied).then(|| id.to_string()),
                    // Copied: the rest of what is said of the project, as it is.
                    ..state.clone()
                },
            },
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ConnectorConfig, ConnectorKind};

    fn conn(id: &str, kind: ConnectorKind) -> ConnectorConfig {
        ConnectorConfig {
            id: id.into(),
            kind,
            name: id.to_uppercase(),
            key: None,
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        }
    }

    /// The switch on: each account in or out; a key has no rotation entry. A project: tied to
    /// one, untied from it, each other connector offered; nothing of an agent or the demo.
    #[test]
    fn the_palettes_offer_the_rotation_and_the_projects_account() {
        let mut cfg = Config {
            connectors: vec![
                conn("perso", ConnectorKind::AnthropicAccount),
                conn("work", ConnectorKind::ChatgptAccount),
                conn("key", ConnectorKind::AnthropicApi),
                conn("demo", ConnectorKind::Demo),
            ],
            ..Config::default()
        };
        cfg.switch.enabled = true;
        cfg.switch.out = vec!["work".into()];
        let mut projects = Projects::default();
        let app = Path::new("/code/app");
        projects.states.insert(
            app.to_path_buf(),
            ProjectState {
                account: Some("work".into()),
                ..ProjectState::default()
            },
        );
        crate::lang::set(crate::lang::Lang::En);
        let all: Vec<String> = offered(&cfg, &projects, Some(app))
            .into_iter()
            .map(|o| o.label)
            .collect();
        // The thresholds: each value offered but the one set, for the five hours, the week
        // (which follows the five hours' by default) and each account.
        let (lines, labels): (Vec<String>, Vec<String>) = all
            .into_iter()
            .partition(|l| l.starts_with("Automatic switch:") && l.contains("threshold"));
        assert_eq!(lines.len(), 4 + 4 + 5 + 5, "{lines:?}");
        assert!(lines.contains(&"Automatic switch: five-hour threshold at 85%".to_string()));
        assert!(!lines.contains(&"Automatic switch: five-hour threshold at 90%".to_string()));
        assert!(lines.contains(&"Automatic switch: PERSO's threshold at 80%".to_string()));
        assert_eq!(
            labels,
            [
                "Take PERSO out of the switch",
                "Put WORK back in the switch",
                "Tie the project app to PERSO",
                "Untie the project app from WORK",
            ],
            "a key the user never let in is none of the switch's"
        );
        let untie = offered(&cfg, &projects, Some(app))
            .into_iter()
            .find(|o| o.label.starts_with("Untie"))
            .map(|o| o.gesture);
        assert!(matches!(
            untie,
            Some(Gesture::Project { state, .. }) if state.account.is_none()
        ));
        cfg.switch.enabled = false;
        assert_eq!(offered(&cfg, &projects, None), []);
    }

    /// Each text in both languages, with the same placeholders.
    #[test]
    fn both_languages_say_the_same() {
        let holes = |s: &str| {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
                .collect();
            v.sort();
            v
        };
        for (name, fr, en) in said::ALL {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
