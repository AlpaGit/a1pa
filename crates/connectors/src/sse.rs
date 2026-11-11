//! Server-sent events, as the HTML standard's event stream format defines them: lines end with
//! CRLF, LF or a lone CR; the `data:` lines of one event are joined by LF; a blank line ends the
//! event; `:` starts a comment. Each event's data is JSON here.

use serde_json::Value;

/// Bytes in, each finished event's data out, however the chunks split them.
#[derive(Default)]
pub(crate) struct Events {
    /// The line being read, as bytes: a character split between two chunks is decoded whole.
    line: Vec<u8>,
    /// The event's data so far.
    data: Option<String>,
    /// The last byte read was a CR: an LF right after it ends no other line.
    cr: bool,
    /// A line has ended: a byte order mark can no longer start the stream.
    begun: bool,
}

impl Events {
    /// The data of the events `chunk` finishes.
    pub(crate) fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut out = Vec::new();
        if chunk.is_empty() {
            return out;
        }
        let mut rest = chunk;
        if self.cr && rest.first() == Some(&b'\n') {
            rest = &rest[1..];
        }
        self.cr = false;
        while let Some(at) = rest.iter().position(|&b| b == b'\n' || b == b'\r') {
            self.line.extend_from_slice(&rest[..at]);
            self.end_line(&mut out);
            let crlf = rest[at] == b'\r' && rest.get(at + 1) == Some(&b'\n');
            if rest[at] == b'\r' && at + 1 == rest.len() {
                self.cr = true;
            }
            rest = &rest[at + if crlf { 2 } else { 1 }..];
        }
        self.line.extend_from_slice(rest);
        out
    }

    /// What is left when the stream ends: its last line, and the event it was in even without
    /// the blank line that should end it (some servers close without one).
    pub(crate) fn finish(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.line.is_empty() {
            self.end_line(&mut out);
        }
        self.dispatch(&mut out);
        out
    }

    fn dispatch(&mut self, out: &mut Vec<String>) {
        if let Some(data) = self.data.take()
            && !data.trim().is_empty()
        {
            out.push(data);
        }
    }

    fn end_line(&mut self, out: &mut Vec<String>) {
        let line = std::mem::take(&mut self.line);
        let mut line = line.as_slice();
        if !self.begun {
            self.begun = true;
            line = line.strip_prefix("\u{feff}".as_bytes()).unwrap_or(line);
        }
        if line.is_empty() {
            self.dispatch(out);
            return;
        }
        let (field, value) = match line.iter().position(|&b| b == b':') {
            Some(at) => {
                let value = &line[at + 1..];
                (&line[..at], value.strip_prefix(b" ").unwrap_or(value))
            }
            None => (line, &[][..]),
        };
        // Other fields (`event`, `id`, `retry`) and comments (an empty field) say nothing we
        // read: each event's JSON names its own type.
        if field == b"data" {
            let value = String::from_utf8_lossy(value);
            match &mut self.data {
                Some(data) => {
                    data.push('\n');
                    data.push_str(&value);
                }
                None => self.data = Some(value.into_owned()),
            }
        }
    }
}

/// An event's JSON; `None` for `[DONE]`; an error for data that is not JSON (a broken stream,
/// asked again).
pub(crate) fn event(data: &str) -> Option<Result<Value, String>> {
    let data = data.trim();
    if data == "[DONE]" {
        return None;
    }
    Some(serde_json::from_str(data).map_err(|e| format!("the stream sent bad JSON: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(chunks: &[&[u8]]) -> Vec<String> {
        let mut events = Events::default();
        let mut out: Vec<String> = chunks.iter().flat_map(|c| events.push(c)).collect();
        out.extend(events.finish());
        out
    }

    #[test]
    fn events_across_chunks() {
        let mut events = Events::default();
        assert!(events.push(b"event: ping\r\nda").is_empty());
        assert_eq!(
            events.push(b"ta: {\"a\":1}\n\n"),
            vec!["{\"a\":1}".to_string()]
        );
        assert!(events.push("data: é".as_bytes()).is_empty());
        assert_eq!(events.finish(), vec!["é".to_string()]);
    }

    #[test]
    fn data_lines_join() {
        assert_eq!(
            all(&[b"event: x\ndata: {\"a\":\ndata:  1}\n\ndata: [DONE]\n\n"]),
            vec!["{\"a\":\n 1}".to_string(), "[DONE]".to_string()]
        );
        assert_eq!(event("{\"a\":\n 1}"), Some(Ok(serde_json::json!({"a": 1}))));
    }

    #[test]
    fn every_line_end() {
        let want = vec!["1".to_string(), "2".to_string(), "3".to_string()];
        assert_eq!(all(&[b"data: 1\r\rdata: 2\n\ndata: 3\r\n\r\n"]), want);
        // A CRLF split between two chunks is one line end, not two: the event goes on.
        assert_eq!(
            all(&[b"data: 1\r", b"\ndata: 2\r", b"\n\r", b"\n"]),
            vec!["1\n2".to_string()]
        );
        assert_eq!(all(&[b"data: 1\r", b"\r"]), vec!["1".to_string()]);
    }

    #[test]
    fn comments_marks_and_empty_events() {
        assert_eq!(
            all(&["\u{feff}: keep-alive\n\ndata:\n\nid: 7\ndata:{\"b\":2}\n\n".as_bytes()]),
            vec!["{\"b\":2}".to_string()]
        );
    }

    #[test]
    fn events() {
        assert_eq!(
            event("{\"type\":\"x\"}"),
            Some(Ok(serde_json::json!({"type": "x"})))
        );
        assert_eq!(event("[DONE]"), None);
        assert!(matches!(event("{oops"), Some(Err(_))));
    }
}
