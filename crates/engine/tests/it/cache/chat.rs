//! The chats the cache test plays: one drawn the same at every run, or one recorded.

use std::time::Duration;

use alpaa_core::Kind;

/// One turn of a chat: the user's message, after `gap` since the turn before ended, then what
/// its call logs, each at a time after the user's message.
pub struct Turn {
    pub gap: Duration,
    pub user: String,
    pub entries: Vec<(Duration, Kind, String)>,
}

/// The chat's random numbers, the same at every run: a Lehmer generator.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self.0 * 48_271 % 2_147_483_647;
        self.0 as f64 / 2_147_483_647.0
    }

    /// From `a` to `b`, log-uniform.
    fn span(&mut self, a: f64, b: f64) -> f64 {
        a * (b / a).powf(self.next())
    }
}

/// A chat of `n` messages or more: turns of zero to six tool steps, each step's call and result
/// logged as they come, then the reply. The user pauses 20 s to 4 min between turns, close
/// enough to the cache's five minutes that some entries expire, as in real use.
pub fn synthetic(n: usize) -> Vec<Turn> {
    let mut r = Lcg(1);
    // As long as `kind`, a space, and `bytes` bytes written in base64.
    let text = |kind: &str, k: usize, bytes: f64| {
        let len = 4 * ((bytes * 0.75).ceil() as usize).div_ceil(3);
        let body = format!("{k}.{}", "abcdefghij".repeat(len / 10 + 2));
        format!("{kind} {}", &body[..len])
    };
    let mut turns = Vec::new();
    let mut logged = 0;
    while logged < n {
        let k = turns.len();
        let steps = (r.next() * 7.0) as usize;
        let gap = Duration::from_secs_f64(r.span(20.0, 240.0));
        let user = text("user", k, r.span(40.0, 1500.0));
        let mut t = 0.0;
        let mut entries = Vec::new();
        for _ in 0..steps {
            t += r.span(2.0, 12.0);
            entries.push((t, Kind::Tool, text("tool", k, r.span(80.0, 600.0))));
            t += r.span(1.0, 6.0);
            entries.push((t, Kind::Echo, text("echo", k, r.span(40.0, 8000.0))));
        }
        t += r.span(2.0, 9.0);
        entries.push((t, Kind::Agent, text("a1pa", k, r.span(100.0, 2500.0))));
        logged += 1 + entries.len();
        turns.push(Turn {
            gap,
            user,
            entries: entries
                .into_iter()
                .map(|(t, kind, text)| (Duration::from_secs_f64(t), kind, text))
                .collect(),
        });
    }
    turns
}

/// The first `n` messages of a JSONL chat folder (main/*.jsonl), as turns: each user message
/// with what followed it until the next, at their dates.
pub fn recorded(dir: &std::path::Path, n: usize) -> Vec<Turn> {
    let mut files: Vec<_> = std::fs::read_dir(dir.join("main"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    let mut msgs: Vec<(Kind, String, f64)> = Vec::new();
    'files: for f in files {
        for line in std::fs::read_to_string(f).unwrap().lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            if v.get("i").is_none() || v.get("imported").and_then(|x| x.as_bool()) == Some(true) {
                continue;
            }
            let kind = match v.get("kind").and_then(|k| k.as_str()).unwrap_or("") {
                "user" => Kind::User,
                "tool" => Kind::Tool,
                "echo" => Kind::Echo,
                "work" => Kind::Work,
                "note" => Kind::Note,
                _ => Kind::Agent,
            };
            let text = v.get("text").and_then(|t| t.as_str()).unwrap_or("");
            // Seconds since the epoch; a message with no date comes 5 s after the one before.
            let at = v
                .get("date")
                .and_then(|d| d.as_str())
                .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
                .map(|d| d.timestamp_millis() as f64 / 1000.0)
                .unwrap_or_else(|| msgs.last().map_or(0.0, |m| m.2 + 5.0));
            msgs.push((kind, text.to_string(), at));
            if msgs.len() >= n {
                break 'files;
            }
        }
    }
    let mut turns: Vec<Turn> = Vec::new();
    let (mut start, mut end) = (0.0, 0.0);
    for (kind, text, at) in msgs {
        if kind == Kind::User || turns.is_empty() {
            turns.push(Turn {
                gap: Duration::from_secs_f64((at - end).max(0.0)),
                user: text,
                entries: Vec::new(),
            });
            (start, end) = (at, at);
        } else if let Some(t) = turns.last_mut() {
            t.entries
                .push((Duration::from_secs_f64((at - start).max(0.0)), kind, text));
            end = at;
        }
    }
    turns
}

/// `turns` with the user away `pause` after every `every`-th turn: past the cache's life, the
/// chat rests and its next turn finds what expired.
pub fn with_pauses(mut turns: Vec<Turn>, every: usize, pause: Duration) -> Vec<Turn> {
    for t in turns.iter_mut().skip(every).step_by(every) {
        t.gap = pause;
    }
    turns
}
