//! The client against fake servers: one on a pair of streams (as a program's pipes are), one
//! over HTTP on the loopback, answering JSON or an event stream.

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::{McpError, Session, Spec};

/// What the fake server answers a request: its result.
fn result(method: &str, params: &Value) -> Value {
    match method {
        "initialize" => json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "fake", "version": "1" },
        }),
        "tools/list" if params.get("cursor").is_none() => json!({
            "tools": [{
                "name": "read_page",
                "description": "Reads a page.",
                "inputSchema": { "type": "object", "properties": { "url": { "type": "string" } } },
                "annotations": { "readOnlyHint": true },
            }],
            "nextCursor": "2",
        }),
        "tools/list" => json!({ "tools": [{ "name": "write_file", "description": "Writes." }] }),
        "tools/call" => match params["name"].as_str() {
            Some("read_page") => json!({
                "content": [
                    { "type": "text", "text": format!("page of {}", params["arguments"]["url"]) },
                    { "type": "image", "data": "aGk=", "mimeType": "image/png" },
                ],
            }),
            _ => {
                json!({ "content": [{ "type": "text", "text": "no room left" }], "isError": true })
            }
        },
        _ => Value::Null,
    }
}

#[tokio::test]
async fn a_program_on_its_pipes_is_listed_and_called() {
    let (client_io, server_io) = tokio::io::duplex(1 << 16);
    let (client_read, client_write) = tokio::io::split(client_io);
    let (server_read, mut server_write) = tokio::io::split(server_io);
    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_read).lines();
        // What it was told: the client's answers to its own request among them.
        let mut heard = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            let msg: Value = serde_json::from_str(&line).expect("a JSON line");
            heard.push(msg.clone());
            let Some(id) = msg.get("id").cloned() else {
                continue;
            };
            let Some(method) = msg["method"].as_str() else {
                continue;
            };
            let mut out = String::new();
            if method == "tools/list" && msg["params"].get("cursor").is_none() {
                // A log line and a request of its own before its answer.
                out.push_str("starting up...\n");
                out.push_str(r#"{"jsonrpc":"2.0","id":"s1","method":"roots/list"}"#);
                out.push('\n');
            }
            let answer =
                json!({ "jsonrpc": "2.0", "id": id, "result": result(method, &msg["params"]) });
            out.push_str(&format!("{answer}\n"));
            server_write
                .write_all(out.as_bytes())
                .await
                .expect("written");
        }
        heard
    });
    let Ok(mut s) = Session::over(BufReader::new(client_read), client_write).await else {
        panic!("the handshake went through");
    };
    let tools = s.tools().await.expect("listed");
    assert_eq!(tools.len(), 2, "both pages");
    assert_eq!(tools[0].name, "read_page");
    assert!(tools[0].read_only);
    assert!(!tools[1].read_only);
    assert_eq!(tools[1].schema, json!({ "type": "object" }));
    let answer = s
        .call("read_page", json!({ "url": "a1pa.app" }))
        .await
        .expect("called");
    assert_eq!(answer.text, "page of \"a1pa.app\"");
    assert_eq!(
        answer.images,
        vec![("image/png".to_string(), b"hi".to_vec())]
    );
    assert!(!answer.failed);
    let failed = s.call("write_file", json!({})).await.expect("called");
    assert!(failed.failed);
    assert_eq!(failed.text, "no room left");
    drop(s);
    let heard = server.await.expect("the server ended");
    assert_eq!(heard[0]["method"], "initialize");
    assert_eq!(heard[1]["method"], "notifications/initialized");
    // Its own request was answered that the client offers none.
    let answered = heard.iter().find(|m| m["id"] == "s1").expect("answered");
    assert_eq!(answered["error"]["code"], -32601);
}

#[tokio::test]
async fn a_server_that_goes_away_says_so() {
    let (client_io, server_io) = tokio::io::duplex(1 << 10);
    let (client_read, client_write) = tokio::io::split(client_io);
    drop(server_io);
    let gone = Session::over(BufReader::new(client_read), client_write).await;
    assert!(matches!(gone, Err(McpError::Gone)));
}

/// One HTTP request read off `stream`: its headers (lower case) and its body.
async fn read_request(stream: &mut tokio::net::TcpStream) -> Option<(Vec<String>, Value)> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).await.ok()? == 0 {
            return None;
        }
        buf.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&buf).to_lowercase();
    let len: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await.ok()?;
    let lines = head.lines().map(str::to_string).collect();
    Some((lines, serde_json::from_slice(&body).ok()?))
}

#[tokio::test]
async fn an_address_is_spoken_to_over_http_with_its_session() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let port = listener.local_addr().expect("an address").port();
    let server = tokio::spawn(async move {
        // Each request's headers, as heard.
        let mut heard = Vec::new();
        while let Ok((mut stream, _)) = listener.accept().await {
            while let Some((head, msg)) = read_request(&mut stream).await {
                heard.push(head);
                let method = msg["method"].as_str().unwrap_or("").to_string();
                let reply = match msg.get("id") {
                    None => "HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\n\r\n".to_string(),
                    Some(id) => {
                        let body = json!({ "jsonrpc": "2.0", "id": id, "result": result(&method, &msg["params"]) });
                        if method == "tools/call" {
                            // The answer as an event stream, a notification before it.
                            let events = format!(
                                ": hello\r\n\r\ndata: {}\r\n\r\ndata: {body}\r\n\r\n",
                                json!({ "jsonrpc": "2.0", "method": "notifications/progress" })
                            );
                            format!(
                                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\n\r\n{events}",
                                events.len()
                            )
                        } else {
                            let body = body.to_string();
                            format!(
                                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nmcp-session-id: abc\r\ncontent-length: {}\r\n\r\n{body}",
                                body.len()
                            )
                        }
                    }
                };
                if stream.write_all(reply.as_bytes()).await.is_err() {
                    break;
                }
                if method == "tools/call" {
                    return heard;
                }
            }
        }
        heard
    });
    let spec = Spec::Http {
        url: format!("http://127.0.0.1:{port}/mcp"),
        headers: [("Authorization".to_string(), "Bearer t".to_string())].into(),
    };
    let mut s = Session::start(&spec).await.expect("greeted");
    let tools = s.tools().await.expect("listed");
    assert_eq!(tools.len(), 2);
    let answer = s
        .call("read_page", json!({ "url": "x" }))
        .await
        .expect("called");
    assert_eq!(answer.text, "page of \"x\"");
    let heard = server.await.expect("the server ended");
    // Its headers each time; the session and the version once greeted.
    assert!(heard[0].iter().any(|h| h == "authorization: bearer t"));
    assert!(!heard[0].iter().any(|h| h.starts_with("mcp-session-id")));
    let last = heard.last().expect("a call");
    assert!(last.iter().any(|h| h == "mcp-session-id: abc"));
    assert!(last.iter().any(|h| h == "mcp-protocol-version: 2025-06-18"));
}
