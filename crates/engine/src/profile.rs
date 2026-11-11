//! An agent's profile, chosen per conversation (docs/CONNECTORS.md §1.4): its own way of working
//! as it lists them (Kiro's agents, another agent's modes: a session option of category `mode`),
//! read with its models and kept in its settings. A conversation keeps the one it chose with the
//! connector it was chosen on (`Meta::profile`), where alone it holds; none chosen, the agent's
//! own default runs. Called a profile so it is never taken for a1pa's own mode (Plan,
//! Supervised...), which answers what the agent asks. The same in every interface.

use crate::Engine;
use crate::config::{AgentProfileSettings, ConnectorConfig};

crate::texts! {
    /// The profile's title, in the model's panel and its menu.
    profile_title { fr: "Profil de l'agent", en: "Agent profile" }
    /// A palette entry: run the conversation in `{profile}`.
    profile_entry { fr: "Profil de l'agent : {profile}", en: "Agent profile: {profile}" }
}

/// The profiles connector `c` offers, in its order; empty: none (not an agent, not read yet, or
/// an agent that offers none).
pub fn offered(c: &ConnectorConfig) -> &[AgentProfileSettings] {
    c.agent.as_ref().map_or(&[], |a| a.profiles.as_slice())
}

/// The profile conversation choice `chosen` (`Meta::profile`) runs in on connector `c`: the one
/// chosen there when the agent still lists it, else the agent's own default. None: it offers none.
pub fn in_force<'a>(
    c: &'a ConnectorConfig,
    chosen: Option<&(String, String)>,
) -> Option<&'a AgentProfileSettings> {
    let list = offered(c);
    let picked = chosen
        .filter(|(on, _)| *on == c.id)
        .and_then(|(_, p)| list.iter().find(|x| x.id == *p));
    picked.or_else(|| {
        let default = c.agent.as_ref()?.profile.as_deref();
        list.iter()
            .find(|x| Some(x.id.as_str()) == default)
            .or(list.first())
    })
}

/// What the agent says of profile `p`, written plainly (AGENTS.md §4). None: it says nothing.
/// Allocated: drawn where it is made.
pub fn about(p: &AgentProfileSettings) -> Option<String> {
    p.about.as_deref().map(crate::words::plain)
}

/// The profile a turn on connector `c` runs in for conversation choice `chosen`: the one chosen
/// there while the agent lists it, else the one the agent said a session starts in. Always named,
/// so a session gone on with (Smart-Compact off), or an agent that keeps the last profile chosen,
/// runs what a1pa shows; the call asks for nothing when the session runs it already. None: the
/// agent offers none, or said none. Owned: the turn's tools keep it.
pub(crate) fn for_turn(c: &ConnectorConfig, chosen: Option<&(String, String)>) -> Option<String> {
    let list = offered(c);
    let picked = chosen
        .filter(|(on, _)| *on == c.id)
        .map(|(_, p)| p)
        .filter(|p| list.iter().any(|x| x.id == **p));
    picked
        .or(c.agent.as_ref()?.profile.as_ref())
        .filter(|p| list.iter().any(|x| x.id == **p))
        .cloned()
}

impl crate::Inner {
    /// The profile conversation `id`'s turns on `connector` run in (`for_turn`).
    pub(crate) fn profile_of(&self, id: &str, connector: &str) -> Option<String> {
        // Copied out of the conversations' lock, so no two locks are held at once (a connector's
        // id and a profile's, once per turn).
        let chosen = self.convs.lock().get(id)?.profile.clone();
        let cfg = self.config.read();
        for_turn(cfg.connector(connector)?, chosen.as_ref())
    }
}

impl Engine {
    /// Sets conversation `id`'s profile on the connector it runs on (None, or the agent's own
    /// default: none chosen, it follows that default). The next call takes it; no line in the
    /// conversation, nothing asked again: like an effort, it is no change of model.
    pub fn set_profile(&self, id: &str, profile: Option<String>) {
        let Some(pick) = self.inner.pick_of(id) else {
            return;
        };
        let default = self
            .inner
            .config
            .read()
            .connector(&pick.connector)
            .and_then(|c| c.agent.as_ref())
            // Copied: compared once the settings' lock is let go (a short id).
            .and_then(|a| a.profile.clone());
        let kept = profile
            .filter(|p| Some(p) != default.as_ref())
            .map(|p| (pick.connector, p));
        {
            let mut convs = self.inner.convs.lock();
            // Nothing written when nothing changes.
            if convs.get(id).is_none_or(|m| m.profile == kept) {
                return;
            }
            convs.update(id, |m| m.profile = kept);
        }
        self.inner.emit_conversations();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AgentSettings;

    #[test]
    fn both_languages_carry_the_same_placeholders() {
        for (name, fr, en) in super::ALL {
            assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
            assert_eq!(
                fr.contains("{profile}"),
                en.contains("{profile}"),
                "{name}: placeholders differ"
            );
        }
    }

    fn kiro() -> ConnectorConfig {
        let mut c = crate::connect::tests::of(crate::config::ConnectorKind::Agent);
        c.id = "kiro".into();
        let p = |id: &str| AgentProfileSettings {
            id: id.into(),
            ..Default::default()
        };
        c.agent = Some(AgentSettings {
            profiles: vec![p("default"), p("spec"), p("plan")],
            profile: Some("spec".into()),
            // Read already: adding it starts nothing.
            images: Some(true),
            ..Default::default()
        });
        c
    }

    /// The one chosen on this connector while the agent lists it, else the agent's own default,
    /// else its first; a choice made on another connector holds nothing here.
    #[test]
    fn the_profile_in_force() {
        let c = kiro();
        let id = |chosen: Option<(&str, &str)>| {
            let chosen = chosen.map(|(a, b)| (a.to_string(), b.to_string()));
            in_force(&c, chosen.as_ref()).map(|p| p.id.clone())
        };
        assert_eq!(id(None).as_deref(), Some("spec"), "the agent's default");
        assert_eq!(id(Some(("kiro", "plan"))).as_deref(), Some("plan"));
        assert_eq!(id(Some(("kiro", "gone"))).as_deref(), Some("spec"));
        assert_eq!(id(Some(("other", "plan"))).as_deref(), Some("spec"));
        let mut quiet = kiro();
        if let Some(a) = quiet.agent.as_mut() {
            a.profile = None;
        }
        assert_eq!(
            in_force(&quiet, None).map(|p| p.id.as_str()),
            Some("default"),
            "no default said: the first"
        );
        let api = crate::connect::tests::of(crate::config::ConnectorKind::AnthropicApi);
        assert!(in_force(&api, None).is_none() && offered(&api).is_empty());
        // A turn always names the profile in force: the agent's default when none is chosen,
        // never its first.
        let chosen = |p: &str| Some(("kiro".to_string(), p.to_string()));
        assert_eq!(
            for_turn(&c, chosen("plan").as_ref()).as_deref(),
            Some("plan")
        );
        assert_eq!(for_turn(&c, None).as_deref(), Some("spec"));
        assert_eq!(
            for_turn(&c, chosen("gone").as_ref()).as_deref(),
            Some("spec")
        );
        assert_eq!(for_turn(&quiet, None), None, "no default said: none asked");
    }

    /// A profile chosen goes in the conversation's meta with its connector, a turn there takes
    /// it, a branch keeps it, and nothing else changes (no line, the pick as it was); the agent's
    /// own default chosen is no choice at all.
    #[test]
    fn a_profile_is_kept_with_its_connector() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (e, _rx) = Engine::start_on(
            rt.handle().clone(),
            crate::Options {
                paths: crate::config::Paths::in_dir(dir.path()),
                factory: std::sync::Arc::new(|_, _| None),
                pricer: std::sync::Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        e.add_connector(kiro());
        let id = e.create().id;
        let pick = alpaa_core::Pick {
            connector: "kiro".into(),
            model: "default".into(),
            effort: None,
            speed: None,
        };
        e.set_pick(&id, pick.clone());
        let meta_of = |e: &Engine| e.conversations().into_iter().find(|m| m.id == id).unwrap();
        let marks = meta_of(&e).marks.len();
        e.set_profile(&id, Some("plan".into()));
        let meta = meta_of(&e);
        assert_eq!(meta.profile, Some(("kiro".into(), "plan".into())));
        assert_eq!((meta.pick, meta.marks.len()), (Some(pick), marks));
        assert_eq!(e.inner.profile_of(&id, "kiro").as_deref(), Some("plan"));
        // A branch works in its parent's profile, as in its mode.
        let branch = e.branch(&id, 0, Some("Autrement".into())).unwrap();
        assert_eq!(branch.profile, Some(("kiro".into(), "plan".into())));
        e.set_profile(&id, Some("spec".into()));
        assert_eq!(meta_of(&e).profile, None, "the agent's default: none kept");
        assert_eq!(
            e.inner.profile_of(&id, "kiro").as_deref(),
            Some("spec"),
            "and a turn asks for it all the same: a session gone on with may run another"
        );
    }
}
