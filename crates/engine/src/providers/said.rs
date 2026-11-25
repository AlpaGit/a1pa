//! The provider rows in words, in French and in English (AGENTS.md §9), the same in the window's
//! settings and empty state and in the terminal's dialog: what a row is, where it stands, its
//! action, and the key being checked.

use std::borrow::Cow;

use super::{Action, Group, ProviderId, Row, State};
use crate::config::ConnectorKind;
use crate::{ConnectorView, Link};

crate::texts! {
    /// What a1pa sees of a connector's program (`seen`), a line each.
    seen_found { fr: "Programme : {at}", en: "Program: {at}" }
    seen_runs {
        fr: "Programme : {at}, qui lance {package}",
        en: "Program: {at}, which starts {package}",
    }
    seen_not_found {
        fr: "Programme : {program}, introuvable dans le PATH",
        en: "Program: {program}, not found on the PATH",
    }
    seen_not_there {
        fr: "Programme : introuvable à cet endroit ({at})",
        en: "Program: not found at this place ({at})",
    }
    seen_script {
        fr: "Programme : {program} introuvable, {script} est un script npm qu'a1pa ne lance pas",
        en: "Program: {program} not found, {script} is an npm script a1pa does not start",
    }
    seen_said { fr: "Réponse de {name} à --version : {said}", en: "{name} answers --version: {said}" }
    seen_empty { fr: "{name} ne répond rien à --version", en: "{name} answers nothing to --version" }
    seen_failed { fr: "{name} ne démarre pas : {why}", en: "{name} does not start: {why}" }
    seen_timed_out {
        fr: "{name} ne répond pas à --version en {s} s",
        en: "{name} does not answer --version within {s} s",
    }
    seen_path { fr: "PATH vu par a1pa : {path}", en: "PATH a1pa sees: {path}" }
    seen_path_empty { fr: "PATH vu par a1pa : vide", en: "PATH a1pa sees: empty" }
    seen_reading { fr: "Lecture du programme…", en: "Reading the program…" }
    /// The window's button that shows them, and its palette entry.
    seen_button { fr: "Diagnostic", en: "Diagnostic" }
    seen_palette { fr: "Diagnostic du programme : {name}", en: "Program diagnostic: {name}" }
    hint_anthropic { fr: "Compte Claude ou clé API", en: "Claude account or API key" }
    hint_openai { fr: "Compte ChatGPT ou clé API", en: "ChatGPT account or API key" }
    hint_google {
        fr: "Compte Google (Google AI Pro, Ultra ou gratuit), par Antigravity",
        en: "Google account (Google AI Pro, Ultra or free), through Antigravity",
    }
    hint_own_server {
        fr: "Une adresse qui parle Chat Completions, Responses ou Messages",
        en: "An address that speaks Chat Completions, Responses or Messages",
    }
    hint_own_agent {
        fr: "Une commande qui parle l'Agent Client Protocol",
        en: "A command that speaks the Agent Client Protocol",
    }
    own_server { fr: "Autre serveur", en: "Other server" }
    own_agent { fr: "Autre agent", en: "Other agent" }
    answering { fr: "Répond sur cet ordinateur", en: "Answering on this computer" }
    looking { fr: "Recherche de {cli}…", en: "Looking for {cli}…" }
    ready { fr: "{cli} est connecté sur cet ordinateur", en: "{cli} is signed in on this computer" }
    signed_out {
        fr: "{cli} est installé, pas encore connecté",
        en: "{cli} is installed, not signed in yet",
    }
    not_installed { fr: "{cli} n'est pas installé", en: "{cli} is not installed" }
    installing { fr: "Installation de {cli}…", en: "Installing {cli}…" }
    install_failed {
        fr: "L'installation de {cli} n'a pas abouti : {why}",
        en: "Installing {cli} did not finish: {why}",
    }
    scenario_installs_nothing { fr: "un scénario n'installe rien", en: "a scenario installs nothing" }
    no_installer { fr: "aucune installation connue", en: "no known install" }
    engine_gone { fr: "le moteur s'est arrêté", en: "the engine stopped" }
    npm_missing { fr: "npm est introuvable : il vient avec Node.js (nodejs.org)", en: "npm was not found: it comes with Node.js (nodejs.org)" }

    connect { fr: "Connecter", en: "Connect" }
    sign_in { fr: "Se connecter", en: "Sign in" }
    install { fr: "Installer", en: "Install" }
    /// The install's button while it runs.
    installing_now { fr: "Installation…", en: "Installing…" }
    reconnect { fr: "Se reconnecter", en: "Sign in again" }
    /// The button of a login apart while it runs (`ConnectorView::apart`).
    signing_in_now { fr: "Connexion…", en: "Signing in…" }
    new_key { fr: "Changer la clé", en: "Change the key" }
    update { fr: "Mettre à jour", en: "Update" }
    add { fr: "Ajouter", en: "Add" }

    connected_as { fr: "connecté en tant que {who}", en: "signed in as {who}" }
    connected { fr: "connecté", en: "connected" }
    checking { fr: "vérification…", en: "checking…" }
    to_reconnect { fr: "à reconnecter", en: "to sign in again" }
    key_refused { fr: "clé refusée", en: "key refused" }
    missing { fr: "non installé", en: "not installed" }
    outdated { fr: "version à mettre à jour", en: "version to update" }
    signing_in { fr: "connexion dans le navigateur…", en: "signing in, in the browser…" }

    get_key { fr: "Obtenir une clé", en: "Get a key" }
    checking_key { fr: "Vérification de la clé…", en: "Checking the key…" }
    key_refused_by { fr: "{provider} refuse cette clé : {why}", en: "{provider} refuses this key: {why}" }
    key_no_credit {
        fr: "Clé ajoutée, sans crédit pour l'instant : {why}",
        en: "Key added, out of credit for now: {why}",
    }
    key_unsure {
        fr: "Pas de réponse claire de {provider} : {why}",
        en: "No clear answer from {provider}: {why}",
    }
    add_anyway { fr: "Ajouter quand même", en: "Add anyway" }
    /// A CLI to install by hand, where only the window installs it (the terminal).
    by_hand { fr: "{hint} : {command}", en: "{hint}: {command}" }

    add_provider { fr: "Ajouter un fournisseur", en: "Add a provider" }
    group_online { fr: "Services en ligne", en: "Online services" }
    group_machine { fr: "Sur cet ordinateur", en: "On this computer" }
    group_agents { fr: "Agents de code", en: "Coding agents" }
    group_own { fr: "Sur mesure", en: "Custom" }
}

/// The name of the CLI an account kind runs through, the same in every language.
pub fn cli_name(kind: ConnectorKind) -> &'static str {
    match kind {
        ConnectorKind::ChatgptAccount => "Codex",
        ConnectorKind::GoogleAccount => "Antigravity",
        _ => "Claude Code",
    }
}

/// A row's name: the provider's, or the words of a row that adds one from nothing.
pub fn name(row: &Row) -> Cow<'static, str> {
    match row.id {
        ProviderId::OwnServer(None) => Cow::Borrowed(own_server()),
        ProviderId::OwnAgent(None) => Cow::Borrowed(own_agent()),
        // A copy of a static name is free; the user's own is copied for the frame.
        _ => row.name.clone(),
    }
}

/// What a row not set up says beside its name: where it stands, else what it is.
pub fn hint(row: &Row) -> Cow<'static, str> {
    let cli = super::entry(&row.id)
        .and_then(|e| e.account)
        .map(cli_name)
        .unwrap_or_default();
    // A sentence with the CLI's name in it: one string per row drawn.
    let with_cli = |text: &str| Cow::Owned(text.replace("{cli}", cli));
    match &row.state {
        State::Looking => with_cli(looking()),
        State::Ready => with_cli(ready()),
        State::SignedOut => with_cli(signed_out()),
        State::NotInstalled => with_cli(not_installed()),
        State::Installing => with_cli(installing()),
        State::InstallFailed(why) => {
            // The installer's words, its machine separators made punctuation (AGENTS.md §4).
            let why = crate::words::plain(why);
            Cow::Owned(
                install_failed()
                    .replace("{cli}", cli)
                    .replace("{why}", &why),
            )
        }
        State::Answering => Cow::Borrowed(answering()),
        // A service, a server of this machine or an agent: its group's title says what it is.
        _ => Cow::Borrowed(match &row.id {
            ProviderId::Anthropic => hint_anthropic(),
            ProviderId::OpenAi => hint_openai(),
            ProviderId::Google => hint_google(),
            ProviderId::OwnServer(_) => hint_own_server(),
            ProviderId::OwnAgent(_) => hint_own_agent(),
            _ => "",
        }),
    }
}

/// An action's words.
pub fn action(action: &Action) -> &'static str {
    match action {
        Action::Connect(_) | Action::AddLocal(_) | Action::AddAgent(_) => connect(),
        Action::SignIn(_) => sign_in(),
        Action::Install(_) | Action::InstallAgent(_) => install(),
        Action::Reconnect(_) | Action::Apart(_) => reconnect(),
        Action::NewKey(_) => new_key(),
        Action::Update(_) => update(),
        Action::Open => connect(),
    }
}

/// The words of a row's primary action: a row that sets a provider up from nothing adds one.
pub fn row_action(row: &Row) -> Option<&'static str> {
    let a = row.action.as_ref()?;
    Some(match (&row.id, a) {
        (ProviderId::OwnServer(None) | ProviderId::OwnAgent(None), Action::Open) => add(),
        _ => action(a),
    })
}

/// The title of a group of providers not set up yet; None for Anthropic and OpenAI, first and
/// untitled.
pub fn group(group: Group) -> Option<&'static str> {
    match group {
        Group::Main => None,
        Group::Online => Some(group_online()),
        Group::Machine => Some(group_machine()),
        Group::Agents => Some(group_agents()),
        Group::Own => Some(group_own()),
    }
}

/// Where a connector stands, in a few words: signed in as whom, to sign in again, its key
/// refused, not installed, being read; empty for a key not used yet or the demo's (nothing is
/// known until a call tells). `signing_in`: its login runs.
pub fn standing(v: &ConnectorView, signing_in: bool) -> String {
    let key = matches!(
        v.config.kind,
        ConnectorKind::AnthropicApi | ConnectorKind::OpenaiApi | ConnectorKind::Server
    );
    // A login apart signs in though the account is signed in (`Engine::sign_in_apart`).
    if (signing_in && v.link != Link::Connected) || v.apart {
        return self::signing_in().to_string();
    }
    // An agent whose read or fetch a1pa words (its program missing, being fetched, a sign-in
    // asked): its listing says where it stands, whatever was known before.
    if v.config.kind == ConnectorKind::Agent && v.listing.as_ref().is_some_and(|l| l.worded()) {
        return String::new();
    }
    // Owned: the line joins it with the connector's other facts.
    match v.link {
        Link::Connected => {
            let who = match &v.usage.identity {
                Some(who) => connected_as().replace("{who}", who),
                None => connected().to_string(),
            };
            // Its CLI at a version known to be broken: seen at a glance, not only opened.
            let broken = v
                .cli
                .as_ref()
                .is_some_and(|c| c.state != crate::clis::CliState::Updating);
            match broken {
                true => format!("{who}, {}", outdated()),
                false => who,
            }
        }
        Link::Disconnected if key => key_refused().to_string(),
        Link::Disconnected => to_reconnect().to_string(),
        Link::Missing => missing().to_string(),
        // An account or an agent whose state is being read; a key, the demo: nothing to read.
        // An agent whose read or fetch says where it stands already.
        Link::Unknown if v.config.kind == ConnectorKind::Agent && v.listing.is_some() => {
            String::new()
        }
        Link::Unknown if v.config.kind.is_account() || v.config.kind == ConnectorKind::Agent => {
            checking().to_string()
        }
        Link::Unknown | Link::Unread => String::new(),
    }
}

/// A subscription's name as its provider spells it (`max`, `pro`), as a name: "Max".
pub fn plan(plan: &str) -> String {
    let mut chars = plan.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
