//! What the models read of the work left unfinished, in English, written once: a short list after
//! the view (docs/MEMORY.md §7), and one tool, served by the local MCP server, that lists every
//! marker a page at a time.

use std::fmt::Write;
use std::sync::Arc;

use alpaa_core::ToolSpec;
use serde_json::{Value, json};

use super::{Marks, read};
use crate::Inner;

pub const TOOL: &str = "list_unfinished";

/// The markers the list after the view names at most; the others are counted.
const SHOWN: usize = 10;
/// The characters of one marker's words that list gives at most.
const WIDE: usize = 160;
/// The bytes of one page of the tool's answer at most.
const PAGE: usize = 12_000;

/// The tool, the same bytes in every prefix (docs/MEMORY.md §6).
pub fn spec() -> ToolSpec {
    ToolSpec {
        name: TOOL.into(),
        description: "Every open TEMP marker in this chat's folders: a comment starting with TEMP: where work was left unfinished on purpose because it waits for something else. Each with its place (file:line), what is left, and what it waits for. Long lists come a page at a time.".into(),
        schema: json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "from": { "type": "integer", "minimum": 0, "description": "The first marker of the page, as the last page said; 0 at first." }
            }
        }),
    }
}

/// One marker as a model reads it: `[folder/]file:line: what is left (waits for: ...)`, each
/// within `wide` characters when given.
fn line_of(out: &mut String, m: &Marks, k: usize, named: bool, wide: Option<usize>) {
    let mark = &m.marks[k];
    out.push_str("- ");
    if named {
        let name = m
            .folder
            .file_name()
            .map_or_else(|| m.folder.to_string_lossy(), |n| n.to_string_lossy());
        let _ = write!(out, "{name}/");
    }
    let _ = write!(out, "{}:{}: ", mark.file, mark.line);
    cut(out, &mark.text, wide);
    if let Some(waits) = &mark.waits {
        out.push_str(" (waits for: ");
        cut(out, waits, wide);
        out.push(')');
    }
    out.push('\n');
}

/// `text` after `out`, within `wide` characters when given, a "…" where it is cut.
fn cut(out: &mut String, text: &str, wide: Option<usize>) {
    match wide {
        Some(w) if text.chars().count() > w => {
            out.extend(text.chars().take(w));
            out.push('…');
        }
        _ => out.push_str(text),
    }
}

/// The list a turn reads after the view: how many, then `SHOWN` at most; `named`: the
/// conversation has several folders, each marker names its own; `tool`: its agent has `TOOL`.
/// None while there is none.
pub(super) fn block(all: &[Arc<Marks>], named: bool, tool: bool) -> Option<String> {
    let count: usize = all.iter().map(|m| m.count()).sum();
    if count == 0 {
        return None;
    }
    // Allocated: the block, a few hundred bytes, once per turn that has markers.
    let mut out = String::new();
    let _ = write!(
        out,
        "\nOpen TEMP markers in this chat's folders, left where work waits for something else ({count}"
    );
    if tool && count > SHOWN {
        let _ = write!(out, "; {TOOL} lists them all");
    }
    out.push_str("):\n");
    let mut shown = 0;
    'all: for m in all {
        for k in 0..m.marks.len() {
            if shown == SHOWN {
                break 'all;
            }
            line_of(&mut out, m, k, named, Some(WIDE));
            shown += 1;
        }
    }
    if count > shown {
        let _ = writeln!(out, "- and {} more", count - shown);
    }
    Some(out)
}

impl Inner {
    /// `TOOL` called by conversation `id`'s agent: on its first page, its folders looked at now
    /// (the agent asks while it works: a list a moment old may miss what it just wrote); then a
    /// page of markers from `from`, the next pages from the list that first page found.
    pub(crate) async fn unfinished_tool(self: &Arc<Self>, id: &str, input: &Value) -> String {
        let folders = self.folders_of(id);
        if folders.is_empty() {
            return "This chat has no folder: there is nothing to look in.".into();
        }
        let from = input.get("from").and_then(Value::as_u64).unwrap_or(0) as usize;
        if from == 0 {
            for f in &folders {
                // A look of its own, numbered: kept for the next turn and told to the front
                // ends unless a newer look's markers are.
                if let Some(n) = self.unfinished.begin(f, None, true) {
                    let found = super::look(f).await;
                    self.keep_unfinished(f, n, found);
                }
            }
        }
        page(&self.unfinished.of(&folders), folders.len() > 1, from)
    }
}

/// A page of `all`'s markers from `from`, within `PAGE` bytes, then where the next one starts.
fn page(all: &[Arc<Marks>], named: bool, from: usize) -> String {
    let count: usize = all.iter().map(|m| m.count()).sum();
    if count == 0 {
        return format!(
            "No open {} marker in this chat's folders.",
            read::MARKER.trim_end_matches(':')
        );
    }
    // Allocated: the answer, a page at most.
    let mut out = String::new();
    let mut k = 0usize;
    let mut next = None;
    'all: for m in all {
        for i in 0..m.marks.len() {
            if k >= from {
                if out.len() > PAGE {
                    next = Some(k);
                    break 'all;
                }
                line_of(&mut out, m, i, named, None);
            }
            k += 1;
        }
    }
    let past: usize = all.iter().map(|m| m.more as usize).sum();
    match next {
        Some(n) => {
            let _ = write!(
                out,
                "[markers {from} to {} of {count}; go on with from {n}]",
                n - 1
            );
        }
        None if past > 0 => {
            let _ = write!(out, "[and {past} more past what a1pa keeps]");
        }
        None if from >= k => {
            let _ = write!(out, "[no marker from {from}: there are {count}]");
        }
        None => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unfinished::Mark;

    fn marks(folder: &str, n: usize) -> Arc<Marks> {
        Arc::new(Marks {
            folder: folder.into(),
            marks: (0..n)
                .map(|i| Mark {
                    file: format!("src/f{i}.rs"),
                    line: i as u32 + 1,
                    text: "x".repeat(if i == 0 { 300 } else { 5 }),
                    waits: (i == 1).then(|| "the parser".into()),
                })
                .collect(),
            more: 0,
        })
    }

    /// The list after the view says how many, names ten at most, each one's words cut, what it
    /// waits for, and the tool when there are more; nothing without a marker.
    #[test]
    fn the_list_after_the_view_stays_short() {
        assert_eq!(block(&[marks("/w/app", 0)], false, true), None);
        let b = block(&[marks("/w/app", 12)], false, true).expect("a block");
        assert!(b.contains("(12; list_unfinished lists them all):"), "{b}");
        assert_eq!(b.matches("\n- src/").count(), 10);
        assert!(b.contains("src/f1.rs:2: xxxxx (waits for: the parser)"));
        assert!(b.contains(&format!("{}…", "x".repeat(WIDE))));
        assert!(b.ends_with("- and 2 more\n"));
        let two = block(&[marks("/w/app", 1), marks("/w/api", 1)], true, false).expect("two");
        assert!(two.contains("- app/src/f0.rs:1:") && two.contains("- api/src/f0.rs:1:"));
        assert!(!two.contains(TOOL), "no tool, none named");
    }

    /// The tool's pages follow one another to the last marker.
    #[test]
    fn the_tools_pages_go_to_the_end() {
        let all = [marks("/w/app", crate::unfinished::MOST)];
        let (mut from, mut pages) = (0, 0);
        let last = loop {
            let p = page(&all, false, from);
            pages += 1;
            let Some(at) = p.rfind("go on with from ") else {
                break p;
            };
            let n: usize = p[at + 16..]
                .trim_end_matches(']')
                .parse()
                .expect("a number");
            assert!(n > from && p.len() < PAGE + 200, "a page within its bound");
            from = n;
        };
        assert!(pages > 1);
        assert!(last.contains("src/f499.rs:500:"));
    }
}
