//! What the terminal asks of the host and waits for, each on a thread of its own: the screen's
//! thread never waits on the engine, the answer comes back through `Msg`.

use std::sync::Arc;

use alpaa_core::Pick;
use alpaa_engine::EngineEvent;
use alpaa_engine::clip::Clip;

use super::Msg;
use super::front::FrontPort;

/// Messages found at most for one search.
const HITS: usize = 30;
/// How often the list of what the import knows of is asked for while it is read.
const LISTING_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

impl FrontPort {
    pub(super) fn browser_profiles_asked(&self, owner: &str) {
        // The host handle crosses threads; the small reply retains the requesting conversation.
        let (front, tx, owner) = (Arc::clone(&self.front), self.tx.clone(), owner.to_owned());
        self.asked("a1pa-browser-profiles", move || {
            let profiles = front.browser_profiles();
            let _ = tx.send(Msg::BrowserProfiles { owner, profiles });
        });
    }
    pub(super) fn browser_import_asked(&self, owner: &str, profile: &str) {
        // Both IDs and the reply channel outlive the keyboard callback on this worker.
        let (front, tx, owner, profile) = (
            Arc::clone(&self.front),
            self.tx.clone(),
            owner.to_owned(),
            profile.to_owned(),
        );
        self.asked("a1pa-browser-import", move || {
            // The response keeps the owner as well as the wire request.
            let report = front.browser_import_profile(owner.clone(), profile);
            let _ = tx.send(Msg::BrowserImported { owner, report });
        });
    }
    pub(super) fn bench_asked(&self, owner: &str, command: alpaa_engine::bench::Command) {
        // The worker owns its request id and shares the host/reply channel until the reply.
        let (front, tx, owner) = (Arc::clone(&self.front), self.tx.clone(), owner.to_owned());
        self.asked("a1pa-bench", move || {
            // Wire request owns its identifier; matching the reply needs it as well.
            let answer = front
                .bench(owner.clone(), command)
                .unwrap_or_else(|| Err(alpaa_engine::bench::said::offline().to_owned()));
            let _ = tx.send(Msg::BenchState { owner, answer });
        });
    }
    pub(super) fn python_asked(&self, id: &str, python_only: bool) {
        // Shared across the worker thread; request and reply own the originating id.
        let (front, tx, from) = (Arc::clone(&self.front), self.tx.clone(), id.to_owned());
        self.asked("a1pa-python-branch", move || {
            // The wire request owns its id; the reply keeps the origin to avoid stealing focus.
            let made = front
                .continue_with_python(from.clone(), python_only)
                .flatten()
                // The event queue owns the large metadata without enlarging every other message.
                .map(Box::new);
            let _ = tx.send(Msg::PythonContinued { from, made });
        });
    }
    pub(super) fn fork_asked(&self, id: &str, through: Option<u64>) {
        // Shared across the worker thread; request and reply own the originating id.
        let (front, tx, from) = (Arc::clone(&self.front), self.tx.clone(), id.to_owned());
        self.asked("a1pa-fork", move || {
            // The wire request owns its id; the reply keeps the origin for the Undo.
            let made = front
                .fork(from.clone(), through)
                .flatten()
                // The event queue owns the large meta without enlarging every other message.
                .map(Box::new);
            let _ = tx.send(Msg::Forked { from, made });
        });
    }
    pub(super) fn browser_asked(&self, owner: &str) {
        // Shared with the worker; the conversation identifier must outlive this call.
        let (front, tx, owner) = (Arc::clone(&self.front), self.tx.clone(), owner.to_owned());
        self.asked("a1pa-browser-state", move || {
            // The request owns its identifier, the answer needs it for matching the dialog.
            let tabs = front.browser_state(owner.clone(), None, 0);
            let installing = front.browser_installing().flatten();
            let serving = front.browser_serving().unwrap_or_default();
            let _ = tx.send(Msg::BrowserState {
                owner,
                tabs,
                installing,
                serving,
            });
        });
    }
    pub(super) fn subagent_limits_asked(&self, n: u64, id: &str) {
        // Shared host and reply channel, plus the owned target: the read outlives this call.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        self.asked("a1pa-subagent-limits", move || {
            let status = front.subagent_status(id.clone());
            let _ = tx.send(Msg::SubagentLimits { n, id, status });
        });
    }
    /// Runs `ask` on a thread of its own, named `name`: it waits for the host's answer off the
    /// screen's thread.
    fn asked(&self, name: &str, ask: impl FnOnce() + Send + 'static) {
        if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(ask) {
            tracing::warn!("{name}: {e}");
        }
    }

    /// Asks for the import's list as it is read, off the screen's thread, until it is read
    /// whole, no file added is being read, no import asked from it runs and the one ended past
    /// `after` is told (or the list closes): the host tells no client of it, so it is asked
    /// again.
    pub(super) fn follow_listing(&self, after: Option<u64>) {
        use std::sync::atomic::Ordering;
        let me = self.listing.fetch_add(1, Ordering::SeqCst) + 1;
        // Shared with the thread that asks; the counter too.
        let (front, tx, live) = (
            Arc::clone(&self.front),
            self.tx.clone(),
            Arc::clone(&self.listing),
        );
        let spawned = std::thread::Builder::new()
            .name("a1pa-import-list".into())
            .spawn(move || {
                while live.load(Ordering::SeqCst) == me {
                    if let Some(l) = front.import_listing() {
                        let told = l.imported.as_ref().map_or(0, |i| i.n);
                        let reading = l
                            .exports
                            .iter()
                            .any(|(_, s)| matches!(s, alpaa_engine::import::Shelf::Reading));
                        let busy = !l.done
                            || reading
                            || l.importing.is_some()
                            || after.is_some_and(|n| told <= n);
                        let _ = tx.send(Msg::Listing(Box::new(l)));
                        if !busy {
                            return;
                        }
                    }
                    std::thread::sleep(LISTING_EVERY);
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("import list: {e}");
        }
    }

    /// The terminal's dictation, made at its first use (`Port::dictation`).
    pub(super) fn made_dictation(&self) -> Option<&alpaa_engine::dictation::Dictation> {
        self.dictation
            .get_or_init(|| {
                use alpaa_engine::dictation::{Dictation, Seams};
                // A scenario's recorded sound, never the microphone nor the network.
                let seams = if std::env::var_os("A1PA_SCENARIO").is_some() {
                    Seams::scenario()
                } else {
                    Seams::machine(&self.data)
                };
                // Shared with the dictation, which reads the settings as they are now.
                let front = Arc::clone(&self.front);
                let made =
                    Dictation::standalone(&self.data, move || front.settings().dictation, seams);
                let (d, mut rx) = made
                    .inspect_err(|e| tracing::warn!("dictation: {e}"))
                    .ok()?;
                // A sender more: what the dictation says goes to the screen's loop.
                let tx = self.tx.clone();
                let pump = std::thread::Builder::new()
                    // Owned: the thread's name, once.
                    .name("a1pa-dictation".into())
                    .spawn(move || {
                        while let Some(h) = rx.blocking_recv() {
                            if tx.send(Msg::Heard(h)).is_err() {
                                break;
                            }
                        }
                    });
                if let Err(e) = pump {
                    tracing::warn!("dictation: {e}");
                    return None;
                }
                Some(d)
            })
            .as_ref()
    }

    /// `Port::join`.
    pub(super) fn keep_clips(&self, id: &str, clips: Vec<Clip>) {
        // Shared with the thread that keeps the files, off the screen's thread; the id copied.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        let spawned = std::thread::Builder::new()
            .name("a1pa-join".into())
            .spawn(move || {
                let put = |name: String, bytes: &[u8]| {
                    // Copied: the command owns the bytes it carries to the host.
                    let data = alpaa_engine::files::Bytes(Arc::from(bytes));
                    front.put_file(name, data).flatten()
                };
                // The host is on this machine: a file on disk goes by its path.
                let put_path = |path| front.put_path(path).flatten();
                let fetch = |url: &str| front.fetch_file(url);
                let (files, failed) = alpaa_engine::clip::keep(clips, &put, &put_path, &fetch);
                let _ = tx.send(Msg::Joined { id, files, failed });
            });
        if let Err(e) = spawned {
            tracing::warn!("join: {e}");
        }
    }

    /// `Port::read_templates`.
    pub(super) fn templates_in(&self, folders: Vec<std::path::PathBuf>) {
        // Copied: the sender, for the thread that answers on the screen's channel.
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new()
            .name("a1pa-templates".into())
            .spawn(move || {
                let config = alpaa_engine::config::Paths::detect().config;
                let dir = config.parent().unwrap_or(std::path::Path::new("."));
                let _ = tx.send(Msg::Templates(alpaa_engine::slash::templates::templates(
                    dir, &folders,
                )));
            });
        if let Err(e) = spawned {
            tracing::warn!("templates: {e}");
        }
    }

    /// What a1pa sees of connector `id`'s program, asked off the screen's thread (it waits on
    /// the program's answer to `--version`).
    pub(super) fn program_seen_of(&self, id: &str) {
        // Shared with the thread that asks the host; the sender cloned for it, the id copied
        // twice (the call owns one, the answer names the other).
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        self.asked("a1pa-program-seen", move || {
            let seen = front.program_seen(id.clone()).flatten();
            let _ = tx.send(Msg::Seen { id, seen });
        });
    }

    /// `Port::open_at`: asked off the screen's thread (the host watches the editor's launcher a
    /// moment); an editor that did not start is said in its words.
    pub(super) fn open_at_of(
        &self,
        target: std::path::PathBuf,
        line: u32,
        key: Option<std::path::PathBuf>,
    ) {
        // Shared with the thread that asks the host; the sender cloned for it.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        self.asked("a1pa-open-at", move || {
            if let Some((name, why)) = front.open_at(target, line, key).flatten() {
                let line = alpaa_engine::unfinished::said::not_opened_line(&name, &why);
                let _ = tx.send(Msg::Said(line));
            }
        });
    }

    /// `Port::forge_item`.
    pub(super) fn forge_item_of(&self, id: &str, folder: std::path::PathBuf, number: u64) {
        // Shared with the thread that asks the host; the id copied for it, and once more, so a
        // thread that does not start still says nothing came.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let (id, failed, failed_id) = (id.to_string(), self.tx.clone(), id.to_string());
        let spawned = std::thread::Builder::new()
            .name("a1pa-forge".into())
            .spawn(move || {
                let read = front.forge_item_read(folder, number);
                let _ = tx.send(Msg::ForgeItem { id, read });
            });
        if let Err(e) = spawned {
            tracing::warn!("forge item: {e}");
            let _ = failed.send(Msg::ForgeItem {
                id: failed_id,
                read: None,
            });
        }
    }

    /// `Port::context`.
    pub(super) fn context_of(
        &self,
        id: &str,
        from: &str,
        shape: alpaa_engine::plus::context::Shape,
    ) {
        // Shared with the thread that asks the host; the ids copied for it, and the sender and
        // the id once more, so a thread that does not start still says nothing came.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let (id, from) = (id.to_string(), from.to_string());
        let (failed, failed_id) = (self.tx.clone(), id.clone());
        let spawned = std::thread::Builder::new()
            .name("a1pa-context".into())
            .spawn(move || {
                let taken = front.context(from, shape).flatten();
                let _ = tx.send(Msg::Context { id, taken });
            });
        if let Err(e) = spawned {
            tracing::warn!("context: {e}");
            let _ = failed.send(Msg::Context {
                id: failed_id,
                taken: None,
            });
        }
    }

    /// `Port::read_editor`.
    pub(super) fn editor_for(&self, id: &str, folders: Vec<std::path::PathBuf>) {
        // The id copied for the thread, which answers on the screen's channel.
        let (tx, id) = (self.tx.clone(), id.to_string());
        let spawned = std::thread::Builder::new()
            .name("a1pa-editor".into())
            .spawn(move || {
                // The editor whose terminal runs this one, first.
                let pinned = alpaa_engine::editor::pinned_port();
                let picked = alpaa_engine::editor::pick(&folders, pinned);
                let _ = tx.send(Msg::Editor { id, picked });
            });
        if let Err(e) = spawned {
            tracing::warn!("editor: {e}");
        }
    }

    /// `Port::copy`: the clipboard written off the screen's thread (another program may hold it
    /// a moment).
    pub(super) fn clipboard_write(&self, text: &str) {
        // Owned: the text goes with the thread that writes it.
        let text = text.to_string();
        self.asked("a1pa-copy", move || {
            if !alpaa_engine::clip::write(&text) {
                tracing::info!("copy: the system's clipboard took nothing");
            }
        });
    }

    /// `Port::read_clipboard`.
    pub(super) fn clipboard_for(&self, id: &str) {
        // The id copied for the thread, which answers on the screen's channel.
        let (tx, id) = (self.tx.clone(), id.to_string());
        let spawned = std::thread::Builder::new()
            .name("a1pa-clipboard".into())
            .spawn(move || {
                let pasted = alpaa_engine::clip::read();
                let _ = tx.send(Msg::Clipboard { id, pasted });
            });
        if let Err(e) = spawned {
            tracing::warn!("clipboard: {e}");
        }
    }

    /// `Port::unqueue`.
    pub(super) fn take_back(&self, id: &str, q: u64) {
        // Never waited on: the screen goes on, the text comes back to the composer when the
        // engine answers, however late (a host changing meanwhile).
        let (tx, conv) = (self.tx.clone(), id.to_string());
        self.front.unqueue_then(id.to_string(), q, move |out| {
            let Some(out) = out else {
                return;
            };
            if !out.files.is_empty() {
                let _ = tx.send(Msg::Joined {
                    // Copied: the draft's event takes the other.
                    id: conv.clone(),
                    files: out.files,
                    failed: 0,
                });
            }
            let text = out.text;
            let _ = tx.send(Msg::Engine(Box::new(EngineEvent::Draft { id: conv, text })));
        });
    }

    /// `Port::search`.
    pub(super) fn search_for(&self, query: &str) {
        // Shared with the thread that awaits the answer, off the screen's thread; the query
        // copied for it.
        let (front, tx, query) = (Arc::clone(&self.front), self.tx.clone(), query.to_string());
        let spawned = std::thread::Builder::new()
            .name("a1pa-search".into())
            .spawn(move || {
                let found = front.search(query.clone(), HITS).unwrap_or_default();
                let _ = tx.send(Msg::Found { query, found });
            });
        if let Err(e) = spawned {
            tracing::warn!("search: {e}");
        }
    }

    /// `Port::found_clis`.
    pub(super) fn clis_found(&self) {
        // Shared with the thread that waits for the answer, off the screen's thread.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let spawned = std::thread::Builder::new()
            .name("a1pa-clis".into())
            .spawn(move || {
                // No host reached: nothing is told, the empty state keeps looking (asked again
                // when the terminal comes back into focus).
                if let Some(found) = front.found_clis() {
                    let _ = tx.send(Msg::Clis(found));
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("found clis: {e}");
        }
    }

    /// `Port::write_export`: a few kilobytes, maybe on a slow disk, written on a thread of its
    /// own.
    /// Writes `text` to `file` off the screen's thread; `conversation`: a conversation's export
    /// (`Msg::ConversationSaved`), else a work list's (`Msg::Exported`).
    pub(super) fn export_written(
        &self,
        file: std::path::PathBuf,
        text: String,
        conversation: bool,
    ) {
        // Shared with the thread that writes the file.
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new()
            .name("a1pa-export".into())
            .spawn(move || {
                // A file already there is never written over (a list named "README" beside the
                // project's own): the next free name, "name (2).md" and on.
                let file = free(file);
                let error = std::fs::write(&file, text).err().map(|e| e.to_string());
                let _ = tx.send(match conversation {
                    true => Msg::ConversationSaved { file, error },
                    false => Msg::Exported { file, error },
                });
            });
        if let Err(e) = spawned {
            tracing::warn!("work list export: {e}");
        }
    }

    /// `Port::read_skills`.
    pub(super) fn skills_read(&self, id: &str, n: u64) {
        // Shared with the thread that waits for the answer, off the screen's thread; the id
        // owned by it.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        let spawned = std::thread::Builder::new()
            .name("a1pa-skills".into())
            .spawn(move || {
                if let Some(list) = front.skills_in(id) {
                    let _ = tx.send(Msg::Skills(n, list));
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("skills: {e}");
        }
    }

    /// `Port::recall`: asked of the host off the screen's thread.
    pub(super) fn recall_for(&self, query: &str, n: u64) {
        // Shared with the thread that waits for the answer, off the screen's thread; the words
        // copied for it.
        let (front, tx, query) = (Arc::clone(&self.front), self.tx.clone(), query.to_string());
        let spawned = std::thread::Builder::new()
            .name("a1pa-recall".into())
            .spawn(move || {
                let limit = alpaa_engine::history::LIMIT;
                // No answer (the host gone meanwhile): said partial, never "Reading…" for good.
                let found =
                    front
                        .recall_read(query, limit)
                        .unwrap_or(alpaa_engine::history::Recall {
                            items: Vec::new(),
                            partial: true,
                        });
                let _ = tx.send(Msg::Recall(n, found));
            });
        if let Err(e) = spawned {
            tracing::warn!("history: {e}");
        }
    }

    /// `Port::sent_in`: asked of the host off the screen's thread.
    pub(super) fn sent_in_for(&self, id: &str, query: &str, n: u64) {
        // Shared with the thread that waits for the answer, off the screen's thread; the id and
        // the words copied for it.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let (id, query) = (id.to_string(), query.to_string());
        self.asked("a1pa-goto", move || {
            let limit = alpaa_engine::goto::LIMIT;
            // No answer (the host gone meanwhile): said partial, so it is asked again.
            // Copied: the answer says the words it is for.
            let found =
                front
                    .sent_in_read(id, query.clone(), limit)
                    .unwrap_or(alpaa_engine::goto::Sents {
                        partial: true,
                        ..Default::default()
                    });
            let _ = tx.send(Msg::SentIn(n, query, found));
        });
    }

    /// `Port::machine`: asked of the host off the screen's thread.
    pub(super) fn machine_for(&self) {
        // Shared with the thread that waits for the answer.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        self.asked("a1pa-machine", move || {
            let _ = tx.send(Msg::Machine(front.machine_read()));
        });
    }

    /// `Port::read_load`: read on this machine (the host's), off the screen's thread.
    pub(super) fn read_load_for(&self) {
        // Shared with the thread that reads.
        let tx = self.tx.clone();
        self.asked("a1pa-load", move || {
            let _ = tx.send(Msg::Load(alpaa_engine::machine::load()));
        });
    }

    /// `Port::files_in`: asked of the host off the screen's thread.
    pub(super) fn files_in_for(&self, id: &str, query: &str) {
        // Shared with the thread that waits for the answer; the id and the words copied for it.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let (id, query) = (id.to_string(), query.to_string());
        self.asked("a1pa-files", move || {
            let most = alpaa_engine::plus::mention::ROWS;
            // Copied: the answer says the conversation and the words it is for. No answer (the
            // host gone meanwhile): no file, the conversations still offered.
            let offered = front
                .files_in_read(id.clone(), query.clone(), most)
                .unwrap_or_default();
            let _ = tx.send(Msg::FilesIn { id, query, offered });
        });
    }

    /// `Port::file_picked`: told to the host off the screen's thread; a file joined comes back
    /// as kept files do.
    pub(super) fn file_picked_for(
        &self,
        id: &str,
        path: &str,
        lines: Option<(u32, u32)>,
        join: bool,
    ) {
        // Shared with the thread that waits for the answer; the id and the path copied for it,
        // and the sender and the id once more, so a thread that does not start still says the
        // file did not join.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let (id, path) = (id.to_string(), path.to_string());
        let (failed, failed_id) = (self.tx.clone(), id.clone());
        let spawned = std::thread::Builder::new()
            .name("a1pa-file-picked".into())
            .spawn(move || {
                let kept = front
                    .file_picked_read(id.clone(), path, lines, join)
                    .flatten();
                if join {
                    let failed = usize::from(kept.is_none());
                    // Allocated: the list of one that kept files come back as.
                    let files = kept.into_iter().collect();
                    let _ = tx.send(Msg::Joined { id, files, failed });
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("file picked: {e}");
            if join {
                let _ = failed.send(Msg::Joined {
                    id: failed_id,
                    files: Vec::new(),
                    failed: 1,
                });
            }
        }
    }

    /// `Port::sent_text`: asked of the host off the screen's thread.
    pub(super) fn sent_text_for(&self, id: &str, first: u64, n: u64) {
        // Shared with the thread that waits for the answer; the id copied for it.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        self.asked("a1pa-goto-text", move || {
            let _ = tx.send(Msg::SentText(n, front.sent_text_read(id, first)));
        });
    }

    /// `Port::branch`: asked of the host off the screen's thread, which may wait for a moment.
    pub(super) fn branch_for(&self, id: &str, at: u64, text: String) {
        // Shared with the thread that waits for the answer; the id copied for it and the answer.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        self.asked("a1pa-branch", move || {
            // Boxed: a conversation's meta is large beside the other messages.
            let made = front
                .branch(id.clone(), at, Some(text))
                .map(|m| m.map(Box::new));
            let _ = tx.send(Msg::Branched {
                from: id,
                first: at,
                made,
            });
        });
    }

    /// `Port::export`: asked of the host off the screen's thread.
    pub(super) fn export_for(
        &self,
        id: &str,
        format: alpaa_engine::export::Format,
        steps: bool,
        save: bool,
    ) {
        // Shared with the thread that waits for the answer, off the screen's thread; the id
        // copied for it.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        let spawned = std::thread::Builder::new()
            .name("a1pa-export".into())
            .spawn(move || {
                // Copied: the answer names the conversation (a short id).
                let text = front.export_read(id.clone(), format, steps);
                let _ = tx.send(Msg::ConversationExport {
                    id,
                    format,
                    save,
                    text,
                });
            });
        if let Err(e) = spawned {
            tracing::warn!("export: {e}");
        }
    }

    /// `Port::read_mcp`: asked of the host off the screen's thread.
    pub(super) fn mcp_read(&self, id: Option<&str>, n: u64) {
        // Shared with the thread that waits for the answer, off the screen's thread; the id
        // owned by it.
        let (front, tx, id) = (
            Arc::clone(&self.front),
            self.tx.clone(),
            id.map(str::to_string),
        );
        let spawned = std::thread::Builder::new()
            .name("a1pa-mcp".into())
            .spawn(move || {
                if let Some(list) = front.mcp_servers(id) {
                    let _ = tx.send(Msg::Mcp(n, list));
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("MCP servers: {e}");
        }
    }

    /// `Port::open_skills_folder`.
    pub(super) fn show_skills_folder(&self) {
        let spawned = std::thread::Builder::new()
            .name("a1pa-skills-folder".into())
            .spawn(|| {
                let config = alpaa_engine::config::Paths::detect().config;
                alpaa_engine::skills::show_folder(&alpaa_engine::skills::own_folder(&config));
            });
        if let Err(e) = spawned {
            tracing::warn!("skills folder: {e}");
        }
    }

    /// `Port::instructions`.
    pub(super) fn instructions_in(&self, id: &str) {
        // Shared with the thread that waits for the answer; the id copied for it.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        self.asked("a1pa-instructions", move || {
            if let Some(found) = front.instructions(id.clone()) {
                let _ = tx.send(Msg::Instructions { id, found });
            }
        });
    }

    /// `Port::work_in_copy`.
    pub(super) fn copy_of(&self, id: &str, from: alpaa_engine::copies::CopyFrom) {
        use alpaa_engine::copies::{CopyFailed, said};
        // Shared with the thread that waits for the answer; the id copied for it.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        self.asked("a1pa-copy", move || {
            // No answer (the host went): said as git's silence; the gesture asks anew.
            let made = front
                .copy_read(id.clone(), from)
                .unwrap_or(Err(CopyFailed::Git(String::new())));
            let line = match made {
                Ok(made) => said::made_line(&made),
                Err(why) => said::failure(&why),
            };
            let _ = tx.send(Msg::CopyMade { id, line });
        });
    }

    /// `Port::prepare_copy`.
    pub(super) fn copy_prepared(&self, id: &str) {
        use alpaa_engine::copies::{CopyFailed, said};
        // Shared with the thread that waits for the answer; the id copied for it.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        self.asked("a1pa-copy", move || {
            let ran = front
                .copy_prepare_read(id.clone())
                .unwrap_or(Err(CopyFailed::Git(String::new())));
            let line = said::prepared_line(&ran);
            let _ = tx.send(Msg::CopyMade { id, line });
        });
    }

    /// `Port::optimize`.
    pub(super) fn optimize_on(&self, id: &str, pick: Option<Pick>) {
        // Shared with the thread that waits for the answer; the id copied for it.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        self.asked("a1pa-optimize", move || {
            // No answer (the host went): the gesture asks anew.
            let started = front
                .optimize(id.clone(), pick)
                .unwrap_or(Err(alpaa_engine::optimize::Refused::Again));
            let _ = tx.send(Msg::Optimized { id, started });
        });
    }

    /// `Port::optimize_undo`.
    pub(super) fn optimize_put_back(&self, id: &str) {
        // Shared with the thread that waits for the answer; the id copied for it.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        self.asked("a1pa-optimize", move || {
            let done = front
                .optimize_undo(id.clone())
                .unwrap_or(Err(alpaa_engine::optimize::Refused::Again));
            let _ = tx.send(Msg::OptimizeUndone { id, done });
        });
    }

    /// `Port::add_tool_rules`.
    pub(super) fn rules_added(&self, rules: Vec<alpaa_engine::tool_rules::ToolRule>) {
        // Shared with the thread that waits for the answer.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        self.asked("a1pa-rules", move || {
            // No answer (the host went): nothing written that this end knows of.
            let added = front.add_tool_rules(rules).unwrap_or(Ok(Vec::new()));
            let _ = tx.send(Msg::RulesAdded(added));
        });
    }

    /// `Port::tool_rules_undo`.
    pub(super) fn rules_taken_back(&self, added: Vec<alpaa_engine::tool_rules::add::Added>) {
        // Shared with the thread that waits for the answer.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        self.asked("a1pa-rules", move || {
            let undone = front.tool_rules_undo(added).unwrap_or_default();
            let _ = tx.send(Msg::RulesUndone(undone));
        });
    }

    /// `Port::always`: the host writes the rule, off the screen's thread.
    pub(super) fn always_asked(&self, id: &str, n: u32, k: usize) {
        // Shared with the thread that waits for the answer; the id copied for it.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        self.asked("a1pa-always", move || {
            let written = front
                .always(id, n, k)
                .unwrap_or(Err(alpaa_engine::questions::always::Refused::Nothing));
            let _ = tx.send(Msg::Always(written));
        });
    }

    /// `Port::always_undo`: the host takes the rule back out, off the screen's thread; nothing
    /// to show of it.
    pub(super) fn always_taken_back(&self, rule: alpaa_engine::questions::always::Rule) {
        // Shared with the thread that waits for the answer.
        let front = Arc::clone(&self.front);
        self.asked("a1pa-always", move || {
            front.always_undo(rule);
        });
    }

    /// `Port::room_open` (`with` None: `what` is the conversation) and `Port::room_new` (`what`
    /// is the new room's name): the room to show comes back as `Msg::RoomOpened`.
    pub(super) fn room_asked(&self, what: &str, with: Option<Vec<String>>) {
        // Shared with the thread that waits for the answer; the words copied for it.
        let (front, tx, what) = (Arc::clone(&self.front), self.tx.clone(), what.to_string());
        self.asked("a1pa-room", move || {
            let room = match with {
                None => front.room_open(what).flatten(),
                Some(with) => front.room_new(what, with),
            };
            let _ = tx.send(Msg::RoomOpened(room));
        });
    }

    /// `Port::room_merge`, off the screen's thread: its answer (what the room held) is not
    /// needed, the terminal kept its own for the undo.
    pub(super) fn room_merging(&self, from: &str, into: &str) {
        // Shared with the thread that waits for the answer; the ids copied for it.
        let (front, from, into) = (Arc::clone(&self.front), from.to_string(), into.to_string());
        self.asked("a1pa-room", move || {
            front.room_merge(from, into);
        });
    }

    /// `Port::analytics`.
    pub(super) fn analytics_of(&self, from: i32, to: i32, rank: alpaa_engine::timing::Rank) {
        // Shared with the thread that waits for the answer, off the screen's thread.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let spawned = std::thread::Builder::new()
            .name("a1pa-analytics".into())
            .spawn(move || {
                if let Some(a) = front.analytics(from, to, rank) {
                    let _ = tx.send(Msg::Analytics(Box::new(a)));
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("analytics: {e}");
        }
    }

    /// `Port::registry`.
    pub(super) fn registry_asked(&self) {
        // Shared with the thread that waits for the answer, off the screen's thread.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let spawned = std::thread::Builder::new()
            .name("a1pa-registry".into())
            .spawn(move || {
                let read = front
                    .registry_read()
                    .unwrap_or_else(|| Err(crate::texts::registry_no_answer().to_string()));
                let _ = tx.send(Msg::Registry(read));
            });
        if let Err(e) = spawned {
            tracing::warn!("registry: {e}");
        }
    }
}

/// `file`, or the first of "name (2).ext", "name (3).ext" and on that is not there yet.
fn free(file: std::path::PathBuf) -> std::path::PathBuf {
    if !file.exists() {
        return file;
    }
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = file
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    // Allocated: a name tried, a few at most once per export.
    let mut n = 2;
    loop {
        let next = file.with_file_name(format!("{stem} ({n}){ext}"));
        if !next.exists() {
            return next;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    /// An export never writes over a file there: the next free name.
    #[test]
    fn an_export_takes_the_next_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("README.md");
        assert_eq!(super::free(file.clone()), file);
        std::fs::write(&file, "mine").unwrap();
        std::fs::write(dir.path().join("README (2).md"), "mine too").unwrap();
        assert_eq!(super::free(file), dir.path().join("README (3).md"));
    }
}
