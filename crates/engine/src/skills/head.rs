//! A skill file's header, as the agents read the `SKILL.md` format: the YAML between two `---`
//! lines, read for the few fields a1pa uses (`name`, `description`, `always`, `paths`). Written
//! by hand in many editors, so it reads what they write: a byte order mark, Windows line
//! endings, quoted values, folded (`>`) and literal (`|`) blocks, a value carried on indented
//! lines, `paths` inline, as a list or as one value.

/// The fields of a header. A plain record of what was read.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Head {
    pub name: Option<String>,
    pub description: String,
    pub always: bool,
    pub paths: Vec<String>,
}

/// The header of `text`; None: the file has none.
pub(super) fn read(text: &str) -> Option<Head> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().map(|l| l.trim_end_matches('\r'));
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    // Borrowed: the header's lines, read twice (a block looks ahead).
    let mut closed = false;
    let head: Vec<&str> = lines
        .by_ref()
        .take_while(|l| {
            closed = l.trim_end() == "---";
            !closed
        })
        .collect();
    if !closed {
        return None;
    }
    let mut out = Head::default();
    let mut k = 0;
    while k < head.len() {
        let line = head[k];
        k += 1;
        if line.starts_with([' ', '\t']) || line.trim_start().starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        // The lines that carry this key's value on: indented ones, a list's items, and blank
        // ones between.
        let start = k;
        while k < head.len() && (head[k].starts_with([' ', '\t', '-']) || head[k].trim().is_empty())
        {
            k += 1;
        }
        let more = &head[start..k];
        match key.trim() {
            "name" => out.name = Some(scalar(value, more)).filter(|n| !n.is_empty()),
            "description" => out.description = scalar(value, more),
            "always" => out.always = unquote(value).eq_ignore_ascii_case("true"),
            "paths" => out.paths = paths(value, more),
            _ => {}
        }
    }
    Some(out)
}

/// A value: `value` itself, or a block (`>` folds its lines into one, `|` keeps them), or a
/// plain value carried on indented lines (folded, as YAML reads it).
fn scalar(value: &str, more: &[&str]) -> String {
    let lines = more.iter().map(|l| l.trim());
    let joined = |sep: &str, lines: &mut dyn Iterator<Item = &str>| {
        // Allocated: the value, once per header read.
        let mut out = String::new();
        for l in lines {
            if !out.is_empty() {
                out.push_str(sep);
            }
            out.push_str(l);
        }
        out
    };
    match value.chars().next() {
        Some('>') => joined(" ", &mut lines.filter(|l| !l.is_empty())),
        // Trimmed into its own: a block's last line break is not the value's.
        Some('|') => joined("\n", &mut lines.into_iter()).trim().to_string(),
        _ => {
            let first = unquote(value);
            let mut rest = lines.filter(|l| !l.is_empty()).peekable();
            if rest.peek().is_none() {
                // Owned: the value outlives the header's text.
                return first.to_string();
            }
            let tail = joined(" ", &mut rest);
            // Allocated: a value carried on, once per header read.
            unquote(&format!("{value} {tail}")).to_string()
        }
    }
}

/// `paths`: inline (`[a, b]`), one value, or a list on the lines after it.
fn paths(value: &str, more: &[&str]) -> Vec<String> {
    // Borrowed: the items as written, a few, once per header read.
    let items: Vec<&str> = if value.is_empty() {
        more.iter()
            .filter_map(|l| l.trim_start().strip_prefix('-'))
            .map(str::trim)
            .collect()
    } else {
        items_of(value.trim_start_matches('[').trim_end_matches(']')).collect()
    };
    items
        .into_iter()
        .map(unquote)
        .filter(|p| !p.is_empty())
        // Owned: the skill keeps its globs, a few.
        .map(str::to_string)
        .collect()
}

/// The items of an inline list, split at the commas outside quotes and braces (`"*.{ts,tsx}"`
/// is one item).
fn items_of(list: &str) -> impl Iterator<Item = &str> {
    let (mut depth, mut quote, mut from) = (0usize, None, 0usize);
    // Allocated: where each item ends, a few, once per header read.
    let mut ends = Vec::new();
    for (k, c) in list.char_indices() {
        match (c, quote) {
            ('"' | '\'', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            ('{', None) => depth += 1,
            ('}', None) => depth = depth.saturating_sub(1),
            (',', None) if depth == 0 => {
                ends.push((from, k));
                from = k + 1;
            }
            _ => {}
        }
    }
    ends.push((from, list.len()));
    ends.into_iter().map(move |(a, b)| list[a..b].trim())
}

fn unquote(s: &str) -> &str {
    let s = s.trim();
    for q in ['"', '\''] {
        if let Some(inner) = s.strip_prefix(q).and_then(|r| r.strip_suffix(q)) {
            return inner;
        }
    }
    s
}

/// `text` without its header's `paths`, for a skill the user wants whatever the files (an
/// agent that reads `paths` would hold it back where they do not match). Borrowed when it has
/// none.
pub(super) fn without_paths(text: &str) -> std::borrow::Cow<'_, str> {
    let Some(at) = text.find("\npaths:") else {
        return std::borrow::Cow::Borrowed(text);
    };
    let end_of_head = text.find("\n---").unwrap_or(text.len());
    if at > end_of_head {
        return std::borrow::Cow::Borrowed(text);
    }
    let after = &text[at + 1..];
    // The key's line, then the indented lines of its list.
    let mut cut = after.find('\n').map_or(after.len(), |e| e + 1);
    while let Some(line) = after[cut..].split_inclusive('\n').next() {
        // As the header reads them: indented lines, a list's items, and blank ones between.
        let more = line.starts_with([' ', '\t', '-']) || line.trim().is_empty();
        if more && !line.starts_with("---") {
            cut += line.len();
        } else {
            break;
        }
    }
    // Allocated: the file as the agent gets it, once per set written.
    std::borrow::Cow::Owned(format!("{}{}", &text[..at + 1], &after[cut..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What editors write reads as what it says.
    #[test]
    fn a_header_reads_as_editors_write_it() {
        let h = read(
            "\u{feff}---\r\nname: 'deploy'\r\ndescription: >\r\n  Ship it\r\n  carefully.\r\nalways: \"True\"\r\n---\r\nBody\r\n",
        )
        .unwrap();
        assert_eq!(h.name.as_deref(), Some("deploy"));
        assert_eq!(h.description, "Ship it carefully.");
        assert!(h.always);
        let h = read("---\ndescription: |\n  One.\n  Two.\npaths: \"**/*.py\"\n---\n").unwrap();
        assert_eq!(h.name, None, "the folder names it");
        assert_eq!(h.description, "One.\nTwo.");
        assert_eq!(h.paths, ["**/*.py"]);
        let h = read("---\nname: a\ndescription: Use when\n  the task asks.\n---\n").unwrap();
        assert_eq!(h.description, "Use when the task asks.");
        assert_eq!(read("no header"), None);
    }

    /// A header's `paths`, inline or as a list.
    #[test]
    fn a_header_tells_its_paths() {
        let a = read("---\nname: a\npaths: [\"**/*.rs\", src/*.toml]\n---\n").unwrap();
        assert_eq!(a.paths, ["**/*.rs", "src/*.toml"]);
        let b = read("---\nname: b\npaths:\n  - \"**/*.py\"\n  - docs/**\n---\n").unwrap();
        assert_eq!(b.paths, ["**/*.py", "docs/**"]);
    }

    /// A skill wanted whatever the files goes without its `paths`, the rest as it was.
    #[test]
    fn paths_come_out_of_the_header() {
        let text =
            "---\nname: b\npaths:\n  - \"**/*.py\"\ndescription: d\n---\npaths: in the body\n";
        assert_eq!(
            without_paths(text),
            "---\nname: b\ndescription: d\n---\npaths: in the body\n"
        );
        let inline = "---\nname: b\npaths: [a]\n---\n";
        assert_eq!(without_paths(inline), "---\nname: b\n---\n");
        let none = "---\nname: b\n---\npaths: x\n";
        assert_eq!(without_paths(none), none);
    }
}
