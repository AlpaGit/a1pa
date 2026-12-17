//! The Analytics and Usage pages with something to show, for the screenshots: a Claude
//! account (its 5 hours, its week, Opus's week used faster than it goes), a ChatGPT account at
//! its limit with two banked resets, an OpenAI key that spent today and this month, a second
//! Claude account added after the key (the settings keep it with the first one), a Google
//! account with its groups' windows, the Antigravity agent at the limit its reply said, and eleven
//! months of calls over a few conversations (weekdays busier than weekends, use growing over the
//! year), and their agents' time (`worked`). A conversation on the ChatGPT account shows its
//! limit's card. Nothing is called: the tally and the usage book are filled as calls would fill
//! them.

use alpaa_core::{Kind, Pick, Usage};
use alpaa_memory::NewMsg;

use crate::config::{ConnectorConfig, ConnectorKind};
use crate::limits::Scope;
use crate::tally::{self, About, Purpose, Spent};
use crate::{Engine, FailureKind};

use super::worked::{self, Work};

fn connector(id: &str, kind: ConnectorKind, name: &str) -> ConnectorConfig {
    // Owned strings: the settings keep them (a demo, once at start).
    ConnectorConfig {
        id: id.into(),
        kind,
        name: name.into(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

/// A small steady generator: the same year on every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 10_000) as f64 / 10_000.0
    }
}

pub(super) fn usage(engine: &Engine) {
    engine.add_connector(connector(
        "claude-perso",
        ConnectorKind::AnthropicAccount,
        "Claude perso",
    ));
    engine.add_connector(connector(
        "chatgpt-travail",
        ConnectorKind::ChatgptAccount,
        "ChatGPT travail",
    ));
    let key = ConnectorConfig {
        key: Some("sk-demo".into()),
        ..connector("openai", ConnectorKind::OpenaiApi, "Clé OpenAI")
    };
    engine.set_config(|c| c.connectors.push(key));
    engine.add_connector(connector(
        "claude-travail",
        ConnectorKind::AnthropicAccount,
        "Claude travail",
    ));
    let local = ConnectorConfig {
        base_url: Some("http://127.0.0.1:11434/v1".into()),
        ..connector("ollama", ConnectorKind::Server, "Ollama")
    };
    engine.add_connector(local);
    engine.add_connector(connector("google", ConnectorKind::GoogleAccount, "Google"));
    engine.add_connector(connector(
        "antigravity",
        ConnectorKind::Agent,
        "Antigravity",
    ));
    {
        let mut usage = engine.inner.usage.lock();
        for (id, who, plan) in [
            ("claude-perso", "moi@exemple.fr", "max"),
            ("chatgpt-travail", "travail@exemple.fr", "pro"),
            ("claude-travail", "travail@exemple.fr", "pro"),
        ] {
            usage.offer(
                id,
                alpaa_connectors::Offer {
                    identity: Some(who.into()),
                    ..Default::default()
                },
            );
            usage.plan(id, plan.into());
        }
        const H: u64 = 3_600;
        usage.window_read("claude-perso", "five_hour", 0.62, Some(2 * H + 600));
        usage.window_read("claude-perso", "seven_day", 0.48, Some(3 * 24 * H));
        usage.window_read("claude-perso", "seven_day_opus", 0.81, Some(3 * 24 * H));
        usage.window_read("chatgpt-travail", "five_hour", 1.0, Some(H + 1_500));
        usage.window_read("chatgpt-travail", "seven_day", 0.35, Some(5 * 24 * H));
        usage.resets("chatgpt-travail", 2);
        usage.window_read("claude-travail", "five_hour", 0.18, Some(4 * H));
        // Its week resets before Claude perso's: listed first on the Usage page.
        usage.window_read("claude-travail", "seven_day", 0.27, Some(2 * 24 * H));
        // A Google account's groups, as agy's `/usage` tells them: Claude and GPT not begun.
        usage.plan("google", "Google AI Pro".into());
        usage.window_read("google", "five_hour_gemini", 0.03, Some(3 * H + 1_080));
        usage.window_read(
            "google",
            "seven_day_gemini",
            0.41,
            Some(6 * 24 * H + 22 * H),
        );
        usage.window_read("google", "five_hour_3p", 0.0, None);
        usage.window_read("google", "seven_day_3p", 0.0, None);
    }
    // The Antigravity agent at the limit its reply said ("Your limit will reset in 5 days, 6
    // hours."), as a call tells it.
    let at_limit = Pick {
        connector: "antigravity".into(),
        model: "gemini-4-neon".into(),
        effort: None,
        speed: None,
    };
    let mut told = Vec::new();
    let resets = (5 * 24 + 6) * 3_600;
    engine
        .inner
        .told_window(&at_limit, crate::usage::LIMIT, 1.0, Some(resets), &mut told);
    let _back = engine.inner.limit(&at_limit, Scope::Account, &told);
    // The conversations the calls went to, oldest first.
    let titles = [
        "Plan de migration vers Postgres",
        "Refactor du module de paiement",
        "Architecture du flux d'événements",
        "Notes de lecture : Dune",
        "Script de sauvegarde des photos",
        "Idées pour le week-end à Lyon",
    ];
    // What each one's agent does: codes and builds, reads, or chats.
    let works = [
        Work::Codes {
            reads: 3,
            edits: 4,
            cmd: "cargo test --workspace",
            build: (40.0, 160.0),
        },
        Work::Codes {
            reads: 2,
            edits: 2,
            cmd: "npm run test:unit",
            build: (90.0, 420.0),
        },
        Work::Reads,
        Work::Chats,
        Work::Codes {
            reads: 1,
            edits: 3,
            cmd: "python -m pytest -q",
            build: (5.0, 25.0),
        },
        Work::Chats,
    ];
    let today = tally::today();
    let mut worked = worked::Dice(0x9e37_79b9_7f4a_7c15);
    // The agents' time of the weeks logged, by day and conversation: counted with the day's
    // calls.
    let mut times = std::collections::BTreeMap::new();
    let ids: Vec<String> = titles
        .iter()
        .zip(works)
        .map(|(t, work)| {
            let meta = engine.create();
            engine.rename(&meta.id, (*t).into());
            worked::seed(engine, &meta.id, work, today, &mut worked, &mut times);
            meta.id
        })
        .collect();
    let mut dice = Dice(0x2545_f491_4f6c_dd1d);
    // Apart from the calls' draws, so that they stay the same.
    let mut reviewed = Dice(0x6a09_e667_f3bc_c909);
    let tally = &engine.inner.tally;
    for back in (0..330).rev() {
        let day = today - back;
        if let Some(convs) = times.get(&day) {
            worked::count(engine, day, convs);
        }
        let weekend = tally::weekday(day) >= 5;
        let rest = if weekend { 0.6 } else { 0.12 };
        if back > 0 && dice.next() < rest {
            continue;
        }
        // More use as the year goes on, and some days far busier than others.
        let grow = 0.35 + 0.65 * (1.0 - back as f64 / 330.0);
        let busy = grow * (0.3 + 1.7 * dice.next() * dice.next());
        let calls = 2 + (dice.next() * 3.0) as usize;
        // The days before the weeks logged have their agents' time too.
        if back >= 24 {
            worked::earlier(engine, day, busy, &mut worked);
        }
        // a1pa's reviews of the agents' work that day: a few, most findings taken up.
        let started = (busy * 4.0 * (0.5 + reviewed.next())) as u64;
        if started > 0 {
            let findings = (started as f64 * 1.6 * reviewed.next()) as u64;
            let addressed = (findings as f64 * (0.6 + 0.4 * reviewed.next())) as u64;
            tally.add_reviews_on(
                day,
                tally::Reviews {
                    started,
                    findings,
                    addressed,
                },
            );
        }
        for _ in 0..calls {
            let conv = &ids[(dice.next() * ids.len() as f64) as usize % ids.len()];
            let (connector, model, speed) = match dice.next() {
                r if r < 0.50 => ("claude-perso", "opus[1m]", None),
                r if r < 0.65 => ("chatgpt-travail", "gpt-6-astra", None),
                r if r < 0.75 => ("chatgpt-travail", "gpt-6-astra", Some(alpaa_core::FAST)),
                r if r < 0.90 => ("openai", "gpt-6.1-sol", None),
                _ => ("ollama", "qwen3-30b-a3b", None),
            };
            let scale = |n: f64, noise: f64| (n * busy * (0.5 + noise)) as u64;
            let u = Usage {
                input: scale(12_000.0, dice.next()),
                cache_read: scale(900_000.0, dice.next()),
                cache_write: scale(40_000.0, dice.next()),
                output: scale(14_000.0, dice.next()),
                web_searches: 0,
                cache_write_long: 0,
            };
            spend(
                engine,
                day,
                today,
                conv,
                connector,
                model,
                speed,
                Purpose::Turn,
                u,
            );
        }
        if dice.next() < 0.2 {
            let t = Usage {
                input: 900,
                output: 30,
                ..Usage::default()
            };
            spend(
                engine,
                day,
                today,
                &ids[0],
                "openai",
                "gpt-6-luna",
                None,
                Purpose::Other,
                t,
            );
        }
    }
    tally.flush();
    tally.read_month();
    // The ChatGPT account at its limit, on a conversation that ran on it: its card.
    let pick = Pick {
        connector: "chatgpt-travail".into(),
        model: "gpt-6-astra".into(),
        effort: None,
        speed: None,
    };
    let limited = &ids[1];
    engine.set_pick(limited, pick.clone());
    let _until = engine.inner.limit(&pick, Scope::Account, &[]);
    engine.inner.emit(crate::EngineEvent::Failure {
        id: limited.clone(),
        failure: crate::Failure {
            kind: FailureKind::Limit,
            text: "You've hit your usage limit. Visit https://chatgpt.com/codex/settings/usage to purchase more credits or try again at 3:25 PM.".into(),
            connector: Some("chatgpt-travail".into()),
        },
    });
    engine.inner.save_usage();
    engine.inner.emit_connectors();
}

/// One call of the scenario: today's as a call counts it (the usage book too), the days before
/// straight into the tally.
#[allow(clippy::too_many_arguments)]
fn spend(
    engine: &Engine,
    day: tally::DayNo,
    today: tally::DayNo,
    conv: &str,
    connector: &str,
    model: &str,
    speed: Option<&str>,
    purpose: Purpose,
    usage: Usage,
) {
    // An API key has a price; an account has a plan, and a local server has none.
    let micros = if connector == "openai" {
        alpaa_connectors::cost(model, speed, &usage, alpaa_connectors::Day::from_days(day))
            .unwrap_or(0)
    } else {
        0
    };
    if day == today {
        let pick = Pick {
            connector: connector.into(),
            model: model.into(),
            effort: None,
            speed: speed.map(str::to_string),
        };
        let about = About {
            conversation: Some(conv),
            purpose,
        };
        engine.inner.count(&pick, speed, usage, micros, about);
    } else {
        engine.inner.tally.add_on(
            day,
            &Spent {
                conversation: Some(conv),
                connector,
                model,
                speed,
                purpose,
                usage,
                micros,
            },
        );
    }
}

/// The Usage page's scene, the automatic switch on: a third account out of its rotation, one
/// with its own threshold, the day's moves on the Usage page, and a project tied to an account
/// (its menu says so).
pub(super) fn switch(engine: &Engine) {
    usage(engine);
    engine.add_connector(connector(
        "claude-boulot",
        ConnectorKind::AnthropicAccount,
        "Claude boulot",
    ));
    engine.set_switch(true);
    engine.switch_change(crate::setting_list::SwitchChange::Strategy(
        crate::chat::Strategy::MyOrder,
    ));
    engine.switch_change(crate::setting_list::SwitchChange::Out {
        connector: "claude-boulot".into(),
        out: true,
    });
    // An account with its own threshold (its row says it).
    engine.switch_change(crate::setting_list::SwitchChange::Own {
        connector: "chatgpt-travail".into(),
        pct: Some(85),
    });
    {
        let mut usage = engine.inner.usage.lock();
        // Told as they happened: Claude perso's last five hours passed their line three hours ago (its
        // window now started since), then ChatGPT travail met its limit a moment ago.
        usage.moved("claude-perso", "chatgpt-travail", "over:short:91:90");
        usage.moved("chatgpt-travail", "claude-perso", "at its usage limit");
        let now = chrono::Local::now();
        let midnight = now
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|t| t.and_local_timezone(chrono::Local).earliest())
            .map_or(0, |t| t.timestamp_millis());
        for (who, ago) in [("claude-perso", 180), ("chatgpt-travail", 25)] {
            if let Some(m) = usage.by.get_mut(who).and_then(|u| u.today_moves.last_mut()) {
                m.0 = (now.timestamp_millis() - ago * 60_000).max(midnight);
            }
        }
    }
    engine.inner.emit_connectors();
    let folder = std::path::PathBuf::from(r"C:\work\app");
    let meta = engine.create_in(vec![folder.clone()]);
    engine.rename(&meta.id, "Refonte du tableau de bord".into());
    engine.seed(
        &meta.id,
        vec![NewMsg::new(Kind::User, "Par où commencer la refonte ?")],
    );
    engine.set_project(
        &folder,
        crate::projects::ProjectState {
            account: Some("claude-perso".into()),
            ..Default::default()
        },
    );
}

/// The switch scene with two permanent model redirections configured (one active with a fixed
/// effort, one paused) and a thread mark showing a model redirect, for Settings and thread captures.
pub(super) fn redirects(engine: &Engine) {
    switch(engine);
    // Give the demo Google account realistic discovered models and efforts as `agy` reports them.
    engine.set_config(|c| {
        if let Some(g) = c.connectors.iter_mut().find(|v| v.id == "google") {
            g.agent = Some(crate::config::AgentSettings {
                preset: None,
                command: "agy".into(),
                registry: None,
                protocol: None,
                args: Vec::new(),
                env: Default::default(),
                sensitive: Vec::new(),
                models: vec![
                    crate::config::AgentModelSettings {
                        id: "gemini-4-neon".into(),
                        name: Some("Gemini 4 Neon".into()),
                        efforts: vec!["low".into(), "medium".into(), "high".into(), "xhigh".into()],
                    },
                    crate::config::AgentModelSettings {
                        id: "gemini-4-hydrogen".into(),
                        name: Some("Gemini 4 Hydrogen".into()),
                        efforts: vec!["low".into(), "medium".into(), "high".into(), "xhigh".into()],
                    },
                ],
                images: None,
                profiles: Vec::new(),
                profile: None,
            });
        }
    });
    engine.redirect_change(crate::redirect::RedirectChange::Add(
        crate::redirect::ModelRedirect {
            from: "opus".into(),
            connector: "google".into(),
            model: "gemini-4-neon".into(),
            effort: Some("high".into()),
            enabled: true,
            more: toml::Table::new(),
        },
    ));
    engine.redirect_change(crate::redirect::RedirectChange::Add(
        crate::redirect::ModelRedirect {
            from: "fable".into(),
            connector: "chatgpt-travail".into(),
            model: "gpt-6-astra".into(),
            effort: None,
            enabled: false,
            more: toml::Table::new(),
        },
    ));
    if let Some(meta) = engine.conversations().into_iter().next() {
        engine.inner.convs.lock().update(&meta.id, |m| {
            m.marks.push(crate::marks::Mark {
                at: 1,
                from: ("claude-perso".into(), "claude-opus-5-5".into()),
                to: ("google".into(), "gemini-4-neon".into()),
                why: crate::redirect::WHY.into(),
            });
        });
        engine.inner.emit_conversations();
    }
}
