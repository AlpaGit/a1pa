//! A turn's spread, told to the front ends: weighed when its call goes (with the instruction
//! files a coding agent's CLI loads, found off the async runtime), then once more with what the
//! provider counted for the call's first request, which teaches the model's rate (`Rates`).

use alpaa_core::{Pick, Provider, Usage};

use super::{Call, Spread, loaded};
use crate::chat::Chat;
use crate::config::ConnectorKind;
use crate::{EngineEvent, Inner};

impl Inner {
    /// Whether the call of `pick` goes to a coding agent's CLI: an account's model that runs in
    /// modes, whether or not the conversation is linked to a project.
    pub(crate) fn coding_cli(&self, id: &str, pick: &Pick, provider: &dyn Provider) -> bool {
        let account = self
            .config
            .read()
            .connector(&pick.connector)
            .is_some_and(|c| c.kind.is_account());
        account
            && !provider.modes(&pick.model).is_empty()
            && self.convs.lock().get(id).is_some_and(|m| m.room.is_none())
    }

    /// Whether the connector of `pick` says each request of a call apart: an agent of the Agent
    /// Client Protocol (Pi and OpenCode too) says its turn's usage in all, which is no request's
    /// context.
    pub(crate) fn counts_requests(&self, pick: &Pick) -> bool {
        self.config
            .read()
            .connector(&pick.connector)
            .is_some_and(|c| !c.kind.speaks_acp())
    }

    /// Whether a1pa weighs the whole of what the connector of `pick` sends: a key, a server (or
    /// the demo), whose count is of a1pa's parts alone; an account's CLI adds its own.
    pub(crate) fn sends_alone(&self, pick: &Pick) -> bool {
        self.config
            .read()
            .connector(&pick.connector)
            .is_some_and(|c| !c.kind.is_account() && c.kind != ConnectorKind::Agent)
    }

    /// Adds to `spread` the instruction files the conversation's coding agent's CLI loads by
    /// itself (`cwd` is the call's actual working directory), makes its bytes tokens at the
    /// model's rate, adds the average so far, then tells it.
    pub(crate) async fn weighed(
        &self,
        chat: &Chat,
        pick: &Pick,
        spread: &mut Spread,
        coding: bool,
        cwd: Option<std::path::PathBuf>,
    ) {
        if coding {
            // Owned: what the files are looked for with, moved to the blocking pool.
            let (cwd, account) = {
                let cwd = cwd.or_else(|| {
                    self.work_with(&chat.id, Some(pick))
                        .map(|w| w.cwd().to_path_buf())
                });
                let cfg = self.config.read();
                let account = cfg
                    .connector(&pick.connector)
                    .map(|c| (c.kind, crate::connect::account_dir(c, &self.paths)));
                (cwd, account)
            };
            if let (Some(cwd), Some((kind, home))) = (cwd, account) {
                match tokio::task::spawn_blocking(move || loaded(kind, &cwd, &home)).await {
                    Ok(found) => spread.with_instructions(found),
                    // The search stopped short: the turn goes on, its files untold.
                    Err(e) => tracing::warn!("instruction files not looked for: {e}"),
                }
            }
        }
        spread.rated(self.rates.of(&self.rate_key(pick)));
        spread.average = chat.st.lock().sums.average(Call::Turn);
        self.emit(EngineEvent::Context {
            // Owned: the event goes to every front end.
            id: chat.id.clone(),
            // Cloned: the event carries its copy; the call keeps the spread to count it.
            spread: spread.clone(),
        });
    }

    /// The key of the rate of `pick`'s model: its name, the same tokenizer behind a key and an
    /// account; a server's own (two servers may serve different models under one name).
    pub(crate) fn rate_key(&self, pick: &Pick) -> String {
        let server = self
            .config
            .read()
            .connector(&pick.connector)
            .is_some_and(|c| c.kind == ConnectorKind::Server);
        // Owned: the key, once per call weighed.
        if server {
            format!("{}/{}", pick.connector, pick.model)
        } else {
            pick.model.clone()
        }
    }

    /// What the CLI's own part of a turn depends on, for two turns to teach the rate only when it
    /// stayed the same: the connector, the model, whether it works in folders, the mode and the
    /// resolved working folder.
    fn cli_setting(
        &self,
        chat: &Chat,
        pick: &Pick,
        coding: bool,
        cwd: Option<&std::path::Path>,
    ) -> String {
        let (mode, linked) = self
            .convs
            .lock()
            .get(&chat.id)
            .map_or_else(Default::default, |m| {
                (
                    format!("{:?}", m.mode),
                    // Allocated only when no resolved `cwd` was passed.
                    if cwd.is_none() {
                        m.folders
                            .first()
                            .map(|f| f.display().to_string())
                            .unwrap_or_default()
                    } else {
                        String::new()
                    },
                )
            });
        // Owned: kept with the last count, once per turn counted.
        match cwd {
            Some(dir) => format!(
                "{}\n{}\n{coding}\n{mode}\n{}",
                pick.connector,
                pick.model,
                dir.display()
            ),
            None => format!(
                "{}\n{}\n{coding}\n{mode}\n{linked}",
                pick.connector, pick.model
            ),
        }
    }

    /// Sets what the provider counted (`first` and `last` requests of the call), learns the
    /// model's rate on it, adds the call to this run's average, then tells it. `fresh`: the
    /// call sent all it holds (Smart-Compact on), so its count is of what was weighed and, for an
    /// account's CLI, of what the CLI adds beside. `files`: the request carried images or PDFs,
    /// whose tokens are only estimated: nothing is learned from it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn counted(
        &self,
        chat: &Chat,
        pick: &Pick,
        mut spread: Spread,
        (first, last, traffic): (&Usage, &Usage, alpaa_core::Traffic),
        coding: bool,
        fresh: bool,
        files: bool,
        cwd: Option<&std::path::Path>,
    ) {
        let alone = self.sends_alone(pick);
        let key = self.rate_key(pick);
        let (bytes, tokens) = (spread.text_bytes(), first.prefix());
        // The pages a web search of the provider's read count as input of the request that ran
        // it: none of a1pa's bytes, so nothing to learn a rate from either.
        let files = files || first.web_searches > 0;
        if alone && !files {
            self.rates.learn(&key, bytes, tokens);
        }
        spread.count(first, last, !alone && fresh);
        if let Some(counted) = spread.counted.as_mut() {
            // Owned: one traffic record per context event, keeping the shared event enum small.
            counted.traffic = Some(Box::new(traffic));
            counted.reported_only = !alone;
        }
        let setting = (fresh && !alone).then(|| self.cli_setting(chat, pick, coding, cwd));
        spread.average = {
            let mut st = chat.st.lock();
            if let Some(setting) = setting {
                // Its CLI's own part falls out of two counts in a row with the same setting.
                if let Some((was, b, t)) = &st.sums.last
                    && *was == setting
                    && !files
                {
                    self.rates.learn_change(&key, (*b, *t), (bytes, tokens));
                }
                st.sums.last = (!files).then_some((setting, bytes, tokens));
            }
            st.sums.add(Call::Turn, &spread.shares);
            st.sums.average(Call::Turn)
        };
        self.emit(EngineEvent::Context {
            // Owned: the event goes to every front end.
            id: chat.id.clone(),
            spread,
        });
    }

    /// A turn whose provider counted nothing (an agent that says its turn's usage in all, a
    /// server that says none, a call stopped or failed): its weights still go in the average.
    pub(crate) fn uncounted(&self, chat: &Chat, spread: &Spread) {
        chat.st.lock().sums.add(Call::Turn, &spread.shares);
    }
}
