//! Tests for the `discord` tool: Sunbird reverse-bridge (Discord Phoenix), Vencord loopback
//! bridge, local notes, live presence detection, and conversation prompt-version gating.

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::config::Paths;
use crate::{Engine, Options};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn engine(rt: &tokio::runtime::Runtime, dir: &std::path::Path) -> Engine {
    let (engine, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    engine
}

async fn send_raw_http(port: u16, raw: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).await.unwrap();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let mut len = 0usize;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        if line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.trim().split_once(':')
            && k.eq_ignore_ascii_case("content-length")
        {
            len = v.trim().parse().unwrap();
        }
    }
    let mut body = vec![0u8; len];
    if len > 0 {
        reader.read_exact(&mut body).await.unwrap();
    }
    (status, String::from_utf8(body).unwrap())
}

async fn spawn_mock_vencord_bridge(
    expected_secret: &'static str,
    reply: Value,
) -> (u16, tokio::task::JoinHandle<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (read, mut write) = stream.into_split();
        let mut reader = BufReader::new(read);
        let mut first = String::new();
        reader.read_line(&mut first).await.unwrap();
        assert!(first.starts_with("POST /query HTTP/1.1"));

        let mut content_len = 0usize;
        let mut saw_secret = false;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            if line.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = line.trim().split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    content_len = v.trim().parse().unwrap();
                } else if k.eq_ignore_ascii_case("x-bridge-secret") {
                    saw_secret = v.trim() == expected_secret;
                }
            }
        }
        assert!(saw_secret, "bridge request must carry X-Bridge-Secret");
        let mut body = vec![0u8; content_len];
        reader.read_exact(&mut body).await.unwrap();
        let received: Value = serde_json::from_slice(&body).unwrap();

        let resp_body = serde_json::to_vec(&reply).unwrap();
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            resp_body.len()
        );
        write.write_all(head.as_bytes()).await.unwrap();
        write.write_all(&resp_body).await.unwrap();
        write.flush().await.unwrap();
        received
    });
    (port, handle)
}

#[test]
fn sunbird_reverse_bridge_detects_presence_handles_send_and_rejects_foreign_origin() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(&rt, dir.path());
    let conv_id = engine.create().id;

    // Before Sunbird polls, the tool is hidden.
    assert!(!engine.inner.discord.connected());
    assert!(!engine.inner.discord_tool_offered(&conv_id));

    let port = super::Bridge::start_on(&engine.inner, 0).unwrap();

    rt.block_on(async {
        // Foreign Origin header is rejected with 403.
        let (status, _) = send_raw_http(
            port,
            &format!("GET /poll HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.test\r\n\r\n"),
        )
        .await;
        assert_eq!(status, 403);
        assert!(!engine.inner.discord.connected());

        // Start a simulated Sunbird plugin polling /poll, then answering via /reply.
        let plugin = tokio::spawn(async move {
            let (status, body) = send_raw_http(
                port,
                &format!("GET /poll HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
            )
            .await;
            assert_eq!(status, 200);
            let req: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(req["payload"]["action"], "send");
            assert_eq!(req["payload"]["channelId"], "999");
            assert_eq!(req["payload"]["content"], "Bonjour Phoenix");
            assert_eq!(req["payload"]["replyTo"], "888");

            let reply = json!({
                "id": req["id"],
                "ok": true,
                "text": "Sent 1 message(s) to channel_id=999 (id=1001)."
            })
            .to_string();
            let (rstatus, _) = send_raw_http(
                port,
                &format!(
                    "POST /reply HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{reply}",
                    reply.len()
                ),
            )
            .await;
            assert_eq!(rstatus, 200);
        });

        // Wait briefly for the plugin's /poll to register liveness.
        for _ in 0..40 {
            if engine.inner.discord.connected() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(engine.inner.discord.connected());
        assert!(engine.inner.discord_tool_offered(&conv_id));

        let out = engine
            .inner
            .discord_tool(&json!({
                "action": "send",
                "channel_id": "999",
                "content": "Bonjour Phoenix",
                "reply_to": "888"
            }))
            .await;
        assert!(out.text.contains("Sent 1 message(s)"));
        plugin.await.unwrap();
    });
    engine.shutdown();
}

#[test]
fn queries_vencord_bridge_and_maps_snake_case_parameters() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let bridge = super::Bridge::default();
    rt.block_on(async {
        let (port, server) = spawn_mock_vencord_bridge(
            "secret-123",
            json!({ "ok": true, "text": "Search results: 1 total\n* [2026-12-10 14:00 id=42] Alpa: test" }),
        )
        .await;
        std::fs::write(
            dir.path().join("bridge.json"),
            json!({ "url": format!("http://127.0.0.1:{port}"), "secret": "secret-123" }).to_string(),
        )
        .unwrap();

        let answer = super::run_with_bridge(
            &bridge,
            dir.path(),
            &json!({
                "action": "search_guild",
                "guild_id": "111",
                "channel_id": "222",
                "author_id": "333",
                "query": "test",
                "offset": 25
            }),
        )
        .await;
        assert!(answer.contains("Search results: 1 total"));
        let received = server.await.unwrap();
        assert_eq!(received["action"], "search_guild");
        assert_eq!(received["guildId"], "111");
        assert_eq!(received["channelId"], "222");
        assert_eq!(received["authorId"], "333");
        assert_eq!(received["query"], "test");
        assert_eq!(received["offset"], 25);
    });
}

#[test]
fn reads_local_notes_without_requiring_a_running_bridge() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let bridge = super::Bridge::default();
    let notes = dir.path().join("notes");
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::write(notes.join("meduse.md"), "# Meduse\n\n- Decision taken.\n").unwrap();

    rt.block_on(async {
        let list = super::run_with_bridge(&bridge, dir.path(), &json!({ "action": "notes" })).await;
        assert!(list.contains("slug=meduse"));

        let content = super::run_with_bridge(
            &bridge,
            dir.path(),
            &json!({ "action": "notes", "slug": "meduse" }),
        )
        .await;
        assert!(content.contains("Decision taken."));

        let missing_bridge =
            super::run_with_bridge(&bridge, dir.path(), &json!({ "action": "guilds" })).await;
        assert!(missing_bridge.starts_with("error:"));
    });
}

#[test]
fn rejects_non_loopback_bridge_urls() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let bridge = super::Bridge::default();
    std::fs::write(
        dir.path().join("bridge.json"),
        json!({ "url": "http://example.com:8080", "secret": "s" }).to_string(),
    )
    .unwrap();

    rt.block_on(async {
        let out = super::run_with_bridge(&bridge, dir.path(), &json!({ "action": "me" })).await;
        assert!(out.contains("127.0.0.1"));
    });
}

#[test]
fn tool_is_offered_only_when_bridge_is_live_and_older_conversations_keep_their_prefix() {
    use crate::conversations::DISCORD_TOOL;
    use crate::tools::kit::{Kit, Ours, Turn, specs};

    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(&rt, dir.path());
    let (new, old) = (engine.create().id, engine.create().id);
    engine
        .inner
        .convs
        .lock()
        .update(&old, |m| m.prompt = DISCORD_TOOL - 1);

    assert!(!engine.inner.discord_tool_offered(&new));
    assert!(!engine.inner.discord_tool_offered(&old));

    let root = engine
        .inner
        .paths
        .home()
        .unwrap()
        .join("Documents")
        .join("discord-notes");
    std::fs::create_dir_all(&root).unwrap();

    let closed_port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    std::fs::write(
        root.join("bridge.json"),
        json!({ "url": format!("http://127.0.0.1:{closed_port}"), "secret": "s" }).to_string(),
    )
    .unwrap();
    assert!(!engine.inner.discord_tool_offered(&new));

    let live = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let live_port = live.local_addr().unwrap().port();
    std::fs::write(
        root.join("bridge.json"),
        json!({ "url": format!("http://127.0.0.1:{live_port}"), "secret": "s" }).to_string(),
    )
    .unwrap();
    assert!(engine.inner.discord_tool_offered(&new));
    assert!(!engine.inner.discord_tool_offered(&old));
    drop(live);

    let served = |discord| {
        crate::mcp::listed(crate::tools::kit::Served {
            bench: true,
            show: true,
            discord,
            end: true,
            timed: true,
            images: None,
            scoped: true,
            agents: true,
            browser: true,
            fork: false,
            runs: false,
            done: false,
            rename: false,
        })
    };
    let turn = |discord| {
        specs(Kit::Turn(Turn {
            goal: true,
            ours: Some(Ours {
                end: true,
                agents: true,
                timed: true,
                ask: true,
                rooms: true,
                worklists: true,
                scoped: true,
                user_mcp: true,
                scripts: true,
                image: None,
                browser: true,
                show: true,
                discord,
                fork: false,
                runs: false,
                done: false,
                rename: false,
            }),
        }))
    };

    for (before, after) in [(served(false), served(true)), (turn(false), turn(true))] {
        let (last, rest) = after.split_last().unwrap();
        assert_eq!(last.name, super::TOOL);
        assert_eq!(rest, &before[..], "prior tools unchanged byte for byte");
        assert!(before.iter().all(|t| t.name != super::TOOL));
    }
    engine.shutdown();
}
