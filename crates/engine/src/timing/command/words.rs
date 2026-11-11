//! A command line taken apart as a shell would: its commands, their words without quotes and
//! redirections, a program's name as the lists have it. Text a command only writes (the body of a
//! here-document) is left out: nothing in it runs.

use std::borrow::Cow;

use super::lists::{SCRIPT_EXTS, has};

/// Where a redirection may send its output without writing a file.
const NOWHERE: &[&str] = &["/dev/null", "$null", "nul", "NUL", "&1", "&2"];

/// The line without the bodies of its here-documents (`<<EOF` to the line `EOF`, PowerShell's
/// `@'` to `'@`): the commands that write them stay, what they write goes.
fn without_bodies(line: &str) -> Cow<'_, str> {
    if !line.contains("<<") && !line.contains("@'") && !line.contains("@\"") {
        return Cow::Borrowed(line);
    }
    // Owned: the line rebuilt without its bodies, once per call read that has one.
    let mut out = String::with_capacity(line.len());
    // The line that ends the body under way, and whether a line starting with it does.
    let mut ending: Option<(String, bool)> = None;
    for l in line.split_inclusive('\n') {
        if let Some((end, starts)) = &ending {
            let t = l.trim();
            if t == end || (*starts && t.starts_with(end.as_str())) {
                ending = None;
            }
            continue;
        }
        out.push_str(l);
        let t = l.trim_end();
        if t.ends_with("@'") || t.ends_with("@\"") {
            // Owned: the end of a here-string, a couple of characters.
            ending = Some((format!("{}@", &t[t.len() - 1..]), true));
        } else if let Some(at) = l.find("<<").filter(|&at| !l[at + 2..].starts_with('<')) {
            let rest = l[at + 2..].trim_start_matches('-').trim_start();
            let word: String = rest
                .chars()
                .skip_while(|c| *c == '\'' || *c == '"')
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !word.is_empty() {
                ending = Some((word, false));
            }
        }
    }
    Cow::Owned(out)
}

/// The commands of a line, each as its words: split at `&&`, `||`, `;`, `|`, `&` and new lines
/// outside quotes (the `&` of a redirection, as in `2>&1`, splits nothing). Quotes group words
/// and go; a backslash is a character (a Windows path), but escapes a quote within double
/// quotes; parentheses and braces only separate words.
pub(super) fn commands(line: &str) -> Vec<Vec<String>> {
    let line = without_bodies(line);
    // Owned: words are rebuilt without their quotes (a line of a few hundred bytes, once per
    // call read).
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut prev = '\0';
    let mut chars = line.chars().peekable();
    let end_word = |word: &mut String, started: &mut bool, words: &mut Vec<String>| {
        if *started {
            words.push(std::mem::take(word));
            *started = false;
        }
    };
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if q == '"' && c == '\\' && matches!(chars.peek(), Some('"' | '\\')) {
                word.extend(chars.next());
            } else {
                word.push(c);
            }
            prev = c;
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                started = true;
            }
            '&' if matches!(prev, '>' | '<') || chars.peek() == Some(&'>') => {
                word.push(c);
                started = true;
            }
            ';' | '\n' | '|' | '&' => {
                end_word(&mut word, &mut started, &mut words);
                if !words.is_empty() {
                    out.push(std::mem::take(&mut words));
                }
            }
            '(' | ')' | '{' | '}' | '`' => end_word(&mut word, &mut started, &mut words),
            c if c.is_whitespace() => end_word(&mut word, &mut started, &mut words),
            c => {
                word.push(c);
                started = true;
            }
        }
        prev = c;
    }
    end_word(&mut word, &mut started, &mut words);
    if !words.is_empty() {
        out.push(words);
    }
    out
}

/// A command's words without its redirections (`> out.txt`, `2>&1`, `2>$null`), and whether it
/// sends its output to a file (it writes, whatever it reads).
pub(super) fn unredirected(words: &[String]) -> (Vec<&str>, bool) {
    // Borrowed words, the redirections left out.
    let mut out = Vec::with_capacity(words.len());
    let mut writes = false;
    // The output redirected by the word before, to the file this word names.
    let mut target: Option<bool> = None;
    for w in words {
        if let Some(output) = target.take() {
            writes |= output && !NOWHERE.contains(&w.as_str());
            continue;
        }
        let stream = w.trim_start_matches(|c: char| c.is_ascii_digit() || c == '*' || c == '&');
        if stream.starts_with('>') || stream.starts_with('<') {
            // Its output (no stream named, 1, or all of them), sent somewhere.
            let named = &w[..w.len() - stream.len()];
            let output = stream.starts_with('>') && matches!(named, "" | "1" | "*" | "&");
            let file = stream.trim_start_matches(['>', '<', '|']);
            match file {
                // An operator alone takes the next word as its file.
                "" => target = Some(output),
                f => writes |= output && !f.starts_with('&') && !NOWHERE.contains(&f),
            }
            continue;
        }
        out.push(w.as_str());
    }
    (out, writes)
}

/// A program's name as the lists have it: the file's name without its folder, in lower case,
/// without a program's or a script's extension; and whether it is a script (a path, or a
/// script's extension), whose name may say what it does (`run-tests.sh`).
pub(super) fn program(word: &str) -> (String, bool) {
    let file = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let mut script = file.len() < word.len();
    // Owned: lower-cased once per command, its extension cut in place.
    let mut name = file.to_ascii_lowercase();
    if let Some(dot) = name.rfind('.').filter(|&at| at > 0) {
        let ext = &name[dot + 1..];
        let of_script = has(SCRIPT_EXTS, ext);
        if of_script || ext == "exe" || ext == "com" {
            script |= of_script;
            name.truncate(dot);
        }
    }
    (name, script)
}
