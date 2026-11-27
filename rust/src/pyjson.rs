//! JSON-Ausgabe wie Pythons `json.dumps(..., ensure_ascii=False)`.
//!
//! Die Hash-Kette und der Prompt-Hash müssen mit der Python-Version des Harness
//! übereinstimmen, damit beide dieselben Sitzungsordner prüfen können.
use serde_json::Value;

/// `sort_keys`: Schlüssel sortieren (wie `sort_keys=True`).
/// `kompakt`: Trenner `,` und `:` statt `, ` und `: `.
pub fn dumps(v: &Value, sort_keys: bool, kompakt: bool) -> String {
    let mut out = String::new();
    schreibe(v, &mut out, sort_keys, kompakt);
    out
}

/// Wie `json.dumps(v, ensure_ascii=False)`: Einfügereihenfolge, Trenner `, ` und `: `.
pub fn py(v: &Value) -> String {
    dumps(v, false, false)
}

pub fn string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

fn schreibe(v: &Value, out: &mut String, sort: bool, kompakt: bool) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => out.push_str(&string(s)),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(if kompakt { "," } else { ", " });
                }
                schreibe(x, out, sort, kompakt);
            }
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            let mut keys: Vec<&String> = m.keys().collect();
            if sort {
                keys.sort();
            }
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push_str(if kompakt { "," } else { ", " });
                }
                out.push_str(&string(k));
                out.push_str(if kompakt { ":" } else { ": " });
                schreibe(&m[*k], out, sort, kompakt);
            }
            out.push('}');
        }
    }
}

/// Wie Pythons `str(x)` für Werte aus Modellausgaben.
pub fn py_str(v: Option<&Value>, standard: &str) -> String {
    match v {
        None => standard.to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => "None".into(),
        Some(Value::Bool(b)) => (if *b { "True" } else { "False" }).into(),
        Some(Value::Number(n)) => n.to_string(),
        Some(x) => py(x),
    }
}

/// Wahrheitswert wie in Python (`if x:`).
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wie_python() {
        let v = json!({"b": 1, "a": [1, "ä\n"], "c": {"z": null, "y": true}});
        assert_eq!(dumps(&v, true, true), r#"{"a":[1,"ä\n"],"b":1,"c":{"y":true,"z":null}}"#);
        assert_eq!(py(&v), r#"{"b": 1, "a": [1, "ä\n"], "c": {"z": null, "y": true}}"#);
    }
}
