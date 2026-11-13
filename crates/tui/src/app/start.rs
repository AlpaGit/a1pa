//! Where the terminal opens, as its launch options ask (`launch::Start`), and the line it says on
//! quitting: the conversation shown, and how to come back to it.

use crate::launch::Start;
use crate::port::Port;
use crate::texts;

use super::App;

impl<P: Port> App<P> {
    /// Opens where `start` asks, now if the list holds it, else once the engine's list does.
    /// `told`: whether the list the terminal started with is the engine's (a host's is; a
    /// client's comes with its link to the host).
    pub fn start_on(&mut self, start: Start, told: bool) {
        self.start = Some(start);
        self.list_told |= told;
        self.try_start();
    }

    /// The conversation the launch options asked for, opened once the list holds it. The
    /// engine's list (`list_told`) that holds it not says so under the field.
    pub(super) fn try_start(&mut self) {
        let Some(start) = &self.start else {
            return;
        };
        // The one used last waits for the engine's list (the fresh one opened at start is not
        // it); one named is opened as soon as it shows. Owned: the id leaves the list's borrow
        // to be selected.
        let found = match start {
            Start::Last if !self.list_told => return,
            Start::Last => {
                let fresh = self.fresh_start.as_deref();
                // Allocated: the families, once, when the start is decided.
                let families = self.families();
                families
                    .iter()
                    .map(|f| f.latest.id.as_str())
                    .find(|id| Some(*id) != fresh)
                    .map(str::to_string)
            }
            Start::Id(id) => self
                .list
                .iter()
                .find(|m| m.id == *id && m.trashed.is_none())
                .map(|m| m.id.clone()),
        };
        if found.is_none() && !self.list_told {
            return;
        }
        let start = self.start.take();
        let in_trash = |id: &str| self.list.iter().any(|m| m.id == id && m.trashed.is_some());
        // Owned: the line under the field, once.
        self.said_line = match (&found, start) {
            (Some(_), _) => None,
            (None, Some(Start::Id(id))) if in_trash(&id) => {
                Some(texts::conversation_in_trash().replace("{id}", &id).into())
            }
            (None, Some(Start::Id(id))) => {
                Some(texts::no_such_conversation().replace("{id}", &id).into())
            }
            (None, _) => Some(texts::nothing_to_resume().into()),
        };
        if let Some(id) = found {
            self.select(&id);
        }
    }

    /// The line said on quitting: the conversation shown, and the command that opens it again.
    /// None when none is shown, or a new one nothing was written in.
    pub fn epilogue(&self) -> Option<String> {
        let id = self.current.as_deref()?;
        let meta = self.meta(id).filter(|m| m.trashed.is_none())?;
        let empty = self
            .threads
            .get(id)
            .is_none_or(|t| t.count.unwrap_or(0) == 0 && t.roots.is_empty());
        if empty && meta.title.trim().is_empty() {
            return None;
        }
        // Printed past the screen, where nothing strips what a title may hold: a control
        // character is a space. Owned: the title as the list says it, once on quitting.
        let title: String = crate::items::title(meta)
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        // Owned: the command and the line, once on quitting.
        let command = format!("a1pa-tui --conversation {id}");
        Some(
            texts::resume_line()
                .replace("{title}", &title)
                .replace("{command}", &command),
        )
    }
}

#[cfg(test)]
mod tests {
    use alpaa_engine::EngineEvent;

    use crate::app::App;
    use crate::app::tests::{FakePort, at, meta};
    use crate::launch::Start;

    fn list() -> Vec<alpaa_engine::conversations::Meta> {
        let mut trashed = meta("t", "Corbeille", at(12));
        trashed.trashed = Some(at(12));
        vec![
            meta("a", "Architecture du flux d'événements", at(9)),
            meta("b", "Plan de migration vers Postgres", at(11)),
            trashed,
        ]
    }

    /// `--continue` opens the conversation used last, `--conversation` the one named (never one
    /// in the trash), once the list holds it; quitting then says how to come back to it.
    #[test]
    fn the_terminal_opens_where_asked_and_says_how_to_come_back() {
        let mut a = App::new(FakePort::default(), list(), Vec::new());
        a.start_on(Start::Last, true);
        assert_eq!(a.current.as_deref(), Some("b"));
        let line = a.epilogue().expect("the line said on quitting");
        assert!(line.contains("Plan de migration vers Postgres"), "{line}");
        assert!(line.contains("a1pa-tui --conversation b"), "{line}");
        // A client: its list comes after the first frame, then its link. The one named opens as
        // it shows; the one used last waits for the link (the fresh one opened meanwhile is not it).
        let mut a = App::new(FakePort::default(), Vec::new(), Vec::new());
        a.start_on(Start::Id("a".into()), false);
        a.apply(EngineEvent::Conversations(list()));
        assert_eq!(a.current.as_deref(), Some("a"));
        let mut a = App::new(FakePort::default(), Vec::new(), Vec::new());
        a.start_on(Start::Last, false);
        a.apply(EngineEvent::Conversations(list()));
        assert_ne!(a.current.as_deref(), Some("b"));
        a.linked(alpaa_engine::host::LinkState::Connected);
        assert_eq!(a.current.as_deref(), Some("b"));
        // An id the list does not hold: said under the field, the conversation shown stays.
        let mut a = App::new(FakePort::default(), list(), Vec::new());
        a.start_on(Start::Id("t".into()), true);
        assert_eq!(a.current.as_deref(), Some("b"));
        assert!(a.said_line.as_deref().is_some_and(|l| l.contains(": t")));
    }
}
