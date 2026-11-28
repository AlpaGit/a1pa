//! The settings' section for imports (docs/MEMORY.md §9): each source this computer holds, with
//! its counts and one action; an export picked as a file; whether tool steps come too; how the
//! last import went, with its undo. Progress shows in place of a source's counts: nothing moves.

use alpaa_engine::import::{ImportView, Origin, Outcome, Problem, What};
use alpaa_engine::lang::{self, Lang};
use std::sync::Arc;

use alpaa_ui::{ActiveTheme, Button, ButtonVariant, IconName, StyledExt, TextSize, size, space};
use gpui::{
    AnyElement, Context, IntoElement, ParentElement, PathPromptOptions, SharedString, Styled, div,
    prelude::FluentBuilder,
};

use super::{Settings, SettingsEvent, rows};
use crate::strings as s;

/// A count with its digits grouped as the language writes them: "31 506", "31,506".
fn number(n: u64) -> String {
    number_in(lang::current(), n)
}

fn number_in(l: Lang, n: u64) -> String {
    let sep = match l {
        Lang::Fr => '\u{a0}',
        Lang::En => ',',
    };
    let digits = n.to_string();
    let mut out = String::new();
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

fn counted(n: u64, one: &str, many: &str) -> String {
    if n == 1 {
        one.to_string()
    } else {
        many.replace("{n}", &number(n))
    }
}

fn messages(n: u64) -> String {
    counted(n, s::import_messages_one(), s::import_messages_many())
}

fn name(origin: Origin) -> &'static str {
    match origin {
        Origin::ClaudeCode => s::import_claude_code(),
        Origin::Codex => s::import_codex(),
        Origin::Antigravity => s::import_antigravity(),
        Origin::Jsonl => s::import_jsonl(),
        Origin::ChatGpt | Origin::Claude => s::import_export(),
    }
}

/// Progress, in place of the counts of what is being imported.
fn progress(view: &ImportView, what: impl Fn(&What) -> bool) -> Option<String> {
    let r = view.running.as_ref().filter(|r| what(&r.what))?;
    let text = if r.total > 0 {
        s::import_progress()
            .replace("{done}", &number(r.done as u64))
            .replace("{total}", &number(r.total as u64))
    } else {
        s::import_progress_open().replace("{done}", &number(r.done as u64))
    };
    Some(text.replace("{messages}", &messages(r.messages)))
}

/// How the last import went, in a sentence.
fn outcome(o: &Outcome) -> String {
    match &o.problem {
        Some(Problem::NotExport) => return s::import_not_export().to_string(),
        Some(Problem::Unreadable(why)) => {
            return s::import_unreadable().replace("{why}", &s::clean(why));
        }
        Some(Problem::Disk(why)) => return s::import_disk().replace("{why}", &s::clean(why)),
        None => {}
    }
    if o.stopped {
        return s::import_stopped().to_string();
    }
    if o.created.is_empty() && o.updated == 0 && o.messages == 0 {
        return s::import_nothing_new().to_string();
    }
    let mut parts = Vec::new();
    if !o.created.is_empty() {
        parts.push(counted(
            o.created.len() as u64,
            s::import_made_one(),
            s::import_made_many(),
        ));
    }
    if o.updated > 0 {
        parts.push(counted(
            o.updated as u64,
            s::import_updated_one(),
            s::import_updated_many(),
        ));
    }
    parts.push(messages(o.messages));
    format!("{}.", parts.join(", "))
}

impl Settings {
    /// A row: what it is, a line under it (wrapped: cut to one line it said half of what an
    /// option does in a narrow window), one action on the right.
    fn import_row(
        &self,
        title: &'static str,
        detail: String,
        action: AnyElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        rows::row(title, None, action, cx)
            .child(rows::hint_line(detail.into(), cx))
            .into_any_element()
    }

    /// A state where a button would be: as high as one, quiet.
    fn import_state(text: &'static str, cx: &Context<Self>) -> AnyElement {
        div()
            .h(size::CONTROL_SM)
            .flex()
            .items_center()
            .text_scale(TextSize::Sm)
            .text_color(cx.theme().text_faint)
            .child(text)
            .into_any_element()
    }

    fn import_stop_button(&self, id: &'static str) -> AnyElement {
        // A handle on the model (a count), for the click.
        let engine = self.model.clone();
        Button::new(id, s::stop())
            .variant(ButtonVariant::Secondary)
            .small()
            .icon(IconName::Stop)
            .on_click(move |_, _, cx| engine.read(cx).engine.import_stop())
            .into_any_element()
    }

    /// Picks exports (or sessions' logs) with the system's picker, and imports them.
    fn choose_export(&mut self, cx: &mut Context<Self>) {
        // A share of the engine (a count), for the imports after the picker.
        let engine = Arc::clone(&self.model.read(cx).engine);
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |_, _| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            for path in paths {
                engine.import(What::File(path));
            }
        })
        .detach();
    }

    /// One card: each source this computer holds, an export picked as a file, whether tool
    /// steps come too; then how the last import went, under the card.
    pub(super) fn render_import(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        // Copied: the import's state, read once for the card (a few sources).
        let view = self.model.read(cx).import.clone();
        // Allocated: the card's rows, a handful per frame.
        let mut parts: Vec<AnyElement> = Vec::with_capacity(view.sources.len() + 3);
        if !view.scanned && view.sources.is_empty() {
            parts.push(rows::quiet(s::import_reading().into(), cx).into_any_element());
        }
        if view.scanned && view.sources.is_empty() {
            parts.push(rows::quiet(s::import_none_found().into(), cx).into_any_element());
        }
        for (k, src) in view.sources.iter().enumerate() {
            let what = What::Local(src.origin);
            let detail = progress(&view, |w| *w == what).unwrap_or_else(|| {
                // Only conversations no import reads: said alone.
                if src.found == 0 {
                    return counted(
                        src.locked as u64,
                        s::import_locked_only_one(),
                        s::import_locked_only_many(),
                    );
                }
                let found = counted(
                    src.found as u64,
                    s::import_found_one(),
                    s::import_found_many(),
                );
                let pending = src.pending();
                // Allocated: the line's words, once per frame.
                let mut line = if pending == 0 {
                    format!("{found}, {}", s::import_all_done())
                } else {
                    format!(
                        "{found}, {}",
                        s::import_pending().replace("{n}", &number(pending as u64))
                    )
                };
                if src.locked > 0 {
                    line.push_str(", ");
                    line.push_str(&counted(
                        src.locked as u64,
                        s::import_locked_one(),
                        s::import_locked_many(),
                    ));
                }
                line
            });
            let running = view.running.as_ref().is_some_and(|r| r.what == what);
            let action = if running {
                self.import_stop_button("import-stop-local")
            } else if view.queued.contains(&what) {
                Self::import_state(s::import_waiting(), cx)
            } else if src.pending() > 0 {
                // A handle on the model (a count) and the source, for the click.
                let model = self.model.clone();
                let w = what.clone();
                Button::new(("import-local", k), s::import_action())
                    .variant(ButtonVariant::Secondary)
                    .small()
                    // Cloned: each click hands the engine its own source.
                    .on_click(move |_, _, cx| model.read(cx).engine.import(w.clone()))
                    .into_any_element()
            } else if src.found == 0 {
                // Nothing to import, nor to be up to date with.
                div().into_any_element()
            } else {
                Self::import_state(s::import_up_to_date(), cx)
            };
            parts.push(self.import_row(name(src.origin), detail, action, cx));
        }

        let file = |w: &What| matches!(w, What::File(_));
        // An export picked while another import runs waits its turn: said in place.
        let export_detail = progress(&view, file).unwrap_or_else(|| {
            // Owned: the row's line, once per frame.
            if view.queued.iter().any(file) {
                s::import_waiting().to_string()
            } else {
                s::import_export_body().to_string()
            }
        });
        let export_action = if view.running.as_ref().is_some_and(|r| file(&r.what)) {
            self.import_stop_button("import-stop-file")
        } else {
            Button::new("import-choose", s::import_choose())
                .variant(ButtonVariant::Secondary)
                .small()
                .on_click(cx.listener(|this, _, _, cx| this.choose_export(cx)))
                .into_any_element()
        };
        parts.push(self.import_row(s::import_export(), export_detail, export_action, cx));

        let tools = view.tools;
        // A handle on the model (a count), for the switch.
        let model = self.model.clone();
        // A switch, as every setting on or off.
        let toggle = alpaa_ui::Switch::new("import-tools", tools)
            .tooltip(s::import_tools_include())
            .on_toggle(move |_, _, cx| model.read(cx).engine.set_import_tools(!tools));
        parts.push(
            rows::row(s::import_tools(), Some(s::import_tools_body()), toggle, cx)
                .into_any_element(),
        );

        // How the last import went: under the card, its line's place kept even while empty, so
        // nothing moves when it appears.
        let last = view.last.as_ref().filter(|_| view.running.is_none());
        // Copied: the line's two colors (`Hsla` is `Copy`).
        let (danger, muted) = (cx.theme().danger, cx.theme().text_muted);
        let line = div()
            .min_h(size::CONTROL_SM)
            .flex()
            .items_center()
            .gap(space::S3)
            .px(space::S4);
        rows::card(None, parts, cx).child(line.when_some(last, |d, o| {
            let can_undo = !o.created.is_empty();
            d.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Sm)
                    .text_color(match o.problem.is_some() {
                        true => danger,
                        false => muted,
                    })
                    // Allocated: the line's words, once per frame.
                    .child(SharedString::from(outcome(o))),
            )
            .when(can_undo, |d| {
                d.child(
                    Button::new("import-undo", s::import_undo())
                        .ghost()
                        .small()
                        .icon(IconName::Undo)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::UndoImport))),
                )
            })
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_read_in_each_language() {
        assert_eq!(number_in(Lang::Fr, 31_506), "31\u{a0}506");
        assert_eq!(number_in(Lang::Fr, 999), "999");
        assert_eq!(number_in(Lang::En, 1_000_000), "1,000,000");
        assert_eq!(counted(1, "one", "{n} many"), "one");
        let o = Outcome {
            what: What::Local(Origin::Codex),
            created: vec!["a".into(), "b".into()],
            updated: 1,
            messages: 3,
            stopped: false,
            problem: None,
        };
        let said = outcome(&o);
        assert!(said.ends_with(&format!("{}.", messages(3))), "{said}");
        let none = Outcome {
            created: vec![],
            updated: 0,
            messages: 0,
            ..o.clone()
        };
        assert_eq!(outcome(&none), s::import_nothing_new());
        let bad = Outcome {
            problem: Some(Problem::NotExport),
            ..o
        };
        assert_eq!(outcome(&bad), s::import_not_export());
    }
}
