//! An MCP server's request for input (an elicitation), answered from an approval
//! card: the form is filled for the user, each field with the option
//! that means "allow once" (or "for this session", when the user allows the like of it), else its
//! default. A form only the user could fill (a link to open, a field with no such option nor
//! default) is declined at once, without asking.

use alpaa_core::Decision;
use serde_json::{Map, Value, json};

/// A form a1pa can fill.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Form {
    schema: Value,
}

/// The form `schema` asks for in `mode`; None: only the user could fill it.
pub(crate) fn form(mode: &str, schema: &Value) -> Option<Form> {
    if !matches!(mode, "form" | "openai/form" | "openaiForm") {
        return None;
    }
    let form = Form {
        schema: schema.clone(),
    };
    form.content(false).map(|_| form)
}

impl Form {
    /// The answer to the form; `persist`: whether it is told the session too.
    pub(crate) fn answer(&self, decision: Decision, persist: bool) -> Value {
        let turn = decision == Decision::AllowTurn;
        let content = match decision {
            Decision::Deny | Decision::Answered => None,
            Decision::Allow | Decision::AllowTurn => self.content(turn),
        };
        match content {
            None => json!({"action": "decline"}),
            Some(content) if turn && persist => {
                json!({"action": "accept", "content": content, "_meta": {"persist": "session"}})
            }
            Some(content) => json!({"action": "accept", "content": content}),
        }
    }

    /// Each field filled as allowing does (`session`: for the session); None: a required field
    /// stays empty.
    fn content(&self, session: bool) -> Option<Value> {
        let mut content = Map::new();
        for (key, field) in self.schema["properties"].as_object().into_iter().flatten() {
            let options = options(field);
            let chosen = session
                .then(|| options.iter().find(|o| meaning(o) == Meaning::Session))
                .flatten()
                .or_else(|| options.iter().find(|o| meaning(o) == Meaning::Once));
            if let Some(option) = chosen {
                content.insert(key.clone(), json!(option));
            } else if field["type"] == "boolean" && remembers(key) {
                // Never "always": a1pa allows once, or for the call.
                content.insert(key.clone(), json!(false));
            } else if let Some(d) = field.get("default").filter(|d| !d.is_null()) {
                content.insert(key.clone(), d.clone());
            }
        }
        let complete = self.schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .all(|k| content.contains_key(k));
        complete.then_some(Value::Object(content))
    }
}

/// A field's choices: its `enum`, or its `oneOf` constants.
fn options(field: &Value) -> Vec<String> {
    let listed = field["enum"].as_array().into_iter().flatten();
    let constants = field["oneOf"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|o| &o["const"]);
    listed
        .chain(constants)
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

#[derive(Debug, PartialEq)]
enum Meaning {
    Once,
    Session,
    Other,
}

/// What a choice means: "allow" once ("accept", "approve_once", "allow this time"), for the
/// session ("accept_for_session"), or anything else ("always", "deny").
fn meaning(option: &str) -> Meaning {
    let words: Vec<String> = option
        .split(|c: char| c == '_' || c == '-' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let allows = |w: &str| matches!(w, "once" | "accept" | "approve" | "allow" | "yes");
    match words.as_slice() {
        [first, rest @ ..] if allows(first) => match rest {
            [] => Meaning::Once,
            [w] if w == "once" => Meaning::Once,
            [a, b] if a == "once" && b == "only" => Meaning::Once,
            [a, b] if a == "this" && b == "time" => Meaning::Once,
            _ if rest.iter().any(|w| w == "session") => Meaning::Session,
            _ => Meaning::Other,
        },
        _ => Meaning::Other,
    }
}

/// A yes-or-no field that would make the answer last (remember it, always allow).
fn remembers(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ["persist", "remember", "always", "session"]
        .iter()
        .any(|w| key.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_is_filled_as_allowing_does() {
        let schema = json!({"properties": {
            "decision": {"type": "string", "enum": ["accept", "accept_for_session", "always", "decline"]},
            "remember": {"type": "boolean"},
            "note": {"type": "string", "default": "ok"}
        }, "required": ["decision"]});
        let f = form("form", &schema).unwrap();
        assert_eq!(
            f.answer(Decision::Allow, true),
            json!({"action": "accept", "content": {"decision": "accept", "remember": false, "note": "ok"}})
        );
        assert_eq!(
            f.answer(Decision::AllowTurn, true),
            json!({"action": "accept", "content": {"decision": "accept_for_session", "remember": false, "note": "ok"}, "_meta": {"persist": "session"}})
        );
        assert_eq!(
            f.answer(Decision::AllowTurn, false)["_meta"],
            Value::Null,
            "a CLI that takes no persistence"
        );
        assert_eq!(f.answer(Decision::Deny, true), json!({"action": "decline"}));
        assert!(form("openai/form", &schema).is_some());
    }

    #[test]
    fn what_only_the_user_could_fill_is_declined() {
        let typed = json!({"properties": {"name": {"type": "string"}}, "required": ["name"]});
        assert_eq!(form("form", &typed), None);
        assert_eq!(form("url", &json!({})), None);
        let one_of = json!({"properties": {"choice": {"oneOf": [{"const": "deny"}, {"const": "allow_once"}]}}, "required": ["choice"]});
        assert_eq!(
            form("form", &one_of)
                .unwrap()
                .answer(Decision::Allow, false),
            json!({"action": "accept", "content": {"choice": "allow_once"}})
        );
    }

    #[test]
    fn meanings() {
        assert_eq!(meaning("Allow this time"), Meaning::Once);
        assert_eq!(meaning("approve-once-only"), Meaning::Once);
        assert_eq!(meaning("accept_for_session"), Meaning::Session);
        assert_eq!(meaning("allow always"), Meaning::Other);
        assert_eq!(meaning("deny"), Meaning::Other);
    }
}
