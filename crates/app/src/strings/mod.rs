//! Every text the user reads, in one place (AGENTS.md §9), in the interface's language: the
//! system's unless the user picks one (`alpaa_engine::lang`). The texts are in `texts` (the
//! coding agent's in `agent`); here, what a sentence or a number needs beyond a fixed text
//! (plurals, decimals, durations).

mod acp;
mod activity;
mod agent;
mod browser;
mod create;
mod dictation;
mod diff;
mod files;
mod git;
mod heavy;
mod instance;
mod marks;
mod menus;
mod models;
mod panes;
mod phone;
mod prefs;
mod providers;
mod resolve;
mod servers;
mod settings_page;
mod shortcuts;
mod smart;
mod texts;
mod welcome;

use alpaa_engine::lang::{self, Lang};

pub use acp::*;
pub use activity::*;
pub use agent::*;
/// Dictation's line, the same in the window and the terminal.
pub use alpaa_engine::dictation::said::*;
/// The editor's selection, the same in every interface.
pub use alpaa_engine::editor::said::*;
/// The pairing's words, the same in the window and the terminal.
pub use alpaa_engine::phone::said::*;
/// The list's words, the same in every interface.
pub use alpaa_engine::rotation::said::*;
pub use alpaa_engine::sections::said::*;
/// The settings' titles and values, the same in the window and the terminal.
pub use alpaa_engine::setting_list::words::*;
pub use browser::*;
pub use create::*;
pub use dictation::*;
pub use diff::*;
pub use files::*;
pub use git::*;
pub use heavy::*;
pub use instance::*;
pub use marks::*;
pub use menus::*;
pub use models::*;
pub use panes::*;
pub use phone::*;
pub use prefs::*;
pub use providers::*;
pub use resolve::*;
pub use servers::*;
pub use settings_page::*;
pub use shortcuts::*;
pub use smart::*;
pub use texts::*;
pub use welcome::*;

/// The `ui` crate's words, said in the interface's language (`alpaa_ui::strings::set_words`).
pub fn ui_word(w: alpaa_ui::strings::Word) -> &'static str {
    use alpaa_ui::strings::Word;
    match w {
        Word::CopyCode => copy_code(),
        Word::Copied => copied(),
        Word::Dismiss => close(),
        Word::Undo => undo(),
        Word::Redo => menu_redo(),
        Word::Cut => menu_cut(),
        Word::Copy => copy(),
        Word::Paste => menu_paste(),
        Word::PastePlain => menu_paste_plain(),
        Word::DeleteText => delete(),
        Word::Unfold => menu_unfold(),
        Word::SelectAll => menu_select_all(),
        Word::Quote => quote(),

        Word::Ctrl => key_ctrl(),
        Word::Alt => key_alt(),
        Word::Shift => key_shift(),
        Word::Enter => key_enter(),
        Word::Backspace => key_backspace(),
        Word::Delete => key_delete(),
        Word::Escape => key_escape(),
        Word::Tab => key_tab(),
        Word::Space => key_space(),
        Word::PageUp => key_page_up(),
        Word::PageDown => key_page_down(),
        Word::Home => key_home(),
        Word::End => key_end(),
        Word::Insert => key_insert(),
        Word::Menu => key_menu(),
        Word::Back => key_back(),
        Word::Forward => key_forward(),
    }
}

/// A plan window, by the name its provider gives it (`five_hour`, `seven_day`, `300_minutes`).
pub fn window_label(name: &str) -> String {
    window_label_in(lang::current(), name)
}

fn window_label_in(l: Lang, name: &str) -> String {
    let fr = l == Lang::Fr;
    let text = match name {
        "five_hour" => "5 h",
        "seven_day" if fr => "7 jours",
        "seven_day" => "7 days",
        "seven_day_opus" if fr => "7 jours, Opus",
        "seven_day_opus" => "7 days, Opus",
        "seven_day_sonnet" if fr => "7 jours, Sonnet",
        "seven_day_sonnet" => "7 days, Sonnet",
        "five_hour_gemini" => "5 h, Gemini",
        "seven_day_gemini" if fr => "7 jours, Gemini",
        "seven_day_gemini" => "7 days, Gemini",
        "five_hour_3p" if fr => "5 h, Claude et GPT",
        "five_hour_3p" => "5 h, Claude and GPT",
        "seven_day_3p" if fr => "7 jours, Claude et GPT",
        "seven_day_3p" => "7 days, Claude and GPT",
        "seven_day_overage_included" if fr => "7 jours, ce modèle",
        "seven_day_overage_included" => "7 days, this model",
        "overage" if fr => "Usage en plus",
        "overage" => "Extra usage",
        "limit" if fr => "Limite",
        "limit" => "Limit",
        _ => {
            return match name
                .strip_suffix("_minutes")
                .and_then(|m| m.parse::<i64>().ok())
            {
                Some(minutes) => duration_in(l, minutes * 60_000),
                None => name.replace('_', " "),
            };
        }
    };
    text.to_string()
}

/// A subscription's name as its provider spells it (`max`, `pro`), as a name: "Max".
pub fn plan_label(plan: &str) -> String {
    alpaa_engine::providers::said::plan(plan)
}

/// The commit field's placeholder, with the platform's own modifier.
pub fn git_commit_placeholder() -> &'static str {
    match (lang::current(), cfg!(target_os = "macos")) {
        (Lang::Fr, true) => "Message du commit (⌘+Entrée)",
        (Lang::Fr, false) => "Message du commit (Ctrl+Entrée)",
        (Lang::En, true) => "Commit message (⌘+Enter)",
        (Lang::En, false) => "Commit message (Ctrl+Enter)",
    }
}

/// "1 commit to push", "3 commits to push".
pub fn git_ahead(n: u32) -> String {
    match (lang::current(), n) {
        (Lang::Fr, 1) => "1 commit à pousser".to_string(),
        (Lang::Fr, n) => format!("{n} commits à pousser"),
        (Lang::En, 1) => "1 commit to push".to_string(),
        (Lang::En, n) => format!("{n} commits to push"),
    }
}

pub fn git_behind(n: u32) -> String {
    match (lang::current(), n) {
        (Lang::Fr, 1) => "1 commit à récupérer".to_string(),
        (Lang::Fr, n) => format!("{n} commits à récupérer"),
        (Lang::En, 1) => "1 commit to pull".to_string(),
        (Lang::En, n) => format!("{n} commits to pull"),
    }
}

pub fn git_changed(n: usize) -> String {
    match (lang::current(), n) {
        (Lang::Fr, 1) => "1 fichier modifié".to_string(),
        (Lang::Fr, n) => format!("{n} fichiers modifiés"),
        (Lang::En, 1) => "1 file changed".to_string(),
        (Lang::En, n) => format!("{n} files changed"),
    }
}

/// What is left to do in a repository, the parts at zero left out.
pub fn git_summary(changes: usize, behind: u32, ahead: u32) -> String {
    let mut parts = Vec::new();
    if changes > 0 {
        parts.push(git_changed(changes));
    }
    if behind > 0 {
        parts.push(git_behind(behind));
    }
    if ahead > 0 {
        parts.push(git_ahead(ahead));
    }
    if parts.is_empty() {
        git_nothing_pending().to_string()
    } else {
        parts.join(", ")
    }
}

pub fn git_staged_only(n: usize) -> String {
    match (lang::current(), n) {
        (Lang::Fr, 1) => "Seul le fichier indexé partira.".to_string(),
        (Lang::Fr, n) => format!("Seuls les {n} fichiers indexés partiront."),
        (Lang::En, 1) => "Only the staged file will go.".to_string(),
        (Lang::En, n) => format!("Only the {n} staged files will go."),
    }
}

/// A number with the language's decimals: `1,5` in French, `1.5` in English.
fn decimal_in(l: Lang, x: f64, digits: usize) -> String {
    let text = format!("{x:.digits$}");
    match l {
        Lang::Fr => text.replace('.', ","),
        Lang::En => text,
    }
}

/// A size in bytes, as people read it.
pub fn bytes(n: u64) -> String {
    bytes_in(lang::current(), n)
}

fn bytes_in(l: Lang, n: u64) -> String {
    let units = match l {
        Lang::Fr => ["o", "Ko", "Mo", "Go"],
        Lang::En => ["B", "KB", "MB", "GB"],
    };
    match n {
        0..1_000 => format!("{n} {}", units[0]),
        1_000..1_000_000 => format!("{} {}", decimal_in(l, n as f64 / 1e3, 1), units[1]),
        1_000_000..1_000_000_000 => format!("{} {}", decimal_in(l, n as f64 / 1e6, 1), units[2]),
        _ => format!("{} {}", decimal_in(l, n as f64 / 1e9, 1), units[3]),
    }
}

/// A whole number with the language's grouping of thousands: `188 233` in French (a space that
/// never breaks), `188,233` in English.
pub fn count(n: u64) -> String {
    count_in(lang::current(), n)
}

fn count_in(l: Lang, n: u64) -> String {
    let sep = match l {
        Lang::Fr => '\u{a0}',
        Lang::En => ',',
    };
    let digits = n.to_string();
    // Built once per number: its digits and a separator every three from the right.
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 * 2);
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// A count of tokens, as people read it: `840`, `12,5 k`, `3,1 M`.
pub fn tokens(n: u64) -> String {
    tokens_in(lang::current(), n)
}

fn tokens_in(l: Lang, n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{} k", decimal_in(l, n as f64 / 1e3, 1)),
        _ => format!("{} M", decimal_in(l, n as f64 / 1e6, 1)),
    }
}

/// A cost in micro-dollars, formatted by the engine (`tally::said::dollars_in`).
pub fn dollars(micros: u64) -> String {
    dollars_in(lang::current(), micros)
}

fn dollars_in(l: Lang, micros: u64) -> String {
    alpaa_engine::tally::said::dollars_in(l, micros)
}

/// A wait, the way one says it: "3 min", "2 h 10", "4 j 6 h" (minutes rounded up: never
/// "0 min" for a wait under a minute).
pub fn duration(ms: i64) -> String {
    duration_in(lang::current(), ms)
}

fn duration_in(l: Lang, ms: i64) -> String {
    let min = (ms.max(0) + 59_999) / 60_000;
    let (d, h, m) = (min / 1440, min % 1440 / 60, min % 60);
    let day = match l {
        Lang::Fr => "j",
        Lang::En => "d",
    };
    match (d, h, m, l) {
        (0, 0, m, _) => format!("{m} min"),
        (0, h, 0, _) => format!("{h} h"),
        (0, h, m, Lang::Fr) => format!("{h} h {m:02}"),
        (0, h, m, Lang::En) => format!("{h} h {m:02} min"),
        (d, 0, _, _) => format!("{d} {day}"),
        (d, h, _, _) => format!("{d} {day} {h} h"),
    }
}

/// The disk's maintenance since the start, on one line: what it recompressed and freed, what it
/// left as it was, with why, what the conversations keep as it is, and the search index.
pub fn cleanup_line(r: &alpaa_engine::cleanup::CleanupReport) -> String {
    let mut line = cleanup_done_line(r);
    if r.later > 0 {
        line.push_str(&cleanup_later().replace("{later}", &bytes(r.later)));
    }
    let (sealed, raw) = r.kept_total();
    if sealed + raw > 0 {
        line.push_str(
            &cleanup_kept()
                .replace("{sealed}", &bytes(sealed))
                .replace("{raw}", &bytes(raw)),
        );
    }
    if r.index_bytes > 0 {
        line.push_str(&cleanup_index().replace("{size}", &bytes(r.index_bytes)));
        if r.index_freed > 0 {
            line.push_str(&cleanup_index_freed().replace("{freed}", &bytes(r.index_freed)));
        }
    }
    line
}

/// What was recompressed and freed, and what was left as it was, with why.
fn cleanup_done_line(r: &alpaa_engine::cleanup::CleanupReport) -> String {
    if r.sealed == 0 && r.failed == 0 {
        return cleanup_nothing().to_string();
    }
    let done = if r.sealed == 1 {
        cleanup_done_one()
    } else {
        cleanup_done()
    };
    let mut line = done
        .replace("{n}", &r.sealed.to_string())
        .replace("{freed}", &bytes(r.freed));
    if r.failed > 0 {
        line.push_str(
            &cleanup_failed()
                .replace("{k}", &r.failed.to_string())
                .replace("{why}", &clean(r.last_failure().unwrap_or(""))),
        );
    }
    line
}

/// How long `duration(ms)` keeps its text: the label is drawn again then, not on a beat. None
/// once the time is up (the text no longer changes).
pub fn duration_changes_in(ms: i64) -> Option<i64> {
    changes_in(lang::current(), ms)
}

fn changes_in(l: Lang, ms: i64) -> Option<i64> {
    if ms <= 0 {
        return None;
    }
    // The text depends on the minutes left, rounded up: it can only change as a whole minute is
    // crossed, and the first crossing whose text differs is the change.
    let now = duration_in(l, ms);
    let min = (ms + 59_999) / 60_000;
    (0..min)
        .rev()
        .map(|k| k * 60_000)
        .find(|at| duration_in(l, *at) != now)
        .map(|at| ms - at)
}

/// Words shown as they came (a provider's, the system's), without the separators banned from
/// the interface (AGENTS.md §4): `alpaa_engine::words::plain`.
pub fn clean(text: &str) -> String {
    alpaa_engine::words::plain(text)
}

pub use alpaa_engine::marks::switch_why;

#[cfg(test)]
pub(crate) mod tests;
