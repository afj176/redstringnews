//! The pattern engine (Patterns.cs, `shared/spec/patterns.md`): connections written as data in
//! `shared/patterns`, matched exhaustively against sourced facts. Every platform runs the same
//! patterns the same way.

use crate::connections::{self, Graph};
use crate::desk::Desk;
use crate::memory::{Fact, Link};
use crate::text::re;
use crate::{Error, Result};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// One slot of a pattern's `match`: it takes one fact.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub as_: String,
    pub relation: Vec<String>,
    pub subject: String,
    pub object: String,
    pub party: bool,
}

/// One test of a pattern's `where`.
#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    /// `a before b`
    Before(String, String),
    /// `within(a, b, n)`
    Within(String, String, f64),
    /// `circle(r) has x`
    Circle(String, String),
    /// `s.relation is k`
    Relation(String, String),
    /// `s has party`
    Party(String),
    /// `{"any": [[…], […]]}`
    Any(Vec<Vec<Test>>),
    /// `{"not": […]}`
    Not(Vec<Test>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub id: String,
    pub name: String,
    pub title: String,
    pub why: String,
    pub strength: f64,
    pub dated: bool,
    pub match_: Vec<Slot>,
    pub where_: Vec<Test>,
    pub operator: String,
    /// Every field the language does not know: an operator's parameters.
    pub params: Map<String, Value>,
    pub fixture: String,
}

/// One pattern file: links of one kind, with a limit and an order.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub kind: String,
    pub limit: usize,
    pub order: String,
    pub patterns: Vec<Pattern>,
}

/// What a case gives the engine: the facts, its parties, and how to describe sources.
pub struct Context<'a> {
    pub graph: Graph,
    /// The case's parties (its facts', then its board's), in order.
    pub actors: Vec<i64>,
    actor_set: HashSet<i64>,
    pub ends: Vec<i64>,
    pub case_sources: HashSet<i64>,
    pub titles: HashMap<i64, String>,
    pub case_of: HashMap<i64, String>,
    pub in_case: Vec<Fact>,
    pub desk: Option<&'a Desk>,
    /// What breakers weigh links by; without it links are not judged (pattern fixtures).
    pub evidence: Option<crate::breakers::Evidence<'a>>,
    circles: RefCell<HashMap<i64, HashSet<i64>>>,
}

impl<'a> Context<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        graph: Graph,
        actors: Vec<i64>,
        ends: Vec<i64>,
        case_sources: HashSet<i64>,
        titles: HashMap<i64, String>,
        case_of: HashMap<i64, String>,
        in_case: Vec<Fact>,
        desk: Option<&'a Desk>,
    ) -> Context<'a> {
        let actor_set = actors.iter().copied().collect();
        Context { graph, actors, actor_set, ends, case_sources, titles, case_of, in_case, desk, evidence: None, circles: RefCell::new(HashMap::new()) }
    }

    fn in_circle(&self, actor: i64, party: i64) -> bool {
        let mut circles = self.circles.borrow_mut();
        circles.entry(actor).or_insert_with(|| connections::circle(&self.graph, actor)).contains(&party)
    }
}

/// The sets of `shared/patterns/index.json`, in order, loaded once. A file the engine cannot
/// read is an error.
pub fn sets() -> Result<&'static [Set]> {
    static SETS: OnceLock<std::result::Result<Vec<Set>, String>> = OnceLock::new();
    SETS.get_or_init(|| load().map_err(|e| e.to_string())).as_deref().map_err(|e| Error::InvalidData(e.clone()))
}

fn load() -> Result<Vec<Set>> {
    let index = json("index.json")?;
    let files = index.get("files").and_then(Value::as_array).ok_or_else(|| Error::InvalidData("patterns/index.json has no files".into()))?;
    files.iter().map(|f| read_set(&json(f.as_str().unwrap_or(""))?)).collect()
}

fn json(file: &str) -> Result<Value> {
    let text = crate::shared::text(&format!("patterns/{file}")).map_err(|_| Error::InvalidData(format!("Missing pattern file {file}")))?;
    Ok(serde_json::from_str(&text)?)
}

fn str_of(v: &Value, key: &str) -> String {
    match v.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// One pattern file, parsed.
pub fn read_set(file: &Value) -> Result<Set> {
    let limit = file.get("limit").and_then(Value::as_u64).ok_or_else(|| Error::InvalidData("A pattern set has no limit".into()))?;
    let patterns = file.get("patterns").and_then(Value::as_array).ok_or_else(|| Error::InvalidData("A pattern set has no patterns".into()))?;
    Ok(Set { kind: str_of(file, "kind"), limit: limit as usize, order: str_of(file, "order"), patterns: patterns.iter().map(read_pattern).collect::<Result<_>>()? })
}

const KNOWN: [&str; 10] = ["id", "name", "title", "why", "strength", "dated", "match", "where", "operator", "fixture"];

fn read_pattern(p: &Value) -> Result<Pattern> {
    let obj = p.as_object().ok_or_else(|| Error::InvalidData("A pattern is not an object".into()))?;
    let params: Map<String, Value> = obj.iter().filter(|(k, _)| !KNOWN.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut match_ = Vec::new();
    for s in p.get("match").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
        let relation = s
            .get("relation")
            .and_then(Value::as_array)
            .ok_or_else(|| Error::InvalidData(format!("A slot of {} has no relation", str_of(p, "id"))))?
            .iter()
            .map(|r| r.as_str().map_or_else(|| r.to_string(), str::to_string))
            .collect();
        match_.push(Slot {
            as_: str_of(s, "as"),
            relation,
            subject: str_of(s, "subject"),
            object: str_of(s, "object"),
            party: s.get("party").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    let where_ = p.get("where").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]).iter().map(read_test).collect::<Result<Vec<_>>>()?;
    let pattern = Pattern {
        id: str_of(p, "id"),
        name: str_of(p, "name"),
        title: str_of(p, "title"),
        why: str_of(p, "why"),
        strength: p.get("strength").and_then(Value::as_f64).unwrap_or(1.0),
        dated: p.get("dated").and_then(Value::as_bool).unwrap_or(false),
        match_,
        where_,
        operator: str_of(p, "operator"),
        params,
        fixture: str_of(p, "fixture"),
    };
    // A test naming a slot the pattern does not have cannot be read either.
    let slots: HashSet<&str> = pattern.match_.iter().map(|s| s.as_.as_str()).collect();
    if !pattern.where_.iter().all(|t| names_ok(t, &slots)) {
        return Err(Error::InvalidData(format!("A test of {} names a slot it does not have", pattern.id)));
    }
    Ok(pattern)
}

fn names_ok(t: &Test, slots: &HashSet<&str>) -> bool {
    let slot_of = |x: &str| match x.split_once('.') {
        Some((s, _)) => slots.contains(s),
        None => true,
    };
    match t {
        Test::Before(a, b) | Test::Within(a, b, _) => slots.contains(a.as_str()) && slots.contains(b.as_str()),
        Test::Circle(_, x) => slot_of(x),
        Test::Relation(s, _) | Test::Party(s) => slots.contains(s.as_str()),
        Test::Any(groups) => groups.iter().flatten().all(|x| names_ok(x, slots)),
        Test::Not(list) => list.iter().all(|x| names_ok(x, slots)),
    }
}

/// One entry of `where`, parsed.
pub fn read_test(node: &Value) -> Result<Test> {
    if let Value::Object(group) = node {
        if let Some(Value::Array(any)) = group.get("any") {
            let lists = any
                .iter()
                .map(|l| l.as_array().ok_or_else(|| Error::InvalidData(format!("Unknown test group {node}")))?.iter().map(read_test).collect::<Result<Vec<_>>>())
                .collect::<Result<Vec<_>>>()?;
            return Ok(Test::Any(lists));
        }
        if let Some(Value::Array(not)) = group.get("not") {
            return Ok(Test::Not(not.iter().map(read_test).collect::<Result<_>>()?));
        }
        return Err(Error::InvalidData(format!("Unknown test group {node}")));
    }
    let s = node.as_str().map_or_else(|| node.to_string(), str::to_string);
    let g = |c: &regex::Captures, i: usize| c.get(i).map_or(String::new(), |m| m.as_str().to_string());
    if let Some(c) = re!(r"^(\w+) before (\w+)$").captures(&s) {
        return Ok(Test::Before(g(&c, 1), g(&c, 2)));
    }
    if let Some(c) = re!(r"^within\((\w+), (\w+), ([0-9]+(?:\.[0-9]+)?)\)$").captures(&s) {
        let n = g(&c, 3).parse::<f64>().map_err(|_| Error::InvalidData(format!("Unknown test {s}")))?;
        return Ok(Test::Within(g(&c, 1), g(&c, 2), n));
    }
    if let Some(c) = re!(r"^circle\((\w+)\) has (\w+(?:\.(?:subject|object))?)$").captures(&s) {
        return Ok(Test::Circle(g(&c, 1), g(&c, 2)));
    }
    if let Some(c) = re!(r"^(\w+)\.relation is (\w+)$").captures(&s) {
        return Ok(Test::Relation(g(&c, 1), g(&c, 2)));
    }
    if let Some(c) = re!(r"^(\w+) has party$").captures(&s) {
        return Ok(Test::Party(g(&c, 1)));
    }
    Err(Error::InvalidData(format!("Unknown test {s}")))
}

/// Every link a set makes for the context: in pattern order, each signature once, weighed by
/// the breakers when there is evidence, then ordered and limited.
pub fn run_set(set: &Set, c: &Context) -> Result<Vec<Link>> {
    let mut seen = HashSet::new();
    let mut links = Vec::new();
    for p in &set.patterns {
        links.extend(run(set, p, c)?.into_iter().map(|l| Link { pattern: p.id.clone(), ..l }).filter(|l| seen.insert(l.signature.clone())));
    }
    if let Some(e) = &c.evidence {
        links = crate::breakers::judge(links, c, e)?;
    }
    if set.order == "score" {
        links.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.signature.cmp(&b.signature)));
    }
    links.truncate(set.limit);
    Ok(links)
}

/// Every link one pattern makes for the context, in the order it finds them.
pub fn run(set: &Set, p: &Pattern, c: &Context) -> Result<Vec<Link>> {
    match p.operator.as_str() {
        "chain" => Ok(connections::chains(&c.graph, &c.ends, &c.case_sources, &c.titles, param_int(p, "depth", 4), param_int(p, "hub", 60))),
        "elsewhere" => Ok(connections::elsewhere(&c.graph, &c.actors, &c.case_sources, &c.titles, &c.case_of)),
        "similar" => match c.desk {
            None => Ok(Vec::new()),
            Some(desk) => connections::similar(desk, &c.in_case, &c.case_sources, &c.titles, &c.case_of, param_f64(p, "distance", 0.2)),
        },
        "" => Ok(matches(set, p, c)),
        other => Err(Error::InvalidData(format!("Unknown operator {other}"))),
    }
}

fn param_int(p: &Pattern, key: &str, fallback: i32) -> i32 {
    p.params.get(key).and_then(Value::as_i64).map_or(fallback, |v| v as i32)
}

fn param_f64(p: &Pattern, key: &str, fallback: f64) -> f64 {
    p.params.get(key).and_then(Value::as_f64).unwrap_or(fallback)
}

fn fits(relation: &str, entries: &[String]) -> bool {
    entries.iter().any(|e| {
        e == "any"
            || e == relation
            || e.strip_prefix("family:").is_some_and(|x| crate::facts::family(relation) == x)
            || e.strip_prefix("under:").is_some_and(|x| crate::ontology::under(relation, x))
    })
}

struct State<'p> {
    slots: Vec<Fact>,
    roles: HashMap<String, i64>,
    names: HashMap<&'p str, usize>,
}

fn matches(set: &Set, p: &Pattern, c: &Context) -> Vec<Link> {
    let candidates: Vec<Vec<&Fact>> = p
        .match_
        .iter()
        .enumerate()
        .map(|(i, s)| {
            c.graph
                .facts
                .iter()
                .filter(|f| {
                    fits(&f.relation, &s.relation)
                        && ((!s.party && s.object.is_empty()) || f.object > 0)
                        && (!p.dated || crate::text::len16(&f.date) >= 4)
                        && (i > 0 || c.actor_set.contains(&f.subject) || c.actor_set.contains(&f.object))
                })
                .collect()
        })
        .collect();
    let mut names = HashMap::new();
    for (i, s) in p.match_.iter().enumerate() {
        names.insert(s.as_.as_str(), i);
    }
    let mut state = State { slots: Vec::with_capacity(p.match_.len()), roles: HashMap::new(), names };
    let mut links = Vec::new();
    bind(0, set, p, c, &candidates, &mut state, &mut links);
    links
}

fn bind(i: usize, set: &Set, p: &Pattern, c: &Context, candidates: &[Vec<&Fact>], st: &mut State, links: &mut Vec<Link>) {
    if i == p.match_.len() {
        if p.where_.iter().all(|t| passes(t, st, c)) {
            links.push(make(set, p, st, c));
        }
        return;
    }
    let slot = &p.match_[i];
    for &f in &candidates[i] {
        if st.slots.iter().any(|x| x.id == f.id) {
            continue;
        }
        let mut bound: Vec<String> = Vec::new();
        let mut role = |st: &mut State, role: &str, party: i64| -> bool {
            if role.is_empty() {
                return true;
            }
            if let Some(&had) = st.roles.get(role) {
                return had == party;
            }
            st.roles.insert(role.to_string(), party);
            bound.push(role.to_string());
            true
        };
        if role(st, &slot.subject, f.subject) && role(st, &slot.object, f.object) {
            st.slots.push(f.clone());
            bind(i + 1, set, p, c, candidates, st, links);
            st.slots.pop();
        }
        for r in bound {
            st.roles.remove(&r);
        }
    }
}

fn slot<'s>(st: &'s State, name: &str) -> &'s Fact {
    &st.slots[st.names[name]]
}

fn party(x: &str, st: &State) -> i64 {
    match x.split_once('.') {
        None => st.roles.get(x).copied().unwrap_or(0),
        Some((s, part)) => {
            let f = slot(st, s);
            if part == "subject" { f.subject } else { f.object }
        }
    }
}

fn passes(t: &Test, st: &State, c: &Context) -> bool {
    match t {
        Test::Before(a, b) => connections::before(&slot(st, a).date, &slot(st, b).date),
        Test::Within(a, b, n) => connections::years(&slot(st, a).date, &slot(st, b).date) <= *n,
        Test::Circle(r, x) => st.roles.get(r).is_some_and(|&r| c.in_circle(r, party(x, st))),
        Test::Relation(s, k) => slot(st, s).relation == *k,
        Test::Party(s) => slot(st, s).object > 0,
        Test::Any(groups) => groups.iter().any(|g| g.iter().all(|x| passes(x, st, c))),
        Test::Not(list) => !list.iter().all(|x| passes(x, st, c)),
    }
}

fn fill(template: &str, st: &State, c: &Context) -> String {
    re!(r"\{(\w+)(?:\.(\w+))?\}")
        .replace_all(template, |m: &regex::Captures| {
            let whole = m[0].to_string();
            let name = &m[1];
            let Some(part) = m.get(2) else {
                return match st.roles.get(name) {
                    Some(id) => c.graph.names.get(id).cloned().unwrap_or_default(),
                    None => whole,
                };
            };
            let Some(&i) = st.names.get(name) else { return whole };
            let f = &st.slots[i];
            match part.as_str() {
                "subject" => f.subject_name.clone(),
                "object" => f.object_name.clone(),
                "target" => f.target().to_string(),
                "phrase" => crate::facts::phrase(&f.relation),
                "date" => f.date.clone(),
                _ => whole,
            }
        })
        .into_owned()
}

fn make(set: &Set, p: &Pattern, st: &State, c: &Context) -> Link {
    let slots = &st.slots;
    let first = &slots[0];
    let last = &slots[slots.len() - 1];
    let sources = crate::text::distinct(slots.iter().map(|f| f.source)).len();
    let spread = if sources == slots.len() && slots.len() > 1 { 1.3 } else { 1.0 };
    // Left to right, as on Windows: ((1 / (1 + years)) * sources) * rarity * strength.
    let score = 1.0 / (1.0 + connections::years(&first.date, &last.date)) * spread * c.graph.rarity(first.subject) * p.strength;
    let mut ids: Vec<i64> = slots.iter().map(|f| f.id).collect();
    ids.sort();
    let detail = std::iter::once(fill(&p.why, st, c)).chain(slots.iter().map(|f| connections::line(f, &c.titles))).collect::<Vec<_>>().join("\n");
    Link {
        id: 0,
        case: 0,
        kind: set.kind.clone(),
        signature: format!("{}:{}:{}", set.kind, p.name, ids.iter().map(i64::to_string).collect::<Vec<_>>().join("-")),
        title: fill(&p.title, st, c),
        detail,
        facts: slots.iter().map(|f| f.id).collect(),
        score: connections::round3(score),
        status: "new".into(),
        ..Link::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_tests_stop_loading() {
        let set = |test: Value| {
            read_set(&serde_json::json!({
                "kind": "timing", "limit": 10, "order": "score",
                "patterns": [{ "id": "x", "name": "x", "match": [{ "as": "a", "relation": ["any"] }, { "as": "b", "relation": ["any"] }], "where": [test] }]
            }))
        };
        assert!(set(Value::from("a before b")).is_ok());
        assert!(set(Value::from("within(a, b, 4)")).is_ok());
        assert!(set(serde_json::json!({ "not": ["a has party"] })).is_ok());
        assert!(matches!(set(Value::from("a precedes b")), Err(Error::InvalidData(_))));
        assert!(matches!(set(Value::from("within(a,b,4)")), Err(Error::InvalidData(_))));
        assert!(matches!(set(Value::from("a before z")), Err(Error::InvalidData(_))));
        assert!(matches!(set(serde_json::json!({ "all": [] })), Err(Error::InvalidData(_))));
    }

    #[test]
    fn shared_patterns_load() {
        let sets = sets().unwrap();
        assert_eq!(sets.iter().map(|s| s.kind.as_str()).collect::<Vec<_>>(), ["chain", "timing", "elsewhere", "similar"]);
        assert_eq!(sets[1].patterns.len(), 4);
    }
}
