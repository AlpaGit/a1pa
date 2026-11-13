//! The user's own keys (`alpaa_engine::keys`, `keys.toml` beside the settings), applied over
//! a1pa's own: read off the window's thread at the start, again each time a window comes back to
//! the front (as after the file was edited in another program) and each time the palette opens;
//! a file that did not change is not applied again. A line names an action and all its keys:
//! they replace a1pa's for that action, each bound where a1pa binds that key for it, or where it
//! binds the action (a key without Ctrl, Alt or Cmd only where a1pa's keys for it have none
//! either, else never in a text field: it never takes typing from a field a1pa left it out of).
//! A line that cannot apply (an
//! action unknown, keys that do not read) is left out alone; the others apply, and the window
//! says once, calmly, which lines were left out and why, with the file one click away. The
//! hints, tooltips, menus and the palette show the user's keys in place of a1pa's
//! (`alpaa_ui::set_renamed`). The palette's "Edit the keys" writes the file the first time,
//! every action listed with its keys and what it does, commented out, then opens it as a text.

mod open;
mod said;
pub mod write;

use said::left_out_line;

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use alpaa_engine::keys::{self, Misread, Rule};
use alpaa_ui::hints::spelled;
use gpui::{
    Action, App, DummyKeyboardMapper, Global, KeyBinding, KeyBindingContextPredicate, NoAction,
};

use crate::strings as s;

/// Why a line of the file is left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// Read, but not an action and its keys.
    Shape,
    /// A key that is not one, as written.
    Key(String),
    /// An action a1pa does not know, as written.
    Action(String),
}

/// Where the file is, what was last applied, and what the window was last told.
pub(crate) struct UserKeys {
    file: PathBuf,
    /// A hash of the file last applied; None before the first reading.
    applied: Option<u64>,
    /// The readings asked, counted: an answer older than the last one asked is dropped (two
    /// windows coming to the front one after the other).
    asked: u64,
    /// The lines of the file left out when it last changed, and why; whether the file is not
    /// text at all.
    left_out: Vec<(usize, Why)>,
    unread: bool,
    /// How many changes of the file applied (a line under the Shortcuts section's row follows
    /// it).
    told: u64,
    /// How many times what is left out changed (the lines and why, or the file not text): the
    /// window follows this count, says the lines left out once each time, never again for a
    /// change that leaves the same out (each change the section makes), and drops what it said
    /// once a change leaves none out.
    said: u64,
    /// The actions the file names, as it last applied (the Shortcuts section's "Back to
    /// default").
    named: Vec<String>,
}

impl Global for UserKeys {}

/// Starts following the file in the settings' folder `config_dir`.
pub fn follow(config_dir: &Path, cx: &mut App) {
    cx.set_global(UserKeys {
        // Owned: the file's path, kept for the app's run.
        file: config_dir.join(keys::FILE),
        applied: None,
        asked: 0,
        left_out: Vec::new(),
        unread: false,
        told: 0,
        said: 0,
        named: Vec::new(),
    });
    look(cx);
}

/// How many changes of the file applied, and whether the last one found it not text at all: a
/// line that said it was not goes once a later change reads.
pub fn reading(cx: &App) -> Option<(u64, bool)> {
    cx.try_global::<UserKeys>().map(|k| (k.told, k.unread))
}

/// How many times what is left out of the file changed, and the calm line that says what is left
/// out now (None when nothing): the window says it when the count moves.
pub fn left_out(cx: &App) -> Option<(u64, Option<String>)> {
    cx.try_global::<UserKeys>()
        .map(|k| (k.said, left_out_line(&k.left_out, k.unread)))
}

impl UserKeys {
    /// The file of hash `hash` applied: what it left out (`left`), whether it is not text at
    /// all, and the actions it names (None: as before, a file that is not text).
    fn applied(
        &mut self,
        hash: u64,
        left: Vec<(usize, Why)>,
        unread: bool,
        named: Option<Vec<String>>,
    ) {
        self.applied = Some(hash);
        self.told += 1;
        if left != self.left_out || unread != self.unread {
            self.said += 1;
        }
        self.left_out = left;
        self.unread = unread;
        if let Some(named) = named {
            self.named = named;
        }
    }
}

/// Reads the file off the window's thread and applies it, if it changed since it was applied.
pub fn look(cx: &mut App) {
    if cx.try_global::<UserKeys>().is_none() {
        return;
    }
    let state = cx.global_mut::<UserKeys>();
    state.asked += 1;
    // Owned: the path, for the reading thread.
    let (file, ticket) = (state.file.clone(), state.asked);
    cx.spawn(async move |cx| {
        let read = cx
            .background_executor()
            .spawn(async move {
                // Owned: the file's bytes, read each time (a few Ko at most). A file gone: a1pa's
                // own keys alone; one that cannot be read now (held by an editor): the keys stay
                // as they are, and it is read again next time.
                let bytes = match std::fs::read(&file) {
                    Ok(bytes) => bytes,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                    Err(e) => {
                        tracing::warn!("keys.toml was not read: {e}");
                        return None;
                    }
                };
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                bytes.hash(&mut hash);
                // Not text: said once, the keys staying as they are.
                let read = std::str::from_utf8(&bytes).ok().map(keys::read);
                Some((hash.finish(), read))
            })
            .await;
        let Some((hash, read)) = read else {
            return;
        };
        let _ = cx.update(|cx| {
            let Some(state) = cx.try_global::<UserKeys>() else {
                return;
            };
            // A newer reading follows, or this file is what applies already.
            if state.asked != ticket || state.applied == Some(hash) {
                return;
            }
            let first = state.applied.is_none();
            // Owned: the actions named, a few dozen at most, kept until the file changes.
            let named = read
                .as_ref()
                .map(|(rules, _)| rules.iter().map(|r| r.action.clone()).collect::<Vec<_>>());
            let (left, unread) = match read {
                None => (Vec::new(), true),
                // No file at the start: a1pa's keys are bound already.
                Some((rules, misread)) if first && rules.is_empty() && misread.is_empty() => {
                    (Vec::new(), false)
                }
                Some((rules, misread)) => {
                    let misapplied = apply(&rules, cx);
                    // Collected: the lines left out and why, in order, a few at most.
                    let mut left: Vec<(usize, Why)> = misread
                        .into_iter()
                        .map(|(line, why)| {
                            let why = match why {
                                Misread::Shape(words) => {
                                    tracing::warn!("keys.toml, line {line}: {words}");
                                    Why::Shape
                                }
                                Misread::Key(key) => Why::Key(key),
                            };
                            (line, why)
                        })
                        .collect();
                    left.extend(misapplied);
                    left.sort_by_key(|(line, _)| *line);
                    (left, false)
                }
            };
            // Still there: read just above, and nothing takes it away while the app runs. A file
            // that is not text keeps the actions it named before.
            cx.global_mut::<UserKeys>()
                .applied(hash, left, unread, named);
        });
    })
    .detach();
}

/// The components' keys and a1pa's, then the user's, bound in place of the ones bound now; the
/// hints follow; the lines that could not apply.
fn apply(rules: &[Rule], cx: &mut App) -> Vec<(usize, Why)> {
    // The components' keys (fields, menus) as they bind them: the user may name their actions.
    cx.clear_key_bindings();
    alpaa_ui::bind_keys(cx);
    // Copied: the components' bindings, a few dozen, once per change of the file.
    let mut defaults: Vec<KeyBinding> = cx.key_bindings().borrow().bindings().cloned().collect();
    defaults.extend(crate::actions::keymap());
    let layered = {
        let build = |name: &str| cx.build_action(name, None).ok();
        layered(rules, defaults, build)
    };
    cx.clear_key_bindings();
    cx.bind_keys(layered.bindings);
    alpaa_ui::set_renamed(layered.renamed);
    layered.misapplied
}

/// The keymap with the user's entries over the `defaults`.
struct Layered {
    /// The defaults but those of the actions the entries name, then the entries' own.
    bindings: Vec<KeyBinding>,
    /// The lines of the entries that cannot apply, and why.
    misapplied: Vec<(usize, Why)>,
    /// What the hints show in place of a1pa's keys.
    renamed: alpaa_ui::Renamed,
}

/// Whether a keystroke types or edits in a field: no Ctrl, Alt, Cmd or Fn, and not a function key.
fn bare(binding: &KeyBinding) -> bool {
    binding.keystrokes().first().is_some_and(|k| {
        let k = k.inner();
        let m = k.modifiers;
        !(m.control || m.alt || m.platform || m.function || keys::function_key(&k.key))
    })
}

/// Each entry gives its action its keys in place of a1pa's: a key a1pa gives that action is
/// bound where a1pa binds it; another, where a1pa binds the action (a bare key only where a1pa's
/// keys for it are bare too, when it has such, else out of the text fields), else in the window.
/// `build` makes an action by its full name.
fn layered(
    rules: &[Rule],
    defaults: Vec<KeyBinding>,
    build: impl Fn(&str) -> Option<Box<dyn Action>>,
) -> Layered {
    // Owned: the bindings to add, the actions named with their first keys, and the entries left
    // out, a few dozen at most.
    let (mut made, mut named, mut misapplied) = (Vec::new(), Vec::new(), Vec::new());
    // INVARIANT: a fixed context's name, which parses.
    // Shared with the bindings: one context, parsed once.
    let workspace = Rc::new(KeyBindingContextPredicate::parse("Workspace").expect("a context"));
    for rule in rules {
        // A name without its namespace is a1pa's.
        let full = match rule.action.contains("::") {
            // Borrowed: the name as given.
            true => std::borrow::Cow::Borrowed(rule.action.as_str()),
            // Owned: the name with a1pa's namespace, once per entry.
            false => std::borrow::Cow::Owned(format!("a1pa::{}", rule.action)),
        };
        let Some(action) = build(&full) else {
            // Owned: the name, said in the line.
            misapplied.push((rule.line, Why::Action(rule.action.clone())));
            continue;
        };
        let own: Vec<&KeyBinding> = defaults
            .iter()
            .filter(|b| b.action().name() == action.name())
            .collect();
        let load = |keys: &str, action: Box<dyn Action>, at| {
            KeyBinding::load(keys, action, at, false, None, &DummyKeyboardMapper).ok()
        };
        // Collected: the entry's bindings, a few, or none if one of its keys does not read.
        let mut bound: Vec<KeyBinding> = Vec::new();
        let mut unread = None;
        for keys in &rule.keys {
            let Some(probe) = load(keys, Box::new(NoAction), None) else {
                unread = Some(keys);
                break;
            };
            let contexts = contexts_for(&probe, &own, &workspace);
            // A copy of the action per context it is bound in: a binding owns its action.
            bound.extend(
                contexts
                    .into_iter()
                    .filter_map(|at| load(keys, action.boxed_clone(), at)),
            );
        }
        if let Some(keys) = unread {
            // Owned: the keys, said in the line.
            misapplied.push((rule.line, Why::Key(keys.clone())));
            continue;
        }
        // Owned: the user's keys for the action, as the hints write them, in the file's order.
        let mut user: Vec<String> = Vec::new();
        for keys in bound.iter().map(keys_of) {
            if !user.contains(&keys) {
                user.push(keys);
            }
        }
        named.push((action.name(), user));
        made.extend(bound);
    }
    let renamed = renamed(&defaults, &made, &named);
    let bindings = defaults
        .into_iter()
        .filter(|b| !named.iter().any(|(n, _)| *n == b.action().name()))
        .chain(made)
        .collect();
    Layered {
        bindings,
        misapplied,
        renamed,
    }
}

/// Where the user's keys `probe` for an action go, a1pa's bindings of that action being `own`.
fn contexts_for(
    probe: &KeyBinding,
    own: &[&KeyBinding],
    workspace: &Rc<KeyBindingContextPredicate>,
) -> Vec<Option<Rc<KeyBindingContextPredicate>>> {
    // Owned: a few contexts, shared with their bindings.
    let mut contexts: Vec<Option<Rc<KeyBindingContextPredicate>>> = Vec::new();
    let mut add = |at: Option<Rc<KeyBindingContextPredicate>>| {
        if !contexts.contains(&at) {
            contexts.push(at);
        }
    };
    let same: Vec<&&KeyBinding> = own
        .iter()
        .filter(|b| b.keystrokes() == probe.keystrokes())
        .collect();
    if !same.is_empty() {
        same.into_iter().for_each(|b| add(b.predicate()));
        return contexts;
    }
    let quiet = bare(probe) && own.iter().any(|b| bare(b));
    own.iter()
        .filter(|b| !quiet || bare(b))
        .for_each(|b| add(b.predicate()));
    if contexts.is_empty() {
        // Shared with the binding.
        contexts.push(Some(Rc::clone(workspace)));
    }
    // A bare key where a1pa's keys for the action have a modifier: kept out of the text fields,
    // whose typing it would take (`!TextArea` reads the whole focus path).
    if bare(probe) && !quiet {
        let no_field = KeyBindingContextPredicate::Not(Box::new(
            KeyBindingContextPredicate::Identifier(alpaa_ui::text_area::keymap::KEY_CONTEXT.into()),
        ));
        for at in &mut contexts {
            // A context of the window's own, once per bare key written by hand.
            let within = at.as_deref().unwrap_or(workspace).clone();
            // Owned: one predicate per context, shared with its binding.
            *at = Some(Rc::new(KeyBindingContextPredicate::And(
                Box::new(within),
                Box::new(no_field.clone()),
            )));
        }
    }
    contexts
}

/// What the hints show: each of a1pa's keys of an action the user named, as it is if the user
/// kept it, else as the user's first key for it (none if it has none); a key the user gave
/// another action where it ran, as none. A key
/// whose actions would show different keys is left as it is (a key a1pa gives several actions).
fn renamed(
    defaults: &[KeyBinding],
    made: &[KeyBinding],
    named: &[(&'static str, Vec<String>)],
) -> alpaa_ui::Renamed {
    // Owned: each of a1pa's keys and what it shows, or None when its actions disagree; a few
    // dozen, once per change of the file.
    let mut keys: Vec<(String, Option<Option<String>>)> = Vec::new();
    for b in defaults {
        let name = b.action().name();
        let from = keys_of(b);
        let shown = match named.iter().find(|(n, _)| *n == name) {
            // A key the user kept shows as it is; another, as the user's first. Copied: the
            // keys shown, one per key of a1pa's.
            Some((_, user)) if user.contains(&from) => Some(from.clone()),
            Some((_, user)) => user.first().cloned(),
            None => {
                let taken = made.iter().any(|m| {
                    m.keystrokes() == b.keystrokes()
                        && m.predicate() == b.predicate()
                        && m.action().name() != name
                });
                // Copied: a1pa's keys, kept as they are.
                (!taken).then(|| from.clone())
            }
        };
        match keys.iter_mut().find(|(k, _)| *k == from) {
            Some((_, agreed)) if agreed.as_ref() != Some(&shown) => *agreed = None,
            Some(_) => {}
            None => keys.push((from, Some(shown))),
        }
    }
    alpaa_ui::Renamed {
        keys: keys
            .into_iter()
            .filter_map(|(from, shown)| match shown {
                Some(shown) if shown.as_deref() != Some(from.as_str()) => Some((from, shown)),
                _ => None,
            })
            .collect(),
        actions: named
            .iter()
            // Owned: the names and first keys, kept for the hints.
            .map(|(n, user)| (n.to_string(), user.first().cloned()))
            .collect(),
    }
}

/// A binding's keystrokes as the hints write them, apart by a space.
fn keys_of(binding: &KeyBinding) -> String {
    // Built once per binding compared, while the file applies.
    binding
        .keystrokes()
        .iter()
        .map(|k| spelled(k.inner()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// An action's name in the keys file: a1pa's own without their prefix, as the file writes them.
pub fn in_file(name: &'static str) -> &'static str {
    name.strip_prefix("a1pa::").unwrap_or(name)
}

/// The keys a1pa binds the action named `action` with (by its name in the file), as the file
/// writes them: what a line given back to a1pa shows again, commented out (`keys::set`).
fn ours(action: &str) -> Vec<String> {
    written_keys(&crate::actions::keymap(), |b| {
        in_file(b.action().name()) == action
    })
}

/// The keys of `keymap`'s bindings that `of` takes, as the file writes them, each once.
fn written_keys(keymap: &[KeyBinding], of: impl Fn(&KeyBinding) -> bool) -> Vec<String> {
    // Owned: an action's keys, a few, once per writing.
    let mut all: Vec<String> = Vec::new();
    for b in keymap.iter().filter(|b| of(b)) {
        let written = b
            .keystrokes()
            .iter()
            .map(|k| k.inner().unparse())
            .collect::<Vec<_>>()
            .join(" ");
        if !all.contains(&written) {
            all.push(written);
        }
    }
    all
}

/// The file as first written, in the interface's language: every action of the window under its
/// topic (`actions::listed`), with its keys as a1pa binds them and what it does, commented out.
fn first_text() -> String {
    let keymap = crate::actions::keymap();
    let groups = crate::actions::listed::listed();
    // Owned: each action's keys as the file writes them, a few per action, once per writing;
    // borrowed by the lines below.
    let keys: Vec<Vec<Vec<String>>> = groups
        .iter()
        .map(|g| {
            g.actions
                .iter()
                .map(|(action, _)| {
                    written_keys(&keymap, |b| b.action().partial_eq(action.as_ref()))
                })
                .collect()
        })
        .collect();
    // Borrowed lines, gathered once for the template.
    let mut lines = Vec::new();
    for (g, keys) in groups.iter().zip(&keys) {
        lines.push(keys::Line::Title(g.title));
        for ((action, words), keys) in g.actions.iter().zip(keys) {
            lines.push(keys::Line::Action(
                in_file(action.name()),
                keys,
                Some(words.as_ref()),
            ));
        }
    }
    keys::template(s::keys_file_header(), &lines)
}

/// The palette's "Edit the keys": the file written the first time (`first_text`), then opened
/// as a text off the window's thread, and read again once it is saved (the next time a window
/// comes to the front, or the palette opens).
pub fn edit(cx: &mut App) {
    let Some(state) = cx.try_global::<UserKeys>() else {
        return;
    };
    // Owned: the path, for the writing thread.
    let file = state.file.clone();
    // Owned: the file as first written, made here (its words are the window's), for a file that
    // is not there yet.
    let first = first_text();
    cx.spawn(async move |cx| {
        let opened = cx
            .background_executor()
            .spawn(async move {
                // Its folder made first: a1pa may never have written a setting yet.
                if !file.exists() {
                    keys::save(&file, &first)?;
                }
                Ok::<_, std::io::Error>((open::how(&file), file))
            })
            .await;
        let _ = cx.update(|cx| match opened {
            Ok((how, file)) => open::finish(how, &file, cx),
            Err(e) => tracing::warn!("keys.toml was not written: {e}"),
        });
    })
    .detach();
}

#[cfg(test)]
mod tests;
