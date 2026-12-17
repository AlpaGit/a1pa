//! External staff/bug requests associated with each project (`worktree.toml` `[requests]` or
//! `ProjectState`), polled in the background and optionally auto-relayed to the project's
//! orchestrator conversation via `Inner::post_mail`.

pub mod rephrase;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use alpaa_core::Pick;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::projects::ProjectState;
use crate::saver::Saver;
use crate::{Engine, EngineEvent, Inner};

/// Polling cadence for configured project request boards.
const POLL_EVERY: Duration = Duration::from_secs(60);

/// F11/crash metadata carried by requests ingested from bug reports.
/// Cloned when emitting project request snapshots to interfaces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskF11 {
    pub report_id: i64,
    pub last_report_id: i64,
    pub occurrences: i64,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord_url: Option<String>,
}

/// One open request from a project's tracker (Stasis, Mustam, or any compatible endpoint).
/// Cloned when emitting project request snapshots to interfaces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestItem {
    pub id: i64,
    pub title: String,
    #[serde(default)]
    pub details: String,
    #[serde(default)]
    pub author: String,
    pub state: String,
    #[serde(default)]
    pub fixed: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub f11: Option<TaskF11>,
}

/// Snapshot of one project's requests board, sent to interfaces (never carries the raw token).
/// Cloned into `EngineEvent::Requests` and the host welcome burst.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRequests {
    pub project: PathBuf,
    pub url: String,
    pub from_file: bool,
    pub token_set: bool,
    pub token_from_file: bool,
    pub tasks: Vec<RequestItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
}

impl ProjectRequests {
    /// Number of requests still waiting to be picked up (`todo`).
    pub fn pending_count(&self) -> usize {
        self.tasks.iter().filter(|t| t.state == "todo").count()
    }
}

/// Summary of newly arrived pending requests on a project, used for desktop notifications.
/// Cloned into `EngineEvent::RequestsArrived`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewRequestNotice {
    pub project: PathBuf,
    pub project_name: String,
    pub count: usize,
    pub first_id: i64,
    pub first_title: String,
}

/// Progress of a technical rephrase side call for a request draft.
/// Cloned into `EngineEvent::RequestRephrase`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RephraseUpdate {
    Working,
    Text(String),
    Done(String),
    Failed(String),
    Stopped,
}

/// Resolved source for one project, combining `.a1pa/worktree.toml` and `ProjectState`.
#[derive(Debug, PartialEq, Eq)]
pub struct Source {
    pub url: String,
    pub token: Option<String>,
    pub from_file: bool,
    pub token_from_file: bool,
}

#[derive(Deserialize)]
struct WorktreeFile {
    #[serde(default)]
    requests: Option<WorktreeRequests>,
}

#[derive(Deserialize)]
struct WorktreeRequests {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    token_file: Option<String>,
}

#[derive(Deserialize)]
struct BoardResponse {
    #[serde(default)]
    tasks: Vec<RequestItem>,
}

/// Resolves the requests source for `project`: `ProjectState` overrides `.a1pa/worktree.toml`.
pub fn resolve_source(project: &Path, state: &ProjectState) -> Option<Source> {
    let file_cfg = read_worktree_requests(project);
    let state_url = state
        .requests_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let file_url = file_cfg
        .as_ref()
        .and_then(|c| c.url.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let (url, from_file) = match (state_url, file_url) {
        // Owned: the URL string outlives the ProjectState and parsed TOML.
        (Some(u), _) => (u.to_string(), false),
        (None, Some(u)) => (u.to_string(), true),
        (None, None) => return None,
    };
    let state_token = state
        .requests_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let (token, token_from_file) = match state_token {
        // Owned: passed to HTTP client off the caller's thread.
        Some(t) => (Some(t.to_string()), false),
        None => {
            let from_disk = file_cfg
                .as_ref()
                .and_then(|c| c.token_file.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|rel| read_token_file(project, rel));
            let has = from_disk.is_some();
            (from_disk, has)
        }
    };
    Some(Source {
        url,
        token,
        from_file,
        token_from_file,
    })
}

fn read_worktree_requests(project: &Path) -> Option<WorktreeRequests> {
    let path = project.join(crate::copies::setup::FILE);
    let text = std::fs::read_to_string(&path).ok()?;
    let parsed: WorktreeFile = toml::from_str(&text).ok()?;
    parsed.requests
}

fn read_token_file(project: &Path, rel: &str) -> Option<String> {
    let candidate = Path::new(rel);
    let full = if candidate.is_absolute() {
        // Owned: PathBuf for reading the file.
        candidate.to_path_buf()
    } else {
        project.join(candidate)
    };
    let raw = std::fs::read_to_string(full).ok()?;
    raw.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        // Owned: token string returned to caller.
        .map(str::to_string)
}

/// Formats a request as a structured prompt for an orchestrator or task conversation.
pub fn format_prompt(project_name: &str, item: &RequestItem, model_hint: Option<&str>) -> String {
    // Allocated: prompt string handed to composer or orchestrator mail.
    let mut out = format!("Demande #{} ({}) : {}\n", item.id, project_name, item.title);
    if let Some(f11) = &item.f11 {
        out.push_str(&format!("Source : rapport F11 #{}", f11.report_id));
        if f11.occurrences > 1 {
            out.push_str(&format!(
                " ({} occurrences, dernier #{})",
                f11.occurrences, f11.last_report_id
            ));
        }
        out.push('\n');
        if let Some(url) = f11.discord_url.as_deref().filter(|u| !u.is_empty()) {
            out.push_str(&format!("Discord : {url}\n"));
        }
    } else if !item.author.trim().is_empty() {
        out.push_str(&format!("Demandeur : {}\n", item.author.trim()));
    }
    if let Some(hint) = model_hint.map(str::trim).filter(|h| !h.is_empty()) {
        out.push_str(&format!("Modele conseille pour la delegation : {hint}\n"));
    }
    let details = item.details.trim();
    if !details.is_empty() {
        out.push('\n');
        out.push_str(details);
        out.push('\n');
    }
    out.push_str(&format!(
        "\nFinis le message de commit par : Suivi: {}",
        item.id
    ));
    out
}

/// Persistent set of request IDs already auto-relayed per project, preventing duplicate relays
/// across restarts.
pub(crate) struct Book {
    relayed_path: PathBuf,
    saver: Arc<Saver>,
    by_project: Mutex<BTreeMap<PathBuf, ProjectRequests>>,
    seen_ids: Mutex<BTreeMap<PathBuf, HashSet<i64>>>,
    relayed: Mutex<BTreeMap<PathBuf, HashSet<i64>>>,
    rephrases: Mutex<HashMap<PathBuf, (u64, CancellationToken)>>,
    next_rephrase: AtomicU64,
    wake: Arc<Notify>,
}

impl Book {
    pub(crate) fn load(data: &Path, saver: Arc<Saver>) -> Book {
        let relayed_path = data.join("requests-relayed.json");
        let relayed = std::fs::read(&relayed_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Book {
            relayed_path,
            saver,
            by_project: Mutex::new(BTreeMap::new()),
            seen_ids: Mutex::new(BTreeMap::new()),
            relayed: Mutex::new(relayed),
            rephrases: Mutex::new(HashMap::new()),
            next_rephrase: AtomicU64::new(1),
            wake: Arc::new(Notify::new()),
        }
    }

    pub(crate) fn snapshot(&self) -> Vec<ProjectRequests> {
        // Cloned: small list of configured projects for events and welcome snapshots.
        self.by_project.lock().values().cloned().collect()
    }

    pub(crate) fn wake_poller(&self) {
        self.wake.notify_one();
    }

    fn save_relayed(&self, map: &BTreeMap<PathBuf, HashSet<i64>>) {
        let bytes = (!map.is_empty())
            .then(|| serde_json::to_vec(map).ok())
            .flatten();
        match bytes {
            // Owned: saver writes asynchronously.
            Some(bytes) => self.saver.put(self.relayed_path.clone(), bytes),
            None => self.saver.remove(self.relayed_path.clone()),
        }
    }

    pub(crate) fn mark_relayed(&self, project: &Path, ids: &[i64]) {
        if ids.is_empty() {
            return;
        }
        let mut guard = self.relayed.lock();
        // Owned: map key stored once per project.
        let set = guard.entry(project.to_path_buf()).or_default();
        let mut changed = false;
        for &id in ids {
            if set.insert(id) {
                changed = true;
            }
        }
        if changed {
            self.save_relayed(&guard);
        }
    }

    pub(crate) fn start_rephrase(&self, project: &Path, cancel: CancellationToken) -> u64 {
        let seq = self.next_rephrase.fetch_add(1, Ordering::Relaxed);
        // Owned: project key stored while rephrase runs.
        if let Some((_, old)) = self
            .rephrases
            .lock()
            .insert(project.to_path_buf(), (seq, cancel))
        {
            old.cancel();
        }
        seq
    }

    pub(crate) fn stop_rephrase(&self, project: &Path) {
        if let Some((_, tok)) = self.rephrases.lock().remove(project) {
            tok.cancel();
        }
    }

    pub(crate) fn finish_rephrase(&self, project: &Path, seq: u64) {
        let mut map = self.rephrases.lock();
        if map.get(project).is_some_and(|(s, _)| *s == seq) {
            map.remove(project);
        }
    }
}

impl Inner {
    pub(crate) fn emit_requests(&self) {
        self.emit(EngineEvent::Requests(self.requests.snapshot()));
    }

    /// Starts the background poller when running on a real user home (never in unit tests or
    /// demo scenarios).
    pub(crate) fn start_requests_poller(self: &Arc<Self>) {
        if !self.paths.real_home() || self.pretend.get().is_some() {
            return;
        }
        // Shared with the background polling task.
        let inner = Arc::clone(self);
        // Shared notify handle for immediate wakeups on config change.
        let wake = Arc::clone(&self.requests.wake);
        self.rt.spawn(async move {
            // Brief initial pause so project discovery settles before the first poll.
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                _ = wake.notified() => {}
            }
            loop {
                if inner.leaving() {
                    break;
                }
                inner.poll_all_requests().await;
                tokio::select! {
                    _ = tokio::time::sleep(POLL_EVERY) => {}
                    _ = wake.notified() => {}
                }
            }
        });
    }

    /// Discovers every known project root and polls those that resolve to a requests source.
    pub(crate) async fn poll_all_requests(self: &Arc<Self>) {
        let projects = self.projects.get();
        let mut roots: BTreeSet<PathBuf> = BTreeSet::new();
        for key in projects.keys.values() {
            // Owned: deduplicated set of project roots.
            roots.insert(key.clone());
        }
        for key in projects.states.keys() {
            // Owned: deduplicated set of project roots.
            roots.insert(key.clone());
        }
        // Drop cached snapshots for projects that no longer have any source configured.
        let mut removed = false;
        {
            let mut map = self.requests.by_project.lock();
            map.retain(|k, _| {
                let keep = roots.contains(k) && resolve_source(k, &projects.state(k)).is_some();
                if !keep {
                    removed = true;
                }
                keep
            });
        }
        if removed {
            self.emit_requests();
        }
        for root in roots {
            if self.leaving() {
                break;
            }
            let state = projects.state(&root);
            if resolve_source(&root, &state).is_some() {
                self.poll_project_requests(&root).await;
            }
        }
    }

    /// Polls one project's requests endpoint, updates state, emits notifications, and
    /// auto-relays newly arrived pending requests to the linked orchestrator when enabled.
    pub(crate) async fn poll_project_requests(self: &Arc<Self>, project: &Path) {
        let projects = self.projects.get();
        let state = projects.state(project);
        let Some(source) = resolve_source(project, &state) else {
            let had = self.requests.by_project.lock().remove(project).is_some();
            if had {
                self.emit_requests();
            }
            return;
        };
        let project_name = projects.name(project);
        let fetched = alpaa_connectors::get_bearer(&source.url, source.token.as_deref()).await;
        let now_ms = chrono::Utc::now().timestamp_millis();
        match fetched.and_then(|bytes| {
            serde_json::from_slice::<BoardResponse>(&bytes)
                .map_err(|e| format!("invalid JSON: {e}"))
        }) {
            Ok(board) => {
                // Keep only open tasks (`todo` and `doing`) so memory stays small.
                let open: Vec<RequestItem> = board
                    .tasks
                    .into_iter()
                    .filter(|t| t.state == "todo" || t.state == "doing")
                    .collect();
                let pending_now: Vec<&RequestItem> =
                    open.iter().filter(|t| t.state == "todo").collect();

                let mut newly_arrived: Vec<RequestItem> = Vec::new();
                {
                    let mut seen_map = self.requests.seen_ids.lock();
                    if let Some(seen) = seen_map.get_mut(project) {
                        for item in &pending_now {
                            if seen.insert(item.id) {
                                // Cloned: newly arrived items (normally 1 to a few).
                                newly_arrived.push((*item).clone());
                            }
                        }
                    } else {
                        // First successful fetch for this project: seed without flooding.
                        let initial: HashSet<i64> = pending_now.iter().map(|t| t.id).collect();
                        // Owned: map key stored once per project.
                        seen_map.insert(project.to_path_buf(), initial);
                        let mut relayed_map = self.requests.relayed.lock();
                        if !relayed_map.contains_key(project) {
                            let seed: HashSet<i64> = pending_now.iter().map(|t| t.id).collect();
                            relayed_map.insert(project.to_path_buf(), seed);
                            self.requests.save_relayed(&relayed_map);
                        }
                    }
                }

                let next = ProjectRequests {
                    // Owned: snapshot carries the project key.
                    project: project.to_path_buf(),
                    url: source.url,
                    from_file: source.from_file,
                    token_set: source.token.is_some(),
                    token_from_file: source.token_from_file,
                    tasks: open,
                    error: None,
                    updated_at: Some(now_ms),
                };
                let changed = {
                    let mut map = self.requests.by_project.lock();
                    let same = map.get(project).is_some_and(|prev| {
                        prev.tasks == next.tasks
                            && prev.error.is_none()
                            && prev.url == next.url
                            && prev.token_set == next.token_set
                    });
                    map.insert(project.to_path_buf(), next);
                    !same
                };
                if changed {
                    self.emit_requests();
                }

                if !newly_arrived.is_empty() {
                    if let Some(first) = newly_arrived.first() {
                        self.emit(EngineEvent::RequestsArrived(NewRequestNotice {
                            // Owned: event carries the project key, name, and first title.
                            project: project.to_path_buf(),
                            project_name: project_name.clone(),
                            count: newly_arrived.len(),
                            first_id: first.id,
                            first_title: first.title.clone(),
                        }));
                    }
                    self.maybe_auto_relay(project, &project_name, &state, &newly_arrived);
                }
            }
            Err(err) => {
                let changed = {
                    let mut map = self.requests.by_project.lock();
                    let entry =
                        map.entry(project.to_path_buf())
                            .or_insert_with(|| ProjectRequests {
                                project: project.to_path_buf(),
                                url: source.url.clone(),
                                from_file: source.from_file,
                                token_set: source.token.is_some(),
                                token_from_file: source.token_from_file,
                                tasks: Vec::new(),
                                error: None,
                                updated_at: None,
                            });
                    let same = entry.error.as_deref() == Some(err.as_str());
                    entry.url = source.url;
                    entry.from_file = source.from_file;
                    entry.token_set = source.token.is_some();
                    entry.token_from_file = source.token_from_file;
                    entry.error = Some(err);
                    !same
                };
                if changed {
                    self.emit_requests();
                }
            }
        }
    }

    fn maybe_auto_relay(
        self: &Arc<Self>,
        project: &Path,
        project_name: &str,
        state: &ProjectState,
        newly_arrived: &[RequestItem],
    ) {
        if state.requests_auto_relay_off {
            return;
        }
        let Some(orch_id) = state.orchestrator.as_deref() else {
            return;
        };
        let live = self
            .convs
            .lock()
            .get(orch_id)
            .is_some_and(|m| m.trashed.is_none());
        if !live {
            return;
        }
        let to_send: Vec<&RequestItem> = {
            let relayed = self.requests.relayed.lock();
            let already = relayed.get(project);
            newly_arrived
                .iter()
                .filter(|item| already.is_none_or(|s| !s.contains(&item.id)))
                .collect()
        };
        if to_send.is_empty() {
            return;
        }
        let mut sent_ids = Vec::with_capacity(to_send.len());
        for item in to_send {
            let text = format!(
                "[Nouvelle demande]\n{}\n\nAnalyse cette demande et organise sa prise en charge sur le projet.",
                format_prompt(project_name, item, None)
            );
            if self.post_mail(orch_id, text) {
                sent_ids.push(item.id);
            }
        }
        self.requests.mark_relayed(project, &sent_ids);
    }

    async fn put_task_action(
        self: &Arc<Self>,
        project: &Path,
        id: i64,
        body: serde_json::Value,
    ) -> Result<(), String> {
        let state = self.projects.get().state(project);
        let source = resolve_source(project, &state)
            .ok_or_else(|| "no requests endpoint configured".to_string())?;
        let url = format!("{}/{}", source.url.trim_end_matches('/'), id);
        let bytes = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
        alpaa_connectors::put_json_bearer(&url, source.token.as_deref(), &bytes).await?;
        Ok(())
    }
}

impl Engine {
    /// Current requests snapshot for every configured project.
    pub fn requests(&self) -> Vec<ProjectRequests> {
        self.inner.requests.snapshot()
    }

    /// Triggers an immediate refresh of one project (or all configured projects when `None`).
    pub fn refresh_requests(&self, project: Option<PathBuf>) {
        // Shared with the async poll task.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            match project {
                Some(key) => inner.poll_project_requests(&key).await,
                None => inner.poll_all_requests().await,
            }
        });
    }

    /// Marks request `id` on `project` as started (`action: "start"`), then refreshes the board.
    pub fn start_request(&self, project: PathBuf, id: i64) {
        self.inner.requests.mark_relayed(&project, &[id]);
        // Shared with the async HTTP task.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            if let Err(err) = inner
                .put_task_action(&project, id, serde_json::json!({ "action": "start" }))
                .await
            {
                tracing::warn!("start_request #{id} failed: {err}");
            }
            inner.poll_project_requests(&project).await;
        });
    }

    /// Marks request `id` on `project` as dropped (`action: "drop"`), then refreshes the board.
    pub fn drop_request(&self, project: PathBuf, id: i64, reason: Option<String>) {
        // Shared with the async HTTP task.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            if let Err(err) = inner
                .put_task_action(
                    &project,
                    id,
                    serde_json::json!({ "action": "drop", "reason": reason }),
                )
                .await
            {
                tracing::warn!("drop_request #{id} failed: {err}");
            }
            inner.poll_project_requests(&project).await;
        });
    }

    /// Sends request `id` to conversation `target_conv` (optionally setting its model `pick`)
    /// and marks the request as started on the tracker.
    pub fn send_request(
        &self,
        project: PathBuf,
        id: i64,
        target_conv: String,
        pick: Option<Pick>,
        text: String,
    ) {
        if let Some(pick) = pick {
            self.set_pick(&target_conv, pick);
        }
        self.send(&target_conv, text);
        self.start_request(project, id);
    }

    /// Streams a technical rewrite of `draft` for request `id` on `project`.
    pub fn rephrase_request(
        &self,
        project: PathBuf,
        id: i64,
        draft: String,
        target_pick: Option<Pick>,
    ) -> u64 {
        rephrase::start(&self.inner, project, id, draft, target_pick)
    }

    /// Stops any technical rewrite in progress for `project`.
    pub fn stop_rephrase_request(&self, project: PathBuf) {
        self.inner.requests.stop_rephrase(&project);
    }
}
