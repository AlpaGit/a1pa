//! A CLI's own subagents in a conversation's track (docs/CONNECTORS.md §6.21), after its children,
//! the same in every interface: those that run, then those of the latest turn (started since the
//! user's last message), the newest first; one row each, marked as its CLI's (by name), its state
//! and whether it runs in the background; its thread opens read only. They never rise to the
//! list: nothing in a subagent calls the user (what its CLI asks comes to the conversation
//! itself).

use crate::cli_agents::CliAgent;

words! {
    agents_title { fr: "Sous-agents de {cli}", en: "{cli} subagents" }
    agents_title_mixed { fr: "Sous-agents", en: "Subagents" }
    agent_of { fr: "Sous-agent de {cli}", en: "{cli} subagent" }
    agent_untitled { fr: "Sous-agent", en: "Subagent" }
    agent_working { fr: "au travail", en: "working" }
    agent_background { fr: "en arrière-plan", en: "in the background" }
    agent_done { fr: "fini", en: "done" }
    agent_unfinished { fr: "pas fini", en: "not finished" }
    agents_working_one { fr: "1 sous-agent au travail", en: "1 subagent working" }
    agents_working_many { fr: "{n} sous-agents au travail", en: "{n} subagents working" }
    agents_rest_one { fr: "1 sous-agent", en: "1 subagent" }
    agents_rest_many { fr: "{n} sous-agents", en: "{n} subagents" }
    agent_read_only { fr: "lecture seule", en: "read only" }
    agent_unreadable { fr: "Ce fil ne se lit pas.", en: "This thread cannot be read." }
    agent_task { fr: "Sa tâche", en: "Its task" }
    agent_stop { fr: "Arrêter", en: "Stop" }
    agent_open { fr: "Ouvrir son fil", en: "Open its thread" }
}

/// The subagents a track shows, among `agents` (a conversation's, any order): those that run,
/// then those started since `since` (when the user last wrote, as the interface knows it; None:
/// only those that run), the newest first.
pub fn shown(agents: &[CliAgent], since: Option<i64>) -> Vec<&CliAgent> {
    // Borrowed: the rows shown, a few, once per drawing.
    let mut out: Vec<&CliAgent> = agents
        .iter()
        .filter(|a| a.ended.is_none() || since.is_some_and(|s| a.started >= s))
        .collect();
    out.sort_by_key(|a| (a.ended.is_some(), std::cmp::Reverse(a.started)));
    out
}

/// The track's line for its children's line (`children`, `super::line`) and the subagents it
/// shows (`shown`); None: neither.
pub fn line(children: Option<String>, agents: &[&CliAgent]) -> Option<String> {
    let working = agents.iter().filter(|a| a.ended.is_none()).count();
    // Allocated: the line's words, once per drawing (a number in them).
    let n = |words: &str, k: usize| words.replace("{n}", &k.to_string());
    let own = match (working, agents.len()) {
        (0, 0) => None,
        (1, _) => Some(agents_working_one().to_string()),
        (0, _) if children.is_some() => None,
        (0, 1) => Some(agents_rest_one().to_string()),
        (0, k) => Some(n(agents_rest_many(), k)),
        (k, _) => Some(n(agents_working_many(), k)),
    };
    match (children, own) {
        (Some(c), Some(o)) => Some(format!("{c}, {o}")),
        (c, o) => c.or(o),
    }
}

/// A subagent's row's title: what it was asked, else its kind, else a plain word.
pub fn title(a: &CliAgent) -> String {
    // Owned: the row keeps its title. Its request was made plain as it came (`cli_agents`);
    // its kind is the CLI's word, made plain here.
    match (a.what.trim(), a.kind.trim()) {
        ("", "") => agent_untitled().to_string(),
        ("", kind) => crate::words::plain(kind),
        (what, _) => what.to_string(),
    }
}

/// The title over subagents `agents`: their CLI's name when they share it (they do, but in a
/// conversation moved from one CLI to another), else a plain word.
pub fn heading(agents: &[&CliAgent]) -> String {
    match agents.split_first() {
        Some((first, rest)) if rest.iter().all(|a| a.cli == first.cli) => {
            // Allocated: the title's words, once per drawing.
            agents_title().replace("{cli}", &first.cli)
        }
        _ => agents_title_mixed().to_string(),
    }
}

/// Whose subagent `a` is: its CLI's.
fn whose(a: &CliAgent) -> String {
    // Allocated: the words, once per drawing.
    agent_of().replace("{cli}", &a.cli)
}

/// A subagent's row's words after its title where no title above names whose it is (the
/// terminal's dialog, after the children): its state (`state`), then whose it is.
pub fn detail(a: &CliAgent) -> String {
    // Allocated: the row's words, once per drawing.
    format!("{}, {}", state(a), whose(a))
}

/// What a subagent does now, and where it runs: a few words, which the window's menu keeps
/// whole beside a long title.
pub fn now(a: &CliAgent) -> String {
    let now = match (a.ended, a.ok) {
        (None, _) => agent_working(),
        (Some(_), true) => agent_done(),
        (Some(_), false) => agent_unfinished(),
    };
    match a.background && a.ended.is_none() {
        // Allocated: the words, once per drawing.
        true => format!("{now}, {}", agent_background()),
        false => now.to_string(),
    }
}

/// What a subagent does now first (`now`; a narrow row cuts the end), then its kind.
pub fn state(a: &CliAgent) -> String {
    // Allocated: the words, once per drawing.
    let mut parts = vec![now(a)];
    let kind = a.kind.trim();
    if !kind.is_empty() && kind != a.what.trim() {
        parts.push(crate::words::plain(kind));
    }
    parts.join(", ")
}

/// The head of subagent `a`'s thread: whose it is, and that it is read only.
pub fn head(a: &CliAgent) -> String {
    // Allocated: the head's words, once per drawing.
    format!("{}, {}", whose(a), agent_read_only())
}

/// Its own observed requests only: children keep their own models and counts.
pub fn traffic(a: &CliAgent) -> String {
    // Allocated: one diagnostic paragraph per model while its thread is open.
    a.traffic
        .iter()
        .map(|m| {
            use crate::context::said;
            use crate::tally::said::tokens;
            format!(
                "{}: {} {} {}",
                crate::words::plain(&m.model),
                said::traffic_line(m.traffic),
                said::first_context().replace("{n}", &tokens(m.traffic.first)),
                said::last_context().replace("{n}", &tokens(m.traffic.last))
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(call: &str, started: i64, ended: Option<i64>, background: bool) -> CliAgent {
        CliAgent {
            call: call.into(),
            what: "Find the parser".into(),
            kind: "Explore".into(),
            started,
            ended,
            ok: ended.is_some(),
            background,
            cli: "Codex".into(),
            traffic: Vec::new(),
        }
    }

    /// Those that run come first and always show; one that ended shows only if it started since
    /// the user last wrote; the line counts those at work, and the rest only alone; the title names
    /// their CLI.
    #[test]
    fn a_track_shows_the_subagents_of_the_latest_turn() {
        // This thread's language alone: other tests set theirs at the same time.
        crate::lang::tests_here(Some(crate::lang::Lang::En));
        let all = [
            agent("old", 10, Some(20), false),
            agent("done", 110, Some(120), false),
            agent("bg", 105, None, true),
        ];
        let calls = |since| -> Vec<&str> {
            shown(&all, since)
                .into_iter()
                .map(|a| a.call.as_str())
                .collect()
        };
        assert_eq!(calls(None), ["bg"]);
        assert_eq!(calls(Some(100)), ["bg", "done"]);
        let rows = shown(&all, Some(100));
        assert_eq!(line(None, &rows).as_deref(), Some("1 subagent working"));
        assert_eq!(
            line(Some("2 working".into()), &rows).as_deref(),
            Some("2 working, 1 subagent working")
        );
        assert_eq!(line(None, &rows[1..]).as_deref(), Some("1 subagent"));
        assert_eq!(
            line(Some("1 waits".into()), &rows[1..]).as_deref(),
            Some("1 waits")
        );
        assert_eq!(line(None, &[]), None);
        assert_eq!(state(rows[0]), "working, in the background, Explore");
        assert_eq!(detail(rows[1]), "done, Explore, Codex subagent");
        // Their CLI's name over them; a plain word over those of two CLIs.
        assert_eq!(heading(&rows), "Codex subagents");
        let claude = CliAgent {
            cli: "Claude Code".into(),
            traffic: Vec::new(),
            ..agent("c", 130, None, false)
        };
        assert_eq!(heading(&[rows[0], &claude]), "Subagents");
    }
}
