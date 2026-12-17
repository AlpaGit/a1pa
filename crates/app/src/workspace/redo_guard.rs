//! What Redo checks before it acts again (`redo`): what it acts on is still as Undo left it.
//! Another interface (the terminal, the phone), an agent or a change without a notice may have
//! changed it since, and acting then would hit something else: a connector put in its place
//! under the same id, a preset or a wake-up of the same name, a conversation written in again.
//! The chain ends instead, as for a new action.

use alpaa_engine::config::{Config, ServerModelSettings};
use alpaa_engine::conversations::Meta;
use alpaa_engine::wake::Wake;

use super::redo::Redo;

/// What Redo reads of a conversation.
pub(super) struct Seen<'a> {
    pub(super) in_trash: bool,
    /// When it is snoozed until, and whether it is settled.
    pub(super) rest: (Option<i64>, bool),
    pub(super) wakes: &'a [Wake],
}

impl<'a> Seen<'a> {
    pub(super) fn of(meta: &'a Meta) -> Seen<'a> {
        Seen {
            in_trash: meta.trashed.is_some(),
            rest: (meta.snoozed, meta.settled),
            wakes: &meta.wakes,
        }
    }
}

impl Redo {
    /// Whether what it acts on is still as Undo left it, in the settings `config` and the
    /// conversations as `seen` reads them (None: gone).
    pub(super) fn holds<'a>(
        &self,
        config: &Config,
        seen: impl Fn(&str) -> Option<Seen<'a>>,
    ) -> bool {
        match self {
            // Out of the trash, as Undo brought them back.
            Redo::Trash { went, .. } => went
                .iter()
                .all(|(id, _)| seen(id).is_some_and(|s| !s.in_trash)),
            Redo::Connector(kept) => config.connectors.iter().any(|c| c == &**kept),
            Redo::ServerModel { connector, kept } => server_model_is(config, connector, kept),
            // Undo gives it its next time from now: the rest of it says which it is.
            Redo::Wake { id, kept } => seen(id).is_some_and(|s| {
                s.wakes.iter().any(|w| {
                    (&w.name, &w.every, &w.text, w.left, w.until)
                        == (&kept.name, &kept.every, &kept.text, kept.left, kept.until)
                })
            }),
            // Put back under another name, one of its name come meanwhile: not this one.
            Redo::Preset(kept) => config.presets.iter().any(|p| p == &**kept),
            Redo::Redirect(kept) => config.redirects.iter().any(|r| r == &**kept),
            Redo::Rest { id, before, .. } => seen(id).is_some_and(|s| s.rest == *before),
            _ => true,
        }
    }
}

/// Whether connector `connector` serves `kept` as it is.
fn server_model_is(config: &Config, connector: &str, kept: &ServerModelSettings) -> bool {
    config
        .connectors
        .iter()
        .find(|c| c.id == connector)
        .and_then(|c| c.server.as_ref())
        .is_some_and(|s| s.models.iter().any(|m| m == kept))
}

#[cfg(test)]
mod tests {
    use alpaa_engine::config::{ConnectorConfig, ConnectorKind};

    use super::*;

    fn connector(id: &str, name: &str) -> ConnectorConfig {
        ConnectorConfig {
            id: id.into(),
            kind: ConnectorKind::OpenaiApi,
            name: name.into(),
            key: Some("sk".into()),
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        }
    }

    fn none(_: &str) -> Option<Seen<'static>> {
        None
    }

    /// A connector removed, put back by Undo, then replaced under the same id by another
    /// interface: Redo would remove the new one, so it does not hold any more.
    #[test]
    fn a_connector_put_in_its_place_since_is_not_removed_again() {
        let a = connector("c", "A");
        let redo = Redo::Connector(Box::new(a.clone()));
        let config = |c: ConnectorConfig| Config {
            connectors: vec![c],
            ..Config::default()
        };
        assert!(redo.holds(&config(a), none));
        assert!(!redo.holds(&config(connector("c", "B")), none));
    }

    /// Snoozed while settled, Undo, then written in (it works again, settled no more): Redo of
    /// the snooze would hide it again, so it does not hold; as Undo left it, it does.
    #[test]
    fn a_conversation_written_in_since_its_undo_is_not_put_away_again() {
        let redo = Redo::Rest {
            id: "c".into(),
            before: (None, true),
            snoozed: Some(Some(1_000)),
            settled: None,
        };
        let seen = |rest: (Option<i64>, bool)| {
            move |_: &str| {
                Some(Seen {
                    in_trash: false,
                    rest,
                    wakes: &[],
                })
            }
        };
        let config = Config::default();
        assert!(redo.holds(&config, seen((None, true))));
        assert!(!redo.holds(&config, seen((None, false))));
        assert!(!redo.holds(&config, none), "gone");
    }
}
