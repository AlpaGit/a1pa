use std::sync::Arc;
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;

use super::DAY_MS;
use super::due::{When, due};
use crate::config::{ConnectorConfig, ConnectorKind, Paths};
use crate::conversations::{Meta, Parent, Session, fresh, now_ms};
use crate::files::Attachment;
use crate::{Engine, Options};

fn meta(id: &str, updated: i64) -> Meta {
    let mut m = fresh(id.into(), None, None, String::new(), Vec::new());
    m.updated = updated;
    m
}

fn ids_due(metas: &[Meta], put_away: u32, when: When, now: i64) -> Vec<String> {
    let borrowed: Vec<&Meta> = metas.iter().collect();
    due(&borrowed, &|m| m.id == "busy", put_away, when, now)
}

/// A family is due once settled for the days asked: settled by hand, from its last activity;
/// settled for its inactivity, from the end of the list's delay. Its branches go with it.
#[test]
fn a_family_is_due_once_settled_for_its_days() {
    let now = 100 * DAY_MS;
    let mut hand = meta("hand", now - 31 * DAY_MS);
    hand.settled = true;
    let mut branch = meta("hand-branch", now - 40 * DAY_MS);
    branch.parent = Some(Parent {
        id: "hand".into(),
        at: 2,
    });
    let mut recent = meta("recent", now - 29 * DAY_MS);
    recent.settled = true;
    // Inactive 36 days: settled after 7, so for 29 of them.
    let idle = meta("idle", now - 36 * DAY_MS);
    let older = meta("older", now - 38 * DAY_MS);
    let metas = [hand, branch, recent, idle, older];
    assert_eq!(
        ids_due(&metas, 7, When::After(30), now),
        ["hand", "hand-branch", "older"]
    );
    // The list never puts away for inactivity: only those settled by hand are.
    assert_eq!(
        ids_due(&metas, 0, When::After(30), now),
        ["hand", "hand-branch"]
    );
    assert_eq!(
        ids_due(&metas, 7, When::Now, now),
        ["hand", "hand-branch", "idle", "older", "recent"]
    );
}

/// What is alive stays, however old (pinned, at work, a wake-up, a question still asked), and
/// keeps what started it; a child at rest goes whatever its launcher's state, a wake-up there
/// included; answers already told hold nothing.
#[test]
fn what_is_alive_stays_and_keeps_its_tree_a_child_at_rest_goes() {
    let now = 100 * DAY_MS;
    let old = now - 60 * DAY_MS;
    let mut pinned = meta("pinned", old);
    pinned.pinned = Some(old);
    let mut woken = meta("woken", old);
    woken.wakes = serde_json::from_str(
        r#"[{"name":"ci","every":{"minutes":10},"text":"Look.","next":1789000000000}]"#,
    )
    .unwrap();
    let mut woken_child = meta("woken-child", old);
    woken_child.launched_by = Some("woken".into());
    let mut grandchild = meta("woken-grandchild", old);
    grandchild.launched_by = Some("woken-child".into());
    let lead = meta("lead", old);
    let mut middle = meta("middle", old);
    middle.launched_by = Some("lead".into());
    let mut busy = meta("busy", old);
    busy.launched_by = Some("middle".into());
    let mut asking = meta("asking", old);
    asking.questions =
        serde_json::from_str(r#"[{"n":1,"questions":[{"question":{"text":"Which?"}}]}]"#).unwrap();
    let mut told = meta("told", old);
    told.questions = serde_json::from_str(
        r#"[{"n":1,"questions":[{"question":{"text":"Which?"},"answer":{"answer":{"own":"This."},"told":true}}]}]"#,
    )
    .unwrap();
    let metas = [
        pinned,
        woken,
        woken_child,
        grandchild,
        lead,
        middle,
        busy,
        asking,
        told,
    ];
    assert_eq!(
        ids_due(&metas, 7, When::After(30), now),
        ["told", "woken-child", "woken-grandchild"]
    );
}

/// A recording eraser: the sessions it was asked to erase, by connector; for the sessions no
/// conversation names, `<connector> unnamed` and the names it was given, sorted.
type Asked = Arc<Mutex<Vec<(String, Vec<String>)>>>;

fn eraser(asked: &Asked) -> super::SessionEraser {
    let asked = Arc::clone(asked);
    Arc::new(move |c: &ConnectorConfig, _: &Paths, erase: super::Erase| {
        let n = match erase {
            super::Erase::Sessions(ids) => {
                let n = ids.len();
                asked.lock().push((c.id.clone(), ids));
                n
            }
            super::Erase::Unnamed { named, .. } => {
                let mut names: Vec<String> = named.iter().cloned().collect();
                names.sort();
                asked.lock().push((format!("{} unnamed", c.id), names));
                1
            }
        };
        Box::pin(async move { Ok(n) })
    })
}

fn connector(id: &str) -> ConnectorConfig {
    ConnectorConfig {
        id: id.into(),
        kind: ConnectorKind::Demo,
        name: id.into(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

/// Dates a file of the store two days back: past the collection's grace.
fn age(path: &std::path::Path) {
    let then = SystemTime::now() - Duration::from_secs(2 * 86_400);
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(then)
        .unwrap();
}

/// A conversation settled for its days goes to the trash, then, a month there, for good: its
/// folder, its place in the list, its agent's session (one another conversation still names
/// stays), and the files nothing else names; a file another conversation names stays.
#[test]
fn a_settled_conversation_goes_to_the_trash_then_for_good_with_what_is_only_its() {
    crate::saver::tests_without_disk_flush();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.inner.search.close();
    let asked: Asked = Arc::default();
    e.erase_sessions(eraser(&asked));
    e.set_config(|c| {
        c.connectors.push(connector("acct"));
        c.trash_settled_days = Some(7);
    });
    let doomed = e.create().id;
    let kept = e.create().id;
    let store = &e.inner.files;
    let only_its = store.put(b"only the doomed one's").unwrap();
    store.link(&only_its, Some("png"));
    let shared = store.put(b"named by both").unwrap();
    let orphan = store.put(b"named by nothing").unwrap();
    let fresh_orphan = store.put(b"named by nothing, kept today").unwrap();
    for hex in [&only_its, &shared, &orphan] {
        age(&store.path(hex));
    }
    let file = |hex: &str| Attachment {
        id: hex.into(),
        name: "a.png".into(),
    };
    let session = |id: &str| {
        Some(Session {
            connector: "acct".into(),
            id: id.into(),
            upto: 1,
            folder: String::new(),
        })
    };
    {
        let mut convs = e.inner.convs.lock();
        convs.update(&doomed, |m| {
            m.files = vec![file(&only_its), file(&shared)];
            m.sessions.session = session("s-doomed");
        });
        convs.update(&kept, |m| {
            m.files = vec![file(&shared)];
            m.pinned = Some(1);
        });
    }
    e.set_settled(&doomed, true);
    let t0 = now_ms();
    // The first pass after the start collects the files nothing names, nothing deleted.
    let done = rt.block_on(e.upkeep_at(t0 + 6 * DAY_MS));
    assert_eq!(
        (done.trashed, done.files),
        (0, 1),
        "settled for six days only"
    );
    let done = rt.block_on(e.upkeep_at(t0 + 8 * DAY_MS));
    assert_eq!((done.trashed, done.deleted), (1, 0));
    let meta = |id: &str| e.conversations().into_iter().find(|m| m.id == id);
    assert!(meta(&doomed).unwrap().trashed.is_some());
    let done = rt.block_on(e.upkeep_at(t0 + 31 * DAY_MS));
    assert_eq!((done.deleted, done.sessions, done.files), (1, 1, 1));
    assert!(meta(&doomed).is_none());
    assert!(meta(&kept).is_some());
    assert!(!dir.path().join("data/conversations").join(&doomed).exists());
    assert!(!dir.path().join("data/purging").exists());
    assert_eq!(
        *asked.lock(),
        vec![("acct".to_string(), vec!["s-doomed".to_string()])]
    );
    let files = dir.path().join("data/files");
    assert!(!files.join(&only_its).exists());
    assert!(!files.join(format!("{only_its}.png")).exists());
    assert!(!files.join(&orphan).exists());
    assert!(files.join(&shared).exists());
    assert!(files.join(&fresh_orphan).exists(), "within its grace");
    // Nothing of it comes back at the next start.
    e.shutdown();
    drop(e);
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    assert!(e.conversations().iter().all(|m| m.id != doomed));
    e.shutdown();
}

/// "Move settled conversations to the trash" takes every settled one at once, whatever its age;
/// emptying the trash then deletes them for good.
#[test]
fn settled_ones_go_to_the_trash_at_once_and_the_trash_empties() {
    crate::saver::tests_without_disk_flush();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.inner.search.close();
    let settled = e.create().id;
    let active = e.create().id;
    e.set_settled(&settled, true);
    assert_eq!(e.trash_settled(), vec![settled.clone()]);
    e.empty_trash(vec![settled.clone()]);
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while e.conversations().iter().any(|m| m.id == settled) {
        assert!(
            std::time::Instant::now() < deadline,
            "the trash was not emptied"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // The purge's task ends after the list is told: waited for before the folder is looked at.
    while e
        .inner
        .purge
        .running
        .load(std::sync::atomic::Ordering::Acquire)
    {
        assert!(std::time::Instant::now() < deadline, "the pass never ended");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(e.conversations().iter().any(|m| m.id == active));
    assert!(
        !dir.path()
            .join("data/conversations")
            .join(&settled)
            .exists()
    );
    e.shutdown();
}

/// A conversation deleted for good while a branch reads its past in its journal keeps that
/// journal, out of every list, until the branch goes too; the branch reads its whole past all
/// along, after a restart too.
#[test]
fn a_parent_deleted_for_good_keeps_its_journal_while_a_branch_reads_it() {
    use alpaa_core::Kind;
    use alpaa_memory::NewMsg;
    crate::saver::tests_without_disk_flush();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let start = || {
        let (e, _rx) = Engine::start_on(
            rt.handle().clone(),
            Options {
                paths: Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
            },
        );
        e.inner.search.close();
        e
    };
    let e = start();
    let parent = e.create().id;
    let chat = rt.block_on(e.inner.chat(&parent)).unwrap();
    chat.logged(|mem| {
        mem.push(vec![
            NewMsg::new(Kind::User, "one"),
            NewMsg::new(Kind::Agent, "two"),
            NewMsg::new(Kind::User, "three"),
        ])
    })
    .unwrap();
    let branch = e
        .inner
        .convs
        .lock()
        .create(
            None,
            Some(Parent {
                id: parent.clone(),
                at: 2,
            }),
            String::new(),
            Vec::new(),
        )
        .id;
    let b = rt.block_on(e.inner.chat(&branch)).unwrap();
    b.logged(|mem| mem.push(vec![NewMsg::new(Kind::User, "the branch's own")]))
        .unwrap();
    let folder = |id: &str| dir.path().join("data/conversations").join(id);
    e.inner.trash_set(&parent, None);
    let done = rt.block_on(super::delete(&e.inner, std::slice::from_ref(&parent)));
    assert_eq!(done.deleted, 1);
    assert!(e.conversations().iter().all(|m| m.id != parent));
    assert!(!folder(&parent).join("meta.json").exists());
    assert_eq!(b.mem.message(1).unwrap().text, "two");
    e.shutdown();
    drop(e);
    let e = start();
    assert!(e.conversations().iter().all(|m| m.id != parent));
    let b = rt.block_on(e.inner.chat(&branch)).unwrap();
    assert_eq!(b.mem.count(), 3);
    assert_eq!(b.mem.message(0).unwrap().text, "one");
    assert_eq!(b.mem.message(2).unwrap().text, "the branch's own");
    // The branch gone, nothing reads the kept journal: it goes with it.
    e.inner.trash_set(&branch, None);
    let done = rt.block_on(super::delete(&e.inner, std::slice::from_ref(&branch)));
    assert_eq!(done.deleted, 1);
    assert!(!folder(&branch).exists());
    assert!(!folder(&parent).exists());
    e.shutdown();
}

/// Conversation `id` started by `by`, as `start_chat` marks it.
fn launched(e: &Engine, id: &str, by: &str) {
    e.inner
        .convs
        .lock()
        .update(id, |m| m.launched_by = Some(by.into()));
}

/// The order left in the data folder deletes every settled conversation for good at the start,
/// without waiting in the trash, then goes: one an active conversation started too. An active
/// one stays, and a settled one whose child still asks a question keeps its tree.
#[test]
fn the_order_deletes_the_settled_ones_for_good_at_the_start() {
    crate::saver::tests_without_disk_flush();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.inner.search.close();
    let settled = e.create().id;
    let active = e.create().id;
    e.set_settled(&settled, true);
    let child = e.create().id;
    launched(&e, &child, &active);
    e.set_settled(&child, true);
    let keeper = e.create().id;
    let asking = e.create().id;
    launched(&e, &asking, &keeper);
    e.inner.convs.lock().update(&asking, |m| {
        m.questions =
            serde_json::from_str(r#"[{"n":1,"questions":[{"question":{"text":"Which?"}}]}]"#)
                .unwrap();
    });
    e.set_settled(&keeper, true);
    e.set_settled(&asking, true);
    let order = dir.path().join("data").join(super::DELETE_SETTLED);
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    std::fs::write(&order, b"").unwrap();
    let asked: Asked = Arc::default();
    e.erase_sessions(eraser(&asked));
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while order.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "the order was not carried out"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut ids: Vec<String> = e.conversations().into_iter().map(|m| m.id).collect();
    ids.sort_unstable();
    let mut stay = vec![active, keeper, asking];
    stay.sort_unstable();
    assert_eq!(ids, stay);
    for gone in [&settled, &child] {
        assert!(!dir.path().join("data/conversations").join(gone).exists());
    }
    e.shutdown();
}

/// The upkeep takes a settled child to the trash and then for good, though the conversation
/// that started it is still active.
#[test]
fn the_upkeep_takes_a_settled_child_of_an_active_conversation() {
    crate::saver::tests_without_disk_flush();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.inner.search.close();
    e.set_config(|c| {
        c.trash_settled_days = Some(7);
        c.put_away_days = Some(0);
    });
    let lead = e.create().id;
    let child = e.create().id;
    launched(&e, &child, &lead);
    e.set_settled(&child, true);
    let t0 = now_ms();
    let done = rt.block_on(e.upkeep_at(t0 + 8 * DAY_MS));
    assert_eq!((done.trashed, done.deleted), (1, 0));
    let done = rt.block_on(e.upkeep_at(t0 + 39 * DAY_MS));
    assert_eq!(done.deleted, 1);
    let ids: Vec<String> = e.conversations().into_iter().map(|m| m.id).collect();
    assert_eq!(ids, vec![lead]);
    e.shutdown();
}

/// A fork not opened yet (its journal is made at its first opening) reads its original's
/// journal all the same: the original deleted for good keeps it, and the fork opens on its past.
#[test]
fn a_fork_not_opened_yet_keeps_its_originals_journal() {
    use alpaa_core::Kind;
    use alpaa_memory::NewMsg;
    crate::saver::tests_without_disk_flush();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.inner.search.close();
    let original = e.create().id;
    e.seed(
        &original,
        vec![
            NewMsg::new(Kind::User, "one"),
            NewMsg::new(Kind::Agent, "two"),
        ],
    );
    // The seed lands on the engine's runtime: the fork is cut once both messages are logged,
    // never before (a loaded machine ran the fork first, and it saw nothing to read).
    rt.block_on(async {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while e.inner.chat(&original).await.map(|c| c.mem.count()) != Some(2) {
            assert!(std::time::Instant::now() < until, "the seeded messages");
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    });
    let fork = rt.block_on(e.fork(&original, None)).expect("forked");
    let folder = |id: &str| dir.path().join("data/conversations").join(id);
    assert!(!folder(&fork.id).join("main").exists(), "not opened yet");
    e.inner.trash_set(&original, None);
    let done = rt.block_on(super::delete(&e.inner, std::slice::from_ref(&original)));
    assert_eq!(done.deleted, 1);
    assert!(folder(&original).join("main").exists(), "kept for the fork");
    let chat = rt.block_on(e.inner.chat(&fork.id)).expect("the fork opens");
    assert_eq!(chat.mem.message(1).map(|r| r.text).as_deref(), Some("two"));
    e.shutdown();
}

/// Each pass asks for the sessions no conversation names in the ChatGPT account folders a1pa
/// keeps (an account's in the settings, and one a removed account left behind), giving the
/// sessions every conversation names, those in the trash included; never in a folder the user's
/// settings point at, nor for another kind of account.
#[test]
fn each_pass_asks_for_the_codex_threads_no_conversation_names() {
    crate::saver::tests_without_disk_flush();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.inner.search.close();
    let asked: Asked = Arc::default();
    e.erase_sessions(eraser(&asked));
    let account = |id: &str, kind: ConnectorKind, dir: Option<std::path::PathBuf>| {
        let mut c = connector(id);
        c.kind = kind;
        c.config_dir = dir;
        c
    };
    e.set_config(|c| {
        c.connectors
            .push(account("gpt", ConnectorKind::ChatgptAccount, None));
        c.connectors.push(account(
            "gpt-users",
            ConnectorKind::ChatgptAccount,
            Some(dir.path().join("users-codex")),
        ));
        c.connectors
            .push(account("other", ConnectorKind::Demo, None));
    });
    let accounts = e.inner.paths.accounts();
    for (id, login) in [
        ("gpt-old", "auth.json"),
        ("claude-old", ".credentials.json"),
    ] {
        std::fs::create_dir_all(accounts.join(id)).unwrap();
        std::fs::write(accounts.join(id).join(login), b"{}").unwrap();
    }
    let live = e.create().id;
    let trashed = e.create().id;
    {
        let mut convs = e.inner.convs.lock();
        for (id, session) in [(&live, "s-live"), (&trashed, "s-trashed")] {
            convs.update(id, |m| {
                m.sessions.session = Some(Session {
                    connector: "gpt".into(),
                    id: session.into(),
                    upto: 1,
                    folder: String::new(),
                });
            });
        }
    }
    assert!(e.trash(&trashed));
    let done = rt.block_on(e.upkeep_at(now_ms()));
    assert_eq!(done.orphans, 2);
    let names = vec!["s-live".to_string(), "s-trashed".to_string()];
    assert_eq!(
        *asked.lock(),
        vec![
            ("gpt unnamed".to_string(), names.clone()),
            ("gpt-old unnamed".to_string(), names),
        ]
    );
    e.shutdown();
}
