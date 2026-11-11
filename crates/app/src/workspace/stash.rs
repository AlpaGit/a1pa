//! The drafts put aside, as the window tells and takes them back (`composer::stash`): what the
//! stash did goes to the notice, and the palette takes a draft back into the composer.

use gpui::{Context, Window};

use super::notice::Undoable;
use super::{Page, Workspace};
use crate::composer::{StashNews, stash_key};
use crate::strings as s;

impl Workspace {
    pub(super) fn stash_news(&mut self, news: StashNews, cx: &mut Context<Self>) {
        match news {
            // With the key that takes it back, unless the user left it without one.
            StashNews::Put => {
                let said = match stash_key() {
                    Some(key) => s::stash_put().replace("{key}", &key),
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
}
