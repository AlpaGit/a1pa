//! The local MCP server holds against clients that send too much, or nonsense: each loses its
//! own connection, the server answers the next one.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, BoxFuture, CacheCaps, Caps, End, Event, Kind, Pick, Provider};
use alpaa_engine::config::{ConnectorConfig, ConnectorKind, Paths};
use alpaa_engine::{Engine, EngineEvent, Options, TurnState};
use alpaa_memory::prompt::Features;
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

struct Account {
    asks: Mutex<Vec<Ask>>,
}

impl Provider for Account {
    fn caps(&self, _model: &str) -> Caps {
        Caps {
            vision: false,
            tools: true,
            reasoning: false,
            context: 200_000,
            cache: CacheCaps {
                explicit: false,
                marks: 0,
                lookback: 0,
                ttl_ms: 300_000,
            },
            concurrency: 8,
            images: alpaa_core::ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        _inbox: UnboundedReceiver<alpaa_core::Input>,
        _stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let turn = ask.tools.is_some();
        self.asks.lock().push(ask);
        Box::pin(async move {
            if turn {
                let _ = events.send(Event::Entry {
                    kind: Kind::Agent,
                    text: "ok".into(),
                });
            }
            End::ok("ok")
        })
    }
}

/// Sends raw bytes; answers what came back before the server closed (or a second passed).
async fn raw(addr: &str, bytes: &[u8]) -> String {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let _ = s.write_all(bytes).await;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 65536];
    loop {
        match tokio::time::timeout(Duration::from_secs(1), s.read(&mut buf)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
            Ok(Ok(n)) => out.extend_from_slice(&buf[..n]),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_mcp_server_holds_against_bad_clients() {
    let dir = tempfile::tempdir().unwrap();
    let account = Arc::new(Account {
        asks: Mutex::new(Vec::new()),
    });
    let a = account.clone();
    let factory: alpaa_engine::Factory =
        Arc::new(move |_: &ConnectorConfig, _: &alpaa_engine::Build| {
            Some(a.clone() as Arc<dyn Provider>)
        });
    // Never the machine's home: nothing of the user's is scanned or imported.
    alpaa_engine::import::tests_home(&Paths::in_dir(dir.path()).data, None);
    alpaa_engine::tests_without_disk_flush();
    let (engine, mut rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory,
            pricer: Arc::new(|_, _| 0),
            features: Features::default(),
        },
    );
    engine.add_connector(ConnectorConfig {
        id: "acct".into(),
        kind: ConnectorKind::AnthropicAccount,
        name: "acct".into(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    });
    engine.set_config(|c| {
        c.default_pick = Some(Pick {
            connector: "acct".into(),
            model: "opus".into(),
            effort: None,
            speed: None,
        })
    });
    let meta = engine.create();
    // With a file it names by where a1pa keeps it: a zoom gives that place on this machine.
    let pdf = engine.put_file("a.pdf".into(), b"%PDF-1.7 kept").unwrap();
    engine.send_out(
        &meta.id,
        alpaa_engine::conversations::Out {
            text: "remember this".into(),
            files: vec![pdf],
        },
    );
    // 20 s in all, whatever else the engine says meanwhile.
    let end = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        match tokio::time::timeout_at(end, rx.recv()).await {
            Ok(Some(EngineEvent::Turn {
                state: TurnState::Idle,
                ..
            })) => break,
            Ok(Some(_)) => {}
            other => panic!("no turn: {other:?}"),
        }
    }
    let url = account.asks.lock()[0]
        .tools
        .as_ref()
        .unwrap()
        .mcp_url()
        .expect("an MCP url");
    let rest = url.strip_prefix("http://").unwrap();
    let (addr, path) = rest.split_once('/').unwrap();
    let path = format!("/{path}");

    // A body far too large is refused before it is read.
    let huge = format!("POST {path} HTTP/1.1\r\nContent-Length: 999999999999\r\n\r\n");
    assert!(raw(addr, huge.as_bytes()).await.starts_with("HTTP/1.1 413"));
    // A line without end is cut.
    let endless = vec![b'G'; 64 << 10];
    let got = raw(addr, &endless).await;
    assert!(got.is_empty() || got.starts_with("HTTP/1.1 4"), "{got}");
    // A request with too many headers is refused.
    let mut many = format!("POST {path} HTTP/1.1\r\n");
    for k in 0..500 {
        many.push_str(&format!("X-{k}: y\r\n"));
    }
    many.push_str("\r\n");
    assert!(raw(addr, many.as_bytes()).await.starts_with("HTTP/1.1 431"));
    // Only a1pa's own CLIs are answered: a page of a web site (it names its own host, or sends
    // its origin) gets nothing.
    let body = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"zoom","arguments":{"id":0,"n":1}}}"#;
    let ask = |extra: &str| {
        format!(
            "POST {path} HTTP/1.1\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    };
    for bad in [
        "Host: evil.example:80\r\n".to_string(),
        format!("Host: {addr}\r\nOrigin: http://evil.example\r\n"),
        String::new(),
    ] {
        let got = raw(addr, ask(&bad).as_bytes()).await;
        assert!(got.starts_with("HTTP/1.1 403"), "{bad:?}: {got}");
    }
    // And the server still answers a good one.
    let good = ask(&format!("Host: {addr}\r\n"));
    let got = raw(addr, good.as_bytes()).await;
    assert!(got.contains("0+0|user: remember this"), "{got}");
    let kept = Paths::in_dir(dir.path()).data.join("files");
    let here = format!("kept at {}", kept.display()).replace('\\', "\\\\");
    assert!(got.contains(&here), "{got}");
    engine.shutdown();
}
