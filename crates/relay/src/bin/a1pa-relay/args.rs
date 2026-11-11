//! Flags and `A1PA_RELAY_*` variables (a flag wins over its variable).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use alpaa_relay::e2e::MAX_RECORD;
use alpaa_relay::server::{Cidr, Config};
use tracing::Level;

pub const HELP: &str = "\
a1pa-relay: the a1pa phone relay. It pairs a PC and its phones by an opaque session id and
forwards end-to-end encrypted frames it cannot read. It stores nothing. Plain HTTP and
WebSocket: put TLS in front (Cloudflare, Caddy...).

Usage: a1pa-relay [options]

  --listen ADDR           address and port (A1PA_RELAY_LISTEN, default 127.0.0.1:8787)
  --behind-cloudflare     take the client address from CF-Connecting-IP
                          (A1PA_RELAY_BEHIND_CLOUDFLARE=1)
  --client-ip-header NAME take the client address from this header, set by a trusted proxy
                          (A1PA_RELAY_CLIENT_IP_HEADER, e.g. X-Real-IP)
  --trusted-proxies LIST  where that proxy connects from, comma-separated ranges
                          (A1PA_RELAY_TRUSTED_PROXIES, default loopback and private networks)
  --max-frame BYTES       largest WebSocket message (A1PA_RELAY_MAX_FRAME, default 67584)
  --max-conns N           connections at once (A1PA_RELAY_MAX_CONNS, default 2048)
  --max-conns-per-ip N    connections at once per address (A1PA_RELAY_MAX_CONNS_PER_IP, 64)
  --conn-rate N           new connections per minute per address (A1PA_RELAY_CONN_RATE, 120)
  --max-phones N          phones per PC at once (A1PA_RELAY_MAX_PHONES, default 16)
  --ping SECONDS          ping interval (A1PA_RELAY_PING, default 30)
  --idle SECONDS          close a silent socket after (A1PA_RELAY_IDLE, default 75)
  --wait SECONDS          how long a phone may wait for its PC (A1PA_RELAY_WAIT, default 300)
  --app-dir DIR           serve the phone's web app bundles of this folder at /app/<id>/
                          (A1PA_RELAY_APP_DIR; read-only, static code, no user data)
  --log LEVEL             error, warn, info or debug (A1PA_RELAY_LOG, default info)
  --help, --version

Memory at worst is about max-conns x (3 x max-frame + 8 KiB): 420 MiB with the defaults.

Endpoints: GET /health, GET /app/<id>/<file>; WebSocket /v1/pc/<session>,
/v1/pc/<session>/<conn>,
/v1/phone/<session>.";

pub enum Parsed {
    Run(Box<Config>, Level),
    Help,
    Version,
}

/// (flag, variable, takes a value)
const OPTIONS: &[(&str, &str, bool)] = &[
    ("listen", "A1PA_RELAY_LISTEN", true),
    ("behind-cloudflare", "A1PA_RELAY_BEHIND_CLOUDFLARE", false),
    ("client-ip-header", "A1PA_RELAY_CLIENT_IP_HEADER", true),
    ("trusted-proxies", "A1PA_RELAY_TRUSTED_PROXIES", true),
    ("max-frame", "A1PA_RELAY_MAX_FRAME", true),
    ("max-conns", "A1PA_RELAY_MAX_CONNS", true),
    ("max-conns-per-ip", "A1PA_RELAY_MAX_CONNS_PER_IP", true),
    ("conn-rate", "A1PA_RELAY_CONN_RATE", true),
    ("max-phones", "A1PA_RELAY_MAX_PHONES", true),
    ("ping", "A1PA_RELAY_PING", true),
    ("idle", "A1PA_RELAY_IDLE", true),
    ("wait", "A1PA_RELAY_WAIT", true),
    ("app-dir", "A1PA_RELAY_APP_DIR", true),
    ("log", "A1PA_RELAY_LOG", true),
];

pub fn parse(
    args: impl IntoIterator<Item = String>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Parsed, String> {
    let mut values: HashMap<&str, String> = HashMap::new();
    for (flag, var, _) in OPTIONS {
        if let Some(v) = env(var).filter(|v| !v.trim().is_empty()) {
            values.insert(flag, v);
        }
    }
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Parsed::Help),
            "-V" | "--version" => return Ok(Parsed::Version),
            _ => {}
        }
        let Some(body) = arg.strip_prefix("--") else {
            return Err(format!("unexpected argument `{arg}`"));
        };
        let (name, inline) = match body.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (body, None),
        };
        let Some((flag, _, takes)) = OPTIONS.iter().find(|(f, _, _)| *f == name) else {
            return Err(format!("unknown option `--{name}`"));
        };
        let value = match (takes, inline) {
            (true, Some(v)) => v,
            (true, None) => args
                .next()
                .ok_or_else(|| format!("`--{name}` needs a value"))?,
            (false, Some(v)) => v,
            (false, None) => "1".to_string(),
        };
        values.insert(flag, value);
    }
    build(&values)
}

fn build(values: &HashMap<&str, String>) -> Result<Parsed, String> {
    let mut c = Config::default();
    if let Some(v) = values.get("listen") {
        c.listen = v
            .parse::<SocketAddr>()
            .map_err(|_| format!("`{v}` is not an address and port, like 0.0.0.0:8787"))?;
    }
    if values.get("behind-cloudflare").is_some_and(|v| yes(v)) {
        c.client_ip_header = Some("CF-Connecting-IP".to_string());
    }
    if let Some(v) = values.get("client-ip-header") {
        c.client_ip_header = Some(v.trim().to_string());
    }
    if let Some(v) = values.get("trusted-proxies") {
        c.trusted_proxies = v
            .split(',')
            .filter(|r| !r.trim().is_empty())
            .map(|r| Cidr::parse(r).ok_or_else(|| format!("`{r}` is not an address range")))
            .collect::<Result<_, _>>()?;
    }
    let number = |name: &str| -> Result<Option<u64>, String> {
        values
            .get(name)
            .map(|v| {
                v.trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("`--{name}` wants a positive whole number, not `{v}`"))
            })
            .transpose()
    };
    let size = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
    if let Some(n) = number("max-frame")? {
        c.max_frame = size(n).max(MAX_RECORD);
    }
    if let Some(n) = number("max-conns")? {
        c.max_conns = size(n);
    }
    if let Some(n) = number("max-conns-per-ip")? {
        c.max_conns_per_ip = size(n);
    }
    if let Some(n) = number("conn-rate")? {
        c.conn_rate_per_ip = u32::try_from(n).unwrap_or(u32::MAX);
    }
    if let Some(n) = number("max-phones")? {
        c.max_phones_per_session = size(n);
    }
    if let Some(n) = number("ping")? {
        c.ping_interval = Duration::from_secs(n);
    }
    if let Some(n) = number("idle")? {
        c.idle_timeout = Duration::from_secs(n);
    }
    if let Some(n) = number("wait")? {
        c.wait_timeout = Duration::from_secs(n);
    }
    if let Some(v) = values
        .get("app-dir")
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
    {
        c.app_dir = Some(std::path::PathBuf::from(v));
    }
    if c.idle_timeout <= c.ping_interval {
        return Err("`--idle` must be longer than `--ping`".to_string());
    }
    let level = match values.get("log").map(|v| v.trim().to_ascii_lowercase()) {
        None => Level::INFO,
        Some(v) => match v.as_str() {
            "error" => Level::ERROR,
            "warn" => Level::WARN,
            "info" => Level::INFO,
            "debug" => Level::DEBUG,
            _ => return Err(format!("unknown log level `{v}`")),
        },
    };
    Ok(Parsed::Run(Box::new(c), level))
}

fn yes(v: &str) -> bool {
    matches!(
        v.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str], env: &[(&str, &str)]) -> Result<(Config, Level), String> {
        let env: HashMap<String, String> = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        match parse(args.iter().map(|s| s.to_string()), |k| env.get(k).cloned())? {
            Parsed::Run(c, l) => Ok((*c, l)),
            _ => Err("not a run".into()),
        }
    }

    #[test]
    fn defaults_listen_on_loopback_8787() {
        let (c, level) = run(&[], &[]).unwrap();
        assert_eq!(c.listen.to_string(), "127.0.0.1:8787");
        assert_eq!(c.client_ip_header, None);
        assert_eq!(level, Level::INFO);
    }

    #[test]
    fn the_vm_settings_parse() {
        let env = [
            ("A1PA_RELAY_LISTEN", "0.0.0.0:8787"),
            ("A1PA_RELAY_BEHIND_CLOUDFLARE", "1"),
            ("A1PA_RELAY_APP_DIR", "/usr/local/share/a1pa-relay/app"),
        ];
        let (c, _) = run(&[], &env).unwrap();
        assert_eq!(c.listen.to_string(), "0.0.0.0:8787");
        assert_eq!(c.client_ip_header.as_deref(), Some("CF-Connecting-IP"));
        assert_eq!(
            c.app_dir.as_deref(),
            Some(std::path::Path::new("/usr/local/share/a1pa-relay/app"))
        );
        assert_eq!(run(&[], &[]).unwrap().0.app_dir, None);
    }

    #[test]
    fn flags_win_over_variables() {
        let env = [("A1PA_RELAY_LISTEN", "0.0.0.0:1")];
        let (c, level) = run(
            &["--listen", "127.0.0.1:9000", "--idle=120", "--log", "debug"],
            &env,
        )
        .unwrap();
        assert_eq!(c.listen.to_string(), "127.0.0.1:9000");
        assert_eq!(c.idle_timeout, Duration::from_secs(120));
        assert_eq!(level, Level::DEBUG);
    }

    #[test]
    fn mistakes_are_named() {
        assert!(run(&["--nope"], &[]).unwrap_err().contains("--nope"));
        assert!(
            run(&["--listen"], &[])
                .unwrap_err()
                .contains("needs a value")
        );
        assert!(run(&["--listen", "x"], &[]).is_err());
        assert!(run(&["--ping", "80", "--idle", "60"], &[]).is_err());
        assert!(run(&["--max-conns", "0"], &[]).is_err());
        assert!(matches!(
            parse(["--help".to_string()], |_| None),
            Ok(Parsed::Help)
        ));
    }
}
