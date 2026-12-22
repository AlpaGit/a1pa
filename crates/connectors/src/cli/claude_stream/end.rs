//! A turn's end, as its `result` line says it, and why a call failed (its error channels only).

use alpaa_core::{Ask, Event, Kind, Stop, Usage};
use serde_json::Value;

use super::{ClaudeStream, Outcome, read_usage};
use crate::classify::{self, Class};
use crate::reset;

impl ClaudeStream {
    pub(super) fn result(&mut self, msg: &Value) -> Outcome {
        let failed = msg["is_error"] == true;
        let ok = !failed && msg["subtype"] == "success";
        let result = msg["result"].as_str().unwrap_or_default();
        // A turn of Claude Code's own that asked nothing and said nothing: at a resume, the
        // notification of work that ended runs first, alone, when the process held for that work
        // had begun its turn on it (cut by a1pa, `claude_jobs::hold`), and its empty result comes
        // before the answer to a1pa's input (seen with Claude Code 2.1.331: the answer came 44 s
        // later, after the call had ended on it). Nothing of it is counted or told.
        if ok && !self.asked && result.trim().is_empty() {
            return Outcome {
                ok,
                text: String::new(),
                refused: false,
                errors: String::new(),
                idle: true,
            };
        }
        // An error result's text is Claude Code's word on the failure, not a reply.
        let mut errors: Vec<&str> = Vec::new();
        if failed && !result.trim().is_empty() {
            errors.push(result);
        }
        errors.extend(
            msg["errors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        );
        let mut errors = errors.join("\n");
        // When a usage limit lifts, as its message says it ("Claude AI usage limit
        // reached|<reset>", "You've hit your 5-hour limit, resets 3am"), if no window said it.
        if !ok
            && !self.reset_told
            && let Some(window) = self.limit_window(&errors)
        {
            self.reset_told = true;
            self.send(window);
        }
        if !ok && errors.trim().is_empty() {
            let subtype = msg["subtype"].as_str().unwrap_or("error");
            errors = format!("Claude Code ended the turn: {subtype}.");
        }
        // The speed the turn ran at, as Claude Code tells it (`fast_mode_state`: `on`, `off`, or
        // `cooldown` after fast mode's own rate limit; why it can't serve, when it says, in the
        // words of its SDK's `fast_mode_disabled_reason`). Refused for want of credits during
        // the turn, it ran at the normal speed whatever the state says.
        if self.fast_refused {
            self.send(Event::Speed {
                ran: None,
                // Owned: the event goes on to the engine (one short word).
                why: Some("out_of_credits".to_string()),
            });
        } else if let Some(state) = msg["fast_mode_state"].as_str() {
            let why = msg["fast_mode_disabled_reason"]
                .as_str()
                .or((state == "cooldown").then_some(state));
            self.send(Event::Speed {
                ran: (state == "on").then(|| alpaa_core::FAST.to_string()),
                // Owned: the event goes on to the engine (one short word).
                why: why.map(str::to_string),
            });
        }
        if !self.told {
            let mut usage = Usage::default();
            read_usage(&mut usage, &msg["usage"]);
            if usage.prefix() + usage.output > 0 {
                self.usage_pending = false;
                // Without per-request stream counters the total cannot be assigned to the last
                // model: the CLI may have fallen back to another one during this turn.
                self.subagents.usage.main("", usage);
                self.send(Event::Usage(usage));
            }
        }
        self.subagents.usage.result(msg);
        if ok && self.text.is_empty() && !result.is_empty() {
            self.send(Event::Entry {
                kind: Kind::Agent,
                text: result.to_string(),
            });
        }
        let text = if ok {
            [result, &self.text]
                .into_iter()
                .find(|t| !t.trim().is_empty())
                .unwrap_or("Claude Code ended without an answer.")
        } else {
            ""
        };
        let outcome = Outcome {
            ok,
            text: text.to_string(),
            refused: self.stop_reason == "refusal",
            errors,
            idle: false,
        };
        self.text.clear();
        self.told = false;
        self.stop_reason.clear();
        if ok {
            // A turn that ended answered leaves nothing to sort the next one's failure by
            // (a message handed mid-call goes on in the same session).
            self.error = None;
            self.error_text.clear();
            self.rejected = false;
            self.reset_told = false;
        }
        outcome
    }

    /// Why a call failed: the API error its messages carried, a rejected plan window, else what
    /// its error channels say (`told`: the error result, stderr…; never the model's words).
    pub(crate) fn stop(&self, told: &str, ask: &Ask) -> Stop {
        let said = classify::words(&format!("{}\n{told}", self.error_text));
        let class = match self.error.as_deref() {
            // A plan's limit, whatever error Claude Code tags it with: it lifts on its own.
            Some(error) if error != "max_output_tokens" && said == Some(Class::Limit) => {
                Class::Limit
            }
            Some(
                "authentication_failed"
                | "oauth_org_not_allowed"
                | "verification_required"
                | "cloud_credential_error"
                | "account_on_hold",
            ) => Class::Auth,
            // Credit or billing the account lacks: only its owner can act, nothing resets it,
            // and signing in again changes nothing.
            Some("billing_error") => Class::Credit,
            // The output limit, which Claude Code meets on its own: all it wrote stands, said
            // as such for a reply someone waits on; a background call stops as a refusal would.
            Some("max_output_tokens") if ask.foreground => return Stop::Cut,
            Some("max_output_tokens") => return Stop::Fail,
            // The API rejected the request as it is (a 400: too long, a model it has not).
            Some("invalid_request") => Class::Reject,
            _ if self.rejected => Class::Limit,
            _ => said.unwrap_or(Class::Unknown),
        };
        classify::stop(class, ask)
    }

    /// The used-up window a usage limit's message says (the error result, or the message Claude
    /// Code wrote about the API error), when it says when the limit lifts.
    fn limit_window(&self, errors: &str) -> Option<Event> {
        let said = format!("{errors}\n{}", self.error_text);
        if classify::words(&said) == Some(Class::Limit) {
            reset::window(&said)
        } else {
            None
        }
    }
}
