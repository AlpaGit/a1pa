//! What a command's run counts as: building and testing (a compiler or a build tool, a test
//! runner, a linter or a formatter, a package manager's script that builds, tests, checks or
//! formats), reading (listing, searching, showing files, a version control's reading commands),
//! or another command. Read from the command line alone, by its programs and their words: the
//! lists say them (`lists`), the one place to add a program or a word.
//!
//! A line runs several commands (`&&`, `;`, `|`, a new line): one that builds makes the line a
//! build, else one that does something else makes it another command, else one that reads makes
//! it reading. A shell, `env`, `npx` or `uv run` that runs a command is looked through. A
//! program that reads but sends its output to a file writes; a program the lists do not know
//! builds when its first word says so (`next build`, `ng test`).

mod lists;
mod words;

use lists::*;
use words::{commands, program, unredirected};

use super::Part;

/// How deep the lines a command runs are looked into (`bash -c "npx …"`).
const DEPTH: u8 = 4;

/// What a command, one of a line's, says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Says {
    Build,
    Read,
    Other,
    Nothing,
}

/// What the run of command `line` counts as: `Build`, `Read` or `Other`.
pub fn part(line: &str) -> Part {
    match says_line(line, DEPTH) {
        Says::Build => Part::Build,
        Says::Read => Part::Read,
        Says::Other | Says::Nothing => Part::Other,
    }
}

/// What a whole line says: its commands together.
fn says_line(line: &str, depth: u8) -> Says {
    let mut all = Says::Nothing;
    for words in commands(line) {
        all = join(all, says(&words, depth));
        if all == Says::Build {
            break;
        }
    }
    all
}

/// Two commands of a line together: a build wins, then anything else that does something, then
/// reading.
fn join(a: Says, b: Says) -> Says {
    use Says::*;
    match (a, b) {
        (Build, _) | (_, Build) => Build,
        (Other, _) | (_, Other) => Other,
        (Read, _) | (_, Read) => Read,
        (Nothing, Nothing) => Nothing,
    }
}

/// Whether a name says it builds, tests, checks or formats: one of its words is (`test:unit`,
/// `build-storybook`, `typeCheck`, `run_tests`).
fn says_build(name: &str) -> bool {
    // A name of a few characters: its words, split at their marks and their capitals.
    let mut spaced = String::with_capacity(name.len() + 4);
    let mut prev_lower = false;
    for c in name.chars() {
        if c.is_ascii_uppercase() && prev_lower {
            spaced.push(' ');
        }
        prev_lower = c.is_ascii_lowercase();
        spaced.push(c.to_ascii_lowercase());
    }
    spaced
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| has(WORDS, w))
}

/// The words of a command that are not options.
fn positional<'a, 'b>(words: &'b [&'a str]) -> impl Iterator<Item = &'a str> + 'b {
    words.iter().copied().filter(|w| !w.starts_with('-'))
}

/// A program's first word that is not an option: what it is asked to do (`git -C dir status`,
/// `cargo +nightly test`), lower-cased (a few characters).
fn subcommand(rest: &[&str]) -> Option<String> {
    // Global options that take a value, before the subcommand.
    const VALUED: &[&str] = &[
        "-C",
        "-c",
        "--git-dir",
        "--work-tree",
        "--manifest-path",
        "--config",
        "-R",
    ];
    let mut k = 0;
    while let Some(w) = rest.get(k) {
        if VALUED.contains(w) {
            k += 2;
        } else if w.starts_with('-') || w.starts_with('+') {
            k += 1;
        } else {
            return Some(w.to_ascii_lowercase());
        }
    }
    None
}

/// What a command says (`words`: the program first).
fn says(words: &[String], depth: u8) -> Says {
    let (words, writes) = unredirected(words);
    // Variables set before the program say nothing (`RUST_LOG=1 cargo test`); PowerShell's
    // `$r = cargo build` runs what follows its `=`, and `$env:X = 1` sets a value.
    let mut at = 0;
    let mut assigned = false;
    while let Some(w) = words.get(at) {
        if w.starts_with('$') && words.get(at + 1) == Some(&"=") {
            at += 2;
            assigned = true;
        } else if w.split_once('=').is_some_and(|(k, _)| {
            let k = k.strip_prefix('$').unwrap_or(k);
            !k.is_empty()
                && k.chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == ':')
        }) {
            at += 1;
        } else {
            break;
        }
    }
    let Some(&first) = words.get(at) else {
        return Says::Nothing;
    };
    // A value set (a number, a variable, a word of its own): no program runs.
    if assigned
        && (first.parse::<f64>().is_ok()
            || first.starts_with('$')
            || matches!(first, "true" | "false"))
    {
        return Says::Nothing;
    }
    let rest = &words[at + 1..];
    let (name, script) = program(first);
    let name = name.as_str();
    // A script's name is only its own (`./test.sh` is no shell's `test`).
    if !script && has(OPENERS, name) {
        return says(&own(rest), depth);
    }
    if !script && has(NEUTRAL, name) {
        return Says::Nothing;
    }
    if has(BUILDERS, name) {
        return Says::Build;
    }
    if let Some((_, build, read)) = SUBCOMMANDS.iter().find(|(p, _, _)| *p == name) {
        return match subcommand(rest).as_deref() {
            // A task of `deno task`: by its name, as a runner's.
            Some("task") => runner(rest, depth),
            Some(s) if has(build, s) => Says::Build,
            Some(s) if name == "git" && has(GIT_LISTS, s) => git_lists(s, rest),
            Some(s) if has(read, s) => Says::Read,
            // `git` alone, `go` alone: their help.
            None if !read.is_empty() && build.is_empty() => Says::Read,
            _ => Says::Other,
        };
    }
    if has(READERS, name) {
        let in_place = has(READ_UNLESS_IN_PLACE, name)
            && rest
                .iter()
                .any(|w| w.starts_with("-i") || *w == "--in-place");
        // Its output sent to a file: it writes (`cat > f`, `jq . > out.json`).
        return if in_place || writes {
            Says::Other
        } else {
            Says::Read
        };
    }
    if has(OTHERS, name) {
        return Says::Other;
    }
    if depth == 0 {
        return Says::Other;
    }
    if has(WRAPPERS, name) {
        // Its options, and the one value `timeout` and `nice -n` take, then the command.
        let mut k = 0;
        while k < rest.len() && (rest[k].starts_with('-') || rest[k].contains('=')) {
            if matches!(rest[k], "-n" | "-u" | "-p" | "-s" | "-I" | "-d" | "-k") {
                k += 1;
            }
            k += 1;
        }
        if matches!(name, "timeout") && k < rest.len() {
            k += 1;
        }
        if k >= rest.len() {
            // `env` alone lists the variables.
            return if name == "env" {
                Says::Read
            } else {
                Says::Nothing
            };
        }
        return says(&own(&rest[k..]), depth - 1);
    }
    if has(SHELLS, name) {
        return shell(rest, depth);
    }
    if name == "powershell" || name == "pwsh" {
        return powershell(rest, depth);
    }
    if name == "cmd" {
        return match rest
            .iter()
            .position(|w| w.eq_ignore_ascii_case("/c") || w.eq_ignore_ascii_case("/k"))
        {
            // Owned: the line cmd runs, its words joined again (once per command looked through).
            Some(k) => says_line(&rest[k + 1..].join(" "), depth - 1),
            None => Says::Other,
        };
    }
    if has(INTERPRETERS, name) {
        return interpreter(name, rest, depth);
    }
    if has(RUNNERS, name) {
        return runner(rest, depth);
    }
    if name == "gh" {
        // `gh pr view`, `gh run list`: what it does is its second word.
        let reads = positional(rest)
            .take(2)
            .any(|w| matches!(w, "view" | "list" | "diff" | "status" | "checks"));
        return if reads { Says::Read } else { Says::Other };
    }
    // Another program: a script whose name or first word says it builds (`./run-tests.sh`,
    // `manage.py test`); a program whose first word is one of building (`next build`, `ng test`,
    // `artisan test`); else another command.
    let asked = positional(rest).next();
    if script && (says_build(name) || asked.is_some_and(says_build)) {
        return Says::Build;
    }
    if asked.is_some_and(|w| has(ASKS_BUILD, w)) {
        return Says::Build;
    }
    Says::Other
}

/// What `git branch`, `tag`, `remote` or `config` does: reads when it lists (no name given, or
/// a listing option), else changes something (`git branch -D x`, `git config user.name y`).
fn git_lists(sub: &str, rest: &[&str]) -> Says {
    let after = rest
        .iter()
        .position(|w| w.eq_ignore_ascii_case(sub))
        .map_or(&[][..], |at| &rest[at + 1..]);
    let named = positional(after).next();
    let reads = match sub {
        "config" => after.iter().any(|w| {
            matches!(
                *w,
                "--get" | "--get-all" | "--get-regexp" | "--list" | "-l" | "--show-origin"
            )
        }),
        "remote" => named.is_none_or(|w| matches!(w, "show" | "get-url")),
        _ => {
            named.is_none()
                && !after.iter().any(|w| {
                    matches!(
                        *w,
                        "-d" | "-D" | "-m" | "-M" | "-c" | "-C" | "--delete" | "--move" | "--copy"
                    )
                })
        }
    };
    if reads { Says::Read } else { Says::Other }
}

/// Borrowed words made a command again (owned: a handful of words, once per command looked
/// through).
fn own(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_string()).collect()
}

/// A shell: the line after `-c` (`bash -lc "…"`), else its script.
fn shell(rest: &[&str], depth: u8) -> Says {
    for (k, w) in rest.iter().enumerate() {
        if w.starts_with('-') && !w.starts_with("--") && w.contains('c') {
            return match rest.get(k + 1) {
                Some(line) => says_line(line, depth - 1),
                None => Says::Other,
            };
        }
        if !w.starts_with('-') {
            return says(&own(&rest[k..]), depth - 1);
        }
    }
    Says::Other
}

/// PowerShell: the command after `-Command`, the script after `-File`, else what follows its
/// options.
fn powershell(rest: &[&str], depth: u8) -> Says {
    // Its options that take a value.
    const VALUED: &[&str] = &[
        "-executionpolicy",
        "-ep",
        "-ex",
        "-windowstyle",
        "-w",
        "-outputformat",
        "-o",
        "-inputformat",
        "-if",
        "-version",
        "-v",
        "-workingdirectory",
        "-wd",
        "-configurationname",
        "-settingsfile",
        "-psconsolefile",
    ];
    let is = |w: &str, names: &[&str]| names.iter().any(|n| w.eq_ignore_ascii_case(n));
    let mut k = 0;
    while let Some(&w) = rest.get(k) {
        if is(w, &["-command", "-c", "-commandwithargs", "-cwa"]) {
            // Owned: the line it runs, its words joined again (once per command looked through).
            return says_line(&rest[k + 1..].join(" "), depth - 1);
        }
        if is(w, &["-file", "-f"]) {
            return says(&own(&rest[k + 1..]), depth - 1);
        }
        if is(w, &["-encodedcommand", "-e", "-ec"]) {
            return Says::Other;
        }
        if is(w, VALUED) {
            k += 2;
        } else if w.starts_with('-') {
            k += 1;
        } else {
            // Owned, as above.
            return says_line(&rest[k..].join(" "), depth - 1);
        }
    }
    Says::Other
}

/// An interpreter: the module after `-m` (`python -m pytest`), `node --test`, else its script.
fn interpreter(name: &str, rest: &[&str], depth: u8) -> Says {
    if name == "node" && rest.contains(&"--test") {
        return Says::Build;
    }
    let mut k = 0;
    while k < rest.len() {
        let w = rest[k];
        if w == "-m" {
            return match rest.get(k + 1) {
                Some(module) => {
                    // `pip install`, `http.server`: a module that builds is a builder.
                    let module = module.rsplit('.').next().unwrap_or(module);
                    if has(BUILDERS, module) || says_build(module) {
                        Says::Build
                    } else {
                        Says::Other
                    }
                }
                None => Says::Other,
            };
        }
        if w == "-c" || w == "-e" {
            return Says::Other;
        }
        if !w.starts_with('-') {
            return says(&own(&rest[k..]), depth - 1);
        }
        k += 1;
    }
    Says::Other
}

/// A package manager or a task runner: what it runs (`npm run test:unit`, `uv run pytest`,
/// `just lint`, `pnpm --filter web test`), its own commands (`npm install`) being another
/// command.
fn runner(rest: &[&str], depth: u8) -> Says {
    let Some(first) = positional(rest).next() else {
        // `yarn` alone installs.
        return Says::Other;
    };
    // Lower-cased once: a few characters, compared with several words.
    let first = first.to_ascii_lowercase();
    // What follows its first word.
    let after = || {
        let at = rest
            .iter()
            .position(|w| w.eq_ignore_ascii_case(&first))
            .map_or(rest.len(), |at| at + 1);
        &rest[at..]
    };
    match first.as_str() {
        // A command run through it: looked through.
        "exec" | "x" | "dlx" => match after() {
            [] => Says::Other,
            cmd => says(&own(cmd), depth.saturating_sub(1)),
        },
        // A script or a task by name; with `uv run` and its kin, a command.
        "run" | "run-script" | "task" => {
            let after = after();
            if positional(after).take(3).any(says_build) {
                return Says::Build;
            }
            let start = after.iter().position(|w| !w.starts_with('-'));
            match start.map(|k| says(&own(&after[k..]), depth.saturating_sub(1))) {
                Some(Says::Read) => Says::Read,
                Some(Says::Build) => Says::Build,
                _ => Says::Other,
            }
        }
        s if has(NOT_SCRIPTS, s) => Says::Other,
        _ if positional(rest).take(3).any(says_build) => Says::Build,
        _ => Says::Other,
    }
}
