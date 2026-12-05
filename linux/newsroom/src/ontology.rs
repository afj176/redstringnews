//! The model of the world facts are stated in (`shared/ontology`, `shared/spec/research.md` 6.1):
//! a tree of relations, the wordings that name them, kinds of party and industries
//! (Ontology.cs). Loaded once from the shared folder.

use crate::text::{self, re};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// One relation of the tree: its key, how it reads in a sentence, its parent (`""` at the top)
/// and the older family today's connection finder groups it in.
#[derive(Clone, Debug, PartialEq)]
pub struct Relation {
    pub key: String,
    pub phrase: String,
    pub parent: String,
    pub family: String,
}

/// A kind of party: its key, its base party kind and its sub-kinds.
#[derive(Clone, Debug, PartialEq)]
pub struct Kind {
    pub key: String,
    pub base: String,
    pub subkinds: Vec<String>,
}

struct Loaded {
    relations: Vec<Relation>,
    by_key: HashMap<String, usize>,
    wordings: HashMap<String, Vec<String>>,
    kinds: Vec<Kind>,
    industries: Vec<String>,
}

/// Words that open a wording without changing the relation ("has allegedly paid").
const LEAD: [&str; 29] = [
    "has", "have", "had", "was", "were", "is", "are", "been", "be", "being", "the", "a", "an", "allegedly", "reportedly", "apparently", "also", "later",
    "then", "previously", "formerly", "once", "publicly", "secretly", "quietly", "repeatedly", "personally", "directly", "indirectly",
];

fn json(file: &str) -> serde_json::Value {
    crate::shared::text(&format!("ontology/{file}")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(serde_json::Value::Null)
}

fn s(v: &serde_json::Value, name: &str) -> String {
    v.get(name).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn loaded() -> &'static Loaded {
    static ONTOLOGY: OnceLock<Loaded> = OnceLock::new();
    ONTOLOGY.get_or_init(|| {
        let relations: Vec<Relation> = json("relations.json")
            .get("relations")
            .and_then(|r| r.as_array())
            .map(|a| a.iter().map(|n| Relation { key: s(n, "key"), phrase: s(n, "phrase"), parent: s(n, "parent"), family: s(n, "family") }).collect())
            .unwrap_or_default();
        let mut by_key = HashMap::new();
        for (i, r) in relations.iter().enumerate() {
            by_key.entry(r.key.clone()).or_insert(i);
        }
        let wordings = match json("synonyms.json") {
            serde_json::Value::Object(map) => map
                .into_iter()
                .map(|(k, v)| {
                    let keys = match v {
                        serde_json::Value::Array(a) => a.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect(),
                        serde_json::Value::String(s) => vec![s],
                        other => vec![other.to_string()],
                    };
                    (k, keys)
                })
                .collect(),
            _ => HashMap::new(),
        };
        let kinds = json("kinds.json")
            .get("kinds")
            .and_then(|k| k.as_array())
            .map(|a| {
                a.iter()
                    .map(|n| Kind {
                        key: s(n, "key"),
                        base: s(n, "base"),
                        subkinds: n.get("subkinds").and_then(|x| x.as_array()).map(|x| x.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let industries = json("industries.json")
            .get("industries")
            .and_then(|i| i.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        Loaded { relations, by_key, wordings, kinds, industries }
    })
}

/// Every relation of the tree, in file order.
pub fn relations() -> &'static [Relation] {
    &loaded().relations
}

/// The kinds of party, in file order.
pub fn kinds() -> &'static [Kind] {
    &loaded().kinds
}

/// The industries (nothing reads them yet).
pub fn industries() -> &'static [String] {
    &loaded().industries
}

/// The relation with this key, if any.
pub fn get(key: &str) -> Option<&'static Relation> {
    let o = loaded();
    o.by_key.get(key).map(|&i| &o.relations[i])
}

/// The top-level families: relations with no parent, in file order.
pub fn families() -> Vec<&'static str> {
    relations().iter().filter(|r| r.parent.is_empty()).map(|r| r.key.as_str()).collect()
}

/// The family at the top of a relation's branch; unknown relations are `other`.
pub fn top(key: &str) -> String {
    let Some(mut at) = get(key) else { return "other".into() };
    let mut guard = 0;
    while !at.parent.is_empty() && guard < 16 {
        match get(&at.parent) {
            Some(p) => at = p,
            None => break,
        }
        guard += 1;
    }
    at.key.clone()
}

/// True when the relation is the ancestor itself or sits anywhere beneath it.
pub fn under(key: &str, ancestor: &str) -> bool {
    let mut at = get(key);
    while let Some(r) = at {
        if r.key == ancestor {
            return true;
        }
        at = if r.parent.is_empty() { None } else { get(&r.parent) };
    }
    false
}

/// Lower case, runs of anything but letters and digits as one space, trimmed.
pub fn norm(s: &str) -> String {
    re!(r"[^\p{L}\p{N}]+").replace_all(&text::lower(s), " ").trim().to_string()
}

/// The relation a wording names. A relation key or a known wording wins; then the same with
/// leading auxiliaries and adverbs removed; then the family given with it; then `other`.
/// When a wording names more than one relation, the one in the given family is chosen, else
/// the first.
pub fn map(wording: &str, family: &str) -> String {
    let o = loaded();
    let lead: HashSet<&str> = LEAD.into_iter().collect();
    let mut w = norm(wording);
    let mut pass = 0;
    while pass < 2 && !w.is_empty() {
        let key = w.replace(' ', "_");
        if o.by_key.contains_key(&key) {
            return key;
        }
        if let Some(keys) = o.wordings.get(&w) {
            if let Some(k) = keys.iter().find(|k| top(k) == family).or_else(|| keys.first()) {
                return k.clone();
            }
        }
        let mut words: Vec<&str> = w.split(' ').collect();
        while words.len() > 1 && lead.contains(words[0]) {
            words.remove(0);
        }
        w = words.join(" ");
        pass += 1;
    }
    if get(family).is_some_and(|r| r.parent.is_empty()) { family.to_string() } else { "other".into() }
}

/// The base party kind (person, organization, place, thing, event) of a kind.
pub fn base_of(kind: &str) -> String {
    kinds().iter().find(|k| k.key == kind).map_or_else(|| "thing".into(), |k| k.base.clone())
}

/// A finer kind as `kind` or `kind/sub-kind`, when it is in the kinds file and its base is the
/// party's kind; an unknown sub-kind is dropped, anything else gives "".
pub fn fine(kind_type: &str, party_kind: &str) -> String {
    let lowered = text::lower(kind_type.trim());
    let (first, sub) = match lowered.split_once('/') {
        Some((a, b)) => (a, Some(b)),
        None => (lowered.as_str(), None),
    };
    let Some(kind) = kinds().iter().find(|k| k.key == first.trim()) else { return String::new() };
    if kind.base != party_kind {
        return String::new();
    }
    let sub = sub.map(str::trim).unwrap_or("");
    if !sub.is_empty() && kind.subkinds.iter().any(|s| s == sub) { format!("{}/{sub}", kind.key) } else { kind.key.clone() }
}
