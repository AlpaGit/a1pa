//! Who an account is signed in as, beside its link, as the provider cards say it in every
//! interface (docs/CONNECTORS.md §1.2 and §3): an account that follows its CLI's sign-in on this
//! computer (its folder is the CLI's own), two accounts of one provider signed in as one
//! identity, and an identity that changed behind an account. Nothing here blocks: calls go on,
//! and the automatic switch only never counts the same account twice (`one_account`).

use super::Action;
use crate::ConnectorView;
use crate::config::{Config, ConnectorKind};
use crate::usage::{UsageBook, same_account as same};

crate::texts! {
    follows {
        fr: "Ce compte suit la connexion de {cli} sur cet ordinateur.",
        en: "This account follows {cli}'s sign-in on this computer.",
    }
    apart { fr: "Séparer", en: "Separate" }
    apart_tip {
        fr: "Lui donner son propre dossier et s'y connecter",
        en: "Give it a folder of its own and sign in there",
    }
    same_as { fr: "Même compte que {name}", en: "Same account as {name}" }
    /// The same, among a line's facts.
    same_as_fact { fr: "même compte que {name}", en: "same account as {name}" }
    again_tip {
        fr: "Se connecter de nouveau, dans son propre dossier",
        en: "Sign in again, in its own folder",
    }
    changed {
        fr: "Connecté maintenant en tant que {who}, à la place de {was} : son usage repart de zéro.",
        en: "Now signed in as {who}, in place of {was}: its usage starts again from zero.",
    }
}

/// Whether a kind of account signs in within a folder of its own (Claude Code, Codex): the
/// kinds whose two accounts can be signed in as one identity by mistake.
fn in_a_folder(kind: ConnectorKind) -> bool {
    matches!(
        kind,
        ConnectorKind::AnthropicAccount | ConnectorKind::ChatgptAccount
    )
}

/// Who account `v` is signed in as, for its kind of account.
fn identity(v: &ConnectorView) -> Option<&str> {
    v.usage
        .identity
        .as_deref()
        .filter(|_| in_a_folder(v.config.kind))
}

/// Another account of `v`'s provider signed in as the same identity, as `v`'s card says it.
#[derive(Debug)]
pub struct Twin<'a> {
    /// The account it is the same as.
    pub other: &'a ConnectorView,
    /// `v` is the one to sign in again (`Engine::sign_in_apart`), the other keeps its sign-in.
    pub fix: bool,
}

/// The account `v` is the same as, among `views`. Of accounts signed in as one identity, the
/// one that keeps its sign-in is the one that came to it first: one with a folder of its own
/// before one that follows its CLI's sign-in (a terminal moved that one), then one whose
/// identity never changed before one whose did (the latest change last), then the first in the
/// list. Every other is the one to sign in again, and names it; it names the first other.
pub fn twin<'a>(v: &ConnectorView, views: &'a [ConnectorView]) -> Option<Twin<'a>> {
    let who = identity(v)?;
    let group = || {
        views.iter().enumerate().filter(move |(_, o)| {
            o.config.kind == v.config.kind && identity(o).is_some_and(|w| same(w, who))
        })
    };
    let (_, keeper) =
        group().min_by_key(|&(k, o)| (o.follows_cli, o.usage.was.as_ref().map(|w| w.1), k))?;
    if keeper.config.id != v.config.id {
        return Some(Twin {
            other: keeper,
            fix: true,
        });
    }
    group()
        .map(|(_, o)| o)
        .find(|o| o.config.id != v.config.id)
        .map(|other| Twin { other, fix: false })
}

/// Whether `action` is a login apart already under way (`ConnectorView::apart`): its button is
/// at work and takes no gesture, in every interface.
pub fn under_way(action: &Action, views: &[ConnectorView]) -> bool {
    matches!(action, Action::Apart(id)
        if views.iter().any(|v| v.config.id == *id && v.apart))
}

/// Whether connectors `a` and `b` are one account: accounts of one kind signed in as one
/// identity, as their CLIs last told it. The automatic switch never goes from one to the other:
/// their windows are the same (docs/CONNECTORS.md §4).
pub(crate) fn one_account(cfg: &Config, usage: &UsageBook, a: &str, b: &str) -> bool {
    let kind = |id: &str| {
        cfg.connector(id)
            .map(|c| c.kind)
            .filter(|k| in_a_folder(*k))
    };
    let who = |id: &str| usage.get(id).and_then(|u| u.identity.as_deref());
    a != b
        && kind(a).is_some()
        && kind(a) == kind(b)
        && who(a).zip(who(b)).is_some_and(|(x, y)| same(x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Link;
    use crate::config::ConnectorConfig;
    use crate::usage::{ConnectorUsage, Was};

    fn account(id: &str, kind: ConnectorKind, who: &str) -> ConnectorView {
        ConnectorView {
            config: ConnectorConfig {
                id: id.into(),
                kind,
                name: id.into(),
                key: None,
                base_url: None,
                config_dir: None,
                server: None,
                agent: None,
                cli: None,
                own_models: None,
            },
            link: Link::Connected,
            usage: ConnectorUsage {
                identity: Some(who.into()),
                ..Default::default()
            },
            limited: None,
            limited_models: Default::default(),
            modes: Vec::new(),
            listing: None,
            cli: None,
            offered: Vec::new(),
            commands: Vec::new(),
            in_folders: Vec::new(),
            images: false,
            apart: false,
            follows_cli: false,
            usage_place: 0,
        }
    }

    fn twin_of<'a>(id: &str, views: &'a [ConnectorView]) -> Option<(&'a str, bool)> {
        let v = views.iter().find(|v| v.config.id == id).unwrap();
        twin(v, views).map(|t| (t.other.config.id.as_str(), t.fix))
    }

    /// Two ChatGPT accounts signed in as one: both say so; the one whose identity changed
    /// behind it is the one to sign in again. Another provider's account by that address, or
    /// another address, is another account.
    #[test]
    fn two_accounts_signed_in_as_one_say_so_and_the_last_one_signs_in_again() {
        let chatgpt = ConnectorKind::ChatgptAccount;
        let mut moved = account("chatgpt", chatgpt, "Travail@exemple.fr");
        moved.usage.was = Some(Was("perso@exemple.fr".into(), 1_000));
        let views = [
            moved,
            account("chatgpt-2", chatgpt, "travail@exemple.fr"),
            account(
                "claude",
                ConnectorKind::AnthropicAccount,
                "travail@exemple.fr",
            ),
            account("chatgpt-3", chatgpt, "autre@exemple.fr"),
        ];
        assert_eq!(twin_of("chatgpt", &views), Some(("chatgpt-2", true)));
        assert_eq!(twin_of("chatgpt-2", &views), Some(("chatgpt", false)));
        assert_eq!(twin_of("claude", &views), None);
        assert_eq!(twin_of("chatgpt-3", &views), None);
    }

    /// Of two accounts signed in as one, the one that follows its CLI's sign-in (a terminal
    /// moved it) signs in again, however the list orders them.
    #[test]
    fn the_account_that_follows_its_cli_is_the_one_to_sign_in_again() {
        let claude = ConnectorKind::AnthropicAccount;
        let mut follows = account("claude", claude, "moi@exemple.fr");
        follows.follows_cli = true;
        let views = [account("claude-2", claude, "moi@exemple.fr"), follows];
        assert_eq!(twin_of("claude", &views), Some(("claude-2", true)));
        assert_eq!(twin_of("claude-2", &views), Some(("claude", false)));
    }
}
