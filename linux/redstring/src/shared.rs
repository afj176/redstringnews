//! The files in `shared/` (strings, tokens) and the app's own assets, found at run time.
//!
//! Lookup order for the shared folder: `$REDSTRING_SHARED`, then `../share/redstringnews/` next to
//! the binary, then the repository's `shared/` (development builds).

use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static SHARED: OnceLock<PathBuf> = OnceLock::new();
static ASSETS: OnceLock<PathBuf> = OnceLock::new();
static STRINGS: OnceLock<HashMap<String, String>> = OnceLock::new();
static TOKENS: OnceLock<Value> = OnceLock::new();

fn exe_share() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.parent()?.join("share").join("redstringnews"))
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// The shared folder (strings, design, prompts, fixtures).
pub fn shared_dir() -> &'static Path {
    SHARED.get_or_init(|| {
        if let Ok(p) = std::env::var("REDSTRING_SHARED") {
            if !p.is_empty() && Path::new(&p).join("strings").is_dir() {
                return PathBuf::from(p);
            }
        }
        if let Some(p) = exe_share() {
            if p.join("strings").is_dir() {
                return p;
            }
        }
        repo().join("shared")
    })
}

/// The Linux assets folder (banner art, icons, bundled fonts).
pub fn assets_dir() -> &'static Path {
    ASSETS.get_or_init(|| {
        if let Some(p) = exe_share() {
            if p.join("assets").is_dir() {
                return p.join("assets");
            }
        }
        if let Some(p) = shared_dir().parent() {
            if p.join("linux").join("assets").is_dir() {
                return p.join("linux").join("assets");
            }
        }
        repo().join("linux").join("assets")
    })
}

pub fn asset(name: &str) -> PathBuf {
    assets_dir().join(name)
}

pub fn design(name: &str) -> PathBuf {
    shared_dir().join("design").join(name)
}

fn strings() -> &'static HashMap<String, String> {
    STRINGS.get_or_init(|| {
        let path = shared_dir().join("strings").join("en.json");
        let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "{}".into());
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let mut map = HashMap::new();
        if let Value::Object(o) = v {
            for (k, v) in o {
                if let Value::String(s) = v {
                    map.insert(k, s);
                }
            }
        }
        map
    })
}

/// A visible string. Platform keys: `.linux` first, then the plain key, then `.windows`
/// (spec/ui.md 14.14: where only a Windows text exists it is used until confirmed).
pub fn t(key: &str) -> String {
    let s = strings();
    for k in [format!("{key}.linux"), key.to_string(), format!("{key}.windows")] {
        if let Some(v) = s.get(&k) {
            return v.clone();
        }
    }
    key.to_string()
}

/// A visible string with `{name}` placeholders filled in.
pub fn tf(key: &str, args: &[(&str, &str)]) -> String {
    fill(&t(key), args)
}

pub fn fill(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in args {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

/// `.one` when n == 1, else `.other`.
pub fn plural_key(key: &str, n: i64) -> String {
    t(&format!("{key}.{}", if n == 1 { "one" } else { "other" }))
}

pub fn tokens() -> &'static Value {
    TOKENS.get_or_init(|| {
        let text = std::fs::read_to_string(design("tokens.json")).unwrap_or_else(|_| "{}".into());
        serde_json::from_str(&text).unwrap_or(Value::Null)
    })
}

/// A token by JSON pointer, e.g. `/components/button/normal/rest/bg`.
pub fn tok(pointer: &str) -> &'static Value {
    static NULL: Value = Value::Null;
    tokens().pointer(pointer).unwrap_or(&NULL)
}

pub fn tok_str(pointer: &str, fallback: &str) -> String {
    match tok(pointer) {
        Value::String(s) => s.clone(),
        _ => fallback.to_string(),
    }
}

pub fn tok_f(pointer: &str, fallback: f64) -> f64 {
    tok(pointer).as_f64().unwrap_or(fallback)
}

/// A 4-value [left, top, right, bottom] token as a tuple.
pub fn tok_pad(pointer: &str, fallback: [f64; 4]) -> [f64; 4] {
    match tok(pointer) {
        Value::Array(a) if a.len() == 4 => {
            let mut r = [0.0; 4];
            for (i, v) in a.iter().enumerate() {
                r[i] = v.as_f64().unwrap_or(fallback[i]);
            }
            r
        }
        Value::Number(n) => {
            let v = n.as_f64().unwrap_or(0.0);
            [v; 4]
        }
        _ => fallback,
    }
}

/// A font family list for Linux from tokens, with notes like "(bundled)" removed and
/// "A / B" alternatives split.
pub fn font_family(kind: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Value::Array(a) = tok(&format!("/font/family/{kind}/linux")) {
        for v in a {
            if let Value::String(s) = v {
                let s = match s.find('(') {
                    Some(i) => s[..i].trim().to_string(),
                    None => s.trim().to_string(),
                };
                for part in s.split(" / ") {
                    let p = part.trim();
                    if !p.is_empty() && !out.iter().any(|x: &String| x == p) {
                        out.push(p.to_string());
                    }
                }
            }
        }
    }
    out
}
