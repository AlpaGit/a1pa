//! Read journal pages and measure what fits in a call.

use super::{HIGH, Memory, PICS, Root, State};
use crate::store::ImageId;
use crate::text::LOST;

impl Memory {
    /// Page `i` under this journal's own lock `st`: a branch's past from its parent's journal
    /// (which never takes a branch's lock: one order, no deadlock), the rest from its own.
    fn page(&self, st: &State, i: u64) -> std::io::Result<Option<Root>> {
        match &self.base {
            Some(b) if i < b.cut => match b.parent.try_message(i)? {
                Some(r) => Ok(Some(r)),
                // Under the cut, the page is there or lost: never past the end.
                None => Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("message {i} is lost from the parent's journal"),
                )),
            },
            base => {
                let cut = base.as_ref().map_or(0, |b| b.cut);
                Ok(st.store.message(i - cut)?.map(|r| Root::from_record(i, r)))
            }
        }
    }

    fn page_or_none(&self, st: &State, i: u64) -> Option<Root> {
        self.page(st, i).unwrap_or_else(|e| {
            tracing::error!("reading message {i}: {e}");
            None
        })
    }

    /// Pages counted under the lock `st` (`count`).
    fn logged(&self, st: &State) -> u64 {
        self.cut() + st.store.logged()
    }
}

/// Pages `[start, end)`, one message, that a call gets `less` bytes smaller than the journal
/// holds them (`Memory::whole_sent`). Copied: three plain numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    pub start: u64,
    pub end: u64,
    pub less: u64,
}

impl Memory {
    /// Message `i`; None past the last one or if it can't be read (`try_message` says why).
    pub fn message(&self, i: u64) -> Option<Root> {
        self.page_or_none(&self.state.lock(), i)
    }

    /// Message `i`; None past the last one; an error (`InvalidData`: damaged on disk) if it can't
    /// be read, for the app to show a placeholder in its place.
    pub fn try_message(&self, i: u64) -> std::io::Result<Option<Root>> {
        self.page(&self.state.lock(), i)
    }

    /// The first message from `from` on from which those to the end go whole in a call: `HIGH`
    /// bytes and `PICS` images at most (the last always).
    pub fn whole(&self, from: u64) -> u64 {
        self.whole_sent(from, &[])
    }

    /// `whole`, for a call that gets some messages at another size than the journal's: each of
    /// `sent` says its pages go `less` bytes smaller (a large file named by where it is kept,
    /// for a coding agent), and so go whole or not at all. With none, `whole` itself.
    pub fn whole_sent(&self, from: u64, sent: &[Sent]) -> u64 {
        let st = self.state.lock();
        let count = self.logged(&st);
        let (mut k, mut size, mut pics) = (count, 0u64, 0usize);
        while k > from {
            let unit = sent
                .iter()
                .find(|s| s.end == k && s.start >= from && s.start < s.end);
            if let Some(unit) = unit {
                // Its pages read until it is known not to fit, then whole or none of it.
                let (mut bytes, mut images, mut fits) = (0u64, 0usize, true);
                for i in unit.start..k {
                    let Some(root) = self.page_or_none(&st, i) else {
                        return k;
                    };
                    bytes += root.size();
                    images += root.images.len();
                    if size + bytes.saturating_sub(unit.less) > HIGH || pics + images > PICS {
                        fits = false;
                        break;
                    }
                }
                if fits {
                    size += bytes.saturating_sub(unit.less);
                    pics += images;
                    k = unit.start;
                    continue;
                }
                if k < count {
                    return k;
                }
                // The last message, still past the call's room: by its pages, as the journal
                // holds them, as any message.
            }
            let Some(root) = self.page_or_none(&st, k - 1) else {
                return k;
            };
            size += root.size();
            pics += root.images.len();
            if k < count && (size > HIGH || pics > PICS) {
                return k;
            }
            k -= 1;
        }
        k
    }

    /// The pages `[a, b)` as a model gets them: one text, their images. A page damaged on disk
    /// reads as a placeholder.
    pub fn say(&self, a: u64, b: u64) -> (String, Vec<ImageId>) {
        let st = self.state.lock();
        // The assembled text and image ids must outlive the individual decoded pages.
        let mut text = String::new();
        let mut images = Vec::new();
        for i in a..b.min(self.logged(&st)) {
            match self.page(&st, i) {
                Ok(Some(r)) => {
                    text.push_str(&r.text);
                    images.extend(r.images);
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::error!("reading message {i}: {e}");
                    text.push_str(LOST);
                }
            }
        }
        (text, images)
    }
}
