//! Reading the kernel's object view: `{"id", "room", "rooms", "types": [{"type"}], "parts": [{"type",
//! "attributes"}], "content", "texts", "references": {end: [ids]}, "referencesTruncated", "_version"}`.

use serde_json::{Map, Value};

/// The attributes of one part, if the object carries the type.
pub fn part<'a>(view: &'a Value, type_: &str) -> Option<&'a Map<String, Value>> {
    view.get("parts")?
        .as_array()?
        .iter()
        .find(|p| p.get("type").and_then(Value::as_str) == Some(type_))?
        .get("attributes")?
        .as_object()
}

/// One attribute of one part, as a string.
pub fn attr<'a>(view: &'a Value, type_: &str, name: &str) -> Option<&'a str> {
    part(view, type_)?.get(name)?.as_str()
}

/// One attribute of one part, as an integer.
pub fn attr_i64(view: &Value, type_: &str, name: &str) -> Option<i64> {
    part(view, type_)?.get(name)?.as_i64()
}

/// The attributes of all readable parts in one map; a name that occurs in two parts keeps the
/// value of the first part.
pub fn merged(view: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for p in view
        .get("parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for (k, v) in p
            .get("attributes")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            out.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    out
}

/// The ids at a reference end, as far as the view lists them (at most 100).
pub fn refs(view: &Value, end: &str) -> Vec<String> {
    view.get("references")
        .and_then(|r| r.get(end))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the view lists more ids at the end than it shows.
pub fn truncated(view: &Value, end: &str) -> bool {
    view.get("referencesTruncated")
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|e| e.as_str() == Some(end)))
}

pub fn version(view: &Value) -> i64 {
    view.get("_version").and_then(Value::as_i64).unwrap_or(0)
}

/// The rooms the object lies in, as far as the reader may read the room objects.
pub fn rooms(view: &Value) -> Vec<String> {
    view.get("rooms")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub fn has_content(view: &Value) -> bool {
    view.get("content").is_some_and(|c| !c.is_null())
}

/// Whether the object carries the type, as far as the reader sees its types.
pub fn carries(view: &Value, type_: &str) -> bool {
    view.get("types")
        .and_then(Value::as_array)
        .is_some_and(|a| {
            a.iter().any(|t| {
                t.as_str().or_else(|| t.get("type").and_then(Value::as_str)) == Some(type_)
            })
        })
        || part(view, type_).is_some()
}

/// Whether the object holds the text, as far as the reader may read it (`texts` of the view).
pub fn has_text(view: &Value, text_type: &str) -> bool {
    view.get("texts")
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|t| t.as_str() == Some(text_type)))
}

pub fn frozen(view: &Value) -> bool {
    view.get("frozen").and_then(Value::as_bool) == Some(true)
}
