//! The provider rows (docs/CONNECTORS.md §1.6), drawn the same way in the settings' connectors
//! and in the first-launch empty state: `alpaa_engine::providers` says what each row is and what
//! its one action does; here, how it looks.
//!
//! - `lines`: a connector of a row in one line: who it is, where it stands, its usage;
//! - `row`: a row, quiet while the provider is not set up, a card once it is.

mod lines;
mod row;

use std::rc::Rc;

use alpaa_engine::providers::{Action, ProviderId, entry};
use alpaa_ui::{BrandMark, IconName};
use gpui::{App, SharedString, Window};

pub use lines::connector_line;
pub use row::{RowParts, draw_row};

/// What a row's button asks for: the window or the settings run it (shared by the buttons of
/// the rows drawn in one frame).
pub type OnAction = Rc<dyn Fn(&Action, &mut Window, &mut App)>;

/// A row opened or closed (the settings' rows open in place).
pub type OnToggle = Rc<dyn Fn(&ProviderId, &mut Window, &mut App)>;

/// A provider's mark: its brand's (`Entry::mark`), or a neutral icon of the set, a terminal for
/// an agent and a server for the others (AGENTS.md §4).
pub fn mark(id: &ProviderId) -> BrandMark {
    let fallback = match id {
        ProviderId::Agent(_) | ProviderId::OwnAgent(_) => IconName::Terminal,
        _ => IconName::Server,
    };
    BrandMark::new(entry(id).and_then(|e| e.mark), fallback)
}

/// A row's stable name among the elements, from its provider (never its place in the list,
/// which changes when a provider is set up).
pub fn key(id: &ProviderId) -> SharedString {
    // Built for the frame: one short name per row drawn.
    SharedString::from(match id {
        ProviderId::Anthropic => "anthropic".to_string(),
        ProviderId::OpenAi => "openai".to_string(),
        ProviderId::Google => "google".to_string(),
        ProviderId::Server(p) => format!("server-{p}"),
        ProviderId::Agent(p) => format!("agent-{p}"),
        ProviderId::OwnServer(Some(c)) | ProviderId::OwnAgent(Some(c)) => format!("own-{c}"),
        ProviderId::OwnServer(None) => "own-server".to_string(),
        ProviderId::OwnAgent(None) => "own-agent".to_string(),
        ProviderId::Demo => "demo".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use alpaa_engine::providers::catalog;
    use alpaa_ui::Brand;

    /// Every mark the catalog names is one the window has: a name mistyped, or a file gone,
    /// would draw a neutral icon in its place without a word.
    #[test]
    fn every_mark_of_the_catalog_is_drawn() {
        for e in catalog() {
            if let Some(mark) = e.mark {
                assert!(Brand::from_slug(mark).is_some(), "{mark} ({})", e.name);
            }
        }
    }
}
