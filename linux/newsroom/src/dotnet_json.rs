//! JSON text exactly as Windows writes it with `System.Text.Json` defaults
//! (`shared/spec/json-encoding.md`, `shared/spec/data.md` 0.7).
//!
//! * [`Json`] is a small ordered value: properties keep the order they are added in, which is
//!   the declaration order of the C# record.
//! * [`compact`] writes it with no whitespace (database and prompts).
//! * [`indented`] writes it as `WriteIndented = true` does: two-space indent and CRLF line
//!   breaks (Windows' `Environment.NewLine`), `"name": value`, empty arrays and objects as
//!   `[]` and `{}`, no trailing newline (backup.json, data.json).
//! * Strings are escaped by [`escape`], which follows `JavaScriptEncoder.Default`: `"` → `\u0022`,
//!   `\` → `\\`, `\n \r \t \b \f` short, other controls and DEL `\u00XX`, `< > & ' + `` ` `` →
//!   `\u003C \u003E \u0026 \u0027 \u002B \u0060`, everything above U+007E as `\uXXXX` UTF-16
//!   units in upper-case hex.
//! * Numbers: integers in plain decimal; doubles in .NET's shortest round-trip form ([`double`]).
//!
//! Reading uses `serde_json`, which accepts any valid JSON.

use std::fmt::Write;

/// A JSON value with ordered object properties.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Double(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// An empty object to add properties to with [`Json::with`].
    pub fn object() -> Json {
        Json::Object(Vec::new())
    }

    /// Adds a property (builder style). Panics if `self` is not an object.
    pub fn with(mut self, name: &str, value: impl Into<Json>) -> Json {
        match &mut self {
            Json::Object(props) => props.push((name.to_string(), value.into())),
            _ => panic!("Json::with on a non-object"),
        }
        self
    }

    pub fn to_compact(&self) -> String {
        compact(self)
    }

    pub fn to_indented(&self) -> String {
        indented(self)
    }
}

impl From<&str> for Json {
    fn from(s: &str) -> Json {
        Json::Str(s.to_string())
    }
}
impl From<String> for Json {
    fn from(s: String) -> Json {
        Json::Str(s)
    }
}
impl From<&String> for Json {
    fn from(s: &String) -> Json {
        Json::Str(s.clone())
    }
}
impl From<i64> for Json {
    fn from(v: i64) -> Json {
        Json::Int(v)
    }
}
impl From<i32> for Json {
    fn from(v: i32) -> Json {
        Json::Int(v as i64)
    }
}
impl From<usize> for Json {
    fn from(v: usize) -> Json {
        Json::Int(v as i64)
    }
}
impl From<f64> for Json {
    fn from(v: f64) -> Json {
        Json::Double(v)
    }
}
impl From<bool> for Json {
    fn from(v: bool) -> Json {
        Json::Bool(v)
    }
}
impl<T: Into<Json>> From<Vec<T>> for Json {
    fn from(v: Vec<T>) -> Json {
        Json::Array(v.into_iter().map(Into::into).collect())
    }
}
impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(v: Option<T>) -> Json {
        v.map_or(Json::Null, Into::into)
    }
}

/// A JSON string literal (with quotes) escaped as `JavaScriptEncoder.Default` does.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '"' | '<' | '>' | '&' | '\'' | '+' | '`' => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c if (c as u32) < 0x20 || (c as u32) >= 0x7F => {
                let mut units = [0u16; 2];
                for u in c.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{:04X}", u);
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A double as .NET writes it: the shortest text that round-trips, in fixed notation when the
/// decimal exponent is between -4 and 14, otherwise `d.dddE+XX` / `d.dddE-XX`.
pub fn double(v: f64) -> String {
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    if !v.is_finite() {
        // System.Text.Json refuses these by default; write something readable.
        return if v.is_nan() { "\"NaN\"".into() } else if v > 0.0 { "\"Infinity\"".into() } else { "\"-Infinity\"".into() };
    }
    let sci = format!("{:e}", v); // shortest round-trip, e.g. "-1.25e1"
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if (-4..15).contains(&exp) {
        if exp < 0 {
            out.push_str("0.");
            for _ in 0..(-exp - 1) {
                out.push('0');
            }
            out.push_str(&digits);
        } else {
            let point = exp as usize + 1;
            if digits.len() <= point {
                out.push_str(&digits);
                for _ in digits.len()..point {
                    out.push('0');
                }
            } else {
                out.push_str(&digits[..point]);
                out.push('.');
                out.push_str(&digits[point..]);
            }
        }
    } else {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let _ = write!(out, "E{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    out
}

/// Compact JSON text.
pub fn compact(v: &Json) -> String {
    let mut out = String::new();
    write_compact(v, &mut out);
    out
}

fn write_compact(v: &Json, out: &mut String) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Json::Double(d) => out.push_str(&double(*d)),
        Json::Str(s) => out.push_str(&escape(s)),
        Json::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_compact(item, out);
            }
            out.push(']');
        }
        Json::Object(props) => {
            out.push('{');
            for (i, (name, value)) in props.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&escape(name));
                out.push(':');
                write_compact(value, out);
            }
            out.push('}');
        }
    }
}

/// The line break Windows writes in indented JSON (`Environment.NewLine`).
pub const NEWLINE: &str = "\r\n";

/// Indented JSON text (two spaces, CRLF, no trailing newline).
pub fn indented(v: &Json) -> String {
    let mut out = String::new();
    write_indented(v, 0, &mut out);
    out
}

fn pad(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn write_indented(v: &Json, depth: usize, out: &mut String) {
    match v {
        Json::Array(items) if !items.is_empty() => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(NEWLINE);
                pad(out, depth + 1);
                write_indented(item, depth + 1, out);
            }
            out.push_str(NEWLINE);
            pad(out, depth);
            out.push(']');
        }
        Json::Object(props) if !props.is_empty() => {
            out.push('{');
            for (i, (name, value)) in props.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(NEWLINE);
                pad(out, depth + 1);
                out.push_str(&escape(name));
                out.push_str(": ");
                write_indented(value, depth + 1, out);
            }
            out.push_str(NEWLINE);
            pad(out, depth);
            out.push('}');
        }
        other => write_compact(other, out),
    }
}

/// Converts parsed JSON (any source) into an ordered [`Json`] value.
pub fn from_value(v: &serde_json::Value) -> Json {
    match v {
        serde_json::Value::Null => Json::Null,
        serde_json::Value::Bool(b) => Json::Bool(*b),
        serde_json::Value::Number(n) => n.as_i64().map(Json::Int).unwrap_or_else(|| Json::Double(n.as_f64().unwrap_or(0.0))),
        serde_json::Value::String(s) => Json::Str(s.clone()),
        serde_json::Value::Array(a) => Json::Array(a.iter().map(from_value).collect()),
        serde_json::Value::Object(o) => Json::Object(o.iter().map(|(k, v)| (k.clone(), from_value(v))).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaping() {
        assert_eq!(escape("é"), "\"\\u00E9\"");
        assert_eq!(escape("😀"), "\"\\uD83D\\uDE00\"");
        assert_eq!(escape("a\"b\\c<>&'+`/~\n\u{1}\u{7f}"), "\"a\\u0022b\\\\c\\u003C\\u003E\\u0026\\u0027\\u002B\\u0060/~\\n\\u0001\\u007F\"");
    }

    #[test]
    fn doubles() {
        assert_eq!(double(12.5), "12.5");
        assert_eq!(double(40.0), "40");
        assert_eq!(double(1e15), "1E+15");
        assert_eq!(double(1e14), "100000000000000");
        assert_eq!(double(0.0001), "0.0001");
        assert_eq!(double(0.00001), "1E-05");
        assert_eq!(double(0.1 + 0.2), "0.30000000000000004");
    }

    #[test]
    fn layout() {
        let v = Json::object().with("A", 1).with("B", Json::Array(vec![])).with("C", vec![5i64, 6]);
        assert_eq!(compact(&v), "{\"A\":1,\"B\":[],\"C\":[5,6]}");
        assert_eq!(indented(&v), "{\r\n  \"A\": 1,\r\n  \"B\": [],\r\n  \"C\": [\r\n    5,\r\n    6\r\n  ]\r\n}");
    }
}
