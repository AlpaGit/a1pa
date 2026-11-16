//! Where the context goes, in words: the same in every front end (AGENTS.md §9: both
//! languages).

use super::{Call, Part, Rate, SkillShare, Spread};
use crate::lang::{Lang, current};
use crate::tally::said::tokens;

/// The texts, as functions in the interface's language, and the same table by name.
macro_rules! words {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match current() {
                    Lang::Fr => $fr,
                    Lang::En => $en,
                }
            }
        )*

        /// Every text by name, in French and in English, for the phone's page (`phone::web`).
        pub const TEXTS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

words! {
    /// The section's title, in the inspector and the terminal's dialog.
    title { fr: "Où part le contexte", en: "Where the context goes" }
    last_turn { fr: "Dernier tour", en: "Last turn" }
    /// The column of a call that is no turn.
    last_call { fr: "Dernier appel", en: "Last call" }
    on_average { fr: "En moyenne", en: "On average" }
    /// The column of each part's bytes, exact where the tokens are weighed.
    bytes_head { fr: "Octets", en: "Bytes" }
    call_turn { fr: "Tours", en: "Turns" }
    call_compaction { fr: "Compactions", en: "Compactions" }
    call_title { fr: "Titres", en: "Titles" }
    call_commit { fr: "Messages de commit", en: "Commit messages" }
    call_side { fr: "Questions à côté", en: "Side questions" }
    call_review { fr: "Relectures de l'objectif", en: "Goal reviews" }
    call_resolve { fr: "Conflits résolus", en: "Conflicts resolved" }
    call_summary { fr: "Résumés de l'historique", en: "History summaries" }
    part_system { fr: "Prompt système", en: "System prompt" }
    part_skills { fr: "Skills", en: "Skills" }
    part_tools { fr: "Outils", en: "Tools" }
    part_memory { fr: "Mémoire", en: "Memory" }
    part_state { fr: "État du tour", en: "Turn's state" }
    part_messages { fr: "Messages", en: "Messages" }
    part_files { fr: "Fichiers joints", en: "Attached files" }
    part_instructions { fr: "Fichiers d'instructions", en: "Instruction files" }
    part_agent { fr: "Autre, ajouté par le CLI", en: "Other, added by the CLI" }
    part_task { fr: "Consigne", en: "Task" }
    part_source { fr: "À résumer", en: "To summarize" }
    part_rules { fr: "Règles du dépôt", en: "Repository's rules" }
    part_subjects { fr: "Derniers commits", en: "Latest commits" }
    part_changes { fr: "Changements", en: "Changes" }
    /// The room left in the model's window.
    free { fr: "Place restante", en: "Room left" }
    /// The view's lines of one level: of one message each, or of `n`.
    level_one { fr: "lignes d'un message", en: "lines of one message" }
    level { fr: "lignes de {n} messages", en: "lines of {n} messages" }
    /// Under the table: what was counted, read from the cache and written to it.
    counted {
        fr: "Compté par le fournisseur : {all}, dont {read} lus depuis le cache et {wrote} écrits.",
        en: "Counted by the provider: {all}, {read} of it read from the cache and {wrote} written to it.",
    }
    /// The same from a provider that writes nothing to its cache (or does not say it does).
    counted_read {
        fr: "Compté par le fournisseur : {all}, dont {read} lus depuis le cache.",
        en: "Counted by the provider: {all}, {read} of it read from the cache.",
    }
    /// After the count, where no part holds what it adds: the estimate beside it.
    weighed_was { fr: "Estimé avant l'envoi : {n}.", en: "Weighed before sending: {n}." }
    /// The call's own tool steps, on top of the first request.
    steps { fr: "Étapes de l'appel : {n} de plus.", en: "The call's steps: {n} more." }
    last_context {
        fr: "Contexte de la dernière requête : {n}.",
        en: "Last request's context: {n}.",
    }
    first_context {
        fr: "Contexte de la première requête : {n}.",
        en: "First request's context: {n}.",
    }
    main_traffic { fr: "Fil principal : {traffic}", en: "Main thread: {traffic}" }
    reported_only {
        fr: "Les appels internes du CLI peuvent être partiellement mesurés après une reprise ou une interruption.",
        en: "Internal CLI calls may be partially measured after resuming or interruption.",
    }
    incomplete_output {
        fr: "Requêtes dont la sortie est partiellement mesurée : {n}.",
        en: "Requests with partially measured output: {n}.",
    }
    traffic {
        fr: "{requests} requêtes observées : {input} tokens entrants neufs, {read} lus depuis le cache ({percent} % des entrées), {write} écrits, {output} sortants. Pic de contexte : {peak}.",
        en: "{requests} observed requests: {input} fresh input tokens, {read} cache reads ({percent}% of input), {write} cache writes, {output} output. Peak context: {peak}.",
    }
    /// Before a count: the weights are estimates.
    estimated { fr: "Estimé avant l'envoi.", en: "Weighed before sending." }
    /// The rate the bytes were made tokens at: the start, or learned on the model's counts.
    rate_start {
        fr: "Tokens estimés à {n} octets le token.",
        en: "Tokens weighed at {n} bytes a token.",
    }
    rate_learned {
        fr: "Tokens estimés à {n} octets le token, appris sur ce modèle.",
        en: "Tokens weighed at {n} bytes a token, learned on this model.",
    }
    /// Nothing to show yet.
    nothing {
        fr: "Rien encore : la répartition se lit au prochain tour.",
        en: "Nothing yet: the split shows from the next turn.",
    }
    /// The one line over the gauge.
    line {
        fr: "Contexte : {used} sur {window}, mémoire {memory}, messages {messages}",
        en: "Context: {used} of {window}, memory {memory}, messages {messages}",
    }
    /// The same without a known window.
    line_no_window {
        fr: "Contexte : {used}, mémoire {memory}, messages {messages}",
        en: "Context: {used}, memory {memory}, messages {messages}",
    }
    /// The same without a view of the memory (Smart-Compact off: the history is in the messages).
    line_no_memory {
        fr: "Contexte : {used} sur {window}, messages {messages}",
        en: "Context: {used} of {window}, messages {messages}",
    }
    line_no_memory_no_window {
        fr: "Contexte : {used}, messages {messages}",
        en: "Context: {used}, messages {messages}",
    }
    /// The action of item 40 beside the instruction files.
    optimize { fr: "Optimiser", en: "Optimize" }
    /// A skill under the skills: given whole, or named with its description.
    skill_whole { fr: "{name}, entier", en: "{name}, whole" }
    skill_named { fr: "{name}, nommé", en: "{name}, named" }
    /// An instruction file with its share of the context.
    file_share { fr: "{name} ({p} %)", en: "{name} ({p}%)" }
}

/// The parts in the order a request carries them, as every front end lists them.
pub const ORDER: [Part; 14] = [
    Part::System,
    Part::Skills,
    Part::Tools,
    Part::Instructions,
    Part::Agent,
    Part::Rules,
    Part::Subjects,
    Part::Memory,
    Part::State,
    Part::Messages,
    Part::Files,
    Part::Changes,
    Part::Source,
    Part::Task,
];

/// A part's step of the theme's five-step ramp (`Palette::parts`, strongest first), the same in
/// every front end: the memory, what is read whole (the messages, the source, the changes), what
/// the agent's CLI loads, what else it adds, a1pa's own prompt, tools and asks. Five steps for
/// fourteen parts: the rows name each.
pub fn step(p: Part) -> usize {
    match p {
        Part::Memory => 0,
        Part::Messages | Part::Files | Part::Source | Part::Changes => 1,
        Part::Instructions | Part::Rules => 2,
        Part::Agent | Part::Subjects => 3,
        Part::System | Part::Skills | Part::Tools | Part::State | Part::Task => 4,
    }
}

/// A part's name.
pub fn part(p: Part) -> &'static str {
    match p {
        Part::System => part_system(),
        Part::Skills => part_skills(),
        Part::Tools => part_tools(),
        Part::Memory => part_memory(),
        Part::State => part_state(),
        Part::Messages => part_messages(),
        Part::Files => part_files(),
        Part::Instructions => part_instructions(),
        Part::Agent => part_agent(),
        Part::Task => part_task(),
        Part::Source => part_source(),
        Part::Rules => part_rules(),
        Part::Subjects => part_subjects(),
        Part::Changes => part_changes(),
    }
}

/// A kind of call's name, for the choice between them.
pub fn call(c: Call) -> &'static str {
    match c {
        Call::Turn => call_turn(),
        Call::Compaction => call_compaction(),
        Call::Title => call_title(),
        Call::Commit => call_commit(),
        Call::Side => call_side(),
        Call::Review => call_review(),
        Call::Resolve => call_resolve(),
        Call::Summary => call_summary(),
    }
}

/// The column of the last call's tokens.
pub fn last(c: Call) -> &'static str {
    match c {
        Call::Turn => last_turn(),
        _ => last_call(),
    }
}

/// The view's lines of `level`, in words.
pub fn level_name(l: u8) -> String {
    if l == 0 {
        return level_one().to_string();
    }
    // Allocated: a short label, drawn where it is made.
    level().replace("{n}", &(1u64 << l.min(63)).to_string())
}

/// The context in tokens: counted when the provider counted it, else weighed.
pub fn used(s: &Spread) -> u64 {
    s.counted.as_ref().map_or(s.weighed(), |c| c.first)
}

/// The one line said over the gauge.
pub fn summary(s: &Spread) -> String {
    let text = match (s.window > 0, s.tokens_of(Part::Memory) > 0) {
        (true, true) => line(),
        (false, true) => line_no_window(),
        (true, false) => line_no_memory(),
        (false, false) => line_no_memory_no_window(),
    };
    // Allocated: the line, made where it is drawn.
    text.replace("{window}", &tokens(s.window))
        .replace("{used}", &tokens(used(s)))
        .replace("{memory}", &tokens(s.tokens_of(Part::Memory)))
        .replace("{messages}", &tokens(s.tokens_of(Part::Messages)))
}

/// A skill's row, in words.
pub fn skill(s: &SkillShare) -> String {
    let text = if s.whole {
        skill_whole()
    } else {
        skill_named()
    };
    // Allocated: a short label, drawn where it is made.
    text.replace("{name}", &s.name)
}

/// An instruction file's row: its name and its share of the context used, when it has one.
pub fn file(name: &str, tokens: u64, s: &Spread) -> String {
    let used = used(s);
    if used == 0 {
        return name.to_string();
    }
    let p = (tokens * 100).div_ceil(used).min(100);
    // Allocated: a short label, drawn where it is made.
    file_share()
        .replace("{name}", name)
        .replace("{p}", &p.to_string())
}

/// A rate in bytes a token, one decimal, in the language's way: `3,3` in French.
fn rate_figure(r: Rate) -> String {
    // Allocated: a short figure, made where it is said.
    let text = format!("{:.1}", f64::from(r.centi) / 100.0);
    match current() {
        Lang::Fr => text.replace('.', ","),
        Lang::En => text,
    }
}

/// The line under the table: what the provider counted (else that the figures are estimates),
/// then the rate the bytes were made tokens at.
pub fn under(s: &Spread) -> String {
    // Allocated: the line, made where it is drawn.
    let mut line = match s.counted.as_ref() {
        None => estimated().to_string(),
        Some(c) => {
            // Nothing written to the cache said as nothing: a provider that never writes it
            // (an implicit cache) would read as one that wrote none.
            let said = if c.wrote > 0 {
                counted()
            } else {
                counted_read()
            };
            let mut line = said
                .replace("{all}", &tokens(c.first))
                .replace("{read}", &tokens(c.read))
                .replace("{wrote}", &tokens(c.wrote));
            if c.last > c.first {
                line.push(' ');
                line.push_str(&steps().replace("{n}", &tokens(c.last - c.first)));
            }
            line.push(' ');
            line.push_str(&last_context().replace("{n}", &tokens(c.last)));
            if let Some(t) = c.traffic.as_deref() {
                line.push(' ');
                line.push_str(&main_traffic().replace("{traffic}", &traffic_line(*t)));
            }
            if c.reported_only {
                line.push(' ');
                line.push_str(reported_only());
            }
            if s.tokens_of(Part::Agent) == 0 {
                line.push(' ');
                line.push_str(&weighed_was().replace("{n}", &tokens(s.weighed())));
            }
            line
        }
    };
    let rate = if s.rate.learned {
        rate_learned()
    } else {
        rate_start()
    };
    line.push(' ');
    line.push_str(&rate.replace("{n}", &rate_figure(s.rate)));
    line
}

/// Observed volume, distinct from context size and subscription quota. Shared by all views.
pub fn traffic_line(t: alpaa_core::Traffic) -> String {
    let u = t.usage;
    let percent = u
        .cache_read
        .saturating_mul(100)
        .checked_div(u.prefix())
        .unwrap_or(0);
    // Allocated: one diagnostic paragraph, only while the inspector is open.
    let mut line = traffic()
        .replace("{requests}", &t.requests.to_string())
        .replace("{input}", &tokens(u.input))
        .replace("{read}", &tokens(u.cache_read))
        .replace("{percent}", &percent.to_string())
        .replace("{write}", &tokens(u.cache_write))
        .replace("{output}", &tokens(u.output))
        .replace("{peak}", &tokens(t.peak));
    if t.incomplete > 0 {
        line.push(' ');
        line.push_str(&incomplete_output().replace("{n}", &t.incomplete.to_string()));
    }
    line
}
