//! A code block's colors: its language's grammar (the set the `bat` tool keeps, through
//! two-face) reads the code into scopes, each drawn in one of a few colors of the theme
//! (`Theme::syntax`; what a change adds and removes in the colors of success and danger). Read
//! off the window's thread: a block shows plain until its colors come, and they are kept for
//! every reply that shows the same code again. A block still being written stays plain, and so
//! does one too long to read quickly.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock};

use gpui::{HighlightStyle, Hsla};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

use crate::theme::Theme;

/// What a piece of code is, as it is drawn. A word of one byte, copied with its range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Keyword,
    String,
    Comment,
    Number,
    Function,
    Type,
    /// A line a change adds, or removes (a diff).
    Inserted,
    Deleted,
}

/// What a scope says of its pieces: a color, none, or an operator (a keyword when it is a word,
/// `in`, `typeof`, `and`; plain when it is a sign). A word of one byte, copied as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paint {
    Tint(Tint),
    Plain,
    Operator,
}

/// A block's colors: byte ranges of its code, in order, apart.
pub type Tints = Arc<[(Range<usize>, Tint)]>;

/// How many blocks' colors are kept at once, and as many before them: a block shown again moves
/// back among the first, the others are let go and read again if they come back.
const KEPT: usize = 512;

/// A block longer than this stays plain, the whole of it: its grammar would hold a thread for
/// long (a minified file), for a block no one reads as a whole.
const LONGEST: usize = 256 * 1024;

fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(two_face::syntax::extra_newlines)
}

/// The colors read so far, by block (`key`). Shared by the window's thread, which reads them,
/// and the threads that write them.
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

/// The colors kept now, and those kept before them.
#[derive(Default)]
struct Known {
    now: HashMap<u64, Tints>,
    before: HashMap<u64, Tints>,
}

impl Known {
    fn get(&mut self, key: u64) -> Option<Tints> {
        if let Some(tints) = self.now.get(&key) {
            // A share of the colors, for the frame that draws them.
            return Some(Arc::clone(tints));
        }
        let tints = self.before.remove(&key)?;
        // Shared between the cache and the frame.
        self.put(key, Arc::clone(&tints));
        Some(tints)
    }

    fn put(&mut self, key: u64, tints: Tints) {
        self.now.insert(key, tints);
        if self.now.len() >= KEPT {
            self.before = std::mem::take(&mut self.now);
        }
    }
}

/// What a block's colors are kept under: its language and its code.
pub fn key(lang: &str, code: &str) -> u64 {
    let mut h = DefaultHasher::new();
    lang.hash(&mut h);
    code.hash(&mut h);
    h.finish()
}

/// The colors kept for a block, if they were read.
pub fn kept(key: u64) -> Option<Tints> {
    // A thread that panicked holding the lock left whole maps: read on.
    let mut known = KNOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    known.as_mut()?.get(key)
}

/// The grammar of a language, by the name a fence gives it.
fn grammar(lang: &str) -> Option<&'static SyntaxReference> {
    // Names models write that the grammars do not answer to: the nearest grammar they have.
    const NEAREST: [(&[&str], &str); 13] = [
        (&["mjs", "cjs"], "js"),
        (&["pwsh", "psm1"], "ps1"),
        (&["docker", "containerfile"], "dockerfile"),
        (&["sh", "shell", "zsh", "console", "shellscript"], "bash"),
        (&["c++", "hpp", "cc"], "cpp"),
        (&["c#", "csharp"], "cs"),
        (&["golang"], "go"),
        (&["yml"], "yaml"),
        (&["py", "python3"], "python"),
        (&["jsonc", "json5"], "json"),
        (&["scss", "less"], "css"),
        (&["vue", "svelte"], "html"),
        (&["h"], "c"),
    ];
    let lang = lang.trim();
    let name = NEAREST
        .iter()
        .find(|(names, _)| names.iter().any(|n| n.eq_ignore_ascii_case(lang)))
        .map_or(lang, |(_, name)| name);
    syntaxes().find_syntax_by_token(name)
}

/// Reads the colors of a block and keeps them (`kept`), then hands them to the reply that asked
/// (which keeps its own, however many blocks the app shows): on a thread of its own, never the
/// window's.
pub fn read_and_keep(key: u64, lang: &str, code: &str) -> Tints {
    // A grammar that fails on the code, or stops on it, leaves it plain: kept as no color at
    // all, so that it is not asked again at each frame. Built before the lock is taken.
    let read = std::panic::catch_unwind(|| tint(lang, code));
    let tints: Tints = read.ok().flatten().unwrap_or_default().into();
    let mut known = KNOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Shared by the cache and the reply.
    known
        .get_or_insert_with(Known::default)
        .put(key, Arc::clone(&tints));
    tints
}

/// The scopes a color is read from, innermost first: the first that a piece's scope starts
/// with gives its color (None: drawn plain).
fn table() -> &'static [(Scope, Paint)] {
    // Built once, read by every block.
    static TABLE: OnceLock<Vec<(Scope, Paint)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        use Paint::{Operator, Plain};
        use Tint::*;
        let t = Paint::Tint;
        [
            ("comment", t(Comment)),
            ("markup.inserted", t(Inserted)),
            ("markup.deleted", t(Deleted)),
            ("string", t(String)),
            ("constant.character", t(String)),
            ("constant.numeric", t(Number)),
            ("constant.language", t(Number)),
            ("support.constant", t(Number)),
            ("keyword.operator", Operator),
            ("keyword", t(Keyword)),
            ("storage", t(Keyword)),
            ("variable.language", t(Keyword)),
            ("entity.name.tag", t(Keyword)),
            ("entity.name.function", t(Function)),
            ("support.function", t(Function)),
            ("support.macro", t(Function)),
            ("variable.function", t(Function)),
            ("entity.other.attribute-name", t(Function)),
            // A member named before its colon (`name: string`) is a name, not a type.
            ("entity.name.label", Plain),
            ("entity.name", t(Type)),
            ("entity.other.inherited-class", t(Type)),
            ("support.type", t(Type)),
            ("support.class", t(Type)),
        ]
        .into_iter()
        // A scope's name parses whenever it is made of words and dots, as all of these are.
        .filter_map(|(name, paint)| Scope::new(name).ok().map(|s| (s, paint)))
        .collect()
    })
}

/// What a piece under these scopes is: inside a comment, a comment (its markers, its links);
/// else what the innermost scope the table knows says (a key inside a plain string is a key).
fn paint_of(stack: &ScopeStack) -> Paint {
    let table = table();
    let scopes = stack.as_slice();
    let comment = Paint::Tint(Tint::Comment);
    let in_comment = scopes.iter().any(|s| {
        table
            .iter()
            .any(|(p, k)| *k == comment && p.is_prefix_of(*s))
    });
    if in_comment {
        return comment;
    }
    for scope in scopes.iter().rev() {
        if let Some((_, paint)) = table.iter().find(|(p, _)| p.is_prefix_of(*scope)) {
            return *paint;
        }
    }
    Paint::Plain
}

/// The colors of `code` in `lang`; None when no grammar knows it or the grammar fails on it.
pub fn tint(lang: &str, code: &str) -> Option<Vec<(Range<usize>, Tint)>> {
    if code.len() > LONGEST {
        return None;
    }
    let syntax = grammar(lang)?;
    let set = syntaxes();
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    // A block's colored pieces, a few per line.
    let mut out: Vec<(Range<usize>, Tint)> = Vec::new();
    let mut push = |range: Range<usize>, paint: Paint| {
        let tint = match paint {
            Paint::Tint(tint) => tint,
            Paint::Plain => return,
            // An operator that is a word reads as a keyword; a sign stays plain.
            Paint::Operator => {
                let word = &code[range.clone()];
                if word.is_empty() || !word.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_') {
                    return;
                }
                Tint::Keyword
            }
        };
        if range.is_empty() {
            return;
        }
        match out.last_mut() {
            Some((last, t)) if *t == tint && last.end == range.start => last.end = range.end,
            _ => out.push((range, tint)),
        }
    };
    let mut at = 0;
    for line in LinesWithEndings::from(code) {
        let ops = state.parse_line(line, set).ok()?;
        let mut from = 0;
        for (i, op) in ops {
            push(at + from..at + i, paint_of(&stack));
            stack.apply(&op).ok()?;
            from = i;
        }
        push(at + from..at + line.len(), paint_of(&stack));
        at += line.len();
    }
    Some(out)
}

/// How a block is drawn: each colored piece in its color, and the part `selected` on the
/// selection's background (colored or not), in order and apart. Read once per drawing by the
/// text, which keeps them: a walk over the pieces, nothing gathered here.
pub fn styles<'a>(
    tints: &'a [(Range<usize>, Tint)],
    selected: Option<Range<usize>>,
    theme: &'a Theme,
) -> impl Iterator<Item = (Range<usize>, HighlightStyle)> + 'a {
    let color = move |tint: Tint| -> Hsla {
        match tint {
            Tint::Keyword => theme.syntax.keyword,
            Tint::String => theme.syntax.string,
            Tint::Comment => theme.text_faint,
            Tint::Number => theme.syntax.number,
            Tint::Function => theme.syntax.function,
            Tint::Type => theme.syntax.kind,
            Tint::Inserted => theme.success,
            Tint::Deleted => theme.danger,
        }
    };
    let selected = selected.filter(|s| !s.is_empty());
    let mut at = 0;
    // Each piece after the plain stretch before it, then the plain stretch after the last one
    // (an end that no piece reaches): of a plain stretch, only its selected part is drawn.
    tints
        .iter()
        .map(|(range, tint)| (range.start, range.end, Some(*tint)))
        .chain(std::iter::once((usize::MAX, usize::MAX, None)))
        .flat_map(move |(start, end, tint)| {
            let plain = at..start.max(at);
            at = end.max(at);
            let before = selected
                .as_ref()
                .map(|s| plain.start.max(s.start)..plain.end.min(s.end))
                .filter(|r| !r.is_empty())
                .map(|r| (r, None, true));
            let parts = tint.map_or([None, None, None], |tint| match &selected {
                None => [Some((start..end, Some(tint), false)), None, None],
                Some(s) => [
                    (start..end.min(s.start), false),
                    (start.max(s.start)..end.min(s.end), true),
                    (start.max(s.end)..end, false),
                ]
                .map(|(r, chosen)| (!r.is_empty()).then_some((r, Some(tint), chosen))),
            });
            before.into_iter().chain(parts.into_iter().flatten())
        })
        .map(move |(range, tint, chosen)| {
            (
                range,
                HighlightStyle {
                    color: tint.map(color),
                    background_color: chosen.then_some(theme.selection),
                    ..HighlightStyle::default()
                },
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tinted<'a>(code: &'a str, tints: &[(Range<usize>, Tint)], tint: Tint) -> Vec<&'a str> {
        tints
            .iter()
            .filter(|(_, t)| *t == tint)
            .map(|(r, _)| &code[r.clone()])
            .collect()
    }

    /// A block reads into its keywords, strings, comments, numbers and names, by the grammar
    /// its fence names (or the nearest one); a language without one stays plain.
    #[test]
    fn code_reads_into_its_colors() {
        let code = "fn main() {\n    let n = 42; // the answer\n    println!(\"hi\");\n}\n";
        let tints = tint("rust", code).unwrap();
        assert!(tinted(code, &tints, Tint::Keyword).contains(&"fn"));
        assert!(tinted(code, &tints, Tint::Number).contains(&"42"));
        assert_eq!(tinted(code, &tints, Tint::Comment), ["// the answer\n"]);
        assert_eq!(tinted(code, &tints, Tint::String), ["\"hi\""]);
        assert!(tinted(code, &tints, Tint::Function).contains(&"main"));
        assert!(
            tint("mjs", "const a = 'x';").is_some(),
            "the nearest grammar"
        );
        assert!(tint("no-such-language", "x").is_none());
    }

    /// Drawn: each piece in its color, the selection's part on its background, colored or not,
    /// in order and apart.
    #[test]
    fn a_selection_keeps_the_colors_under_it() {
        let theme =
            crate::theme::Theme::new(crate::theme::Appearance::Dark, "ui".into(), "mono".into());
        let tints = [(0..2, Tint::Keyword), (5..8, Tint::String)];
        let ranges: Vec<(Range<usize>, bool, bool)> = styles(&tints, Some(1..6), &theme)
            .map(|(r, s)| (r, s.color.is_some(), s.background_color.is_some()))
            .collect();
        assert_eq!(
            ranges,
            [
                (0..1, true, false),
                (1..2, true, true),
                (2..5, false, true),
                (5..6, true, true),
                (6..8, true, false)
            ]
        );
    }

    /// What models write most reads the way an editor shows it: operators that are words as
    /// keywords, what a change adds and removes, a key of a list of settings apart from its
    /// value, a macro as a call, the names models give a language.
    #[test]
    fn words_diffs_and_keys_read_as_meant() {
        let code = "for x in xs {}\n";
        let tints = tint("rust", code).unwrap();
        assert!(
            tinted(code, &tints, Tint::Keyword).contains(&"in"),
            "{tints:?}"
        );
        let py = "if a and not b:\n    pass\n";
        let tints = tint("python", py).unwrap();
        let words = tinted(py, &tints, Tint::Keyword);
        assert!(
            words.contains(&"and") && words.contains(&"not"),
            "{words:?}"
        );
        let diff = "--- a\n+++ b\n-old\n+new\n";
        let tints = tint("diff", diff).unwrap();
        assert!(
            tinted(diff, &tints, Tint::Inserted)
                .iter()
                .any(|t| t.contains("new"))
        );
        assert!(
            tinted(diff, &tints, Tint::Deleted)
                .iter()
                .any(|t| t.contains("old"))
        );
        let yaml = "name: a1pa\n";
        let tints = tint("yml", yaml).unwrap();
        assert!(
            tinted(yaml, &tints, Tint::Keyword).contains(&"name"),
            "{tints:?}"
        );
        let mac = "fn f() { println!(\"x\"); }\n";
        let tints = tint("rust", mac).unwrap();
        assert!(
            tinted(mac, &tints, Tint::Function)
                .iter()
                .any(|t| t.starts_with("println"))
        );
        for lang in ["JSONC", "scss", "vue", "TS"] {
            assert!(grammar(lang).is_some(), "{lang}");
        }
        // The languages models write that once stayed plain, each by its own grammar.
        for lang in [
            "toml",
            "powershell",
            "pwsh",
            "dockerfile",
            "containerfile",
            "kotlin",
            "swift",
            "graphql",
            "zig",
            "nix",
            "elixir",
            "tsx",
        ] {
            assert!(grammar(lang).is_some(), "{lang}");
        }
        // TypeScript by its own grammar: its own words are keywords.
        let ts = "interface A { b: number }\n";
        let tints = tint("ts", ts).unwrap();
        assert!(
            tinted(ts, &tints, Tint::Keyword).contains(&"interface"),
            "{tints:?}"
        );
        assert!(
            tint("rust", &"x".repeat(LONGEST + 1)).is_none(),
            "too long to read"
        );
    }

    /// The colors of the blocks shown last stay kept, however many came before; a block shown
    /// again stays with them; the oldest are let go.
    #[test]
    fn the_blocks_shown_last_keep_their_colors() {
        let mut known = Known::default();
        let empty: Tints = Vec::new().into();
        for key in 0..KEPT as u64 + 10 {
            known.put(key, Arc::clone(&empty));
        }
        assert!(known.get(0).is_some(), "kept before the last ones");
        for key in 1000..1000 + KEPT as u64 {
            known.put(key, Arc::clone(&empty));
        }
        assert!(known.get(0).is_some(), "shown again, kept");
        assert!(known.get(1000 + KEPT as u64 - 1).is_some(), "the last one");
        assert!(known.get(1).is_none(), "the oldest let go");
    }
}
