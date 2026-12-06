//! What a llama.cpp build can read, from its own source (Support.cs, `shared/spec/updates.md` 2).

use crate::text::{self, re};
use crate::{Cancel, Result};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

/// Why a llama.cpp build can't read a model: an unknown architecture, tokenizer or pre-tokenizer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Need {
    /// `architecture`, `tokenizer` or `pre-tokenizer`.
    pub kind: String,
    pub name: String,
}

impl std::fmt::Display for Need {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.kind, self.name)
    }
}

fn need(kind: &str, name: &str) -> Need {
    Need { kind: kind.into(), name: name.into() }
}

/// The header facts that decide whether llama.cpp can read a model.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Header {
    pub architecture: String,
    pub tokenizer: String,
    pub pretokenizer: String,
}

impl Header {
    pub fn of(g: &crate::gguf::Gguf) -> Header {
        Header { architecture: g.architecture.clone(), tokenizer: g.tokenizer.clone(), pretokenizer: g.pretokenizer.clone() }
    }

    pub fn new(architecture: &str, tokenizer: &str, pretokenizer: &str) -> Header {
        Header { architecture: architecture.into(), tokenizer: tokenizer.into(), pretokenizer: pretokenizer.into() }
    }
}

impl std::fmt::Display for Header {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}/{}", self.architecture, self.tokenizer, self.pretokenizer)
    }
}

/// The three sorted lists of what a build can read.
#[derive(Clone, Debug, PartialEq)]
pub struct Support {
    pub architectures: Vec<String>,
    pub tokenizers: Vec<String>,
    pub pretokenizers: Vec<String>,
}

/// .NET `StringComparer.Ordinal`: UTF-16 code units.
fn ordinal(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn all(pattern: &regex::Regex, source: &str) -> Vec<String> {
    let mut v: Vec<String> = text::distinct(pattern.captures_iter(source).map(|m| m[1].to_string()));
    v.sort_by(|a, b| ordinal(a, b));
    v
}

/// The three lists, or `None` when any is empty (the files changed shape).
pub fn parse(arch_source: &str, vocab_source: &str) -> Option<Support> {
    let s = Support {
        architectures: all(re!(r#"\{\s*LLM_ARCH_[A-Z0-9_]+\s*,\s*"([^"]+)"\s*\}"#), arch_source),
        tokenizers: all(re!(r#"tokenizer_model\s*==\s*"([^"]+)""#), vocab_source),
        pretokenizers: all(re!(r#"tokenizer_pre\s*==\s*"([^"]+)""#), vocab_source),
    };
    if s.architectures.is_empty() || s.tokenizers.is_empty() || s.pretokenizers.is_empty() { None } else { Some(s) }
}

/// What the build is missing for this header, or `None` when it can read it (or nobody knows).
pub fn check(header: Option<&Header>, support: Option<&Support>) -> Option<Need> {
    let (h, s) = (header?, support?);
    if h.architecture == "audiocpp" {
        return None;
    }
    let has = |list: &[String], x: &str| list.iter().any(|y| y == x);
    if !h.architecture.is_empty() && !has(&s.architectures, &h.architecture) {
        return Some(need("architecture", &h.architecture));
    }
    if !h.tokenizer.is_empty() && !has(&s.tokenizers, &h.tokenizer) {
        return Some(need("tokenizer", &h.tokenizer));
    }
    if h.tokenizer == "gpt2" && !h.pretokenizer.is_empty() && h.pretokenizer != "default" && !has(&s.pretokenizers, &h.pretokenizer) {
        return Some(need("pre-tokenizer", &h.pretokenizer));
    }
    None
}

/// The Need llama.cpp printed while it refused a model (`updates.md` 2.3).
pub fn from_console<S: AsRef<str>>(lines: &[S]) -> Option<Need> {
    let pattern = re!(r"unknown (model architecture|tokenizer|pre-tokenizer type): '([^']*)'");
    for line in lines {
        if let Some(m) = pattern.captures(line.as_ref()) {
            let kind = match &m[1] {
                "model architecture" => "architecture",
                "tokenizer" => "tokenizer",
                _ => "pre-tokenizer",
            };
            return Some(need(kind, &m[2]));
        }
    }
    None
}

/// The console line worth showing when a load fails (`updates.md` 2.3).
pub fn reason<S: AsRef<str>>(lines: &[S]) -> Option<String> {
    let generic = |l: &str| l.contains("exiting due to model loading error") || l.contains("failed to load model");
    let errors: Vec<&str> = lines.iter().map(|l| l.as_ref()).filter(|l| l.contains(" E ") || text::contains_ignore_case(l, "error")).collect();
    errors.iter().find(|l| !generic(l)).or(errors.last()).map(|l| l.to_string())
}

type Slot = Arc<Mutex<Option<Support>>>;
static LOOKUPS: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// A build's support: the cache in `runtime/support`, else read from GitHub. `None` when unknown.
/// Lookups for one tag share one fetch; a failed one is forgotten so the next tries again.
pub fn for_tag(root: &Path, tag: &str, cancel: &Cancel) -> Result<Option<Support>> {
    let slot = LOOKUPS.lock().unwrap_or_else(|e| e.into_inner()).entry(tag.to_string()).or_default().clone();
    let mut held = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = held.as_ref() {
        return Ok(Some(s.clone()));
    }
    cancel.check()?;
    let found = load(root, tag, cancel)?;
    *held = found.clone();
    Ok(found)
}

fn strings(v: &serde_json::Value, key: &str) -> Vec<String> {
    v[key].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn load(root: &Path, tag: &str, cancel: &Cancel) -> Result<Option<Support>> {
    let cache = root.join("runtime").join("support").join(format!("{tag}.json"));
    if let Ok(body) = std::fs::read_to_string(&cache) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
            let s = Support { architectures: strings(&v, "architectures"), tokenizers: strings(&v, "tokenizers"), pretokenizers: strings(&v, "pretokenizers") };
            if !s.architectures.is_empty() && !s.tokenizers.is_empty() && !s.pretokenizers.is_empty() {
                return Ok(Some(s));
            }
        }
    }
    let raw = |path: &str| format!("https://raw.githubusercontent.com/ggml-org/llama.cpp/{tag}/{path}");
    let fetch = |url: String| crate::updates::text(&url, cancel);
    let (arch, vocab) = match (fetch(raw("src/llama-arch.cpp")), fetch(raw("src/llama-vocab.cpp"))) {
        (Ok(a), Ok(v)) => (a, v),
        (Err(crate::Error::Cancelled), _) | (_, Err(crate::Error::Cancelled)) => return Err(crate::Error::Cancelled),
        _ => return Ok(None),
    };
    let Some(parsed) = parse(&arch, &vocab) else { return Ok(None) };
    let json = serde_json::json!({"architectures": parsed.architectures, "tokenizers": parsed.tokenizers, "pretokenizers": parsed.pretokenizers});
    if let Some(dir) = cache.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&cache, serde_json::to_string(&json).unwrap_or_default());
    Ok(Some(parsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons() {
        let lines = ["a E b: error loading", "exiting due to model loading error"];
        assert_eq!(reason(&lines).as_deref(), Some("a E b: error loading"));
        let generic = ["x E failed to load model", "y E exiting due to model loading error"];
        assert_eq!(reason(&generic).as_deref(), Some("y E exiting due to model loading error"));
        assert_eq!(reason::<&str>(&[]), None);
    }
}
