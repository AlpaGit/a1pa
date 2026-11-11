//! A change of the automatic switch (docs/CONNECTORS.md §4): one way for every place that
//! makes one (the settings page, the palettes, the model picker, the terminal's dialog, through
//! the host).

use crate::Engine;

/// A change of the automatic switch (docs/CONNECTORS.md §4), as the settings page, the
/// palettes and the model picker make it: one way for all (it travels to the host from a
/// terminal).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SwitchChange {
    Strategy(crate::chat::Strategy),
    /// The line of the five hours (`short`) or of the week, in percent of the window.
    Line {
        short: bool,
        pct: u8,
    },
    /// The week follows the five hours' line again (the default).
    WeekFollows,
    /// An account's own line, in percent, in place of the five hours'; None: the switch's.
    Own {
        connector: String,
        pct: Option<u8>,
    },
    /// A connector out of the rotation (chosen by hand only), or back in it.
    Out {
        connector: String,
        out: bool,
    },
    /// An API key or a server let in as a last resort (it costs money), or not.
    Paid {
        connector: String,
        paid: bool,
    },
    /// A connector `by` places later (or earlier, below zero) in the switch's order.
    Move {
        connector: String,
        by: i32,
    },
}

/// A line in percent as a share of its window, within what a line may be.
fn share(pct: u8) -> f32 {
    (f32::from(pct) / 100.0).clamp(crate::config::LINE_MIN, crate::config::LINE_MAX)
}

/// `list` with `id` in it or not.
fn keep(list: &mut Vec<String>, id: &str, kept: bool) {
    let at = list.iter().position(|x| x == id);
    match (at, kept) {
        // Owned: the settings keep the id.
        (None, true) => list.push(id.to_string()),
        (Some(k), false) => {
            list.remove(k);
        }
        _ => {}
    }
}

impl SwitchChange {
    /// The change made to settings `c` (the engine's, or an interface's copy shown at once).
    pub fn apply(&self, c: &mut crate::config::Config) {
        match self {
            SwitchChange::Strategy(s) => c.switch.strategy = *s,
            SwitchChange::Line { short, pct } => {
                let v = share(*pct);
                if *short {
                    c.switch.short_line = v;
                } else {
                    c.switch.week_line = Some(v);
                }
            }
            SwitchChange::WeekFollows => c.switch.week_line = None,
            SwitchChange::Own { connector, pct } => match pct {
                // Owned: the settings keep the id.
                Some(p) => {
                    c.switch.window.insert(connector.clone(), share(*p));
                }
                None => {
                    c.switch.window.remove(connector);
                }
            },
            SwitchChange::Out { connector, out } => keep(&mut c.switch.out, connector, *out),
            SwitchChange::Paid { connector, paid } => keep(&mut c.switch.paid, connector, *paid),
            SwitchChange::Move { connector, by } => {
                // Owned: the order written is the whole list as the switch weighs it, the
                // connectors set up since included.
                let mut order: Vec<String> =
                    super::list(c).into_iter().map(str::to_string).collect();
                if let Some(at) = order.iter().position(|x| x == connector) {
                    let to = (at as i64 + i64::from(*by)).clamp(0, order.len() as i64 - 1);
                    let id = order.remove(at);
                    order.insert(to as usize, id);
                    c.switch.order = order;
                }
            }
        }
    }
}

impl Engine {
    /// Changes the automatic switch as the user asked.
    pub fn switch_change(&self, change: SwitchChange) {
        self.set_config(|c| change.apply(c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change of the switch made anywhere: a line in percent, a connector out and back in
    /// with no trace, a move that takes in the connectors set up since and stops at the ends.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_switch_changes_one_way_for_all() {
        let dir = tempfile::tempdir().unwrap();
        let engine = crate::plans::tests::engine(dir.path());
        let mut b = crate::plans::tests::account();
        b.id = "b".into();
        engine.add_connector(b);
        engine.set_config(|c| c.switch.order = vec!["b".into()]);
        engine.switch_change(SwitchChange::Line {
            short: true,
            pct: 85,
        });
        assert!((engine.config().switch.short_line - 0.85).abs() < 1e-6);
        let out = |out| SwitchChange::Out {
            connector: "b".into(),
            out,
        };
        engine.switch_change(out(true));
        engine.switch_change(out(true));
        assert_eq!(engine.config().switch.out, ["b"]);
        engine.switch_change(out(false));
        assert!(engine.config().switch.out.is_empty());
        let by = |by| SwitchChange::Move {
            connector: "acct".into(),
            by,
        };
        engine.switch_change(by(-1));
        assert_eq!(engine.config().switch.order, ["acct", "b"]);
        engine.switch_change(by(-5));
        assert_eq!(engine.config().switch.order, ["acct", "b"]);
        engine.switch_change(by(1));
        assert_eq!(engine.config().switch.order, ["b", "acct"]);
    }
}
