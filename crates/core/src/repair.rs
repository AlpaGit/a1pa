//! A tool input mended against its schema, where the schema leaves no doubt.
//!
//! Small models often write a valid call in the wrong shape: the whole object as a JSON
//! string, a number or a boolean in quotes, a whole number with a fraction of zero, `null`
//! for a field they mean to leave out, a field the tool does not take. Each is mended only
//! when the schema says exactly what was meant; anything else is left as it came, for the tool
//! to answer how to call it.

use serde_json::{Map, Value};

/// `input` mended against `schema` (a JSON Schema object, as tools declare it).
pub fn repair_input(input: Value, schema: &Value) -> Value {
    mend(input, schema)
}

/// The one type a schema asks for: its `type`, or the one that is not `null` in a list of
/// two; an object if it only lists properties.
fn single_type(schema: &Value) -> Option<&str> {
    match &schema["type"] {
        Value::String(t) => Some(t),
        Value::Array(list) => {
            let mut types = list
                .iter()
                .filter_map(Value::as_str)
                .filter(|t| *t != "null");
            let only = types.next()?;
            types.next().is_none().then_some(only)
        }
        _ => schema["properties"].is_object().then_some("object"),
    }
}

fn mend(value: Value, schema: &Value) -> Value {
    let Some(ty) = single_type(schema) else {
        return value;
    };
    match (ty, value) {
        ("object", Value::Object(map)) => Value::Object(fields(map, schema)),
        ("array", Value::Array(items)) => Value::Array(
            items
                .into_iter()
                .map(|item| mend(item, &schema["items"]))
                .collect(),
        ),
        ("object" | "array", Value::String(text)) => match serde_json::from_str::<Value>(&text) {
            Ok(inner @ (Value::Object(_) | Value::Array(_))) if kind_of(&inner) == ty => {
                mend(inner, schema)
            }
            _ => Value::String(text),
        },
        ("integer", Value::String(text)) => integer(text.trim()).unwrap_or(Value::String(text)),
        ("integer", Value::Number(n)) => match n.as_f64() {
            Some(f) if !n.is_i64() && !n.is_u64() && f.fract() == 0.0 && f.abs() < 9e15 => {
                Value::from(f as i64)
            }
            _ => Value::Number(n),
        },
        ("number", Value::String(text)) => match text.trim().parse::<f64>() {
            Ok(f) if f.is_finite() => serde_json::Number::from_f64(f)
                .map(Value::Number)
                .unwrap_or(Value::String(text)),
            _ => Value::String(text),
        },
        ("boolean", Value::String(text)) => match text.trim() {
            t if t.eq_ignore_ascii_case("true") => Value::Bool(true),
            t if t.eq_ignore_ascii_case("false") => Value::Bool(false),
            _ => Value::String(text),
        },
        (_, value) => value,
    }
}

fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Object(_) => "object",
        Value::Array(_) => "array",
        _ => "",
    }
}

/// A whole number written as text: "12", "-3", "12.0" (never "1.5" nor "12abc").
fn integer(text: &str) -> Option<Value> {
    if let Ok(i) = text.parse::<i64>() {
        return Some(Value::from(i));
    }
    if let Ok(u) = text.parse::<u64>() {
        return Some(Value::from(u));
    }
    let f = text.parse::<f64>().ok()?;
    (f.is_finite() && f.fract() == 0.0 && f.abs() < 9e15).then(|| Value::from(f as i64))
}

/// An object's fields mended one by one: `null` for a field the tool may go without is
/// dropped, and so is a field the tool says it never takes (`additionalProperties: false`).
fn fields(map: Map<String, Value>, schema: &Value) -> Map<String, Value> {
    let props = schema["properties"].as_object();
    let required = |key: &str| {
        schema["required"]
            .as_array()
            .is_some_and(|r| r.iter().any(|k| k == key))
    };
    let closed = schema["additionalProperties"] == Value::Bool(false)
        && schema.get("patternProperties").is_none();
    let nullable = |prop: &Value| match &prop["type"] {
        Value::String(t) => t == "null",
        Value::Array(list) => list.iter().any(|t| t == "null"),
        _ => false,
    };
    map.into_iter()
        .filter_map(|(key, value)| match props.and_then(|p| p.get(&key)) {
            Some(prop) if value.is_null() && !required(&key) && !nullable(prop) => None,
            Some(prop) => Some((key, mend(value, prop))),
            None if closed && props.is_some() => None,
            None => Some((key, value)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lookup() -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "integer"},
                "n": {"type": "integer"},
                "deep": {"type": "boolean"},
                "scale": {"type": ["number", "null"]},
                "tags": {"type": "array", "items": {"type": "integer"}},
                "opts": {"type": "object", "properties": {"fast": {"type": "boolean"}}, "additionalProperties": false},
            },
            "required": ["id"],
        })
    }

    #[test]
    fn an_object_written_as_a_json_string_is_read() {
        let got = repair_input(json!("{\"id\": 4, \"n\": \"2\"}"), &lookup());
        assert_eq!(got, json!({"id": 4, "n": 2}));
    }

    #[test]
    fn numbers_and_booleans_in_quotes_are_read() {
        let got = repair_input(
            json!({"id": " 40 ", "n": 8.0, "deep": "TRUE", "scale": "1.5", "tags": "[1, \"2\"]"}),
            &lookup(),
        );
        assert_eq!(
            got,
            json!({"id": 40, "n": 8, "deep": true, "scale": 1.5, "tags": [1, 2]})
        );
    }

    #[test]
    fn a_null_left_for_an_optional_field_and_a_field_never_taken_go() {
        let got = repair_input(
            json!({"id": 1, "n": null, "extra": "kept: the tool takes any field", "opts": {"fast": "false", "speed": 3}}),
            &lookup(),
        );
        assert_eq!(
            got,
            json!({"id": 1, "extra": "kept: the tool takes any field", "opts": {"fast": false}})
        );
    }

    #[test]
    fn what_the_schema_leaves_in_doubt_stays_as_it_came() {
        let schema = lookup();
        for input in [
            json!({"id": null}),
            json!({"id": "forty"}),
            json!({"id": "1.5"}),
            json!({"id": 2.5}),
            json!({"id": 1, "deep": "yes"}),
            json!({"id": 1, "tags": "1, 2"}),
            json!({"id": 1, "opts": "[true]"}),
            json!("not json"),
            json!("[1, 2]"),
            json!(7),
        ] {
            assert_eq!(repair_input(input.clone(), &schema), input, "{input}");
        }
        // A null the type allows is a value, and a field a pattern takes is no field too many.
        let open = json!({
            "type": "object",
            "properties": {"n": {"type": ["integer", "null"]}},
            "patternProperties": {"^x-": {}},
            "additionalProperties": false,
        });
        let input = json!({"n": null, "x-tag": 1});
        assert_eq!(repair_input(input.clone(), &open), input);
        let either =
            json!({"type": "object", "properties": {"v": {"type": ["string", "integer"]}}});
        let input = json!({"v": "5"});
        assert_eq!(repair_input(input.clone(), &either), input);
        assert_eq!(
            repair_input(json!({"a": "1"}), &json!({})),
            json!({"a": "1"})
        );
    }
}
