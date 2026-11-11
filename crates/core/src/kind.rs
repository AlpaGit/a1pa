use serde::{Deserialize, Serialize};

/// Who wrote a message (docs/MEMORY.md §2.3).
///
/// The codes are stored on disk: never renumber them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The user's words.
    User,
    /// a1pa's replies.
    #[serde(rename = "a1pa")]
    Agent,
    /// a1pa's tool calls (name and JSON input).
    Tool,
    /// Tool results.
    Echo,
    /// A subagent's report, starting "[Name]".
    Work,
    /// Another AI's replies and tool calls, from an imported chat.
    Ai,
    /// Memories imported from before the chat.
    Note,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::User,
        Kind::Agent,
        Kind::Tool,
        Kind::Echo,
        Kind::Work,
        Kind::Ai,
        Kind::Note,
    ];

    /// The tag models read before a message ("user: …").
    pub fn tag(self) -> &'static str {
        match self {
            Kind::User => "user",
            Kind::Agent => "a1pa",
            Kind::Tool => "tool",
            Kind::Echo => "echo",
            Kind::Work => "work",
            Kind::Ai => "ai",
            Kind::Note => "note",
        }
    }

    pub fn code(self) -> u8 {
        match self {
            Kind::User => 0,
            Kind::Agent => 1,
            Kind::Tool => 2,
            Kind::Echo => 3,
            Kind::Work => 4,
            Kind::Ai => 5,
            Kind::Note => 6,
        }
    }

    pub fn from_code(code: u8) -> Option<Kind> {
        Kind::ALL.get(code as usize).copied()
    }

    pub fn from_tag(tag: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.tag() == tag)
    }

    /// A message starting a turn: the user's, or a subagent's report.
    pub fn starts_turn(self) -> bool {
        matches!(self, Kind::User | Kind::Work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for kind in Kind::ALL {
            assert_eq!(Kind::from_code(kind.code()), Some(kind));
            assert_eq!(Kind::from_tag(kind.tag()), Some(kind));
        }
        assert_eq!(Kind::from_code(7), None);
    }
}
