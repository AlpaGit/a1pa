//! The Shortcuts section (docs/INTERFACE.md §4, Clavier): every action of the window, grouped by
//! topic and called by what it does (`actions::listed`), and its keys as they apply now (a1pa's,
//! or the user's from `keys.toml`; a key another action took is no longer shown under this one).
//! Its keys are a button: clicked or pressed, it listens, and the next keys pressed replace them
//! (heard before any action runs, `intercept_keystrokes`): one key, or two in a row when the
//! second comes within a moment (`SECOND`); Escape leaves them as they were, Backspace or Delete
//! takes them all away, Tab goes on, a click elsewhere stops it. Keys that type or move (a
//! letter, Enter, Space, an arrow without Ctrl, Alt or Cmd) are not taken: they would take typing
//! from the fields. A key another action has too says so under the row, as do keys that begin
//! another action's two keys in a row or begin with its key (one of them now waits a moment), and
//! a change the file did not take; each line goes once it no longer holds. "Back to default"
//! shows where the file names the action, and gives it a1pa's keys again. Each change goes to the
//! file (`user_keys::write`), applies at once, and the window offers to undo it. The window only:
//! the terminal keeps its keys.

use std::time::Duration;

mod keymap;

use gpui::{
    Action, Context, Div, ElementId, InteractiveElement, IntoElement, KeymapVersion, Keystroke,
    ParentElement, SharedString, Styled, Subscription, Task, div, prelude::FluentBuilder,
};

use alpaa_ui::{Button, space};
use keymap::{Heard, applied, heard, spelled, taken_by, taken_words};

use super::{Settings, SettingsEvent, rows};
use crate::strings as s;
use crate::user_keys::{self, in_file, write::Unwritten};

/// How long the second key of a sequence may take: GPUI waits as long between two keys of a
/// binding.
const SECOND: Duration = Duration::from_secs(1);

/// The section's state while it shows.
#[derive(Default)]
pub(super) struct Shortcuts {
    /// Every action and its words, read when the section first draws, in the list's order; the
    /// same while it shows.
    actions: Vec<(Box<dyn Action>, SharedString)>,
    /// Each topic's title and how many of the actions above are its own, in order.
    groups: Vec<(&'static str, usize)>,
    /// What the rows do, made with them.
    hint: SharedString,
    /// Each action's keys as they apply, spelled, for the keymap's version they were read in:
    /// read again only when the keymap changes.
    keys: Option<(KeymapVersion, Vec<SharedString>)>,
    /// The action whose keys are listened for, and what hears them (dropped, it stops).
    listening: Option<(usize, Subscription)>,
    /// The first key of a sequence while the second may come, and what keeps it alone when it
    /// does not (dropped, it does nothing).
    first: Option<(Keystroke, Task<()>)>,
    /// The words said under a row (another action has its keys too, or the file did not take
    /// them), until they no longer hold.
    also: Option<Also>,
}

/// The words said under row `row`, and what keeps them true.
struct Also {
    row: usize,
    words: SharedString,
    holds: Holds,
}

/// What keeps the words under a row true.
enum Holds {
    /// The keys taken, and as spelled: while the row shows them (an Undo, or another change,
    /// gives it others) and they still meet another action's (`taken_by`, read again at each
    /// change of the keymap).
    Keys(Vec<Keystroke>, String),
    /// The keys file is not text: until a reading after the `told`th one reads it (repaired).
    NotText(u64),
    /// Until the row listens again or goes back to default.
    Once,
}

impl Settings {
    /// What the section does in one quiet line, then a card per topic: a row per action, its keys
    /// on the right.
    pub(super) fn render_shortcuts(&mut self, cx: &mut Context<Self>) -> Div {
        if self.shortcuts.actions.is_empty() {
            for g in crate::actions::listed::listed() {
                self.shortcuts.groups.push((g.title, g.actions.len()));
                self.shortcuts.actions.extend(g.actions);
            }
            self.shortcuts.hint = keymap::hint();
        }
        {
            // Shared: the keymap as it applies now (a count), read for this frame.
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let version = keymap.version();
            if self.shortcuts.keys.as_ref().map(|(v, _)| *v) != Some(version) {
                let keys: Vec<SharedString> = self
                    .shortcuts
                    .actions
                    .iter()
                    .map(|(action, _)| applied(&keymap, action.as_ref()))
                    .collect();
                // Words about keys taken, read again: gone once the row no longer shows them (an
                // Undo), or they meet no other action's any more.
                let shown = |row: usize, taken: &str| {
                    keys.get(row)
                        .is_some_and(|k| k.split(s::shortcuts_or()).any(|k| k == taken))
                };
                if let Some(also) = &self.shortcuts.also
                    && let Holds::Keys(taken, as_spelled) = &also.holds
                {
                    let words = self
                        .shortcuts
                        .actions
                        .get(also.row)
                        .filter(|_| shown(also.row, as_spelled))
                        .and_then(|(action, _)| taken_by(&keymap, action.as_ref(), taken))
                        .map(|(how, other)| taken_words(how, self.label_of(other), taken));
                    match words {
                        Some(words) => {
                            if let Some(also) = self.shortcuts.also.as_mut() {
                                also.words = words;
                            }
                        }
                        None => self.shortcuts.also = None,
                    }
                }
                self.shortcuts.keys = Some((version, keys));
            }
        }
        // Words about a file that is not text go once a later reading reads it.
        if let Some(Also {
            holds: Holds::NotText(told),
            ..
        }) = &self.shortcuts.also
            && user_keys::reading(cx).is_some_and(|(now, unread)| now != *told && !unread)
        {
            self.shortcuts.also = None;
        }
        let listening = self.shortcuts.listening.as_ref().map(|(at, _)| *at);
        // Allocated: what the row listening shows while its second key may come, once per frame
        // then.
        let then: Option<SharedString> = self.shortcuts.first.as_ref().map(|(k, _)| {
            s::shortcuts_then()
                .replace("{keys}", &spelled(std::slice::from_ref(k)))
                .into()
        });
        // Allocated: a card per topic, a row per action, once per frame while the section shows.
        let mut cards = Vec::with_capacity(self.shortcuts.groups.len());
        let mut at = 0;
        for &(title, count) in &self.shortcuts.groups {
            let mut list = Vec::with_capacity(count);
            for row in at..at + count {
                list.push(self.shortcut_row(row, listening, then.as_ref(), cx));
            }
            at += count;
            cards.push(rows::card(Some(title), list, cx));
        }
        // What the rows do, quiet above them: the list is long, a line under it would go unseen.
        div()
            .flex()
            .flex_col()
            .gap(space::S4)
            // Shared: the hint made with the rows (a count).
            .child(rows::note(self.shortcuts.hint.clone(), cx))
            .children(cards)
    }

    /// Row `at`: the action's words, the line said under it, its keys on a button.
    fn shortcut_row(
        &self,
        at: usize,
        listening: Option<usize>,
        then: Option<&SharedString>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some((action, label)) = self.shortcuts.actions.get(at) else {
            return div().into_any_element();
        };
        let name = action.name();
        let shown: SharedString = match (listening == Some(at), then) {
            // Shared: the words (a count).
            (true, Some(then)) => then.clone(),
            (true, None) => s::shortcuts_listening().into(),
            // Shared: the spelled keys (a count).
            (false, _) => self
                .shortcuts
                .keys
                .as_ref()
                .and_then(|(_, keys)| keys.get(at))
                .cloned()
                .unwrap_or_else(|| s::shortcuts_none().into()),
        };
        let id = |n: usize| ElementId::from((SharedString::new_static(name), n));
        // Quiet at rest (the keys in muted text, "None" fainter, a surface on hover and focus):
        // some two hundred rows, one filled while it listens.
        let none = listening != Some(at) && shown.as_ref() == s::shortcuts_none();
        let keys_button = Button::new(id(0), shown)
            .small()
            .faint(none)
            .when(listening != Some(at), Button::ghost)
            .on_click(cx.listener(move |this, _, _, cx| this.listen(at, cx)));
        // A click elsewhere stops the listening, keeping a first key pressed.
        let keys_button = div()
            .id(id(2))
            .when(listening == Some(at), |d| {
                d.on_mouse_down_out(cx.listener(|this, _, _, cx| this.stop_listening(true, cx)))
            })
            .child(keys_button);
        let mut control = div().flex().items_center().gap(space::S2);
        if user_keys::write::named(in_file(name), cx) {
            control = control.child(
                Button::new(id(1), s::shortcuts_default())
                    .small()
                    .ghost()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.shortcuts.also = None;
                        this.set_keys(at, None, cx);
                    })),
            );
        }
        let hint = self
            .shortcuts
            .also
            .as_ref()
            .filter(|also| also.row == at)
            // Shared: the row's words (a count).
            .map(|also| also.words.clone());
        // Shared: the row's own copy of the action's words (a count).
        rows::row_owned(label.clone(), hint, control.child(keys_button), cx).into_any_element()
    }

    /// Row `at` listens for new keys: the keys pressed go to it, none to an action, until they
    /// are taken, Escape or Tab is pressed, a click lands elsewhere, or the section or the page
    /// goes (`show_section`, `shown`).
    fn listen(&mut self, at: usize, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let heard = cx.intercept_keystrokes(move |event, _, cx| {
            // Copied: the keystroke outlives the event.
            let keystroke = event.keystroke.clone();
            let kept = this
                .update(cx, |this, cx| this.pressed(keystroke, cx))
                .unwrap_or(false);
            if kept {
                cx.stop_propagation();
            }
        });
        self.shortcuts.listening = Some((at, heard));
        self.shortcuts.first = None;
        self.shortcuts.also = None;
        cx.notify();
    }

    /// The row stops listening; a first key pressed is its key alone when `keep` says so.
    fn stop_listening(&mut self, keep: bool, cx: &mut Context<Self>) {
        let at = self.shortcuts.listening.take().map(|(at, _)| at);
        let first = self.shortcuts.first.take().map(|(k, _)| k);
        if let (Some(at), Some(first), true) = (at, first, keep) {
            self.take_keys(at, vec![first], cx);
        }
        cx.notify();
    }

    /// A key pressed while a row listens; whether it is the row's (no action gets it).
    fn pressed(&mut self, keystroke: Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(at) = self.shortcuts.listening.as_ref().map(|(at, _)| *at) else {
            return false;
        };
        match heard(self.shortcuts.first.is_some(), &keystroke) {
            Heard::Wait => true,
            Heard::GiveUp => {
                self.stop_listening(false, cx);
                true
            }
            Heard::Pass => {
                self.stop_listening(true, cx);
                false
            }
            Heard::Clear => {
                self.stop_listening(false, cx);
                self.set_keys(at, Some(Vec::new()), cx);
                true
            }
            Heard::First => {
                // Alone once the moment passes with no second key.
                let alone = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SECOND).await;
                    let _ = this.update(cx, |this, cx| this.stop_listening(true, cx));
                });
                self.shortcuts.first = Some((keystroke, alone));
                cx.notify();
                true
            }
            Heard::Second => {
                let first = self.shortcuts.first.take().map(|(k, _)| k);
                self.shortcuts.listening = None;
                // Allocated: the two keys, once per sequence taken.
                self.take_keys(at, first.into_iter().chain([keystroke]).collect(), cx);
                cx.notify();
                true
            }
        }
    }

    /// Row `at` takes `keys` (a key, or two in a row), said under it when another action has
    /// them too, or one of them now waits a moment for the other's second key.
    fn take_keys(&mut self, at: usize, keys: Vec<Keystroke>, cx: &mut Context<Self>) {
        // Allocated: the keys, written as the file writes them.
        let written: Vec<String> = keys.iter().map(Keystroke::unparse).collect();
        let words = {
            // Shared: the keymap as it applies now (a count), read for this question.
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            self.shortcuts
                .actions
                .get(at)
                .and_then(|(action, _)| taken_by(&keymap, action.as_ref(), &keys))
                .map(|(how, other)| taken_words(how, self.label_of(other), &keys))
        };
        // Allocated: the keys as the row shows them, kept with the words to tell when they go.
        let as_spelled = spelled(&keys);
        self.shortcuts.also = words.map(|words| Also {
            row: at,
            words,
            holds: Holds::Keys(keys, as_spelled),
        });
        self.set_keys(at, Some(vec![written.join(" ")]), cx);
    }

    /// How the list names `action`; None for one of a component's.
    fn label_of(&self, action: &dyn Action) -> Option<&str> {
        self.shortcuts
            .actions
            .iter()
            .find(|(a, _)| a.partial_eq(action))
            .map(|(_, label)| label.as_ref())
    }

    /// Row `at`'s action given `keys` (empty: none; None: a1pa's own again): the window writes
    /// them and offers to undo it.
    fn set_keys(&mut self, at: usize, keys: Option<Vec<String>>, cx: &mut Context<Self>) {
        if let Some((action, label)) = self.shortcuts.actions.get(at) {
            cx.emit(SettingsEvent::SetKeys {
                action: in_file(action.name()),
                // Shared: the name the notice says (a count).
                label: label.clone(),
                keys,
            });
        }
        cx.notify();
    }

    /// The keys file did not take the change of `action` (by its name in the file): said under
    /// its row.
    pub(crate) fn keys_unwritten(
        &mut self,
        action: &'static str,
        why: Unwritten,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self
            .shortcuts
            .actions
            .iter()
            .position(|(a, _)| in_file(a.name()) == action)
        else {
            return;
        };
        let (words, holds): (SharedString, _) = match why {
            Unwritten::NotText => {
                let told = user_keys::reading(cx).map_or(0, |(told, _)| told);
                (s::shortcuts_not_text().into(), Holds::NotText(told))
            }
            // Allocated: the system's words in the row's line, once per failure.
            Unwritten::Io(e) => (
                s::shortcuts_not_written().replace("{why}", &e).into(),
                Holds::Once,
            ),
        };
        self.shortcuts.also = Some(Also {
            row: at,
            words,
            holds,
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
