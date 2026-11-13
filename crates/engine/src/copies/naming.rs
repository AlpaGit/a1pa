//! A copy's name: drawn at random when it is made, so that nothing waits on a model, and never one
//! a copy, a branch or a conversation (in the trash too) still uses; then, once its first turn
//! ends, its branch gets a name from the conversation's first message (never from its title),
//! written by the quick model titles use, once, unless the branch was published meanwhile (a pull
//! request's link would break).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::Inner;

/// The words a copy's first name is drawn from: two of them make a name.
const FIRST: &[&str] = &[
    "amber", "bright", "calm", "clear", "eager", "gentle", "golden", "keen", "lively", "mellow",
    "nimble", "quiet", "rapid", "steady", "sunny", "swift",
];
const SECOND: &[&str] = &[
    "badger", "beacon", "cedar", "comet", "falcon", "harbor", "heron", "lantern", "maple",
    "meadow", "otter", "pebble", "river", "sparrow", "summit", "willow",
];

/// The instructions of the call that names a copy's branch.
const SYSTEM: &str = "You name a git branch for the work a user asks for. Answer with the name \
     alone: two to five lowercase English words joined by hyphens, about the task, no prefix, no \
     quotes. Put it between <branch> and </branch>, and write nothing outside them.";

/// Bytes of the first message the model reads at most.
const BUDGET: usize = 2_000;

/// Where a new copy of `repo` goes, and its name: two words drawn at random, the first pair whose
/// folder is free, whose branch does not exist, and that no conversation's copy names (one in
/// the trash comes back to its own).
pub(super) async fn place(inner: &Inner, repo: &Path) -> (PathBuf, String) {
    use std::hash::{BuildHasher, Hasher};
    let group = super::group_of(&inner.paths.data, repo);
    let seed = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish() as usize;
    let mut k = 0usize;
    loop {
        let n = seed.wrapping_add(k);
        // Allocated: a name tried, a few bytes (most often once).
        let base = format!(
            "{}-{}",
            FIRST[n % FIRST.len()],
            SECOND[(n / FIRST.len()) % SECOND.len()]
        );
        // Every pair used: a number after it.
        let name = match k / (FIRST.len() * SECOND.len()) {
            0 => base,
            // Allocated: as above.
            more => format!("{base}-{}", more + 1),
        };
        // Allocated: the folder tried, once per name tried (most often once).
        let path = group.join(&name);
        // Allocated: the branch's name, once per name tried.
        let branch = format!("a1pa/{name}");
        let named = inner.convs.lock().iter().any(|m| {
            m.copy
                .as_ref()
                .is_some_and(|c| c.path == path || c.branch == branch)
        });
        if !path.exists() && !named && !alpaa_git::worktree::has_branch(repo, &branch).await {
            return (path, name);
        }
        k += 1;
    }
}

/// `text` as a branch name's part: lowercase ASCII letters and digits (accents taken off, other
/// letters left out), words joined by one hyphen, `most` bytes at most, cut at a word.
pub(crate) fn slug(text: &str, most: usize) -> String {
    // Allocated: the text without case or accents, and the name, a few dozen bytes each.
    let folded = crate::search::fold(text);
    let mut out = String::with_capacity(most);
    for word in folded
        .split(|c: char| c.is_whitespace() || (c.is_ascii() && !c.is_ascii_alphanumeric()))
        .filter(|w| !w.is_empty())
    {
        // Allocated: the word's ASCII letters, a few bytes.
        let word: String = word.chars().filter(char::is_ascii_alphanumeric).collect();
        if word.is_empty() {
            continue;
        }
        let more = usize::from(!out.is_empty()) + word.len();
        if out.len() + more > most {
            break;
        }
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(&word);
    }
    out
}

/// The name a model's answer gives: what is between `<branch>` and `</branch>` (else the whole
/// answer), as a slug; empty when it gives none.
pub(super) fn branch_of(answer: &str) -> String {
    let inner = answer
        .split_once("<branch>")
        .and_then(|(_, rest)| rest.split_once("</branch>"))
        .map_or(answer, |(name, _)| name);
    slug(inner, 48)
}

impl Inner {
    /// Conversation `id` works in a copy whose branch still has its drawn name: the quick model
    /// names it from the first message, and the branch is renamed (`a1pa/<name>`). Once: a name
    /// no model gives keeps the drawn one, and a branch renamed by hand meanwhile is left as is.
    pub(crate) fn name_copy(self: &Arc<Self>, id: &str) {
        // Copied: read out of the list's lock.
        let Some(copy) = self
            .convs
            .lock()
            .get(id)
            .and_then(|m| m.in_copy().filter(|c| !c.named).cloned())
        else {
            return;
        };
        // Named at once, whatever comes: one try per copy.
        self.convs.lock().update(id, |m| {
            if let Some(c) = m.copy.as_mut() {
                c.named = true;
            }
        });
        let Some(first) = self.first_words(id) else {
            return;
        };
        // Shared with the task, which outlives this call; the id owned for it.
        let (inner, id) = (Arc::clone(self), id.to_string());
        self.rt.spawn(async move {
            // Published meanwhile (pushed, a pull request): its name stays.
            if alpaa_git::worktree::published(&copy.repo, &copy.branch).await {
                return;
            }
            // Allocated: the request, once.
            let request = format!("The user's first message:\n\n{first}");
            for pick in inner.writer_picks(Some(&id), None) {
                let asked = crate::commit_msg::call(
                    &inner,
                    &pick,
                    SYSTEM,
                    &request,
                    false,
                    Some(&id),
                    None,
                    &|_| {},
                );
                let Ok(answer) = asked.await else { continue };
                let name = branch_of(&answer);
                if name.is_empty() {
                    continue;
                }
                // Allocated: the branch's new name, once; taken already, a number after it.
                let mut to = format!("a1pa/{name}");
                for k in 2..10 {
                    if !alpaa_git::worktree::has_branch(&copy.repo, &to).await {
                        break;
                    }
                    // Allocated: as above.
                    to = format!("a1pa/{name}-{k}");
                }
                if alpaa_git::worktree::rename_branch(&copy.path, &copy.branch, &to)
                    .await
                    .is_ok()
                {
                    // Every conversation in that copy (its branches too) says the new name.
                    let mut convs = inner.convs.lock();
                    // Copied: the ids, out of the list's iteration (a few).
                    let ids: Vec<String> = convs
                        .iter()
                        .filter(|m| m.copy.as_ref().is_some_and(|c| c.path == copy.path))
                        .map(|m| m.id.clone())
                        .collect();
                    for c in ids {
                        convs.update(&c, |m| {
                            if let Some(c) = m.copy.as_mut().filter(|c| c.branch == copy.branch) {
                                // Owned: the meta keeps it.
                                c.branch = to.clone();
                            }
                        });
                    }
                    drop(convs);
                    inner.emit_conversations();
                }
                return;
            }
        });
    }

    /// The first message of the user in conversation `id`, `BUDGET` bytes at most.
    fn first_words(&self, id: &str) -> Option<String> {
        // Shared: the conversation read past the lock of the open ones.
        let chat = self.chats.lock().get(id).map(Arc::clone)?;
        let mem = &chat.mem;
        let at = (0..mem.count().min(64)).find(|&i| {
            mem.message(i)
                .is_some_and(|r| r.kind == alpaa_core::Kind::User)
        })?;
        let (text, _) = mem.say(at, at + 1);
        let mut end = text.len().min(BUDGET);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        // Owned: the request outlives the journal's page.
        Some(text[..end].to_string())
    }
}
