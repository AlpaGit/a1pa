//! A commit message written by a quick model from what a commit of a folder's repository would
//! take (AGENTS.md §3, "Git"): the changes, the latest subjects, the repository's own rules. It
//! is no turn and no part of any conversation: nothing is logged, no memory is touched, no tool
//! is offered. It streams to the git panel, which shows it in the commit field, editable.
//!
//! The model: the one the settings name (`Config::commit_model`), else the middle model of the
//! conversation's own connector (its light one when it offers no middle one), the compactors,
//! the same of any other connector, and the conversation's model last. Each is tried in turn
//! when one fails; an outage that lasts is tried again a few times, quietly. The tiers are what
//! the models declare (`Offering::middle_model`, `light_model`), never a provider's name.

mod prompt;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, Block, Event, Pick, Stop};
use tokio::sync::mpsc::unbounded_channel;
use tokio_util::sync::CancellationToken;

pub use prompt::SYSTEM;
pub(crate) use prompt::{cut, rules};

use crate::compactor::Tier;
use crate::context::{Counts, Weighed};
use crate::git::GitUpdate;
use crate::limits::{self, Told};
use crate::{Engine, EngineEvent, Inner, Link};

/// The waits before each new round of tries while no model answers (an outage).
pub(crate) const ROUNDS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(8),
    Duration::from_secs(30),
];

/// Where a commit message being written is.
#[derive(Clone, Debug, PartialEq)]
pub enum Draft {
    /// Asked: the changes are read and a model is reached (its id, once known).
    Asked { model: Option<String> },
    /// The message so far, whole.
    Text(String),
    /// A passing failure: asked again shortly. What streamed is dropped.
    Retrying,
    /// The message, whole.
    Done(String),
    /// It could not be written; the user can always type their own.
    Failed(Failure),
    /// Stopped: the user typed, or asked it to stop.
    Stopped,
}

/// Why a commit message could not be written.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// No connector can take the call.
    NoConnector,
    /// Nothing to commit.
    Nothing,
    /// Every model that could write it is at its usage limit; back then (ms since the epoch),
    /// when known.
    Limit(Option<i64>),
    /// Its connector is signed out (the connector's name): its login brings it back.
    SignedOut(String),
    /// An API key out of credit (the connector's name).
    Credit(String),
    /// The model declined, in its words.
    Refused(String),
    /// No model answers for now.
    Down,
    /// The answer reached the model's output limit time and again: too long for it.
    Cut,
    /// The repository could not be read, in git's words.
    Git(String),
}

impl Failure {
    /// Which failure says most to the user when several models failed: what they can act on
    /// first.
    pub(crate) fn weight(&self) -> u8 {
        match self {
            Failure::SignedOut(_) => 5,
            Failure::Credit(_) => 4,
            Failure::Refused(_) => 3,
            Failure::Limit(_) => 2,
            Failure::Down => 1,
            _ => 0,
        }
    }
}

impl Inner {
    /// The models that may write a commit message, preferred first (see the module's doc).
    pub(crate) fn commit_picks(&self, conversation: Option<&str>) -> Vec<Pick> {
        let first = self.config.read().commit_model.clone();
        self.writer_picks(conversation, first)
    }

    /// The models for a short piece of writing on the side (a commit message, a title),
    /// preferred first: `first`, the middle model of the conversation's connector (else its light
    /// one), the compactors, the same of the other connectors, the conversation's own model
    /// last (for a conversation on a server of this machine, `Inner::on_machine`, only what the
    /// user set and its own model); those that can take a call now first.
    pub(crate) fn writer_picks(
        &self,
        conversation: Option<&str>,
        first: Option<Pick>,
    ) -> Vec<Pick> {
        // Owned: the user's compactors and the connectors' ids, out of the settings' lock
        // before each connector is asked (which reads them again).
        let (compactors, ids): (Vec<Pick>, Vec<String>) = {
            let cfg = self.config.read();
            let ids = cfg.connectors.iter().map(|c| c.id.clone()).collect();
            (cfg.compactor.clone(), ids)
        };
        // At its normal speed: the speed the conversation chose is for its turns, not for a
        // small task on the side.
        let own = conversation
            .and_then(|id| self.pick_of(id))
            .map(|p| Pick { speed: None, ..p });
        let writer = |connector: &str| self.tier_pick(connector, Tier::Writer);
        // A conversation on a server of this machine: what the user set, then its own model,
        // nothing chosen for it elsewhere (nothing of it leaves the machine unless set so).
        let local = conversation.is_some_and(|id| self.on_machine(id));
        let mut picks: Vec<Pick> = Vec::new();
        picks.extend(first);
        if !local && let Some(own) = &own {
            picks.extend(writer(&own.connector));
        }
        picks.extend(compactors);
        if !local {
            for c in &ids {
                picks.extend(writer(c));
            }
        }
        picks.extend(own);
        let mut seen: Vec<Pick> = Vec::new();
        for p in picks {
            // The same model of the same connector is asked once, whatever its effort.
            let twice = seen
                .iter()
                .any(|q| q.connector == p.connector && q.model == p.model);
            if !twice && self.provider(&p.connector).is_some() {
                seen.push(p);
            }
        }
        // Those that can take a call now first; the others are still tried after them.
        let (ready, later): (Vec<Pick>, Vec<Pick>) =
            seen.into_iter().partition(|p| self.usable_for(p));
        ready.into_iter().chain(later).collect()
    }

    fn connector_name(&self, id: &str) -> String {
        self.config
            .read()
            .connectors
            .iter()
            .find(|c| c.id == id)
            .map_or_else(|| id.to_string(), |c| c.name.clone())
    }
}

impl Engine {
    /// Whether some connector can write a commit message now.
    pub fn can_write_commit_message(&self, conversation: Option<&str>) -> bool {
        !self.inner.commit_picks(conversation).is_empty()
    }

    /// Writes a commit message for `folder`'s repository; it streams as `GitUpdate::Message`,
    /// each update with the number this answers. One asked again replaces the one being written,
    /// and its numbers are higher: what the one before still says is told apart.
    pub fn write_commit_message(&self, folder: PathBuf, conversation: Option<String>) -> u64 {
        let stop = CancellationToken::new();
        let at = self.inner.git.start_draft(&folder, stop.clone());
        // A share of the engine's state for the task that writes it.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            let send = |d: Draft| {
                let _ = inner.events.send(EngineEvent::Git {
                    // Each update names its folder (a small path, per update).
                    folder: folder.clone(),
                    update: GitUpdate::Message(at, d),
                });
            };
            let end = tokio::select! {
                d = write(&inner, &folder, conversation.as_deref(), &send) => d,
                _ = stop.cancelled() => Draft::Stopped,
            };
            send(end);
            inner.git.end_draft(&folder, at);
        });
        at
    }

    /// Stops the commit message being written for `folder`; what streamed stays where it is.
    pub fn stop_commit_message(&self, folder: &Path) {
        self.inner.git.stop_draft(folder);
    }
}

/// Reads the changes, then asks the models in turn; answers how it ended.
async fn write(
    inner: &Arc<Inner>,
    folder: &Path,
    conversation: Option<&str>,
    send: &impl Fn(Draft),
) -> Draft {
    send(Draft::Asked { model: None });
    // No more of the diff is read than the prompt can keep of its ends.
    let input = match alpaa_git::commit_input(folder, prompt::DIFF_BUDGET).await {
        Ok(input) => input,
        Err(e) => return Draft::Failed(Failure::Git(e.to_string())),
    };
    if input.diff.trim().is_empty() && input.new_files.is_empty() {
        return Draft::Failed(Failure::Nothing);
    }
    let rules = prompt::rules(&input.root);
    let (request, spread) = prompt::prompt(&input, rules.as_deref());
    let mut round = 0;
    loop {
        let picks = inner.commit_picks(conversation);
        if picks.is_empty() {
            return Draft::Failed(Failure::NoConnector);
        }
        let mut worst: Option<Failure> = None;
        for pick in picks {
            send(Draft::Asked {
                model: Some(pick.model.clone()),
            });
            // Where its context goes, told to the conversation whose folder it is (cloned: each
            // try's spread is its own, a few numbers).
            let weighed = conversation.map(|id| Weighed {
                id,
                spread: spread.clone(),
            });
            match call(inner, &pick, SYSTEM, &request, true, None, weighed, send).await {
                Ok(message) => return Draft::Done(message),
                Err(f) => {
                    if worst.as_ref().is_none_or(|w| f.weight() > w.weight()) {
                        worst = Some(f);
                    }
                }
            }
        }
        let failure = worst.unwrap_or(Failure::Down);
        // An outage is asked again a few times, quietly; what needs the user is said at once.
        match (failure, ROUNDS.get(round)) {
            (Failure::Down, Some(wait)) => {
                send(Draft::Retrying);
                tokio::time::sleep(*wait).await;
                round += 1;
            }
            (failure, _) => return Draft::Failed(failure),
        }
    }
}

/// One model asked once, with no tool: its answer, or why not. Its usage and limits count as any
/// call's; what streams goes to `send`. `foreground`: the user waits on it (a commit message: a
/// rejection fails it at once, the next model is asked); else it is a summary nobody watches (a
/// title). `weighed`: where its context goes, told once it ended (`context`).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn call(
    inner: &Arc<Inner>,
    pick: &Pick,
    system: &str,
    request: &str,
    foreground: bool,
    conversation: Option<&str>,
    weighed: Option<Weighed<'_>>,
    send: &impl Fn(Draft),
) -> Result<String, Failure> {
    let ask = Ask {
        // Cloned: the call owns its pick (a few short strings).
        pick: pick.clone(),
        // Allocated: the call owns its prompt and its block.
        system: system.into(),
        blocks: vec![Block::new(request, false)],
        imgs: Vec::new(),
        tools: None,
        foreground,
    };
    let message = ask_once(inner, ask, conversation, weighed, &|said| match said {
        Some(text) => send(Draft::Text(shown_so_far(text))),
        None => send(Draft::Retrying),
    })
    .await?;
    let message = clean(&message);
    if message.is_empty() {
        Err(Failure::Down)
    } else {
        Ok(message)
    }
}

/// One call with no tool, asked once: its whole text, or why not. Its usage and limits count as
/// any call's; `send` is told the text so far as it streams, and None when the provider starts
/// over (a retry). `weighed`: where its context goes, told once it ended (`context`).
pub(crate) async fn ask_once(
    inner: &Arc<Inner>,
    ask: Ask,
    conversation: Option<&str>,
    weighed: Option<Weighed<'_>>,
    send: &impl Fn(Option<&str>),
) -> Result<String, Failure> {
    let about = crate::tally::About {
        conversation,
        purpose: crate::tally::Purpose::Other,
    };
    // The pick outlives the ask, which the provider takes (a few short strings).
    let pick = &ask.pick.clone();
    let Some(provider) = inner.provider(&pick.connector) else {
        return Err(Failure::Down);
    };
    let (tx, mut rx) = unbounded_channel();
    let (_inbox, in_rx) = unbounded_channel();
    let stop = CancellationToken::new();
    // Dropped (the user stopped it), the call ends with it.
    let _guard = stop.clone().drop_guard();
    let fut = provider.call(ask, tx, in_rx, stop.clone());
    tokio::pin!(fut);
    // The text as it streams, kept for what the end may not repeat.
    let mut text = String::new();
    let mut spent = false;
    let mut told: Vec<Told> = Vec::new();
    let mut counts = Counts::default();
    let mut seen = |ev: Event, text: &mut String| match ev {
        Event::Text(piece) => {
            text.push_str(&piece);
            send(Some(text));
        }
        Event::Retry { .. } => {
            text.clear();
            send(None);
        }
        ev => {
            spent |= crate::compactor::account_seen(inner, pick, ev, &mut told, about, &mut counts)
        }
    };
    let end = loop {
        tokio::select! {
            Some(ev) = rx.recv() => seen(ev, &mut text),
            end = &mut fut => break end,
        }
    };
    while let Ok(ev) = rx.try_recv() {
        seen(ev, &mut text);
    }
    if let Some(w) = weighed {
        inner.told_side(pick, w, counts);
    }
    if spent {
        inner.save_usage();
        inner.emit_connectors();
    }
    match end.stop {
        None if end.ok => {
            inner.link(&pick.connector, Link::Connected);
            inner.unlimit(pick);
            inner.relimit(&pick.connector);
            Ok(if end.text.trim().is_empty() {
                text
            } else {
                end.text
            })
        }
        Some(Stop::Auth) => {
            inner.link(&pick.connector, Link::Disconnected);
            Err(Failure::SignedOut(inner.connector_name(&pick.connector)))
        }
        Some(Stop::Limit) => {
            let scope = limits::refusal_scope(&pick.model, &told, &end.text);
            let until = inner.limit(pick, scope, &told);
            Err(Failure::Limit(Some(until)))
        }
        Some(Stop::Credit) => Err(Failure::Credit(inner.connector_name(&pick.connector))),
        Some(Stop::Fail) => Err(Failure::Refused(end.text.trim().to_string())),
        Some(Stop::Cut) => Err(Failure::Cut),
        _ => Err(Failure::Down),
    }
}

/// What streamed so far, as the field shows it: nothing until the message's tag came (what a
/// model writes before it is no message), then the message as it comes.
pub(crate) fn shown_so_far(text: &str) -> String {
    if text.contains("<message>") {
        clean(text)
    } else {
        String::new()
    }
}

/// The message as it goes in the field: what the model put between `<message>` and
/// `</message>` (all it wrote if it used no tag), without a tag still being written, the fences
/// or quotes a model may wrap it in, nor blank lines at its ends.
pub(crate) fn clean(text: &str) -> String {
    const OPEN: &str = "<message>";
    const CLOSE: &str = "</message>";
    let mut t = match text.find(OPEN) {
        Some(k) => {
            let rest = &text[k + OPEN.len()..];
            rest.split(CLOSE).next().unwrap_or(rest)
        }
        None => text,
    };
    // While it streams, a tag half written is not the message's.
    for tag in [OPEN, CLOSE] {
        if let Some(k) = (1..tag.len()).rev().find(|k| t.ends_with(&tag[..*k])) {
            t = &t[..t.len() - k];
        }
    }
    let mut t = t.trim();
    if let Some(rest) = t.strip_prefix("```") {
        // The fence's language tag, if any, ends its line.
        t = rest.split_once('\n').map_or("", |(_, body)| body);
        t = t.trim_end().strip_suffix("```").unwrap_or(t);
    }
    let t = t.trim();
    let t = match (t.strip_prefix('"'), t.ends_with('"') && t.len() > 1) {
        (Some(inner), true) if !inner[..inner.len() - 1].contains('"') => &inner[..inner.len() - 1],
        _ => t,
    };
    t.trim().to_string()
}

#[cfg(test)]
mod tests;
