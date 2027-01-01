//! `rename_chat`: an agent renames its own conversation, or one its sub-agents work in
//! (docs/MEMORY.md §7.2). A title the user wrote stays, unless they asked the agent for another:
//! `Meta::titled` says whose each one is since it is kept.

use std::sync::Arc;

use serde_json::Value;

use super::prompt;
use super::tools::field;
use crate::Inner;
use crate::conversations::{Meta, RENAME_CHAT, Titled, title_from};

/// How many former short names a conversation keeps (`Meta::known_as`).
const KNOWN: usize = 4;

impl Inner {
    /// Tool `rename_chat`, called by conversation `caller`'s agent with `input`: what it answers.
    pub(super) async fn rename_chat(self: &Arc<Self>, caller: &str, input: &Value) -> String {
        let title = one_line(field(input, "title").unwrap_or_default());
        if title.is_empty() {
            return prompt::NEEDS_TITLE.into();
        }
        let id = field(input, "id").unwrap_or(caller);
        let own = self.family(caller);
        if !own.iter().any(|f| f == id) && !self.descendants(caller).iter().any(|d| d == id) {
            return prompt::NOT_YOURS.into();
        }
        let asked = input.get("asked").and_then(Value::as_bool) == Some(true);
        // Its journal open, to read its first words; one that does not open is told by its meta.
        let _open = self.chat(id).await;
        let opening = crate::titles::opening(self, id);
        // Copied: compared past the list's lock.
        let Some(now) = self.convs.lock().get(id).cloned() else {
            return prompt::no_chat(id);
        };
        if now.title == title {
            return prompt::same_title(&title);
        }
        if !asked && self.is_users(&now, opening.as_ref()) {
            return prompt::users_title(&now.title);
        }
        // Its branches are one row with it: renamed together, as the user renames them, but for
        // one the user named apart, or renamed since it was looked at.
        let family = self.family(id);
        let kept = |m: &Meta| match m.id == id {
            true => m.title != now.title,
            false => !asked && m.titled == Some(Titled::User),
        };
        let takes: Vec<&str> = {
            let convs = self.convs.lock();
            let free = |f: &&str| convs.get(f).is_some_and(|m| !kept(m));
            family.iter().map(String::as_str).filter(free).collect()
        };
        if !takes.contains(&id) {
            let title = self.convs.lock().get(id).map(|m| m.title.clone());
            return prompt::users_title(&title.unwrap_or_default());
        }
        // Asked for by the user, it is theirs.
        let by = if asked { Titled::User } else { Titled::Agent };
        self.retitle(&takes, &title, Some(by));
        self.emit_conversations();
        prompt::renamed(id, &title)
    }

    /// Conversations `ids` are called `title` from now on, given by `by` (None: by a1pa). The
    /// short name each had in its room still reaches it.
    pub(crate) fn retitle(&self, ids: &[&str], title: &str, by: Option<Titled>) {
        let projects = self.projects.get();
        let mut convs = self.convs.lock();
        // Read before any changes: a name goes by those of the others.
        let had: Vec<Option<String>> = {
            // Borrowed: the list's own metas, once per renaming.
            let list: Vec<&Meta> = convs.iter().collect();
            ids.iter()
                .map(|id| {
                    let m = convs.get(id).filter(|m| !m.title.is_empty())?;
                    crate::rooms::handle_in_room(&list, m, &projects)
                        .or_else(|| Some(crate::rooms::handle_of(&m.title)))
                })
                .collect()
        };
        let new = crate::rooms::handle_of(title);
        for (id, had) in ids.iter().zip(had) {
            convs.update(id, |m| {
                // Owned: the meta keeps its title.
                m.title = title.to_string();
                m.titled = by;
                m.known_as.retain(|k| *k != new && Some(k) != had.as_ref());
                m.known_as.extend(had.filter(|h| *h != new));
                let over = m.known_as.len().saturating_sub(KNOWN);
                m.known_as.drain(..over);
            });
        }
    }

    /// Conversation `id` and its branches out of the trash: one row of the list.
    fn family(&self, id: &str) -> Vec<String> {
        let convs = self.convs.lock();
        let Some(root) = super::archive::branch_root(&convs, id) else {
            // Owned: the ids outlive the list's lock.
            return vec![id.to_string()];
        };
        let of = |m: &&Meta| super::archive::reaches(&convs, &m.id, &root.id, false);
        convs
            .iter()
            .filter(|m| m.trashed.is_none() || m.id == id)
            .filter(of)
            .map(|m| m.id.clone())
            .collect()
    }

    /// Whether the title of `m` is the user's own; `opening`: its first message and the reply to
    /// it. In a conversation of before it was kept, only one that nothing else can have given is
    /// known to be theirs: not its first line, nor the one it was made with (a sub-agent's, a
    /// branch's, an import's), nor one a quick model may have written.
    fn is_users(&self, m: &Meta, opening: Option<&(String, Option<String>)>) -> bool {
        if m.titled.is_some() || m.prompt >= RENAME_CHAT || m.title.is_empty() {
            return m.titled == Some(Titled::User);
        }
        let given = m.launched_by.is_some()
            || m.parent.is_some()
            || m.forked.is_some()
            || m.carries_on.is_some()
            || m.src.is_some()
            || m.run.is_some()
            || self.optimized.has(&m.id);
        if given {
            return false;
        }
        match opening {
            Some((user, _)) if m.title == title_from(user) => false,
            // The model names an exchange, in a form of its own.
            Some((_, Some(_))) => crate::titles::clean(&m.title) != m.title,
            _ => true,
        }
    }
}

/// `text` as a title: one line, without the marks that read as a machine's (`words::plain`).
fn one_line(text: &str) -> String {
    // Allocated: a short line, once per call; a line break or a tab is a space.
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    crate::titles::of_line(&crate::words::plain(&words.join(" ")))
}
