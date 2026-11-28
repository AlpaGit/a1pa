//! The list of what the import knows of (`listing`), in words, in French and in English
//! (AGENTS.md §9): the same in the window and the terminal.

use super::{Found, Origin, Problem, Shelf, State};
use crate::lang::{self, Lang};

crate::texts! {
    pick_title { fr: "Importer des conversations", en: "Import conversations" }
    /// The foot's row, under its title: where conversations come from.
    pick_sources {
        fr: "Claude Code, Codex, Antigravity, ChatGPT, Claude, mémoire JSONL",
        en: "Claude Code, Codex, Antigravity, ChatGPT, Claude, JSONL memory",
    }
    pick_filter { fr: "Filtrer par nom, projet ou source", en: "Filter by name, project or source" }
    pick_import { fr: "Importer", en: "Import" }
    /// The row under the cursor is imported with nothing new: Enter opens it.
    pick_open { fr: "Ouvrir", en: "Open" }
    pick_import_many { fr: "Importer {n} conversations", en: "Import {n} conversations" }
    pick_importing { fr: "Importation…", en: "Importing…" }
    pick_importing_of { fr: "Importation : {done} sur {total}", en: "Importing: {done} of {total}" }
    pick_waiting { fr: "En attente de l'import en cours", en: "Waiting for the import running" }
    pick_add_export { fr: "Ajouter un export…", en: "Add an export…" }
    pick_reading { fr: "Recherche des conversations…", en: "Looking for conversations…" }
    /// Nothing on this machine: what to do next (the action beside it adds an export).
    pick_none {
        fr: "Aucune conversation de Claude Code, de Codex ni d'Antigravity sur cette machine. Un export de ChatGPT ou de Claude s'ajoute ici.",
        en: "No Claude Code, Codex or Antigravity conversation on this machine. A ChatGPT or Claude export can be added here.",
    }
    pick_no_match { fr: "Aucune conversation ne correspond.", en: "No conversation matches." }
    /// The terminal, which has no file picker: an export is added by its path.
    pick_typed_hint { fr: "Un export s'ajoute en tapant son chemin.", en: "An export is added by typing its path." }
    pick_add_typed { fr: "Entrée ajoute {name}", en: "Enter adds {name}" }
    pick_no_file { fr: "{name} n'est pas un fichier de cette machine.", en: "{name} is not a file on this machine." }
    pick_keys { fr: "Espace coche, Entrée : {action}", en: "Space ticks, Enter: {action}" }
    pick_imported { fr: "Déjà importée", en: "Already imported" }
    pick_new_one { fr: "1 nouveau message", en: "1 new message" }
    pick_new_many { fr: "{n} nouveaux messages", en: "{n} new messages" }
    /// Grown since it was imported, the new messages not counted yet.
    pick_new_some { fr: "Nouveaux messages", en: "New messages" }
    pick_trashed { fr: "Dans la corbeille", en: "In the trash" }
    pick_empty { fr: "Rien à importer", en: "Nothing to import" }
    pick_untitled { fr: "Sans titre", en: "Untitled" }
    pick_messages_one { fr: "1 message", en: "1 message" }
    pick_messages_many { fr: "{n} messages", en: "{n} messages" }
    src_claude_code { fr: "Claude Code", en: "Claude Code" }
    src_codex { fr: "Codex", en: "Codex" }
    src_antigravity { fr: "Antigravity", en: "Antigravity" }
    src_jsonl { fr: "Mémoire JSONL", en: "JSONL memory" }
    src_chatgpt { fr: "ChatGPT", en: "ChatGPT" }
    src_claude { fr: "Claude", en: "Claude" }
    /// An export added, as it is read.
    export_reading { fr: "Lecture de {name}…", en: "Reading {name}…" }
    export_read_one { fr: "{name} : 1 conversation", en: "{name}: 1 conversation" }
    export_read_many { fr: "{name} : {n} conversations", en: "{name}: {n} conversations" }
    export_not {
        fr: "{name} n'est ni un export de ChatGPT ou de Claude, ni une session de Claude Code ou de Codex.",
        en: "{name} is neither a ChatGPT or Claude export nor a Claude Code or Codex session.",
    }
    export_not_any {
        fr: "Ce fichier n'est plus un export de ChatGPT ou de Claude.",
        en: "This file is no longer a ChatGPT or Claude export.",
    }
    export_unreadable { fr: "Lecture impossible : {why}", en: "Could not read it: {why}" }
    /// An import of picked conversations the disk refused: what was written stays.
    disk_refused {
        fr: "Le disque a refusé une écriture : {why}. Ce qui est écrit reste, le prochain import reprend.",
        en: "The disk refused a write: {why}. What was written stays; the next import goes on.",
    }
    /// How an import of chosen conversations ended, in the notice.
    done_one { fr: "Conversation importée", en: "Conversation imported" }
    done_many { fr: "{n} conversations importées", en: "{n} conversations imported" }
    done_nothing { fr: "Rien de nouveau : déjà importées.", en: "Nothing new: already imported." }
    day_today { fr: "Aujourd'hui", en: "Today" }
    day_yesterday { fr: "Hier", en: "Yesterday" }
}

/// A source's name.
pub fn source(origin: Origin) -> &'static str {
    match origin {
        Origin::ClaudeCode => src_claude_code(),
        Origin::Codex => src_codex(),
        Origin::Antigravity => src_antigravity(),
        Origin::Jsonl => src_jsonl(),
        Origin::ChatGpt => src_chatgpt(),
        Origin::Claude => src_claude(),
    }
}

/// A count in one of two sentences, `{n}` put in for more than one.
fn counted(n: u64, one: &str, many: &str) -> String {
    match n {
        // Allocated: the line drawn, once per row shown.
        1 => one.to_string(),
        _ => many.replace("{n}", &n.to_string()),
    }
}

/// What a row says of its state beside its date: nothing for a new one.
pub fn state(row: &Found) -> Option<String> {
    Some(match &row.state {
        State::New => return None,
        // Allocated: the line drawn, once per row shown.
        State::Imported(_) => pick_imported().to_string(),
        State::Grown(_, Some(n)) => counted(*n, pick_new_one(), pick_new_many()),
        State::Grown(_, None) => pick_new_some().to_string(),
        State::Trashed => pick_trashed().to_string(),
        State::Empty => pick_empty().to_string(),
    })
}

/// The line under a row's title: its source, its project's folder, its messages where counted.
pub fn about(row: &Found) -> String {
    // Allocated: the line drawn, once per row shown.
    let mut out = source(row.origin).to_string();
    if let Some(folder) = row.folder.as_deref().and_then(folder_name) {
        out.push_str(", ");
        out.push_str(folder);
    }
    if let Some(n) = row.messages {
        out.push_str(", ");
        out.push_str(&counted(n, pick_messages_one(), pick_messages_many()));
    }
    out
}

/// The last part of a folder's path, as a project is named (Windows' or Unix's separators: a
/// session may come from either).
pub fn folder_name(path: &str) -> Option<&str> {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty())
}

/// A row's title, or "Untitled".
pub fn title(row: &Found) -> &str {
    match row.title.as_deref() {
        Some(t) if !t.is_empty() => t,
        _ => pick_untitled(),
    }
}

/// The main button's words: "Import", "Import 3 conversations" for more than one ticked, or
/// "Open" when nothing is ticked and the row under the cursor is imported with nothing new.
pub fn import_button(ticked: usize, cursor: Option<&Found>) -> String {
    let opens = cursor.is_some_and(|r| matches!(r.state, State::Imported(_)));
    match ticked {
        // Allocated: the button's words, once per frame.
        0 if opens => pick_open().to_string(),
        0 | 1 => pick_import().to_string(),
        n => pick_import_many().replace("{n}", &n.to_string()),
    }
}

/// How an export added stands, in a line.
pub fn shelf(path: &std::path::Path, shelf: &Shelf) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        // Allocated: the file's name, once per line drawn.
        .unwrap_or_else(|| path.display().to_string().into());
    match shelf {
        Shelf::Reading => export_reading().replace("{name}", &name),
        Shelf::Read(n) => {
            counted(*n as u64, export_read_one(), export_read_many()).replace("{name}", &name)
        }
        Shelf::Failed(Problem::NotExport) => export_not().replace("{name}", &name),
        Shelf::Failed(Problem::Unreadable(why) | Problem::Disk(why)) => {
            export_unreadable().replace("{why}", &crate::words::plain(why))
        }
    }
}

/// Why an import of picked conversations did not go through, in a line.
pub fn problem(p: &Problem) -> String {
    match p {
        // Allocated: the line drawn, while it shows.
        Problem::NotExport => export_not_any().to_string(),
        Problem::Unreadable(why) => export_unreadable().replace("{why}", &crate::words::plain(why)),
        Problem::Disk(why) => disk_refused().replace("{why}", &crate::words::plain(why)),
    }
}

/// The notice once an import of chosen conversations made or brought news to `made` of them.
pub fn done(made: usize) -> String {
    counted(made as u64, done_one(), done_many())
}

/// A date and its time as the interface's language writes them, in the system's time zone:
/// "Aujourd'hui, 14:32", "Hier, 09:05", "9 nov., 14:32", "9 nov. 2025, 14:32"; "Today, 2:32 PM",
/// "Nov 9, 2:32 PM", "Nov 9, 2025, 2:32 PM".
pub fn when(ms: i64) -> String {
    when_in(lang::current(), ms, chrono::Local::now())
}

fn when_in(l: Lang, ms: i64, now: chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    const FR: [&str; 12] = [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ];
    const EN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let Some(at) = chrono::DateTime::from_timestamp_millis(ms) else {
        return String::new();
    };
    let at = at.with_timezone(&chrono::Local);
    // Allocated: the line drawn, once per row shown.
    let time = match l {
        Lang::Fr => at.format("%H:%M").to_string(),
        Lang::En => at.format("%-I:%M %p").to_string(),
    };
    let today = now.date_naive();
    let day = at.date_naive();
    if day == today {
        return format!("{}, {time}", day_today());
    }
    if today.pred_opt() == Some(day) {
        return format!("{}, {time}", day_yesterday());
    }
    let month = at.month0() as usize;
    let year = (at.year() != now.year()).then_some(at.year());
    match (l, year) {
        (Lang::Fr, None) => format!("{} {}, {time}", at.day(), FR[month]),
        (Lang::Fr, Some(y)) => format!("{} {} {y}, {time}", at.day(), FR[month]),
        (Lang::En, None) => format!("{} {}, {time}", EN[month], at.day()),
        (Lang::En, Some(y)) => format!("{} {}, {y}, {time}", EN[month], at.day()),
    }
}

/// Whether a row matches the words of the filter (folded, `search::fold`): each word in its
/// title, its project's folder or its source's name.
pub fn matches(row: &Found, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    // Allocated: the row's words folded once, for this filter.
    let mut hay = crate::search::fold(title(row));
    hay.push(' ');
    hay.push_str(&crate::search::fold(source(row.origin)));
    if let Some(f) = &row.folder {
        hay.push(' ');
        hay.push_str(&crate::search::fold(f));
    }
    words.iter().all(|w| hay.contains(w.as_str()))
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    /// Each text exists in both languages, with the same placeholders.
    #[test]
    fn both_languages_carry_the_same_placeholders() {
        let holes = |s: &str| {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
                .collect();
            v.sort();
            v
        };
        for (name, fr, en) in super::ALL {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }

    #[test]
    fn a_date_reads_as_each_language_writes_it() {
        let now = chrono::Local
            .with_ymd_and_hms(2026, 11, 9, 18, 0, 0)
            .single()
            .expect("a date");
        let at = |y, m, d, h, min| {
            chrono::Local
                .with_ymd_and_hms(y, m, d, h, min, 0)
                .single()
                .expect("a date")
                .timestamp_millis()
        };
        assert!(when_in(Lang::Fr, at(2026, 11, 9, 14, 32), now).ends_with(", 14:32"));
        assert!(when_in(Lang::En, at(2026, 11, 8, 9, 5), now).ends_with(", 9:05 AM"));
        assert_eq!(
            when_in(Lang::Fr, at(2026, 3, 2, 7, 1), now),
            "2 mars, 07:01"
        );
        assert_eq!(
            when_in(Lang::En, at(2026, 3, 2, 19, 1), now),
            "Mar 2, 7:01 PM"
        );
        assert_eq!(
            when_in(Lang::Fr, at(2025, 11, 9, 14, 32), now),
            "9 nov. 2025, 14:32"
        );
        assert_eq!(
            when_in(Lang::En, at(2025, 11, 9, 14, 32), now),
            "Nov 9, 2025, 2:32 PM"
        );
        assert_eq!(folder_name("D:\\work\\a1pa\\"), Some("a1pa"));
        assert_eq!(folder_name("/home/me/site"), Some("site"));
    }
}
