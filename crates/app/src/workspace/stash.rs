//! The drafts put aside, as the window tells and takes them back (`composer::stash`): what the
//! stash did goes to the notice, and the palette takes a draft back into the composer; the
//! history of the messages sent opens over it the same way (`composer::recall`).

use gpui::{Context, Window};

use super::notice::Undoable;
use super::{Page, Workspace};
use crate::composer::{StashNews, stash_key};
use crate::strings as s;

impl Workspace {
    pub(super) fn stash_news(&mut self, news: StashNews, cx: &mut Context<Self>) {
        match news {
            // With the key that takes it back, unless the user left it without one; put aside for
            // a command, the field holds it: the key takes the draft back once it is empty.
            StashNews::Put | StashNews::PutForCommand => {
                let with_key = match news {
                    StashNews::PutForCommand => s::stash_put_for_command(),
                    _ => s::stash_put(),
                };
                let said = match stash_key() {
                    Some(key) => with_key.replace("{key}", &key),
                    None => s::stash_put_bare().to_string(),
                };
                self.notify(&said, None, cx)
            }
            StashNews::Empty => {
                let said = match stash_key() {
                    Some(key) => s::stash_empty().replace("{key}", &key),
                    None => s::stash_empty_bare().to_string(),
                };
                self.notify(&said, None, cx)
            }
            StashNews::Dropped(d) => self.notify(
                s::stash_dropped(),
                Some(Undoable::Stash {
                    at: d.at,
                    text: d.text,
                }),
                cx,
            ),
        }
    }

    /// The palette's "Take back a draft put aside": in the composer, shown and focused.
    pub(super) fn take_back_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Page::Thread, window, cx);
        self.composer.update(cx, |c, cx| c.take_back(window, cx));
    }

    /// Cmd/Ctrl+R and the palette: the history over the composer of the pane where one types.
    pub(super) fn recall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Page::Thread, window, cx);
        self.composer.update(cx, |c, cx| c.open_recall(window, cx));
    }

    /// The messages sent in the conversation shown, over its composer, to go to one.
    pub(super) fn goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Page::Thread, window, cx);
        self.composer.update(cx, |c, cx| c.open_goto(window, cx));
    }
}
