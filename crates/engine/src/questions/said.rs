//! What the interfaces say of questions, in the interface's language (AGENTS.md §9), the same in
//! every interface: the block of cards and its parts, and the user's message that carried their
//! answers, read back from its logged English (`read`) and shown in the interface's words.

use alpaa_core::Kind;

use super::prompt::{ANSWERS, CHANGED, GO_ON, OWN};

/// The texts of questions, as functions in the interface's language, and the same table by name
/// for the phone's page (`phone::web`).
macro_rules! words {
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

words! {
    /// The block's title: `{n}` questions wait for an answer.
    decisions_title { fr: "Décisions ({n})", en: "Decisions ({n})" }
    /// The block's title once every question is answered (some on their own).
    decisions_done { fr: "Décisions", en: "Decisions" }
    decisions_recommended { fr: "Recommandé", en: "Recommended" }
    /// A question the agent waits for before an action.
    decisions_blocks { fr: "L'agent attend ta réponse", en: "The agent waits for your answer" }
    decisions_other { fr: "Autre…", en: "Other…" }
    decisions_own_hint { fr: "Ta réponse", en: "Your answer" }
    /// The button that sends a free answer, and confirms several choices.
    decisions_answer { fr: "Répondre", en: "Answer" }
    decisions_accept_all { fr: "Tout accepter", en: "Accept all" }
    decisions_auto { fr: "Décisions auto", en: "Auto decisions" }
    decisions_auto_tip {
        fr: "Prendre tout de suite le choix recommandé de chaque question, que tu peux toujours changer",
        en: "Take each question's recommended choice at once, which you can always change",
    }
    /// A question answered on its own: `{answer}`, the choice taken.
    decisions_taken { fr: "Pris tout seul : {answer} (recommandé)", en: "Taken on its own: {answer} (recommended)" }
    /// A question answered by the user, while others still wait.
    decisions_chosen { fr: "Choisi : {answer}", en: "Chosen: {answer}" }
    decisions_change { fr: "Changer", en: "Change" }
    /// Writes the answer as a rule in the instructions file the agent reads.
    decisions_always { fr: "Toujours", en: "Always" }
    /// The palette: "Always" on an answered question.
    decisions_always_entry { fr: "Toujours : {question}", en: "Always: {question}" }
    decisions_always_tip {
        fr: "Écrire ce choix dans le fichier d'instructions que lit l'agent, pour qu'il ne le redemande pas",
        en: "Write this choice in the instructions file the agent reads, so it does not ask again",
    }
    decisions_always_done { fr: "Écrit dans {file}", en: "Written in {file}" }
    decisions_always_many { fr: "{n} choix écrits", en: "{n} choices written" }
    decisions_always_there { fr: "Déjà dans {file}", en: "Already in {file}" }
    decisions_always_failed { fr: "{file} n'a pas pu être écrit : {why}", en: "{file} could not be written: {why}" }
    decisions_always_not_text { fr: "{file} n'est pas du texte : rien n'y est écrit", en: "{file} is not text: nothing is written in it" }
    /// The undo found the rule gone (the user changed the file meanwhile).
    decisions_always_gone { fr: "La règle n'était plus dans le fichier", en: "The rule was no longer in the file" }
    /// A secret answer, as the screen shows it.
    decisions_hidden { fr: "réponse masquée", en: "hidden answer" }
    /// What the agent does while a question that does not block waits (what `ask` told it).
    decisions_meanwhile_apply { fr: "En attendant, l'agent applique : {choice}", en: "Meanwhile, the agent goes with: {choice}" }
    decisions_meanwhile_on { fr: "En attendant, l'agent continue ce qui n'en dépend pas", en: "Meanwhile, the agent goes on with what does not depend on it" }
    /// The chip that has the agent go on with the next step it said.
    decisions_continue { fr: "Continuer : {next}", en: "Continue: {next}" }
    /// The user's message that carried their answers, as the thread shows it.
    decisions_your_answers { fr: "Tes réponses", en: "Your answers" }
    decisions_in_your_words { fr: "avec tes mots", en: "in your words" }
    decisions_instead { fr: "au lieu de {was}", en: "instead of {was}" }
    /// The palette and the settings.
    decisions_auto_on { fr: "Décisions auto : activer pour cette conversation", en: "Auto decisions: turn on for this conversation" }
    decisions_auto_off { fr: "Décisions auto : couper pour cette conversation", en: "Auto decisions: turn off for this conversation" }
    decisions_accept_entry { fr: "Accepter les recommandations", en: "Accept the recommendations" }
    decisions_answer_entry { fr: "Répondre aux décisions", en: "Answer the decisions" }
    /// The terminal's card under the thread: how to reach the questions.
    decisions_reach { fr: "Tab : répondre", en: "Tab: answer" }
    /// The terminal dialog's keys: Space picks one more choice of a question that takes several.
    decisions_key_space { fr: "Espace", en: "Space" }
    decisions_hint_space { fr: "plusieurs", en: "several" }
    /// The Auto mode's row in the terminal: `{state}` is on or off.
    decisions_auto_is { fr: "Décisions auto : {state}", en: "Auto decisions: {state}" }
    decisions_on { fr: "actif", en: "on" }
    decisions_off { fr: "coupé", en: "off" }
    /// A palette entry: a question waiting in conversation `{title}`.
    decisions_waiting_entry { fr: "Question en attente : {question} ({title})", en: "Waiting question: {question} ({title})" }
    decisions_setting { fr: "Décisions auto", en: "Auto decisions" }
    decisions_setting_help {
        fr: "Une question de l'agent qui porte un choix recommandé le reçoit tout de suite, même celle qui engage (publier, supprimer à distance, dépenser), et tu peux toujours le changer. Les demandes d'accord des agents de code suivent leur mode.",
        en: "An agent's question that carries a recommended choice gets it at once, even one that commits (publish, delete remotely, spend), and you can always change it. Coding agents' approval requests follow their mode.",
    }
}

/// Question `q`'s answer as the screen shows it: its words, or that it is hidden (a secret).
pub fn answer_shown(q: &super::Asked) -> String {
    match &q.answer {
        Some(_) if q.question.secret => decisions_hidden().to_string(),
        Some(t) => t.answer.words(&q.question),
        None => String::new(),
    }
}

/// An answered question in one line: the question, then its answer, taken on its own or chosen.
pub fn taken_line(q: &super::Asked) -> String {
    let words = answer_shown(q);
    let line = match q.answer.as_ref().is_some_and(|t| t.auto) {
        true => decisions_taken().replace("{answer}", &words),
        false => decisions_chosen().replace("{answer}", &words),
    };
    // Allocated: the line, once per drawing.
    format!("{} {line}", q.question.text)
}

/// What the agent does while question `q` of set `s` waits, as `ask` told it (`prompt::answer`);
/// None: it waits for the answer (a question that blocks, a CLI's call that holds it).
pub fn meanwhile(s: &super::Set, q: &alpaa_core::Question) -> Option<String> {
    if s.cli || s.from_cli || q.blocks {
        return None;
    }
    Some(match super::prompt::recommended_words(q) {
        Some(words) => decisions_meanwhile_apply().replace("{choice}", &words),
        None => decisions_meanwhile_on().to_string(),
    })
}

/// What came of "Always", in the interface's words.
pub fn always_said(
    written: &Result<super::always::Rule, super::always::Refused>,
) -> Option<String> {
    use super::always::Refused;
    Some(match written {
        Ok(rule) => decisions_always_done().replace("{file}", &rule.file()),
        Err(Refused::Nothing) => return None,
        Err(Refused::There { file }) => decisions_always_there().replace("{file}", file),
        Err(Refused::NotText { file }) => decisions_always_not_text().replace("{file}", file),
        Err(Refused::Io { file, why }) => decisions_always_failed()
            .replace("{file}", file)
            .replace("{why}", why),
    })
}

/// An answer of the user's message, read back: the question, the answer, whether it was the
/// user's own words, and the answer taken on its own it replaced.
// Copy: a few borrowed words, read again by each interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line<'a> {
    pub question: &'a str,
    pub answer: &'a str,
    pub own: bool,
    pub was: Option<&'a str>,
}

/// What a message of a1pa's making says.
// Clone: the borrowed lines, for a test's comparison and an interface that keeps them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said<'a> {
    /// The user's answers to the agent's questions.
    Answers(Vec<Line<'a>>),
    /// The user had the agent go on with its next step.
    GoOn(&'a str),
}

/// What the user's message `text` of kind `kind` says, when a1pa made it from their answers;
/// None: any other message (it shows as it is).
pub fn read(kind: Kind, text: &str) -> Option<Said<'_>> {
    if kind != Kind::User {
        return None;
    }
    if let Some(next) = text.strip_prefix(GO_ON) {
        return (!next.trim().is_empty()).then(|| Said::GoOn(next.trim()));
    }
    let mut rest = text.strip_prefix(ANSWERS)?;
    let mut lines = Vec::new();
    let mut k = 1usize;
    loop {
        // Allocated: the number that starts a paragraph, a few bytes per answer read.
        let head = format!("{k}. ");
        rest = rest.strip_prefix(head.as_str())?;
        let (question, after) = rest.split_once('\n')?;
        // The answer runs to the next paragraph's number (words of the user's may hold blank
        // lines), else to the end.
        let next = format!("\n\n{}. ", k + 1);
        let (answer, more) = match after.find(next.as_str()) {
            Some(at) => (&after[..at], Some(&after[at + 2..])),
            None => (after, None),
        };
        lines.push(line(question, answer));
        match more {
            Some(m) => rest = m,
            None => break,
        }
        k += 1;
    }
    Some(Said::Answers(lines))
}

/// One answer, its own words and the one it replaced told apart.
fn line<'a>(question: &'a str, answer: &'a str) -> Line<'a> {
    let (own, answer) = match answer.strip_prefix(OWN) {
        Some(words) => (true, words),
        None => (false, answer),
    };
    // The head of the note on a changed answer, before its `{was}`.
    let changed = CHANGED.split("{was}").next().unwrap_or(CHANGED);
    let (answer, was) = match answer.rfind(changed) {
        Some(at) if answer.ends_with(')') => (
            &answer[..at],
            Some(&answer[at + changed.len()..answer.len() - 1]),
        ),
        _ => (answer, None),
    };
    Line {
        question,
        answer,
        own,
        was,
    }
}

/// The message as the thread shows it, in Markdown, in the interface's language.
pub fn shown(said: &Said<'_>) -> String {
    told(said, true)
}

/// The same, in plain text: the terminal's card of the user's message.
pub fn plain(said: &Said<'_>) -> String {
    told(said, false)
}

/// `text` as Markdown that reads it as written, on one line: the marks it holds escaped, its
/// lines joined (an answer is one item of the list).
fn literal(text: &str) -> String {
    // Allocated: the escaped words, once per answer drawn.
    let mut out = String::with_capacity(text.len());
    for (k, line) in text.trim().lines().enumerate() {
        if k > 0 {
            out.push(' ');
        }
        for c in line.chars() {
            if matches!(
                c,
                '\\' | '*' | '_' | '`' | '[' | ']' | '<' | '>' | '#' | '~' | '|'
            ) {
                out.push('\\');
            }
            out.push(c);
        }
    }
    out
}

fn told(said: &Said<'_>, strong: bool) -> String {
    let stars = if strong { "**" } else { "" };
    match said {
        Said::GoOn(next) => decisions_continue().replace("{next}", next),
        Said::Answers(lines) => {
            // Allocated: the text shown, once per message drawn.
            let mut out = format!("{stars}{}{stars}\n", decisions_your_answers());
            for l in lines {
                // Allocated: the notes on an answer, a word or two each.
                let mut notes = Vec::new();
                if l.own {
                    notes.push(decisions_in_your_words().to_string());
                }
                if let Some(was) = l.was {
                    notes.push(decisions_instead().replace("{was}", was));
                }
                let notes = match notes.is_empty() {
                    true => String::new(),
                    // Allocated: the notes, once per answer.
                    false => format!(" ({})", notes.join(", ")),
                };
                // A secret is said hidden, as every screen says it.
                let answer = match l.answer == super::prompt::SECRET {
                    true => decisions_hidden(),
                    false => l.answer,
                };
                let (question, answer) = match strong {
                    true => (literal(l.question), literal(answer)),
                    // Allocated: the plain card's words, once per answer.
                    false => (l.question.trim().to_string(), answer.trim().to_string()),
                };
                // Allocated: one line per answer, once per message drawn.
                out.push_str(&format!("\n- {question} {stars}{answer}{stars}{notes}"));
            }
            out
        }
    }
}
