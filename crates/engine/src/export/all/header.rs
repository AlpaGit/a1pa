//! `export.json`: what surrounds the conversations' messages. Each field is picked here by name:
//! a key, a token or a sign-in name is never among them, and what a newer a1pa adds to its own
//! files is not said by accident.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use alpaa_core::{Mode, Pick, Question};
use serde::Serialize;

use super::{FORMAT, File, VERSION};
use crate::config::{Config, ConnectorConfig, Paths};
use crate::conversations::{Attachment, Meta, Parent, now_ms};
use crate::projects::ProjectState;
use crate::questions::Set;
use crate::schedules::Schedule;

/// The whole header, borrowed from what was read.
#[derive(Serialize)]
pub(super) struct Header {
    format: &'static str,
    version: u32,
    /// The a1pa that wrote it, and when (every moment of the export is in milliseconds since the
    /// Unix epoch).
    a1pa: &'static str,
    exported: i64,
    /// a1pa's data folder, and the one of the files its messages name: by reference, not copied.
    data: PathBuf,
    files: PathBuf,
    /// Conversations left out: in the trash.
    trashed: usize,
    connectors: Vec<Connector>,
    projects: Vec<Project>,
    conversations: Vec<serde_json::Value>,
    schedules: Vec<serde_json::Value>,
    /// The scheduled tasks of a newer a1pa, which this one does not read: counted.
    schedules_unread: usize,
    presets: Vec<serde_json::Value>,
    /// What the user changed of a1pa's ready-made agents.
    agents: Vec<serde_json::Value>,
    settings: serde_json::Value,
    work_lists: Vec<WorkList>,
}

#[derive(Serialize)]
struct Connector {
    id: String,
    kind: crate::config::ConnectorKind,
    /// The name the user gave it; not said when it is an address they sign in with.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// The account's own folder for its CLI, where its sessions are found.
    #[serde(skip_serializing_if = "Option::is_none")]
    home: Option<PathBuf>,
}

#[derive(Serialize)]
struct Project {
    folder: PathBuf,
    name: String,
    /// The conversations listed under it.
    conversations: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    closed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pinned: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    account: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    in_development: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    orchestrator: Option<String>,
}

/// A conversation, all but its messages.
#[derive(Serialize)]
struct Conversation<'a> {
    id: &'a str,
    title: &'a str,
    created: i64,
    updated: i64,
    /// Its journal's pages now, when known without reading it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pages: Option<u64>,
    /// Its messages, when this folder holds them.
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<File>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<&'a Path>,
    #[serde(skip_serializing_if = "<[PathBuf]>::is_empty")]
    folders: &'a [PathBuf],
    /// Its connector, model, effort and speed now; `marks`: where they changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pick: Option<&'a Pick>,
    #[serde(skip_serializing_if = "<[crate::marks::Mark]>::is_empty")]
    marks: &'a [crate::marks::Mark],
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<Mode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    session: Option<Session<'a>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    settled: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    ended: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pinned: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    snoozed: Option<i64>,
    /// The conversation it is a branch of (a message edited, a reply asked again), or a fork of,
    /// with the message it was cut before. Its own file holds that past too.
    #[serde(skip_serializing_if = "Option::is_none")]
    branch_of: Option<&'a Parent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fork_of: Option<&'a Parent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    launched_by: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    carries_on: Option<&'a str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    reviewer: bool,
    /// The scheduled task it is a run of, and the moment it was due.
    #[serde(skip_serializing_if = "Option::is_none")]
    run: Option<Run<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    copy: Option<Copy<'a>>,
    #[serde(skip_serializing_if = "str::is_empty")]
    draft: &'a str,
    #[serde(skip_serializing_if = "<[Attachment]>::is_empty")]
    draft_files: &'a [Attachment],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    queue: Vec<Waiting<'a>>,
    /// What a1pa was in the middle of when it let its folder go, as its next start would take it
    /// up: a turn cut; the messages (by their ids) still without an answer; those sent and not in
    /// the journal yet, before the queue; the reports of other conversations not handed on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cut: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    waiting: Vec<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unsent: Vec<Waiting<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reports: Vec<&'a str>,
    #[serde(skip_serializing_if = "<[crate::wake::Wake]>::is_empty")]
    wakes: &'a [crate::wake::Wake],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    questions: Vec<Asked<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    goal: Option<&'a crate::goal::Goal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    room: Option<&'a crate::rooms::Room>,
    #[serde(skip_serializing_if = "Option::is_none")]
    review: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    auto_answers: Option<bool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    python_only: bool,
    /// Where it was imported from into a1pa (`cc:<session>`…).
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<&'a str>,
}

/// The CLI's own session, in its connector's `home`.
#[derive(Serialize)]
struct Session<'a> {
    connector: &'a str,
    id: &'a str,
    /// The journal's pages it has seen: those after are not in it.
    upto: u64,
    /// The folder it works in; empty for a chat with none.
    folder: &'a str,
    /// It is the original's, to be copied before it is written to: this fork never answered yet.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    to_copy: bool,
}

#[derive(Serialize)]
struct Run<'a> {
    task: &'a str,
    due: i64,
}

#[derive(Serialize)]
struct Copy<'a> {
    repository: &'a Path,
    path: &'a Path,
    branch: &'a str,
    base: &'a str,
}

#[derive(Serialize)]
struct Waiting<'a> {
    text: &'a str,
    #[serde(skip_serializing_if = "<[Attachment]>::is_empty")]
    files: &'a [Attachment],
}

/// A question its agent asked. A secret one's answer is not said, only that it has one.
#[derive(Serialize)]
struct Asked<'a> {
    /// Those of one call share it: their answers leave together, with the last one.
    set: u32,
    question: &'a Question,
    answered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    answer: Option<&'a alpaa_core::Answer>,
    /// Its agent read that answer.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    told: bool,
    /// The answer its agent read before the user changed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    was: Option<&'a str>,
    /// Its answer goes to another conversation, which asked it through a list of points.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    elsewhere: bool,
    /// A CLI's own tool asked it, whose call ends with its turn.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    held: bool,
    /// What the agent said it would do next.
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<&'a str>,
}

#[derive(Serialize)]
struct WorkList {
    id: String,
    title: String,
    /// As a1pa exports a list to be read, its items, notes and questions with it.
    markdown: String,
}

/// The header of `metas`' conversations, `held` saying each one's pages and file in the same
/// order.
pub(super) fn build(
    paths: &Paths,
    metas: &[Meta],
    held: Vec<(Option<u64>, Option<File>)>,
    trashed: usize,
) -> Header {
    let config = Config::peek(&paths.config);
    // Allocated: each folder's project, found once per folder.
    let mut keys: HashMap<&Path, PathBuf> = HashMap::new();
    for folder in metas.iter().filter_map(|m| m.folders.first()) {
        keys.entry(folder)
            .or_insert_with(|| crate::sections::project_key(folder));
    }
    let left = crate::waits::left(&paths.data);
    let project = |m: &Meta| Some(keys.get(m.folders.first()?.as_path())?.as_path());
    let conversations = metas
        .iter()
        .zip(held)
        .map(|(m, (pages, file))| value(&conversation(m, pages, file, project(m), left.get(&m.id))))
        .collect();
    let (schedules, schedules_unread) = schedules(&paths.data);
    Header {
        format: FORMAT,
        version: VERSION,
        a1pa: env!("CARGO_PKG_VERSION"),
        exported: now_ms(),
        // Owned: the header is built once per export.
        data: paths.data.clone(),
        files: crate::files::Store::new(&paths.data).dir().to_path_buf(),
        trashed,
        connectors: config
            .connectors
            .iter()
            .map(|c| connector(c, paths))
            .collect(),
        projects: projects(&paths.data, metas.iter().filter_map(project)),
        conversations,
        schedules,
        schedules_unread,
        presets: config
            .presets
            .iter()
            .map(|p| {
                serde_json::json!({
                    "name": p.name, "connector": p.connector, "model": p.model,
                    "effort": p.effort, "speed": p.speed, "mode": p.mode, "when": p.when,
                })
            })
            .collect(),
        agents: config
            .agents
            .iter()
            .map(|a| {
                serde_json::json!({
                    "name": a.name, "connector": a.connector, "model": a.model,
                    "effort": a.effort, "mode": a.mode, "when": a.when, "hidden": a.hidden,
                })
            })
            .collect(),
        settings: settings(&config, paths),
        work_lists: work_lists(&paths.data),
    }
}

/// `v` as JSON; null for what cannot be (no type of this header is one: their maps have text
/// keys), said in the journal of a1pa rather than losing the export.
fn value(v: &impl Serialize) -> serde_json::Value {
    serde_json::to_value(v).unwrap_or_else(|e| {
        tracing::error!("export: a part cannot be written as JSON: {e}");
        serde_json::Value::Null
    })
}

fn connector(c: &ConnectorConfig, paths: &Paths) -> Connector {
    Connector {
        // Owned: the header outlives the settings read for it.
        id: c.id.clone(),
        kind: c.kind,
        name: Some(c.name.trim())
            .filter(|n| !n.is_empty() && !n.contains('@'))
            .map(str::to_string),
        home: c
            .kind
            .is_account()
            .then(|| crate::connect::account_dir(c, paths)),
    }
}

fn conversation<'a>(
    m: &'a Meta,
    pages: Option<u64>,
    file: Option<File>,
    project: Option<&'a Path>,
    left: Option<&crate::waits::Left>,
) -> Conversation<'a> {
    // In the journal already: placed before its end (`Meta::sending`, `Meta::mail`).
    let logged = |at: Option<u64>| at.is_some_and(|at| pages.is_some_and(|n| at < n));
    Conversation {
        id: &m.id,
        title: &m.title,
        created: m.created,
        updated: m.updated,
        pages,
        file,
        project,
        folders: &m.folders,
        pick: m.pick.as_ref(),
        marks: &m.marks,
        mode: m.mode,
        session: m.sessions.session.as_ref().map(|s| Session {
            connector: &s.connector,
            id: &s.id,
            upto: s.upto,
            folder: &s.folder,
            to_copy: m.sessions.fork,
        }),
        settled: m.settled,
        ended: m.ended,
        pinned: m.pinned,
        snoozed: m.snoozed,
        branch_of: m.parent.as_ref(),
        fork_of: m.forked.as_ref(),
        launched_by: m.launched_by.as_deref(),
        carries_on: m.carries_on.as_deref(),
        reviewer: m.reviewer,
        run: m.run.as_ref().map(|r| Run {
            task: &r.of,
            due: r.at,
        }),
        copy: m.copy.as_ref().map(|c| Copy {
            repository: &c.repo,
            path: &c.path,
            branch: &c.branch,
            base: &c.base,
        }),
        draft: &m.draft,
        draft_files: &m.files,
        // Allocated: what waits, a few messages at most.
        queue: m
            .queue
            .iter()
            .map(|q| Waiting {
                text: &q.text,
                files: &q.files,
            })
            .collect(),
        cut: left.is_some_and(|l| l.cut),
        // Allocated: what waits, a few messages at most, as are the two after.
        waiting: left
            .map(|l| l.wait.iter().map(|r| r.0).collect())
            .unwrap_or_default(),
        unsent: m
            .sending
            .iter()
            .filter(|s| !s.returned && !logged(s.at))
            .map(|s| Waiting {
                text: &s.out.text,
                files: &s.out.files,
            })
            .collect(),
        reports: m
            .mail
            .iter()
            .filter(|x| !logged(x.at))
            .map(|x| x.text.as_str())
            .collect(),
        wakes: &m.wakes,
        questions: m.questions.iter().flat_map(asked).collect(),
        goal: m.goal.as_ref(),
        room: m.room.as_ref(),
        review: m.review,
        auto_answers: m.auto_answers,
        python_only: m.python_only,
        source: m.src.as_ref().map(|s| s.key.as_str()),
    }
}

fn asked(set: &Set) -> impl Iterator<Item = Asked<'_>> {
    set.questions.iter().map(|q| Asked {
        set: set.n,
        question: &q.question,
        answered: q.answer.is_some(),
        answer: q
            .answer
            .as_ref()
            .filter(|_| !q.question.secret)
            .map(|t| &t.answer),
        told: q.answer.as_ref().is_some_and(|t| t.told),
        was: q.was.as_deref().filter(|_| !q.question.secret),
        elsewhere: set.from.is_some(),
        held: set.cli,
        next: set.next.as_deref(),
    })
}

/// The projects of the conversations (`of`: each one's), and those the user said something of,
/// by their folders.
fn projects<'a>(data: &Path, of: impl Iterator<Item = &'a Path>) -> Vec<Project> {
    let states: BTreeMap<PathBuf, ProjectState> = std::fs::read(data.join("projects.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        // Absent while every project is as it was at first.
        .unwrap_or_default();
    // Allocated: a count per project, a dozen or so.
    let mut counts: BTreeMap<&Path, usize> = states.keys().map(|k| (k.as_path(), 0)).collect();
    for key in of {
        *counts.entry(key).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(folder, conversations)| {
            let state = states.get(folder);
            let name = state.and_then(|s| s.name.as_deref());
            Project {
                // Owned: the header outlives what was read.
                folder: folder.to_path_buf(),
                name: match name {
                    Some(n) => n.to_string(),
                    None => folder
                        .file_name()
                        .unwrap_or(folder.as_os_str())
                        .to_string_lossy()
                        .into_owned(),
                },
                conversations,
                closed: state.is_some_and(|s| s.closed),
                pinned: state.and_then(|s| s.pinned),
                account: state.and_then(|s| s.account.clone()),
                in_development: state.is_some_and(|s| s.dev),
                orchestrator: state.and_then(|s| s.orchestrator.clone()),
            }
        })
        .collect()
}

/// The scheduled tasks as their file says them, and how many this version does not read.
fn schedules(data: &Path) -> (Vec<serde_json::Value>, usize) {
    let all: Vec<serde_json::Value> = std::fs::read(data.join("schedules.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        // Absent while there is no task.
        .unwrap_or_default();
    let count = all.len();
    // Read, then written again: only the fields this version knows.
    let known: Vec<_> = all
        .into_iter()
        .filter_map(|v| serde_json::from_value::<Schedule>(v).ok())
        .map(|s| value(&s))
        .collect();
    let unread = count - known.len();
    (known, unread)
}

fn settings(c: &Config, paths: &Paths) -> serde_json::Value {
    // The names alone: a server's command, addresses and variables may hold a key.
    let servers: BTreeSet<&str> = c.mcp.keys().map(String::as_str).collect();
    serde_json::json!({
        "rules": c.rules,
        "language": c.language,
        "theme": c.theme,
        "signature": c.signature,
        "text_scale": c.text_scale,
        "dictation_language": c.dictation.language,
        "default_pick": c.default_pick,
        "default_mode": c.default_mode,
        "review": c.review(),
        "review_model": c.review_model,
        "goal_judge": c.goal_judge,
        "commit_model": c.commit_model,
        "auto_answers": c.auto_answers(),
        "notifications": c.notifications(),
        "resume_turns": c.resume_turns(),
        "favorite_models": c.favorite_models,
        "hidden_models": c.hidden_models,
        "redirects": c.redirects.iter().map(|r| serde_json::json!({
            "from": r.from,
            "connector": r.connector,
            "model": r.model,
            "effort": r.effort,
            "enabled": r.enabled,
        })).collect::<Vec<_>>(),
        "switch": {
            "enabled": c.switch.enabled,
            "order": c.switch.order,
            "out": c.switch.out,
            "strategy": c.switch.strategy,
            "short_line": c.switch.short_line,
            "week_line": c.switch.week_line,
            "window": c.switch.window,
            "return_to_preferred": c.switch.return_to_preferred,
        },
        "skills": c.skills,
        "skills_folder": crate::skills::own_folder(&paths.config),
        "mcp_servers": servers,
    })
}

fn work_lists(data: &Path) -> Vec<WorkList> {
    crate::worklists::read_only(data)
        .iter()
        .map(|l| WorkList {
            // Owned: the header outlives the lists read for it.
            id: l.id.clone(),
            title: l.title.clone(),
            markdown: crate::worklists::markdown::export(l),
        })
        .collect()
}
