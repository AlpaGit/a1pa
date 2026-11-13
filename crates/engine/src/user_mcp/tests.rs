//! The user's servers found where they were set up, and the two tools against a fake server on
//! the loopback.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use alpaa_connectors::mcp_client::Spec;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{
    CALL, Here, LIST, Origin, Places, Server, ServerView, Source, State, found, listed, run,
};

#[test]
fn servers_are_found_where_the_user_set_them_up_the_first_one_winning() {
    let home = PathBuf::from("/home/u");
    let codex = PathBuf::from("/home/u/.codex");
    let project = PathBuf::from("/work/app");
    let claude = r#"{"numStartups": 3,
        "mcpServers": {"docs": {"command": "other"}, "github": {"command": "gh-mcp"}},
        "projects": {"/work/app/": {"mcpServers": {"db": {"url": "http://127.0.0.1:9/mcp"}}}}}"#;
    let files: BTreeMap<PathBuf, &str> = [
        (
            project.join(".mcp.json"),
            r#"{"mcpServers": {
                "docs": {"command": "npx", "args": ["-y", "docs-mcp", "${A1PA_NO_SUCH_VAR:-fallback}"]},
                "web": {"type": "http", "url": "https://mcp.example/web", "headers": {"X-Key": "k"}},
                "old": {"type": "sse", "url": "https://mcp.example/sse"}
            }}"#,
        ),
        (home.join(".claude.json"), claude),
        (
            codex.join("config.toml"),
            "model = \"x\"\n[mcp_servers.sentry]\nurl = \"https://mcp.sentry.dev/mcp\"\n[mcp_servers.off_one]\ncommand = \"x\"\nenabled = false\n",
        ),
    ]
    .into();
    let read = |p: &Path| files.get(p).map(|t| t.to_string());
    let own: toml::Table = "[mine]\ncommand = \"my-mcp\"\n[github]\noff = true\n"
        .parse()
        .expect("toml");
    let places = Places {
        home: Some(home),
        codex: Some(codex),
    };
    let servers = found(&own, std::slice::from_ref(&project), &places, &read);
    let names: Vec<&str> = servers.iter().map(|s| s.name.as_str()).collect();
    let expected = [
        "mine", "docs", "web", "old", "db", "github", "off_one", "sentry",
    ];
    assert_eq!(names, expected);
    let docs = &servers[1];
    assert_eq!(docs.source, Source::Project(project.clone()));
    assert_eq!(
        docs.spec,
        Some(Spec::Stdio {
            command: "npx".into(),
            args: vec!["-y".into(), "docs-mcp".into(), "fallback".into()],
            env: BTreeMap::new(),
            cwd: Some(project.clone()),
        })
    );
    assert!(
        matches!(&servers[2].spec, Some(Spec::Http { headers, .. }) if headers["X-Key"] == "k")
    );
    // An old SSE server: listed, no way to reach it.
    assert_eq!(servers[3].spec, None);
    // The folder's own in Claude Code's file (an address without a type is HTTP).
    assert!(matches!(&servers[4].spec, Some(Spec::Http { .. })));
    assert_eq!(servers[4].source, Source::ClaudeCode);
    // The user's own in Claude Code's file run in the conversation's folder.
    assert!(matches!(&servers[5].spec, Some(Spec::Stdio { cwd: Some(c), .. }) if *c == project));
    // Turned off in a1pa's settings, or Codex's.
    assert!(servers[5].off && servers[5].source == Source::ClaudeCode);
    assert!(servers[6].off);
    assert!(!servers[7].off);

    // As the settings list them, none started: where, how (as written: a `${VAR}` stays its
    // name), and the state.
    let views: Vec<ServerView> = servers.iter().cloned().map(ServerView::of).collect();
    assert_eq!(views[1].origin, Origin::Project("app".into()));
    assert_eq!(
        views[1].how,
        "npx -y docs-mcp ${A1PA_NO_SUCH_VAR:-fallback}"
    );
    assert_eq!(
        (views[3].state, views[5].state),
        (State::Unread, State::Off)
    );
    assert_eq!(
        views[7],
        ServerView {
            name: "sentry".into(),
            origin: Origin::Codex,
            how: "https://mcp.sentry.dev/mcp".into(),
            state: State::Waiting,
        }
    );
    // What a secret rides on is never shown: an address's user, password and query, the value
    // of an argument that names a secret.
    let shown = super::config::shown;
    assert_eq!(
        shown(None, &[], Some("https://u:t0k@mcp.example/x?token=t")),
        "https://mcp.example/x"
    );
    let args = [
        "pg-mcp",
        "postgresql://me:pw@db/app",
        "--api-key",
        "k1",
        "--token=k2",
        "API_KEY=k3",
    ];
    assert_eq!(
        shown(Some("npx"), &args, None),
        "npx pg-mcp postgresql://db/app --api-key \u{2026} --token=\u{2026} API_KEY=\u{2026}"
    );
    // a1pa's settings turn one off, or on again over Codex's own off; an entry left with nothing
    // goes.
    let mut own = own;
    listed::put_off(&mut own, "off_one", Some(false));
    listed::put_off(&mut own, "mine", Some(true));
    listed::put_off(&mut own, "github", None);
    let servers = found(&own, std::slice::from_ref(&project), &places, &read);
    assert!(!servers[6].off && servers[0].off && !servers[5].off);
    assert_eq!(own["mine"]["command"].as_str(), Some("my-mcp"));
    assert!(!own.contains_key("github"));
}

/// A server on the loopback that lists a tool that reads and one that writes, answers calls with
/// a text and an image, refuses one asked to fail; it says what it was asked, in order.
async fn fake() -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let url = format!(
        "http://127.0.0.1:{}/mcp",
        listener.local_addr().expect("an address").port()
    );
    let server = tokio::spawn(async move {
        let mut asked = Vec::new();
        while let Ok((mut stream, _)) = listener.accept().await {
            loop {
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    match stream.read(&mut byte).await {
                        Ok(1) => head.push(byte[0]),
                        _ => break,
                    }
                }
                if !head.ends_with(b"\r\n\r\n") {
                    break;
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let len: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; len];
                if stream.read_exact(&mut body).await.is_err() {
                    break;
                }
                let msg: Value = serde_json::from_slice(&body).expect("JSON");
                let reply = match msg.get("id") {
                    None => "HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\n\r\n".to_string(),
                    Some(id) => {
                        let params = &msg["params"];
                        let answer = match msg["method"].as_str() {
                            Some("initialize") => {
                                asked.push("initialize".to_string());
                                json!({ "result": { "protocolVersion": "2025-06-18", "capabilities": {} } })
                            }
                            Some("tools/list") => json!({ "result": { "tools": [
                                { "name": "search", "description": "Searches the docs.\nMore words.", "inputSchema": { "type": "object" }, "annotations": { "readOnlyHint": true } },
                                { "name": "publish", "description": "Publishes a page." },
                            ]}}),
                            _ => {
                                let tool = params["name"].as_str().unwrap_or("");
                                asked.push(format!("{tool} {}", params["arguments"]));
                                match params["arguments"]["fail"].as_bool() {
                                    Some(true) => {
                                        json!({ "error": { "code": -32602, "message": "bad input" } })
                                    }
                                    _ => json!({ "result": { "content": [
                                        { "type": "text", "text": format!("{tool} done") },
                                        { "type": "image", "data": "aGk=", "mimeType": "image/png" },
                                    ]}}),
                                }
                            }
                        };
                        let mut body = answer;
                        body["jsonrpc"] = json!("2.0");
                        body["id"] = id.clone();
                        let body = body.to_string();
                        format!(
                            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                            body.len()
                        )
                    }
                };
                if stream.write_all(reply.as_bytes()).await.is_err() || asked.len() >= 4 {
                    break;
                }
            }
            if asked.len() >= 4 {
                return asked;
            }
        }
        asked
    });
    (url, server)
}

fn here(url: &str, read_only: bool) -> Here {
    Here {
        servers: vec![
            Server {
                name: "docs".into(),
                source: Source::A1pa,
                spec: Some(Spec::Http {
                    url: url.to_string(),
                    headers: BTreeMap::new(),
                }),
                off: false,
                how: String::new(),
            },
            Server {
                name: "quiet".into(),
                source: Source::Codex,
                spec: None,
                off: true,
                how: String::new(),
            },
        ],
        read_only,
        // The Plan chats here read no images: the two show apart.
        seen: !read_only,
    }
}

#[tokio::test]
async fn the_tools_list_the_servers_then_call_one() {
    let (url, server) = fake().await;
    // A listing starts nothing; asked by name, a server starts and lists its tools.
    let all = run(here(&url, false), LIST, &json!({})).await.text;
    assert_eq!(
        all,
        "docs (a1pa's settings): not started yet; mcp_tools with its name starts it"
    );
    let one = run(here(&url, false), LIST, &json!({ "server": "docs" }))
        .await
        .text;
    let search = "## search (only reads)\nSearches the docs.\nMore words.\nInput schema: {\"type\":\"object\"}";
    assert!(one.contains(search));
    let all = run(here(&url, false), LIST, &json!({})).await.text;
    assert_eq!(
        all,
        "docs (a1pa's settings): 2 tools\n- search: Searches the docs.\n- publish: Publishes a page."
    );
    // Plan mode: what may change something is not called; what only reads is.
    let call = |tool: &str, input: Value| json!({ "server": "docs", "tool": tool, "input": input });
    let planned = run(here(&url, true), CALL, &call("publish", json!({}))).await;
    assert!(planned.text.starts_with("error: this chat is in Plan mode"));
    // A model that reads no images is told how many were left out.
    let searched = run(
        here(&url, true),
        CALL,
        &call("search", json!({ "q": "zoom" })),
    )
    .await;
    assert_eq!(
        searched.text,
        "search done\n[images left out, this model reads none: 1]"
    );
    assert!(searched.imgs.is_empty());
    // A request the server refuses is said, the server kept running; what the model put beside
    // the input goes with it.
    let refused = json!({ "server": "docs", "tool": "search", "fail": true });
    let refused = run(here(&url, false), CALL, &refused).await.text;
    assert_eq!(
        refused,
        "error: docs answered no result: it answered an error: bad input"
    );
    let published = run(here(&url, false), CALL, &call("publish", json!({}))).await;
    assert_eq!(published.text, "publish done");
    assert_eq!(published.imgs.len(), 1);
    // A server turned off is no server.
    let off = run(here(&url, false), LIST, &json!({ "server": "quiet" })).await;
    assert_eq!(off.text, "error: no MCP server quiet: the user's are docs.");
    let spec = Spec::Http {
        url,
        headers: BTreeMap::new(),
    };
    // Listed running with its tools wherever it runs (here, in another folder too); turned off,
    // it stops.
    assert_eq!(super::running_anywhere(&spec), Some(2));
    super::stop(&spec);
    assert_eq!(super::running_anywhere(&spec), None);
    // It ends at its fourth request: one missing fails here, in time, rather than waits.
    let asked = tokio::time::timeout(std::time::Duration::from_secs(20), server)
        .await
        .expect("asked four times in time")
        .expect("the server ended");
    let expected = [
        "initialize",
        "search {\"q\":\"zoom\"}",
        "search {\"fail\":true}",
        "publish {}",
    ];
    assert_eq!(asked, expected, "started once, a refusal kept it");
}

/// A server Codex has off, turned on in a1pa's settings over Codex's own off, then off again,
/// then on again: the list says each, read in a pretended machine's home (never the user's).
#[test]
fn a_server_codex_has_off_turns_on_and_off_in_a1pas_settings() {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let (engine, _events) = crate::Engine::start_on(
        rt.handle().clone(),
        crate::Options {
            paths: crate::config::Paths::in_dir(dir.path()),
            factory: std::sync::Arc::new(|_, _| None),
            pricer: std::sync::Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    engine.pretend(crate::demo::machine::Machine::parse(""));
    let codex = engine.inner.mcp_places().codex.unwrap();
    std::fs::create_dir_all(&codex).unwrap();
    let settings = "[mcp_servers.figma]\ncommand = \"figma-mcp\"\nenabled = false\n";
    std::fs::write(codex.join("config.toml"), settings).unwrap();
    let state = |e: &crate::Engine| {
        let list = e.mcp_servers(None).servers;
        list.into_iter()
            .find(|v| v.name == "figma")
            .map(|v| v.state)
    };
    let own = |e: &crate::Engine| e.config().mcp.get("figma").cloned();
    assert_eq!(state(&engine), Some(State::Off));
    engine.set_mcp_off(None, "figma", false);
    assert_eq!(state(&engine), Some(State::Waiting));
    assert_eq!(own(&engine).unwrap()["off"].as_bool(), Some(false));
    engine.set_mcp_off(None, "figma", true);
    assert_eq!(state(&engine), Some(State::Off));
    assert_eq!(own(&engine).unwrap()["off"].as_bool(), Some(true));
    engine.set_mcp_off(None, "figma", false);
    assert_eq!(state(&engine), Some(State::Waiting));
    engine.shutdown();
}

#[test]
fn every_word_has_the_same_holes_in_both_languages() {
    let holes = |s: &'static str| -> Vec<&'static str> {
        s.split('{')
            .skip(1)
            .filter_map(|r| r.split('}').next())
            .collect()
    };
    for (name, fr, en) in super::said::ALL {
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}
