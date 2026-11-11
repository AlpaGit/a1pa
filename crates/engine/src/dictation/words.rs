//! What becomes of the words heard before they reach the field: hesitations taken out ("euh",
//! "um"), and the user's own words written their way. An entry of the user's dictionary is a term,
//! alone or with the ways the model mishears it: `Kubernetes: kubernetis, cube a netis`. A variant
//! heard becomes the term; a word heard close to a term of five letters or more (a letter or two
//! off) becomes the term too. The terms, and the names of the conversation's projects, also go to
//! the model as hints, where it takes them.

/// Hesitations in every language, and in a few.
const ANY: [&str; 13] = [
    "uh", "uhm", "umm", "uhh", "uhhh", "ehh", "ehm", "ahm", "hmm", "hm", "mmm", "хм", "ммм",
];

fn hesitations(lang: Option<&str>) -> &'static [&'static str] {
    match lang.map(|l| l.split(['-', '_']).next().unwrap_or(l)) {
        Some("en") => &["um", "ah", "eh"],
        Some("de") => &["äh", "ähm"],
        Some("fr") => &["euh"],
        _ => &[],
    }
}

/// `text` without its hesitations (a comma or a period right after one goes with it), its
/// spaces single.
pub fn without_hesitations(text: &str, lang: Option<&str>) -> String {
    let own = hesitations(lang);
    let is_one = |w: &str| {
        let bare = w.trim_end_matches([',', '.']).to_lowercase();
        ANY.contains(&bare.as_str()) || own.contains(&bare.as_str())
    };
    // Owned: the words kept (borrowed), joined once into the text that goes on.
    let kept: Vec<&str> = text.split_whitespace().filter(|w| !is_one(w)).collect();
    kept.join(" ")
}

/// An entry of the user's dictionary: the term, and how the model may write it instead.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub term: String,
    pub heard: Vec<String>,
}

/// The dictionary as the settings keep it, one entry per line (`term` or `term: a, b`).
pub fn entries(lines: &[String]) -> Vec<Entry> {
    lines
        .iter()
        .filter_map(|line| {
            let (term, rest) = line.split_once(':').unwrap_or((line, ""));
            let term = term.trim();
            (!term.is_empty()).then(|| Entry {
                // Owned: the dictionary is made once per dictation, from the settings.
                term: term.to_string(),
                // Owned, lowercase: what is compared, a few short words per entry.
                heard: rest
                    .split(',')
                    .map(str::trim)
                    .filter(|h| !h.is_empty())
                    .map(str::to_lowercase)
                    .collect(),
            })
        })
        .collect()
}

/// `text` with the dictionary's words written the user's way.
pub fn corrected(text: &str, dict: &[Entry]) -> String {
    if dict.is_empty() {
        // Owned: the text that goes on, as it came.
        return text.to_string();
    }
    // Owned: the text being corrected, a dictation's few sentences.
    let mut out = text.to_string();
    // The variants first, longest first: "cube a netis" before "cube". Borrowed pairs, sorted.
    let mut variants: Vec<(&str, &str)> = dict
        .iter()
        .flat_map(|e| e.heard.iter().map(move |h| (h.as_str(), e.term.as_str())))
        .collect();
    variants.sort_by_key(|(h, _)| std::cmp::Reverse(h.len()));
    for (heard, term) in variants {
        out = replace_words(&out, heard, term);
    }
    // Then each word near a term. The terms of one word, lowered once (owned: a handful); the
    // table's rows reused from word to word.
    let terms: Vec<(&str, Vec<char>)> = dict
        .iter()
        .map(|e| e.term.as_str())
        .filter(|t| t.chars().count() >= 5 && !t.contains(' '))
        .map(|t| (t, t.to_lowercase().chars().collect()))
        .collect();
    let mut rows = (Vec::new(), Vec::new());
    // Owned: the text as it is written again, as long as the dictation's.
    let mut written = String::with_capacity(out.len());
    for piece in out.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        let (lead, core, punct) = split_punct(word);
        match near_term(core, &terms, &mut rows) {
            Some(term) => {
                written.push_str(lead);
                written.push_str(term);
                written.push_str(punct);
                written.push_str(&piece[word.len()..]);
            }
            None => written.push_str(piece),
        }
    }
    written
}

/// A word between the punctuation before and after it: `(lead, word, punct)`.
fn split_punct(word: &str) -> (&str, &str, &str) {
    let start = word
        .char_indices()
        .find(|(_, c)| c.is_alphanumeric())
        .map_or(word.len(), |(i, _)| i);
    let (lead, rest) = word.split_at(start);
    let end = rest
        .char_indices()
        .rev()
        .take_while(|(_, c)| !c.is_alphanumeric())
        .last()
        .map_or(rest.len(), |(i, _)| i);
    let (core, punct) = rest.split_at(end);
    (lead, core, punct)
}

/// The term `word` is a slip of: its first letter kept, a few letters off, under 18 in a hundred
/// of the longer of the two (one in six letters, two in twelve).
fn near_term<'a>(
    word: &str,
    terms: &[(&'a str, Vec<char>)],
    rows: &mut (Vec<usize>, Vec<usize>),
) -> Option<&'a str> {
    let mut key = word.chars().flat_map(char::to_lowercase);
    let first = key.next()?;
    let key = std::iter::once(first).chain(key);
    let n = word.chars().count();
    if n < 4 {
        return None;
    }
    terms.iter().find_map(|(t, lower)| {
        if lower.first() != Some(&first) {
            return None;
        }
        let d = distance(key.clone(), lower, rows);
        if d == 0 {
            // The same word in another case: written the term's way.
            return (*t != word).then_some(*t);
        }
        ((d as f64) / (n.max(lower.len()) as f64) < 0.18).then_some(*t)
    })
}

/// The edit distance between two words, by characters, in the rows given.
fn distance(
    a: impl Iterator<Item = char>,
    b: &[char],
    (row, next): &mut (Vec<usize>, Vec<usize>),
) -> usize {
    row.clear();
    row.extend(0..=b.len());
    for (i, ca) in a.enumerate() {
        next.clear();
        next.push(i + 1);
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            next.push((row[j] + cost).min(row[j + 1] + 1).min(next[j] + 1));
        }
        std::mem::swap(row, next);
    }
    row[b.len()]
}

/// `text` with each whole-word occurrence of `heard` (any case) written `term`.
fn replace_words(text: &str, heard: &str, term: &str) -> String {
    let lower = text.to_lowercase();
    // The lowercase text keeps the original's byte offsets only where case changes no length:
    // otherwise, nothing is replaced rather than something misplaced.
    if lower.len() != text.len() {
        // Owned: the text that goes on, unchanged.
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(k) = lower[at..].find(heard) {
        let start = at + k;
        let end = start + heard.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        let whole = before.is_none_or(|c| !c.is_alphanumeric())
            && after.is_none_or(|c| !c.is_alphanumeric());
        out.push_str(&text[at..start]);
        out.push_str(if whole { term } else { &text[start..end] });
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

/// The most hints a model is given, and the longest one: a long list costs the model its focus.
const HINTS: usize = 100;
const HINT_CHARS: usize = 50;

/// The hints given to the model: the dictionary's terms, then the projects' names, each once.
pub fn hints(dict: &[Entry], projects: &[String]) -> Vec<String> {
    // Owned: the model's options own their words, a hundred at most.
    let mut out: Vec<String> = Vec::new();
    for h in dict
        .iter()
        .map(|e| e.term.as_str())
        .chain(projects.iter().map(String::as_str))
    {
        if out.len() == HINTS {
            break;
        }
        let h = h.trim();
        if !h.is_empty()
            && h.chars().count() <= HINT_CHARS
            && !out.iter().any(|o| o.eq_ignore_ascii_case(h))
        {
            // Owned: the hint, kept by the options.
            out.push(h.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hesitations_go_and_the_users_words_are_written_their_way() {
        assert_eq!(
            without_hesitations("Euh, je voudrais hmm un test.", Some("fr")),
            "je voudrais un test."
        );
        assert_eq!(without_hesitations("um so um yes", Some("en")), "so yes");
        let dict = entries(&[
            "Kubernetes: kubernetis, cube a netis".into(),
            "a1pa".into(),
            String::new(),
        ]);
        assert_eq!(dict.len(), 2);
        assert_eq!(
            corrected("Lance cube a netis et Kubernetis, puis kuberntes.", &dict),
            "Lance Kubernetes et Kubernetes, puis Kubernetes."
        );
        // A short word near nothing stays; a part of a longer word is no variant.
        assert_eq!(corrected("les cubes", &dict), "les cubes");
        // Punctuation around a word stays; a near word of another first letter, or a letter off
        // five, is another word.
        assert_eq!(corrected("(kuberntes)", &dict), "(Kubernetes)");
        let dict = entries(&["Kubernetes".into(), "React".into(), "Rails".into()]);
        assert_eq!(corrected("reach the trails", &dict), "reach the trails");
        assert_eq!(
            hints(&dict, &["Migration".into(), "react".into(), String::new()]),
            vec!["Kubernetes", "React", "Rails", "Migration"]
        );
    }
}
