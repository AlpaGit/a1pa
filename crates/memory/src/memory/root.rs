//! A message as the memory answers it.

use alpaa_core::Kind;
use serde::{Deserialize, Serialize};

use crate::store::MsgRecord;

/// A message (one page) of the chat. Serializable: it travels to the front ends a host serves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Root {
    pub i: u64,
    pub kind: Kind,
    pub text: String,
    /// Milliseconds since the Unix epoch.
    pub date: i64,
    pub images: Vec<crate::store::ImageId>,
    pub imported: bool,
    pub line: Option<String>,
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
            line: r.line,
            more: r.more,
        }
    }

    /// The message as models read it, tagged by its author: an imported chat's AI is "ai".
    pub fn show(&self) -> String {
        let who = if self.imported && matches!(self.kind, Kind::Agent | Kind::Tool) {
            "ai"
        } else {
            self.kind.tag()
        };
        let mut out = format!("{who}: {}", self.text);
        for id in &self.images {
            out.push_str("\n[image docs/images/");
            for b in id {
                out.push_str(&format!("{b:02x}"));
            }
            out.push(']');
        }
        out
    }

    /// Its size: the bytes of `show` (docs/MEMORY.md §2.2).
    pub fn size(&self) -> u64 {
        self.show().len() as u64
    }
}
