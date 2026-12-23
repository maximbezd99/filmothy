//! What a tool or a request takes: its schema, as utoipa derives it, made plain for assistants; and reading what's
//! given by it, so that a name that isn't there is refused rather than ignored.

use crate::error::{Error, Result};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use utoipa::{PartialSchema, ToSchema, openapi::{RefOr, schema::Schema}};

pub fn of<T: ToSchema + PartialSchema>() -> Value {
    let mut named: Vec<(String, RefOr<Schema>)> = vec![];
    T::schemas(&mut named);
    let named: Map<String, Value> = named.into_iter().map(|(n, s)| (n, serde_json::to_value(s).unwrap())).collect();
    let mut v = plain(serde_json::to_value(T::schema()).unwrap(), &named);
    let obj = v.as_object_mut().unwrap();
    obj.insert("type".into(), "object".into());
    obj.entry("properties").or_insert_with(|| Value::Object(Map::new()));
    if obj.get("required").is_some_and(|r| r.as_array().is_some_and(Vec::is_empty)) {
        obj.remove("required");
    }
    v
}

/// Without what the schema of `Other` says in the same words: for a tool that points to that one.
pub fn after<T: ToSchema + PartialSchema, Other: ToSchema + PartialSchema>() -> Value {
    let (mut v, other) = (of::<T>(), of::<Other>());
    for (name, field) in v["properties"].as_object_mut().into_iter().flatten() {
        if other["properties"][name] == *field && let Some(o) = field.as_object_mut() {
            o.remove("description");
        }
    }
    v
}

fn plain(v: Value, named: &Map<String, Value>) -> Value {
    let Value::Object(mut o) = v else {
        return match v {
            Value::Array(a) => Value::Array(a.into_iter().map(|x| plain(x, named)).collect()),
            v => v,
        };
    };
    if let Some(Value::String(r)) = o.remove("$ref") {
        // The field's description stands, never its type's.
        let name = r.rsplit('/').next().unwrap_or_default();
        let Some(Value::Object(mut s)) = named.get(name).map(|s| plain(s.clone(), named)) else { return Value::Object(o) };
        s.remove("description");
        s.extend(o);
        return Value::Object(s);
    }
    // Optional fields come as "the type, or null".
    for key in ["oneOf", "anyOf"] {
        if let Some(Value::Array(alts)) = o.get(key) {
            let real: Vec<&Value> = alts.iter().filter(|a| a.get("type") != Some(&Value::from("null"))).collect();
            if real.len() == 1 {
                let mut inner = plain(real[0].clone(), named);
                o.remove(key);
                if let (Value::Object(i), Some(d)) = (&mut inner, o.get("description")) {
                    i.insert("description".into(), d.clone());
                }
                return inner;
            }
        }
    }
    if let Some(Value::Array(types)) = o.get("type") {
        let real: Vec<Value> = types.iter().filter(|t| *t != "null").cloned().collect();
        if real.len() == 1 {
            o.insert("type".into(), real[0].clone());
        }
    }
    if let Some(Value::Array(parts)) = o.remove("allOf") {
        for part in parts {
            if let Value::Object(p) = plain(part, named) {
                merge(&mut o, p);
            }
        }
    }
    // `format` is the type in Rust, which says nothing to an assistant.
    for key in ["default", "format"] {
        o.remove(key);
    }
    Value::Object(o.into_iter().map(|(k, v)| match v {
        // Its keys are names of arguments, one of which may be `format`.
        Value::Object(names) if k == "properties" => (k, Value::Object(names.into_iter().map(|(n, v)| (n, plain(v, named))).collect())),
        v => (k, plain(v, named)),
    }).collect())
}

fn merge(o: &mut Map<String, Value>, p: Map<String, Value>) {
    for (k, v) in p {
        match (k.as_str(), o.get_mut(&k)) {
            ("properties", Some(Value::Object(props))) => props.extend(v.as_object().cloned().unwrap_or_default()),
            ("required", Some(Value::Array(req))) => req.extend(v.as_array().cloned().unwrap_or_default()),
            (_, Some(_)) => {}
            (_, None) => { o.insert(k, v); }
        }
    }
}

/// Reads what's given for `T`, or says what's wrong with it in the words of its schema.
pub fn read<T: ToSchema + PartialSchema + DeserializeOwned>(mut given: Value) -> Result<T> {
    if given.is_null() {
        given = json!({});
    }
    let mut wrong = vec![];
    fit(&mut given, &of::<T>(), "", &mut wrong);
    if !wrong.is_empty() {
        return Err(Error::invalid(wrong.join("; ")));
    }
    serde_json::from_value(given).map_err(|e| Error::invalid(e.to_string()))
}

/// Some programs send numbers, lists and objects as strings, or one thing where a list goes: those are read as what
/// they should be.
fn fit(v: &mut Value, schema: &Value, at: &str, wrong: &mut Vec<String>) {
    let Some(kind) = schema["type"].as_str() else { return };
    if v.is_null() {
        return;
    }
    if let Value::String(s) = v && kind != "string"
        && let Ok(meant) = serde_json::from_str::<Value>(s) && is(&meant, kind) {
            *v = meant;
        }
    if kind == "array" && !v.is_array() && is(v, schema["items"]["type"].as_str().unwrap_or("")) {
        *v = json!([v.take()]);
    }
    let named = |name: &str| if at.is_empty() { name.to_string() } else { format!("{at}.{name}") };
    if !is(v, kind) {
        let a = match kind {
            "integer" => "a whole number",
            "number" => "a number",
            "array" => "a list",
            "object" => "an object",
            "boolean" => "true or false",
            _ => "a string",
        };
        let said: String = v.to_string().chars().take(60).collect();
        wrong.push(if at.is_empty() { format!("the arguments are {a}, not {said}") } else { format!("`{at}` is {a}, not {said}") });
        return;
    }
    if let Some(n) = v.as_f64() {
        let (min, max) = (schema["minimum"].as_f64(), schema["maximum"].as_f64());
        if min.is_some_and(|m| n < m) || max.is_some_and(|m| n > m) {
            let range = [min.map(|m| format!("at least {m}")), max.map(|m| format!("at most {m}"))].into_iter().flatten().collect::<Vec<_>>();
            wrong.push(format!("`{at}` is {}, not {n}", range.join(" and ")));
        }
    }
    if let Some(one_of) = schema["enum"].as_array() && !one_of.contains(v) {
        wrong.push(format!("`{at}` is one of {}, not {v}", one_of.iter().map(Value::to_string).collect::<Vec<_>>().join(", ")));
    }
    if let Value::Array(list) = v {
        for (n, one) in list.iter_mut().enumerate() {
            fit(one, &schema["items"], &format!("{at}[{n}]"), wrong);
        }
    }
    let (Value::Object(given), Some(takes)) = (v, schema["properties"].as_object()) else { return };
    for (name, one) in given.iter_mut() {
        match takes.get(name) {
            Some(s) => fit(one, s, &named(name), wrong),
            None => wrong.push(no_such(name, at, takes)),
        }
    }
    for name in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if given.get(name).is_none_or(Value::is_null) {
            wrong.push(format!("`{}` is missing", named(name)));
        }
    }
}

fn is(v: &Value, kind: &str) -> bool {
    match kind {
        "integer" => v.as_f64().is_some_and(|n| n.fract() == 0.0),
        "number" => v.is_number(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        "boolean" => v.is_boolean(),
        "string" => v.is_string(),
        _ => true,
    }
}

fn no_such(name: &str, at: &str, takes: &Map<String, Value>) -> String {
    let inside = if at.is_empty() { String::new() } else { format!(" in `{at}`") };
    if takes.is_empty() {
        return format!("there's no `{name}`{inside}: it takes nothing");
    }
    let all: Vec<String> = takes.keys().map(|k| format!("`{k}`")).collect();
    format!("there's no `{name}`{inside} (it takes {})", all.join(", "))
}
