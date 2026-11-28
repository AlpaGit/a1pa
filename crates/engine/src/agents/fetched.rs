//! An agent's program that a1pa fetches for its user (docs/CONNECTORS.md §1.4): one the user
//! added from the registry, or the one a preset runs when the user's own install is not on this
//! machine (`Preset::registry`: Antigravity's ACP server, as its makers publish it in the
//! registry). The registry is read on the user's gesture, the program fetched, checked and
//! unpacked (`install`), then the connector starts it and is read; its card says how much came
//! meanwhile, or why it could not, with "Install" to try again. A connector removed stops its
//! fetch; what no connector runs any more leaves the disk at the next start.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::Mutex;

use super::registry::{self, Listed, Start};
use crate::Inner;
use crate::config::{ConnectorConfig, ConnectorKind};
use crate::servers::{Listing, Unfetched, next_read};

/// How long a scenario's machine pretends to fetch before it says it fetches nothing.
const PRETENDED: Duration = Duration::from_secs(60);

/// A fetch's key: its engine's data folder, then its connector. Two engines of one process (the
/// tests) each have their own connectors, whatever their ids.
type Key = (std::path::PathBuf, String);

/// The fetches under way, by engine and connector: a new one, or the connector removed, stops
/// the one before.
fn running() -> &'static Mutex<HashMap<Key, tokio::task::AbortHandle>> {
    static RUNNING: OnceLock<Mutex<HashMap<Key, tokio::task::AbortHandle>>> = OnceLock::new();
    RUNNING.get_or_init(Mutex::default)
}

/// Stops connector `id`'s fetch, if one runs (the connector is removed).
pub(crate) fn stop(inner: &Inner, id: &str) {
    // Allocated: the key's folder and id, once per removal.
    let key = (inner.paths.data.clone(), id.to_string());
    if let Some(task) = running().lock().remove(&key) {
        task.abort();
    }
}

/// The registry entry a1pa can fetch connector `c`'s program from: the one it came from, else
/// its preset's. None: not an agent, or nothing a1pa could fetch for it.
pub fn source(c: &ConnectorConfig) -> Option<&str> {
    let a = c.agent.as_ref()?;
    a.registry.as_deref().or_else(|| {
        a.preset
            .as_deref()
            .and_then(super::preset)
            .and_then(|p| p.registry)
    })
}

/// Sets connector `id`'s listing, while fetch `n` is the latest; whether it was.
fn tell(inner: &Inner, id: &str, n: u64, listing: Listing) -> bool {
    let mut listings = inner.servers.lock();
    match listings.get_mut(id) {
        Some(entry) if entry.0 == n => {
            entry.1 = listing;
            drop(listings);
            inner.emit_connectors();
            true
        }
        _ => false,
    }
}

/// Fetches connector `id`'s program: registry agent `listed` when the caller has it in hand,
/// else the entry `source` names, read from the registry first. A package has nothing to fetch:
/// the connector starts it by its tool. A scenario's machine fetches nothing.
pub(crate) fn fetch(inner: &Arc<Inner>, id: String, listed: Option<Listed>) {
    let n = next_read();
    // Owned: the listing is kept by connector until the fetch ends.
    inner
        .servers
        .lock()
        .insert(id.clone(), (n, Listing::Fetching(None)));
    inner.emit_connectors();
    let pretended = inner.pretend.get().is_some();
    let source = match &listed {
        Some(_) => None,
        // Owned: the task reads the registry for it.
        None => inner
            .config
            .read()
            .connector(&id)
            .and_then(|c| source(c).map(str::to_string)),
    };
    // Owned: the task keeps where the data is, and the engine to tell.
    let data = inner.paths.data.clone();
    let me = Arc::clone(inner);
    // Owned: the fetch's key, kept by the list of fetches and by the task that leaves it.
    let key = (data.clone(), id.clone());
    let mine = key.clone();
    // Held until the task is in the list: one that ends at once leaves it after, not before.
    let mut fetches = running().lock();
    let task = inner.rt.spawn(async move {
        let inner = me;
        if pretended {
            tokio::time::sleep(PRETENDED).await;
            tell(&inner, &id, n, Listing::Unfetched(Unfetched::Scenario));
            return;
        }
        let got = async {
            let l = match (listed, source) {
                (Some(l), _) => l,
                (None, Some(entry)) => {
                    let list = registry::read_list(false).await;
                    let list = list.map_err(|why| Unfetched::Registry(Some(why)))?;
                    let found = registry::find(&list, registry::platform(), &entry);
                    found
                        .map_err(|_| Unfetched::Registry(None))?
                        .ok_or(Unfetched::NotListed)?
                }
                (None, None) => return Err(Unfetched::NotListed),
            };
            if !matches!(l.start, Start::Program { .. }) {
                return Ok((l, None));
            }
            // Held from before its stage until its connector runs what it fetched (below): the
            // sweep of what no connector runs never takes either away meanwhile (`tidy`).
            let held = inner.programs.read().await;
            let progress = |part: Option<u8>| {
                let listing = match part {
                    Some(_) => Listing::Fetching(part),
                    None => Listing::Unpacking,
                };
                tell(&inner, &id, n, listing);
            };
            super::install::install(&data, &l, progress).await?;
            Ok((l, Some(held)))
        }
        .await;
        running().lock().remove(&mine);
        let latest = inner
            .servers
            .lock()
            .get(&id)
            .is_some_and(|(at, _)| *at == n);
        if !latest {
            return;
        }
        match got {
            Ok((l, held)) => {
                let (command, args, env) = registry::start_of(&l, &data);
                inner.set_config(|cfg| {
                    let Some(a) = cfg
                        .connectors
                        .iter_mut()
                        .find(|c| c.id == id)
                        .and_then(|c| c.agent.as_mut())
                    else {
                        return;
                    };
                    a.command = command;
                    a.args = args;
                    // The registry's variables as defaults: the user's own stay as set.
                    for (k, v) in env {
                        a.env.entry(k).or_insert(v);
                    }
                    a.registry = Some(l.id);
                });
                drop(held);
                inner.servers.lock().remove(&id);
                tidy(&inner);
                inner.refresh_models(&id);
            }
            Err(why) => {
                tracing::warn!("{id}: the agent's program could not be fetched: {why:?}");
                tell(&inner, &id, n, Listing::Unfetched(why));
            }
        }
    });
    if let Some(before) = fetches.insert(key, task.abort_handle()) {
        before.abort();
    }
}

/// The programs a1pa fetched that no connector runs any more, and the stages a fetch cut short
/// left, taken off the disk (off the interface's thread); a connector whose fetched program is
/// gone says so (a file check, nothing started). The sweep's thread: nobody waits for it but a
/// test.
pub(crate) fn tidy(inner: &Arc<Inner>) -> std::thread::JoinHandle<()> {
    let root = crate::own_git::place(&inner.paths.data).join("agents");
    for id in fetched(inner, &root).1 {
        // Allocated: a key per connector whose program is missing, a few.
        if !running()
            .lock()
            .contains_key(&(inner.paths.data.clone(), id.clone()))
        {
            inner.listing_failed(&id, Listing::Missing);
        }
    }
    // Shared: the sweep reads the settings when it runs, on its own thread.
    let inner = Arc::clone(inner);
    std::thread::spawn(move || {
        let Ok(dirs) = std::fs::read_dir(&root) else {
            return;
        };
        // No fetch between its stage and its connector set while this is held: each stage is
        // one a fetch cut short left, and the folders the connectors run from are read now.
        let _sweeping = inner.programs.blocking_write();
        let used = fetched(&inner, &root).0;
        for d in dirs.flatten() {
            let path = d.path();
            let stage = super::install::is_stage(&d.file_name().to_string_lossy());
            if (stage || !used.contains(&path))
                && let Err(e) = std::fs::remove_dir_all(&path)
            {
                tracing::info!("agents: {} stays: {e}", path.display());
            }
        }
    })
}

/// Of the programs a1pa fetched under `root`: the folders the connectors run them from, and the
/// connectors whose program is gone.
fn fetched(inner: &Inner, root: &std::path::Path) -> (Vec<std::path::PathBuf>, Vec<String>) {
    // Copied out of the lock: the folders and the connectors' ids, a few.
    let mut used = Vec::new();
    let mut missing = Vec::new();
    let cfg = inner.config.read();
    for c in cfg
        .connectors
        .iter()
        .filter(|c| c.kind == ConnectorKind::Agent)
    {
        let Some(a) = c.agent.as_ref().filter(|a| a.registry.is_some()) else {
            continue;
        };
        let at = std::path::Path::new(&a.command);
        if let Ok(rest) = at.strip_prefix(root)
            && let Some(first) = rest.components().next()
        {
            used.push(root.join(first));
            if !at.is_file() {
                missing.push(c.id.clone());
            }
        }
    }
    (used, missing)
}

impl crate::Engine {
    /// Fetches agent connector `id`'s program (its "Install"), from the registry entry it came
    /// from or its preset names; nothing when there is none.
    pub fn install_agent(&self, id: &str) {
        let known = self
            .inner
            .config
            .read()
            .connector(id)
            .is_some_and(|c| source(c).is_some());
        if known {
            // Owned: the fetch keeps the connector's id.
            fetch(&self.inner, id.to_string(), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::providers::{Action, Machine, list};

    /// A sweep that starts while a program is being fetched waits for the fetch to set its
    /// connector: the program fetched meanwhile stays, the stage a fetch cut short left goes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_sweep_never_takes_away_a_program_fetched_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let (engine, _rx) = crate::Engine::start_on(
            tokio::runtime::Handle::current(),
            crate::Options {
                paths: crate::config::Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        let inner = &engine.inner;
        let root = crate::own_git::place(&engine.paths().data).join("agents");
        let (place, stage) = (root.join("agy-1.4.5"), root.join("agy-1.4.6.part-1-1"));
        let program = place.join("agy_acp_server.exe");
        // A fetch under way: its program in place, its connector not set to it yet.
        let fetching = inner.programs.read().await;
        std::fs::create_dir_all(&stage).unwrap();
        std::fs::create_dir_all(&place).unwrap();
        std::fs::write(&program, b"MZ server").unwrap();
        let sweep = tidy(inner);
        let mut c = super::super::new_agent(None, |_| false, Some("agy")).unwrap();
        let agent = c.agent.as_mut().unwrap();
        agent.command = program.to_string_lossy().into_owned();
        agent.registry = Some("antigravity-acp".into());
        inner.set_config(|cfg| cfg.connectors.push(c));
        drop(fetching);
        tokio::task::spawn_blocking(move || sweep.join())
            .await
            .unwrap()
            .unwrap();
        assert!(program.is_file(), "the program fetched meanwhile stays");
        assert!(!stage.exists(), "what a fetch cut short left goes");
    }

    /// Antigravity's own program missing, its row offers "Install"; the program then comes from
    /// the registry entry its preset names, served on this machine, and the connector runs it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_presets_missing_program_is_fetched_from_the_registry() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("agy.zip");
        crate::import::tests::zip(&zip, &[("agy_acp_server.exe", b"MZ server")]);
        let archive = std::fs::read(&zip).unwrap();
        let sha: String = <sha2::Sha256 as sha2::Digest>::digest(&archive)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let on = registry::platform().unwrap();
        let (base, _) = super::super::install::tests::serving(|base| {
            let json = format!(
                r#"{{"agents": [{{"id": "antigravity-acp", "name": "Antigravity", "version": "1.4.5",
                "distribution": {{"binary": {{"{on}": {{"archive": "{base}/agy.zip",
                "cmd": "agy_acp_server.exe", "sha256": "{sha}", "env": {{"A": "registry"}}}}}}}}}}]}}"#
            );
            vec![("/agy.zip", archive), ("/registry.json", json.into_bytes())]
        })
        .await;
        let _registry = registry::tests::Serving::at(format!("{base}/registry.json"));

        let (engine, mut rx) = crate::Engine::start_on(
            tokio::runtime::Handle::current(),
            crate::Options {
                paths: crate::config::Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        let preset = super::super::preset("antigravity").unwrap();
        let mut c = super::super::new_agent(Some(preset), |_| false, None).unwrap();
        let agent = c.agent.as_mut().unwrap();
        agent.command = "a1pa-test-no-such-agy".into();
        agent.env.insert("A".into(), "mine".into());
        engine.add_connector(c);
        let view = || {
            engine
                .connectors()
                .into_iter()
                .find(|v| v.config.id == "antigravity")
                .unwrap()
        };
        // 20 s at most in all: other events keep coming meanwhile.
        let mut until = async |what: &str, done: &dyn Fn() -> bool| {
            let end = tokio::time::Instant::now() + Duration::from_secs(20);
            while !done() {
                match tokio::time::timeout_at(end, rx.recv()).await {
                    Ok(Some(_)) => {}
                    Ok(None) => panic!("the engine stopped before: {what}"),
                    Err(_) => panic!("never came: {what}"),
                }
            }
        };
        until("the program said missing", &|| {
            view().listing == Some(Listing::Missing)
        })
        .await;
        let rows = list(&[view()], &Machine::default());
        let row = rows.iter().find(|r| r.set_up()).unwrap();
        assert_eq!(row.action, Some(Action::InstallAgent("antigravity".into())));

        engine.install_agent("antigravity");
        // Another engine of this process drops its own connector of that id meanwhile: this
        // engine's fetch goes on.
        let elsewhere = tempfile::tempdir().unwrap();
        let (other, _other_rx) = crate::Engine::start_on(
            tokio::runtime::Handle::current(),
            crate::Options {
                paths: crate::config::Paths::in_dir(elsewhere.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        other.add_connector(super::super::new_agent(Some(preset), |_| false, None).unwrap());
        other.remove_connector("antigravity");
        until("the program fetched", &|| {
            view().config.agent.unwrap().registry.is_some()
        })
        .await;
        let a = view().config.agent.unwrap();
        let at = registry::home(
            &engine.paths().data,
            &registry::Listed {
                id: "antigravity-acp".into(),
                name: String::new(),
                version: "1.4.5".into(),
                about: None,
                start: registry::Start::Package {
                    tool: String::new(),
                    package: String::new(),
                    args: Vec::new(),
                    env: Vec::new(),
                },
            },
        )
        .join("agy_acp_server.exe");
        // The registry's variables come under the user's own.
        assert_eq!(a.env.get("A").map(String::as_str), Some("mine"));
        assert_eq!(std::path::PathBuf::from(&a.command), at);
        assert_eq!(std::fs::read(&at).unwrap(), b"MZ server");
        assert!(
            a.args.is_empty(),
            "the registry's arguments replace the preset's"
        );
        assert_eq!(a.env["A"], "mine", "the user's own variables stay");
        assert_eq!(a.preset.as_deref(), Some("antigravity"));
    }
}
