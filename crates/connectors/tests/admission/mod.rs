//! Waited summaries beside a full background lane, through the fake official CLIs.

use super::*;

pub const TESTS: &[Test] = &[
    (
        "claude: a promotable summary bypasses busy background admission",
        || Box::pin(waited(false)),
    ),
    (
        "codex: a promotable summary bypasses busy background admission",
        || Box::pin(waited(true)),
    ),
];

async fn waited(codex: bool) {
    let cfg = config(if codex {
        "codex-waited"
    } else {
        "claude-waited"
    });
    sign_in(&cfg.config_dir, if codex { "chatgpt" } else { "claude.ai" });
    let provider: Arc<dyn Provider> = if codex {
        Arc::new(alpaa_connectors::CodexCli::new(cfg.clone()))
    } else {
        Arc::new(ClaudeCodeCli::new(cfg.clone()))
    };
    let model = if codex { "gpt-6.1-sol" } else { "haiku" };
    let stop = CancellationToken::new();
    let mut tasks = Vec::new();
    let (events, mut seen) = unbounded_channel();
    // Saturate the declared account capacity while leaving its two waited-call places free.
    let background_jobs = usize::try_from(provider.caps(model).concurrency).unwrap() - 2;
    for i in 0..background_jobs {
        let (inbox, input) = unbounded_channel();
        // Several connector instances may share one account but have separate cached threads.
        let mut background = ask(model, "summary-hold", false);
        background.pick.connector = format!("shared-{i}");
        let call = provider.call(background, events.clone(), input, stop.child_token());
        tasks.push(tokio::spawn(async move {
            let _inbox = inbox;
            call.await
        }));
    }
    let result = tokio::time::timeout(Duration::from_secs(20), async {
        let mut started = std::collections::HashSet::new();
        while started.len() < background_jobs {
            if let Some(Event::Text(text)) = seen.recv().await
                && text.starts_with("summary started ")
            {
                started.insert(text);
            }
        }
        let (_inbox, input) = unbounded_channel();
        // foreground stays false: a rejected summary request is still an outage, never a refusal.
        let mut urgent = ask(model, "hello", false);
        urgent.pick.connector = "shared-0".into();
        let admission = alpaa_core::Admission::new();
        let call =
            provider.call_promotable(urgent, events, input, stop.child_token(), admission.clone());
        tokio::pin!(call);
        std::future::poll_fn(|cx| {
            assert!(
                call.as_mut().poll(cx).is_pending(),
                "the background places are occupied"
            );
            std::task::Poll::Ready(())
        })
        .await;
        // Codex first waits for its conversation's cache thread, which takes no place.
        assert_eq!(admission.queued(), !codex, "waiting for room, it says so");
        assert!(
            provider.room(),
            "two places stay for calls someone waits on"
        );
        admission.promote();
        call.await
    })
    .await;
    stop.cancel();
    let cleanup = tokio::time::Instant::now() + Duration::from_secs(20);
    for task in tasks {
        tokio::time::timeout_at(cleanup, task)
            .await
            .unwrap()
            .unwrap();
    }
    std::fs::remove_dir_all(&cfg.config_dir).unwrap();
    let end = result.expect("a waited summary finishes before the background calls are released");
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, if codex { "codex reply" } else { "reply 1" });
}
