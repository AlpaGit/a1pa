//! A negotiated close reaches the process before its input or its lifetime ends.

use super::*;

pub(super) async fn closed() {
    let dir = folder("close");
    let marker = dir.join("closed");
    let host = Host::new(None, Decision::Allow, None);
    for gone in [false, true] {
        let configured = AcpConfig {
            env: vec![
                ("FAKE_ACP_CLOSE".into(), marker.display().to_string()),
                ("FAKE_ACP_CLOSE_GONE".into(), gone.to_string()),
            ],
            ..agent()
        };
        let facts = read_agent(&configured).await.expect("the agent read");
        assert_eq!(facts.current.as_deref(), Some("m1"));
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), "s1");
        std::fs::remove_file(&marker).unwrap();
        let (end, _) = call(
            &AcpAgent::new(configured),
            ask("default", "hello", &host),
            |_, _| {},
        )
        .await;
        assert!(end.ok, "{}", end.text);
        assert!(end.text.ends_with("hello"));
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), "s1");
        std::fs::remove_file(&marker).unwrap();
    }
}

pub(super) async fn stopped_while_closing() {
    let marker = folder("close-stopped").join("closed");
    let configured = AcpConfig {
        env: vec![
            ("FAKE_ACP_CLOSE".into(), marker.display().to_string()),
            ("FAKE_ACP_CLOSE_WAIT".into(), "true".into()),
        ],
        ..agent()
    };
    let provider = AcpAgent::new(configured);
    let host = Host::new(None, Decision::Allow, None);
    let (events, _received) = tokio::sync::mpsc::unbounded_channel();
    let (inbox, incoming) = tokio::sync::mpsc::unbounded_channel();
    let stop = tokio_util::sync::CancellationToken::new();
    let stopping = async {
        tokio::time::timeout(std::time::Duration::from_secs(20), async {
            while !marker.exists() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the agent receives session/close");
        inbox
            .send(Say::text("still unanswered").into())
            .expect("the closing inbox is open");
        stop.cancel();
    };
    let end = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        let (end, ()) = tokio::join!(
            provider.call(
                ask("default", "hello", &host),
                events,
                incoming,
                stop.clone()
            ),
            stopping,
        );
        end
    })
    .await
    .expect("Stop interrupts the close acknowledgement");
    assert_eq!(end.stop, Some(Stop::Lost));
    assert_eq!(
        end.left.len(),
        1,
        "the unprompted message goes back to the engine"
    );
    assert_eq!(end.left[0].text, "still unanswered");
}
