//! A message as the memory answers it.

use alpaa_core::Kind;
use serde::{Deserialize, Serialize};

use crate::store::MsgRecord;

const IMAGE_PREFIX: &str = "\n[image docs/images/";

/// One journal page. Each front end can retain its own copy of an event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Root {
    pub i: u64,
    pub kind: Kind,
    pub text: String,
    /// Milliseconds since the Unix epoch.
    pub date: i64,
    pub images: Vec<crate::store::ImageId>,
    pub imported: bool,
    pub more: bool,
}

impl Root {
    pub fn from_record(i: u64, r: MsgRecord) -> Root {
        Root {
            i,
            kind: r.kind,
            text: r.text,
            date: r.date,
            images: r.images,
            imported: r.imported,
            more: r.more,
        }
    }

    fn author(&self) -> &'static str {
        if self.imported && matches!(self.kind, Kind::Agent | Kind::Tool) {
            "ai"
        } else {
            self.kind.tag()
        }
    }

    fn shown_len(&self) -> usize {
        self.author().len()
            + 2
            + self.text.len()
            + self.images.len() * (IMAGE_PREFIX.len() + 32 + 1)
    }

    /// The message as models read it, tagged by its author: an imported chat's AI is "ai".
    pub fn show(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        // Build the caller's owned text directly, including hex ids, with one allocation.
        let mut out = String::with_capacity(self.shown_len());
        out.push_str(self.author());
        out.push_str(": ");
        out.push_str(&self.text);
        for id in &self.images {
            out.push_str(IMAGE_PREFIX);
            for &b in id {
                out.push(char::from(HEX[usize::from(b >> 4)]));
                out.push(char::from(HEX[usize::from(b & 15)]));
            }
            out.push(']');
        }
        out
    }

    /// Its size: the bytes of `show` (docs/MEMORY.md §2.2).
    pub fn size(&self) -> u64 {
        self.shown_len() as u64
    }
}
