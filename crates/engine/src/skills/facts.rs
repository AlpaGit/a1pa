//! What a conversation's folders hold, as far as the skills' conditions go (`skills::state`):
//! Rust, web or interface work, code at all, an instruction file, each with the first file that
//! tells it, and the files' paths for the user's own skills' `paths`. A bounded walk, level by
//! level (a few levels, a few thousand entries; hidden folders, build output and what the
//! folder's `.gitignore` files leave out are not entered), done off the turns' way and kept per
//! folder in memory.

use std::collections::VecDeque;
use std::path::Path;

/// How deep a walk goes, and how many entries it looks at, at most.
const DEPTH: usize = 4;
const ENTRIES: usize = 5_000;

/// Folders a walk never enters: build output and dependencies, not the project's own work.
const SKIPPED: [&str; 7] = [
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "out",
    "obj",
];

/// Extensions of web or interface work.
const WEB: [&str; 10] = [
    "html", "css", "scss", "tsx", "jsx", "vue", "svelte", "astro", "less", "sass",
];

/// Extensions of code (any language a test suite would cover).
const CODE: [&str; 22] = [
    "rs", "ts", "tsx", "js", "jsx", "py", "go", "java", "kt", "swift", "c", "cc", "cpp", "h",
    "hpp", "cs", "rb", "php", "scala", "dart", "ex", "zig",
];

/// What a folder holds. Cloned only in tests; the engine shares it behind an `Arc`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The folder's own name, as the reasons name it.
    pub name: String,
    /// The first file seen that tells each kind of work, as a path from the folder.
    pub rust: Option<String>,
    pub web: Option<String>,
    pub code: Option<String>,
    /// An `AGENTS.md` or `CLAUDE.md` at the folder's root.
    pub instructions: Option<String>,
    /// The files seen, as paths from the folder with `/` between parts.
    pub files: Vec<String>,
    /// The walk saw every entry it could enter (its limit never cut it).
    pub whole: bool,
}

impl Facts {
    /// The first file seen that matches one of `globs` (`*` within a part, `**` across parts,
    /// `?` one character, `{a,b}` either, a leading `/` from the folder).
    pub fn first_match(&self, globs: &[String]) -> Option<&str> {
        // Allocated: each glob's spellings, a few, once per question.
        let mut spelled = Vec::new();
        for g in globs {
            let from = spelled.len();
            expand(g, &mut spelled, from + SPELLINGS);
        }
        self.files
            .iter()
            .find(|f| spelled.iter().any(|g| glob(g.as_bytes(), f.as_bytes())))
            .map(String::as_str)
    }

    /// These facts after `before`'s, for the same folder: a walk cut by its limit takes nothing
    /// away from what an earlier one saw (only a whole walk says a thing is gone), so the
    /// skills an agent gets change with the folder's content, never with where a walk stopped.
    pub fn after(mut self, before: &Facts) -> Facts {
        if self.whole {
            return self;
        }
        let keep = |now: &mut Option<String>, was: &Option<String>| {
            if now.is_none() {
                // Cloned: the new facts keep the file an earlier walk saw.
                now.clone_from(was);
            }
        };
        keep(&mut self.rust, &before.rust);
        keep(&mut self.web, &before.web);
        keep(&mut self.code, &before.code);
        keep(&mut self.instructions, &before.instructions);
        // Allocated: the paths already seen, to add those this walk did not reach, once per
        // walk cut short.
        let seen: std::collections::HashSet<&str> = self.files.iter().map(String::as_str).collect();
        let missing: Vec<String> = before
            .files
            .iter()
            .filter(|f| !seen.contains(f.as_str()))
            // Cloned: the new facts keep the paths an earlier walk saw.
            .cloned()
            .collect();
        self.files.extend(missing);
        self
    }
}

/// How many spellings one pattern opens to at most: a pattern with more is cut there.
const SPELLINGS: usize = 64;

/// `pattern`'s spellings, its braces opened (`*.{ts,tsx}` gives `*.ts` and `*.tsx`, braces
/// within braces too), into `out` until it holds `cap`.
fn expand(pattern: &str, out: &mut Vec<String>, cap: usize) {
    if out.len() >= cap {
        return;
    }
    let open = pattern.find('{');
    // The brace that closes the first one, at its depth.
    let close = open.and_then(|o| {
        let mut depth = 0usize;
        pattern[o..].char_indices().find_map(|(k, c)| {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(o + k)
        })
    });
    let (Some(open), Some(close)) = (open, close) else {
        if out.len() < cap {
            // Owned: the spelling outlives the pattern's borrow.
            out.push(pattern.to_string());
        }
        return;
    };
    let (head, tail) = (&pattern[..open], &pattern[close + 1..]);
    // The choices, split at the commas of this depth.
    let inner = &pattern[open + 1..close];
    let mut depth = 0usize;
    let mut from = 0;
    // Borrowed: the choices, a few.
    let mut choices = Vec::new();
    for (k, c) in inner.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                choices.push(&inner[from..k]);
                from = k + 1;
            }
            _ => {}
        }
    }
    choices.push(&inner[from..]);
    for choice in choices {
        // Allocated: one spelling, its rest opened in turn.
        expand(&format!("{head}{choice}{tail}"), out, cap);
    }
}

/// Whether `path` matches `pattern`: `**` any number of parts, `*` any run within a part, `?`
/// one character; a pattern with no `/` matches a file's name anywhere, one that starts with`/`
/// the whole path from the folder.
fn glob(pattern: &[u8], path: &[u8]) -> bool {
    if let Some(anchored) = pattern.strip_prefix(b"/") {
        return matches(anchored, path);
    }
    if !pattern.contains(&b'/') {
        let name = path.rsplit(|c| *c == b'/').next().unwrap_or(path);
        return matches(pattern, name);
    }
    matches(pattern, path)
}

fn matches(p: &[u8], s: &[u8]) -> bool {
    match (p.first(), s.first()) {
        (None, None) => true,
        (Some(b'*'), _) if p.get(1) == Some(&b'*') => {
            // `**/` matches no part too.
            let rest = p[2..].strip_prefix(b"/").unwrap_or(&p[2..]);
            // Whole parts only: from here, or just after a `/`.
            rest.is_empty()
                || (0..=s.len())
                    .filter(|&k| k == 0 || s[k - 1] == b'/')
                    .any(|k| matches(rest, &s[k..]))
        }
        (Some(b'*'), _) => {
            let rest = &p[1..];
            (0..=s.len())
                .take_while(|&k| k == 0 || s[k - 1] != b'/')
                .any(|k| matches(rest, &s[k..]))
        }
        (Some(b'?'), Some(c)) if *c != b'/' => matches(&p[1..], &s[1..]),
        (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => matches(&p[1..], &s[1..]),
        _ => false,
    }
}

/// A line of a `.gitignore`.
struct Rule {
    pattern: String,
    /// `!`: what it matches is not ignored after all.
    negate: bool,
    /// A trailing `/`: folders only.
    dir_only: bool,
    /// A `/` before its end: from the `.gitignore`'s folder (else a name at any level).
    anchored: bool,
}

/// The rules of the `.gitignore` in `dir`, if any: blank lines and comments skipped.
fn rules_in(dir: &Path) -> Vec<Rule> {
    let Ok(text) = std::fs::read_to_string(dir.join(".gitignore")) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let line = line.trim_end();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (negate, line) = match line.strip_prefix('!') {
                Some(rest) => (true, rest),
                None => (false, line.strip_prefix('\\').unwrap_or(line)),
            };
            let (dir_only, line) = match line.strip_suffix('/') {
                Some(rest) => (true, rest),
                None => (false, line),
            };
            let anchored = line.contains('/');
            let pattern = line.strip_prefix('/').unwrap_or(line);
            (!pattern.is_empty()).then(|| Rule {
                // Owned: the walk keeps the rules of the folders it goes through.
                pattern: pattern.to_string(),
                negate,
                dir_only,
                anchored,
            })
        })
        .collect()
}

/// Whether `rel` (a path from the walked folder, a folder if `dir`) is ignored by the
/// `.gitignore` files met so far, each at its folder (`base`, a path from the walked folder),
/// shallower first: the last rule that matches decides, as in git.
fn ignored(sets: &[(String, Vec<Rule>)], rel: &str, dir: bool) -> bool {
    let mut verdict = false;
    for (base, rules) in sets {
        let sub = if base.is_empty() {
            rel
        } else {
            match rel
                .strip_prefix(base.as_str())
                .and_then(|r| r.strip_prefix('/'))
            {
                Some(sub) => sub,
                None => continue,
            }
        };
        for r in rules {
            let hit = match r.anchored {
                true => matches(r.pattern.as_bytes(), sub.as_bytes()),
                false => glob(r.pattern.as_bytes(), sub.as_bytes()),
            };
            if (!r.dir_only || dir) && hit {
                verdict = !r.negate;
            }
        }
    }
    verdict
}

/// What `folder` holds: a walk of its first levels, level by level, so a deep corner never
/// takes the look the folder's own top levels should get.
pub fn scan(folder: &Path) -> Facts {
    let mut facts = Facts {
        // Owned: the facts outlive the walk.
        name: folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| folder.display().to_string()),
        instructions: ["AGENTS.md", "CLAUDE.md"]
            .iter()
            .find(|f| folder.join(f).is_file())
            .map(|f| (*f).to_string()),
        whole: true,
        ..Facts::default()
    };
    // Allocated: the folders left to walk (each with its path from `folder`), and the rules of
    // the `.gitignore` files met, a few at a time.
    let mut queue = VecDeque::from([(folder.to_path_buf(), String::new(), 0usize)]);
    let mut sets: Vec<(String, Vec<Rule>)> = Vec::new();
    let mut seen = 0usize;
    while let Some((dir, rel_dir, depth)) = queue.pop_front() {
        let rules = rules_in(&dir);
        if !rules.is_empty() {
            // Cloned: the rules keep the folder they are from.
            sets.push((rel_dir.clone(), rules));
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            seen += 1;
            if seen > ENTRIES {
                facts.whole = false;
                return facts;
            }
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            // Allocated: the entry's path from the folder, kept for a file, walked for a folder.
            let rel = if rel_dir.is_empty() {
                name.to_string()
            } else {
                format!("{rel_dir}/{name}")
            };
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            if ignored(&sets, &rel, is_dir) {
                continue;
            }
            if is_dir {
                // Deeper than the walk goes is never seen, walk after walk: still whole.
                if depth + 1 < DEPTH && !SKIPPED.contains(&name.as_ref()) {
                    queue.push_back((e.path(), rel, depth + 1));
                }
                continue;
            }
            let ext = Path::new(name.as_ref())
                .extension()
                .map(|x| x.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let first = |kind: &mut Option<String>, is: bool| {
                if is && kind.is_none() {
                    // Cloned: the reason names the first file of its kind.
                    *kind = Some(rel.clone());
                }
            };
            first(&mut facts.rust, ext == "rs" || name == "Cargo.toml");
            first(
                &mut facts.web,
                WEB.contains(&ext.as_str()) || name == "package.json",
            );
            first(&mut facts.code, CODE.contains(&ext.as_str()));
            facts.files.push(rel);
        }
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn globs(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn globs_match_as_the_agents_read_them() {
        let f = |p: &str, s: &str| {
            Facts {
                files: vec![s.to_string()],
                ..Facts::default()
            }
            .first_match(&globs(&[p]))
            .is_some()
        };
        assert!(f("**/*.rs", "src/main.rs"));
        assert!(f("**/*.rs", "main.rs"));
        assert!(f("*.rs", "src/deep/lib.rs"), "a name anywhere");
        assert!(f("src/*.rs", "src/lib.rs"));
        assert!(!f("src/*.rs", "src/a/lib.rs"));
        assert!(f("Cargo.toml", "crates/a/Cargo.toml"));
        assert!(!f("*.rs", "main.rsx"));
        assert!(f("**/*.{ts,tsx}", "web/app.tsx"), "either spelling");
        assert!(f("*.{ts,tsx}", "app.ts"));
        assert!(f("/src/*.rs", "src/lib.rs"), "from the folder");
        assert!(!f("/src/*.rs", "lib/src/lib.rs"));
        assert!(f("/Cargo.toml", "Cargo.toml"));
        assert!(
            !f("/Cargo.toml", "crates/a/Cargo.toml"),
            "anchored, one part"
        );
        assert!(!f("**/Cargo.toml", "NotCargo.toml"), "whole parts");
        assert!(!f("a/**/b", "a/xb"));
        assert!(f("docs/**", "docs/a/b.md"));
        assert!(f("*.{ts,{js,jsx}}", "a.jsx"), "braces within braces");
    }

    /// A walk sees a project's kind and its instruction file, never what lies in build output
    /// or in what its `.gitignore` files leave out, and names the first file of each kind.
    #[test]
    fn a_walk_tells_the_kind_of_work() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |p: &str, s: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        write("AGENTS.md", "rules");
        write("src/main.rs", "fn main() {}");
        write("node_modules/x/index.html", "");
        write(".gitignore", "# built\n/site/\ngen.py\n");
        write("site/index.html", "");
        write("tools/gen.py", "");
        write("web/.gitignore", "*.css\n!keep.css\n");
        write("web/a.css", "");
        write("web/keep.css", "");
        let facts = scan(root);
        assert_eq!(facts.rust.as_deref(), Some("src/main.rs"));
        assert_eq!(facts.instructions.as_deref(), Some("AGENTS.md"));
        assert!(facts.code.is_some());
        assert_eq!(
            facts.web.as_deref(),
            Some("web/keep.css"),
            "build output, dependencies and ignored files are not the project's"
        );
        assert!(!facts.files.iter().any(|f| f == "tools/gen.py"));
        assert!(facts.first_match(&globs(&["**/*.rs"])).is_some());
        assert!(facts.whole);
    }

    /// A walk cut by its limit keeps what an earlier walk saw; a whole one says what is gone.
    #[test]
    fn a_walk_cut_short_takes_nothing_away() {
        let before = Facts {
            rust: Some("Cargo.toml".into()),
            files: vec!["Cargo.toml".into()],
            whole: true,
            ..Facts::default()
        };
        let cut = Facts {
            code: Some("a.py".into()),
            files: vec!["a.py".into()],
            whole: false,
            ..Facts::default()
        }
        .after(&before);
        assert_eq!(cut.rust.as_deref(), Some("Cargo.toml"));
        assert_eq!(cut.code.as_deref(), Some("a.py"));
        assert_eq!(cut.files, ["a.py", "Cargo.toml"]);
        let whole = Facts {
            whole: true,
            ..Facts::default()
        }
        .after(&before);
        assert_eq!(whole.rust, None);
    }
}
