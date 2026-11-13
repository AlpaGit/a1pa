//! A phone let in becomes a client of the host, as a terminal is: the bridge knocks at the
//! host's loopback channel for it, bearing the folder's token (which never leaves the PC), then
//! carries the lines both ways unchanged. So the phone gets what every client gets (the list,
//! the connectors, what streams, the answers to its own calls) and nothing more: no API key
//! (`host::commands::unkeyed`).
//!
//! The phone first says which build it runs: another build is told so, with the id of the PC's
//! web app (its page follows: it reloads the PC's, or opens that bundle on the relay's host), and
//! let go. A page the relay's host served gets the PC's web app itself first (`App`): its worker
//! checks it against the id and keeps it, so a new version needs no redeploy of the relay. Then the bridge says two lines of its own: the routes (`Phone`), and
//! `"Beat"`. A browser can't ping a WebSocket, so the phone asks `"Beat"` and the bridge
//! answers; the bridge also says it unasked after `QUIET` without a line, so the phone sees a
//! dead link (docs/MOBILE.md §8.8).

use std::net::SocketAddr;
use std::time::Duration;

use alpaa_relay::client::Channel;
use alpaa_relay::e2e::CloseReason;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::Notify;
use tokio::time::{Instant, sleep_until, timeout};

use crate::drafts::Writer;
use crate::host::wire::{self, Answer, Knock, LINE_MAX};
use crate::host::{BUILD, Who};

use super::web;

/// After this long without a line to the phone, the bridge says `"Beat"`.
const QUIET: Duration = Duration::from_secs(20);
/// Time the phone has to say its build once the channel is open.
const HELLO_WAIT: Duration = Duration::from_secs(15);
const HELLO_MAX: u64 = 4 * 1024;
const BEAT: &[u8] = b"\"Beat\"";
/// Told to a phone waiting for the user's answer on the PC, at once and then every
/// `ASKING_EVERY`: the line it shows, and a proof of life (what it says waits unread meanwhile).
const ASKING: &[u8] = b"\"Asking\"\n";
const ASKING_EVERY: Duration = Duration::from_secs(2);
/// The longest name of a phone kept, in characters.
const NAME_MAX: usize = 40;

/// The phone's first line.
#[derive(Deserialize)]
struct PhoneHello {
    a1pa: u32,
    build: String,
    /// The bundle the page runs, when the relay's host served it (none from the PC itself).
    #[serde(default)]
    bundle: Option<String>,
    /// What the phone calls itself ("iPhone", "Pixel 8"), for the card on the PC.
    #[serde(default)]
    name: Option<String>,
}

/// A phone that spent the code waits here for the user's answer on the PC (`phone::answer`).
pub(crate) struct Gate {
    pub inner: std::sync::Weak<crate::Inner>,
    pub phone: alpaa_relay::e2e::PublicKey,
    /// The answer once given (true: let in); the sender dropped unanswered: a newer link of the
    /// same phone took the wait.
    pub heard: tokio::sync::watch::Receiver<Option<bool>>,
}

/// What the bridge tells the phone at each connection, beyond what every client gets: where to
/// find this PC next time, and each connector's models for the picker (a client in a1pa's own
/// binary reads them from the build; the phone's page has no such table).
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Routes {
    /// `host:port` of the local network route (the page's own, and the PC's other addresses).
    pub lan: Vec<String>,
    /// The relay, while it is on.
    pub relay: Option<RelayRoute>,
    /// By connector id, its models, best first.
    pub models: std::collections::BTreeMap<String, Vec<ModelLine>>,
    /// This build's web app (`web::Bundle::id`): a page the relay's host served takes it.
    pub bundle: String,
    /// The user's signature color, `[dark, light]` (`web::signature_colors`): the files are the
    /// same for everyone, the color comes here.
    pub sig: [String; 2],
}

/// A model as the phone's picker lists it: its name, what its provider says of it
/// (`Offering::about`), the other ids that name it there (an alias a conversation's pick may
/// hold, as `opus`), the speeds it runs at beyond its normal one, its effort levels and the one
/// it runs at when none is chosen (`Offering::default_effort`), and the one from which it searches
/// a conversation's memory on its own (`Offering::recalls_from`); none written when it has none.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ModelLine {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aka: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub speeds: Vec<SpeedLine>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<EffortLine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recall: Option<String>,
}

/// An effort level of a model, named in the PC's language (`effort::word`).
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct EffortLine {
    pub id: String,
    pub label: String,
}

/// A speed of a model, named in the PC's language, with what it costs in one line.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SpeedLine {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct RelayRoute {
    pub r: String,
    pub s: String,
}

/// The bridge's own lines to the phone.
#[derive(Serialize)]
enum Said<'a> {
    Phone(&'a Routes),
    /// To a phone of another build: the PC's, and its web app's bundle for the page to open.
    OtherBuild {
        build: &'a str,
        bundle: &'a str,
    },
    /// To a page the relay's host served, on another build: the PC's web app, each file in
    /// base64 by name, with its manifest and id (`web::Bundle`).
    App {
        id: &'a str,
        manifest: &'a str,
        files: std::collections::BTreeMap<&'a str, String>,
    },
}

/// The host's loopback channel, while this process serves.
// Clone: each phone's bridge keeps its own copy (a port and a 32-character token).
#[derive(Clone)]
pub(crate) struct Door {
    pub addr: SocketAddr,
    pub token: String,
}

/// The phone's number for its drafts (`drafts::Writer`), the same at each connection: from its
/// key, with bit 62 set (never `LOCAL`, never a number the host gives, which sets bit 63).
pub(crate) fn front_of(key: &alpaa_relay::e2e::PublicKey) -> Writer {
    let mut first = [0u8; 8];
    first.copy_from_slice(&key.as_bytes()[..8]);
    (u64::from_le_bytes(first) | 1 << 62) & !(1 << 63)
}

/// Carries one phone until either side goes. Dropping the channel at the end closes it after
/// what was written; the host sees its client leave.
pub(crate) async fn run(channel: Channel, door: Door, routes: Routes, gate: Option<Gate>) {
    let front = front_of(&channel.peer());
    // A phone at the gate may be refused: told inside the channel, before it is let go (a
    // closer shares the channel's queue, a pointer and a sender).
    let gate = gate.map(|g| (g, channel.closer()));
    let (from_phone, mut to_phone) = tokio::io::split(channel.into_io());
    let mut from_phone = BufReader::new(from_phone);
    let Some(hello) = read_hello(&mut from_phone).await else {
        return;
    };
    if hello.a1pa != 1 || hello.build != BUILD {
        if hello.bundle.is_some() {
            // Before the news: the page has the PC's app in hand when it hears it must move,
            // whether the relay has that version or not. Encoded once per such connection (a few
            // hundred KiB).
            let app = web::bundle();
            let files = app
                .files()
                .map(|(name, bytes)| (name, alpaa_relay::app::base64(bytes)))
                .collect();
            let said = Said::App {
                id: &app.id,
                manifest: &app.manifest,
                files,
            };
            if let Some(line) = wire::line(&said)
                && to_phone.write_all(&line).await.is_err()
            {
                return;
            }
        }
        let other = Said::OtherBuild {
            build: BUILD,
            bundle: &routes.bundle,
        };
        if let Some(line) = wire::line(&other) {
            let _ = to_phone.write_all(&line).await;
        }
        return;
    }
    if let Some((gate, closer)) = gate {
        if let Some(inner) = gate.inner.upgrade() {
            // A short line of the phone's own, kept for the card: its first characters, no
            // control character.
            let name: String = hello
                .name
                .as_deref()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_control())
                .take(NAME_MAX)
                .collect();
            // Owned by the card's state; a few characters once per pairing.
            super::named(&inner, &gate.phone, name.trim().to_string());
        }
        match answered(&mut to_phone, gate.heard).await {
            Some(true) => {}
            // Queued after the lines already written, before the channel's halves are dropped:
            // dropped first, they would end it as a normal close.
            Some(false) => {
                closer.close(CloseReason::Refused).await;
                return;
            }
            None => return,
        }
    }
    let Some((from_host, to_host, welcome)) = knock(&door, front).await else {
        return;
    };
    let Some(said) = wire::line(&Said::Phone(&routes)) else {
        return;
    };
    if to_phone.write_all(&said).await.is_err() || to_phone.write_all(&welcome).await.is_err() {
        return;
    }
    let beat = Notify::new();
    tokio::select! {
        _ = host_to_phone(from_host, to_phone, &beat) => {}
        _ = phone_to_host(from_phone, to_host, &beat) => {}
    }
}

/// Waits for the user's answer, the phone told so meanwhile: the answer (true: let in), or None
/// when the phone left or a newer link of it took the wait.
async fn answered<W: AsyncWrite + Unpin>(
    phone: &mut W,
    mut heard: tokio::sync::watch::Receiver<Option<bool>>,
) -> Option<bool> {
    loop {
        if let Some(answer) = *heard.borrow_and_update() {
            return Some(answer);
        }
        if phone.write_all(ASKING).await.is_err() {
            return None;
        }
        tokio::select! {
            // An answer sent just before its sender is dropped is still seen first.
            changed = heard.changed() => {
                if changed.is_err() {
                    return None;
                }
            }
            _ = tokio::time::sleep(ASKING_EVERY) => {}
        }
    }
}

async fn read_hello<R: AsyncRead + Unpin>(phone: &mut BufReader<R>) -> Option<PhoneHello> {
    // One small line, read once per connection.
    let mut line = Vec::new();
    let mut limited = (&mut *phone).take(HELLO_MAX);
    match timeout(HELLO_WAIT, limited.read_until(b'\n', &mut line)).await {
        Ok(Ok(n)) if n > 0 => serde_json::from_slice(&line).ok(),
        _ => None,
    }
}

/// Knocks at the host as a client of this build, for `front`: the connection, and the welcome
/// line as the host wrote it (passed on unchanged).
async fn knock(
    door: &Door,
    front: Writer,
) -> Option<(
    BufReader<tokio::net::tcp::OwnedReadHalf>,
    tokio::net::tcp::OwnedWriteHalf,
    Vec<u8>,
)> {
    let stream = timeout(Duration::from_secs(3), TcpStream::connect(door.addr))
        .await
        .ok()?
        .ok()?;
    let _ = stream.set_nodelay(true);
    let (read, mut write) = stream.into_split();
    let knock = Knock {
        a1pa: 1,
        who: Who::Terminal,
        // Owned: the knock's type is the host's own, which carries Strings.
        build: BUILD.to_string(),
        front,
        // Owned, as above: the knock is serialized at once, a 32-character token.
        token: door.token.clone(),
    };
    write.write_all(&wire::line(&knock)?).await.ok()?;
    let mut read = BufReader::new(read);
    // The welcome: the settings, a few KiB, read once per connection.
    let mut welcome = Vec::new();
    let mut limited = (&mut read).take(LINE_MAX as u64);
    timeout(
        Duration::from_secs(5),
        limited.read_until(b'\n', &mut welcome),
    )
    .await
    .ok()?
    .ok()?;
    match serde_json::from_slice::<Answer>(&welcome).ok()? {
        Answer::Welcome { .. } => Some((read, write, welcome)),
        // The host lets the folder go, or is not a host any more: the phone comes back.
        _ => None,
    }
}

/// The host's lines to the phone, as they come; `"Beat"` in between, at a line's end only.
async fn host_to_phone<R, W>(mut host: BufReader<R>, mut phone: W, beat: &Notify)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    // One buffer for the whole link, reused by every read.
    let mut buf = vec![0u8; 64 * 1024];
    let mut at_line_end = true;
    let mut owed = false;
    let mut quiet_until = Instant::now() + QUIET;
    loop {
        tokio::select! {
            read = host.read(&mut buf) => {
                let n = match read {
                    Ok(0) | Err(_) => return,
                    Ok(n) => n,
                };
                if phone.write_all(&buf[..n]).await.is_err() {
                    return;
                }
                at_line_end = buf[n - 1] == b'\n';
                quiet_until = Instant::now() + QUIET;
            }
            _ = beat.notified() => owed = true,
            _ = sleep_until(quiet_until) => {
                owed = true;
                quiet_until = Instant::now() + QUIET;
            }
        }
        if owed && at_line_end {
            if phone.write_all(BEAT).await.is_err() || phone.write_all(b"\n").await.is_err() {
                return;
            }
            owed = false;
            quiet_until = Instant::now() + QUIET;
        }
    }
}

/// The phone's lines to the host, each whole; its `"Beat"` is answered here.
async fn phone_to_host<R, W>(mut phone: BufReader<R>, mut host: W, beat: &Notify)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    // One buffer for the whole link, cleared for each line.
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = (&mut phone)
            .take(LINE_MAX as u64)
            .read_until(b'\n', &mut line)
            .await;
        match read {
            Ok(0) | Err(_) => return,
            // A line cut by the limit is a broken peer: the link ends, as on the loopback.
            Ok(_) if line.last() != Some(&b'\n') && line.len() >= LINE_MAX => return,
            Ok(_) => {}
        }
        if line.trim_ascii() == BEAT {
            beat.notify_one();
            continue;
        }
        if host.write_all(&line).await.is_err() {
            return;
        }
    }
}

/// The bridge's own lines as they travel, for the wire's shape (`host::tests::shape`): a phone
/// of another build is told so only if the protocol's number follows them.
#[cfg(test)]
pub(crate) fn sample_lines() -> Vec<String> {
    let routes = Routes {
        lan: vec!["h:1".into()],
        relay: Some(RelayRoute {
            r: "r".into(),
            s: "s".into(),
        }),
        models: [(
            "c".to_string(),
            vec![ModelLine {
                id: "m".into(),
                label: "M".into(),
                about: Some("d".into()),
                aka: vec!["a".into()],
                speeds: vec![SpeedLine {
                    id: "fast".into(),
                    label: "F".into(),
                    price: Some("p".into()),
                }],
                efforts: vec![EffortLine {
                    id: "high".into(),
                    label: "H".into(),
                }],
                effort: Some("high".into()),
                recall: Some("high".into()),
            }],
        )]
        .into(),
        bundle: "b".into(),
        sig: ["#000000".into(), "transparent".into()],
    };
    let said = serde_json::to_string(&Said::Phone(&routes)).expect("serializes");
    let other = serde_json::to_string(&Said::OtherBuild {
        build: "b",
        bundle: "b",
    })
    .expect("serializes");
    let app = serde_json::to_string(&Said::App {
        id: "b",
        manifest: "m",
        files: [("f", "Zg==".to_string())].into(),
    })
    .expect("serializes");
    // The phone's hello, as the bridge reads it.
    let hello: PhoneHello =
        serde_json::from_str(r#"{"a1pa":1,"as":"phone","build":"b","bundle":"i"}"#).expect("reads");
    vec![
        said,
        other,
        app,
        format!("{}:{}:{:?}", hello.a1pa, hello.build, hello.bundle),
    ]
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader, duplex};

    use super::*;

    /// A beat owed while a line is half written waits for its end: the phone never reads one
    /// cut in two.
    #[tokio::test(start_paused = true)]
    async fn a_beat_waits_for_the_line_being_written_to_end() {
        let (mut host, from_host) = duplex(1024);
        let (to_phone, mut phone) = duplex(1024);
        let beat = Notify::new();
        let carry = host_to_phone(BufReader::new(from_host), to_phone, &beat);
        let check = async {
            host.write_all(b"{\"half").await.unwrap();
            tokio::time::sleep(QUIET * 2).await;
            let mut got = vec![0u8; 64];
            let n = phone.read(&mut got).await.unwrap();
            assert_eq!(&got[..n], b"{\"half", "no beat inside the line");
            host.write_all(b"\":1}\n").await.unwrap();
            let mut rest = Vec::new();
            while !rest.ends_with(b"\"Beat\"\n") {
                let n = phone.read(&mut got).await.unwrap();
                rest.extend_from_slice(&got[..n]);
            }
            assert_eq!(rest, b"\":1}\n\"Beat\"\n");
        };
        // The clock stands still between steps: a beat that never comes fails at once, past the
        // test's own two quiet spans and before the next quiet one would bring a beat anyway,
        // rather than lets the clock run on for ever.
        let check = tokio::time::timeout(QUIET * 2 + QUIET / 2, check);
        tokio::select! {
            _ = carry => panic!("the bridge stopped"),
            done = check => done.expect("the beat after the line"),
        }
    }
}
