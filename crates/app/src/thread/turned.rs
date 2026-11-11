//! Where Smart-Compact went on or off in the thread (`alpaa_engine::smart::Turned`): one quiet
//! line, as a change of model says it, before the message the user sent next (docs/MEMORY.md
//! §9 bis). Changes at one place say one, and none if it ends as it was; nothing before the
//! first message (a conversation that started off has nothing to tell apart).

use alpaa_engine::smart::placed;
use gpui::App;

use super::ThreadView;
use crate::model::Item;
use crate::strings as s;

/// The user's first message at or after `at` among `items`.
fn next_user(items: &[Item], at: u64) -> Option<u64> {
    let k = items.partition_point(|i| i.first() < at);
    items[k..]
        .iter()
        .find(|i| matches!(i, Item::User { .. }))
        .map(Item::first)
}

impl ThreadView {
    /// The line of the change of Smart-Compact before the item starting at `first`, if one
    /// goes there.
    pub(super) fn turned_at(&self, first: u64, cx: &App) -> Option<&'static str> {
        let model = self.model.read(cx);
        let t = model.thread_of(self.id.as_deref())?;
        let turned = &model.meta(self.id.as_deref()?)?.smart.turned;
        if turned.is_empty() {
            return None;
        }
        placed(turned, t.loaded_from, |at| next_user(&t.items, at))
            .into_iter()
            .find(|(at, _)| *at == first)
            .map(|(_, on)| {
                if on {
                    s::smart_turned_on()
                } else {
                    s::smart_turned_off()
                }
            })
    }
}
