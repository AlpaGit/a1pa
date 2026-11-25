//! What the model list shows, in two steps (`pick_accounts`): first the accounts, one per line
//! with its usage, then the models of the one chosen, one per line (starred first, hidden ones
//! left out). Words typed in the first step find models in every account at once, the
//! conversation's first; in the second, in that account. At most `PICK_ROWS` models at once: a
//! server of one's own can offer hundreds, and the filter finds the others. With one connector,
//! its models show at once. The filter has the keys while the list is open; they go back to the
//! panel under it, or to the field, when it closes.

use alpaa_core::Pick;
use alpaa_engine::ConnectorView;
use alpaa_engine::connect::Offering;
use alpaa_engine::picks::{filter_words, matches, ordered};
use alpaa_ui::{TextArea, TextAreaEvent, TextSize};
use gpui::{App, AppContext, Context, Entity, Focusable, Subscription, Window};

use super::Composer;
use crate::list_moves::Move;
use crate::strings as s;

/// The most models the picker lays out at once.
pub(super) const PICK_ROWS: usize = 100;

/// A line of the list: the presets' heading or one of them, an account of the first step, a
/// connector's head (its name, its usage) over its models, or one of its models.
pub(super) enum PickEntry {
    Presets,
    Preset(alpaa_engine::presets::Preset),
    /// An account to choose, by its place among the connectors.
    Account(usize),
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
        let chosen = self.chosen_account(cx);
        // The conversation's account first, its models found first by the words typed.
        let first = self.current_connector(cx).filter(|_| chosen.is_none());
        let (mut rows, mut shown, mut more) = (Vec::new(), 0, 0);
        // The presets first, under their heading: a set of choices picked in one line. They
        // belong to no account: never among one's models.
        let presets = match chosen {
            Some(_) => Vec::new(),
            None => self.shown_presets(&words, &cfg),
        };
        if !presets.is_empty() {
            rows.push(PickEntry::Presets);
            rows.extend(presets.into_iter().map(PickEntry::Preset));
        }
        // The first step: every account, in the settings' order (each keeps its place from one
        // opening to the next), the conversation's highlighted.
        if chosen.is_none() && words.is_empty() && model.connectors.len() > 1 {
            rows.extend((0..model.connectors.len()).map(PickEntry::Account));
            return (rows, 0);
        }
        // The account chosen alone, else the conversation's, then every other.
        let everyone = chosen.is_none().then(|| {
            first
                .into_iter()
                .chain((0..model.connectors.len()).filter(move |k| Some(*k) != first))
        });
        let order = chosen.into_iter().chain(everyone.into_iter().flatten());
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
            if words.is_empty() || !picks.is_empty() || named {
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

    /// The highlight a page of lines up or down, or at either end of the list.
    pub(super) fn pick_jump(&mut self, m: Move, cx: &mut Context<Self>) {
        // Allocated: the list's entries, once per key (as the arrows read them). A page is
        // measured on the entries as drawn, a connector's head or an account's gauge between
        // the lines the highlight stops at.
        let (entries, _) = self.pick_entries(cx);
        let line = |e: &PickEntry| {
            matches!(
                e,
                PickEntry::Model(..) | PickEntry::Preset(_) | PickEntry::Account(_)
            )
        };
        let Some(at) = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| line(e))
            .nth(self.picker_sel)
            .map(|(k, _)| k)
        else {
            return;
        };
        let scroll = &self.picker_scroll;
        // Its children are the entries: each from its top to the next one's. Before the list's
        // first frame (a key in the same instant it opens) no entry is measured: a row each.
        let height = |k: usize| match (scroll.bounds_for_item(k), scroll.bounds_for_item(k + 1)) {
            (Some(a), Some(b)) => b.top() - a.top(),
            (Some(a), None) => a.size.height,
            (None, _) => alpaa_ui::size::ROW,
        };
        let shown = scroll.bounds().size.height;
        let stops = |k: usize| line(&entries[k]);
        if let Some(to) = crate::list_moves::moved(at, entries.len(), shown, height, m, stops) {
            self.picker_sel = entries[..to].iter().filter(|e| line(e)).count();
            self.reveal_pick(cx);
            cx.notify();
        }
    }

    /// The highlight moved: its line is scrolled into view (the connectors' heads sit between
    /// the models).
    pub(super) fn reveal_pick(&self, cx: &App) {
        let mut lines = 0;
        let row = self.pick_entries(cx).0.iter().position(|e| {
            let line = matches!(
                e,
                PickEntry::Model(..) | PickEntry::Preset(_) | PickEntry::Account(_)
            );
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
        // From an account's models: back to the accounts first.
        if self.back_to_accounts(window, cx) {
            return;
        }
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
