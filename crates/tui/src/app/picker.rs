//! The model picker of the terminal: the user's presets first (`alpaa_engine::presets`), then
//! the conversation's connector (its first nine models picked by Alt+1 to 9), then the others,
//! every model its connector offers, starred first and hidden ones left out, found by the words
//! typed (a preset by its name or its note).

use alpaa_core::Pick;
use alpaa_engine::ConnectorView;
use alpaa_engine::connect::Offering;
use alpaa_engine::picks::{filter_words, matches, ordered};
use alpaa_engine::search::fold;

use crate::composer::Composer;
use crate::texts;

/// A row of the picker: the presets' heading or one of them, by its place in the settings, a
/// connector's name (with its usage), or one of its models.
#[derive(Clone, Debug, PartialEq)]
pub enum PickRow {
    Presets,
    Preset(usize),
    Connector(usize),
    Model(Pick),
}

/// What a line of the picker picks: a preset by its name, or a model.
// Clone: the highlighted line is taken out of the list the picker makes for each key.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Preset(String),
    Model(Pick),
}

pub struct Picker {
    /// The line highlighted, among the presets and models shown.
    pub sel: usize,
    /// What the models are filtered by.
    pub filter: Composer,
    /// The connector of the conversation shown: its models come first, the first nine picked
    /// by Alt+1 to 9.
    pub first: Option<String>,
    /// The starred and hidden models, as they were when it opened: the order holds. Boxed: a
    /// copy of the settings is large beside the other dialogs' state.
    pub order: Box<alpaa_engine::config::Config>,
    /// Opened from the model's panel: Escape goes back to it.
    pub back: bool,
}

impl Picker {
    /// Opens on the model in use.
    pub fn new(
        connectors: &[ConnectorView],
        current: Option<&Pick>,
        order: &alpaa_engine::config::Config,
    ) -> Picker {
        let mut p = Picker {
            sel: 0,
            filter: Composer::default(),
            // Owned: the picker keeps them while it is open.
            first: current.map(|c| c.connector.clone()),
            order: Box::new(order.clone()),
            back: false,
        };
        p.sel = current
            .and_then(|c| {
                let o = connectors
                    .iter()
                    .find(|v| v.config.id == c.connector)
                    .map(Offering::of)?;
                p.lines(connectors).iter().position(|l| {
                    matches!(l, Line::Model(m)
                        if m.connector == c.connector && o.same(&m.model, &c.model))
                })
            })
            .unwrap_or_else(|| p.first_model(connectors));
        p
    }

    /// The connectors and their models whose name or account holds every word typed, the
    /// conversation's connector first.
    pub fn rows(&self, connectors: &[ConnectorView]) -> Vec<PickRow> {
        let words = filter_words(&self.filter.text);
        let first = connectors
            .iter()
            .position(|c| Some(&c.config.id) == self.first.as_ref());
        let order = first
            .into_iter()
            .chain((0..connectors.len()).filter(|k| Some(*k) != first));
        let mut rows = Vec::new();
        // Allocated: the presets' rows, a few, before the connectors'.
        let presets: Vec<PickRow> =
            alpaa_engine::presets::usable_among(&self.order.presets, connectors)
                .filter(|(_, p)| alpaa_engine::presets::found(&words, p))
                .map(|(at, _)| PickRow::Preset(at))
                .collect();
        if !presets.is_empty() {
            rows.push(PickRow::Presets);
            rows.extend(presets);
        }
        for k in order {
            let c = &connectors[k];
            let account = fold(&c.config.name);
            let o = Offering::of(c);
            let models: Vec<PickRow> = ordered(&c.config.id, &o.models(), &self.order)
                .into_iter()
                .filter(|m| {
                    words.is_empty()
                        || matches(&words, &o.label(m, texts::demo()), m, &c.config.name)
                })
                .map(|m| {
                    PickRow::Model(Pick {
                        connector: c.config.id.clone(),
                        model: m.to_string(),
                        effort: None,
                        speed: None,
                    })
                })
                .collect();
            // A server whose models are being read, or could not be, says so on its row.
            let says = c.listing.is_some() && words.iter().all(|w| account.contains(w.as_str()));
            if !models.is_empty() || says {
                rows.push(PickRow::Connector(k));
                rows.extend(models);
            }
        }
        rows
    }

    pub fn picks(&self, connectors: &[ConnectorView]) -> Vec<Pick> {
        self.rows(connectors)
            .into_iter()
            .filter_map(|r| match r {
                PickRow::Model(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    /// Every line the highlight goes through, the presets first.
    pub fn lines(&self, connectors: &[ConnectorView]) -> Vec<Line> {
        self.rows(connectors)
            .into_iter()
            .filter_map(|r| match r {
                PickRow::Model(p) => Some(Line::Model(p)),
                // Copied: the line names the preset it applies.
                PickRow::Preset(at) => Some(Line::Preset(self.order.presets[at].name.clone())),
                PickRow::Presets | PickRow::Connector(_) => None,
            })
            .collect()
    }

    /// The `n`-th model (from 1) of the conversation's connector, as Alt+`n` picks it.
    pub fn nth(&self, connectors: &[ConnectorView], n: usize) -> Option<Pick> {
        let first = self.first.as_ref()?;
        self.picks(connectors)
            .into_iter()
            .filter(|p| &p.connector == first)
            .nth(n.checked_sub(1)?)
    }

    pub fn step(&mut self, by: isize, connectors: &[ConnectorView]) {
        let n = self.lines(connectors).len();
        if n > 0 {
            self.sel = (self.sel as isize + by).clamp(0, n as isize - 1) as usize;
        }
    }

    /// The filter changed: the first model shown is highlighted, before a preset (the words
    /// typed most often name a model); a preset when no model is found.
    pub fn typed(&mut self, connectors: &[ConnectorView]) {
        self.sel = self.first_model(connectors);
    }

    /// Where the first model sits among the lines, after the presets; 0 with none.
    fn first_model(&self, connectors: &[ConnectorView]) -> usize {
        self.lines(connectors)
            .iter()
            .position(|l| matches!(l, Line::Model(_)))
            .unwrap_or(0)
    }
}
