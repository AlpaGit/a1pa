//! The TEMP markers of one file's text: a comment that starts with the marker (`MARKER`), in the
//! comment syntax of the file's language (known by its extension or its name), its next comment
//! lines joined to it, and what it waits for read out of its words. Each line is read as code,
//! strings and comments, as the language writes them (`lex`): the marker in a string, in inline
//! code, in a multi-line string or in a language this does not know is no marker.

/// The marker, put together from parts so the repository's own sweep does not list this file.
pub(crate) const MARKER: &str = concat!("TE", "MP:");

/// The comment lines after a marker's own joined to it at most.
const MORE_LINES: usize = 6;
/// The bytes of a marker's words kept at most.
pub(crate) const MOST_BYTES: usize = 400;

/// How a kind of file writes comments and strings: comments from an opener to the line's end
/// (`line`) or between an opener and a close (`block`); strings between one character on a line
/// (`quotes`) or between an opener and a close over lines (`long`); `chars`: a `'` opens a char
/// literal of one character (`'x'`, `'\n'`), never a string (a lifetime or a type variable stays
/// code).
struct Syntax {
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
    quotes: &'static [char],
    long: &'static [(&'static str, &'static str)],
    chars: bool,
}

const C_BLOCK: &[(&str, &str)] = &[("/*", "*/")];
const ANGLE: &[(&str, &str)] = &[("<!--", "-->")];
/// Raw strings, text blocks and template literals that run over lines.
const C_LONG: &[(&str, &str)] = &[("r#\"", "\"#"), ("\"\"\"", "\"\"\""), ("`", "`")];
const TRIPLE: &[(&str, &str)] = &[("\"\"\"", "\"\"\""), ("'''", "'''")];
const SLASH: Syntax = Syntax {
    line: &["//"],
    block: C_BLOCK,
    quotes: &['"'],
    long: C_LONG,
    chars: true,
};
const HASH: Syntax = Syntax {
    line: &["#"],
    block: &[],
    quotes: &['"', '\''],
    long: TRIPLE,
    chars: false,
};
const DASH: Syntax = Syntax {
    line: &["--"],
    block: &[],
    quotes: &['"', '\''],
    long: &[],
    chars: false,
};
const SEMI: Syntax = Syntax {
    line: &[";"],
    block: &[],
    quotes: &['"'],
    long: &[],
    chars: false,
};
const PERCENT: Syntax = Syntax {
    line: &["%"],
    block: &[],
    quotes: &['"'],
    long: &[],
    chars: false,
};
/// Prose around the comments: an apostrophe is no quote, inline code is.
const MARKUP: Syntax = Syntax {
    line: &[],
    block: ANGLE,
    quotes: &['`'],
    long: &[],
    chars: false,
};
const CSS: Syntax = Syntax {
    line: &[],
    block: C_BLOCK,
    quotes: &['"', '\''],
    long: &[],
    chars: false,
};
const PHP: Syntax = Syntax {
    line: &["//", "#"],
    block: C_BLOCK,
    quotes: &['"', '\''],
    long: &[],
    chars: false,
};
const PAGES: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/"), ("<!--", "-->")],
    quotes: &['"', '\''],
    long: &[("`", "`")],
    chars: false,
};
const POWERSHELL: Syntax = Syntax {
    line: &["#"],
    block: &[("<#", "#>")],
    quotes: &['"', '\''],
    long: &[("@\"", "\"@"), ("@'", "'@")],
    chars: false,
};
const NIX: Syntax = Syntax {
    line: &["#"],
    block: C_BLOCK,
    quotes: &['"'],
    long: &[("''", "''")],
    chars: false,
};
const LUA: Syntax = Syntax {
    line: &["--"],
    block: &[("--[[", "]]")],
    quotes: &['"', '\''],
    long: &[("[[", "]]")],
    chars: false,
};
const HASKELL: Syntax = Syntax {
    line: &["--"],
    block: &[("{-", "-}")],
    quotes: &['"'],
    long: &[],
    chars: true,
};
const ML: Syntax = Syntax {
    line: &[],
    block: &[("(*", "*)")],
    quotes: &['"'],
    long: &[],
    chars: true,
};
const PASCAL: Syntax = Syntax {
    line: &["//"],
    block: &[("(*", "*)"), ("{", "}")],
    quotes: &['\''],
    long: &[],
    chars: false,
};
const FSHARP: Syntax = Syntax {
    line: &["//"],
    block: &[("(*", "*)")],
    quotes: &['"'],
    long: &[("\"\"\"", "\"\"\"")],
    chars: true,
};
const INI: Syntax = Syntax {
    line: &[";", "#"],
    block: &[],
    quotes: &['"'],
    long: &[],
    chars: false,
};
const BASIC: Syntax = Syntax {
    line: &["'"],
    block: &[],
    quotes: &['"'],
    long: &[],
    chars: false,
};
const BATCH: Syntax = Syntax {
    line: &["REM ", "rem ", "::"],
    block: &[],
    quotes: &['"'],
    long: &[],
    chars: false,
};
const VIM: Syntax = Syntax {
    line: &["\""],
    block: &[],
    quotes: &['\''],
    long: &[],
    chars: false,
};

/// Files known by their whole name, which has no extension of their language.
const NAMED: [&str; 12] = [
    "dockerfile",
    "containerfile",
    "makefile",
    "gnumakefile",
    "justfile",
    "gemfile",
    "rakefile",
    "cmakelists.txt",
    ".gitignore",
    ".dockerignore",
    ".editorconfig",
    ".env",
];

/// The syntax of a file by its name: its extension, or the whole name of a file that has none.
fn syntax(name: &str) -> Option<&'static Syntax> {
    if NAMED.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return Some(&HASH);
    }
    let ext = name.rsplit_once('.')?.1;
    // Lowered on the stack: called for every file of a walk, nothing allocated.
    let mut buf = [0u8; 12];
    let low = buf.get_mut(..ext.len())?;
    for (b, c) in low.iter_mut().zip(ext.bytes()) {
        *b = c.to_ascii_lowercase();
    }
    Some(match std::str::from_utf8(low).ok()? {
        "rs" | "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx" | "c" | "h" | "cc"
        | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "cs" | "java" | "kt" | "kts" | "swift" | "go"
        | "scala" | "sc" | "dart" | "groovy" | "gradle" | "proto" | "zig" | "sol" | "glsl"
        | "wgsl" | "hlsl" | "frag" | "vert" | "rc" | "json5" | "jsonc" | "m" | "mm" | "v"
        | "sv" | "scss" | "less" | "sass" | "d" | "odin" | "gleam" | "hx" => &SLASH,
        "css" => &CSS,
        "php" => &PHP,
        "vue" | "svelte" | "astro" => &PAGES,
        "py" | "pyi" | "rb" | "sh" | "bash" | "zsh" | "fish" | "toml" | "yaml" | "yml" | "r"
        | "pl" | "pm" | "ex" | "exs" | "nim" | "cmake" | "mk" | "conf" | "cfg" | "env" | "tf"
        | "hcl" | "cr" | "jl" | "coffee" | "service" | "desktop" | "properties" | "awk" | "tcl"
        | "gd" | "rake" | "gemspec" | "just" | "dockerfile" | "nu" | "elv" => &HASH,
        "ps1" | "psm1" | "psd1" => &POWERSHELL,
        "nix" => &NIX,
        "sql" | "elm" | "ada" | "adb" | "ads" | "vhd" | "vhdl" | "purs" => &DASH,
        "lua" => &LUA,
        "hs" | "lhs" => &HASKELL,
        "ml" | "mli" => &ML,
        "pas" => &PASCAL,
        "fs" | "fsx" | "fsi" => &FSHARP,
        "lisp" | "el" | "clj" | "cljs" | "cljc" | "edn" | "scm" | "ss" | "rkt" | "asm" | "s" => {
            &SEMI
        }
        "ini" => &INI,
        "tex" | "sty" | "cls" | "bib" | "erl" | "hrl" => &PERCENT,
        "md" | "markdown" | "html" | "htm" | "xml" | "svg" | "xaml" | "csproj" | "vbproj"
        | "fsproj" | "props" | "targets" | "plist" | "xsd" | "xsl" | "xslt" => &MARKUP,
        "vb" | "bas" | "vbs" => &BASIC,
        "bat" | "cmd" => &BATCH,
        "vim" => &VIM,
        _ => return None,
    })
}

/// Whether files named `name` are read at all: a language whose comments are known.
pub(crate) fn known(name: &str) -> bool {
    syntax(name).is_some()
}

/// One marker of a file: its line (from 1), what is left, and what it waits for when it says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub line: u32,
    pub text: String,
    pub waits: Option<String>,
}

/// The characters a comment's opener may be followed by before its words: a doc comment's
/// (`///`, `//!`, `/**`), a heading's (`##`), a banner's (`---`), and blanks.
fn lead(c: char) -> bool {
    matches!(c, ' ' | '\t' | '/' | '!' | '*' | '#' | '-' | ';' | '%')
}

/// One comment of a line: where its opener starts (0 for a block that goes on from a line
/// above), where its words start, its opener (a line comment's, to join the next lines), and for
/// a block its close and where that stands on this line.
struct Seg {
    start: usize,
    words: usize,
    opener: &'static str,
    close: Option<&'static str>,
    end: Option<usize>,
}

/// Where a line leaves the next one: in code, in a block comment or in a multi-line string, by
/// its close.
#[derive(Clone, Copy)]
enum State {
    Code,
    Block(&'static str),
    Long(&'static str),
}

/// The comments of each line of `lines`, read from the first: what is code, string or comment
/// as the language writes it.
fn lex(syntax: &'static Syntax, lines: &[&str]) -> Vec<Vec<Seg>> {
    let mut state = State::Code;
    // Allocated: one short list per line of a file that holds the marker (few).
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let mut segs = Vec::new();
        let mut i = 0;
        match state {
            State::Code => {}
            State::Block(close) => match line.find(close) {
                Some(e) => {
                    segs.push(Seg {
                        start: 0,
                        words: 0,
                        opener: "",
                        close: Some(close),
                        end: Some(e),
                    });
                    i = e + close.len();
                    state = State::Code;
                }
                None => {
                    segs.push(Seg {
                        start: 0,
                        words: 0,
                        opener: "",
                        close: Some(close),
                        end: None,
                    });
                    out.push(segs);
                    continue;
                }
            },
            State::Long(close) => match line.find(close) {
                Some(e) => {
                    i = e + close.len();
                    state = State::Code;
                }
                None => {
                    out.push(segs);
                    continue;
                }
            },
        }
        while let Some(ch) = line[i..].chars().next() {
            let rest = &line[i..];
            // An escaped character is never an opener (`\%` in TeX, `\"` outside a string).
            if ch == '\\' {
                i += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            if let Some((open, close)) = syntax.long.iter().find(|(o, _)| rest.starts_with(o)) {
                match rest[open.len()..].find(close) {
                    Some(e) => i += open.len() + e + close.len(),
                    None => {
                        state = State::Long(close);
                        break;
                    }
                }
                continue;
            }
            if let Some((open, close)) = syntax.block.iter().find(|(o, _)| rest.starts_with(o)) {
                let words = i + open.len();
                let end = line[words..].find(close).map(|e| words + e);
                segs.push(Seg {
                    start: i,
                    words,
                    opener: open,
                    close: Some(close),
                    end,
                });
                match end {
                    Some(e) => i = e + close.len(),
                    None => {
                        state = State::Block(close);
                        break;
                    }
                }
                continue;
            }
            if let Some(open) = syntax.line.iter().find(|o| rest.starts_with(*o)) {
                segs.push(Seg {
                    start: i,
                    words: i + open.len(),
                    opener: open,
                    close: None,
                    end: None,
                });
                break;
            }
            if syntax.quotes.contains(&ch) {
                // A string that does not close on its line runs to the line's end.
                match string_end(rest, ch) {
                    Some(n) => i += n,
                    None => break,
                }
                continue;
            }
            if syntax.chars
                && ch == '\''
                && let Some(n) = char_literal(rest)
            {
                i += n;
                continue;
            }
            i += ch.len_utf8();
        }
        out.push(segs);
    }
    out
}

/// The bytes of the string `rest` opens with `quote`, its close included; None when it does not
/// close on the line.
fn string_end(rest: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in rest.char_indices().skip(1) {
        match c {
            '\\' if !escaped => escaped = true,
            c if c == quote && !escaped => return Some(i + c.len_utf8()),
            _ => escaped = false,
        }
    }
    None
}

/// The bytes of the char literal `rest` starts with (`'x'`, `'\n'`, `'\u{e9}'`); None when the
/// `'` opens none (a lifetime, a type variable).
fn char_literal(rest: &str) -> Option<usize> {
    let mut chars = rest.char_indices().skip(1);
    let (_, c) = chars.next()?;
    if c == '\\' {
        // An escape: its close within a few characters.
        return rest[2..]
            .char_indices()
            .take(10)
            .find(|(_, c)| *c == '\'')
            .map(|(i, _)| 2 + i + 1);
    }
    match chars.next() {
        Some((i, '\'')) => Some(i + 1),
        _ => None,
    }
}

/// The words of a comment's text, without a close and the lead before them.
fn words_of(text: &str) -> &str {
    text.trim_start_matches(lead).trim()
}

/// The markers in `text`, a file named `name`; none for a language not known.
pub(crate) fn markers(name: &str, text: &str) -> Vec<Found> {
    let Some(syntax) = syntax(name) else {
        return Vec::new();
    };
    // Allocated: the file's lines and their comments, once per file that holds the marker.
    let lines: Vec<&str> = text.lines().collect();
    let segs = lex(syntax, &lines);
    let mut out = Vec::new();
    for (k, line) in lines.iter().enumerate() {
        // The first marker of the line that starts a comment's words.
        let found = segs[k].iter().find_map(|seg| {
            let to = seg.end.unwrap_or(line.len());
            line[seg.words..to]
                .match_indices(MARKER)
                .map(|(at, _)| seg.words + at)
                .find(|&at| line[seg.words..at].chars().all(lead))
                .map(|at| (at, seg))
        });
        let Some((at, seg)) = found else {
            continue;
        };
        let from = at + MARKER.len();
        // Allocated: the marker's words, its next comment lines joined.
        let mut words = words_of(&line[from..seg.end.unwrap_or(line.len()).max(from)]).to_string();
        let after_code = !line[..seg.start].trim().is_empty();
        for (n, next) in lines.iter().enumerate().skip(k + 1).take(MORE_LINES) {
            if next.contains(MARKER) || waits_of(&words).2 {
                break;
            }
            let more = match (seg.close, seg.end) {
                // A block's next lines, up to its close: the close found first, then the lead.
                (Some(_), None) => match segs[n].first() {
                    Some(s) if s.start == 0 && s.close.is_some() => {
                        let w = words_of(&next[..s.end.unwrap_or(next.len())]);
                        if !w.is_empty() {
                            push_words(&mut words, w);
                        }
                        if s.end.is_some() {
                            break;
                        }
                        continue;
                    }
                    _ => break,
                },
                (Some(_), Some(_)) => break,
                // A line comment's next lines when it stands alone, each one alone too.
                (None, _) if after_code => break,
                (None, _) => match segs[n].first() {
                    Some(s)
                        if s.close.is_none()
                            && s.opener == seg.opener
                            && next[..s.start].trim().is_empty() =>
                    {
                        words_of(&next[s.words..])
                    }
                    _ => break,
                },
            };
            if more.is_empty() {
                break;
            }
            push_words(&mut words, more);
        }
        let (text, waits, _) = waits_of(&words);
        if text.is_empty() && waits.is_none() {
            continue;
        }
        out.push(Found {
            line: k as u32 + 1,
            text: bounded(text),
            waits: waits.map(bounded),
        });
    }
    out
}

/// `w` after `words`, a space between.
fn push_words(words: &mut String, w: &str) {
    if !words.is_empty() {
        words.push(' ');
    }
    words.push_str(w);
}

/// Where a marker says what it waits for: in English as the agents write it, in French as the
/// project's rules do; a space or a colon after each (`(attendu` is another word).
const WAITS: [&str; 5] = [
    "(waits for",
    "(waits on",
    "(waiting for",
    "(attend",
    "(en attente de",
];

/// A marker's words and what it waits for, read out of the last parenthesis that says so (to
/// its matching close, or the end), and whether that parenthesis closed.
fn waits_of(words: &str) -> (&str, Option<&str>, bool) {
    // Lowered in ASCII only: every byte keeps its place, so a place found there is one in
    // `words` (the heads looked for are ASCII). Allocated: one short text, once per marker and
    // line joined.
    let lower = words.to_ascii_lowercase();
    let found = WAITS
        .iter()
        .filter_map(|w| {
            lower
                .match_indices(w)
                .map(|(i, _)| i)
                .filter(|&i| matches!(lower[i + w.len()..].chars().next(), None | Some(' ' | ':')))
                .last()
                .map(|i| (i, w.len()))
        })
        .max_by_key(|(i, _)| *i);
    let Some((at, n)) = found else {
        return (words.trim().trim_end_matches('.'), None, false);
    };
    let rest = words[at + n..].trim_start_matches([' ', ':']);
    let mut depth = 0usize;
    let mut end = None;
    for (i, c) in rest.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => {
                end = Some(i);
                break;
            }
            ')' => depth -= 1,
            _ => {}
        }
    }
    let waits = rest[..end.unwrap_or(rest.len())].trim();
    let text = words[..at]
        .trim()
        .trim_end_matches(['.', ',', ';', ':'])
        .trim();
    (text, (!waits.is_empty()).then_some(waits), end.is_some())
}

/// `s` within `MOST_BYTES`, cut at a character's end with a "…". Owned: kept by the index.
fn bounded(s: &str) -> String {
    if s.len() <= MOST_BYTES {
        return s.to_string();
    }
    let mut end = MOST_BYTES;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, text: &str) -> Vec<(u32, String, Option<String>)> {
        markers(name, &text.replace("@", MARKER))
            .into_iter()
            .map(|f| (f.line, f.text, f.waits))
            .collect()
    }

    fn one(line: u32, text: &str, waits: Option<&str>) -> (u32, String, Option<String>) {
        (line, text.into(), waits.map(Into::into))
    }

    /// Each language's own comments, a doc comment and a block, the next comment lines joined
    /// and what the marker waits for read out; a marker in a string, in inline code or after
    /// code that is no comment is no marker, nor one in a language not known.
    #[test]
    fn markers_are_read_in_each_languages_comments_only() {
        let rust = "fn a() {}\n// @ retry on 429 once the headers\n// are parsed (waits for: header parser)\n// the next item's doc\nfn b() {}\n/// @ doc marker\nlet s = \"@ not one\";\nlet t = \"// @ not one\"; // @ after code\n// a comment that is not its\nlet c = '\"'; let l: &'a str = x; // @ after a char\n";
        assert_eq!(
            found("lib.rs", rust),
            [
                one(
                    2,
                    "retry on 429 once the headers are parsed",
                    Some("header parser")
                ),
                one(6, "doc marker", None),
                one(8, "after code", None),
                one(10, "after a char", None),
            ]
        );
        let block = "/*\n * @ the browser joins here,\n * after Goal (waits for: item 53)\n */\nx();\n/* @ one line */\n";
        assert_eq!(
            found("menu.ts", block),
            [
                one(2, "the browser joins here, after Goal", Some("item 53")),
                one(6, "one line", None),
            ]
        );
        assert_eq!(
            found(
                "run.py",
                "x = \"#\"  # @ ce qui reste (attend : la décision)\nprint('# @ not one')\ns = \"\"\"\n# @ in a string\n\"\"\"\n# @ résultat (attendu par X)\n"
            ),
            [
                one(1, "ce qui reste", Some("la décision")),
                one(6, "résultat (attendu par X)", None),
            ]
        );
        assert_eq!(
            found("q.sql", "select 1; -- @ index (waits on: the migration)\n"),
            [one(1, "index", Some("the migration"))]
        );
        assert_eq!(
            found(
                "README.md",
                "Leave a `// @ x` comment.\n<!-- @ the guide's last part -->\n<!--\n@ the payment section\n-->\n"
            ),
            [
                one(2, "the guide's last part", None),
                one(4, "the payment section", None)
            ]
        );
        assert_eq!(
            found("Dockerfile", "# @ pin it\n"),
            [one(1, "pin it", None)]
        );
        assert_eq!(found("notes.txt", "// @ x\n"), [], "a language not known");
        assert_eq!(found("a.rs", "let @ = 1;\n"), [], "no comment");
    }

    /// A block's opener in a line comment opens nothing: a later marker stays a line comment's,
    /// the code after it out of its words.
    #[test]
    fn a_glob_in_a_line_comment_opens_no_block() {
        let text = "/// JSONL chat folder (main/*.jsonl)\nfn a() {}\n// @ the rest\nfn b() {}\n";
        assert_eq!(found("chat.rs", text), [one(3, "the rest", None)]);
    }
}
