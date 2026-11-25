use super::*;
use crate::clis::{CliState, CliView};
use crate::config::{AgentSettings, Protocol, ServerSettings};
use crate::detect::Cli;

fn view(id: &str, kind: ConnectorKind, link: Link) -> ConnectorView {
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
        link,
        usage: Default::default(),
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

fn server(id: &str, preset: Option<&str>, link: Link) -> ConnectorView {
    let mut v = view(id, ConnectorKind::Server, link);
    v.config.server = Some(ServerSettings {
        preset: preset.map(str::to_string),
        ..Default::default()
    });
    v
}

fn agent(id: &str, preset: Option<&str>, link: Link) -> ConnectorView {
    let mut v = view(id, ConnectorKind::Agent, link);
    v.config.agent = Some(AgentSettings {
        preset: preset.map(str::to_string),
        command: "x".into(),
        ..Default::default()
    });
    v
}

fn row<'a>(rows: &'a [Row], id: &ProviderId) -> &'a Row {
    rows.iter()
        .find(|r| &r.id == id)
        .expect("a row for every provider")
}

fn found(claude: Found, codex: Found) -> [Cli; 2] {
    [
        Cli {
            kind: ConnectorKind::AnthropicAccount,
            found: claude,
        },
        Cli {
            kind: ConnectorKind::ChatgptAccount,
            found: codex,
        },
    ]
}

/// Nothing set up: every provider a1pa knows has its row, in the catalog's order, and each
/// one's action follows what the machine says: a CLI signed in is connected in one gesture, one
/// signed out signs in, one missing installs; a server of this machine that answers is added at
/// once; an agent is added from its preset; a service opens on its key.
#[test]
fn a_first_launch_offers_every_provider_with_the_action_its_state_calls_for() {
    let found = found(Found::SignedIn, Found::Missing);
    let answering = ["ollama".to_string()];
    let machine = Machine {
        found: Some(&found),
        answering: &answering,
        installs: &[],
    };
    let rows = list(&[], &machine);
    assert_eq!(rows.len(), catalog().len());
    assert!(rows.iter().all(|r| !r.set_up()));
    assert_eq!(rows[0].id, ProviderId::Anthropic);
    assert_eq!(rows[1].id, ProviderId::OpenAi);

    let anthropic = row(&rows, &ProviderId::Anthropic);
    assert_eq!(anthropic.state, State::Ready);
    assert_eq!(
        anthropic.action,
        Some(Action::Connect(ConnectorKind::AnthropicAccount))
    );
    let openai = row(&rows, &ProviderId::OpenAi);
    assert_eq!(
        (&openai.state, &openai.action),
        (
            &State::NotInstalled,
            &Some(Action::Install(ConnectorKind::ChatgptAccount))
        )
    );
    let ollama = row(&rows, &ProviderId::Server("ollama"));
    assert_eq!(
        (&ollama.state, &ollama.action),
        (&State::Answering, &Some(Action::AddLocal("ollama")))
    );
    let lmstudio = row(&rows, &ProviderId::Server("lmstudio"));
    assert_eq!(
        (&lmstudio.state, &lmstudio.action),
        (&State::Off, &Some(Action::Open))
    );
    let groq = row(&rows, &ProviderId::Server("groq"));
    assert_eq!(
        (groq.group, &groq.action),
        (Group::Online, &Some(Action::Open))
    );
    let gemini = row(&rows, &ProviderId::Agent("gemini"));
    assert_eq!(gemini.action, Some(Action::AddAgent("gemini")));

    // Still looked for: no action yet, nothing to press that would change under the pointer.
    let looking = list(
        &[],
        &Machine {
            found: None,
            ..machine
        },
    );
    assert_eq!(row(&looking, &ProviderId::Anthropic).state, State::Looking);
    assert_eq!(row(&looking, &ProviderId::Anthropic).action, None);

    let signed_out = found_rows(Found::SignedOut);
    assert_eq!(
        row(&signed_out, &ProviderId::Anthropic).action,
        Some(Action::SignIn(ConnectorKind::AnthropicAccount))
    );
}

fn found_rows(claude: Found) -> Vec<Row> {
    let found = found(claude, Found::SignedOut);
    list(
        &[],
        &Machine {
            found: Some(&found),
            ..Machine::default()
        },
    )
}

/// An install under way has no action (it runs); one that failed says why and offers to try
/// again.
#[test]
fn an_install_runs_then_says_why_it_failed() {
    let found = found(Found::Missing, Found::Missing);
    let installs = [
        (ConnectorKind::AnthropicAccount, Install::Running),
        (
            ConnectorKind::ChatgptAccount,
            Install::Failed("npm: not found".into()),
        ),
    ];
    let rows = list(
        &[],
        &Machine {
            found: Some(&found),
            answering: &[],
            installs: &installs,
        },
    );
    let anthropic = row(&rows, &ProviderId::Anthropic);
    assert_eq!(
        (&anthropic.state, &anthropic.action),
        (&State::Installing, &None)
    );
    let openai = row(&rows, &ProviderId::OpenAi);
    assert_eq!(openai.state, State::InstallFailed("npm: not found".into()));
    assert_eq!(
        openai.action,
        Some(Action::Install(ConnectorKind::ChatgptAccount))
    );

    // Installed by hand since: the failure is over, the row says what the CLI is now.
    let since = self::found(Found::Missing, Found::SignedOut);
    let rows = list(
        &[],
        &Machine {
            found: Some(&since),
            installs: &installs,
            ..Machine::default()
        },
    );
    assert_eq!(row(&rows, &ProviderId::OpenAi).state, State::SignedOut);

    // An account set up whose CLI is being installed offers no second install.
    let views = [view(
        "claude",
        ConnectorKind::AnthropicAccount,
        Link::Missing,
    )];
    let rows = list(
        &views,
        &Machine {
            installs: &installs[..1],
            ..Machine::default()
        },
    );
    let anthropic = row(&rows, &ProviderId::Anthropic);
    assert_eq!(
        (&anthropic.state, &anthropic.action),
        (&State::Installing, &None)
    );
}

/// The providers set up come first, in their connectors' order, each with all of its
/// connectors (an account and a key of Anthropic are one row); the others keep the catalog's
/// order after them. A server or an agent set up from nothing has a row of its own, under its
/// name; one from a preset is that preset's row.
#[test]
fn the_providers_set_up_come_first_with_all_their_connectors() {
    let views = [
        server("my-box", None, Link::Connected),
        view("openai", ConnectorKind::OpenaiApi, Link::Connected),
        view("claude", ConnectorKind::AnthropicAccount, Link::Connected),
        view("anthropic", ConnectorKind::AnthropicApi, Link::Connected),
        server("groq", Some("groq"), Link::Connected),
        agent("gem", Some("gemini"), Link::Connected),
    ];
    let rows = list(&views, &Machine::default());
    let first: Vec<&ProviderId> = rows.iter().take(5).map(|r| &r.id).collect();
    assert_eq!(
        first,
        [
            &ProviderId::OwnServer(Some("my-box".into())),
            &ProviderId::OpenAi,
            &ProviderId::Anthropic,
            &ProviderId::Server("groq"),
            &ProviderId::Agent("gemini"),
        ]
    );
    assert_eq!(rows[0].name, "my-box");
    assert_eq!(row(&rows, &ProviderId::Anthropic).connectors, [2, 3]);
    assert!(rows.iter().skip(5).all(|r| !r.set_up()));
    // The rest in the catalog's order: Anthropic and OpenAI are set up, so Google's account
    // leads, then the services.
    assert_eq!(rows[5].id, ProviderId::Google);
    assert_eq!(rows[6].id, ProviderId::Server("abliteration"));
    assert_eq!(
        rows.len(),
        catalog().len() + 1,
        "one more: the server of its own"
    );
}

/// The settings keep the connectors by provider, in the catalog's order, a provider's accounts
/// before its key, each group in the order its connectors came: every list of the accounts
/// reads so.
#[test]
fn the_connectors_stay_grouped_by_provider() {
    let mut connectors: Vec<ConnectorConfig> = [
        server("my-box", None, Link::Connected),
        view("openai", ConnectorKind::OpenaiApi, Link::Connected),
        view("perso", ConnectorKind::AnthropicAccount, Link::Connected),
        agent("gem", Some("gemini"), Link::Connected),
        view("chatgpt", ConnectorKind::ChatgptAccount, Link::Connected),
        view("anthropic", ConnectorKind::AnthropicApi, Link::Connected),
        server("groq", Some("groq"), Link::Connected),
        view("work", ConnectorKind::AnthropicAccount, Link::Connected),
    ]
    .into_iter()
    .map(|v| v.config)
    .collect();
    group(&mut connectors);
    let ids: Vec<&str> = connectors.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "perso",
            "work",
            "anthropic",
            "chatgpt",
            "openai",
            "groq",
            "gem",
            "my-box"
        ]
    );
}

/// A provider set up says what needs its user, the first connector that does: an account
/// signed out signs in again, a refused key is replaced in place, a CLI gone installs, an
/// agent's program gone is said (a1pa knows no install of it), a CLI at a broken version
/// updates; else it is
/// connected and asks for nothing.
#[test]
fn a_provider_set_up_asks_for_what_its_connectors_need() {
    let state = |v: ConnectorView| {
        let id = provider_of(&v.config);
        let rows = list(std::slice::from_ref(&v), &Machine::default());
        let r = rows
            .into_iter()
            .find(|r| r.id == id)
            .expect("its provider's row");
        (r.state, r.action)
    };
    assert_eq!(
        state(view("c", ConnectorKind::AnthropicAccount, Link::Connected)),
        (State::Connected, None)
    );
    assert_eq!(
        state(view("c", ConnectorKind::AnthropicAccount, Link::Unknown)),
        (State::Connected, None),
        "a state not read yet asks for nothing"
    );
    assert_eq!(
        state(view("c", ConnectorKind::ChatgptAccount, Link::Disconnected)),
        (State::Reconnect, Some(Action::Reconnect("c".into())))
    );
    assert_eq!(
        state(view("k", ConnectorKind::AnthropicApi, Link::Disconnected)),
        (State::Reconnect, Some(Action::NewKey("k".into())))
    );
    assert_eq!(
        state(view("c", ConnectorKind::AnthropicAccount, Link::Missing)),
        (
            State::Missing,
            Some(Action::Install(ConnectorKind::AnthropicAccount))
        )
    );
    assert_eq!(
        state(agent("a", Some("kiro"), Link::Missing)),
        (State::Missing, None)
    );
    assert_eq!(
        state(agent("a", Some("kiro"), Link::Disconnected)),
        (State::Reconnect, Some(Action::Reconnect("a".into())))
    );
    let mut old = view("c", ConnectorKind::AnthropicAccount, Link::Connected);
    old.cli = Some(CliView {
        name: "Claude Code".into(),
        version: "2.0.3".into(),
        update: Some("claude update".into()),
        state: CliState::Broken,
    });
    assert_eq!(
        state(old.clone()),
        (State::Outdated, Some(Action::Update("c".into())))
    );
    old.cli.as_mut().unwrap().state = CliState::Updating;
    assert_eq!(state(old), (State::Connected, None), "its update runs");

    // Two accounts: the one signed out decides, whichever comes first.
    let views = [
        view("a", ConnectorKind::AnthropicAccount, Link::Connected),
        view("b", ConnectorKind::AnthropicAccount, Link::Disconnected),
    ];
    let rows = list(&views, &Machine::default());
    assert_eq!(rows[0].action, Some(Action::Reconnect("b".into())));
}

/// What a row says beside its name, where it is not set up: where its CLI stands, else what it
/// is; and its action's words.
#[test]
fn a_row_says_where_it_stands_and_what_its_action_does() {
    crate::lang::set(crate::lang::Lang::En);
    let found = found(Found::SignedOut, Found::Missing);
    let rows = list(
        &[],
        &Machine {
            found: Some(&found),
            ..Machine::default()
        },
    );
    let anthropic = row(&rows, &ProviderId::Anthropic);
    assert_eq!(
        said::hint(anthropic),
        "Claude Code is installed, not signed in yet"
    );
    assert_eq!(said::row_action(anthropic), Some("Sign in"));
    assert_eq!(
        said::hint(row(&rows, &ProviderId::OpenAi)),
        "Codex is not installed"
    );
    assert_eq!(
        said::hint(row(&rows, &ProviderId::Server("groq"))),
        "",
        "its group says what it is"
    );
    let own = row(&rows, &ProviderId::OwnServer(None));
    assert_eq!(said::name(own), "Other server");
    assert_eq!(said::row_action(own), Some("Add"));
}

#[test]
fn both_languages_carry_the_same_placeholders() {
    fn holes(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(h, _)| h))
            .collect();
        v.sort();
        v
    }
    for (name, fr, en) in said::ALL.iter().chain(super::signed::ALL) {
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}

/// A key goes to its provider's own address, as the protocol its connector speaks, unless its
/// connector goes elsewhere (a blank address is the provider's own); an account takes no key.
#[test]
fn a_key_is_checked_where_its_connector_goes() {
    let given =
        |kind, url: Option<&str>| KeyGiven::of_kind(kind, "k".into(), url.map(str::to_string));
    let anthropic = given(ConnectorKind::AnthropicApi, None).expect("an API kind takes a key");
    assert_eq!(anthropic.base_url, "https://api.anthropic.com/v1");
    assert_eq!(anthropic.protocol, Protocol::Messages);
    let openai = given(ConnectorKind::OpenaiApi, Some("  ")).expect("an API kind takes a key");
    assert_eq!(openai.base_url, "https://api.openai.com/v1");
    assert_eq!(openai.protocol, Protocol::Chat);
    let elsewhere = given(ConnectorKind::OpenaiApi, Some("http://127.0.0.1:9/v1")).unwrap();
    assert_eq!(elsewhere.base_url, "http://127.0.0.1:9/v1");
    assert!(given(ConnectorKind::AnthropicAccount, None).is_none());
}

/// An agent whose program is missing offers to fetch it only when a1pa can (Antigravity's
/// preset names its registry entry, Gemini CLI's does not); while it comes, the row is at work;
/// a fetch that failed says why and offers it again.
#[test]
fn a_missing_agent_is_installed_only_where_a1pa_can() {
    let gemini = agent("gemini", Some("gemini"), Link::Missing);
    let mut antigravity = agent("antigravity", Some("antigravity"), Link::Unknown);
    antigravity.listing = Some(Listing::Missing);
    let views = [gemini, antigravity];
    let rows = list(&views, &Machine::default());
    let at = |id| {
        let r = row(&rows, &ProviderId::Agent(id));
        (&r.state, &r.action)
    };
    assert_eq!(at("gemini"), (&State::Missing, &None));
    assert_eq!(
        at("antigravity"),
        (
            &State::Missing,
            &Some(Action::InstallAgent("antigravity".into()))
        )
    );
    let mut fetching = views[1].clone();
    fetching.listing = Some(Listing::Fetching(Some(42)));
    let rows = list(&[fetching.clone()], &Machine::default());
    let r = row(&rows, &ProviderId::Agent("antigravity"));
    assert_eq!((&r.state, &r.action), (&State::Installing, &None));
    fetching.listing = Some(Listing::Unfetched(crate::servers::Unfetched::Network(
        "HTTP 404".into(),
    )));
    let rows = list(&[fetching], &Machine::default());
    let r = row(&rows, &ProviderId::Agent("antigravity"));
    assert_eq!(
        (&r.state, &r.action),
        (
            &State::InstallFailed("HTTP 404".into()),
            &Some(Action::InstallAgent("antigravity".into()))
        )
    );
}

/// An agent whose read or fetch says where it stands is not also "checking" nor "connected":
/// its listing says it alone.
#[test]
fn an_agents_listing_speaks_for_it() {
    let mut reading = agent("a", None, Link::Unknown);
    reading.listing = Some(Listing::Reading);
    assert_eq!(said::standing(&reading, false), "");
    let mut missing = agent("a", None, Link::Connected);
    missing.listing = Some(Listing::Missing);
    assert_eq!(said::standing(&missing, false), "");
    let unread = agent("a", None, Link::Unknown);
    assert!(!said::standing(&unread, false).is_empty(), "checking");
}

/// A connector is named with its provider where its own name does not say it.
#[test]
fn a_connector_is_titled_with_its_provider() {
    let mut key = view("k", ConnectorKind::OpenaiApi, Link::Connected).config;
    key.name = "Clé API".into();
    assert_eq!(titled(&key), "OpenAI (Clé API)");
    let mut router = server("r", Some("openrouter"), Link::Connected).config;
    router.name = "OpenRouter".into();
    assert_eq!(titled(&router), "OpenRouter");
    let mut own = server("o", None, Link::Connected).config;
    own.name = "Mon serveur".into();
    assert_eq!(titled(&own), "Mon serveur");
}
