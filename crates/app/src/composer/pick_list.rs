//! What the model list shows: the conversation's connector first, then every other connector,
//! each with its models one per line (starred first, hidden ones left out); found by the words
//! typed in its filter, and at most `PICK_ROWS` models at once: a server of one's own can offer
//! hundreds, and the filter finds the others. The filter has the keys while the list is open;
//! they go back to the panel under it, or to the field, when it closes.

use alpaa_core::Pick;
use alpaa_engine::ConnectorView;
use alpaa_engine::connect::Offering;
use alpaa_engine::picks::{filter_words, matches, ordered};
use alpaa_ui::{TextArea, TextAreaEvent, TextSize};
use gpui::{App, AppContext, Context, Entity, Focusable, Subscription, Window};

use super::Composer;
use crate::strings as s;

/// The most models the picker lays out at once.
pub(super) const PICK_ROWS: usize = 100;

/// A line of the list: the presets' heading or one of them, a connector's head (its name, its
/// usage), or one of its models.
pub(super) enum PickEntry {
    Presets,
    Preset(alpaa_engine::presets::Preset),
    /// The connector, by its place among the connectors.
    Connector(usize),
    Model(usize, Pick),
}

/// A model's name as the picker shows it on `c` (`Offering::label`).
pub(super) fn label_on(c: &ConnectorView, model: &str) -> String {
    Offering::of(c).label(model, s::demo())
}

/// The list's filter, and what its keys do: Escape closes the list, a change highlights the
/// first model found (the arrows and Enter come as the list's own actions).
pub(super) fn filter_field(
    window: &mut Window,
    cx: &mut Context<Composer>,
) -> (Entity<TextArea>, Subscription) {
    let filter = cx.new(|cx| {
        TextArea::new(window, cx)
            .placeholder_fn(s::picker_filter)
            .max_lines(1)
            .submit_on_enter(true)
            .text_size(TextSize::Sm)
    });
    let sub = cx.subscribe_in(
        &filter,
        window,
        |this: &mut Composer, _, ev: &TextAreaEvent, window, cx| match ev {
            TextAreaEvent::Cancel => this.leave_picker(window, cx),
            // The first model found, before a preset: the words typed most often name a model.
            TextAreaEvent::Changed => {
                this.picker_sel = this.first_model(cx);
                this.picker_scroll.scroll_to_item(0);
                cx.notify();
            }
            _ => {}
        },
    );
    (filter, sub)
}

impl Composer {
    /// The connector of the conversation shown (else of new conversations), by its place.
    pub(super) fn current_connector(&self, cx: &App) -> Option<usize> {
        let pick = self.current_pick(cx)?;
        self.model
            .read(cx)
            .connectors
            .iter()
            .position(|c| c.config.id == pick.connector)
    }

    /// The list's lines, and how many models were found past the last one shown. While
    /// nothing is typed, the conversation's connector comes first, then every other connector
    /// (its usage, its state); with words typed, only those with a model found, or a state to
    /// tell under a name found.
    pub(super) fn pick_entries(&self, cx: &App) -> (Vec<PickEntry>, usize) {
        let model = self.model.read(cx);
        let cfg = self.order_config(cx);
        let words = filter_words(self.picker_filter.read(cx).text());
        let first = self.current_connector(cx).filter(|_| words.is_empty());
        let (mut rows, mut shown, mut more) = (Vec::new(), 0, 0);
        // The presets first, under their heading: a set of choices picked in one line.
        let presets = self.shown_presets(&words, &cfg);
        if !presets.is_empty() {
            rows.push(PickEntry::Presets);
            rows.extend(presets.into_iter().map(PickEntry::Preset));
        }
        let order = first
            .into_iter()
            .chain((0..model.connectors.len()).filter(|k| Some(*k) != first));
        for k in order {
            let c = &model.connectors[k];
            let account = &c.config.name;
            let o = Offering::of(c);
            let mut found = ordered(&c.config.id, &o.models(), &cfg)
                .into_iter()
                .filter(|m| {
                    words.is_empty() || matches(&words, &o.label(m, s::demo()), m, account)
                });
            // Owned: each row keeps its picks (`PICK_ROWS` at most).
            let picks: Vec<Pick> = found
                .by_ref()
                .take(PICK_ROWS - shown)
                .map(|m| Pick {
                    connector: c.config.id.clone(),
                    model: m.to_string(),
                    effort: None,
                    speed: None,
                })
                .collect();
            more += found.count();
            shown += picks.len();
            let named = c.listing.is_some() && matches(&words, "", "", account);
            if words.is_empty() || !picks.is_empty() || named || Some(k) == first {
                rows.push(PickEntry::Connector(k));
            }
            rows.extend(picks.into_iter().map(|p| PickEntry::Model(k, p)));
        }
        (rows, more)
    }

    /// Every model the list shows, in its order.
    pub(super) fn picks(&self, cx: &App) -> Vec<Pick> {
        self.pick_entries(cx)
            .0
            .into_iter()
            .filter_map(|e| match e {
                PickEntry::Model(_, p) => Some(p),
                _ => None,
            })
            .collect()
    }

    /// The highlight moved: its line is scrolled into view (the connectors' heads sit between
    /// the models).
    pub(super) fn reveal_pick(&self, cx: &App) {
        let mut lines = 0;
        let row = self.pick_entries(cx).0.iter().position(|e| {
            let line = matches!(e, PickEntry::Model(..) | PickEntry::Preset(_));
            let hit = line && lines == self.picker_sel;
            if line {
                lines += 1;
            }
            hit
        });
        if let Some(row) = row {
            self.picker_scroll.scroll_to_item(row);
        }
    }

    /// Opens the list's filter, empty, with the keys.
    pub(super) fn enter_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker_filter.update(cx, |f, cx| f.clear(cx));
        self.picker_filter.read(cx).focus(window);
    }

    /// Escape in the list: back to the panel under it, else everything closes and the field gets
    /// the keys back if the filter had them.
    pub(super) fn leave_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel.is_some() {
            let keys = self.filter_has_keys(window, cx);
            self.close_picker(cx);
            if keys {
                self.focus_panel(window);
            }
        } else {
            self.close_model_menus(window, cx);
        }
    }

    /// Whether the list's filter has the keys.
    pub(super) fn filter_has_keys(&self, window: &Window, cx: &App) -> bool {
        self.picker_filter
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    }
}
