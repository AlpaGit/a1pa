use alpaa_core::{Mode, Pick};

use super::*;
use crate::config::{ConnectorConfig, ConnectorKind};
use crate::events::Link;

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

/// An Anthropic key the conversation runs on, and an OpenAI one.
fn two(openai: Link) -> Vec<ConnectorView> {
    vec![
        view("a", ConnectorKind::AnthropicApi, Link::Connected),
        view("o", ConnectorKind::OpenaiApi, openai),
    ]
}

fn own(views: &[ConnectorView]) -> Pick {
    let o = Offering::of(&views[0]);
    Pick {
        connector: "a".into(),
        model: o.models()[1].into(),
        effort: Some("medium".into()),
        speed: None,
    }
}

fn got(cfg: &Config, agent: Agent, views: &[ConnectorView]) -> (String, String, Option<String>) {
    let (p, _) = resolve(cfg, agent, Some(&own(views)), views).unwrap();
    (p.connector, p.model, p.effort)
}

/// With nothing set, each rule finds its model among the connectors there are: the light and
/// the best of the conversation's, another provider's best for the Reviewer (its own best when
/// the other is signed out), the conversation's own model and effort for the Worker.
#[test]
fn each_rule_follows_the_connectors_there_are() {
    let cfg = Config::default();
    let views = two(Link::Connected);
    let (a, o) = (Offering::of(&views[0]), Offering::of(&views[1]));
    let (light, best) = (a.light_model().unwrap(), a.best_model().unwrap());
    assert_ne!(light, best);
    let mine = own(&views);

    let (c, m, e) = got(&cfg, Agent::Explorer, &views);
    assert_eq!((c.as_str(), m.as_str()), ("a", light));
    assert_eq!(e.as_deref(), a.takes_effort(light, "low").then_some("low"));
    assert_eq!(got(&cfg, Agent::Planner, &views).1, best);
    assert_eq!(
        got(&cfg, Agent::Reviewer, &views),
        (
            "o".into(),
            o.best_model().unwrap().into(),
            Some("high".into())
        )
    );
    assert_eq!(
        got(&cfg, Agent::Worker, &views),
        (mine.connector, mine.model, mine.effort)
    );
    let modes = Agent::ALL.map(|agent| resolve(&cfg, agent, Some(&own(&views)), &views).unwrap().1);
    assert_eq!(modes, [Some(Mode::Full); 4]);

    // The conversation's own model, even one its connector lists by another name.
    let alias = Pick {
        model: "an-alias".into(),
        ..own(&views)
    };
    let (p, _) = resolve(&cfg, Agent::Worker, Some(&alias), &views).unwrap();
    assert_eq!(p.model, "an-alias");

    // The conversation's speed goes with the Worker alone.
    let fast = Pick {
        model: best.into(),
        speed: Some("fast".into()),
        ..own(&views)
    };
    let speed = |agent| resolve(&cfg, agent, Some(&fast), &views).unwrap().0.speed;
    assert_eq!(
        (speed(Agent::Planner), speed(Agent::Worker).as_deref()),
        (None, Some("fast"))
    );

    let alone = two(Link::Disconnected);
    assert_eq!(got(&cfg, Agent::Reviewer, &alone).0, "a");
    assert_eq!(got(&cfg, Agent::Reviewer, &alone).1, best);
}

/// The Explorer on a connector that lists no light model takes its middle one, and on one that
/// lists neither, the conversation's own model.
#[test]
fn the_explorer_without_a_light_model_takes_the_middle_one() {
    let cfg = Config::default();
    let all = two(Link::Connected);
    let full = Offering::of(&all[0]);
    let (middle, best) = (full.middle_model().unwrap(), full.best_model().unwrap());
    let listed = |ids: &[&str]| {
        let mut views = two(Link::Connected);
        views[0].offered = ids
            .iter()
            .map(|id| alpaa_connectors::OfferedModel {
                id: id.to_string(),
                model: id.to_string(),
                name: String::new(),
                about: String::new(),
                efforts: Vec::new(),
                default_effort: None,
                speeds: Vec::new(),
            })
            .collect();
        views
    };
    let on = |views: &[ConnectorView], model: &str| {
        let own = Pick {
            connector: "a".into(),
            model: model.into(),
            effort: None,
            speed: None,
        };
        resolve(&cfg, Agent::Explorer, Some(&own), views)
            .unwrap()
            .0
            .model
    };
    let no_light = listed(&[best, middle]);
    assert_eq!(Offering::of(&no_light[0]).light_model(), None);
    assert_eq!(on(&no_light, best), middle);
    let best_only = listed(&[best]);
    assert_eq!(Offering::of(&best_only[0]).middle_model(), None);
    // Neither: the conversation's own, a model the list does not name.
    assert_eq!(on(&best_only, "an-alias"), "an-alias");
}

/// A model the user fixed wins while its connector can take a call; signed out, the rule takes
/// over. The mode the user set wins too; nothing to run on, nothing resolves.
#[test]
fn a_fixed_model_wins_while_it_can_run() {
    let views = two(Link::Connected);
    let other = Offering::of(&views[1]).models()[1].to_string();
    let mut cfg = Config::default();
    cfg.agents.push(Changed {
        name: "explorer".into(),
        connector: Some("o".into()),
        model: Some(other.clone()),
        mode: Some(Mode::Edits),
        ..Default::default()
    });
    let (p, mode) = resolve(&cfg, Agent::Explorer, Some(&own(&views)), &views).unwrap();
    assert_eq!(
        (p.connector.as_str(), p.model.as_str()),
        ("o", other.as_str())
    );
    assert_eq!(mode, Some(Mode::Full));

    let out = two(Link::Disconnected);
    let light = Offering::of(&out[0]).light_model().unwrap();
    assert_eq!(got(&cfg, Agent::Explorer, &out).1, light);
    assert!(resolve(&cfg, Agent::Explorer, None, &[]).is_none());
}

/// `list_models` gives the agents the user did not hide, resolved, one line each with the note
/// on one line, worded for the start_chat the conversation has.
#[test]
fn the_agents_read_the_ones_shown_on_one_line_each() {
    let views = two(Link::Connected);
    let mut cfg = Config::default();
    cfg.agents.push(Changed {
        name: "planner".into(),
        hidden: true,
        ..Default::default()
    });
    cfg.agents.push(Changed {
        name: "worker".into(),
        when: Some("the  long\nwork".into()),
        ..Default::default()
    });
    let said = for_agents(&cfg, Some(&own(&views)), &views, true);
    assert!(
        said.contains("pass its name as start_chat's agent"),
        "{said}"
    );
    assert!(!said.contains("\"planner\""), "{said}");
    let light = Offering::of(&views[0]).light_model().unwrap();
    assert!(said.contains(&format!("\"explorer\": a {light}")), "{said}");
    assert!(
        said.contains(", mode full access. When to use it: Find"),
        "{said}"
    );
    assert!(
        said.contains(", mode full access. When to use it: the long work\n"),
        "{said}"
    );
    assert_eq!(said.lines().count(), 4, "{said}");
    let older = for_agents(&cfg, Some(&own(&views)), &views, false);
    assert!(
        older.contains("pass its connector, model, effort and mode"),
        "{older}"
    );
    assert!(for_agents(&cfg, None, &[], true).is_empty());
}

/// In the settings file: nothing written while none changed; an agent of a newer version, a key
/// and a mode this one does not know are kept as written; one without its name is left out.
#[test]
fn changed_agents_go_round_the_settings_file() {
    let none = String::from_utf8(Config::default().to_bytes().unwrap()).unwrap();
    assert!(!none.contains("agent"), "{none}");
    let text = r#"
[[agent]]
name = "reviewer"
connector = "o"
model = "m"
hidden = true

[[agent]]
name = "tester"
mode = "review"
color = "teal"

[[agent]]
model = "m"
"#;
    let c = Config::parse(text).unwrap();
    assert_eq!(c.agents.len(), 2);
    assert!(!shown(&c, Agent::Reviewer) && shown(&c, Agent::Planner));
    let written = String::from_utf8(c.to_bytes().unwrap()).unwrap();
    assert_eq!(Config::parse(&written).unwrap().agents, c.agents);
    assert!(written.contains("mode = \"review\""), "{written}");
    assert!(written.contains("color = \"teal\""), "{written}");

    // A mode this version reads takes the newer one's place; back to default keeps the rest.
    let mut newer = c.agents[1].clone();
    newer.mode = Some(Mode::Edits);
    let mut c = c;
    c.agents[1] = newer.settled();
    let read = Config::parse(&String::from_utf8(c.to_bytes().unwrap()).unwrap()).unwrap();
    assert_eq!(read.agents[1].mode, Some(Mode::Edits));
    let back = read.agents[1].back();
    assert!(!back.known() && back.more.contains_key("color"));
    assert!(read.agents[1].known());
}

/// A conversation started as an agent from the command line runs on the model its rule finds
/// there and in its mode, and new conversations keep their default.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_conversation_takes_an_agent_and_leaves_the_default_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let e = crate::plans::tests::engine(&dir.path().join("data"));
    let id = e.create_in(Vec::new()).id;
    let default = e.config().default_pick;
    e.apply_agent(&id, "explorer", None);
    let meta = e.conversations().into_iter().find(|m| m.id == id).unwrap();
    let views = e.inner.connector_views();
    let light = Offering::of(&views[0]).light_model().unwrap();
    assert_eq!(meta.pick.map(|p| p.model).as_deref(), Some(light));
    assert_eq!(meta.mode, Some(Mode::Full));
    assert!(
        meta.plan.is_none(),
        "a1pa set the mode: no plan to run after it"
    );
    assert_eq!(e.config().default_pick, default);
    tokio::task::spawn_blocking(move || e.shutdown())
        .await
        .unwrap();
}
