//! What the interfaces say of conversations that launch conversations, in French and in English
//! (AGENTS.md §9), the same in every interface: a report or a message of another conversation in
//! the thread (one quiet line that names who sent it, its words under it), and the line of the
//! child that says who started it. A conversation's own wake-up (`wake`) reads the same way: its
//! name, and its instruction folded under it.

use alpaa_core::Kind;

use super::prompt;

words! {
    /// A child's first message: the task its parent gave it.
    subchat_task { fr: "Tâche de « {title} »", en: "Task from “{title}”" }
    subchat_wrote { fr: "Message de « {title} »", en: "Message from “{title}”" }
    subchat_finished { fr: "« {title} » a fini", en: "“{title}” finished" }
    subchat_silent { fr: "« {title} » a fini, sans réponse", en: "“{title}” finished, without a reply" }
    /// `{why}`: one of the reasons below.
    subchat_failed { fr: "« {title} » s'est arrêtée : {why}", en: "“{title}” stopped: {why}" }
    subchat_waits { fr: "« {title} » attend ton accord", en: "“{title}” waits for your approval" }
    subchat_stopped { fr: "« {title} » a été arrêtée", en: "“{title}” was stopped" }
    /// A conversation's own wake-up came back (`wake`): `{title}` is its name.
    subchat_wake { fr: "Réveil « {title} »", en: "Wake-up “{title}”" }
    /// A post in a room's thread (`rooms`), by the member `{title}`.
    subchat_room { fr: "« {title} » dans le salon", en: "“{title}” in the room" }
    /// A post of the room that names this conversation.
    subchat_mentioned { fr: "« {title} » te parle dans le salon", en: "“{title}” speaks to you in the room" }
    /// The user's words in room `{title}` that name this conversation.
    subchat_user_room { fr: "Ton message dans le salon « {title} »", en: "Your message in the room “{title}”" }
    /// a1pa's reviewer of a turn reported (`review`): `{model}` is the model that reviewed.
    review_done { fr: "Relu par {model}", en: "Reviewed by {model}" }
    review_none { fr: "Relu par {model} : rien à redire", en: "Reviewed by {model}: nothing to fix" }
    review_one { fr: "Relu par {model} : 1 point", en: "Reviewed by {model}: 1 point" }
    review_many { fr: "Relu par {model} : {n} points", en: "Reviewed by {model}: {n} points" }
    /// A command the user ran with `!` (`bang`): `{title}` is its first line.
    shell_done { fr: "Commande « {title} »", en: "Command “{title}”" }
    shell_code { fr: "Commande « {title} » : code {code}", en: "Command “{title}”: code {code}" }
    shell_no_code {
        fr: "Commande « {title} » : finie sans code de sortie",
        en: "Command “{title}”: ended without an exit code",
    }
    shell_stopped { fr: "Commande « {title} » arrêtée", en: "Command “{title}” stopped" }
    /// Under a command's output cut to its head and tail: where the whole of it is kept.
    shell_kept { fr: "Sortie entière gardée : {path}", en: "Whole output kept: {path}" }
    /// The same past the kept file's ceiling: its start and its end kept, `{mb}` megabytes of
    /// its middle left out.
    shell_part {
        fr: "Sortie gardée, son début et sa fin ({mb} Mo du milieu laissés de côté) : {path}",
        en: "Output kept, its start and its end ({mb} MB of its middle left out): {path}",
    }
    /// `{why}`: the system's words.
    shell_unstarted {
        fr: "Commande « {title} » : pas lancée ({why})",
        en: "Command “{title}”: did not start ({why})",
    }
    subchat_refused { fr: "le modèle a refusé", en: "the model refused" }
    subchat_signed_out { fr: "son connecteur est déconnecté", en: "its connector is signed out" }
    subchat_no_credit { fr: "sa clé n'a plus de crédit", en: "its key has no credit left" }
    subchat_limit_held { fr: "la limite de sous-agents est atteinte, ses messages attendent ton prochain envoi", en: "the subagent limit is reached, its messages await your next send" }
    subchat_not_installed {
        fr: "le programme de son connecteur n'est pas installé",
        en: "its connector's program is not installed",
    }
    subchat_none_can { fr: "aucun connecteur ne peut la faire tourner", en: "no connector can run it" }
    /// Above a child's composer: who started it, a click away.
    subchat_started_by { fr: "Lancée par « {title} »", en: "Started by “{title}”" }
    subchat_untitled { fr: "Sans titre", en: "Untitled" }
    /// The menu of a report, and its button: the conversation that sent it, opened.
    subchat_open { fr: "Ouvrir la conversation", en: "Open the conversation" }
    /// The terminal's palette, on a child: its parent, shown.
    subchat_open_parent {
        fr: "Aller à la conversation qui l'a lancée",
        en: "Go to the conversation that started it",
    }
}

/// What a message of another conversation says, as the thread shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Task,
    Wrote,
    Finished,
    Silent,
    Failed,
    Waits,
    Stopped,
    /// The conversation's own wake-up: its title is its name, its id empty.
    Wake,
    /// A post in a room's thread (`rooms`).
    Room,
    /// A room's post that names the conversation that gets it.
    Mentioned,
    /// The user's words in a room that name the conversation that gets them; the title and id
    /// are the room's.
    UserRoom,
    /// a1pa's reviewer of a turn reported its findings (`review`): the turn it opens answers
    /// them, and is not reviewed again.
    Reviewed,
    /// A command the user ran with `!` (`bang`): its title is the command's first line, its
    /// words its output, its id empty.
    Shell,
}

/// A report or a message of another conversation, read in its logged text: who sent it (its
/// title and id), what it says, and its words (a reply, a task, an action), borrowed. A
/// wake-up's has no id: it comes from the conversation itself. A review's says the model that
/// reviewed and its findings counted (None: its reply numbers none); the others' are empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report<'a> {
    pub said: Said,
    pub title: &'a str,
    pub id: &'a str,
    pub body: &'a str,
    pub model: &'a str,
    pub findings: Option<usize>,
    /// How a command the user ran ended (`Said::Shell`); None for the others.
    pub shell: Option<crate::bang::prompt::Ended<'a>>,
    /// Where a command's output is kept when its message cut it (`files/<id>.txt`, from a1pa's
    /// data folder); None for the others.
    pub kept: Option<&'a str>,
    /// The bytes of that output its kept file left out of the middle, past the ceiling (0: kept
    /// whole, or none kept).
    pub left_out: u64,
}

/// The heads the tools' messages start with after "[Title] Chat <id> ", with what each says.
pub(crate) const HEADS: &[(&str, Said)] = &[
    (prompt::TASK, Said::Task),
    // As a child's first message said it before (still in the journals).
    (
        "started you on this task; when your turn ends, your last reply goes back to it as your report:\n\n",
        Said::Task,
    ),
    (prompt::WRITES, Said::Wrote),
    (prompt::TOLD, Said::Wrote),
    (prompt::ASKS, Said::Wrote),
    (prompt::ANSWERS, Said::Wrote),
    ("finished its turn. Its last reply:\n\n", Said::Finished),
    ("finished its turn without a reply.", Said::Silent),
    ("stopped: ", Said::Failed),
    (prompt::WAITS, Said::Waits),
    // As reports said it before (still in the journals).
    ("waits for the user to approve: ", Said::Waits),
    ("was stopped by the user.", Said::Stopped),
    ("was stopped by chat ", Said::Stopped),
    (crate::rooms::prompt::SAYS, Said::Room),
    (crate::rooms::prompt::MENTIONS, Said::Mentioned),
    (crate::rooms::prompt::USER, Said::UserRoom),
];

/// The report or message `text` of kind `kind` holds; None: it is none (a goal's report, a
/// subagent's of another kind, any other message).
pub fn read(kind: Kind, text: &str) -> Option<Report<'_>> {
    if kind != Kind::Work || !text.starts_with('[') {
        return None;
    }
    if let Some(r) = wake_of(text) {
        return Some(r);
    }
    if let Some(ran) = crate::bang::prompt::read(text) {
        return Some(Report {
            said: Said::Shell,
            title: ran.command.lines().next().unwrap_or_default(),
            id: "",
            body: ran.output,
            model: "",
            findings: None,
            shell: Some(ran.ended),
            kept: ran.kept,
            left_out: ran.left_out,
        });
    }
    // The title may hold "] Chat ": each place it could end is tried, the first that reads wins.
    let mut from = 1;
    while let Some(at) = text[from..].find("] Chat ") {
        let title = &text[1..from + at];
        let rest = &text[from + at + "] Chat ".len()..];
        if let Some((id, rest)) = rest.split_once(' ')
            && !id.is_empty()
        {
            if let Some(r) = review_of(title, id, rest) {
                return Some(r);
            }
            if let Some(&(head, said)) = HEADS.iter().find(|(h, _)| rest.starts_with(h)) {
                return Some(Report {
                    said,
                    title,
                    id,
                    body: &rest[head.len()..],
                    model: "",
                    findings: None,
                    shell: None,
                    kept: None,
                    left_out: 0,
                });
            }
        }
        from += at + 1;
    }
    None
}

/// The conversation that asks something by `text`, and whether it was promised the end of the turn
/// that reads it (`prompt::TOLD`) or wrote to one at work (`prompt::ASKS`); None: any other
/// message.
pub(crate) fn asker(kind: Kind, text: &str) -> Option<(&str, bool)> {
    let r = read(kind, text).filter(|r| r.said == Said::Wrote)?;
    let head = &text[..text.len() - r.body.len()];
    let promised = head.ends_with(prompt::TOLD);
    (promised || head.ends_with(prompt::ASKS)).then_some((r.id, promised))
}

/// The message a conversation's own wake-up brought back: its name, its instruction.
fn wake_of(text: &str) -> Option<Report<'_>> {
    use crate::wake::prompt::{DUE, HEAD, INSTRUCTION};
    let (name, rest) = text.strip_prefix(HEAD)?.split_once(DUE)?;
    let (_, body) = rest.split_once(INSTRUCTION)?;
    Some(Report {
        said: Said::Wake,
        title: name,
        id: "",
        body,
        model: "",
        findings: None,
        shell: None,
        kept: None,
        left_out: 0,
    })
}

/// The report of a1pa's reviewer of a turn, read after "[Title] Chat <id> ": its model, its
/// findings counted, its reply.
fn review_of<'a>(title: &'a str, id: &'a str, rest: &'a str) -> Option<Report<'a>> {
    let (head, body) = rest
        .strip_prefix(prompt::REVIEWED)?
        .split_once(prompt::REVIEWED_END)?;
    let (model, count) = head.rsplit_once(", ")?;
    let findings = match count {
        prompt::NO_FINDINGS => Some(0),
        prompt::ONE_FINDING => Some(1),
        prompt::FINDINGS_BELOW => None,
        n => Some(n.strip_suffix(prompt::FINDINGS)?.parse().ok()?),
    };
    Some(Report {
        said: Said::Reviewed,
        title,
        id,
        body,
        model,
        findings,
        shell: None,
        kept: None,
        left_out: 0,
    })
}

/// A report's words as the thread shows them: a command's output, then, when its message cut it,
/// where the whole of it is kept, in the interface's language.
pub fn body<'a>(r: &Report<'a>) -> std::borrow::Cow<'a, str> {
    let Some(path) = r.kept else {
        return std::borrow::Cow::Borrowed(r.body);
    };
    // Allocated: the output and its line, once per drawing of an open command's output.
    let path = format!("`{path}`");
    let line = match r.left_out {
        0 => shell_kept().replace("{path}", &path),
        left => shell_part()
            .replace("{mb}", &megabytes(left).to_string())
            .replace("{path}", &path),
    };
    std::borrow::Cow::Owned(format!("{}\n\n{line}", r.body))
}

/// `bytes` in whole megabytes, rounded up: a part left out is never said to be none.
pub fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1024 * 1024)
}

/// The quiet line a report shows as, in the interface's language.
pub fn line(r: &Report<'_>) -> String {
    let title = match r.title.trim() {
        "" | "Untitled chat" => subchat_untitled(),
        t => t,
    };
    let words = match r.said {
        Said::Task => subchat_task(),
        Said::Wrote => subchat_wrote(),
        Said::Finished => subchat_finished(),
        Said::Silent => subchat_silent(),
        Said::Failed => subchat_failed(),
        Said::Waits => subchat_waits(),
        Said::Stopped => subchat_stopped(),
        Said::Wake => subchat_wake(),
        Said::Room => subchat_room(),
        Said::Mentioned => subchat_mentioned(),
        Said::UserRoom => subchat_user_room(),
        Said::Reviewed => match r.findings {
            Some(0) => review_none(),
            Some(1) => review_one(),
            Some(_) => review_many(),
            None => review_done(),
        },
        Said::Shell => {
            use crate::bang::prompt::Ended;
            let words = match r.shell {
                Some(Ended::Code(0)) | None => shell_done(),
                Some(Ended::Code(_)) => shell_code(),
                Some(Ended::NoCode) => shell_no_code(),
                Some(Ended::Stopped) => shell_stopped(),
                Some(Ended::Unstarted(_)) => shell_unstarted(),
            };
            let (code, why) = match r.shell {
                // Allocated: the code, for the line that says one.
                Some(Ended::Code(c)) => (c.to_string(), ""),
                Some(Ended::Unstarted(why)) => (String::new(), why),
                _ => (String::new(), ""),
            };
            // Allocated: the line, once per drawing of the row; the user's own command as typed,
            // the system's words made plain.
            return words
                .replace("{title}", r.title.trim())
                .replace("{code}", &code)
                .replace("{why}", &crate::words::plain(why));
        }
    };
    if r.said == Said::Reviewed {
        // A report with no model's name (its pick gone) says a1pa's.
        let model = match r.model.trim() {
            "" => "a1pa",
            m => m,
        };
        // Allocated: the line, its model's name made plain, once per drawing.
        let line = words.replace("{model}", &crate::words::plain(model));
        return match r.findings {
            // Allocated: the count, for the line that says one.
            Some(n) if n > 1 => line.replace("{n}", &n.to_string()),
            _ => line,
        };
    }
    // Allocated: the line, once per drawing of the row.
    words
        .replace("{title}", &crate::words::plain(title))
        .replace("{why}", why(r.body))
}

/// The reasons a failure's report gives the model, with the name of the words each one shows as
/// (any other: `subchat_refused`), for the phone's page.
pub(crate) const REASONS: &[(&str, &str)] = &[
    (prompt::SIGNED_OUT, "subchat_signed_out"),
    (prompt::NO_CREDIT, "subchat_no_credit"),
    (prompt::LIMIT_HELD, "subchat_limit_held"),
    (prompt::NOT_INSTALLED, "subchat_not_installed"),
    (prompt::NONE_CAN, "subchat_none_can"),
];

/// What a report says, by the name the phone's page reads it by.
pub(crate) fn said_name(said: Said) -> &'static str {
    match said {
        Said::Task => "task",
        Said::Wrote => "wrote",
        Said::Finished => "finished",
        Said::Silent => "silent",
        Said::Failed => "failed",
        Said::Waits => "waits",
        Said::Stopped => "stopped",
        Said::Wake => "wake",
        Said::Room => "room",
        Said::Mentioned => "mentioned",
        Said::UserRoom => "user_room",
        Said::Reviewed => "reviewed",
        Said::Shell => "shell",
    }
}

/// A failure's reason, as a1pa wrote it for the model, in the interface's language.
fn why(body: &str) -> &'static str {
    match body {
        prompt::SIGNED_OUT => subchat_signed_out(),
        prompt::NO_CREDIT => subchat_no_credit(),
        prompt::LIMIT_HELD => subchat_limit_held(),
        prompt::NOT_INSTALLED => subchat_not_installed(),
        prompt::NONE_CAN => subchat_none_can(),
        _ => subchat_refused(),
    }
}

/// Whether the words under a report's line show by default: a task, a message and a command's
/// output are read; a reply, an approval and a reason fold under their line.
pub fn open(said: Said) -> bool {
    matches!(
        said,
        Said::Task | Said::Wrote | Said::Room | Said::Mentioned | Said::UserRoom | Said::Shell
    )
}

/// Whether a report has words to show under its line.
pub fn has_body(said: Said) -> bool {
    matches!(
        said,
        Said::Task
            | Said::Wrote
            | Said::Finished
            | Said::Waits
            | Said::Wake
            | Said::Room
            | Said::Mentioned
            | Said::UserRoom
            | Said::Reviewed
            | Said::Shell
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every message the tools log reads back as what it says, with its sender and its words,
    /// a title holding the separator included.
    #[test]
    fn a_report_reads_back_with_its_sender() {
        let text = prompt::finished("Revue] Chat x", "0193ab12cd34ef56", "All green.");
        let r = read(Kind::Work, &text).unwrap();
        assert_eq!(
            (r.said, r.title, r.id, r.body),
            (
                Said::Finished,
                "Revue] Chat x",
                "0193ab12cd34ef56",
                "All green."
            )
        );
        let task = prompt::task("Plan", "p1", "Review the parser.", None);
        let r = read(Kind::Work, &task).unwrap();
        assert_eq!((r.said, r.body), (Said::Task, "Review the parser."));
        // As a task's head read before (still in the journals).
        let before = "[Plan] Chat p1 started you on this task; when your turn ends, your last reply \
                      goes back to it as your report:\n\nReview the parser.";
        let r = read(Kind::Work, before).unwrap();
        assert_eq!((r.said, r.body), (Said::Task, "Review the parser."));
        let failed = prompt::failed("Migration", "c2", prompt::NO_CREDIT);
        let r = read(Kind::Work, &failed).unwrap();
        assert_eq!((r.said, why(r.body)), (Said::Failed, subchat_no_credit()));
        assert_eq!(read(Kind::Work, "[Goal] Met: tests pass"), None);
        assert_eq!(read(Kind::User, &task), None);
        // A conversation's own wake-up: its name, its instruction, no sender.
        let w = crate::wake::Wake {
            name: "ci".into(),
            every: crate::wake::Every::Minutes(10),
            text: "Look at the CI.".into(),
            left: Some(2),
            until: None,
            next: 0,
            waiting: false,
            late: false,
            paused: false,
        };
        let text = crate::wake::prompt::message(&w);
        let r = read(Kind::Work, &text).unwrap();
        assert_eq!(
            (r.said, r.title, r.id, r.body),
            (Said::Wake, "ci", "", "Look at the CI.")
        );
    }

    #[test]
    fn both_languages_carry_the_same_placeholders() {
        fn holes(s: &str) -> Vec<&str> {
            let mut v: Vec<&str> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h))
                .collect();
            v.sort_unstable();
            v
        }
        for (name, fr, en) in super::WORDS {
            assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}: placeholders differ");
        }
    }
}
