//! OpenCode through its server (`opencode serve`, local or on another machine, docs/CONNECTORS.md
//! §1.4): HTTP for what a1pa asks, server-sent events for what the server tells. The connector's
//! settings are an agent's: its "program" is the server's address, its password the variable
//! `OPENCODE_SERVER_PASSWORD` (the server's own name for it, sent as HTTP Basic, user `opencode`
//! or `OPENCODE_SERVER_USERNAME`). Its providers are signed in on the server, its tools are its
//! own; each conversation has a session of the server's (a new one per call with Smart-Compact
//! on, the conversation's own when off).

mod read;
mod run;

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, BoxFuture, CacheCaps, Caps, End, Event, ImageCaps, Mode, Provider, Stop};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

pub use read::read_opencode;

/// Whether an OpenCode server address points to the local machine (loopback host): only then do
/// conversation folders refer to this machine's filesystem.
pub fn is_local(address: &str) -> bool {
    let base = address.trim().trim_end_matches('/');
    let url = if base.starts_with("http://") || base.starts_with("https://") {
        reqwest::Url::parse(base)
    } else {
        // Allocated: scheme added only for bare host:port addresses so Url::parse can read the host.
        reqwest::Url::parse(&format!("http://{base}"))
    };
    let Ok(url) = url else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

use crate::acp::{AcpConfig, CONTEXT, JOBS, MODES, TTL_MS};

/// OpenCode's server, as the user set it up.
pub struct OpenCodeAgent {
    config: Arc<AcpConfig>,
}

impl OpenCodeAgent {
    pub fn new(config: AcpConfig) -> OpenCodeAgent {
        OpenCodeAgent {
            config: Arc::new(config),
        }
    }
}

impl Provider for OpenCodeAgent {
    fn caps(&self, _model: &str) -> Caps {
        Caps {
            vision: self.config.images,
            tools: true,
            reasoning: false,
            context: CONTEXT,
            cache: CacheCaps {
                explicit: false,
                marks: 0,
                lookback: 0,
                ttl_ms: TTL_MS,
            },
            concurrency: JOBS,
            images: ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn modes(&self, _model: &str) -> &'static [Mode] {
        &MODES
    }

    // Smart-Compact off: the conversation's own session of the server's, gone on with.
    fn sessions(&self) -> bool {
        true
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        mut inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        // Shared: the call outlives this borrow.
        let config = Arc::clone(&self.config);
        Box::pin(async move {
            let mut end = run::turn(&config, &ask, &events, &mut inbox, &stop).await;
            if stop.is_cancelled() && end.stop != Some(Stop::Lost) {
                let left = std::mem::take(&mut end.left);
                end = End::failed(Stop::Lost, "Stopped.");
                end.left = left;
            }
            end
        })
    }
}

/// The server, as a1pa reaches it.
pub(crate) struct Server {
    http: reqwest::Client,
    /// Its address, without a trailing `/`.
    base: String,
    /// HTTP Basic, when the server has a password.
    auth: Option<(String, String)>,
}

impl Server {
    pub(crate) fn of(config: &AcpConfig) -> Result<Server, String> {
        let base = config.command.trim().trim_end_matches('/');
        // An address typed without its scheme (`127.0.0.1:4096`) is the server's plain one.
        let base = match base.starts_with("http://") || base.starts_with("https://") {
            true => base.to_string(),
            false => format!("http://{base}"),
        };
        let var = |name: &str| {
            config
                .env
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        };
        // Owned: the requests keep them.
        let auth = var("OPENCODE_SERVER_PASSWORD").map(|p| {
            let user = var("OPENCODE_SERVER_USERNAME").unwrap_or("opencode");
            (user.to_string(), p.to_string())
        });
        let http = reqwest::Client::builder()
            .user_agent(concat!("a1pa/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Server { http, base, auth })
    }

    /// Whether this server runs on the local machine (loopback).
    pub(crate) fn is_local(&self) -> bool {
        is_local(&self.base)
    }

    /// A request to `path`, in folder `dir` when there is one (the server's instance for it).
    pub(crate) fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        dir: Option<&str>,
    ) -> reqwest::RequestBuilder {
        // Owned: the request keeps its address.
        let mut r = self.http.request(method, format!("{}{path}", self.base));
        if let Some(dir) = dir {
            r = r.query(&[("directory", dir)]);
        }
        if let Some((user, password)) = &self.auth {
            r = r.basic_auth(user, Some(password));
        }
        r
    }

    /// The JSON answer to a request, or why there is none: the status and the server's words
    /// (an address that serves a page, not the server, says so).
    pub(crate) async fn json(
        &self,
        r: reqwest::RequestBuilder,
    ) -> Result<serde_json::Value, (u16, String)> {
        // Bounded: a server that takes the request and never answers ends the wait.
        let resp = r
            .timeout(Duration::from_secs(60))
            .send()
            .await
            .map_err(|e| (0, crate::fetch::said(e)))?;
        let status = resp.status().as_u16();
        let html = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|t| t.contains("text/html"));
        // Owned: the words of a failed read, kept by the caller.
        let body = resp.bytes().await.map_err(|e| (0, e.to_string()))?;
        if !(200..300).contains(&status) {
            return Err((status, String::from_utf8_lossy(&body).into_owned()));
        }
        if html {
            return Err((
                status,
                "the address answers with a web page, not OpenCode's server".into(),
            ));
        }
        if body.is_empty() {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_slice(&body).map_err(|e| (status, e.to_string()))
    }
}

/// The protocol's word for what a tool of OpenCode's does (`kind`, which each interface's
/// summary of a turn reads, and which the mode answers by): its built-in tools and permissions
/// by their names, any other as an other.
pub(crate) fn kind_of(tool: &str) -> &'static str {
    match tool {
        "read" => "read",
        "glob" | "grep" | "list" | "lsp" => "search",
        // The network: Supervised asks before it.
        "webfetch" | "websearch" | "codesearch" => "fetch",
        "edit" | "write" | "patch" | "apply_patch" | "multiedit" => "edit",
        "bash" => "execute",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::is_local;

    #[test]
    fn loopback_addresses_are_local_and_remote_hosts_are_not() {
        for addr in [
            "127.0.0.1:4096",
            "http://127.0.0.1:4096",
            "http://127.0.0.1:4096/",
            "http://127.0.0.2:4096",
            "http://localhost:4096",
            "https://LOCALHOST:4096",
            "localhost:4096",
            "http://[::1]:4096",
            "[::1]:4096",
        ] {
            assert!(is_local(addr), "expected local: {addr}");
        }
        for addr in [
            "http://192.168.1.5:4096",
            "10.0.0.2:4096",
            "https://opencode.example.com",
            "opencode.internal:4096",
            "",
        ] {
            assert!(!is_local(addr), "expected remote: {addr}");
        }
    }
}
