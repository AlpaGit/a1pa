//! Where a call's context goes (item 41 of the list): each part of the request a1pa sends (a
//! turn, a compaction, a title, a commit message, a side question, a goal's review, a conflict's
//! resolution), weighed in bytes where the request is built, as tokens at the model's rate
//! (`rates`), then set against what the provider counted for the call's first request. What a
//! coding agent's CLI adds by itself shows apart: the instruction files it loads (`files`),
//! found as it looks for them, and the rest it adds (its own prompt, its tools and servers),
//! which only the count tells, never guessed. Kept in memory for the conversation open (the last
//! call of each kind and the average of this run): nothing goes to disk, a spread is weighed
//! again at the next call.

pub mod files;
mod keep;
mod rates;
pub mod said;
mod side;
mod turn;

use std::path::{Path, PathBuf};

use alpaa_core::{Ask, Block, Usage};
use serde::{Deserialize, Serialize};

use crate::config::ConnectorKind;

pub use keep::{Last, Sums, next_kind};
pub(crate) use rates::Rates;
pub use rates::{Rate, START};
pub(crate) use side::{Counts, Weighed};

/// Which call a spread is of. Copied: a tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Call {
    /// A turn: the view and the messages (docs/MEMORY.md §7).
    #[default]
    Turn,
    /// A summary of a node (docs/MEMORY.md §4).
    Compaction,
    /// A conversation's title.
    Title,
    /// A commit message for the conversation's folder.
    Commit,
    /// A question on the side (docs/MEMORY.md §8 bis).
    Side,
    /// A review of the conversation's goal (docs/MEMORY.md §7.3).
    Review,
    /// The resolution of a file in conflict, for the conversation's folder.
    Resolve,
    /// A summary of the conversation's history, Smart-Compact off (docs/MEMORY.md §9 bis): an
    /// API's, or the `/compact` of a coding agent's session at rest.
    Summary,
}

impl Call {
    /// Every kind, in the order the front ends offer them.
    pub const ALL: [Call; 8] = [
        Call::Turn,
        Call::Compaction,
        Call::Summary,
        Call::Title,
        Call::Commit,
        Call::Side,
        Call::Review,
        Call::Resolve,
    ];
}

/// A part of a call's context, in the order a request carries them. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// a1pa's system prompt and the user's instructions after it; a call's own instructions.
    System,
    /// The skills' block, before the view (docs/MEMORY.md §7.4).
    Skills,
    /// The definitions of the tools a1pa gives (memory, goal, skill).
    Tools,
    /// The view of the memory (docs/MEMORY.md §5), or with Smart-Compact off, the history.
    Memory,
    /// The turn's state after the view: the time, folders, mode, that the call is a turn, goal,
    /// work list.
    State,
    /// The new messages, whole; the first exchange a title is written from.
    Messages,
    /// Their images and the pages of their PDFs.
    Files,
    /// The instruction files the agent's CLI loads by itself (`files`).
    Instructions,
    /// What the CLI adds beyond: its own prompt, its tools and servers, as counted.
    Agent,
    /// What the call is asked, after what it reads: a compaction's task and its ruler (and the
    /// note after a line too long), the last words of a title's, a commit message's or a
    /// review's request.
    Task,
    /// The lines or the message a compaction compresses.
    Source,
    /// The repository's own rules about commits.
    Rules,
    /// The repository's latest commit subjects.
    Subjects,
    /// The changes a commit message describes; the file a resolution reads.
    Changes,
}

/// A part's weight: its bytes, exact, and its tokens, at the model's rate (or a fixed estimate
/// for images and pages, whose bytes are none of the text's). Copied: a tag and two numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    pub part: Part,
    pub bytes: u64,
    pub tokens: u64,
}

/// The view's lines of one level (a line of level `l` covers `2^l` messages). Copied: numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Level {
    pub level: u8,
    pub bytes: u64,
    pub tokens: u64,
}

/// An instruction file the CLI loads: its path, its weight. Cloned with its spread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instruction {
    pub path: PathBuf,
    pub bytes: u64,
    pub tokens: u64,
}

/// A skill in the turn's skills block (docs/MEMORY.md §7.4): its name, its weight, and whether
/// it went whole (else named, with its description). Cloned with its spread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillShare {
    pub name: String,
    pub bytes: u64,
    pub tokens: u64,
    pub whole: bool,
}

/// What the provider counted for the call's first request (before any tool step of the call)
/// and for its last one. Traffic is boxed so every unrelated engine event stays small.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counted {
    /// The first request's input, in all.
    pub first: u64,
    /// Of it, read from the cache.
    pub read: u64,
    /// Of it, written to the cache.
    pub wrote: u64,
    /// The last request's input: the first plus what the call's tool steps added.
    pub last: u64,
    /// All observed requests of this call, not a cumulative session total.
    #[serde(default)]
    pub traffic: Option<Box<alpaa_core::Traffic>>,
    /// A CLI's internal requests may not all be exposed, especially on resume or interruption.
    #[serde(default)]
    pub reported_only: bool,
}

/// A call's context, as weighed and as counted. Cloned: each event to the front ends carries
/// its copy.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spread {
    /// The call it is of.
    pub call: Call,
    /// The parts weighed, in the request's order; `Instructions` and `Agent` for a coding
    /// agent's CLI. A part that weighs nothing is left out.
    pub shares: Vec<Share>,
    /// The view's lines by level, finest first.
    pub levels: Vec<Level>,
    /// The skills in the skills block, in its order.
    pub skills: Vec<SkillShare>,
    /// The instruction files the CLI loads, each with its weight.
    pub instructions: Vec<Instruction>,
    /// The model's window, in tokens (0: unknown).
    pub window: u64,
    /// What the provider counted, once it did.
    pub counted: Option<Counted>,
    /// The parts' average over the calls of this kind this run (shares as above).
    pub average: Vec<Share>,
    /// The rate the bytes were made tokens at (`Rate`).
    pub rate: Rate,
}

/// Bytes as tokens at a rate of `centi` hundredths of a byte a token.
fn at_rate(bytes: u64, centi: u16) -> u64 {
    (bytes * 100).div_ceil(u64::from(centi.max(1)))
}

/// The view's bytes by level, read off its lines (`id+n|text`, `n = 2^level`), finest first; a
/// line that names none (the tags around the view) counts in no level. Tokens come with the
/// spread's rate (`Spread::rated`).
pub fn levels(view: &[Block]) -> Vec<Level> {
    // Owned: the bytes a level, a dozen levels at most.
    let mut by: Vec<Level> = Vec::new();
    for line in view.iter().flat_map(|b| b.text.lines()) {
        let Some(n) = line
            .split_once('|')
            .and_then(|(head, _)| head.split_once('+'))
            .and_then(|(_, n)| n.parse::<u64>().ok())
            .filter(|n| n.is_power_of_two())
        else {
            continue;
        };
        let level = n.trailing_zeros() as u8;
        let bytes = line.len() as u64 + 1;
        match by.iter_mut().find(|l| l.level == level) {
            Some(l) => l.bytes += bytes,
            None => by.push(Level {
                level,
                bytes,
                tokens: 0,
            }),
        }
    }
    by.sort_by_key(|l| l.level);
    by
}

impl Spread {
    /// A spread of `call` in a window of `window` tokens, its parts to come.
    pub fn of(call: Call, window: u64) -> Spread {
        Spread {
            call,
            window,
            ..Spread::default()
        }
    }

    /// Adds `bytes` to `part` (a part weighed twice adds up); nothing for none.
    pub fn add(&mut self, part: Part, bytes: usize) {
        self.put(part, bytes as u64, 0);
    }

    /// Adds `tokens` to `part`, a fixed estimate (images, a PDF's pages).
    pub fn add_tokens(&mut self, part: Part, tokens: u64) {
        self.put(part, 0, tokens);
    }

    fn put(&mut self, part: Part, bytes: u64, tokens: u64) {
        if bytes == 0 && tokens == 0 {
            return;
        }
        match self.shares.iter_mut().find(|s| s.part == part) {
            Some(s) => {
                s.bytes += bytes;
                s.tokens += tokens;
            }
            None => self.shares.push(Share {
                part,
                bytes,
                tokens,
            }),
        }
    }

    /// Adds the view `blocks` as the memory, by level too.
    pub fn add_view(&mut self, blocks: &[Block]) {
        self.add(Part::Memory, blocks.iter().map(|b| b.text.len()).sum());
        self.levels = levels(blocks);
    }

    /// Makes the bytes tokens at `rate`: each part's, each level's, skill's and file's. A part
    /// of a fixed estimate (bytes none) keeps its tokens.
    pub fn rated(&mut self, rate: Rate) {
        self.rate = rate;
        let c = rate.centi;
        for s in &mut self.shares {
            // A part of a fixed estimate only (images, a PDF's pages: no bytes) keeps it.
            if s.bytes > 0 {
                s.tokens = at_rate(s.bytes, c);
            }
        }
        for l in &mut self.levels {
            l.tokens = at_rate(l.bytes, c);
        }
        for k in &mut self.skills {
            k.tokens = at_rate(k.bytes, c);
        }
        for f in &mut self.instructions {
            f.tokens = at_rate(f.bytes, c);
        }
        // The instruction files are one part, weighed again with them.
        let files: u64 = self.instructions.iter().map(|f| f.tokens).sum();
        if let Some(s) = self
            .shares
            .iter_mut()
            .find(|s| s.part == Part::Instructions)
        {
            s.tokens = files;
        }
    }

    /// The weight of `part` in tokens, 0 when it has none.
    pub fn tokens_of(&self, part: Part) -> u64 {
        self.share(part).map_or(0, |s| s.tokens)
    }

    /// The weight of `part` in bytes, 0 when it has none (or only a fixed estimate).
    pub fn bytes_of(&self, part: Part) -> u64 {
        self.share(part).map_or(0, |s| s.bytes)
    }

    fn share(&self, part: Part) -> Option<&Share> {
        self.shares.iter().find(|s| s.part == part)
    }

    /// The parts a1pa weighed, in tokens (what the CLI adds left out).
    pub fn weighed(&self) -> u64 {
        self.shares
            .iter()
            .filter(|s| s.part != Part::Agent)
            .map(|s| s.tokens)
            .sum()
    }

    /// The bytes of the text a1pa weighed, every part's.
    pub fn text_bytes(&self) -> u64 {
        self.shares.iter().map(|s| s.bytes).sum()
    }

    /// The tokens a1pa estimates without bytes (images, pages): what a rate does not set.
    pub fn fixed_tokens(&self) -> u64 {
        self.shares
            .iter()
            .filter(|s| s.part == Part::Files)
            .map(|s| s.tokens)
            .sum()
    }

    /// Sets what the provider counted; for a coding agent's CLI (`agent`), what its count holds
    /// beyond the parts weighed becomes `Agent`, never a guess (nothing when the count holds
    /// less).
    pub fn count(&mut self, first: &Usage, last: &Usage, agent: bool) {
        self.counted = Some(Counted {
            first: first.prefix(),
            read: first.cache_read,
            wrote: first.cache_write,
            last: last.prefix(),
            traffic: None,
            reported_only: false,
        });
        self.shares.retain(|s| s.part != Part::Agent);
        let rest = first.prefix().saturating_sub(self.weighed());
        if agent && rest > 0 {
            self.shares.push(Share {
                part: Part::Agent,
                bytes: 0,
                tokens: rest,
            });
        }
    }
}

/// A request weighed without its parts told apart (Smart-Compact off, the agent keeps its own
/// context): its system prompt, its tools, what its blocks carry, its images and the `pages` of
/// its PDFs.
pub fn of_ask(ask: &Ask, window: u64, pages: u64) -> Spread {
    let tool_bytes = ask.tools.as_ref().map_or(0, |t| tool_bytes(&t.specs()));
    let images = ask
        .imgs
        .iter()
        .filter(|i| i.mime != alpaa_core::PDF)
        .count() as u64;
    let mut s = Spread::of(Call::Turn, window);
    s.add(Part::System, ask.system.len());
    s.add(Part::Tools, tool_bytes);
    s.add(
        Part::Messages,
        ask.blocks.iter().map(|b| b.text.len()).sum(),
    );
    s.add_tokens(
        Part::Files,
        images * crate::chat::fit::IMAGE_TOKENS + pages * crate::attach::PAGE_TOKENS,
    );
    s
}

/// The bytes of tools' definitions: their names, descriptions and schemas, as a request carries
/// them (each provider in its own frame around them).
pub fn tool_bytes(specs: &[alpaa_core::ToolSpec]) -> usize {
    specs
        .iter()
        .map(|s| s.name.len() + s.description.len() + s.schema.to_string().len())
        .sum()
}

/// The instruction files the CLI of an account of `kind` loads by itself, working in `cwd` with
/// its config folder `home` (`files`); none for another kind. Tokens come with the rate.
pub(crate) fn loaded(kind: ConnectorKind, cwd: &Path, home: &Path) -> Vec<Instruction> {
    let found = match kind {
        ConnectorKind::AnthropicAccount => files::claude_code(cwd, home, managed()),
        ConnectorKind::ChatgptAccount => files::codex(cwd, home),
        _ => Vec::new(),
    };
    // Owned: the files with their weights, sent with the spread (a few at most).
    found
        .into_iter()
        .map(|f| Instruction {
            path: f.path,
            bytes: f.bytes,
            tokens: 0,
        })
        .collect()
}

/// The organization's managed `CLAUDE.md`, where Claude Code's documentation puts it.
fn managed() -> Option<&'static Path> {
    let path = Path::new(if cfg!(windows) {
        r"C:\Program Files\ClaudeCode\CLAUDE.md"
    } else if cfg!(target_os = "macos") {
        "/Library/Application Support/ClaudeCode/CLAUDE.md"
    } else {
        "/etc/claude-code/CLAUDE.md"
    });
    path.is_file().then_some(path)
}

impl Spread {
    /// Adds the instruction files the CLI loads, as one part and file by file.
    pub(crate) fn with_instructions(&mut self, found: Vec<Instruction>) {
        self.add(
            Part::Instructions,
            found.iter().map(|f| f.bytes as usize).sum(),
        );
        self.instructions = found;
    }
}

#[cfg(test)]
mod tests;
