use super::{Coding, ask_in, clean, folders};
use crate::{call, config, sign_in};
use alpaa_connectors::ClaudeCodeCli;
use alpaa_core::{Mode, Subagent};
use std::time::Duration;

pub async fn observations() {
    let cfg = config("claude-live-monitor");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-live-monitor");
    let tools = Coding::new(&dirs, Mode::Full, None);
    let provider = ClaudeCodeCli::new(cfg.clone());
    let (end, _) = call(
        &provider,
        ask_in("opus", "background monitor", &tools),
        |_, _| {},
    )
    .await;
    assert!(end.ok, "{end:?}");
    let started = std::time::Instant::now();
    while !cfg.config_dir.join("interrupted.json").exists() || tools.reports().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(20));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(tools.reports()[0].contains("Tests passed"));
    tools.jobs().1.unwrap().stop("watch");
    loop {
        let final_usage = tools.subagents.lock().unwrap().iter().any(|s| {
            matches!(s, Subagent::Usage { call, usage, .. } if call.is_empty() && usage.input == 8 && usage.output == 7)
        });
        if final_usage && tools.jobs().0.last().is_some_and(|s| s.is_empty()) {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "buffered final usage was not delivered"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        tools.reports().len(),
        1,
        "neither replay nor the user's stop is another report"
    );
    clean(&dirs, &cfg);
}
