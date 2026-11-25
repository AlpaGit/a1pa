//! The model list's keys, while its filter has them: arrows, a page and either end, Enter;
//! Shift+Enter gives the highlighted model the next message too; Cmd/Ctrl+1 to 9 pick the first
//! nine lines; Cmd/Ctrl+Shift+Up and Down go to the connector before or after.

use alpaa_core::Pick;
use gpui::{Context, Div, InteractiveElement};

use super::Composer;
use crate::actions::{
    ConfirmItem, DropItem, FavoriteItem, NextConnector, OpenConversation1, OpenConversation2,
    OpenConversation3, OpenConversation4, OpenConversation5, OpenConversation6, OpenConversation7,
    OpenConversation8, OpenConversation9, PageDown, PageUp, PreviousConnector, ScrollToEnd,
    ScrollToStart, SelectNextItem, SelectPreviousItem, ToggleItem,
};
use crate::list_moves::Move;

impl Composer {
    /// While the list is open, the filter's keys drive it: arrows and Enter; Cmd/Ctrl+1 to 9
    /// pick the first nine lines (the keys that open the N-th conversation elsewhere);
    /// Cmd/Ctrl+Shift+Up and Down go to the connector before or after.
    pub(super) fn picker_keys(&self, d: Div, cx: &mut Context<Self>) -> Div {
        d.on_action(cx.listener(|this, _: &SelectNextItem, _, cx| {
            let n = this.choices(cx).len();
            this.picker_sel = (this.picker_sel + 1).min(n.saturating_sub(1));
            this.reveal_pick(cx);
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &SelectPreviousItem, _, cx| {
            this.picker_sel = this.picker_sel.saturating_sub(1);
            this.reveal_pick(cx);
            cx.notify();
        }))
        // A page of lines, and either end (Cmd/Ctrl+Home and End: the filter keeps its own).
        .on_action(cx.listener(|this, _: &PageUp, _, cx| this.pick_jump(Move::PageUp, cx)))
        .on_action(cx.listener(|this, _: &PageDown, _, cx| this.pick_jump(Move::PageDown, cx)))
        .on_action(cx.listener(|this, _: &ScrollToStart, _, cx| this.pick_jump(Move::First, cx)))
        .on_action(cx.listener(|this, _: &ScrollToEnd, _, cx| this.pick_jump(Move::Last, cx)))
        .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
            if let Some(ch) = this.choices(cx).into_iter().nth(this.picker_sel) {
                this.choose(ch, window, cx);
            }
        }))
        // Shift+Enter: the highlighted model gets the next message too, or no longer.
        .on_action(cx.listener(|this, _: &ToggleItem, _, cx| {
            if let Some(p) = this.highlighted_model(cx) {
                this.toggle_also(p, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &FavoriteItem, _, cx| {
            if let Some(p) = this.highlighted_model(cx) {
                this.star(&p, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &DropItem, window, cx| {
            if let Some(p) = this.highlighted_model(cx) {
                this.hide(&p, window, cx);
            }
        }))
        // Among an account's models, the next account's; elsewhere, the next connector's models.
        .on_action(cx.listener(|this, _: &NextConnector, w, cx| {
            if !this.step_account(true, w, cx) {
                this.picker_jump(true, cx)
            }
        }))
        .on_action(cx.listener(|this, _: &PreviousConnector, w, cx| {
            if !this.step_account(false, w, cx) {
                this.picker_jump(false, cx)
            }
        }))
        .on_action(cx.listener(|this, _: &OpenConversation1, w, cx| this.pick_nth(1, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation2, w, cx| this.pick_nth(2, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation3, w, cx| this.pick_nth(3, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation4, w, cx| this.pick_nth(4, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation5, w, cx| this.pick_nth(5, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation6, w, cx| this.pick_nth(6, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation7, w, cx| this.pick_nth(7, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation8, w, cx| this.pick_nth(8, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation9, w, cx| this.pick_nth(9, w, cx)))
    }

    /// The `n`-th line of the list (from 1), the digit it shows while Cmd/Ctrl is held; nothing
    /// past its end.
    fn pick_nth(&mut self, n: usize, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if let Some(ch) = n
            .checked_sub(1)
            .and_then(|k| self.choices(cx).into_iter().nth(k))
        {
            self.choose(ch, window, cx);
        }
    }

    /// The highlight goes to the first model of the connector after (or before) its own.
    fn picker_jump(&mut self, down: bool, cx: &mut Context<Self>) {
        let picks = self.picks(cx);
        // The presets before the models: from one, down is the first model.
        let presets = self.choices(cx).len() - picks.len();
        let jump = match self.picker_sel.checked_sub(presets) {
            Some(at) => connector_jump(&picks, at, down).map(|k| k + presets),
            None => (down && !picks.is_empty()).then_some(presets),
        };
        if let Some(k) = jump {
            self.picker_sel = k;
            self.reveal_pick(cx);
            cx.notify();
        }
    }
}

/// Where the highlight goes from `at` to the first model of the next connector (or the
/// previous one), among `picks` in the list's order; None at either end.
fn connector_jump(picks: &[Pick], at: usize, down: bool) -> Option<usize> {
    let here = &picks.get(at)?.connector;
    let start = picks.iter().position(|p| &p.connector == here)?;
    if down {
        picks[start..]
            .iter()
            .position(|p| &p.connector != here)
            .map(|k| start + k)
    } else {
        let before = &picks.get(start.checked_sub(1)?)?.connector;
        picks.iter().position(|p| &p.connector == before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(c: &str, m: &str) -> Pick {
        Pick {
            connector: c.into(),
            model: m.into(),
            effort: None,
            speed: None,
        }
    }

    /// From anywhere in a connector's models, the jump lands on the first model of the next
    /// connector, or of the one before; nothing past either end.
    #[test]
    fn the_jump_goes_to_the_first_model_of_the_next_connector() {
        let picks = [
            p("a", "1"),
            p("a", "2"),
            p("b", "1"),
            p("c", "1"),
            p("c", "2"),
        ];
        assert_eq!(connector_jump(&picks, 1, true), Some(2));
        assert_eq!(connector_jump(&picks, 2, true), Some(3));
        assert_eq!(connector_jump(&picks, 4, true), None);
        assert_eq!(connector_jump(&picks, 4, false), Some(2));
        assert_eq!(connector_jump(&picks, 2, false), Some(0));
        assert_eq!(connector_jump(&picks, 0, false), None);
    }
}
