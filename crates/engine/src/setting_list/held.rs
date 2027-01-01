//! The cards of the settings page: which settings each one holds, in its section's order. The
//! window draws a section card by card, each named by one of its settings (`group_of`); the
//! palette brings a setting's card to the top, then its row into view. A test keeps every
//! setting the window shows in one card of its own section.

use super::{Section, Setting, section_of};

/// The cards of `section`, each the settings it holds, in the page's order.
pub fn held(section: Section) -> &'static [&'static [Setting]] {
    match section {
        Section::Connectors => &[
            &[Setting::Connectors],
            &[Setting::AutoSwitch],
            &[Setting::ModelRedirects],
        ],
        Section::Models => &[
            &[Setting::Presets],
            &[
                Setting::CommitModel,
                Setting::GoalJudge,
                Setting::ReviewModel,
                Setting::ImageModel,
            ],
            &[Setting::HiddenModels],
        ],
        Section::Appearance => &[
            &[
                Setting::Theme,
                Setting::Signature,
                Setting::TextSize,
                Setting::ThreadView,
                Setting::Language,
            ],
            &[Setting::Browser],
        ],
        Section::Conversations => &[&[
            Setting::ListGrouping,
            Setting::MachineMeter,
            Setting::PutAway,
            Setting::TrashSettled,
            Setting::Notifications,
        ]],
        Section::Schedules => &[&[Setting::Schedules]],
        Section::Dictation => &[&[Setting::Dictation]],
        Section::Agents => &[
            &[Setting::Rules],
            &[
                Setting::DefaultMode,
                Setting::AgentShell,
                Setting::AgentApps,
                Setting::Review,
                Setting::AutoAnswers,
                Setting::TidyCopies,
            ],
            &[Setting::ReadyAgents],
            &[Setting::Subagents],
            &[Setting::OutsideAgents],
            &[Setting::McpServers],
        ],
        Section::Skills => &[&[Setting::Skills]],
        Section::Memory => &[&[Setting::ResumeTurns, Setting::LongCache]],
        Section::Phone => &[&[Setting::Phone]],
        Section::Import => &[&[Setting::Import]],
        Section::Keys => &[&[Setting::Keys]],
        Section::About => &[&[Setting::About, Setting::AutoUpdate]],
    }
}

/// The card that holds `setting` on the page; empty for a setting the window does not show
/// (the terminal's colors).
pub fn group_of(setting: Setting) -> &'static [Setting] {
    held(section_of(setting))
        .iter()
        .copied()
        .find(|g| g.contains(&setting))
        .unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setting_list::{ALL, SECTIONS};

    /// Each setting the window shows is in exactly one card, of its own section; a card holds
    /// only settings the window shows; and the cards follow the palettes' order.
    #[test]
    fn each_setting_of_the_window_has_one_card_in_its_section() {
        for a in ALL.iter().filter(|a| a.window) {
            let cards: usize = SECTIONS
                .iter()
                .flat_map(|s| held(*s).iter())
                .filter(|g| g.contains(&a.setting))
                .count();
            assert_eq!(cards, 1, "{:?} is in {cards} cards", a.setting);
            assert!(group_of(a.setting).contains(&a.setting));
        }
        let mut order = Vec::new();
        for section in SECTIONS {
            assert!(!held(section).is_empty(), "{section:?} has no card");
            for setting in held(section).iter().flat_map(|g| g.iter()) {
                assert_eq!(section_of(*setting), section, "{setting:?}");
                // The agents' shell is a setting of Windows alone: its card holds it anywhere.
                let about = ALL.iter().find(|a| a.setting == *setting);
                let shows = about.is_some_and(|a| a.window);
                assert!(
                    shows || *setting == Setting::AgentShell,
                    "{setting:?} is not the window's"
                );
                if shows {
                    order.push(*setting);
                }
            }
        }
        let listed: Vec<Setting> = ALL.iter().filter(|a| a.window).map(|a| a.setting).collect();
        assert_eq!(order, listed, "the cards follow the settings' order");
        assert!(group_of(Setting::TerminalTheme).is_empty());
    }
}
