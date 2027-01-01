//! The protocol's shape: what travels between two builds (`wire`, `commands`, the events and the
//! types they carry), as the JSON it is. Two builds speak when they share the release and the
//! protocol (`BUILD`); a change here is a change of protocol. When this test fails: raise
//! `protocol!()` in `host/mod.rs`, then set `SHAPE` to the print the failure gives.
//!
//! Every command, event and variant is here (a match makes adding one fail to build until it
//! is), with every field set that the samples can set; a field added later with a default
//! value that is not written shows only once a sample sets it. A line a client can't read is
//! skipped all the same (`front`): a forgotten raise loses that line, never the link.

use std::collections::BTreeMap;

use alpaa_core::{Approval, Decision, Kind, Mode, Need, Pick};

use super::*;
use crate::config::{Config, ConnectorConfig, ConnectorKind, ThemeChoice, TuiTheme};
use crate::conversations::Meta;
use crate::host::wire::{Answer, Call, Knock, Out, listed};
use crate::lang::LanguageChoice;
use crate::marks::Mark;
use crate::usage::{ConnectorUsage, Window};
use crate::{ConnectorView, Failure, FailureKind, Link, Root};

/// The print of the protocol's shape as `protocol!()` stands for it.
const SHAPE: u64 = 0xb443_9d7e_02ae_8fbc;

fn traffic() -> alpaa_core::Traffic {
    alpaa_core::Traffic {
        requests: 2,
        first: 1000,
        last: 1200,
        peak: 1200,
        incomplete: 1,
        usage: alpaa_core::Usage {
            input: 30,
            cache_read: 2100,
            cache_write: 70,
            output: 50,
            ..Default::default()
        },
    }
}

/// A room with every field filled.
fn room() -> crate::rooms::Room {
    crate::rooms::Room {
        projects: vec![s().into()],
        with: vec![s()],
        without: vec![s()],
        off: vec![s()],
        read: [(s(), 1)].into(),
    }
}

fn s() -> String {
    "s".into()
}

fn attachment() -> crate::files::Attachment {
    crate::files::Attachment { id: s(), name: s() }
}

fn pick() -> Pick {
    Pick {
        connector: s(),
        model: s(),
        effort: Some(s()),
        speed: Some(s()),
    }
}

/// A goal with every field told.
fn goal() -> crate::goal::Goal {
    serde_json::from_value(serde_json::json!({
        "id": 1, "by": "agent", "text": "t", "state": "blocked", "round": 2, "at": 3,
        "checking": true, "why": "w", "next": "n", "limit": {"rounds": 4, "minutes": 5},
        "from": [6, 7], "limited": true,
    }))
    .expect("a goal")
}

fn schedule() -> crate::schedules::Schedule {
    crate::schedules::Schedule {
        id: s(),
        name: s(),
        when: s(),
        every: crate::wake::Every::Minutes(10),
        text: s(),
        folders: vec!["/a".into()],
        pick: Some(pick()),
        mode: Some(Mode::ALL[0]),
        left: Some(2),
        until: Some(3),
        next: Some(4),
        paused: true,
        settle: false,
        by: Some(s()),
        late: true,
    }
}

fn meta() -> Meta {
    let mut m: Meta = serde_json::from_value(serde_json::json!({
        "id": "c", "title": "t", "created": 1, "updated": 2,
        "parent": {"id": "p", "at": 3}, "trashed": 4, "draft": "d", "edit": [6, "e", [["i", "n"]]],
        "files": [["i", "n"]], "queue": ["q", ["r", [["i", "n"]]], ["s", [], [7, 3]]],
        "sending": [[1, "x"], [null, "y", [["i", "n"]]], [2, "z", [], [7, 4]], [3, "returned", [], [7, 5], true]],
        "folders": ["f"], "src": ["k", 1, 2], "pinned": 5,
        "snoozed": 6, "settled": true, "back": 7,
        "launched_by": "p", "reviewer": true, "answer_to": ["q"], "mail": [[1, "m"], [null, "n", [7, 5]]], "ran": [[7, 6]], "prompt": 1,
        "run": ["r", 5, true], "carries_on": "o", "plan": ["edits", 3],
        "background": [{"id": "b", "what": "w", "command": "c", "since": 1, "watched": true, "stopped": true,
            "ended": {"at": 2, "code": 3, "cut": true, "windows": true}}], "background_tools": true,
        "late_tools": 20, "titled": "agent", "known_as": ["w"],
    }))
    .expect("a meta");
    m.pick = Some(pick());
    m.mode = Some(Mode::ALL[0]);
    m.profile = Some((s(), s()));
    m.web = Some(true);
    m.goal = Some(goal());
    m.copy = Some(crate::copies::WorkCopy {
        repo: "r".into(),
        path: "p".into(),
        branch: s(),
        base: s(),
        at: s(),
        named: true,
        given: true,
        pr: Some(1),
        held: true,
        unprepared: true,
        cut: true,
    });
    // A queued message's id is a process's own: fixed here, as a host would send it.
    m.queue[0].id = 9;
    m.queue[1].id = 10;
    m.queue[2].id = 11;
    m.marks = vec![Mark {
        at: 1,
        from: (s(), s()),
        to: (s(), s()),
        why: s(),
    }];
    m.sessions = crate::conversations::Sessions {
        session: Some(crate::conversations::Session {
            connector: s(),
            id: s(),
            upto: 1,
            folder: s(),
        }),
        fork: true,
    };
    m.auto_answers = Some(true);
    m.subagents = Some(crate::subchats::limits::Limits {
        total: std::num::NonZeroU32::new(3),
        each: std::num::NonZeroU32::new(1),
        a1pa_only: true,
    });
    m.ended = true;
    m.python_only = true;
    m.room = Some(room());
    let choice = |recommended| alpaa_core::Choice {
        label: s(),
        detail: s(),
        recommended,
    };
    let question = alpaa_core::Question {
        head: s(),
        text: s(),
        context: s(),
        choices: vec![choice(true), choice(false)],
        multi: true,
        blocks: true,
        secret: true,
        closed: true,
    };
    m.questions = vec![crate::questions::Set {
        n: 1,
        cli: true,
        from_cli: true,
        questions: vec![
            crate::questions::Asked {
                question: question.clone(),
                answer: Some(crate::questions::Taken {
                    answer: alpaa_core::Answer::Picked(vec![0, 1]),
                    auto: true,
                    told: true,
                }),
                was: Some(s()),
            },
            crate::questions::Asked {
                question,
                answer: Some(crate::questions::Taken {
                    answer: alpaa_core::Answer::Own(s()),
                    auto: false,
                    told: false,
                }),
                was: None,
            },
        ],
        next: Some(s()),
        from: Some(crate::questions::Asker {
            chat: s(),
            list: s(),
            item: Some(1),
        }),
    }];
    m
}

/// A work list with every field filled.
fn worklist() -> crate::worklists::List {
    use crate::worklists::{Asked, Handoff, Item, List, Note, Phase, State};
    let item = |state, review| Item {
        id: 1,
        title: s(),
        what: s(),
        done_when: s(),
        state,
        after: vec![2],
        holder: Some(s()),
        from: 3,
        by: Some(s()),
        notes: vec![Note {
            by: Some(s()),
            text: s(),
            at: 4,
        }],
        asked: vec![Asked {
            n: 5,
            text: s(),
            answer: Some(s()),
        }],
        review,
        changed: 6,
        quiet: 7,
        seen: 0,
    };
    List {
        id: s(),
        title: s(),
        project: Some("/a".into()),
        rules: s(),
        handoff: Some(Handoff {
            by: Some(s()),
            text: s(),
            at: 8,
        }),
        items: vec![
            item(State::Todo, Phase::None),
            item(State::Doing, Phase::Running(s())),
            item(State::Done, Phase::Answering),
            item(State::Verified, Phase::None),
            item(State::Dropped, Phase::None),
            item(State::Done, Phase::Stopped),
        ],
        coordinator: Some(s()),
        running: true,
        parallel: 2,
        executor: Some(s()),
        reviewer: Some(s()),
        made: 9,
        changed: 10,
        trashed: true,
        next: 11,
    }
}

fn roots() -> Vec<Root> {
    Kind::ALL
        .into_iter()
        .map(|kind| Root {
            i: 1,
            kind,
            text: s(),
            date: 2,
            images: vec![[7; 16]],
            imported: true,
            more: true,
        })
        .collect()
}

fn kinds() -> Vec<ConnectorKind> {
    let all = vec![
        ConnectorKind::ChatgptAccount,
        ConnectorKind::OpenaiApi,
        ConnectorKind::AnthropicAccount,
        ConnectorKind::AnthropicApi,
        ConnectorKind::Server,
        ConnectorKind::Agent,
        ConnectorKind::GoogleAccount,
        ConnectorKind::Demo,
    ];
    for k in &all {
        match k {
            ConnectorKind::ChatgptAccount
            | ConnectorKind::OpenaiApi
            | ConnectorKind::AnthropicAccount
            | ConnectorKind::AnthropicApi
            | ConnectorKind::Server
            | ConnectorKind::Agent
            | ConnectorKind::GoogleAccount
            | ConnectorKind::Demo => {}
        }
    }
    all
}

/// A server's settings with every field set.
fn server() -> crate::config::ServerSettings {
    crate::config::ServerSettings {
        preset: Some(s()),
        protocol: crate::config::Protocol::Messages,
        headers: BTreeMap::from([(s(), s())]),
        timeout: Some(1),
        models: vec![crate::config::ServerModelSettings {
            id: s(),
            context: Some(1),
            max_output: Some(2),
            vision: Some(true),
            tools: Some(false),
            reasoning: Some(true),
            efforts: vec![s()],
            speeds: vec![s()],
            cache: Some(crate::config::CacheStyle::Explicit),
        }],
    }
}

/// An agent's settings with every field set.
fn agent() -> crate::config::AgentSettings {
    crate::config::AgentSettings {
        preset: Some(s()),
        command: s(),
        registry: Some(s()),
        protocol: Some(crate::config::AgentProtocol::Pi),
        args: vec![s()],
        env: BTreeMap::from([(s(), s())]),
        sensitive: vec![s()],
        models: vec![crate::config::AgentModelSettings {
            id: s(),
            name: Some(s()),
            efforts: vec![s()],
        }],
        images: Some(true),
        profiles: vec![crate::config::AgentProfileSettings {
            id: s(),
            name: Some(s()),
            about: Some(s()),
        }],
        profile: Some(s()),
    }
}

fn connector(kind: ConnectorKind) -> ConnectorConfig {
    ConnectorConfig {
        id: s(),
        kind,
        name: s(),
        key: Some(s()),
        base_url: Some(s()),
        config_dir: Some("d".into()),
        server: (kind == ConnectorKind::Server).then(server),
        agent: (kind == ConnectorKind::Agent).then(agent),
        cli: kind.is_account().then(|| crate::config::CliSettings {
            program: Some(s()),
            args: vec![s()],
            env: BTreeMap::from([(s(), s())]),
            sensitive: vec![s()],
        }),
        own_models: Some(crate::config::OwnModels {
            added: vec![s()],
            names: BTreeMap::from([(s(), s())]),
        }),
    }
}

fn config() -> Config {
    let mut c = Config {
        agent_apps_on_desktop: Some(true),
        theme: ThemeChoice::Light,
        language: LanguageChoice::French,
        git_panel: true,
        default_pick: Some(pick()),
        default_mode: Mode::ALL[0],
        rules: s(),
        redirects: vec![crate::redirect::ModelRedirect {
            from: s(),
            connector: s(),
            model: s(),
            effort: Some(s()),
            enabled: false,
            more: toml::Table::new(),
        }],
        connectors: kinds().into_iter().map(connector).collect(),
        favorite_models: vec![s()],
        hidden_models: vec![s()],
        hidden_entries: vec![s()],
        put_away_days: Some(3),
        trash_settled_days: Some(90),
        commit_model: Some(pick()),
        review_model: Some(pick()),
        image_order: vec![s()],
        text_scale: Some(110),
        signature: Some(crate::palette::Signature::default()),
        resume_turns: Some(false),
        notifications: Some(false),
        long_cache: Some(true),
        subagents: crate::subchats::limits::Limits {
            total: std::num::NonZeroU32::new(3),
            each: std::num::NonZeroU32::new(1),
            a1pa_only: true,
        },
        ..Config::default()
    };
    c.tui.theme = TuiTheme::Terminal;
    c.phone = crate::config::PhoneConfig {
        relay: true,
        relay_address: Some(s()),
        lan: Some(true),
        listen: Some(s()),
    };
    c
}

fn approvals() -> Vec<Approval> {
    let needs = vec![Need::Command, Need::Edit, Need::Read, Need::Other];
    for n in &needs {
        match n {
            Need::Command | Need::Edit | Need::Read | Need::Other => {}
        }
    }
    needs
        .into_iter()
        .map(|need| Approval {
            id: s(),
            need,
            tool: s(),
            what: s(),
            why: Some(s()),
            input: serde_json::json!({"k": 1}),
            // Each way of covering the turn, as it travels.
            covers: match need {
                Need::Command => alpaa_core::Covers::Patterns(vec![s()]),
                Need::Edit => alpaa_core::Covers::Tool,
                Need::Read | Need::Other => alpaa_core::Covers::Need,
            },
        })
        .collect()
}

fn failures() -> Vec<Failure> {
    let all = vec![
        FailureKind::Auth,
        FailureKind::Limit,
        FailureKind::Credit,
        FailureKind::Down,
        FailureKind::Refused,
        FailureKind::NoConnector,
        FailureKind::Disk,
        FailureKind::Unreadable,
        FailureKind::Missing,
        FailureKind::Cut,
        FailureKind::Unknown,
    ];
    for k in &all {
        match k {
            FailureKind::Auth
            | FailureKind::Limit
            | FailureKind::Credit
            | FailureKind::Down
            | FailureKind::Refused
            | FailureKind::NoConnector
            | FailureKind::Disk
            | FailureKind::Unreadable
            | FailureKind::Missing
            | FailureKind::Cut
            | FailureKind::Unknown => {}
        }
    }
    all.into_iter()
        .map(|kind| Failure {
            kind,
            text: s(),
            connector: Some(s()),
        })
        .collect()
}

fn decisions() -> Vec<Decision> {
    let all = vec![
        Decision::Allow,
        Decision::AllowTurn,
        Decision::Deny,
        Decision::Answered,
    ];
    for d in &all {
        match d {
            Decision::Allow | Decision::AllowTurn | Decision::Deny | Decision::Answered => {}
        }
    }
    all
}

fn listings() -> Vec<crate::servers::Listing> {
    use crate::servers::Listing;
    let all = vec![
        Listing::Reading,
        Listing::Failed(s()),
        Listing::Missing,
        Listing::Version(2),
        Listing::Silent,
        Listing::SignIn,
        Listing::NoTerminal,
        Listing::Fetching(Some(42)),
        Listing::Unpacking,
        Listing::Unfetched(crate::servers::Unfetched::Network(s())),
        Listing::Unfetched(crate::servers::Unfetched::Digest),
        Listing::Unfetched(crate::servers::Unfetched::NoProgram),
        Listing::Unfetched(crate::servers::Unfetched::NotListed),
        Listing::Unfetched(crate::servers::Unfetched::Registry(Some(s()))),
        Listing::Unfetched(crate::servers::Unfetched::Disk(s())),
        Listing::Unfetched(crate::servers::Unfetched::Scenario),
    ];
    for l in &all {
        match l {
            Listing::Reading
            | Listing::Failed(_)
            | Listing::Missing
            | Listing::Version(_)
            | Listing::Silent
            | Listing::SignIn
            | Listing::NoTerminal
            | Listing::Fetching(_)
            | Listing::Unpacking
            | Listing::Unfetched(_) => {}
        }
    }
    all
}

fn views() -> Vec<ConnectorView> {
    let links = vec![
        Link::Unknown,
        Link::Connected,
        Link::Disconnected,
        Link::Missing,
        Link::Unread,
    ];
    for l in &links {
        match l {
            Link::Unknown | Link::Connected | Link::Disconnected | Link::Missing | Link::Unread => {
            }
        }
    }
    let usage = ConnectorUsage {
        windows: BTreeMap::from([(
            s(),
            Window {
                used: 0.5,
                resets_at: Some(1),
                seen_at: 2,
            },
        )]),
        plan: Some(s()),
        resets: Some(2),
        month: crate::tally::Spend {
            micros: 3,
            speeds: BTreeMap::from([(s(), 1)]),
        },
        today_moves: vec![crate::usage::Moved(1, s(), s())],
        ..ConnectorUsage::default()
    };
    // Each kind once, the links and the listings in turn.
    links
        .into_iter()
        .cycle()
        .zip(kinds())
        .zip(listings().into_iter().cycle())
        .map(|((link, kind), listing)| ConnectorView {
            config: connector(kind),
            link,
            usage: usage.clone(),
            limited: Some(1),
            limited_models: BTreeMap::from([(s(), 2)]),
            modes: Mode::ALL.to_vec(),
            listing: Some(listing),
            cli: Some(crate::clis::CliView {
                name: s(),
                version: s(),
                update: Some(s()),
                state: match link {
                    Link::Unknown | Link::Missing => crate::clis::CliState::Broken,
                    Link::Connected | Link::Unread => crate::clis::CliState::Updating,
                    Link::Disconnected => crate::clis::CliState::Failed(s()),
                },
            }),
            offered: vec![alpaa_connectors::OfferedModel {
                id: s(),
                model: s(),
                name: s(),
                about: s(),
                efforts: vec![s()],
                default_effort: Some(s()),
                speeds: vec![alpaa_connectors::OfferedSpeed {
                    id: s(),
                    name: s(),
                    about: s(),
                }],
            }],
            commands: vec![alpaa_connectors::OfferedCommand {
                name: s(),
                description: s(),
                hint: s(),
                aliases: vec![s()],
            }],
            in_folders: vec![crate::slash::FolderCommands {
                folders: vec![s().into()],
                commands: Vec::new(),
            }],
            images: true,
            apart: true,
            follows_cli: true,
            usage_place: 1,
        })
        .collect()
}

/// Every command; the match below makes adding one fail to build until it is here.
fn commands() -> Vec<Command> {
    let all = vec![
        Command::debug_state {},
        Command::working {},
        Command::hold {},
        Command::release {},
        Command::move_out {
            open: vec![s()],
            back: vec![s()],
            leave: crate::moving::Leave::AtOnce,
        },
        Command::open { id: s() },
        Command::load {
            id: s(),
            from: 1,
            to: 2,
        },
        Command::create_as { id: s() },
        Command::create_in {
            id: s(),
            folders: vec!["/a".into()],
        },
        Command::seen { id: s(), base: s() },
        Command::send {
            id: s(),
            text: s(),
            files: vec![attachment()],
        },
        Command::send_answer {
            id: s(),
            text: s(),
            files: vec![attachment()],
            cards: vec![s()],
        },
        Command::send_now {
            id: s(),
            text: s(),
            files: vec![attachment()],
        },
        Command::put_file {
            name: s(),
            data: crate::files::Bytes(std::sync::Arc::from(&b"s"[..])),
        },
        Command::attach {
            id: s(),
            files: vec![attachment()],
        },
        Command::file { id: s() },
        Command::put_path { path: s().into() },
        Command::picture { id: s(), side: 1 },
        Command::add_files {
            id: s(),
            files: vec![attachment()],
        },
        Command::remove_file { id: s(), file: s() },
        Command::send_queued { id: s(), q: 1 },
        Command::unqueue { id: s(), q: 1 },
        Command::stop { id: s() },
        Command::stop_jobs {
            id: s(),
            job: Some(s()),
        },
        Command::job_output { id: s(), job: s() },
        Command::scripts { id: s() },
        Command::start_script { id: s(), name: s() },
        Command::stop_script { id: s(), name: s() },
        Command::script_output {
            id: s(),
            name: s(),
            seen: 1,
        },
        Command::cli_child {
            parent: s(),
            text: s(),
            folders: vec!["/a".into()],
            pick: Some(pick()),
            preset: Some(s()),
        },
        Command::cli_mail {
            from: s(),
            to: s(),
            text: s(),
        },
        Command::cli_send { id: s(), text: s() },
        Command::cli_stop {
            id: s(),
            from: Some(s()),
        },
        Command::cli_reply {
            id: s(),
            after: Some(1),
        },
        Command::cli_tail { id: s(), n: 1 },
        Command::project_icon { key: "/a".into() },
        Command::used { id: s() },
        Command::cli_agents { id: s() },
        Command::cli_agent { id: s(), call: s() },
        Command::resume { id: s() },
        Command::rename {
            id: s(),
            title: s(),
        },
        Command::set_draft {
            id: s(),
            draft: s(),
        },
        Command::command_next { id: s(), text: s() },
        Command::templates {
            folders: vec!["f".into()],
        },
        Command::set_pick {
            id: s(),
            pick: pick(),
        },
        Command::set_mode {
            id: s(),
            mode: Some(Mode::ALL[0]),
        },
        Command::set_profile {
            id: s(),
            profile: Some(s()),
        },
        Command::save_preset { id: Some(s()) },
        Command::apply_preset {
            id: Some(s()),
            name: s(),
        },
        Command::edit_preset {
            name: s(),
            new_name: s(),
            when: s(),
        },
        Command::remove_preset { name: s() },
        Command::set_wake {
            id: s(),
            words: s(),
        },
        Command::remove_wake { id: s(), name: s() },
        Command::pause_wake {
            id: s(),
            name: s(),
            paused: true,
        },
        Command::put_wake {
            id: s(),
            at: 0,
            wake: crate::wake::Wake {
                name: s(),
                every: crate::wake::Every::Minutes(10),
                text: s(),
                left: Some(2),
                until: Some(3),
                next: 4,
                waiting: true,
                late: true,
                paused: true,
            },
        },
        Command::worklist_new {
            project: Some("/a".into()),
            title: s(),
        },
        Command::worklist_add {
            list: s(),
            item: crate::worklists::NewItem {
                title: s(),
                what: s(),
                done_when: s(),
                after: vec![1],
            },
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Title(s()),
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Rules(s()),
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Parallel(3),
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Profiles {
                executor: Some(s()),
                reviewer: Some(s()),
            },
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Texts {
                item: 1,
                title: s(),
                what: s(),
                done_when: s(),
            },
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::After {
                item: 1,
                after: vec![2],
            },
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Move {
                item: 1,
                before: Some(2),
            },
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::State {
                item: 1,
                state: crate::worklists::State::Done,
            },
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Release { item: 1 },
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Remove { item: 1 },
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Hold {
                item: 1,
                by: s(),
                from: 2,
            },
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Note { item: 1, text: s() },
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Trash(true),
        },
        Command::worklist_edit {
            list: s(),
            edit: crate::worklists::Edit::Review { item: 1 },
        },
        Command::worklist_run {
            list: s(),
            on: true,
            from: Some(s()),
        },
        Command::worklist_export { list: s() },
        Command::worklist_import {
            project: Some("/a".into()),
            text: s(),
        },
        Command::new_schedule { from: Some(s()) },
        Command::schedule_words {
            from: Some(s()),
            words: s(),
        },
        Command::edit_schedule {
            id: s(),
            edit: crate::schedules::Edit::Name(s()),
        },
        Command::edit_schedule {
            id: s(),
            edit: crate::schedules::Edit::Text(s()),
        },
        Command::edit_schedule {
            id: s(),
            edit: crate::schedules::Edit::When(s()),
        },
        Command::edit_schedule {
            id: s(),
            edit: crate::schedules::Edit::Folders(vec!["/a".into()]),
        },
        Command::edit_schedule {
            id: s(),
            edit: crate::schedules::Edit::Pick(Some(pick())),
        },
        Command::edit_schedule {
            id: s(),
            edit: crate::schedules::Edit::Mode(Some(Mode::ALL[0])),
        },
        Command::edit_schedule {
            id: s(),
            edit: crate::schedules::Edit::Settle(false),
        },
        Command::edit_schedule {
            id: s(),
            edit: crate::schedules::Edit::Paused(true),
        },
        Command::remove_schedule { id: s() },
        Command::put_schedule {
            at: 0,
            schedule: schedule(),
        },
        Command::run_schedule { id: s() },
        Command::put_preset {
            at: 0,
            preset: crate::presets::Preset {
                name: s(),
                connector: s(),
                model: s(),
                effort: Some(s()),
                speed: Some(s()),
                mode: Some(Mode::ALL[0]),
                when: s(),
                more: toml::Table::new(),
            },
        },
        Command::ready_now {},
        Command::apply_agent {
            id: s(),
            name: s(),
            pick: Some(pick()),
        },
        Command::cli_pick {
            id: s(),
            preset: Some(s()),
            pick: Some(pick()),
        },
        Command::set_ready_agent {
            changed: crate::ready::Changed {
                name: s(),
                connector: Some(s()),
                model: Some(s()),
                effort: Some(s()),
                mode: Some(Mode::ALL[0]),
                when: Some(s()),
                hidden: true,
                more: toml::Table::new(),
            },
        },
        Command::set_unreleased { id: s(), on: true },
        Command::set_review {
            id: s(),
            on: Some(false),
        },
        Command::set_web {
            id: s(),
            on: Some(true),
        },
        Command::answer {
            id: s(),
            approval: s(),
            decision: Decision::Allow,
        },
        Command::answer_question {
            id: s(),
            n: 1,
            k: 2,
            answer: alpaa_core::Answer::Picked(vec![0]),
        },
        Command::accept_questions {
            id: s(),
            sets: vec![1],
        },
        Command::change_question {
            id: s(),
            n: 1,
            k: 2,
        },
        Command::always {
            id: s(),
            n: 1,
            k: 2,
        },
        Command::always_undo {
            rule: crate::questions::always::Rule {
                path: std::path::PathBuf::from(s()),
                line: s(),
                inserted: s(),
                at: 1,
                replaced: Some(s()),
                made_file: true,
            },
        },
        Command::set_auto_answers {
            id: s(),
            on: Some(true),
        },
        Command::set_subagents {
            id: s(),
            limits: Some(crate::subchats::limits::Limits {
                total: std::num::NonZeroU32::new(3),
                each: std::num::NonZeroU32::new(1),
                a1pa_only: true,
            }),
        },
        Command::subagent_status { id: s() },
        Command::continue_with_python {
            id: s(),
            python_only: true,
        },
        Command::browser_state {
            owner: s(),
            page: Some(1),
            serial: 2,
        },
        Command::browser_installing {},
        Command::browser_serving {},
        Command::browser_profiles {},
        Command::browser_import_profile {
            owner: s(),
            profile: s(),
        },
        Command::bench {
            owner: s(),
            command: crate::bench::Command::List,
        },
        Command::bench {
            owner: s(),
            command: crate::bench::Command::Capture { window: 1 },
        },
        Command::bench {
            owner: s(),
            command: crate::bench::Command::Click {
                window: 1,
                x: 2,
                y: 3,
            },
        },
        Command::bench {
            owner: s(),
            command: crate::bench::Command::Text {
                window: 1,
                text: s(),
            },
        },
        Command::bench {
            owner: s(),
            command: crate::bench::Command::Key {
                window: 1,
                key: s(),
            },
        },
        Command::bench {
            owner: s(),
            command: crate::bench::Command::Close { window: 1 },
        },
        Command::browser_action {
            owner: s(),
            command: crate::browser::interface::Command::Navigate { page: 1, url: s() },
        },
        Command::browser_action {
            owner: s(),
            command: crate::browser::interface::Command::ZoomBy {
                page: 1,
                change: 0.25,
            },
        },
        Command::browser_action {
            owner: s(),
            command: crate::browser::interface::Command::CycleAppearance { page: 1 },
        },
        Command::browser_action {
            owner: s(),
            command: crate::browser::interface::Command::Use { user: false },
        },
        Command::room_open { id: s() },
        Command::room_new {
            name: s(),
            with: vec![s()],
        },
        Command::room_change {
            room: s(),
            change: crate::rooms::Change::Add { id: s() },
        },
        Command::room_change {
            room: s(),
            change: crate::rooms::Change::Remove { id: s() },
        },
        Command::room_change {
            room: s(),
            change: crate::rooms::Change::Connect { id: s(), on: true },
        },
        Command::room_merge {
            from: s(),
            into: s(),
        },
        Command::room_put {
            room: s(),
            held: room(),
        },
        Command::trash { id: s() },
        Command::restore { id: s() },
        Command::detach { id: s() },
        Command::reattach { id: s(), to: s() },
        Command::tidy { id: s() },
        Command::untidy {
            id: s(),
            ids: vec![s()],
        },
        Command::stop_all { id: s() },
        Command::set_pinned {
            id: s(),
            at: Some(1),
        },
        Command::goal {
            id: s(),
            words: s(),
        },
        Command::goal_restore {
            id: s(),
            goal: Some(goal()),
        },
        Command::goal_limit {
            id: s(),
            limit: Some(crate::goal::Limit {
                rounds: Some(1),
                minutes: Some(2),
            }),
        },
        Command::set_snoozed {
            id: s(),
            until: Some(1),
        },
        Command::set_settled {
            id: s(),
            settled: true,
        },
        Command::set_project {
            key: "/a".into(),
            state: crate::projects::ProjectState {
                name: Some(s()),
                closed: true,
                pinned: Some(1),
                account: Some(s()),
                editor: Some(s()),
                icon: Some(s()),
                dev: true,
                sync_off: true,
                orchestrator: Some(s()),
                requests_url: Some(s()),
                requests_token: Some(s()),
                requests_auto_relay_off: true,
            },
        },
        Command::refresh_requests {
            project: Some("/a".into()),
        },
        Command::start_request {
            project: "/a".into(),
            id: 1,
        },
        Command::drop_request {
            project: "/a".into(),
            id: 1,
            reason: Some(s()),
        },
        Command::send_request {
            project: "/a".into(),
            id: 1,
            target_conv: s(),
            pick: Some(pick()),
            text: s(),
        },
        Command::rephrase_request {
            project: "/a".into(),
            id: 1,
            draft: s(),
            target_pick: Some(pick()),
        },
        Command::stop_rephrase_request {
            project: "/a".into(),
        },
        Command::side_chat { id: s() },
        Command::side_ask {
            id: s(),
            question: s(),
        },
        Command::side_stop { id: s() },
        Command::side_bring { id: s() },
        Command::side_clear { id: s() },
        Command::side_restore { id: s() },
        Command::fresh_brief { id: s() },
        Command::fresh_stop { id: s() },
        Command::run_plan {
            id: s(),
            words: s(),
            mode: Some(Mode::Edits),
        },
        Command::fresh_start {
            id: s(),
            brief: s(),
        },
        Command::branch {
            id: s(),
            at: 1,
            text: Some(s()),
        },
        Command::fork {
            id: s(),
            through: Some(1),
        },
        Command::search {
            query: s(),
            limit: 1,
        },
        Command::recall {
            query: s(),
            limit: 1,
        },
        Command::keep_cleared { text: s() },
        Command::sent_in {
            id: s(),
            query: s(),
            limit: 1,
        },
        Command::sent_text { id: s(), first: 1 },
        Command::files_in {
            id: s(),
            query: s(),
            most: 1,
        },
        Command::file_picked {
            id: s(),
            path: s(),
            lines: Some((2, 3)),
            join: true,
        },
        Command::machine {},
        Command::end_processes { id: s() },
        Command::export {
            id: s(),
            format: crate::export::Format::Markdown,
            steps: true,
        },
        Command::export {
            id: s(),
            format: crate::export::Format::Json,
            steps: false,
        },
        Command::read_conversation {
            id: s(),
            from: Some(1),
        },
        Command::send_outside { id: s(), text: s() },
        Command::context {
            from: s(),
            shape: crate::plus::context::Shape::Points,
        },
        Command::add_folder {
            id: s(),
            folder: s().into(),
        },
        Command::remove_folder {
            id: s(),
            folder: s().into(),
        },
        Command::set_folders {
            id: s(),
            folders: vec![s().into()],
        },
        Command::login {
            connector: connector(ConnectorKind::OpenaiApi),
        },
        Command::add_connector {
            connector: connector(ConnectorKind::OpenaiApi),
        },
        Command::registry {},
        Command::add_from_registry {
            listed: crate::agents::registry::Listed {
                id: s(),
                name: s(),
                version: s(),
                about: Some(s()),
                start: crate::agents::registry::Start::Program {
                    archive: s(),
                    sha256: s(),
                    cmd: s(),
                    args: vec![s()],
                    env: vec![(s(), s())],
                },
            },
        },
        Command::edit_instance {
            id: s(),
            edit: crate::instance::InstanceEdit {
                program: s(),
                folder: s(),
                args: s(),
                env: vec![(s(), Some(s())), (s(), None)],
                sensitive: vec![s()],
                models: s(),
            },
        },
        Command::check_accounts {},
        Command::read_usage {},
        Command::use_reset { connector: s() },
        Command::analytics {
            from: 1,
            to: 2,
            rank: crate::timing::Rank::Build,
        },
        Command::instructions { id: s() },
        Command::optimize {
            id: s(),
            pick: Some(pick()),
        },
        Command::optimize_undo { id: s() },
        Command::add_tool_rules {
            rules: vec![crate::tool_rules::ToolRule {
                source: crate::tool_rules::Source::ToolFile,
                title: s(),
                about: s(),
                text: s(),
                path: s().into(),
                folder: s().into(),
            }],
        },
        Command::tool_rules_undo {
            added: vec![crate::tool_rules::add::Added {
                path: s().into(),
                before: Some(s()),
                after: s(),
                rules: 1,
            }],
        },
        Command::work_in_copy {
            id: s(),
            from: crate::copies::CopyFrom::Pr(1),
        },
        Command::prepare_copy { id: s() },
        Command::update_cli { connector: s() },
        Command::sign_in_apart { connector: s() },
        Command::install_agent { connector: s() },
        Command::found_clis {},
        Command::look_for_worked {},
        Command::look_unfinished { id: s() },
        Command::open_at {
            target: "/a/b.rs".into(),
            line: 3,
            key: Some("/a".into()),
        },
        Command::set_project_dev {
            key: "/a".into(),
            dev: true,
        },
        Command::program_seen { id: s() },
        Command::forge_item {
            folder: "/a".into(),
            number: 1,
        },
        Command::add_account {
            kind: ConnectorKind::AnthropicAccount,
            name: s(),
        },
        Command::refresh_models { connector: s() },
        Command::models_touched { id: s() },
        Command::conversations {},
        Command::connectors {},
        Command::config {},
        Command::set_signature {
            signature: crate::palette::Signature::default(),
        },
        Command::set_tui_theme {
            theme: crate::config::TuiTheme::Terminal,
        },
        Command::apply_setting {
            change: crate::setting_list::Change::AgentShell(crate::config::AgentShell::PowerShell),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::AgentApps(true),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::PutAway(7),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::ThreadView(crate::fold::ThreadView::Turns),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::AutoSwitch(true),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::ResumeTurns(true),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::ResumeTurns(false),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::LongCache(true),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::Notifications(false),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::DefaultMode(Mode::Auto),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::Subagents(crate::subchats::limits::Limits {
                total: std::num::NonZeroU32::new(3),
                each: std::num::NonZeroU32::new(1),
                a1pa_only: true,
            }),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::TerminalInline(true),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::Theme(crate::config::ThemeChoice::Light),
        },
        Command::apply_setting {
            change: crate::setting_list::Change::Language(crate::lang::LanguageChoice::French),
        },
        Command::switch_change {
            change: crate::setting_list::SwitchChange::Strategy(
                crate::chat::Strategy::ExpiresFirst,
            ),
        },
        Command::switch_change {
            change: crate::setting_list::SwitchChange::Line {
                short: true,
                pct: 85,
            },
        },
        Command::switch_change {
            change: crate::setting_list::SwitchChange::Strategy(crate::chat::Strategy::WeekFirst),
        },
        Command::switch_change {
            change: crate::setting_list::SwitchChange::WeekFollows,
        },
        Command::switch_change {
            change: crate::setting_list::SwitchChange::Own {
                connector: s(),
                pct: Some(80),
            },
        },
        Command::switch_change {
            change: crate::setting_list::SwitchChange::Out {
                connector: s(),
                out: true,
            },
        },
        Command::switch_change {
            change: crate::setting_list::SwitchChange::Paid {
                connector: s(),
                paid: true,
            },
        },
        Command::switch_change {
            change: crate::setting_list::SwitchChange::Move {
                connector: s(),
                by: -1,
            },
        },
        Command::redirect_change {
            change: crate::redirect::RedirectChange::Add(crate::redirect::ModelRedirect {
                from: s(),
                connector: s(),
                model: s(),
                effort: Some(s()),
                enabled: true,
                more: toml::Table::new(),
            }),
        },
        Command::redirect_change {
            change: crate::redirect::RedirectChange::Update {
                key: s(),
                from: Some(s()),
                target: Some((s(), s())),
                effort: Some(Some(s())),
            },
        },
        Command::redirect_change {
            change: crate::redirect::RedirectChange::SetEnabled {
                from: s(),
                enabled: false,
            },
        },
        Command::redirect_change {
            change: crate::redirect::RedirectChange::Remove { from: s() },
        },
        Command::redirect_change {
            change: crate::redirect::RedirectChange::Restore {
                index: 0,
                rule: crate::redirect::ModelRedirect {
                    from: s(),
                    connector: s(),
                    model: s(),
                    effort: None,
                    enabled: true,
                    more: toml::Table::new(),
                },
            },
        },
        Command::set_image_order { order: vec![s()] },
        Command::set_commit_model {
            pick: Some(alpaa_core::Pick {
                connector: s(),
                model: s(),
                effort: None,
                speed: None,
            }),
        },
        Command::skills_in { id: s() },
        Command::set_skill {
            name: s(),
            mode: crate::skills::Mode::Offered,
        },
        Command::mcp_servers { id: Some(s()) },
        Command::set_mcp_off {
            id: Some(s()),
            name: s(),
            off: true,
        },
        Command::open_pairing {},
        Command::close_pairing {},
        Command::answer_phone {
            key: s(),
            accept: true,
        },
        Command::import_list {},
        Command::import_listing {},
        Command::import_list_file { path: s().into() },
        Command::import_chosen {
            chosen: vec![crate::import::Chosen {
                origin: crate::import::Origin::ClaudeCode,
                key: s(),
                path: s().into(),
            }],
        },
    ];
    for c in &all {
        match c {
            Command::debug_state { .. }
            | Command::working { .. }
            | Command::hold { .. }
            | Command::release { .. }
            | Command::move_out { .. }
            | Command::open { .. }
            | Command::load { .. }
            | Command::create_as { .. }
            | Command::create_in { .. }
            | Command::seen { .. }
            | Command::send { .. }
            | Command::send_answer { .. }
            | Command::send_now { .. }
            | Command::send_queued { .. }
            | Command::unqueue { .. }
            | Command::put_file { .. }
            | Command::attach { .. }
            | Command::file { .. }
            | Command::put_path { .. }
            | Command::picture { .. }
            | Command::add_files { .. }
            | Command::remove_file { .. }
            | Command::stop { .. }
            | Command::stop_jobs { .. }
            | Command::job_output { .. }
            | Command::scripts { .. }
            | Command::start_script { .. }
            | Command::stop_script { .. }
            | Command::script_output { .. }
            | Command::cli_child { .. }
            | Command::cli_mail { .. }
            | Command::cli_send { .. }
            | Command::cli_stop { .. }
            | Command::cli_reply { .. }
            | Command::cli_tail { .. }
            | Command::project_icon { .. }
            | Command::used { .. }
            | Command::cli_agents { .. }
            | Command::cli_agent { .. }
            | Command::resume { .. }
            | Command::rename { .. }
            | Command::set_draft { .. }
            | Command::command_next { .. }
            | Command::templates { .. }
            | Command::set_pick { .. }
            | Command::set_mode { .. }
            | Command::set_profile { .. }
            | Command::save_preset { .. }
            | Command::apply_preset { .. }
            | Command::edit_preset { .. }
            | Command::remove_preset { .. }
            | Command::put_preset { .. }
            | Command::set_ready_agent { .. }
            | Command::ready_now {}
            | Command::apply_agent { .. }
            | Command::cli_pick { .. }
            | Command::set_wake { .. }
            | Command::remove_wake { .. }
            | Command::pause_wake { .. }
            | Command::put_wake { .. }
            | Command::new_schedule { .. }
            | Command::schedule_words { .. }
            | Command::edit_schedule { .. }
            | Command::remove_schedule { .. }
            | Command::put_schedule { .. }
            | Command::run_schedule { .. }
            | Command::worklist_new { .. }
            | Command::worklist_add { .. }
            | Command::worklist_edit { .. }
            | Command::worklist_run { .. }
            | Command::worklist_export { .. }
            | Command::worklist_import { .. }
            | Command::set_review { .. }
            | Command::set_web { .. }
            | Command::set_unreleased { .. }
            | Command::answer { .. }
            | Command::answer_question { .. }
            | Command::accept_questions { .. }
            | Command::change_question { .. }
            | Command::always { .. }
            | Command::always_undo { .. }
            | Command::room_open { .. }
            | Command::room_new { .. }
            | Command::room_change { .. }
            | Command::room_merge { .. }
            | Command::room_put { .. }
            | Command::set_auto_answers { .. }
            | Command::set_subagents { .. }
            | Command::subagent_status { .. }
            | Command::continue_with_python { .. }
            | Command::browser_state { .. }
            | Command::browser_installing {}
            | Command::browser_serving {}
            | Command::browser_profiles {}
            | Command::browser_import_profile { .. }
            | Command::browser_action { .. }
            | Command::bench { .. }
            | Command::trash { .. }
            | Command::restore { .. }
            | Command::detach { .. }
            | Command::reattach { .. }
            | Command::tidy { .. }
            | Command::untidy { .. }
            | Command::stop_all { .. }
            | Command::set_pinned { .. }
            | Command::goal { .. }
            | Command::goal_restore { .. }
            | Command::goal_limit { .. }
            | Command::set_snoozed { .. }
            | Command::set_settled { .. }
            | Command::set_project { .. }
            | Command::side_chat { .. }
            | Command::side_ask { .. }
            | Command::side_stop { .. }
            | Command::side_bring { .. }
            | Command::side_clear { .. }
            | Command::side_restore { .. }
            | Command::fresh_brief { .. }
            | Command::fresh_stop { .. }
            | Command::run_plan { .. }
            | Command::fresh_start { .. }
            | Command::branch { .. }
            | Command::fork { .. }
            | Command::search { .. }
            | Command::recall { .. }
            | Command::keep_cleared { .. }
            | Command::sent_in { .. }
            | Command::sent_text { .. }
            | Command::files_in { .. }
            | Command::file_picked { .. }
            | Command::machine { .. }
            | Command::end_processes { .. }
            | Command::export { .. }
            | Command::read_conversation { .. }
            | Command::send_outside { .. }
            | Command::context { .. }
            | Command::add_folder { .. }
            | Command::remove_folder { .. }
            | Command::set_folders { .. }
            | Command::login { .. }
            | Command::add_connector { .. }
            | Command::edit_instance { .. }
            | Command::registry { .. }
            | Command::add_from_registry { .. }
            | Command::refresh_models { .. }
            | Command::models_touched { .. }
            | Command::check_accounts {}
            | Command::read_usage {}
            | Command::use_reset { .. }
            | Command::analytics { .. }
            | Command::instructions { .. }
            | Command::optimize { .. }
            | Command::optimize_undo { .. }
            | Command::add_tool_rules { .. }
            | Command::tool_rules_undo { .. }
            | Command::work_in_copy { .. }
            | Command::prepare_copy { .. }
            | Command::update_cli { .. }
            | Command::sign_in_apart { .. }
            | Command::install_agent { .. }
            | Command::found_clis {}
            | Command::look_for_worked {}
            | Command::look_unfinished { .. }
            | Command::open_at { .. }
            | Command::set_project_dev { .. }
            | Command::refresh_requests { .. }
            | Command::start_request { .. }
            | Command::drop_request { .. }
            | Command::send_request { .. }
            | Command::rephrase_request { .. }
            | Command::stop_rephrase_request { .. }
            | Command::program_seen { .. }
            | Command::forge_item { .. }
            | Command::add_account { .. }
            | Command::conversations {}
            | Command::connectors {}
            | Command::config {}
            | Command::set_signature { .. }
            | Command::set_tui_theme { .. }
            | Command::apply_setting { .. }
            | Command::switch_change { .. }
            | Command::redirect_change { .. }
            | Command::set_image_order { .. }
            | Command::set_commit_model { .. }
            | Command::skills_in { .. }
            | Command::set_skill { .. }
            | Command::mcp_servers { .. }
            | Command::set_mcp_off { .. }
            | Command::open_pairing {}
            | Command::close_pairing {}
            | Command::answer_phone { .. }
            | Command::import_list {}
            | Command::import_listing {}
            | Command::import_list_file { .. }
            | Command::import_chosen { .. } => {}
        }
    }
    all
}

/// The list of what the import knows of, as the host answers it: a row in each state, an export
/// in each shelf, an import of picked conversations under way and ended (the matches make adding
/// one fail to build).
fn listing() -> crate::import::Listing {
    use crate::import::{Found, Imported, Importing, Listing, Origin, Problem, Shelf, State};
    let states = vec![
        State::New,
        State::Imported(s()),
        State::Grown(s(), Some(2)),
        State::Grown(s(), None),
        State::Trashed,
        State::Empty,
    ];
    for st in &states {
        match st {
            State::New | State::Imported(_) | State::Grown(..) | State::Trashed | State::Empty => {}
        }
    }
    let shelves = vec![
        Shelf::Reading,
        Shelf::Read(3),
        Shelf::Failed(Problem::NotExport),
        Shelf::Failed(Problem::Unreadable(s())),
        Shelf::Failed(Problem::Disk(s())),
    ];
    for sh in &shelves {
        match sh {
            Shelf::Reading | Shelf::Read(_) | Shelf::Failed(_) => {}
        }
    }
    let origins = vec![
        Origin::ClaudeCode,
        Origin::Codex,
        Origin::Antigravity,
        Origin::Jsonl,
        Origin::ChatGpt,
        Origin::Claude,
    ];
    for o in &origins {
        match o {
            Origin::ClaudeCode
            | Origin::Codex
            | Origin::Antigravity
            | Origin::Jsonl
            | Origin::ChatGpt
            | Origin::Claude => {}
        }
    }
    Listing {
        rows: states
            .into_iter()
            .map(|state| (Origin::Codex, state))
            .chain(origins.into_iter().map(|o| (o, State::New)))
            .map(|(origin, state)| Found {
                origin,
                key: s(),
                path: s().into(),
                title: Some(s()),
                folder: Some(s()),
                last: Some(1),
                when: 2,
                messages: Some(3),
                state,
                read: true,
            })
            .collect(),
        scanned: true,
        done: false,
        exports: shelves.into_iter().map(|sh| (s().into(), sh)).collect(),
        importing: Some(Importing {
            done: 1,
            total: 2,
            waiting: false,
        }),
        imported: Some(Imported {
            n: 1,
            keys: vec![s()],
            ids: vec![s()],
            created: vec![s()],
            messages: 4,
            problem: Some(Problem::NotExport),
        }),
    }
}

/// Every side chat update, each failure among them; the matches make adding one fail to build.
fn sides() -> Vec<crate::side::SideUpdate> {
    use crate::side::{Aside, SideFailure, SideUpdate};
    let whys = [
        SideFailure::NoConnector,
        SideFailure::Limit(Some(1)),
        SideFailure::SignedOut(s()),
        SideFailure::Credit(s()),
        SideFailure::Refused(s()),
        SideFailure::Down,
    ];
    let mut all = vec![
        SideUpdate::Kept(vec![Aside {
            q: s(),
            a: s(),
            at: 1,
        }]),
        SideUpdate::Text { at: 1, text: s() },
        SideUpdate::Back {
            question: s(),
            why: None,
        },
    ];
    for why in whys {
        match why {
            SideFailure::NoConnector
            | SideFailure::Limit(_)
            | SideFailure::SignedOut(_)
            | SideFailure::Credit(_)
            | SideFailure::Refused(_)
            | SideFailure::Down => {}
        }
        all.push(SideUpdate::Back {
            question: s(),
            why: Some(why),
        });
    }
    for u in &all {
        match u {
            SideUpdate::Kept(_) | SideUpdate::Text { .. } | SideUpdate::Back { .. } => {}
        }
    }
    all
}

/// Every event that travels; the match below makes adding one fail to build until it is here.
fn events() -> Vec<EngineEvent> {
    let id = s;
    let mut all = vec![
        EngineEvent::Conversations(vec![meta()]),
        EngineEvent::Worklists(vec![worklist()]),
        EngineEvent::WorklistDone {
            list: s(),
            item: 1,
            text: s(),
        },
        EngineEvent::Schedules(vec![schedule(), {
            let mut cron = schedule();
            cron.every = crate::wake::Every::Cron(s());
            cron
        }]),
        EngineEvent::Worked(vec!["/a".into()]),
        EngineEvent::RulesJudged,
        EngineEvent::Projects(crate::projects::Projects {
            keys: [("/a/b".into(), "/a".into())].into(),
            states: [(
                "/a".into(),
                crate::projects::ProjectState {
                    name: Some(s()),
                    closed: true,
                    pinned: Some(1),
                    account: Some(s()),
                    editor: Some(s()),
                    icon: Some(s()),
                    dev: true,
                    sync_off: true,
                    orchestrator: Some(s()),
                    requests_url: Some(s()),
                    requests_token: Some(s()),
                    requests_auto_relay_off: true,
                },
            )]
            .into(),
        }),
        EngineEvent::Opened { id: id(), count: 1 },
        EngineEvent::Unopened { id: id() },
        EngineEvent::Messages {
            id: id(),
            from: 1,
            roots: roots(),
        },
        EngineEvent::Logged {
            id: id(),
            roots: roots(),
        },
        EngineEvent::Delta {
            id: id(),
            thought: true,
            text: s(),
        },
        EngineEvent::Restream { id: id() },
        EngineEvent::Draft {
            id: id(),
            text: s(),
        },
        EngineEvent::Drafted {
            id: id(),
            text: s(),
        },
        EngineEvent::Switched {
            id: id(),
            from: s(),
            to: s(),
            why: s(),
        },
        EngineEvent::Connectors(views()),
        EngineEvent::Context {
            id: id(),
            spread: crate::context::Spread {
                call: crate::context::Call::Turn,
                shares: vec![crate::context::Share {
                    part: crate::context::Part::Memory,
                    bytes: 1,
                    tokens: 1,
                }],
                skills: vec![crate::context::SkillShare {
                    name: s(),
                    bytes: 1,
                    tokens: 1,
                    whole: true,
                }],
                instructions: vec![crate::context::Instruction {
                    path: s().into(),
                    bytes: 1,
                    tokens: 1,
                }],
                window: 1,
                counted: Some(crate::context::Counted {
                    traffic: Some(Box::new(traffic())),
                    reported_only: true,
                    ..Default::default()
                }),
                average: Vec::new(),
                rate: crate::context::Rate {
                    centi: 1,
                    learned: true,
                },
            },
        },
    ];
    let states = [
        TurnState::Idle,
        TurnState::Running,
        TurnState::Waiting {
            why: s(),
            until: Some(1),
            limit: true,
            in_call: true,
        },
    ];
    for state in states {
        match state {
            TurnState::Idle | TurnState::Running | TurnState::Waiting { .. } => {}
        }
        all.push(EngineEvent::Turn {
            id: id(),
            state,
            began: Some(crate::Began {
                at: 1,
                opener: Some(2),
            }),
        });
    }
    all.extend(
        failures()
            .into_iter()
            .map(|failure| EngineEvent::Failure { id: id(), failure }),
    );
    all.extend(
        approvals()
            .into_iter()
            .map(|approval| EngineEvent::Approval { id: id(), approval }),
    );
    all.extend(
        decisions()
            .into_iter()
            .map(Some)
            .chain([None])
            .map(|decision| EngineEvent::Approved {
                id: id(),
                approval: s(),
                decision,
            }),
    );
    all.extend(
        Mode::ALL
            .into_iter()
            .map(|mode| EngineEvent::RanIn { id: id(), mode }),
    );
    all.push(EngineEvent::Jobs {
        id: id(),
        jobs: [
            alpaa_core::JobKind::Command,
            alpaa_core::JobKind::Monitor,
            alpaa_core::JobKind::Agent,
            alpaa_core::JobKind::Other,
        ]
        .into_iter()
        .map(|kind| alpaa_core::Job {
            id: s(),
            kind,
            what: s(),
            since: 1,
            agent: Some(s()),
        })
        .collect(),
    });
    all.push(EngineEvent::SpeedRan {
        id: id(),
        asked: Some(s()),
        ran: Some(s()),
        why: Some(s()),
    });
    all.push(EngineEvent::CliAgent {
        id: id(),
        agent: crate::cli_agents::CliAgent {
            call: s(),
            what: s(),
            kind: s(),
            started: 1,
            ended: Some(2),
            ok: true,
            background: true,
            cli: s(),
            traffic: vec![alpaa_core::ModelTraffic {
                model: s(),
                traffic: traffic(),
            }],
        },
    });
    all.push(EngineEvent::CliAgentEntry {
        id: id(),
        call: s(),
        n: 3,
        entry: crate::cli_agents::ThreadEntry {
            kind: alpaa_core::Kind::Agent,
            date: 1,
            text: s(),
        },
    });
    all.push(EngineEvent::Todos {
        id: id(),
        todos: [
            alpaa_core::TodoState::Pending,
            alpaa_core::TodoState::Doing,
            alpaa_core::TodoState::Done,
        ]
        .into_iter()
        .map(|state| alpaa_core::Todo {
            text: s(),
            state,
            doing: Some(s()),
        })
        .collect(),
    });
    all.extend(
        sides()
            .into_iter()
            .map(|update| EngineEvent::Side { id: id(), update }),
    );
    {
        use crate::fresh::BriefUpdate;
        use crate::side::SideFailure;
        for update in [
            BriefUpdate::Text(s()),
            BriefUpdate::Done(s()),
            BriefUpdate::Failed(None),
            BriefUpdate::Failed(Some(SideFailure::Down)),
        ] {
            all.push(EngineEvent::Brief { id: id(), update });
        }
    }
    all.push(EngineEvent::Unfinished(crate::unfinished::Marks {
        folder: "/a".into(),
        marks: vec![crate::unfinished::Mark {
            file: s(),
            line: 1,
            text: s(),
            waits: Some(s()),
        }],
        more: 1,
    }));
    all.push(EngineEvent::Scripts(vec![
        crate::scripts::Run {
            root: "r".into(),
            name: s(),
            service: true,
            state: crate::scripts::State::Healthy,
            port: Some(1),
            started: 1,
        },
        crate::scripts::Run {
            root: "r".into(),
            name: s(),
            service: false,
            state: crate::scripts::State::Failed(s()),
            port: None,
            started: 1,
        },
        crate::scripts::Run {
            root: "r".into(),
            name: s(),
            service: true,
            state: crate::scripts::State::NoAnswer,
            port: Some(1),
            started: 1,
        },
    ]));
    all.push(EngineEvent::CopyAside {
        ids: vec![id()],
        aside: crate::copies::Aside::Setup(vec![crate::copies::StepFailed {
            line: s(),
            why: crate::copies::StepWhy::Exit(Some(1)),
            said: Some(s()),
        }]),
    });
    all.push(EngineEvent::CopyAside {
        ids: vec![id()],
        aside: crate::copies::Aside::NotMadeAgain(s()),
    });
    use crate::git_sync::SyncSaid;
    for said in [
        SyncSaid::Synced {
            integrated: true,
            pushed: true,
            published: false,
            resolved: 2,
            both: vec![s()],
            kept: vec![s()],
        },
        SyncSaid::Changes,
        SyncSaid::Rewritten,
        SyncSaid::Signs,
        SyncSaid::Unusual,
        SyncSaid::Markers,
        SyncSaid::Hook {
            hook: s(),
            sent: true,
        },
        SyncSaid::SignIn,
        SyncSaid::Offline(s()),
        SyncSaid::Unsettled(s()),
        SyncSaid::Halfway,
        SyncSaid::Stopped,
        SyncSaid::Beside(vec![(s(), s())]),
        SyncSaid::NotBack(s()),
        SyncSaid::Failed(s()),
        SyncSaid::Undone,
    ] {
        all.push(EngineEvent::Synced {
            ids: vec![id()],
            said,
        });
    }
    use crate::own_git::GitBash;
    for git_bash in [
        GitBash::Ready,
        GitBash::Fetching { got: 1, of: 2 },
        GitBash::Unpacking,
        GitBash::Failed {
            why: crate::own_git::Why::Network(s()),
        },
        GitBash::Failed {
            why: crate::own_git::Why::System(s()),
        },
        GitBash::Failed {
            why: crate::own_git::Why::Fingerprint,
        },
        GitBash::Failed {
            why: crate::own_git::Why::Unpacked,
        },
        GitBash::Failed {
            why: crate::own_git::Why::Setup,
        },
        GitBash::Failed {
            why: crate::own_git::Why::Slow,
        },
        GitBash::Missing,
    ] {
        match git_bash {
            GitBash::Ready
            | GitBash::Fetching { .. }
            | GitBash::Unpacking
            | GitBash::Failed { .. }
            | GitBash::Missing => {}
        }
        all.push(EngineEvent::GitBash(git_bash));
    }
    use crate::update::{Unable, Update, Why};
    for update in [
        Update::Quiet,
        Update::Unavailable { why: Unable::Dev },
        Update::Unavailable {
            why: Unable::Portable,
        },
        Update::Unavailable {
            why: Unable::System,
        },
        Update::Idle,
        Update::Checking,
        Update::Latest,
        Update::Fetching { version: s() },
        Update::Installing { version: s() },
        Update::Ready { version: Some(s()) },
        Update::Ready { version: None },
        Update::Failed {
            why: Why::Network(s()),
        },
        Update::Failed { why: Why::Http(1) },
        Update::Failed { why: Why::Limited },
        Update::Failed { why: Why::Down },
        Update::Failed {
            why: Why::Fingerprint,
        },
        Update::Failed { why: Why::Setup(1) },
        Update::Failed {
            why: Why::System(s()),
        },
    ] {
        match &update {
            Update::Quiet
            | Update::Unavailable { .. }
            | Update::Idle
            | Update::Checking
            | Update::Latest
            | Update::Fetching { .. }
            | Update::Installing { .. }
            | Update::Ready { .. }
            | Update::Failed { .. } => {}
        }
        all.push(EngineEvent::Update(update));
    }
    all.push(EngineEvent::Pairing(crate::phone::PairingView {
        code: Some(s()),
        asking: Some(crate::phone::AskingPhone {
            key: s(),
            name: Some(s()),
        }),
        paired: true,
        no_network: true,
    }));
    all.extend([
        EngineEvent::ResetSpent {
            connector: s(),
            said: Ok(alpaa_connectors::ResetOutcome::Reset),
        },
        EngineEvent::ResetSpent {
            connector: s(),
            said: Err(s()),
        },
        EngineEvent::Requests(vec![crate::requests::ProjectRequests {
            project: "/a".into(),
            url: s(),
            from_file: true,
            token_set: true,
            token_from_file: true,
            tasks: vec![crate::requests::RequestItem {
                id: 1,
                title: s(),
                details: s(),
                author: s(),
                state: s(),
                fixed: false,
                created_at: s(),
                started_at: Some(s()),
                f11: Some(crate::requests::TaskF11 {
                    report_id: 1,
                    last_report_id: 2,
                    occurrences: 2,
                    reason: s(),
                    discord_url: Some(s()),
                }),
            }],
            error: Some(s()),
            updated_at: Some(1),
        }]),
        EngineEvent::RequestsArrived(crate::requests::NewRequestNotice {
            project: "/a".into(),
            project_name: s(),
            count: 1,
            first_id: 1,
            first_title: s(),
        }),
        EngineEvent::RequestRephrase {
            project: "/a".into(),
            seq: 1,
            update: crate::requests::RephraseUpdate::Done(s()),
        },
    ]);
    for e in &all {
        match e {
            EngineEvent::Conversations(_)
            | EngineEvent::Projects(_)
            | EngineEvent::RulesJudged
            | EngineEvent::Worked(_)
            | EngineEvent::Schedules(_)
            | EngineEvent::Worklists(_)
            | EngineEvent::WorklistDone { .. }
            | EngineEvent::Opened { .. }
            | EngineEvent::Unopened { .. }
            | EngineEvent::Messages { .. }
            | EngineEvent::Logged { .. }
            | EngineEvent::Delta { .. }
            | EngineEvent::Restream { .. }
            | EngineEvent::Turn { .. }
            | EngineEvent::Failure { .. }
            | EngineEvent::Draft { .. }
            | EngineEvent::Drafted { .. }
            | EngineEvent::Switched { .. }
            | EngineEvent::Connectors(_)
            | EngineEvent::Context { .. }
            | EngineEvent::Approval { .. }
            | EngineEvent::Approved { .. }
            | EngineEvent::RanIn { .. }
            | EngineEvent::Jobs { .. }
            | EngineEvent::Todos { .. }
            | EngineEvent::CliAgent { .. }
            | EngineEvent::CliAgentEntry { .. }
            | EngineEvent::SpeedRan { .. }
            | EngineEvent::Side { .. }
            | EngineEvent::Brief { .. }
            | EngineEvent::CopyAside { .. }
            | EngineEvent::Synced { .. }
            | EngineEvent::Scripts(_)
            | EngineEvent::Unfinished(_)
            | EngineEvent::GitBash(_)
            | EngineEvent::Update(_)
            | EngineEvent::Pairing(_)
            | EngineEvent::ResetSpent { .. }
            | EngineEvent::Requests(_)
            | EngineEvent::RequestsArrived(_)
            | EngineEvent::RequestRephrase { .. }
            // Never travel inside Out::Event (Metas travels as Out::Metas; the others stay local).
            | EngineEvent::MovedOut
            | EngineEvent::Metas { .. }
            | EngineEvent::Git { .. }
            | EngineEvent::Phones(_) => {}
        }
    }
    all
}

fn analytics() -> crate::tally::Analytics {
    use crate::tally::{Analytics, ConversationShare, DayTotal, ModelShare, Share, Tokens};
    let share = Share {
        tokens: Tokens {
            input: 1,
            cache_read: 2,
            cache_write: 3,
            output: 4,
        },
        micros: 5,
    };
    Analytics {
        today: 2,
        first: 1,
        days: vec![DayTotal { day: 1, share }],
        from: 1,
        to: 2,
        total: share,
        paid_micros: 3,
        unpriced: true,
        year_cost_detail: true,
        saved_micros: 6,
        by_model: vec![ModelShare {
            connector: s(),
            model: s(),
            share,
            paid_micros: 3,
            unpriced: true,
            saved_micros: 6,
        }],
        top: vec![ConversationShare {
            id: s(),
            title: s(),
            trashed: true,
            share,
            time: crate::timing::Times([1, 2, 3, 4, 5]),
        }],
        rank: crate::timing::Rank::Build,
        turns: share,
        other: share,
        turns_unpriced: true,
        other_unpriced: true,
        time: crate::timing::Times([6, 7, 8, 9, 10]),
        reviews: crate::tally::Reviews {
            started: 1,
            findings: 2,
            addressed: 3,
        },
    }
}

fn lines() -> Vec<String> {
    let json = |v: serde_json::Result<String>| v.expect("serializes");
    let mut out = vec![json(serde_json::to_string(&Knock {
        a1pa: 1,
        who: Who::Terminal,
        build: s(),
        front: 1,
        token: s(),
    }))];
    for a in [
        Answer::Shown,
        Answer::Leaving,
        Answer::BenchHeld,
        Answer::Welcome {
            config: Box::new(config()),
            engine: 7,
        },
        Answer::OtherBuild { build: s() },
    ] {
        out.push(json(serde_json::to_string(&a)));
    }
    for command in commands() {
        out.push(json(serde_json::to_string(&Call {
            n: 1,
            command,
            again: None,
        })));
    }
    // A call sent again to another host says when it was first sent.
    out.push(json(serde_json::to_string(&Call {
        n: 2,
        command: Command::send {
            id: s(),
            text: s(),
            files: Vec::new(),
        },
        again: Some(1),
    })));
    let outs = events().into_iter().map(Out::Event).chain([
        Out::Reply {
            n: 1,
            value: serde_json::to_value(crate::debug_state::State {
                pid: 1,
                build: s(),
                at_ms: 2,
                conversations: vec![crate::debug_state::Conversation {
                    id: s(),
                    busy: true,
                    call_running: false,
                    retry_armed: true,
                    waiting_messages: 1,
                    turn_age_ms: Some(3),
                    messages: 4,
                }],
            })
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::Value::Null,
        },
        // What the machine runs for the conversations (`machine`).
        Out::Reply {
            n: 1,
            value: serde_json::to_value(crate::machine::Machine {
                conversations: vec![crate::machine::Ran {
                    id: s(),
                    procs: vec![crate::machine::Proc {
                        pid: 1,
                        parent: 2,
                        name: s(),
                        memory: 3,
                        cpu: Some(4),
                    }],
                }],
                load: Some(5),
            })
            .expect("serializes"),
        },
        // What the ready-made agents run on now (`ready::Now`).
        Out::Reply {
            n: 1,
            value: serde_json::to_value(vec![
                crate::ready::Now {
                    name: s(),
                    pick: Some(pick()),
                },
                crate::ready::Now {
                    name: s(),
                    pick: None,
                },
            ])
            .expect("serializes"),
        },
        // The files an `@` finds (`plus::files`).
        Out::Reply {
            n: 1,
            value: serde_json::to_value(crate::plus::files::Offered {
                rows: vec![s()],
                written: vec![s()],
                agent: true,
            })
            .expect("serializes"),
        },
        // The Analytics page, as the host answers them (`tally`).
        Out::Reply {
            n: 1,
            value: serde_json::to_value(analytics()).expect("serializes"),
        },
        // What "Optimize the instructions" offers, and its answers (`optimize`).
        Out::Reply {
            n: 1,
            value: serde_json::to_value(crate::optimize::Instructions {
                files: vec![crate::optimize::Found {
                    folder: s().into(),
                    rel: s(),
                    bytes: 1,
                }],
                agents: vec![crate::optimize::Agent {
                    pick: pick(),
                    label: s(),
                    ready: true,
                }],
                kept: true,
                growing: Some(crate::optimize::Found {
                    folder: s().into(),
                    rel: s(),
                    bytes: 1,
                }),
                settled: vec![s().into()],
                rules: vec![crate::tool_rules::ToolRule {
                    source: crate::tool_rules::Source::ClaudeMemory,
                    title: s(),
                    about: s(),
                    text: s(),
                    path: s().into(),
                    folder: s().into(),
                }],
            })
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<String, _>(crate::optimize::Refused::Disk(s())))
                .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<crate::copies::Made, _>(
                crate::copies::CopyFailed::NoBranch(s()),
            ))
            .expect("serializes"),
        },
        // A copy made, a setup step failed with its reason and its last words.
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Ok::<_, crate::copies::CopyFailed>(crate::copies::Made {
                copy: crate::copies::WorkCopy::default(),
                failed: vec![crate::copies::StepFailed {
                    line: s(),
                    why: crate::copies::StepWhy::Exit(Some(1)),
                    said: Some(s()),
                }],
            }))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Ok::<_, crate::optimize::Refused>(
                crate::optimize::Undone { put: 1, left: 1 },
            ))
            .expect("serializes"),
        },
        // What came of "Always" (`questions::always`).
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<String, _>(crate::questions::always::Refused::Io {
                file: s(),
                why: s(),
            }))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<String, _>(
                crate::questions::always::Refused::There { file: s() },
            ))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<String, _>(
                crate::questions::always::Refused::Nothing,
            ))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<String, _>(
                crate::questions::always::Refused::NotText { file: s() },
            ))
            .expect("serializes"),
        },
        // The list of what the import knows of (`import::listing`).
        Out::Reply {
            n: 1,
            value: serde_json::to_value(listing()).expect("serializes"),
        },
        // The skills and their states (`skills`).
        Out::Reply {
            n: 1,
            value: serde_json::to_value(crate::skills::Skills {
                reaches: true,
                list: vec![crate::skills::SkillView {
                    name: s(),
                    description: s(),
                    own: true,
                    mode: crate::skills::Mode::Present,
                    state: crate::skills::State::Offered,
                    reason: Some(crate::skills::Reason {
                        file: Some(s()),
                        folder: s(),
                    }),
                }],
            })
            .expect("serializes"),
        },
        // The user's MCP servers (`user_mcp`), one of each place and state, and a file that
        // does not read.
        Out::Reply {
            n: 1,
            value: serde_json::to_value({
                use crate::user_mcp::{McpList, Origin, ServerView, State};
                McpList {
                    of: Some(s()),
                    servers: [
                        (Origin::A1pa, State::Off),
                        (Origin::Project(s()), State::Unread),
                        (Origin::ClaudeCode, State::Waiting),
                        (Origin::Codex, State::Running(2)),
                    ]
                    .into_iter()
                    .map(|(origin, state)| ServerView {
                        name: s(),
                        origin,
                        how: s(),
                        state,
                    })
                    .collect(),
                    unread: vec![s()],
                }
            })
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(crate::subchats::limits::Status {
                own: Some(crate::subchats::limits::Limits {
                    total: std::num::NonZeroU32::new(3),
                    each: std::num::NonZeroU32::new(1),
                    a1pa_only: true,
                }),
                limits: crate::subchats::limits::Limits {
                    total: std::num::NonZeroU32::new(3),
                    each: std::num::NonZeroU32::new(1),
                    a1pa_only: true,
                },
                total_active: 2,
                each_active: 1,
            })
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(vec![crate::browser::interface::WireTab {
                number: 1,
                title: s(),
                url: s(),
                loading: true,
                controlled: true,
                recording: false,
                zoom: 1.5,
                appearance: 2,
                serial: 2,
                width: 800.,
                height: 600.,
                jpeg: Some(s()),
            }])
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(crate::bench::Snapshot {
                available: true,
                windows: vec![crate::bench::Window {
                    id: 1,
                    title: s(),
                    width: 800,
                    height: 600,
                    waiting: true,
                }],
                frame: Some(crate::bench::Frame {
                    window: 1,
                    width: 800,
                    height: 600,
                    png: std::sync::Arc::new(vec![1, 2, 3]),
                }),
            })
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(vec![crate::browser::profiles::Profile {
                id: s(),
                label: s(),
            }])
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Ok::<_, crate::browser::profiles::ImportError>(
                crate::browser::profiles::ImportReport {
                    imported: 1,
                    protected: 2,
                    partitioned: 3,
                    rejected: 4,
                    expired: 5,
                },
            ))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<crate::browser::profiles::ImportReport, _>(
                crate::browser::profiles::ImportError::Missing,
            ))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<crate::browser::profiles::ImportReport, _>(
                crate::browser::profiles::ImportError::Read,
            ))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<crate::browser::profiles::ImportReport, _>(
                crate::browser::profiles::ImportError::Browser,
            ))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<crate::browser::profiles::ImportReport, _>(
                crate::browser::profiles::ImportError::Stopped,
            ))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Err::<crate::browser::profiles::ImportReport, _>(
                crate::browser::profiles::ImportError::UserBrowser,
            ))
            .expect("serializes"),
        },
        // Which browser serves: the user's asks, serves, or a1pa's with the user's to offer.
        Out::Reply {
            n: 1,
            value: serde_json::to_value([
                crate::browser::Serving::Idle,
                crate::browser::Serving::Asking(crate::browser::Installed::Brave),
                crate::browser::Serving::User(crate::browser::Installed::Chrome),
                crate::browser::Serving::Own(Some(crate::browser::Installed::Edge)),
                crate::browser::Serving::Own(None),
            ])
            .expect("serializes"),
        },
        // The browser's installation progresses before any tab exists.
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Some(crate::browser::download::Progress::Fetching {
                got: 1,
                total: 2,
            }))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Some(crate::browser::download::Progress::Unpacking))
                .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(crate::history::Recall {
                items: [Some(s()), None]
                    .into_iter()
                    .map(|from| crate::history::Recalled {
                        text: s(),
                        date: 1,
                        from,
                        snippet: s(),
                        found: vec![0..1, 2..3],
                    })
                    .collect(),
                partial: true,
            })
            .expect("serializes"),
        },
        // The command line's answers: a journal read, a child started, the last messages.
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Some(crate::command_line::Reply {
                count: 1,
                text: s(),
                rest: true,
                asks: true,
                waiting: true,
                jobs: true,
                opened: true,
            }))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Ok::<_, String>(crate::command_line::Started {
                id: s(),
                said: s(),
            }))
            .expect("serializes"),
        },
        Out::Reply {
            n: 1,
            value: serde_json::to_value(Some(vec![crate::command_line::Logged {
                id: 1,
                kind: s(),
                text: s(),
            }]))
            .expect("serializes"),
        },
        Out::Failed { n: 1 },
        Out::List(vec![listed(&meta())]),
        Out::Metas {
            set: vec![listed(&meta())],
            gone: vec![s()],
        },
        Out::Config(Box::new(config())),
        Out::HandingOver,
        Out::QuitByUser,
        Out::CaughtUp,
    ]);
    out.extend(outs.map(|o| json(serde_json::to_string(&o))));
    // What only a phone is told, and how it introduces itself (`phone::bridge`).
    out.extend(crate::phone::bridge_sample_lines());
    out
}

#[test]
fn the_wire_keeps_its_shape() {
    // FNV-1a, 64 bits: the same on every toolchain.
    let mut print: u64 = 0xcbf2_9ce4_8422_2325;
    for b in lines().join("\n").bytes() {
        print ^= u64::from(b);
        print = print.wrapping_mul(0x0100_0000_01b3);
    }
    assert_eq!(
        print, SHAPE,
        "the protocol changed (BUILD {BUILD}): raise protocol!() in host/mod.rs, then set SHAPE to {print:#018x}"
    );
}
