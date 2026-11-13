//! What the user typed, as index queries, and how a message shows where it matched.
//!
//! The words of a query are cut and folded by the index's own tokenizer (`Db::words`), so a query
//! never holds a word the index would cut in two. The same folding is done here only to place a
//! snippet and emphasize the words found in it; where the two disagree (rare letters), a hit still
//! shows, its snippet from the message's start.

use std::borrow::Cow;
use std::ops::Range;

/// Words looked for at most: a pasted paragraph is not a query.
const TERMS: usize = 32;
/// Characters of context shown before the first word found.
const BEFORE: usize = 32;
/// Characters a snippet holds at most (the palette shows one line of it).
const LENGTH: usize = 160;

/// One word looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Term {
    /// As the index folded it.
    word: String,
    /// Matches every word it starts (two characters or more), else only itself.
    prefix: bool,
}

/// The words typed, each one required.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Query {
    terms: Vec<Term>,
}

/// Whether there is enough to look for: two letters or digits.
pub(crate) fn searchable(typed: &str) -> bool {
    typed.chars().filter(|c| c.is_alphanumeric()).count() >= 2
}

/// The text the index is given: French ligatures spelled out (œ as oe), which its tokenizer keeps
/// as letters of their own, so that "coeur" finds "cœur". The index holds no text: this costs
/// nothing on disk.
pub(super) fn plain(text: &str) -> Cow<'_, str> {
    if !text.contains(['œ', 'Œ', 'æ', 'Æ']) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.replace('œ', "oe")
            .replace('Œ', "OE")
            .replace('æ', "ae")
            .replace('Æ', "AE"),
    )
}

impl Query {
    /// The words the index found in what was typed (`Db::words`).
    pub fn new(words: Vec<String>) -> Query {
        let terms = words
            .into_iter()
            .filter(|w| !w.is_empty())
            .take(TERMS)
            .map(|word| Term {
                prefix: word.chars().count() >= 2,
                word,
            })
            .collect();
        Query { terms }
    }

    /// Nothing to look for: under two characters in all.
    pub fn is_empty(&self) -> bool {
        self.terms
            .iter()
            .map(|t| t.word.chars().count())
            .sum::<usize>()
            < 2
    }

    /// The FTS5 expression: every word quoted, as a prefix or whole. Each is one token of the
    /// index's own (never a phrase, which it cannot answer).
    pub fn expr(&self, prefixes: bool) -> String {
        self.terms
            .iter()
            .map(|t| {
                let star = if prefixes && t.prefix { "*" } else { "" };
                format!("\"{}\"{star}", t.word.replace('"', "\"\""))
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Whether some word looked for as a prefix makes the prefix query differ from the whole-word
    /// one.
    pub fn has_prefixes(&self) -> bool {
        self.terms.iter().any(|t| t.prefix)
    }

    /// Whether a word of a message, folded, is one the user looks for.
    fn finds(&self, folded: &str) -> bool {
        self.terms.iter().any(|t| {
            let word = fold(&t.word);
            if t.prefix {
                folded.starts_with(&word)
            } else {
                folded == word
            }
        })
    }
}

/// Combining marks: they continue a word and fold away.
fn is_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F
    )
}

/// The words of a text, as byte ranges: runs of letters and digits (marks continue a word).
pub(super) fn tokens(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut chars = text.char_indices().peekable();
    std::iter::from_fn(move || {
        let (start, _) = chars.by_ref().find(|&(_, c)| c.is_alphanumeric())?;
        let mut end = text.len();
        while let Some(&(k, c)) = chars.peek() {
            if !(c.is_alphanumeric() || is_mark(c)) {
                end = k;
                break;
            }
            chars.next();
        }
        Some(start..end)
    })
}

/// Where the words `typed` (as the user wrote them) stand in `text`: the byte ranges of the
/// words of `text` they find, case and accents aside, each typed word as a prefix (two
/// characters or more), as the search finds messages. Sorted, not overlapping.
pub fn matches(text: &str, typed: &str) -> Vec<Range<usize>> {
    let words: Vec<String> = tokens(typed).map(|r| fold(&typed[r])).collect();
    let query = Query::new(words);
    if query.is_empty() {
        return Vec::new();
    }
    tokens(text)
        .filter(|r| query.finds(&fold(&text[r.clone()])))
        .collect()
}

/// An excerpt of `text` on one line around the first word of `typed` it holds, and the byte
/// ranges of the words found in it, each typed word read as `matches` reads it. None: a word
/// typed is not in `text`. Under two characters typed: its start, nothing found.
pub(crate) fn excerpt(text: &str, typed: &str) -> Option<(String, Vec<Range<usize>>)> {
    // Allocated: the words typed, folded, once per text looked at (a few short words).
    let query = Query::new(tokens(typed).map(|r| fold(&typed[r])).collect());
    if !query.is_empty() {
        // Allocated: the text's words folded, once per text looked at.
        let words: Vec<String> = tokens(text).map(|r| fold(&text[r])).collect();
        let held = |t: &Term| {
            let word = fold(&t.word);
            words.iter().any(|w| match t.prefix {
                true => w.starts_with(&word),
                false => *w == word,
            })
        };
        if !query.terms.iter().all(held) {
            return None;
        }
    }
    Some(snippet(text, &query))
}

/// A word without case, accents or ligatures, as the index compares words.
pub fn fold(word: &str) -> String {
    plain(word)
        .chars()
        .filter(|&c| !is_mark(c))
        .flat_map(char::to_lowercase)
        .map(unaccent)
        .collect()
}

/// A lowercase Latin letter without its accent.
fn unaccent(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' | 'ħ' => 'h',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ţ' | 'ť' | 'ŧ' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        c => c,
    }
}

/// A short excerpt of `text` on one line, around the first word found, and the byte ranges of
/// the words found in it.
pub(super) fn snippet(text: &str, query: &Query) -> (String, Vec<Range<usize>>) {
    let anchor = tokens(text)
        .find(|r| query.finds(&fold(&text[r.clone()])))
        .map_or(0, |r| r.start);
    // A little context before it, from the start of a word.
    let mut start = text[..anchor]
        .char_indices()
        .rev()
        .take(BEFORE)
        .last()
        .map_or(anchor, |(k, _)| k);
    if start > 0
        && let Some((k, c)) = text[start..anchor]
            .char_indices()
            .find(|&(_, c)| c.is_whitespace())
    {
        start += k + c.len_utf8();
    }
    let end = text[start..]
        .char_indices()
        .nth(LENGTH)
        .map_or(text.len(), |(k, _)| start + k);
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    let mut gap = false;
    for c in text[start..end].chars() {
        if c.is_whitespace() {
            gap = true;
        } else if c == '*' || c == '`' {
            // Markdown's emphasis and code marks: noise on one line.
        } else {
            if gap && !out.is_empty() && !out.ends_with('…') {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        }
    }
    if end < text.len() {
        out.push('…');
    }
    let found = tokens(&out)
        .filter(|r| query.finds(&fold(&out[r.clone()])))
        .collect();
    (out, found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(text: &str, ranges: &[Range<usize>]) -> Vec<String> {
        ranges.iter().map(|r| text[r.clone()].to_string()).collect()
    }

    fn q(words: &[&str]) -> Query {
        Query::new(words.iter().map(|w| w.to_string()).collect())
    }

    #[test]
    fn queries_quote_every_word_and_prefix_long_ones() {
        let query = q(&["decision", "a", "l", "arret", "x\"y"]);
        assert_eq!(
            query.expr(true),
            "\"decision\"* \"a\" \"l\" \"arret\"* \"x\"\"y\"*"
        );
        assert_eq!(
            query.expr(false),
            "\"decision\" \"a\" \"l\" \"arret\" \"x\"\"y\""
        );
        assert!(q(&["a"]).is_empty());
        assert!(q(&[]).is_empty());
        assert!(!q(&["a", "b"]).is_empty());
        assert!(!q(&["a"]).has_prefixes());
        assert!(searchable("a b") && !searchable("a ,; "));
    }

    /// The words typed are found where they stand, case and accents aside, each as a prefix.
    #[test]
    fn matches_say_where_the_words_stand() {
        let text = "Le Cœur de l'été : un ÉTÉ chaud, été comme hiver.";
        let found: Vec<&str> = matches(text, "ete coeur")
            .into_iter()
            .map(|r| &text[r])
            .collect();
        assert_eq!(found, ["Cœur", "été", "ÉTÉ", "été"]);
        assert_eq!(matches("migration Postgres", "postg").len(), 1);
        assert!(
            matches("anything", "a").is_empty(),
            "one letter finds nothing"
        );
        assert!(matches("abc", "").is_empty());
    }

    #[test]
    fn folding_drops_case_accents_and_ligatures() {
        assert_eq!(fold("Élément"), "element");
        assert_eq!(fold("CRÉÉ"), "cree");
        assert_eq!(fold("e\u{301}te\u{301}"), "ete");
        assert_eq!(fold("Œuvre"), "oeuvre");
        assert_eq!(plain("un cœur, l'Æther"), "un coeur, l'AEther");
        assert!(matches!(plain("rien"), Cow::Borrowed(_)));
    }

    #[test]
    fn snippets_center_on_the_match_and_mark_it() {
        let text = format!(
            "{}La **décision** du serveur : on déploie\n\nle `worker` demain.",
            "Un long préambule qui ne parle de rien d'utile ici. ".repeat(3)
        );
        let (s, found) = snippet(&text, &q(&["decision", "work"]));
        assert!(s.starts_with('…'), "{s}");
        assert!(
            s.contains("La décision du serveur : on déploie le worker demain."),
            "{s}"
        );
        assert_eq!(marked(&s, &found), ["décision", "worker"]);
        // Nothing found where the index found it (a folding apart): the message's start.
        let (s, found) = snippet("Straße is far", &q(&["strasse"]));
        assert_eq!(s, "Straße is far");
        assert!(found.is_empty());
    }

    #[test]
    fn long_snippets_are_cut_on_both_sides() {
        let text = format!("{} needle {}", "mot ".repeat(100), "suite ".repeat(100));
        let (s, found) = snippet(&text, &q(&["needle"]));
        assert!(s.starts_with('…') && s.ends_with('…'), "{s}");
        assert!(s.chars().count() <= LENGTH + 2);
        assert_eq!(marked(&s, &found), ["needle"]);
    }
}
