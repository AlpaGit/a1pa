//! Servers of the user's own in the settings (docs/CONNECTORS.md §1.3): a service chosen among
//! the presets (or none), its address, key and protocol, added in a gesture; on its card, its
//! models counted, read again in a click, and an editor for what the preset filled (headers,
//! timeout) and for each model's settings, found by a filter that also adds a model by name.

use std::collections::BTreeMap;

use alpaa_engine::config::{ConnectorConfig, Protocol};
use alpaa_engine::providers::{KeyCheck, KeyGiven};
use alpaa_engine::servers::{Preset, new_server};
use alpaa_ui::{TextArea, TextAreaEvent};
use gpui::{AppContext, Context, Div, Entity, Subscription, Task, Window};

use super::Settings;
use crate::strings as s;

/// The fields of the server being added or edited: built once with the page, reused.
pub(super) struct ServerFields {
    pub(super) name: Entity<TextArea>,
    pub(super) url: Entity<TextArea>,
    pub(super) key: Entity<TextArea>,
    pub(super) headers: Entity<TextArea>,
    pub(super) timeout: Entity<TextArea>,
    /// Filters the models, and adds the name typed when none has it.
    pub(super) model: Entity<TextArea>,
    pub(super) context: Entity<TextArea>,
    pub(super) max_output: Entity<TextArea>,
    pub(super) efforts: Entity<TextArea>,
    /// The speeds the open model runs at beyond its normal one, as its server names them.
    pub(super) speeds: Entity<TextArea>,
    /// Why the server could not be saved as typed (a header line), shown under its fields.
    pub(super) error: Option<String>,
    /// A service's server about to be added, while its key is checked or after its provider
    /// refused it (`keep_server` adds it all the same).
    pub(super) pending: Option<ConnectorConfig>,
    /// The key being checked with the service, until it answers.
    pub(super) check: Option<Task<()>>,
    /// What the service said of the key, when it did not take it.
    pub(super) said: Option<KeyCheck>,
}

/// What the server part of the page shows.
#[derive(Default)]
pub(super) enum ServerPanel {
    #[default]
    Closed,
    /// A server being added from a preset, or from nothing.
    Adding {
        preset: Option<&'static Preset>,
        protocol: Protocol,
        more: bool,
    },
    /// A server's settings, and the model whose details are open.
    Editing {
        id: String,
        protocol: Protocol,
        more: bool,
        model: Option<String>,
    },
}

fn field(
    window: &mut Window,
    cx: &mut Context<Settings>,
    placeholder: fn() -> &'static str,
    lines: usize,
) -> Entity<TextArea> {
    cx.new(|cx| {
        TextArea::new(window, cx)
            .placeholder_fn(placeholder)
            .max_lines(lines)
            .submit_on_enter(lines == 1)
    })
}

impl ServerFields {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<Settings>,
    ) -> (ServerFields, Vec<Subscription>) {
        let fields = ServerFields {
            name: field(window, cx, s::server_name, 1),
            url: field(window, cx, s::server_address, 1),
            key: field(window, cx, s::key_placeholder, 1),
            headers: field(window, cx, s::server_headers, 6),
            timeout: field(window, cx, s::server_timeout, 1),
            model: field(window, cx, s::server_add_model, 1),
            context: field(window, cx, s::server_context, 1),
            max_output: field(window, cx, s::server_max_output, 1),
            efforts: field(window, cx, s::server_efforts, 1),
            speeds: field(window, cx, s::server_speeds, 1),
            error: None,
            pending: None,
            check: None,
            said: None,
        };
        let mut subs = Vec::with_capacity(10);
        for f in [&fields.name, &fields.url, &fields.key, &fields.timeout] {
            subs.push(cx.subscribe(
                f,
                |this: &mut Settings, _, ev: &TextAreaEvent, cx| match ev {
                    TextAreaEvent::Submit => this.save_server(cx),
                    TextAreaEvent::Cancel => this.cancel_server(cx),
                    // The key or the address being fixed: what the service said goes.
                    TextAreaEvent::Changed if this.server_fields.said.take().is_some() => {
                        cx.notify()
                    }
                    _ => {}
                },
            ));
        }
        // The open model's own fields: Enter saves that model, not the whole server.
        for f in [
            &fields.context,
            &fields.max_output,
            &fields.efforts,
            &fields.speeds,
        ] {
            subs.push(cx.subscribe(
                f,
                |this: &mut Settings, _, ev: &TextAreaEvent, cx| match ev {
                    TextAreaEvent::Submit => {
                        this.save_model_fields(cx);
                        cx.notify();
                    }
                    TextAreaEvent::Cancel => this.cancel_server(cx),
                    _ => {}
                },
            ));
        }
        subs.push(cx.subscribe(
            &fields.model,
            |this: &mut Settings, _, ev: &TextAreaEvent, cx| match ev {
                TextAreaEvent::Submit => this.submit_model_field(cx),
                TextAreaEvent::Cancel => this.cancel_server(cx),
                TextAreaEvent::Changed => cx.notify(),
                _ => {}
            },
        ));
        subs.push(cx.subscribe(
            &fields.headers,
            |this: &mut Settings, _, ev: &TextAreaEvent, cx| match ev {
                TextAreaEvent::Cancel => this.cancel_server(cx),
                // The line said wrong is being fixed: its message goes.
                TextAreaEvent::Changed if this.server_fields.error.take().is_some() => cx.notify(),
                _ => {}
            },
        ));
        (fields, subs)
    }
}

/// The headers as the field writes them, one `Name: value` a line (blank lines skipped). Err: the
/// first line, as typed, that no request could carry (no name, a name HTTP refuses, a control
/// character in the value), for the user to fix: it is never dropped in silence.
fn headers_of(text: &str) -> Result<BTreeMap<String, String>, String> {
    let token = |n: &str| {
        !n.is_empty()
            && n.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
    };
    let mut headers = BTreeMap::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let header = line
            .split_once(':')
            .map(|(n, v)| (n.trim(), v.trim()))
            .filter(|(n, v)| token(n) && v.chars().all(|c| c == '\t' || !c.is_control()));
        let Some((name, value)) = header else {
            // Owned: the line goes into the message shown.
            return Err(line.trim().to_string());
        };
        // Owned: the headers go into the settings.
        headers.insert(name.to_string(), value.to_string());
    }
    Ok(headers)
}

/// A count typed in a field; None: empty, or not a count.
pub(super) fn count_of(text: &str) -> Option<u64> {
    text.trim().replace(['_', ' ', '\u{202f}'], "").parse().ok()
}

pub(super) fn protocol_label(p: Protocol) -> &'static str {
    match p {
        Protocol::Chat => s::protocol_chat(),
        Protocol::Responses => s::protocol_responses(),
        Protocol::Messages => s::protocol_messages(),
    }
}

impl Settings {
    /// Starts a server from `preset` (None: from nothing): its address filled, the key field
    /// focused (the address for one that takes no key).
    pub(crate) fn start_server(
        &mut self,
        preset: Option<&'static Preset>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let f = &self.server_fields;
        let url = preset.map_or("", |p| p.base_url);
        f.url.update(cx, |t, cx| t.set_text(url, cx));
        // The name left empty: `new_server` gives the preset's, or "Groq 2" beside a first one,
        // unless the user types another.
        for t in [&f.name, &f.key, &f.headers, &f.timeout] {
            t.update(cx, |t, cx| t.clear(cx));
        }
        if preset.is_some_and(|p| !p.local) {
            f.key.read(cx).focus(window);
        } else {
            f.url.read(cx).focus(window);
        }
        self.server_fields.error = None;
        self.server_fields.said = None;
        self.server_fields.check = None;
        self.server_fields.pending = None;
        self.server_panel = ServerPanel::Adding {
            preset,
            protocol: preset.map(|p| p.protocol).unwrap_or_default(),
            more: preset.is_none(),
        };
        self.adding = None;
        cx.notify();
    }

    /// Opens a server's editor, its fields as its settings hold them.
    pub(super) fn edit_server(
        &mut self,
        c: &ConnectorConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let f = &self.server_fields;
        let settings = c.server.clone().unwrap_or_default();
        f.name.update(cx, |t, cx| t.set_text(c.name.clone(), cx));
        f.url.update(cx, |t, cx| {
            t.set_text(c.base_url.clone().unwrap_or_default(), cx)
        });
        f.key.update(cx, |t, cx| {
            t.set_text(c.key.clone().unwrap_or_default(), cx)
        });
        // The field's text, one header a line, as the user writes them.
        let headers: Vec<String> = settings
            .headers
            .iter()
            .map(|(n, v)| format!("{n}: {v}"))
            .collect();
        f.headers
            .update(cx, |t, cx| t.set_text(headers.join("\n"), cx));
        let timeout = settings.timeout.map(|t| t.to_string()).unwrap_or_default();
        f.timeout.update(cx, |t, cx| t.set_text(timeout, cx));
        f.model.update(cx, |t, cx| t.clear(cx));
        f.name.read(cx).focus(window);
        self.server_fields.error = None;
        self.server_panel = ServerPanel::Editing {
            id: c.id.clone(),
            protocol: settings.protocol,
            more: !settings.headers.is_empty() || settings.timeout.is_some(),
            model: None,
        };
        cx.notify();
    }

    /// Escape or Close: a server being added is its row's whole content, the row closes with it.
    pub(super) fn cancel_server(&mut self, cx: &mut Context<Self>) {
        if matches!(self.server_panel, ServerPanel::Adding { .. }) {
            self.open_provider = None;
        }
        self.close_server(cx);
    }

    pub(super) fn close_server(&mut self, cx: &mut Context<Self>) {
        self.server_panel = ServerPanel::Closed;
        self.server_fields.error = None;
        self.server_fields.said = None;
        self.server_fields.check = None;
        self.server_fields.pending = None;
        cx.notify();
    }

    /// Adds the server being added, or saves the one being edited and its open model (its
    /// models read again when where it is, its key or its protocol changed).
    pub(super) fn save_server(&mut self, cx: &mut Context<Self>) {
        self.save_model_fields(cx);
        let f = &self.server_fields;
        // Owned: the fields' texts outlive this read of them (they go into the settings).
        let name = f.name.read(cx).text().trim().to_string();
        let url = f.url.read(cx).text().trim().to_string();
        let key = f.key.read(cx).text().trim().to_string();
        let headers = headers_of(f.headers.read(cx).text());
        let timeout = count_of(f.timeout.read(cx).text()).map(|t| t.min(u32::MAX as u64) as u32);
        if url.is_empty() {
            return;
        }
        let headers = match headers {
            Ok(headers) => headers,
            Err(line) => {
                self.server_fields.error = Some(s::server_bad_header().replace("{line}", &line));
                if let ServerPanel::Adding { more, .. } | ServerPanel::Editing { more, .. } =
                    &mut self.server_panel
                {
                    *more = true;
                }
                cx.notify();
                return;
            }
        };
        // Shared: the check and the save hold the engine.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        match &self.server_panel {
            ServerPanel::Adding {
                preset, protocol, ..
            } => {
                if self.server_fields.check.is_some() {
                    return;
                }
                let config = engine.config();
                let taken = |id: &str| config.connectors.iter().any(|c| c.id == id);
                // A service online takes a key: checked with it on the spot.
                let check = preset.filter(|p| !p.local).and_then(|p| {
                    (!key.is_empty()).then(|| KeyGiven {
                        // Owned: the check goes to the engine's runtime with its own copies.
                        key: key.clone(),
                        base_url: url.clone(),
                        protocol: *protocol,
                        headers: headers
                            .iter()
                            .map(|(n, v)| (n.clone(), v.clone()))
                            .collect(),
                        path: p.key_path,
                    })
                });
                let mut c = new_server(*preset, taken, Some(key), Some(url));
                if !name.is_empty() {
                    c.name = name;
                }
                if let Some(settings) = c.server.as_mut() {
                    settings.protocol = *protocol;
                    settings.headers = headers;
                    settings.timeout = timeout;
                }
                self.server_fields.pending = Some(c);
                match check {
                    Some(given) => {
                        let asked = engine.check_key(given);
                        self.server_fields.said = None;
                        self.server_fields.check = Some(cx.spawn(async move |this, cx| {
                            let said = asked.await;
                            let _ = this.update(cx, |this, cx| {
                                this.server_fields.check = None;
                                match said {
                                    KeyCheck::Taken | KeyCheck::NoCredit(_) => this.keep_server(cx),
                                    other => this.server_fields.said = Some(other),
                                }
                                cx.notify();
                            });
                        }));
                        cx.notify();
                    }
                    None => self.keep_server(cx),
                }
                return;
            }
            ServerPanel::Editing { id, protocol, .. } => {
                let (id, protocol) = (id.clone(), *protocol);
                let mut moved = false;
                engine.set_config(|cfg| {
                    let Some(c) = cfg.connectors.iter_mut().find(|c| c.id == id) else {
                        return;
                    };
                    let key = (!key.is_empty()).then_some(key);
                    let settings = c.server.get_or_insert_with(Default::default);
                    moved = c.base_url.as_deref() != Some(url.as_str())
                        || c.key != key
                        || settings.protocol != protocol
                        || settings.headers != headers;
                    if !name.is_empty() {
                        c.name = name;
                    }
                    c.base_url = Some(url);
                    c.key = key;
                    settings.protocol = protocol;
                    settings.headers = headers;
                    settings.timeout = timeout;
                });
                if moved {
                    engine.refresh_models(&id);
                }
            }
            ServerPanel::Closed => return,
        }
        self.server_panel = ServerPanel::Closed;
        self.server_fields.error = None;
        cx.notify();
    }

    /// Adds the server about to be added, its key checked or not (its models are read once it
    /// is in, `Engine::add_connector`); it keeps its row's place until the page opens again.
    pub(super) fn keep_server(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.server_fields.pending.take() else {
            return;
        };
        self.stay(alpaa_engine::providers::provider_of(&c), cx);
        self.model.read(cx).engine.add_connector(c);
        self.close_server(cx);
    }

    /// The server being added or edited, under its row.
    pub(super) fn render_server_panel(&self, cx: &mut Context<Self>) -> Option<Div> {
        match self.server_panel {
            ServerPanel::Closed => None,
            ServerPanel::Adding { .. } | ServerPanel::Editing { .. } => self.render_form(cx),
        }
    }

    /// Whether it is this connector's editor that is open (it shows under its card).
    pub(super) fn edits(&self, id: &str) -> bool {
        matches!(&self.server_panel, ServerPanel::Editing { id: e, .. } if e == id)
    }

    /// Whether a server's editor is open (under its card, not under the buttons).
    pub(super) fn editing_server(&self) -> bool {
        matches!(self.server_panel, ServerPanel::Editing { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_and_counts_read_as_typed() {
        let h = headers_of("X-Title: a1pa\n\n  Authorization :  Bearer x:y \n").unwrap();
        assert_eq!(
            h.into_iter().collect::<Vec<_>>(),
            [
                ("Authorization".to_string(), "Bearer x:y".to_string()),
                ("X-Title".to_string(), "a1pa".to_string()),
            ]
        );
        // A line no request could carry is said, as typed, never dropped.
        assert_eq!(
            headers_of("X-A: 1\nno colon here"),
            Err("no colon here".into())
        );
        assert_eq!(headers_of(": empty"), Err(": empty".into()));
        assert_eq!(headers_of("Bad Name: x"), Err("Bad Name: x".into()));
        assert_eq!(headers_of("X-A: a\u{7}b"), Err("X-A: a\u{7}b".into()));
        assert_eq!(headers_of(""), Ok(BTreeMap::new()));
        assert_eq!(count_of(" 131 072 "), Some(131_072));
        assert_eq!(count_of("128_000"), Some(128_000));
        assert_eq!(count_of(""), None);
        assert_eq!(count_of("lots"), None);
    }
}
