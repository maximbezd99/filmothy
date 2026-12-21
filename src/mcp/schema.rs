//! A tool's `inputSchema`, from the type of its arguments: the schema utoipa
//! derives, made plain for assistants (one object, everything inline, a field
//! that may be left out is simply not required).

use serde_json::{Map, Value};
use utoipa::{PartialSchema, ToSchema, openapi::{RefOr, schema::Schema}};

/// The `inputSchema` of a tool taking `T`.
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

/// `v` with references put in place, `allOf`s (flattened fields) merged, and
/// "or null" left out.
fn plain(v: Value, named: &Map<String, Value>) -> Value {
    let Value::Object(mut o) = v else {
        return match v {
            Value::Array(a) => Value::Array(a.into_iter().map(|x| plain(x, named)).collect()),
            v => v,
        };
    };
    if let Some(Value::String(r)) = o.remove("$ref") {
        // (what the type says of itself gives way to what the field says)
        let name = r.rsplit('/').next().unwrap_or_default();
        let Some(Value::Object(mut s)) = named.get(name).map(|s| plain(s.clone(), named)) else { return Value::Object(o) };
        s.remove("description");
        s.extend(o);
        return Value::Object(s);
    }
    // (an optional field: one of the type, or null)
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
    // (the type in Rust, which says nothing to an assistant)
    for key in ["default", "format"] {
        o.remove(key);
    }
    Value::Object(o.into_iter().map(|(k, v)| (k, plain(v, named))).collect())
}

/// Put an object schema's properties and requirements into `o`.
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
