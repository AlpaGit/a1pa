//! Review comments on a changed file's lines, waiting as a draft of the conversation whose git
//! panel shows them (`alpaa_engine::feedback`): read from beside the conversation once, kept
//! there at each change, a comment being typed included (AGENTS.md §3: what is typed is never
//! lost, even in a crash), sent to an agent in one message. A comment taken out is offered back
//! for a moment (undo rather than confirm).

use std::time::{Duration, Instant};

use alpaa_engine::feedback::{Comment, Unsent};
use gpui::Context;

use super::{Change, Model};
use crate::strings as s;

/// How long a send may take before the bar says it is under way (AGENTS.md §3.4).
const SLOW: Duration = Duration::from_millis(150);

/// What the last send of a conversation's comments came to, until its next change.
#[derive(Debug, PartialEq)]
pub enum Sent {
    /// Under way, since then.
    Going(Instant),
    /// Sent to the conversation titled so; `kept` comments changed meanwhile stay.
    To { title: String, kept: usize },
    /// Not sent, the comments kept.
    Not(Unsent),
}

impl Model {
    /// The comments of conversation `id`'s draft, as read so far (none until read: `load`).
    pub fn comments(&self, id: &str) -> &[Comment] {
        self.feedback.get(id).map_or(&[], Vec::as_slice)
    }

    /// Reads conversation `id`'s comments from beside it, once per run; those added before the
    /// read came stay after those it brings. Nothing is written for it until then: a write
    /// before the read would be read back as the draft.
    pub fn load_comments(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.feedback_read.contains(id) {
            return;
        }
        // Owned: the set and the task keep the id past this call.
        self.feedback_read.insert(id.to_string());
        let read = self.engine.feedback(id);
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let kept = read.await;
            let _ = this.update(cx, |m, cx| {
                // The numbers read stay below those given from now on.
                let top = kept.iter().map(|c| c.n).max().unwrap_or(0);
                m.feedback_next = m.feedback_next.max(top);
                let added = m.feedback.remove(&id).unwrap_or_default();
                let grew = !added.is_empty();
                let list = merged(kept, added, &mut m.feedback_next);
                // Copied: the map keeps the id, the loaded set too.
                m.feedback.insert(id.clone(), list);
                m.feedback_loaded.insert(id.clone());
                if grew {
                    m.engine.keep_feedback(&id, m.comments(&id));
                }
                cx.emit(Change::Feedback(id));
            });
        })
        .detach();
    }

    /// The list of conversation `id`'s comments, made the first time.
    fn comments_mut(&mut self, id: &str) -> &mut Vec<Comment> {
        if !self.feedback.contains_key(id) {
            // Owned: the map keeps the id, the first time only.
            self.feedback.insert(id.to_string(), Vec::new());
        }
        // INVARIANT: inserted just above when it was missing.
        self.feedback.get_mut(id).expect("the list was just made")
    }

    /// Adds `c` to conversation `id`'s comments, under a number never given before in this
    /// run; that number.
    pub fn add_comment(&mut self, id: &str, mut c: Comment, cx: &mut Context<Self>) -> u32 {
        self.feedback_next += 1;
        c.n = self.feedback_next;
        self.comments_mut(id).push(c);
        self.comments_changed(id, cx);
        self.feedback_next
    }

    /// Comment `n` of conversation `id` says `body` now.
    pub fn edit_comment(&mut self, id: &str, n: u32, body: String, cx: &mut Context<Self>) {
        let Some(c) = self
            .feedback
            .get_mut(id)
            .and_then(|l| l.iter_mut().find(|c| c.n == n))
        else {
            return;
        };
        if c.body == body {
            return;
        }
        c.body = body;
        self.comments_changed(id, cx);
    }

    /// Takes comment `n` out of conversation `id`'s draft, offered back for a moment with its
    /// words before an edit (`before`) when it was emptied.
    pub fn remove_comment(
        &mut self,
        id: &str,
        n: u32,
        before: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(list) = self.feedback.get_mut(id) else {
            return;
        };
        let Some(at) = list.iter().position(|c| c.n == n) else {
            return;
        };
        let mut comment = list.remove(at);
        self.comments_changed(id, cx);
        if let Some(words) = before {
            comment.body = words;
        }
        // An emptied new comment held nothing: nothing to offer back.
        if comment.body.trim().is_empty() {
            return;
        }
        cx.emit(Change::CommentGone {
            // Owned: the event outlives the borrow.
            id: id.to_string(),
            at,
            comment: Box::new(comment),
        });
    }

    /// Puts `comment` back at `at` in conversation `id`'s draft (an Undo), its number its own
    /// (numbers are never given twice).
    pub fn put_comment(&mut self, id: &str, at: usize, comment: Comment, cx: &mut Context<Self>) {
        let list = self.comments_mut(id);
        list.insert(at.min(list.len()), comment);
        self.comments_changed(id, cx);
    }

    fn comments_changed(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.feedback_loaded.contains(id) {
            self.engine.keep_feedback(id, self.comments(id));
        }
        if matches!(
            self.feedback_sent.get(id),
            Some(Sent::To { .. } | Sent::Not(_))
        ) {
            self.feedback_sent.remove(id);
        }
        // Owned: the event outlives the borrow.
        cx.emit(Change::Feedback(id.to_string()));
    }

    /// What the last send of conversation `id`'s comments came to; one under way only after a
    /// moment (a local send is immediate).
    pub fn comments_sent(&self, id: &str) -> Option<&Sent> {
        self.feedback_sent
            .get(id)
            .filter(|s| !matches!(s, Sent::Going(at) if at.elapsed() < SLOW))
    }

    /// Whether conversation `id`'s comments are being sent.
    pub fn comments_going(&self, id: &str) -> bool {
        matches!(self.feedback_sent.get(id), Some(Sent::Going(_)))
    }

    /// Sends conversation `from`'s comments to conversation `to`, in one message; sent, they
    /// leave the draft (those changed meanwhile stay), else they all stay and the reason shows.
    pub fn send_comments(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        if self.comments_going(from) {
            return;
        }
        // Cloned: the engine sends the comments as they are now and gives them back, the draft
        // stays meanwhile.
        let comments = self.comments(from).to_vec();
        if comments.is_empty() {
            return;
        }
        // Owned: the line said once sent keeps it.
        let title = self
            .meta(to)
            .map(|m| m.title.trim())
            .filter(|t| !t.is_empty())
            .unwrap_or(s::untitled())
            .to_string();
        // Owned: the map, the set and the task keep the ids past this call.
        let (from, to) = (from.to_string(), to.to_string());
        self.feedback_sent
            .insert(from.clone(), Sent::Going(Instant::now()));
        // The file's name, owned by the message; nothing stays once they are sent.
        let going = self.engine.send_feedback(
            &from,
            &to,
            comments,
            Vec::new(),
            s::feedback_file_name().to_string(),
        );
        cx.emit(Change::Feedback(from.clone()));
        // Said under way only after a moment.
        let slow = from.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            let _ = this.update(cx, |m, cx| {
                if m.comments_going(&slow) {
                    cx.emit(Change::Feedback(slow));
                }
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let (back, sent) = going.await;
            let _ = this.update(cx, |m, cx| {
                let said = match sent {
                    Ok(()) => {
                        // A turn the window started: its end is this window's to tell.
                        m.sent_here.insert(to);
                        let list = m.comments_mut(&from);
                        unsent(list, &back);
                        let kept = list.len();
                        // The engine kept the draft as empty with the send: what stays is
                        // written again.
                        if kept > 0 {
                            m.engine.keep_feedback(&from, m.comments(&from));
                        }
                        Sent::To { title, kept }
                    }
                    Err(why) => Sent::Not(why),
                };
                // Owned: the map keeps the id.
                m.feedback_sent.insert(from.clone(), said);
                cx.emit(Change::Feedback(from));
            });
        })
        .detach();
    }

    /// The line said after a send goes (the page left).
    pub fn forget_comments_sent(&mut self, id: &str) {
        if !self.comments_going(id) {
            self.feedback_sent.remove(id);
        }
    }
}

/// The comments read from beside a conversation (`kept`), then those added before the read came
/// (`added`), numbered after them from `next` (the numbers given in this run).
fn merged(mut kept: Vec<Comment>, added: Vec<Comment>, next: &mut u32) -> Vec<Comment> {
    kept.extend(added.into_iter().map(|mut c| {
        *next += 1;
        c.n = *next;
        c
    }));
    kept
}

/// Takes the comments `sent` out of `list`: one changed while it went stays.
fn unsent(list: &mut Vec<Comment>, sent: &[Comment]) {
    list.retain(|c| !sent.contains(c));
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_engine::feedback::Side;

    fn comment(n: u32, body: &str) -> Comment {
        Comment {
            n,
            root: "D:/p".into(),
            path: "a.rs".into(),
            part: None,
            side: Side::New,
            from: n,
            to: n,
            body: body.into(),
            passage: String::new(),
        }
    }

    /// Comments written before the draft was read come after it, under numbers never given;
    /// once sent, those changed meanwhile stay.
    #[test]
    fn a_draft_keeps_what_was_written_meanwhile() {
        let mut next = 4;
        let list = merged(
            vec![comment(1, "a"), comment(4, "b")],
            vec![comment(1, "c")],
            &mut next,
        );
        let ns: Vec<(u32, &str)> = list.iter().map(|c| (c.n, c.body.as_str())).collect();
        assert_eq!(ns, [(1, "a"), (4, "b"), (5, "c")]);
        assert_eq!(next, 5);
        let sent = list.clone();
        let mut now = list;
        now[1].body = "b, mieux".into();
        unsent(&mut now, &sent);
        assert_eq!(now, [comment(4, "b, mieux")]);
    }
}
