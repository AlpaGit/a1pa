use alpaa_connectors::OfferedSpeed;

use super::*;

fn told(id: &str, model: &str, efforts: &[&str], speeds: &[&str]) -> OfferedModel {
    OfferedModel {
        id: id.into(),
        model: model.into(),
        name: String::new(),
        about: String::new(),
        efforts: efforts.iter().map(|e| e.to_string()).collect(),
        default_effort: None,
        speeds: speeds.iter().map(|s| OfferedSpeed::bare(s)).collect(),
    }
}

/// A model is described only in its provider's words, from the account's own list: an
/// API's catalog says nothing, and no words of ours stand in.
#[test]
fn a_model_is_described_only_by_its_provider() {
    let config = crate::connect::tests::of(ConnectorKind::AnthropicAccount);
    let mut haiku = told("haiku", "claude-haiku-5-5", &[], &[]);
    haiku.about = "Fastest for quick answers".into();
    let all = [haiku, told("sonnet", "claude-sonnet-5-5", &[], &[])];
    let o = Offering {
        config: &config,
        offered: &all,
    };
    let said = Some("Fastest for quick answers");
    assert_eq!(o.about("haiku").as_deref(), said);
    let mut opus = told("default", "claude-opus-5-5", &[], &[]);
    opus.about = "Opus 5.5: best for everyday, complex tasks".into();
    let named = [opus];
    let n = Offering {
        config: &config,
        offered: &named,
    };
    assert_eq!(
        n.about("default").as_deref(),
        Some("best for everyday, complex tasks"),
        "the name the list shows just before is not said twice"
    );
    assert_eq!(
        o.about("claude-haiku-5-5").as_deref(),
        said,
        "by the model too"
    );
    assert_eq!(o.about("sonnet"), None, "it said nothing");
    let api = crate::connect::tests::of(ConnectorKind::AnthropicApi);
    assert_eq!(Offering::settings(&api).about("claude-opus-5-5"), None);
}

/// Every model a Claude account lists, `default` as the model it stands for unless another
/// entry names it, a larger window apart; an alias the catalog gave reads as its model.
#[test]
fn an_accounts_models_are_every_one_it_lists() {
    let config = crate::connect::tests::of(ConnectorKind::AnthropicAccount);
    let all = [
        told("default", "claude-opus-5-5", &["low", "max"], &["fast"]),
        told("sonnet", "claude-sonnet-5-5", &["low"], &[]),
        told("sonnet[1m]", "claude-sonnet-5-5", &["low"], &[]),
        told("haiku", "claude-haiku-5-5", &[], &[]),
        told("claude-opus-4-8", "claude-opus-4-8", &["high"], &["fast"]),
    ];
    let o = Offering {
        config: &config,
        offered: &all,
    };
    assert_eq!(
        o.models(),
        [
            "claude-opus-5-5",
            "sonnet",
            "sonnet[1m]",
            "haiku",
            "claude-opus-4-8"
        ]
    );
    assert!(o.same("opus", "claude-opus-5-5"), "the catalog's alias");
    assert!(!o.same("sonnet", "sonnet[1m]"), "another window");
    let listed = o.models();
    assert_eq!(o.aliases("claude-opus-5-5", &listed), ["opus", "default"]);
    assert!(o.aliases("sonnet[1m]", &listed).is_empty());
    assert_eq!(o.label("opus", ""), "Opus 5.5");
    assert_eq!(o.label("sonnet[1m]", ""), "Sonnet 5.5 1M");
    assert_eq!(o.speeds("claude-opus-5-5"), ["fast"]);
    assert_eq!(o.speeds("opus"), ["fast"]);
    assert!(o.speeds("sonnet").is_empty(), "no speed it did not tell");
    assert_eq!(o.efforts("claude-opus-4-8"), ["high"]);
    assert!(!o.takes_efforts("haiku"));
    // Nothing told: the catalog's.
    let bare = Offering::settings(&config);
    assert_eq!(bare.models(), ["opus", "sonnet", "haiku"]);
    assert_eq!(bare.speeds("opus"), ["fast"]);
    assert!(bare.speeds("haiku").is_empty());
}

/// A pick keeps only the effort and the speed its model takes here, whatever model they were
/// set on: the one filter of a pick moved, a preset's on another model and the last pick's.
#[test]
fn a_pick_keeps_what_its_model_takes() {
    let config = crate::connect::tests::of(ConnectorKind::AnthropicAccount);
    let all = [
        told("opus", "claude-opus-5-5", &["low", "max"], &["fast"]),
        told("sonnet", "claude-sonnet-5-5", &["low"], &[]),
    ];
    let o = Offering {
        config: &config,
        offered: &all,
    };
    let on = |model: &str, effort: &str, speed: &str| Pick {
        connector: "acct".into(),
        model: model.into(),
        effort: Some(effort.into()),
        speed: Some(speed.into()),
    };
    let sonnet = o.taken(on("sonnet", "max", "fast"));
    assert_eq!((sonnet.effort, sonnet.speed), (None, None));
    let low = o.taken(on("sonnet", "low", "fast"));
    assert_eq!((low.effort.as_deref(), low.speed), (Some("low"), None));
    assert_eq!(
        o.taken(on("opus", "max", "fast")),
        on("opus", "max", "fast")
    );
}
