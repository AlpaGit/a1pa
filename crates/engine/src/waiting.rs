//! The live waiting line, the same in every interface: while a turn waits for its first word,
//! thinks, or waits between two steps, a verb drawn at random for the turn ("Mijotant…",
//! "Julienning…"), kept all turn, and how long the turn has run ("4 s", "1 min 12"), drawn again
//! only when its text changes, both from when the engine began the turn (`Began`, `at_work`). Its look is each interface's own: a small turning mark drawn in
//! SVG before the verb in the window and on the phone (a picture, never a symbol character,
//! AGENTS.md §4), the verb's letters lit in turn by their color. A long turn keeps its duration,
//! read in the journal's dates (`kept`).

use std::collections::BTreeMap;

use alpaa_core::Kind;

use crate::{Began, Root};

/// The verbs, about thirty per language, written for a1pa: kitchens, workshops and crafts, from
/// the fitting to the unexpected, coined words included. In French a present participle in
/// "-ant", in English a gerund in "-ing"; each funny in its own language, never a translation of
/// the other (a verb's two words share a number only). By name, in the order a turn draws them:
/// the window and the terminal say one in the interface's language, the phone's page gets the
/// table (`phone::web`).
pub const VERBS: [(&str, &str, &str); 30] = [
    ("verb_1", "Mijotant…", "Simmering…"),
    ("verb_2", "Juliennant…", "Julienning…"),
    ("verb_3", "Brunoisant…", "Kneading…"),
    ("verb_4", "Pétrissant…", "Spelunking…"),
    ("verb_5", "Gambergeant…", "Woolgathering…"),
    ("verb_6", "Ruminant…", "Whittling…"),
    ("verb_7", "Rafistolant…", "Braising…"),
    ("verb_8", "Funambulant…", "Tempering…"),
    ("verb_9", "Spéléologuant…", "Sautéing…"),
    ("verb_10", "Calligraphiant…", "Proofing…"),
    ("verb_11", "Flambant…", "Noodling…"),
    ("verb_12", "Émulsionnant…", "Fettling…"),
    ("verb_13", "Chinant…", "Sleuthing…"),
    ("verb_14", "Feuilletant…", "Coopering…"),
    ("verb_15", "Rabotant…", "Puttering…"),
    ("verb_16", "Ciselant…", "Basting…"),
    ("verb_17", "Ponçant…", "Fermenting…"),
    ("verb_18", "Mitonnant…", "Brining…"),
    ("verb_19", "Tricotant…", "Dovetailing…"),
    ("verb_20", "Bidouillant…", "Embroidering…"),
    ("verb_21", "Glaçant…", "Weaving…"),
    ("verb_22", "Caramélisant…", "Tinkering…"),
    ("verb_23", "Farfouillant…", "Finagling…"),
    ("verb_24", "Vernissant…", "Thatching…"),
    ("verb_25", "Soudant…", "Forging…"),
    ("verb_26", "Tergiversant…", "Spatchcocking…"),
    ("verb_27", "Enluminant…", "Chiffonading…"),
    ("verb_28", "Origamisant…", "Quilting…"),
    ("verb_29", "Macérant…", "Distilling…"),
    ("verb_30", "Déglaçant…", "Cobbling…"),
];

/// The verb of the turn opened by message `first` of `conversation` (`opener`): the same all
/// turn long, in every interface, another for the next turn.
pub fn verb(conversation: &str, first: u64) -> &'static str {
    let (_, fr, en) = VERBS[verb_index(conversation, first)];
    match crate::lang::current() {
        crate::lang::Lang::Fr => fr,
        crate::lang::Lang::En => en,
    }
}

/// Where that verb stands among the verbs (the phone draws the same by its name, `verb_<k + 1>`).
pub fn verb_index(conversation: &str, first: u64) -> usize {
    // FNV-1a over the conversation's id and the turn's first message: stable across processes.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in conversation.bytes().chain(first.to_le_bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    (h % VERBS.len() as u64) as usize
}

/// The line's words while the turn waits on something it names, as functions in the
/// interface's language, and the same table by name for the phone's page (`phone::web`).
macro_rules! said {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match crate::lang::current() {
                    crate::lang::Lang::Fr => $fr,
                    crate::lang::Lang::En => $en,
                }
            }
        )*

        /// Every text by name, in French and in English.
        pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

said! {
    /// A turn that waits for a folder of its conversation that cannot be opened
    /// (`TurnState::Waiting::folder`), in place of the verb.
    folder_wait {
        fr: "Le dossier {folder} est introuvable : le tour reprend tout seul quand il revient.",
        en: "The folder {folder} cannot be found: the turn resumes on its own once it is back.",
    }
    /// What a stop leaves of that wait, as its failure (`Failure::folder`): the folder, and no
    /// promise, since nothing waits for it any more.
    folder_gone { fr: "Le dossier {folder} est introuvable.", en: "The folder {folder} cannot be found." }
}

/// The line of a turn that waits for `folder`, in the interface's language.
pub fn folder_line(folder: &str) -> String {
    // Allocated: one short line, made when the state changes or the line is drawn.
    folder_wait().replace("{folder}", folder)
}

/// The failure's sentence for `folder` (`Failure::folder`), in the interface's language.
pub fn folder_gone_line(folder: &str) -> String {
    // Allocated: one short line, made when the failure is drawn.
    folder_gone().replace("{folder}", folder)
}

/// How long a turn has run, the way the line says it: "4 s", "1 min 12", "1 h 03".
pub fn elapsed(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    // A few characters, made when the text changes (the interfaces redraw it only then).
    match (h, m) {
        (0, 0) => format!("{s} s"),
        (0, m) => format!("{m} min {s:02}"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

/// When the elapsed text of a turn `ms` long next changes, in ms from now.
pub fn changes_in(ms: i64) -> i64 {
    let ms = ms.max(0);
    let step = if ms < 3_600_000 { 1_000 } else { 60_000 };
    step - ms % step
}

/// A turn that ran at least this long keeps its duration shown once it ends.
pub const KEPT_AFTER_MS: i64 = 10_000;

/// Whether a message opens a turn: the user's, or the note a turn resumed after a restart opens
/// with (`resume::NOTE`).
pub fn opens(kind: Kind, text: &str) -> bool {
    kind == Kind::User || (kind == Kind::Note && text == crate::resume::NOTE)
}

/// The message the latest turn opened with, among the messages loaded, by its first page: what
/// the journal says of a turn the engine did not (`at_work`), and where an older turn's kept
/// duration counts from.
pub fn opener(roots: &BTreeMap<u64, Root>) -> Option<&Root> {
    let last = roots.values().rev().find(|r| opens(r.kind, &r.text))?;
    Some(first_page(roots, last))
}

/// The turn at work: the message it opened with (its verb's seed) and when it began, as the
/// engine says it (`Began`), else as the journal tells among the messages loaded. A turn the
/// engine names no message for, its message not loaded, draws its verb by message 0: the same
/// in every interface.
pub fn at_work(began: Option<Began>, roots: &BTreeMap<u64, Root>) -> Option<(u64, i64)> {
    let journal = || opener(roots).map(|r| (r.i, r.date));
    match began {
        Some(b) => Some((
            b.opener.or_else(|| journal().map(|(i, _)| i)).unwrap_or(0),
            b.at,
        )),
        None => journal(),
    }
}

/// How long the turn ended by the message starting at `first` ran, when that message is the
/// turn's last and the turn ran at least `KEPT_AFTER_MS`, to the last page of this one. `seen`:
/// when the engine began each turn this interface saw at work, in order (`Began`, in memory
/// only): the latest one opened at or before `first` began this turn, whatever was sent into it
/// since ("Send now"), a message asked again long after it was written counting from then. A turn
/// older than all of them counts from the message it opened with in the journal, unless the
/// journal cannot tell: a message that follows a step of the agent may have been sent into a
/// turn at work, and then nothing shows rather than a wrong time. `over`: no turn is at work and
/// the messages loaded reach the end (a message last of all ends its turn only then). Imported
/// turns keep nothing: their dates are another tool's.
pub fn kept(roots: &BTreeMap<u64, Root>, first: u64, over: bool, seen: &[Began]) -> Option<i64> {
    let mut last = roots.get(&first)?;
    while last.more {
        last = roots.get(&(last.i + 1))?;
    }
    let ended_here = match roots.get(&(last.i + 1)) {
        Some(next) => opens(next.kind, &next.text),
        None => over,
    };
    if !ended_here || last.imported {
        return None;
    }
    let lived = seen
        .iter()
        .rev()
        .find(|b| b.at <= last.date && b.opener.is_some_and(|o| o <= first));
    // A turn this interface did not see may have opened after that one (a link lost a while): a
    // message that opened a turn for sure, after a message that is no step, says so.
    let missed = |from: u64| {
        roots.range(from + 1..first).any(|(_, r)| {
            opens(r.kind, &r.text)
                && r.i
                    .checked_sub(1)
                    .and_then(|i| roots.get(&i))
                    .is_some_and(|p| !matches!(p.kind, Kind::Tool | Kind::Echo | Kind::User))
        })
    };
    let since = match lived {
        Some(b) if b.opener.is_some_and(missed) => return None,
        Some(b) => b.at,
        // Seen at work in this interface, its opener not known: the journal is no surer.
        None if seen.iter().any(|b| b.at <= last.date) => return None,
        None => {
            // Back to the message the turn opened with, through what is loaded (a gap leaves it
            // unknown, as on the phone): the turn's own messages, a few hundred at most; the
            // message before it says whether it opened a turn for sure.
            let from = (0..first)
                .rev()
                .map_while(|i| roots.get(&i))
                .find(|r| r.imported || opens(r.kind, &r.text))
                .filter(|r| !r.imported)?;
            let before = from.i.checked_sub(1).and_then(|i| roots.get(&i));
            if before.is_some_and(|r| matches!(r.kind, Kind::Tool | Kind::Echo)) {
                return None;
            }
            from.date
        }
    };
    let ms = last.date - since;
    (ms >= KEPT_AFTER_MS).then_some(ms)
}

/// The first page of the message whose page `r` is.
fn first_page<'a>(roots: &'a BTreeMap<u64, Root>, mut r: &'a Root) -> &'a Root {
    while let Some(before) = r.i.checked_sub(1).and_then(|i| roots.get(&i))
        && before.more
        && before.kind == r.kind
    {
        r = before;
    }
    r
}

/// Where the shimmer stands on a verb of `chars` letters, at step `step` of the pulse: it comes
/// in from the left and runs across the letters and out past the last one, rests a moment, comes
/// back the other way, rests again, and so on (the user's choice: there and back, with a pause).
/// None while it rests: no letter is lit. A place before the first letter is negative.
pub fn shimmer_at(step: usize, chars: usize) -> Option<isize> {
    // From two places before the first letter to two past the last: the band enters and leaves
    // whole.
    let run = chars + 2 * SHIMMER_EDGE;
    let t = step % (2 * (run + SHIMMER_GAP));
    let edge = SHIMMER_EDGE as isize;
    match t {
        t if t < run => Some(t as isize - edge),
        t if t < run + SHIMMER_GAP => None,
        t if t < 2 * run + SHIMMER_GAP => Some((run - 1 - (t - run - SHIMMER_GAP)) as isize - edge),
        _ => None,
    }
}

/// How bright letter `k` is (0 to 1) with the shimmer at `at`: the letter under it, and its
/// neighbours a little; nothing while it rests.
pub fn shimmer(k: usize, at: Option<isize>) -> f32 {
    let Some(at) = at else {
        return 0.0;
    };
    match (k as isize).abs_diff(at) {
        0 => 1.0,
        1 => 0.55,
        2 => 0.2,
        _ => 0.0,
    }
}

/// The steps the shimmer rests at each end before it runs back.
const SHIMMER_GAP: usize = 6;
/// The places the shimmer runs past each end of the verb, so that its band enters and leaves whole.
const SHIMMER_EDGE: usize = 2;

#[cfg(test)]
mod tests {
    use super::*;

    /// A turn keeps its verb in every interface; the timer says seconds, then minutes and
    /// seconds, then hours; it is drawn again when its text changes; the shimmer runs across.
    #[test]
    fn a_turn_keeps_its_verb_and_its_timer_counts() {
        // The phone draws the same (`web/test/waiting.test.mjs`, the same numbers).
        let drawn: Vec<_> = (0..6).map(|k| verb_index("c1", k)).collect();
        assert_eq!(drawn, [17, 28, 25, 6, 17, 14]);
        let drawn: std::collections::HashSet<_> = (0..40).map(|k| verb("c1", k)).collect();
        assert!(drawn.len() > 5, "turns draw different verbs");
        assert_eq!(elapsed(4_200), "4 s");
        assert_eq!(elapsed(72_000), "1 min 12");
        assert_eq!(elapsed(3_780_000), "1 h 03");
        assert_eq!(changes_in(4_200), 800);
        assert_eq!(changes_in(3_600_000 + 1_000), 59_000);
        // Eight letters: the band runs from place -2 to 9 (steps 0 to 11), rests (12 to 17),
        // comes back from 9 to -2 (18 to 29), rests (30 to 35), then runs again.
        assert_eq!(shimmer(3, shimmer_at(5, 8)), 1.0, "there");
        assert_eq!(shimmer_at(12, 8), None, "a rest at the end");
        assert_eq!(shimmer_at(18, 8), Some(9), "back from past the last letter");
        assert_eq!(shimmer(3, shimmer_at(24, 8)), 1.0, "and back");
        assert_eq!(shimmer_at(30, 8), None, "a rest at the start");
        assert_eq!(shimmer_at(36, 8), Some(-2), "and again");
        assert_eq!(shimmer(0, shimmer_at(13, 8)), 0.0);
    }

    /// The waits' words say the same in both languages, the folder in its place.
    #[test]
    fn the_waits_words_have_both_languages_and_the_same_holes() {
        let holes = |s: &str| -> Vec<String> {
            s.split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
                .collect()
        };
        for (name, fr, en) in WORDS {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}");
        }
        assert!(folder_line(r"H:\gone").contains(r"H:\gone"));
    }

    fn root(i: u64, kind: Kind, date: i64, more: bool) -> (u64, Root) {
        let text = match kind {
            Kind::Note => crate::resume::NOTE.to_string(),
            _ => format!("m{i}"),
        };
        let r = Root {
            i,
            kind,
            text,
            date,
            images: Vec::new(),
            imported: false,
            line: None,
            more,
        };
        (i, r)
    }

    /// The turn at work starts at its opening message's first page (the user's, or a resumed
    /// turn's note); a turn keeps its duration where its last reply ends it, from its opening
    /// message to that reply's last page, only past ten seconds and never while it may go on.
    #[test]
    fn a_turn_starts_at_its_message_and_keeps_its_duration() {
        let mut roots: BTreeMap<u64, Root> = [
            root(0, Kind::User, 1_000, true),
            root(1, Kind::User, 1_000, false),
            root(2, Kind::Agent, 5_000, false),
            root(3, Kind::Tool, 9_000, false),
            root(4, Kind::Echo, 9_500, false),
            root(5, Kind::Agent, 70_000, true),
            root(6, Kind::Agent, 73_000, false),
            root(7, Kind::User, 80_000, false),
            root(8, Kind::Agent, 84_000, false),
        ]
        .into();
        assert_eq!(opener(&roots).map(|r| r.i), Some(7));
        roots.remove(&8);
        roots.remove(&7);
        assert_eq!(opener(&roots).map(|r| (r.i, r.date)), Some((0, 1_000)));
        // The first reply is followed by steps of the same turn: nothing there.
        assert_eq!(kept(&roots, 2, true, &[]), None);
        // Last of all: kept once the turn is over, from the opening message to the last page.
        assert_eq!(kept(&roots, 5, false, &[]), None);
        assert_eq!(kept(&roots, 5, true, &[]), Some(72_000));
        // A new turn ends it, and a short turn keeps nothing.
        roots.extend([root(7, Kind::User, 80_000, false)]);
        assert_eq!(kept(&roots, 5, false, &[]), Some(72_000));
        roots.extend([root(8, Kind::Agent, 84_000, false)]);
        assert_eq!(kept(&roots, 8, true, &[]), None);
        // A turn resumed after a restart opens with its note.
        roots.extend([root(9, Kind::Note, 200_000, false)]);
        assert_eq!(opener(&roots).map(|r| r.i), Some(9));
        roots.extend([root(10, Kind::Agent, 215_000, false)]);
        assert_eq!(kept(&roots, 10, true, &[]), Some(15_000));
        // An imported turn keeps nothing.
        roots.get_mut(&9).unwrap().imported = true;
        assert_eq!(kept(&roots, 10, true, &[]), None);
    }

    /// When the engine began a turn wins over the journal: a message asked again long after it
    /// was written counts from then, a message sent into the turn leaves its verb and its timer,
    /// and a turn whose message is not loaded still has both.
    #[test]
    fn a_turn_counts_from_when_the_engine_began_it() {
        let roots: BTreeMap<u64, Root> = [
            root(0, Kind::User, 1_000, false),
            root(1, Kind::User, 4_995_000, false),
        ]
        .into();
        // Message 0 asked again after a limit, message 1 sent into the turn.
        let began = Began {
            at: 4_990_000,
            opener: Some(0),
        };
        assert_eq!(at_work(Some(began), &roots), Some((0, 4_990_000)));
        assert_eq!(at_work(None, &roots), Some((1, 4_995_000)));
        let unnamed = Began {
            at: 7,
            opener: None,
        };
        assert_eq!(at_work(Some(unnamed), &BTreeMap::new()), Some((0, 7)));
        // The reply that ended it: from when the engine began the turn, the message sent into it
        // aside; after a restart (nothing seen), the journal's, from that message.
        let mut roots = roots;
        roots.extend([root(2, Kind::Agent, 5_030_000, false)]);
        assert_eq!(kept(&roots, 2, true, &[began]), Some(40_000));
        assert_eq!(kept(&roots, 2, true, &[]), Some(35_000));
        // An older turn seen at work keeps its own time when a later one began.
        roots.extend([root(3, Kind::User, 5_100_000, false)]);
        roots.extend([root(4, Kind::Agent, 5_200_000, false)]);
        let later = Began {
            at: 5_100_000,
            opener: Some(3),
        };
        assert_eq!(kept(&roots, 2, false, &[began, later]), Some(40_000));
        assert_eq!(kept(&roots, 4, true, &[began, later]), Some(100_000));
        // Seen at work, its opener unknown: nothing rather than the journal's guess.
        let unnamed = Began {
            at: 5_150_000,
            opener: None,
        };
        assert_eq!(kept(&roots, 4, true, &[unnamed]), None);
        // A turn this interface did not see began after the one it saw: nothing rather than both.
        assert_eq!(kept(&roots, 4, true, &[began]), None);
        // After a restart, a message that follows a step of the agent may have been sent into a
        // turn at work: nothing rather than a wrong time.
        roots.extend([
            root(5, Kind::Tool, 5_300_000, false),
            root(6, Kind::User, 5_310_000, false),
            root(7, Kind::Agent, 5_400_000, false),
        ]);
        assert_eq!(kept(&roots, 7, true, &[]), None);
    }

    /// Every verb has its two languages, and none is said twice in a language.
    #[test]
    fn the_verbs_are_written_once_in_both_languages() {
        let (mut fr, mut en) = (
            std::collections::HashSet::new(),
            std::collections::HashSet::new(),
        );
        for (k, (name, f, e)) in VERBS.iter().enumerate() {
            assert!(f.ends_with("ant…") && e.ends_with("ing…"), "{name}");
            assert!(fr.insert(*f) && en.insert(*e), "{name} twice");
            assert_eq!(*name, format!("verb_{}", k + 1));
        }
    }
}
