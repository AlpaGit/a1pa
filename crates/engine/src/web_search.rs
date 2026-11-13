//! The provider's own web search in a conversation's turns (`ToolHost::web_search`,
//! docs/CONNECTORS.md §6.18): an API key's connector adds it where its model declares it, on by
//! default for a conversation that begins with it (`Meta::prompt` 8, `conversations::WEB_TOOLS`);
//! the user turns it off, or on, for one conversation from the palettes. A coding agent keeps
//! its CLI's own.

use crate::Engine;
use crate::config::ConnectorKind;

impl Engine {
    /// Conversation `id`'s web search by its provider's own tool (`ToolHost::web_search`); None:
    /// as it began (on since `Meta::prompt` 8). From its next call on: its tools change once.
    pub fn set_web(&self, id: &str, on: Option<bool>) {
        self.inner.convs.lock().update(id, |m| m.web = on);
        self.inner.emit_conversations();
    }

    /// Whether conversation `id`'s turns offer the provider's own web search now.
    pub fn web_search_on(&self, id: &str) -> bool {
        self.inner.web_search_offered(id)
    }
}

/// Whether a conversation on a connector of kind `kind` has the provider's own web search to
/// offer: an API key whose API runs one.
pub fn offered_on(kind: ConnectorKind) -> bool {
    matches!(kind, ConnectorKind::AnthropicApi | ConnectorKind::OpenaiApi)
}

/// Whether conversation `meta`'s turns offer the provider's own web search: as the user set it,
/// else on for one that began with it, off for one that began before (it keeps its tools).
pub fn on(meta: &crate::conversations::Meta) -> bool {
    meta.web.unwrap_or(by_default(meta))
}

/// Whether it is on for conversation `meta` when the user said nothing: for one that began with
/// it.
fn by_default(meta: &crate::conversations::Meta) -> bool {
    meta.prompt >= crate::conversations::WEB_TOOLS
}

/// What the user's flip sets for conversation `meta` (`Meta::web`): the other way, and None
/// when the other way is its default (nothing written for no choice).
pub fn flipped(meta: &crate::conversations::Meta) -> Option<bool> {
    let want = !on(meta);
    (want != by_default(meta)).then_some(want)
}

pub mod said {
    /// The palettes' words, as functions in the interface's language.
    macro_rules! words {
        ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
            $(
                $(#[$meta])*
                pub fn $name() -> &'static str {
                    match crate::lang::current() {
                        crate::lang::Lang::Fr => $fr,
                        crate::lang::Lang::En => $en,
                    }
                }
            )*

            /// Every text by name, in French and in English.
            pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
        };
    }

    words! {
        /// The palettes' entry for the conversation shown, by its state.
        web_turn_off_here {
            fr: "Couper la recherche web pour cette conversation",
            en: "Turn off web search for this conversation",
        }
        web_turn_on_here {
            fr: "Activer la recherche web pour cette conversation",
            en: "Turn on web search for this conversation",
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::conversations::{Meta, WEB_TOOLS};

    #[test]
    fn a_new_conversation_offers_it_an_older_one_keeps_its_tools_and_the_user_decides() {
        let older: Meta = serde_json::from_value(
            serde_json::json!({"id": "c", "title": "", "created": 0, "updated": 0}),
        )
        .unwrap();
        assert!(!super::on(&older));
        let new = Meta {
            prompt: WEB_TOOLS,
            ..older.clone()
        };
        assert!(super::on(&new));
        assert!(!super::on(&Meta {
            web: Some(false),
            ..new.clone()
        }));
        assert!(super::on(&Meta {
            web: Some(true),
            ..older.clone()
        }));
        // A flip writes a choice only away from the default.
        assert_eq!(super::flipped(&new), Some(false));
        assert_eq!(super::flipped(&older), Some(true));
        assert_eq!(
            super::flipped(&Meta {
                web: Some(false),
                ..new
            }),
            None
        );
    }
}
