//! Messages as the thread shows them: the pages of one message joined, tool steps folded into one
//! quiet line (AGENTS.md §3: zooms are never noise) that says what they did
//! (`alpaa_engine::activity`).

use std::collections::BTreeMap;
use std::ops::RangeBounds;
use std::sync::Arc;

use alpaa_core::Kind;
use alpaa_engine::activity::Activity;
use alpaa_engine::sent_files::SentFiles;
use alpaa_memory::Root;
use gpui::SharedString;

/// One thing the thread shows. Its text is shared: a view copies a pointer, never the text.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A message of the user (its pages joined), its images, and the files that end its text
    /// (`alpaa_engine::sent_files`: shown as chips, never as the fences a model reads). Shared:
    /// a view copies a pointer.
    User {
        first: u64,
        text: SharedString,
        images: Arc<[alpaa_memory::store::ImageId]>,
        files: Option<Arc<SentFiles>>,
    },
    /// A reply.
    Agent { first: u64, text: SharedString },
    /// Tool calls and their results, folded into one quiet line that says what they did.
    Steps {
        first: u64,
        /// The last message of the steps (a call or a result).
        last: u64,
        /// Shared: the row reads it at every frame without copying its lists of files.
        activity: Arc<Activity>,
    },
    /// Another author: a subagent's report, an imported AI, a note.
    Other {
        first: u64,
        kind: Kind,
        text: SharedString,
    },
}

/// The words of a user's message drawn in its bubble: its text less the files that end it
/// (and the line ends before them).
pub fn own_words<'a>(text: &'a str, files: Option<&SentFiles>) -> &'a str {
    files.map_or(text, |f| text[..f.words].trim_end())
}

impl Item {
    pub fn first(&self) -> u64 {
        match self {
            Item::User { first, .. }
            | Item::Agent { first, .. }
            | Item::Steps { first, .. }
            | Item::Other { first, .. } => *first,
        }
    }
}

/// The items of all `roots`.
#[cfg(test)]
pub fn items(roots: &BTreeMap<u64, Root>) -> Vec<Item> {
    items_in(roots, ..)
}

/// The items of the messages of `roots` in `range`, which starts where an item starts.
pub(super) fn items_in(roots: &BTreeMap<u64, Root>, range: impl RangeBounds<u64>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    type Open = Option<(u64, Kind, String, Vec<alpaa_memory::store::ImageId>)>;
    let mut open: Open = None;
    let flush = |open: &mut Open, out: &mut Vec<Item>| {
        if let Some((first, kind, text, images)) = open.take() {
            let text = SharedString::from(text);
            match kind {
                Kind::User => out.push(Item::User {
                    first,
                    // Allocated: the few byte ranges of its files, read once per message built,
                    // never at a frame.
                    files: alpaa_engine::sent_files::split(&text).map(Arc::new),
                    text,
                    images: images.into(),
                }),
                Kind::Agent => out.push(Item::Agent { first, text }),
                Kind::Tool | Kind::Echo => {}
                k => out.push(Item::Other {
                    first,
                    kind: k,
                    text,
                }),
            }
        }
    };
    for r in roots.range(range).map(|(_, r)| r) {
        if matches!(r.kind, Kind::Tool | Kind::Echo) {
            flush(&mut open, &mut out);
            // The result of a call made before a message the user sent during it (a message
            // that answered its card, docs/CONNECTORS.md §6.3), or before words the agent wrote
            // while it ran in the background, stays with that call: its steps say how it ended,
            // and no line of results alone follows the message.
            if r.kind == Kind::Echo
                && let Some(k) = answered_steps(&out)
                && let Some(Item::Steps { last, activity, .. }) = out.get_mut(k)
            {
                *last = r.i;
                if !open_more(roots, r.i) {
                    // Built in this pass too (the rebuild starts at it): nothing else holds it.
                    Arc::make_mut(activity).result(&r.text);
                }
                continue;
            }
            if !matches!(out.last(), Some(Item::Steps { .. })) {
                out.push(Item::Steps {
                    first: r.i,
                    last: r.i,
                    activity: Arc::default(),
                });
            }
            if let Some(Item::Steps { last, activity, .. }) = out.last_mut() {
                *last = r.i;
                // The pages of one call (or result) are one: only its first page counts, and a
                // call's name and target come first in it.
                if !open_more(roots, r.i) {
                    // Still being built: nothing else holds it yet, nothing is copied.
                    let activity = Arc::make_mut(activity);
                    if r.kind == Kind::Tool {
                        activity.call(&r.text);
                    } else {
                        activity.result(&r.text);
                    }
                }
            }
            continue;
        }
        match &mut open {
            // The pages of one message: joined.
            Some((_, kind, text, images)) if *kind == r.kind && open_more(roots, r.i) => {
                text.push_str(&r.text);
                images.extend_from_slice(&r.images);
            }
            _ => {
                flush(&mut open, &mut out);
                // Copied: the item owns its text and images; the roots stay the thread's.
                open = Some((r.i, r.kind, r.text.clone(), r.images.clone()));
            }
        }
    }
    flush(&mut open, &mut out);
    out
}

/// The steps a result goes back to: the last items are messages of the user's, or words the
/// agent wrote while a command ran in the background, logged while the steps just before them
/// still waited on results. None: the result starts or joins the last steps.
pub(super) fn answered_steps(out: &[Item]) -> Option<usize> {
    let k = out
        .iter()
        .rposition(|it| !matches!(it, Item::User { .. } | Item::Agent { .. }))?;
    (k + 1 < out.len())
        .then_some(k)
        .filter(|&k| matches!(&out[k], Item::Steps { activity, .. } if activity.running() > 0))
}

/// Whether the message before `i` was logged as one with it.
fn open_more(roots: &BTreeMap<u64, Root>, i: u64) -> bool {
    i > 0 && roots.get(&(i - 1)).is_some_and(|p| p.more)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn root(i: u64, kind: Kind, text: &str, more: bool) -> Root {
        Root {
            i,
            kind,
            text: text.into(),
            date: 0,
            images: vec![],
            imported: false,
            line: None,
            more,
        }
    }

    #[test]
    fn pages_join_and_steps_fold() {
        let roots: BTreeMap<u64, Root> = [
            root(0, Kind::User, "long ", true),
            root(1, Kind::User, "question", false),
            root(2, Kind::Tool, "zoom {}", false),
            root(3, Kind::Echo, "lines", false),
            root(4, Kind::Tool, "date {}", false),
            root(5, Kind::Echo, "2026", false),
            root(6, Kind::Agent, "answer", false),
            root(7, Kind::User, "next", false),
        ]
        .into_iter()
        .map(|r| (r.i, r))
        .collect();
        assert_eq!(
            items_in(&roots, ..),
            vec![
                Item::User {
                    first: 0,
                    text: "long question".into(),
                    images: Arc::new([]),
                    files: None,
                },
                Item::Steps {
                    first: 2,
                    last: 5,
                    activity: {
                        let mut a = Activity::default();
                        for call in ["zoom {\"id\":3}", "date {}"] {
                            a.call(call);
                            a.result("ok");
                        }
                        Arc::new(a)
                    },
                },
                Item::Agent {
                    first: 6,
                    text: "answer".into()
                },
                Item::User {
                    first: 7,
                    text: "next".into(),
                    images: Arc::new([]),
                    files: None,
                },
            ]
        );
    }
}

/// The question the last reply answers: the user's message before it (its first message and
/// its text, copied for the branch that asks it again). None without a reply to ask again.
pub fn last_question(items: &[Item]) -> Option<(u64, String)> {
    let reply = items
        .iter()
        .rposition(|i| matches!(i, Item::Agent { .. }))?;
    items[..reply].iter().rev().find_map(|i| match i {
        Item::User { first, text, .. } => Some((*first, text.to_string())),
        _ => None,
    })
}

#[cfg(test)]
mod question_tests {
    use super::*;

    /// The reply asked again is the last one, and its question the user's message before it,
    /// whatever came between; a message not answered yet has nothing to ask again.
    #[test]
    fn the_last_reply_is_asked_again_from_its_question() {
        let user = |first: u64, text: &str| Item::User {
            first,
            text: text.to_string().into(),
            images: Arc::from(Vec::new()),
            files: None,
        };
        let agent = |first: u64| Item::Agent {
            first,
            text: "a reply".into(),
        };
        assert_eq!(last_question(&[]), None);
        assert_eq!(last_question(&[user(0, "only asked")]), None);
        let items = [
            user(0, "first"),
            agent(1),
            user(2, "second"),
            agent(3),
            user(4, "waits"),
        ];
        assert_eq!(last_question(&items), Some((2, "second".to_string())));
    }
}
