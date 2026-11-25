//! The focused field's caret, told to whoever keeps the system's own caret there (the app, on
//! Windows: the emoji panel, input methods and the magnifier find the caret by it). Each field
//! tells where its caret is as it draws it with the focus in an active window, and that it has
//! none once it draws without it, loses the focus (also by no longer being drawn) or is dropped.

use std::sync::OnceLock;

use gpui::{Bounds, EntityId, Pixels, Window};

/// Who keeps the system's caret where the fields draw theirs.
#[derive(Clone, Copy)]
pub struct CaretFollower {
    /// The caret of field `field` in the window, in window coordinates.
    pub at: fn(&Window, EntityId, Bounds<Pixels>),
    /// Field `field` has no caret any more (it may be gone with its window).
    pub gone: fn(EntityId),
}

static FOLLOWER: OnceLock<CaretFollower> = OnceLock::new();

/// Sets who keeps the system's caret. Set once; what is set after is left.
pub fn follow_caret(follower: CaretFollower) {
    let _ = FOLLOWER.set(follower);
}

pub(super) fn at(window: &Window, field: EntityId, caret: Bounds<Pixels>) {
    if let Some(follower) = FOLLOWER.get() {
        (follower.at)(window, field, caret);
    }
}

pub(super) fn gone(field: EntityId) {
    if let Some(follower) = FOLLOWER.get() {
        (follower.gone)(field);
    }
}
