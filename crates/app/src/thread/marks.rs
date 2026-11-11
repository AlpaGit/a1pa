//! The changes of model or account in the thread (`alpaa_engine::marks`): one quiet line where
//! each happened, before the message the user sent on the new pick, or before the reply the
//! automatic switch moved. A reply still being written has no item yet: the switch's line waits
//! in the note's row, before it, until the reply is logged and carries the line itself.

use alpaa_engine::ConnectorView;
use alpaa_engine::marks::Mark;
use gpui::{App, Context, IntoElement, ParentElement, Styled, Window, div};

use super::{Row, ThreadView};
use crate::connect::model_label;
use crate::model::{Item, Model, Thread};
use crate::strings as s;
use alpaa_ui::space;

/// Where a change's line goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// Before the item starting at this message.
    Before(u64),
    /// Before the reply being written, which will start at this message.
    Waiting(u64),
}

/// A change as the thread says it: from which connector and model to which, and the automatic
/// switch's reason (empty: the user's own change).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Said<'a> {
    pub place: Place,
    /// The user's own change (else the automatic switch's).
    pub user: bool,
    pub from: &'a (String, String),
    pub to: &'a (String, String),
    pub why: &'a str,
}

/// The changes the items loaded show. The user's goes before the first of their messages at or
/// after it; the switch's before the first item at or after it, or before the reply being
/// written when nothing is logged after it yet (`at_end`: the items reach the conversation's
/// end). A mark before the first message loaded (`from`) is not placed: what it goes before may
/// not be loaded. Changes at one place say one, from the first's start to the last's end, and
/// none if it ends where it started.
pub(super) fn placed<'a>(
    marks: &'a [Mark],
    items: &[Item],
    from: u64,
    at_end: bool,
) -> Vec<Said<'a>> {
    let mut out: Vec<Said> = Vec::new();
    for m in marks.iter().filter(|m| m.at >= from) {
        let k = items.partition_point(|i| i.first() < m.at);
        // The user's change takes effect at their next message, unless it asked waiting
        // messages again: then, like the switch's, before the reply it brings.
        let next_message = m.by_user() && !m.asks_again();
        let found = if next_message {
            items[k..].iter().find(|i| matches!(i, Item::User { .. }))
        } else {
            items.get(k)
        };
        let place = match found {
            Some(i) => Place::Before(i.first()),
            None if !next_message && at_end => Place::Waiting(m.at),
            None => continue,
        };
        match out.last_mut() {
            Some(said) if said.place == place => {
                said.to = &m.to;
                if !m.by_user() {
                    said.why = &m.why;
                    said.user = false;
                }
            }
            _ => out.push(Said {
                place,
                user: m.by_user(),
                from: &m.from,
                to: &m.to,
                why: &m.why,
            }),
        }
    }
    out.retain(|said| said.from != said.to);
    out
}

/// A change in words: the switch's as it moved ("Moved from A to B: signed out"), the user's from
/// one model to the other, each with its account when the account changed.
pub(super) fn line(said: &Said, connectors: &[ConnectorView]) -> String {
    let name = |id: &str| {
        connectors
            .iter()
            .find(|v| v.config.id == id)
            .map_or(id.to_string(), |v| v.config.name.clone())
    };
    if !said.user {
        return s::switched()
            .replace("{to}", &name(&said.to.0))
            .replace("{from}", &name(&said.from.0))
            .replace("{why}", &s::switch_why(said.why));
    }
    let same_account = said.from.0 == said.to.0;
    let say = |(connector, model): &(String, String)| {
        let model = model_label(model);
        if same_account {
            model
        } else {
            s::pick_label()
                .replace("{model}", &model)
                .replace("{account}", &name(connector))
        }
    };
    s::pick_changed()
        .replace("{from}", &say(said.from))
        .replace("{to}", &say(said.to))
}

/// Where the switch's line waits for the reply being written in conversation `id` (`t`): the
/// note's place.
pub(super) fn waiting(model: &Model, id: Option<&str>, t: &Thread) -> Option<u64> {
    let marks = &model.meta(id?)?.marks;
    placed(marks, &t.items, t.loaded_from, !t.windowed())
        .iter()
        .rev()
        .find_map(|said| match said.place {
            Place::Waiting(at) => Some(at),
            Place::Before(_) => None,
        })
}

impl ThreadView {
    /// The line of the change at `place` in the conversation shown, if one goes there.
    fn change_at(&self, place: Place, cx: &App) -> Option<String> {
        let model = self.model.read(cx);
        let t = model.thread_of(self.id.as_deref())?;
        let marks = &model.meta(self.id.as_deref()?)?.marks;
        if marks.is_empty() {
            return None;
        }
        placed(marks, &t.items, t.loaded_from, !t.windowed())
            .iter()
            .find(|said| said.place == place)
            .map(|said| line(said, &model.connectors))
    }

    /// The note's line: the change waiting for its reply.
    pub(super) fn note_line(&self, at: u64, cx: &App) -> String {
        self.change_at(Place::Waiting(at), cx).unwrap_or_default()
    }

    /// A row, or the line of its turn's details that takes its place, or goes over it
    /// (`folds`).
    pub(super) fn render_marked(
        &mut self,
        row: Row,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Row::Item(first) = row else {
            return self.render_marked_row(row, window, cx);
        };
        match self.folds.place(first) {
            alpaa_engine::fold::Place::Line { turn, open: false } => {
                let ring = self.cursor_on(first, window, cx);
                let line = self.render_fold_line(turn, false, ring, cx);
                // A turn that starts here keeps its other versions in reach.
                match self
                    .versions_of(first)
                    .map(|(shown, all)| self.render_versions(first, shown, all, cx))
                {
                    Some(versions) => div()
                        .flex()
                        .flex_col()
                        .gap(space::S1)
                        .child(line)
                        .child(versions)
                        .into_any_element(),
                    None => line,
                }
            }
            alpaa_engine::fold::Place::Line { turn, open: true } => {
                let line = self.render_fold_line(turn, true, false, cx);
                let body = self.render_marked_row(row, window, cx);
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S4)
                    .child(line)
                    .child(body)
                    .into_any_element()
            }
            _ => self.render_marked_row(row, window, cx),
        }
    }

    /// A row: a message with the cursor's ring and menu (`cursor`), after the line of the change
    /// that goes before it.
    fn render_marked_row(
        &mut self,
        row: Row,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if row == Row::Decisions {
            return self.render_decisions(window, cx);
        }
        let first = match row {
            Row::Item(first) => Some(first),
            _ => None,
        };
        let change = first.and_then(|f| self.change_at(Place::Before(f), cx));
        // Smart-Compact going on or off before the same message: its own line, after.
        let turned = first.and_then(|f| self.turned_at(f, cx));
        let revealed = first.is_some_and(|f| self.cursor_on(f, window, cx));
        let body = self.render_body(row, revealed, cx);
        let body = match first {
            Some(f) => self.with_cursor(f, body, window, cx),
            None => body,
        };
        // The coding agent's approvals asked after this item's messages, under it: where they
        // happened, before what came after (`asks`).
        let body = match first.and_then(|f| self.render_asks(f, cx)) {
            Some(asks) => div()
                .flex()
                .flex_col()
                .gap(space::S4)
                .child(body)
                .child(asks)
                .into_any_element(),
            None => body,
        };
        if change.is_none() && turned.is_none() {
            return body;
        }
        div()
            .flex()
            .flex_col()
            .gap(space::S4)
            .children(change.map(|line| Self::quiet(line, cx)))
            // Allocated: `quiet` owns its line, as the change of model's is built.
            .children(turned.map(|line| Self::quiet(line.to_string(), cx)))
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(at: u64, from: &str, to: &str, why: &str) -> Mark {
        Mark {
            at,
            from: ("c".into(), from.into()),
            to: ("c".into(), to.into()),
            why: why.into(),
        }
    }

    fn user(first: u64) -> Item {
        Item::User {
            first,
            text: "q".into(),
            images: std::sync::Arc::new([]),
            files: None,
        }
    }

    fn agent(first: u64) -> Item {
        Item::Agent {
            first,
            text: "a".into(),
        }
    }

    /// The user's change goes before the message they sent next, even one made while a reply
    /// was being logged; the switch's before the reply it moved, or before the reply being
    /// written; changes at one place say one, and none when they come back.
    #[test]
    fn each_change_goes_where_it_happened() {
        let items = [user(0), agent(1), user(2), agent(3), user(5), agent(6)];
        let marks = [
            mark(2, "a", "b", ""),
            mark(4, "b", "c", ""),
            mark(6, "c", "d", "signed out"),
        ];
        let said = placed(&marks, &items, 0, true);
        let places: Vec<Place> = said.iter().map(|s| s.place).collect();
        assert_eq!(
            places,
            [Place::Before(2), Place::Before(5), Place::Before(6)]
        );
        assert_eq!(said[2].why, "signed out");

        // Two changes before message 5: one line, and none once back where it started.
        let back = [mark(4, "b", "c", ""), mark(5, "c", "b", "")];
        assert!(placed(&back, &items, 0, true).is_empty());

        // The switch moved the reply being written: before it, waiting; not in a window that
        // does not reach the end, nor a user's change not sent yet.
        let waiting = [mark(7, "c", "d", "unavailable"), mark(7, "d", "e", "")];
        let said = placed(&waiting, &items, 0, true);
        assert_eq!(said.len(), 1);
        assert_eq!(said[0].place, Place::Waiting(7));
        assert!(placed(&waiting, &items, 0, false).is_empty());

        // A change that asked a waiting message again (a refusal): before the reply it brought,
        // said as the user's.
        let again = [Mark {
            why: alpaa_engine::marks::ASKED_AGAIN.into(),
            ..mark(3, "a", "b", "")
        }];
        let refused = [user(0), agent(1), user(2), agent(3), user(4)];
        let said = placed(&again, &refused, 0, true);
        assert_eq!(said[0].place, Place::Before(3));
        assert!(said[0].user);

        // Before the first message loaded: not placed.
        assert!(placed(&marks[..1], &items[2..], 2, true).len() == 1);
        assert!(placed(&marks[..1], &items[3..], 3, true).is_empty());
    }

    /// A change says the models, and the accounts when they changed.
    #[test]
    fn a_change_names_the_account_only_when_it_changed() {
        let same = Mark {
            at: 1,
            from: ("c".into(), "gpt-5".into()),
            to: ("c".into(), "gpt-5-mini".into()),
            why: String::new(),
        };
        let other = Mark {
            to: ("d".into(), "gpt-5".into()),
            ..same.clone()
        };
        let items = [user(0), user(1)];
        let line_of = |m: &Mark| {
            let marks = [m.clone()];
            let said = placed(&marks, &items, 0, true);
            line(&said[0], &[])
        };
        let a = line_of(&same);
        assert!(a.contains(&model_label("gpt-5")) && a.contains(&model_label("gpt-5-mini")));
        assert!(!a.contains(" c"), "{a}");
        let b = line_of(&other);
        assert!(b.contains(" c") && b.contains(" d"), "{b}");
    }
}
