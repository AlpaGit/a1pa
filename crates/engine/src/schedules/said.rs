//! What the interfaces say of scheduled tasks, in the interface's language: the section of the
//! settings and its fields, a task's line, its actions and the notice after them, why one is
//! not set, a run's title. The same in every interface.

use chrono::NaiveTime;

use super::Schedule;
use super::when::{Days, day_time};
use crate::wake::cadence::Zone as _;

crate::texts! {
    /// The settings' section and the terminal's dialog, which list the wake-ups too, and the
    /// palette's entry that opens them; the tasks' own card in it.
    schedules_title { fr: "Tâches planifiées et réveils", en: "Scheduled tasks and wake-ups" }
    schedules_tasks { fr: "Tâches planifiées", en: "Scheduled tasks" }
    /// A task an agent scheduled: its conversation, opened.
    schedule_open_owner { fr: "Ouvrir la conversation qui l'a planifiée", en: "Open the chat that scheduled it" }
    schedules_empty {
        fr: "Une tâche planifiée ouvre une conversation neuve à son heure, avec sa consigne : un tri des issues chaque matin, un point chaque vendredi. Chaque passage se lit et se continue comme une autre conversation.",
        en: "A scheduled task opens a new chat at its time, with its instruction: the issues sorted each morning, a summary each Friday. Each run reads and goes on like any other chat."
    }
    schedule_new { fr: "Nouvelle tâche planifiée", en: "New scheduled task" }
    schedule_default_name { fr: "Tâche planifiée", en: "Scheduled task" }
    /// A new task's time, as its field shows it.
    schedule_default_when { fr: "chaque jour à 9h", en: "every day at 9:00" }
    /// How to set one, where there is none (the terminal's dialog).
    schedule_example { fr: "/planifier chaque jour à 9h trie les issues ouvertes", en: "/schedule every day at 9:00 sort the open issues" }
    /// Its row opened or closed in place, and the palette's entry that opens it.
    schedule_open { fr: "Ouvrir la tâche", en: "Open the task" }
    schedule_close { fr: "Fermer la tâche", en: "Close the task" }
    /// The menu of usual times, which fills its field.
    schedule_when_presets { fr: "Heures habituelles", en: "Usual times" }
    /// Its fields' hints.
    schedule_name_hint { fr: "Nom de la tâche", en: "Task name" }
    schedule_when_hint {
        fr: "Quand : chaque jour à 9h, en semaine à 8h, toutes les 2 h, 10 fois, jusqu'au 31/12",
        en: "When: every day at 9:00, weekdays at 8am, every 2 hours, 10 times, until 2026-12-31"
    }
    schedule_text_hint { fr: "Consigne : ce que chaque passage doit faire", en: "Instruction: what each run should do" }
    /// Why one is not set, or does not run.
    schedule_bad_when {
        fr: "Écris quand elle part : chaque jour à 9h, en semaine à 8h, chaque lundi à 9h, toutes les 10 min, ou une ligne cron de cinq champs.",
        en: "Write when it runs: every day at 9:00, weekdays at 8am, every monday at 9:00, every 10 min, or a cron line of five fields."
    }
    schedule_never { fr: "Cette tâche ne partirait jamais.", en: "That task would never run." }
    schedule_no_text { fr: "Écris la consigne de chaque passage.", en: "Write each run's instruction." }
    schedule_capacity_refused {
        fr: "Le passage de « {name} » n'est pas parti : la limite de sous-agents est atteinte. Rien n'a été mis en attente.",
        en: "The run of “{name}” did not start: the subagent limit is reached. Nothing was queued."
    }
    /// Its line: when it runs, and its state.
    schedule_next { fr: "prochain passage {at}", en: "next run {at}" }
    schedule_paused { fr: "en pause", en: "paused" }
    schedule_ended { fr: "terminée", en: "ended" }
    schedule_waits_text { fr: "attend sa consigne", en: "waits for its instruction" }
    schedule_until { fr: ", jusqu'au {at}", en: ", until {at}" }
    schedule_late { fr: "dernier passage manqué pendant la fermeture, parti à la réouverture", en: "last run missed while a1pa was closed, run when it opened" }
    schedule_by { fr: "planifiée par « {title} »", en: "scheduled by “{title}”" }
    schedule_owner_gone { fr: "attend que la conversation qui l'a planifiée revienne de la corbeille", en: "waits for the chat that scheduled it to come back from the trash" }
    /// A time of the day, said back.
    schedule_daily { fr: "chaque jour à {t}", en: "every day at {t}" }
    schedule_weekdays { fr: "du lundi au vendredi à {t}", en: "weekdays at {t}" }
    schedule_weekly { fr: "chaque {day} à {t}", en: "every {day} at {t}" }
    /// Its actions, and the notices after them.
    schedule_run_now { fr: "Lancer maintenant", en: "Run now" }
    schedule_pause { fr: "Mettre en pause", en: "Pause" }
    schedule_resume { fr: "Reprendre", en: "Resume" }
    schedule_remove { fr: "Retirer la tâche", en: "Remove the task" }
    schedule_removed { fr: "Tâche planifiée retirée", en: "Scheduled task removed" }
    schedule_started { fr: "Passage lancé : {title}", en: "Run started: {title}" }
    schedule_set { fr: "Tâche planifiée : {name}, {when}", en: "Task scheduled: {name}, {when}" }
    /// Its choices.
    schedule_settle { fr: "Ranger chaque passage quand il a fini", en: "Put each run away when it is done" }
    schedule_settle_on { fr: "Actif", en: "On" }
    schedule_settle_off { fr: "Coupé", en: "Off" }
    schedules_removed_many { fr: "{n} tâches planifiées retirées", en: "{n} scheduled tasks removed" }
    schedule_folder_none { fr: "Sans dossier", en: "No folder" }
    schedule_folder_pick { fr: "Choisir un dossier", en: "Choose a folder" }
    schedule_folder_clear { fr: "Travailler sans dossier", en: "Work without a folder" }
    schedule_model_default { fr: "Le modèle des nouvelles conversations", en: "New chats' model" }
    schedule_mode_default { fr: "Mode des réglages", en: "Settings' mode" }
    /// Its runs.
    schedule_runs { fr: "Passages", en: "Runs" }
    schedule_no_runs { fr: "Aucun passage pour l'instant.", en: "No run yet." }
    schedule_older_runs { fr: "{n} plus anciens dans la liste", en: "{n} older ones in the list" }
    schedule_open_run { fr: "Ouvrir le dernier passage", en: "Open the latest run" }
    /// The palette's entries for a task named `{name}`.
    schedule_entry_run { fr: "Lancer maintenant : {name}", en: "Run now: {name}" }
    schedule_entry_pause { fr: "Mettre en pause : {name}", en: "Pause: {name}" }
    schedule_entry_resume { fr: "Reprendre : {name}", en: "Resume: {name}" }
    schedule_entry_remove { fr: "Retirer la tâche planifiée : {name}", en: "Remove the scheduled task: {name}" }
    schedule_entry_edit { fr: "Modifier la tâche planifiée : {name}", en: "Edit the scheduled task: {name}" }
}

/// The days of the week, Sunday first, in the interface's language.
pub(crate) fn day_name(n: usize) -> &'static str {
    const FR: [&str; 7] = [
        "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
    ];
    const EN: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    match crate::lang::current() {
        crate::lang::Lang::Fr => FR[n % 7],
        crate::lang::Lang::En => EN[n % 7],
    }
}

/// A time of the day as the line says it.
fn clock(t: NaiveTime) -> String {
    // Allocated: drawn where it is made.
    t.format("%H:%M").to_string()
}

/// A task's cadence in the interface's words: a time of the day said back, else a wake-up's
/// cadence. Allocated: drawn where it is made.
pub fn every(s: &Schedule) -> String {
    match day_time(&s.every) {
        Some((Days::Every, t)) => schedule_daily().replace("{t}", &clock(t)),
        Some((Days::Weekdays, t)) => schedule_weekdays().replace("{t}", &clock(t)),
        Some((Days::One(d), t)) => schedule_weekly()
            .replace("{day}", day_name(d))
            .replace("{t}", &clock(t)),
        None => crate::wake::said::every(&s.every),
    }
}

/// A moment as a task's line says it: its time today, else its date and time.
pub fn moment(at: i64) -> String {
    crate::wake::said::moment(at)
}

/// A day as an end says it.
fn day(at: i64) -> String {
    let t = crate::wake::cadence::System.local(at);
    // Allocated: drawn where it is made.
    t.format("%d/%m").to_string()
}

/// Whose a task is, as its line says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner<'a> {
    /// The user's own.
    User,
    /// Scheduled by the conversation titled so.
    Chat(&'a str),
    /// Scheduled by a conversation that is in the trash or gone: it runs once it is back.
    Gone,
}

/// The usual times the field's menu offers, in the interface's words (each reads, tested).
pub fn usual_times() -> [&'static str; 5] {
    match crate::lang::current() {
        crate::lang::Lang::Fr => [
            "toutes les heures",
            "chaque jour à 9h",
            "en semaine à 9h",
            "chaque lundi à 9h",
            "chaque vendredi à 17h",
        ],
        crate::lang::Lang::En => [
            "every hour",
            "every day at 9:00",
            "weekdays at 9:00",
            "every monday at 9:00",
            "every friday at 17:00",
        ],
    }
}

/// Task `s`'s line: its state first (its next run, paused, ended, waiting; a narrow row cuts the
/// end), then its times and its end, whose it is, and a run missed while a1pa was closed.
/// Allocated: drawn where it is made.
pub fn line(s: &Schedule, owner: Owner<'_>) -> String {
    let mut out = match (s.text.trim().is_empty(), owner, s.paused, s.next) {
        (true, ..) => schedule_waits_text().to_string(),
        (_, Owner::Gone, ..) => schedule_owner_gone().to_string(),
        (_, _, true, _) => schedule_paused().to_string(),
        (_, _, _, None) => schedule_ended().to_string(),
        (_, _, _, Some(at)) => schedule_next().replace("{at}", &moment(at)),
    };
    out.push_str(", ");
    out.push_str(&every(s));
    if let Some(n) = s.left {
        out.push_str(&match n {
            1 => crate::wake::said::wake_last().to_string(),
            n => crate::wake::said::wake_runs().replace("{n}", &n.to_string()),
        });
    }
    if let Some(u) = s.until {
        out.push_str(&schedule_until().replace("{at}", &day(u)));
    }
    if let Owner::Chat(title) = owner {
        out.push_str(", ");
        out.push_str(&schedule_by().replace("{title}", title));
    }
    if s.late {
        out.push_str(", ");
        out.push_str(schedule_late());
    }
    out
}

/// A run's title: its task's name and when it ran, in the interface's words.
pub fn run_title(name: &str, at: i64) -> String {
    use chrono::Datelike as _;
    let t = crate::wake::cadence::System.local(at);
    let month = crate::tally::said::month_short(t.month0());
    // Allocated: the title, kept in the run's meta.
    match crate::lang::current() {
        crate::lang::Lang::Fr => format!("{name}, {} {month} {}", t.day(), t.format("%H:%M")),
        crate::lang::Lang::En => format!("{name}, {month} {} {}", t.day(), t.format("%H:%M")),
    }
}

/// Why a task's "when" is refused.
pub fn refused(why: &super::Refused) -> &'static str {
    match why {
        super::Refused::When => schedule_bad_when(),
        super::Refused::Never => schedule_never(),
        super::Refused::NoText => schedule_no_text(),
    }
}
