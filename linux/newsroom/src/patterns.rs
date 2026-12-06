//! The pattern engine (Patterns.cs, `shared/spec/patterns.md`): connections written as data in
//! `shared/patterns`, matched exhaustively against sourced facts. Every platform runs the same
//! patterns the same way.

use crate::connections::{self, Graph};
use crate::desk::Desk;
use crate::memory::{Fact, Link};
use crate::text::re;
use crate::{Error, Result};
use regex::Regex;
use serde_json::{Map, Value};
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{LazyLock, OnceLock};

/// One slot of a pattern's `match`: it takes one fact (or, when absent, must find none).
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub as_: String,
    pub relation: Vec<String>,
    pub subject: String,
    pub object: String,
    pub party: bool,
    pub absent: bool,
    pub either: bool,
}

/// One test of a pattern's `where`: an operation with its arguments, or a group (`any`, `not`).
#[derive(Clone, Debug, PartialEq)]
pub struct Test {
    pub op: String,
    pub args: Vec<String>,
    pub n: f64,
    pub groups: Vec<Vec<Test>>,
    /// The arguments that must name slots of the pattern.
    slot_args: Vec<String>,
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
    /// Roles whose parties make the link's signature (empty: its facts do).
    pub key: Vec<String>,
}

/// One pattern file: links of one kind, with a limit and an order.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub kind: String,
    pub limit: usize,
    pub order: String,
    pub patterns: Vec<Pattern>,
}

/// A breaker written as data (breakers.md 6): a search run for each link, fact, pair or party.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub pattern: Pattern,
    pub each: String,
    pub kinds: Vec<String>,
    pub prefixes: Vec<String>,
    pub none: bool,
    /// Pattern id prefixes the rule never runs on.
    pub except: Vec<String>,
}

const LINK_SLOTS: [&str; 9] = ["l1", "l2", "l3", "l4", "l5", "l6", "l7", "l8", "l9"];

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
    /// The parties on the case's board.
    pub board: HashSet<i64>,
    /// What breakers weigh links by; without it links are not judged (pattern fixtures).
    pub evidence: Option<crate::breakers::Evidence<'a>>,
    /// A party's finer kind (`actors.fine`); "" when unknown.
    pub fine: Box<dyn Fn(i64) -> String + 'a>,
    /// Sources a fixture names (patterns.md 8); on a desk, sources are read from it.
    pub sources: HashMap<i64, crate::desk::Article>,
    source_kinds: RefCell<HashMap<i64, &'static str>>,
    /// The breakers links are weighed by: the library's, then the domain packs' (packs.md 4);
    /// `None` for the library's alone.
    pub breaker_set: Option<Vec<crate::breakers::Breaker>>,
    /// The pictures pinned to parties (patterns.md 7.2): a fixture's `pictures`, else the desk's board pictures.
    portraits: OnceCell<Vec<crate::traces::Portrait>>,
    /// For each source, the known misspellings it contains (patterns.md 7.2).
    misspelt: OnceCell<HashMap<i64, Vec<String>>>,
    circles: RefCell<HashMap<i64, Rc<HashSet<i64>>>>,
    wide: RefCell<HashMap<(i64, String), Rc<HashSet<i64>>>>,
    kinds: OnceCell<HashMap<i64, String>>,
    touching: OnceCell<HashMap<i64, Vec<usize>>>,
    by_relation: OnceCell<HashMap<String, Vec<usize>>>,
    subjects: OnceCell<HashMap<(String, String), usize>>,
    /// What measures keep for the rest of the search (the case network, its groups).
    pub cache: RefCell<HashMap<String, Rc<dyn std::any::Any>>>,
    /// The fact ids of every link earlier sets made: shapes inside one of them are not shown again.
    pub taken: RefCell<Vec<HashSet<i64>>>,
    /// Each pattern's plan, by the pattern's address and the roles it is given.
    plans: RefCell<HashMap<(usize, String), Rc<Plan>>>,
    /// Each rule's pattern with the slots it is given, by the rule's address, link facts and given slots.
    layouts: RefCell<HashMap<(usize, String), Rc<Pattern>>>,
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
        Context {
            graph,
            actors,
            actor_set,
            ends,
            case_sources,
            titles,
            case_of,
            in_case,
            desk,
            board: HashSet::new(),
            evidence: None,
            fine: Box::new(|_| String::new()),
            sources: HashMap::new(),
            source_kinds: RefCell::new(HashMap::new()),
            breaker_set: None,
            portraits: OnceCell::new(),
            misspelt: OnceCell::new(),
            circles: RefCell::new(HashMap::new()),
            wide: RefCell::new(HashMap::new()),
            kinds: OnceCell::new(),
            touching: OnceCell::new(),
            by_relation: OnceCell::new(),
            subjects: OnceCell::new(),
            cache: RefCell::new(HashMap::new()),
            taken: RefCell::new(Vec::new()),
            plans: RefCell::new(HashMap::new()),
            layouts: RefCell::new(HashMap::new()),
        }
    }

    /// True when the party is one of the case's.
    pub fn is_actor(&self, id: i64) -> bool {
        self.actor_set.contains(&id)
    }

    /// Usable facts whose relation fits one of the entries, in fact order.
    pub fn with_relation(&self, entries: &[String]) -> Vec<&Fact> {
        if entries.iter().any(|e| e == "any") {
            return self.graph.facts.iter().collect();
        }
        let by = self.by_relation.get_or_init(|| {
            let mut map: HashMap<String, Vec<usize>> = HashMap::new();
            for (i, f) in self.graph.facts.iter().enumerate() {
                map.entry(f.relation.clone()).or_default().push(i);
            }
            map
        });
        let mut at: Vec<usize> = by.iter().filter(|(r, _)| fits(r, entries)).flat_map(|(_, l)| l.iter().copied()).collect();
        at.sort_unstable();
        at.into_iter().map(|i| &self.graph.facts[i]).collect()
    }

    /// How many distinct parties are the subject of a usable fact with this subject kind and,
    /// unless `relation` is "", this relation.
    pub fn subjects(&self, kind: &str, relation: &str) -> usize {
        let map = self.subjects.get_or_init(|| {
            let mut sets: HashMap<(String, String), HashSet<i64>> = HashMap::new();
            for f in &self.graph.facts {
                sets.entry((f.subject_kind.clone(), String::new())).or_default().insert(f.subject);
                sets.entry((f.subject_kind.clone(), f.relation.clone())).or_default().insert(f.subject);
            }
            sets.into_iter().map(|(k, v)| (k, v.len())).collect()
        });
        map.get(&(kind.to_string(), relation.to_string())).copied().unwrap_or(0)
    }

    /// Usable facts naming any of the parties, each once, in fact order.
    pub fn touching_any(&self, parties: &HashSet<i64>) -> Vec<&Fact> {
        let mut at: Vec<usize> = parties.iter().flat_map(|&p| self.touching_at(p).iter().copied()).collect();
        if parties.len() > 1 {
            at.sort_unstable();
            at.dedup();
        }
        at.into_iter().map(|i| &self.graph.facts[i]).collect()
    }

    /// A party's finer kind; "" when unknown.
    pub fn fine(&self, id: i64) -> String {
        (self.fine)(id)
    }

    /// A source's kind (`source_kinds::of`); a source not known is read with an empty URL and date.
    pub fn source_kind(&self, id: i64) -> &'static str {
        if let Some(k) = self.source_kinds.borrow().get(&id) {
            return k;
        }
        let article = self.sources.get(&id).cloned().or_else(|| self.desk.and_then(|d| d.article_by_id(id).ok().flatten())).unwrap_or(crate::desk::Article {
            id,
            title: String::new(),
            url: String::new(),
            body: String::new(),
            date: String::new(),
            ..Default::default()
        });
        let k = crate::holdings::source_kinds::of(&article);
        self.source_kinds.borrow_mut().insert(id, k);
        k
    }

    /// A source as a fixture names it or the desk keeps it; `None` when neither knows it.
    pub fn article_of(&self, id: i64) -> Option<crate::desk::Article> {
        self.sources.get(&id).cloned().or_else(|| self.desk.and_then(|d| d.article_by_id(id).ok().flatten()))
    }

    /// The pictures pinned to parties (patterns.md 7.2): those set, else the desk's board pictures, else none.
    pub fn portraits(&self) -> &[crate::traces::Portrait] {
        self.portraits.get_or_init(|| self.desk.and_then(|d| d.portraits().ok()).unwrap_or_default())
    }

    /// Sets the pictures pinned to parties (a fixture's `pictures`).
    pub fn set_portraits(&mut self, portraits: Vec<crate::traces::Portrait>) {
        self.portraits = OnceCell::from(portraits);
    }

    /// For each source, the known misspellings it contains (patterns.md 7.2): kept by the desk, else
    /// read from the fixture's sources.
    pub fn misspelt(&self) -> &HashMap<i64, Vec<String>> {
        self.misspelt.get_or_init(|| match self.desk {
            Some(d) => d.misspelt().unwrap_or_default(),
            None => self.sources.values().map(|s| (s.id, crate::ontology::misspelt(&format!("{}\n{}", s.title, s.body)))).collect(),
        })
    }

    /// A party's circle ([`connections::circle`]), worked out once.
    pub fn circle(&self, actor: i64) -> Rc<HashSet<i64>> {
        self.circles.borrow_mut().entry(actor).or_insert_with(|| Rc::new(connections::circle(&self.graph, actor))).clone()
    }

    /// The time-aware circle of patterns.md 4.2, at a date.
    pub fn circle_at(&self, actor: i64, date: &str) -> Rc<HashSet<i64>> {
        self.wide
            .borrow_mut()
            .entry((actor, date.to_string()))
            .or_insert_with(|| Rc::new(connections::wide_circle(&self.graph, actor, date)))
            .clone()
    }

    /// A party's kind, from the first usable fact that names it.
    pub fn kind(&self, party: i64) -> &str {
        let kinds = self.kinds.get_or_init(|| {
            let mut kinds = HashMap::new();
            for f in &self.graph.facts {
                kinds.entry(f.subject).or_insert_with(|| f.subject_kind.clone());
                if f.object > 0 {
                    kinds.entry(f.object).or_insert_with(|| f.object_kind.clone());
                }
            }
            kinds
        });
        kinds.get(&party).map_or("", String::as_str)
    }

    /// Usable facts naming the party as subject or object, in fact order.
    pub fn touching(&self, party: i64) -> impl Iterator<Item = &Fact> {
        self.touching_at(party).iter().map(|&i| &self.graph.facts[i])
    }

    /// The indexes of [`Context::touching`] in the usable facts.
    pub(crate) fn touching_at(&self, party: i64) -> &[usize] {
        let touching = self.touching.get_or_init(|| {
            let mut map: HashMap<i64, Vec<usize>> = HashMap::new();
            for (i, f) in self.graph.facts.iter().enumerate() {
                map.entry(f.subject).or_default().push(i);
                if f.object > 0 && f.object != f.subject {
                    map.entry(f.object).or_default().push(i);
                }
            }
            map
        });
        touching.get(&party).map(Vec::as_slice).unwrap_or(&[])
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

fn strings_of(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect())
        .unwrap_or_default()
}

/// One pattern file, parsed.
pub fn read_set(file: &Value) -> Result<Set> {
    let limit = file.get("limit").and_then(Value::as_u64).ok_or_else(|| Error::InvalidData("A pattern set has no limit".into()))?;
    let patterns = file.get("patterns").and_then(Value::as_array).ok_or_else(|| Error::InvalidData("A pattern set has no patterns".into()))?;
    Ok(Set {
        kind: str_of(file, "kind"),
        limit: limit as usize,
        order: str_of(file, "order"),
        patterns: patterns.iter().map(|p| read_pattern(p, &HashSet::new())).collect::<Result<_>>()?,
    })
}

/// A breaker rule (breakers.md 6), parsed.
pub fn read_rule(o: &Value) -> Result<Rule> {
    let id = str_of(o, "id");
    let each = str_of(o, "each");
    if !matches!(each.as_str(), "link" | "fact" | "pair" | "party") {
        return Err(Error::InvalidData(format!("Unknown each {each} in {id}")));
    }
    let mut preset: HashSet<String> = LINK_SLOTS.iter().map(|s| s.to_string()).collect();
    if each == "fact" || each == "pair" {
        preset.insert("f".into());
    }
    if each == "pair" {
        preset.insert("f2".into());
    }
    let pattern = read_pattern(
        &serde_json::json!({
            "id": id,
            "match": o.get("match").cloned().unwrap_or(Value::Array(Vec::new())),
            "where": o.get("where").cloned().unwrap_or(Value::Array(Vec::new())),
        }),
        &preset,
    )?;
    if pattern.match_.iter().any(|m| preset.contains(&m.as_)) {
        return Err(Error::InvalidData(format!("A rule slot takes a given name in {id}")));
    }
    Ok(Rule { pattern, each, kinds: strings_of(o, "kinds"), prefixes: strings_of(o, "patterns"), none: o.get("none").and_then(Value::as_bool).unwrap_or(false), except: strings_of(o, "except") })
}

const KNOWN: [&str; 11] = ["id", "name", "title", "why", "strength", "dated", "match", "where", "operator", "fixture", "key"];

/// The newsroom's own patterns (generate.md 3): a set run before the library.
pub fn named(patterns: &[Value]) -> Result<Set> {
    Ok(Set { kind: "chain".into(), limit: 10, order: "score".into(), patterns: patterns.iter().map(|p| read_pattern(p, &HashSet::new())).collect::<Result<_>>()? })
}

/// A link's facts as a pattern an editor names (generate.md 3): one slot per fact in order with
/// its relation, parties as roles in order of first appearance with their kinds, and every
/// order between two facts that is certain. `None` when the name has no letters or digits.
pub fn generalise(name: &str, facts: &[Fact]) -> Option<Value> {
    let clean = name.replace(['{', '}'], "");
    let clean = clean.trim();
    let slug = re!("[^a-z0-9]+").replace_all(&crate::text::lower(clean), "-").trim_matches('-').to_string();
    if slug.is_empty() || facts.is_empty() {
        return None;
    }
    let mut roles: Vec<(i64, String)> = Vec::new();
    let mut role = |id: i64, kind: &str| -> String {
        let i = match roles.iter().position(|r| r.0 == id) {
            Some(i) => i,
            None => {
                roles.push((id, kind.to_string()));
                roles.len() - 1
            }
        };
        format!("p{}", i + 1)
    };
    let mut match_ = Vec::new();
    for (i, f) in facts.iter().enumerate() {
        let mut slot = Map::new();
        slot.insert("as".into(), Value::from(format!("a{}", i + 1)));
        slot.insert("relation".into(), Value::from(vec![f.relation.clone()]));
        slot.insert("subject".into(), Value::from(role(f.subject, &f.subject_kind)));
        if f.object > 0 {
            slot.insert("object".into(), Value::from(role(f.object, &f.object_kind)));
        }
        match_.push(Value::Object(slot));
    }
    let mut where_ = Vec::new();
    for (i, r) in roles.iter().enumerate() {
        if re!(r"^\w+$").is_match(&r.1) {
            where_.push(Value::from(format!("kind(p{}) is {}", i + 1, r.1)));
        }
    }
    for i in 0..facts.len() {
        for j in i + 1..facts.len() {
            if connections::before(&facts[i].date, &facts[j].date) {
                where_.push(Value::from(format!("a{} before a{}", i + 1, j + 1)));
            } else if connections::before(&facts[j].date, &facts[i].date) {
                where_.push(Value::from(format!("a{} before a{}", j + 1, i + 1)));
            }
        }
    }
    let title = (0..facts.len()).map(|i| format!("{{a{n}.subject}} {{a{n}.phrase}} {{a{n}.target}}", n = i + 1)).collect::<Vec<_>>().join("; ");
    Some(serde_json::json!({
        "id": format!("named.{slug}"),
        "name": format!("named.{slug}"),
        "title": format!("{clean}: {title}"),
        "why": format!("A shape an editor named “{clean}”. Like every lead, it is a reason to look, not a finding."),
        "strength": 1.0,
        "dated": facts.iter().all(|f| crate::text::len16(&f.date) >= 4),
        "match": match_,
        "where": where_,
    }))
}

/// Reads a pattern; `preset` names slots a breaker rule is given (breakers.md 6).
fn read_pattern(p: &Value, preset: &HashSet<String>) -> Result<Pattern> {
    let obj = p.as_object().ok_or_else(|| Error::InvalidData("A pattern is not an object".into()))?;
    let id = str_of(p, "id");
    let params: Map<String, Value> = obj.iter().filter(|(k, _)| !KNOWN.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut match_ = Vec::new();
    for s in p.get("match").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
        let relation = s
            .get("relation")
            .and_then(Value::as_array)
            .ok_or_else(|| Error::InvalidData(format!("A slot of {id} has no relation")))?
            .iter()
            .map(|r| r.as_str().map_or_else(|| r.to_string(), str::to_string))
            .collect();
        let flag = |key: &str| s.get(key).and_then(Value::as_bool).unwrap_or(false);
        match_.push(Slot {
            as_: str_of(s, "as"),
            relation,
            subject: str_of(s, "subject"),
            object: str_of(s, "object"),
            party: flag("party"),
            absent: flag("absent"),
            either: flag("either"),
        });
    }
    let where_ = p.get("where").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]).iter().map(read_test).collect::<Result<Vec<_>>>()?;
    let slot_names: HashSet<&str> = match_.iter().map(|m| m.as_.as_str()).chain(preset.iter().map(String::as_str)).collect();
    let absent: HashSet<&str> = match_.iter().filter(|m| m.absent).map(|m| m.as_.as_str()).collect();
    if match_.iter().skip_while(|m| !m.absent).any(|m| !m.absent) || (!match_.is_empty() && match_[0].absent && preset.is_empty()) {
        return Err(Error::InvalidData(format!("Absent slots come last, after at least one other, in {id}")));
    }
    fn known(t: &Test, id: &str, slot_names: &HashSet<&str>, absent: &HashSet<&str>) -> Result<()> {
        for g in &t.groups {
            for x in g {
                known(x, id, slot_names, absent)?;
            }
        }
        let named = slots_of(t);
        for x in &t.slot_args {
            if !slot_names.contains(x.as_str()) {
                return Err(Error::InvalidData(format!("Test names no slot of {id}: {x}")));
            }
        }
        if named.iter().filter(|x| absent.contains(x.as_str())).count() > 1 {
            return Err(Error::InvalidData(format!("A test names two absent slots in {id}")));
        }
        Ok(())
    }
    for t in &where_ {
        known(t, &id, &slot_names, &absent)?;
    }
    let name = match str_of(p, "name") {
        n if n.is_empty() => id.clone(),
        n => n,
    };
    Ok(Pattern {
        id,
        name,
        title: str_of(p, "title"),
        why: str_of(p, "why"),
        strength: p.get("strength").and_then(Value::as_f64).unwrap_or(1.0),
        dated: p.get("dated").and_then(Value::as_bool).unwrap_or(false),
        match_,
        where_,
        operator: str_of(p, "operator"),
        params,
        fixture: str_of(p, "fixture"),
        key: strings_of(p, "key"),
    })
}

/// Test forms: a pattern, the operation it reads as, which groups are arguments, and which is
/// the number.
static FORMS: LazyLock<Vec<(Regex, &'static str, Vec<usize>, usize)>> = LazyLock::new(|| {
    const X: &str = r"(\w+(?:\.(?:subject|object))?)";
    const NUM: &str = r"([0-9]+(?:\.[0-9]+)?)";
    let forms: Vec<(String, &str, Vec<usize>, usize)> = vec![
        (r"^(\w+) before (\w+)$".into(), "before", vec![1, 2], 0),
        (r"^(\w+) after (\w+)$".into(), "after", vec![1, 2], 0),
        (format!(r"^within\((\w+), (\w+), {NUM}\)$"), "within", vec![1, 2], 3),
        (format!(r"^within-days\((\w+), (\w+), {NUM}\)$"), "within-days", vec![1, 2], 3),
        (r"^(\w+) same-day (\w+)$".into(), "same-day", vec![1, 2], 0),
        (r"^(\w+) during (\w+)$".into(), "during", vec![1, 2], 0),
        (r"^(\w+) ended-before (\w+)$".into(), "ended-before", vec![1, 2], 0),
        (r"^weekend\((\w+)\)$".into(), "weekend", vec![1], 0),
        (r"^friday\((\w+)\)$".into(), "friday", vec![1], 0),
        (r"^(\w+)\.relation is (\w+)$".into(), "relation", vec![1, 2], 0),
        (r"^(\w+)\.relation is (\w+)\.relation$".into(), "same-relation", vec![1, 2], 0),
        (r"^(\w+)\.relation in ([\w:]+(?: or [\w:]+)*)$".into(), "relation-in", vec![1, 2], 0),
        (format!(r"^since-end\((\w+), (\w+)\) (>=|<=) {NUM}$"), "since-end", vec![1, 2, 3], 4),
        (r"^currency\((\w+)\) is not currency\((\w+)\)$".into(), "currency-differs", vec![1, 2], 0),
        (format!(r"^kind\({X}\) is kind\({X}\)$"), "same-kind", vec![1, 2], 0),
        (r"^(\w+)\.modality is (\w+)$".into(), "modality", vec![1, 2], 0),
        (r"^(\w+)\.(role|phrase|quote|value|place|amount) has ([a-z0-9 '$.-]+(?: or [a-z0-9 '$.-]+)*)$".into(), "has", vec![1, 2, 3], 0),
        (r"^(\w+)\.place is (\w+)\.place$".into(), "same-place", vec![1, 2], 0),
        (r"^(\w+) has party$".into(), "party", vec![1], 0),
        (r"^amount\((\w+)\) round$".into(), "round", vec![1], 0),
        (format!(r"^amount\((\w+)\) >= {NUM}$"), "amount>=", vec![1], 2),
        (format!(r"^amount\((\w+)\) <= {NUM}$"), "amount<=", vec![1], 2),
        (format!(r"^amount\((\w+)\) under {NUM}$"), "under", vec![1], 2),
        (r"^amount\((\w+)\) near amount\((\w+)\)$".into(), "near", vec![1, 2], 0),
        (format!(r"^amount\((\w+)\) >= {NUM} x amount\((\w+)\)$"), "times", vec![1, 3], 2),
        (r"^(\w+)\.status is (\w+)$".into(), "status", vec![1, 2], 0),
        (format!(r"^circle\((\w+)\) has {X}$"), "circle", vec![1, 2], 0),
        (format!(r"^circle\((\w+) at (\w+)\) has {X}$"), "circle-at", vec![1, 2, 3], 0),
        (format!(r"^{X} is not {X}$"), "is-not", vec![1, 2], 0),
        (format!(r"^{X} is {X}$"), "is", vec![1, 2], 0),
        (format!(r"^kind\({X}\) is (\w+)$"), "kind", vec![1, 2], 0),
        (format!(r"^fine\({X}\) is ([a-z /-]+)$"), "fine", vec![1, 2], 0),
        (format!(r"^name\({X}\) fits name\({X}\)$"), "name-fits", vec![1, 2], 0),
        (r"^(\w+)\.source is ([a-z]+(?: or [a-z]+)*)$".into(), "source", vec![1, 2], 0),
        (format!(r"^unnamed\({X}\)$"), "unnamed", vec![1], 0),
        (r"^role\((\w+)\) fits role\((\w+)\)$".into(), "role-fits", vec![1, 2], 0),
        (r"^(\w+) same-source (\w+)$".into(), "same-source", vec![1, 2], 0),
        (format!(r"^{X} in case$"), "in-case", vec![1], 0),
        (format!(r"^{X} on board$"), "on-board", vec![1], 0),
        (format!(r"^degree\({X}\) >= {NUM}$"), "degree>=", vec![1], 2),
        (format!(r"^degree\({X}\) <= {NUM}$"), "degree<=", vec![1], 2),
        (
            format!(
                r"^(count|either)\(([\w:=]+), (any|\w+(?:\.(?:subject|object))?), (any|\w+(?:\.(?:subject|object))?), (facts|dates|families|relations|subjects|objects|sources)\) (>=|<=) {NUM}$"
            ),
            "count",
            vec![1, 2, 3, 4, 5, 6],
            7,
        ),
    ];
    forms.into_iter().map(|(f, op, args, n)| (Regex::new(&f).expect("test form"), op, args, n)).collect()
});

fn new_test(op: &str, args: Vec<String>, n: f64, groups: Vec<Vec<Test>>) -> Test {
    let mut t = Test { op: op.to_string(), args, n, groups, slot_args: Vec::new() };
    t.slot_args = slot_args(&t);
    t
}

/// One entry of `where`, parsed.
pub fn read_test(node: &Value) -> Result<Test> {
    if let Value::Object(group) = node {
        if let Some(Value::Array(any)) = group.get("any") {
            let lists = any
                .iter()
                .map(|l| l.as_array().ok_or_else(|| Error::InvalidData(format!("Unknown test group {node}")))?.iter().map(read_test).collect::<Result<Vec<_>>>())
                .collect::<Result<Vec<_>>>()?;
            return Ok(new_test("any", Vec::new(), 0.0, lists));
        }
        if let Some(Value::Array(not)) = group.get("not") {
            return Ok(new_test("not", Vec::new(), 0.0, vec![not.iter().map(read_test).collect::<Result<_>>()?]));
        }
        return Err(Error::InvalidData(format!("Unknown test group {node}")));
    }
    let s = node.as_str().map_or_else(|| node.to_string(), str::to_string);
    for (form, op, args, number) in FORMS.iter() {
        if let Some(m) = form.captures(&s) {
            let g = |i: usize| m.get(i).map_or(String::new(), |x| x.as_str().to_string());
            let n = if *number > 0 { g(*number).parse::<f64>().map_err(|_| Error::InvalidData(format!("Unknown test {s}")))? } else { 0.0 };
            return Ok(new_test(op, args.iter().map(|&i| g(i)).collect(), n, Vec::new()));
        }
    }
    Err(Error::InvalidData(format!("Unknown test {s}")))
}

fn slot_part(x: &str) -> &str {
    x.find('.').map_or("", |i| &x[..i])
}

/// The arguments of a test that must name slots of the pattern.
fn slot_args(t: &Test) -> Vec<String> {
    let a = &t.args;
    let keep = |v: Vec<&str>| v.into_iter().filter(|x| !x.is_empty()).map(str::to_string).collect();
    match t.op.as_str() {
        "before" | "after" | "within" | "within-days" | "same-day" | "during" | "ended-before" | "same-place" | "near" | "same-relation" | "since-end"
        | "currency-differs" | "role-fits" | "same-source" | "times" => vec![a[0].clone(), a[1].clone()],
        "weekend" | "friday" | "relation" | "relation-in" | "modality" | "status" | "has" | "party" | "round" | "amount>=" | "amount<=" | "under" | "source" => {
            vec![a[0].clone()]
        }
        "circle-at" => keep(vec![a[1].as_str(), slot_part(&a[2])]),
        "circle" | "is" | "is-not" | "same-kind" | "name-fits" => keep(vec![slot_part(&a[0]), slot_part(&a[1])]),
        "kind" | "fine" | "unnamed" | "in-case" | "on-board" | "degree>=" | "degree<=" => keep(vec![slot_part(&a[0])]),
        "count" => keep(vec![slot_part(&a[2]), slot_part(&a[3]), a[1].strip_prefix('=').unwrap_or("")]),
        _ => Vec::new(),
    }
}

/// Every slot a test (and its groups) names.
fn slots_of(t: &Test) -> HashSet<String> {
    let mut set: HashSet<String> = t.slot_args.iter().cloned().collect();
    for g in &t.groups {
        for x in g {
            set.extend(slots_of(x));
        }
    }
    set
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
        "network" => crate::network::run(&set.kind, p, c),
        "shape" => Ok(crate::shapes::run(&set.kind, p, c)),
        "routes" => Ok(crate::reach::routes(&set.kind, c, param_int(p, "most", 3) as usize)),
        "crosscase" => Ok(crate::reach::cross_case(&set.kind, c, param_int(p, "most", 3) as usize)),
        "closure" => Ok(crate::reach::closure(&set.kind, c, param_int(p, "most", 3) as usize)),
        "samephoto" => Ok(crate::traces::same_photo(&set.kind, c)),
        "typo" => Ok(crate::traces::typo(&set.kind, c, param_int(p, "rare", 4) as usize)),
        "" => Ok(matches(set, p, c)),
        other => Err(Error::InvalidData(format!("Unknown operator {other}"))),
    }
}

pub(crate) fn param_int(p: &Pattern, key: &str, fallback: i32) -> i32 {
    p.params.get(key).and_then(Value::as_i64).map_or(fallback, |v| v as i32)
}

pub(crate) fn param_f64(p: &Pattern, key: &str, fallback: f64) -> f64 {
    p.params.get(key).and_then(Value::as_f64).unwrap_or(fallback)
}

fn fits<S: AsRef<str>>(relation: &str, entries: &[S]) -> bool {
    entries.iter().any(|e| {
        let e = e.as_ref();
        e == "any"
            || e == relation
            || e.strip_prefix("family:").is_some_and(|x| crate::facts::family(relation) == x)
            || e.strip_prefix("under:").is_some_and(|x| crate::ontology::under(relation, x))
    })
}

fn names_of(match_: &[Slot]) -> HashMap<String, usize> {
    let mut names = HashMap::new();
    for (i, s) in match_.iter().enumerate() {
        names.insert(s.as_.clone(), i);
    }
    names
}

fn matches(set: &Set, p: &Pattern, c: &Context) -> Vec<Link> {
    let names = names_of(&p.match_);
    let mut links: Vec<Link> = Vec::new();
    let mut seen = HashSet::new();
    let pinned = vec![None; p.match_.len()];
    for (slots, roles) in search(p, c, &pinned, &HashMap::new(), true, usize::MAX) {
        let link = make(set, p, &slots, &names, &roles, c);
        if seen.insert(link.signature.clone()) {
            links.push(link);
        }
    }
    links
}

type Found<'x> = (Vec<&'x Fact>, HashMap<String, i64>);

/// What a search knows before it starts: which tests run after which slot, and what each slot must touch.
pub(crate) struct Plan {
    present: usize,
    names: HashMap<String, usize>,
    after: Vec<Vec<Test>>,
    touches: Vec<Option<Test>>,
    absent: Vec<Vec<Test>>,
    dead: bool,
}

/// Every argument of a test and of the tests in its groups.
fn tokens<'t>(t: &'t Test, out: &mut Vec<&'t str>) {
    out.extend(t.args.iter().map(String::as_str));
    for g in &t.groups {
        for x in g {
            tokens(x, out);
        }
    }
}

fn bare(op: &str, args: Vec<String>, groups: Vec<Vec<Test>>) -> Test {
    Test { op: op.to_string(), args, n: 0.0, groups, slot_args: Vec::new() }
}

struct Planner<'p> {
    p: &'p Pattern,
    given: &'p HashSet<String>,
    names: HashMap<String, usize>,
    role_names: HashSet<&'p str>,
    present: usize,
}

impl Planner<'_> {
    fn bound(&self, role: &str) -> i64 {
        if self.given.contains(role) {
            return -1;
        }
        for k in 0..self.present {
            if self.p.match_[k].subject == role || self.p.match_[k].object == role {
                return k as i64;
            }
        }
        self.present as i64
    }

    /// The slot after which every slot and role the tokens name is known.
    fn ready_of(&self, xs: &[&str]) -> i64 {
        let mut at = 0i64;
        for x in xs {
            let name = match x.strip_prefix('=') {
                Some(r) => r,
                None => x.find('.').map_or(*x, |i| &x[..i]),
            };
            if let Some(&k) = self.names.get(name) {
                at = at.max(k as i64);
            } else if self.role_names.contains(name) {
                at = at.max(self.bound(name));
            }
        }
        at
    }

    fn ready(&self, t: &Test) -> i64 {
        let mut xs = Vec::new();
        tokens(t, &mut xs);
        self.ready_of(&xs)
    }

    fn end(&self, x: &str, k: usize) -> bool {
        let a = &self.p.match_[k].as_;
        x.strip_prefix(a.as_str()).is_some_and(|rest| rest == ".subject" || rest == ".object")
    }

    fn known(&self, k: usize, xs: &[&str]) -> bool {
        xs.iter().all(|x| x.find('.').is_none_or(|i| self.names.contains_key(&x[..i]))) && self.ready_of(xs) < k.min(self.present) as i64
    }

    fn touch(&self, t: &Test, k: usize) -> Option<Test> {
        let a = &t.args;
        match t.op.as_str() {
            "is" => {
                if self.end(&a[0], k) && self.known(k, &[&a[1]]) {
                    Some(bare("is", vec![a[1].clone()], Vec::new()))
                } else if self.end(&a[1], k) && self.known(k, &[&a[0]]) {
                    Some(bare("is", vec![a[0].clone()], Vec::new()))
                } else {
                    None
                }
            }
            "circle" => (self.end(&a[1], k) && self.known(k, &[&a[0]])).then(|| t.clone()),
            // The circle at the slot's own date is unknown until it is filled, but it lies
            // within the circle at no date, where every tie holds.
            "circle-at" => {
                if !self.end(&a[2], k) || !self.known(k, &[&a[0]]) {
                    None
                } else if a[1] == self.p.match_[k].as_ {
                    Some(bare("circle-at", vec![a[0].clone(), String::new()], Vec::new()))
                } else if self.known(k, &[&a[1]]) {
                    Some(t.clone())
                } else {
                    None
                }
            }
            "any" => {
                let each: Vec<Option<Test>> = t.groups.iter().map(|g| g.iter().find_map(|x| self.touch(x, k))).collect();
                if each.iter().all(Option::is_some) { Some(bare("any", Vec::new(), vec![each.into_iter().flatten().collect()])) } else { None }
            }
            _ => None,
        }
    }
}

fn make_plan(p: &Pattern, given: &HashSet<String>) -> Plan {
    let present = p.match_.iter().filter(|s| !s.absent).count();
    let names = names_of(&p.match_);
    let absent_names: HashSet<&str> = p.match_.iter().filter(|s| s.absent).map(|s| s.as_.as_str()).collect();
    let plain: Vec<&Test> = p.where_.iter().filter(|t| !slots_of(t).iter().any(|x| absent_names.contains(x.as_str()))).collect();
    let role_names: HashSet<&str> =
        p.match_.iter().flat_map(|m| [m.subject.as_str(), m.object.as_str()]).filter(|r| !r.is_empty()).chain(given.iter().map(String::as_str)).collect();
    let planner = Planner { p, given, names, role_names, present };

    // Each plain test runs as soon as every slot it names is filled and every role it names
    // is bound; tests are pure, so the matches are the same, found sooner.
    let mut after: Vec<Vec<Test>> = vec![Vec::new(); present + 1];
    for t in &plain {
        let at = planner.ready(t).min(present as i64).max(0) as usize;
        after[at].push((*t).clone());
    }

    // A slot with no bound end may still have to touch known parties: when a plain test says
    // one of its ends is a party known before it, or is in a known circle (in every branch of
    // an "any" group), only facts touching those parties can fit.
    let mut absent: Vec<Vec<Test>> = vec![Vec::new(); p.match_.len()];
    for (k, item) in absent.iter_mut().enumerate().skip(present) {
        *item = p.where_.iter().filter(|t| slots_of(t).contains(&p.match_[k].as_)).cloned().collect();
    }
    let touches = (0..p.match_.len())
        .map(|k| if k < present { plain.iter().find_map(|t| planner.touch(t, k)) } else { absent[k].iter().find_map(|t| planner.touch(t, k)) })
        .collect();
    // A test naming a slot with no fact fails, so nothing can match.
    let dead = plain.iter().any(|t| t.slot_args.iter().any(|x| !planner.names.contains_key(x)));
    Plan { present, names: planner.names, after, touches, absent, dead }
}

impl Context<'_> {
    fn plan(&self, p: &Pattern, given: &HashMap<String, i64>) -> Rc<Plan> {
        let mut roles: Vec<&String> = given.keys().collect();
        roles.sort();
        let key = (p as *const Pattern as usize, roles.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(","));
        if let Some(plan) = self.plans.borrow().get(&key) {
            return plan.clone();
        }
        let plan = Rc::new(make_plan(p, &roles.into_iter().cloned().collect()));
        self.plans.borrow_mut().insert(key, plan.clone());
        plan
    }
}

struct Search<'s, 'x, 'c> {
    p: &'s Pattern,
    c: &'x Context<'c>,
    pinned: &'s [Option<&'x Fact>],
    anchor: bool,
    max: usize,
    everything: Vec<Option<Vec<&'x Fact>>>,
    present: usize,
    slots: Vec<Option<&'x Fact>>,
    roles: HashMap<String, i64>,
    plan: Rc<Plan>,
    found: Vec<Found<'x>>,
}

/// Every way the pattern's present slots fill, in search order: slot by slot, candidate facts in
/// fact order, each fact as written before reversed. A pinned slot holds the one fact given; a
/// fact fills one unpinned slot at most and never one a pinned slot holds. Roles in `given`
/// start bound. With `anchor` the first slot's fact must touch the case's parties. Stops after
/// `max` results.
fn search<'x>(p: &Pattern, c: &'x Context, pinned: &[Option<&'x Fact>], given: &HashMap<String, i64>, anchor: bool, max: usize) -> Vec<Found<'x>> {
    let plan = c.plan(p, given);
    if plan.dead {
        return Vec::new();
    }
    let mut s = Search {
        p,
        c,
        pinned,
        anchor,
        max,
        everything: vec![None; p.match_.len()],
        present: plan.present,
        slots: vec![None; p.match_.len()],
        roles: given.clone(),
        plan,
        found: Vec::new(),
    };
    s.bind(0);
    s.found
}

impl<'s, 'x, 'c> Search<'s, 'x, 'c> {
    fn fit(&self, i: usize, f: &Fact) -> bool {
        let s = &self.p.match_[i];
        fits(&f.relation, &s.relation)
            && ((!s.party && s.object.is_empty()) || f.object > 0)
            && (!self.p.dated || crate::text::len16(&f.date) >= 4)
            && (!self.anchor || i > 0 || self.c.actor_set.contains(&f.subject) || self.c.actor_set.contains(&f.object))
    }

    /// The parties a touch test says a slot's fact must name.
    fn near(&self, t: &Test, into: &mut HashSet<i64>) {
        let names = &self.plan.names;
        match t.op.as_str() {
            "is" => {
                into.insert(party(&t.args[0], &self.slots, names, &self.roles));
            }
            "circle" => into.extend(self.c.circle(self.roles.get(&t.args[0]).copied().unwrap_or(0)).iter().copied()),
            "circle-at" => {
                let date = if t.args[1].is_empty() { "" } else { self.slots[names[&t.args[1]]].expect("bound slot").date.as_str() };
                into.extend(self.c.circle_at(self.roles.get(&t.args[0]).copied().unwrap_or(0), date).iter().copied());
            }
            "any" => {
                for x in &t.groups[0] {
                    self.near(x, into);
                }
            }
            _ => {}
        }
    }

    /// A slot's candidates, in fact order. When its subject or object role is already bound
    /// only facts touching that party can fit, so only those are looked at: the search finds
    /// the same things in the same order. Likewise when a test says one end of the slot's
    /// fact is a party already known, or in a known circle.
    fn candidates(&mut self, i: usize) -> Vec<&'x Fact> {
        if let Some(f) = self.pinned[i] {
            return vec![f];
        }
        let p = self.p;
        let s = &p.match_[i];
        let bound = if !s.subject.is_empty() && self.roles.contains_key(&s.subject) {
            Some(self.roles[&s.subject])
        } else if !s.object.is_empty() && self.roles.contains_key(&s.object) {
            Some(self.roles[&s.object])
        } else {
            None
        };
        let c = self.c;
        if let Some(party) = bound {
            return c.touching(party).filter(|f| self.fit(i, f)).collect();
        }
        let plan = self.plan.clone();
        if let Some(touch) = &plan.touches[i] {
            let mut near = HashSet::new();
            self.near(touch, &mut near);
            return c.touching_any(&near).into_iter().filter(|f| self.fit(i, f)).collect();
        }
        if self.everything[i].is_none() {
            let all = c.with_relation(&p.match_[i].relation).into_iter().filter(|f| self.fit(i, f)).collect();
            self.everything[i] = Some(all);
        }
        self.everything[i].clone().unwrap_or_default()
    }

    /// A slot that may match either way round binds its roles to the fact as written, then
    /// reversed; the fact itself stays as written.
    fn ways(&self, i: usize, facts: Vec<&'x Fact>) -> Vec<(&'x Fact, bool)> {
        let either = self.p.match_[i].either;
        let mut out = Vec::with_capacity(facts.len());
        for f in facts {
            out.push((f, false));
            if either && f.object > 0 && f.object != f.subject {
                out.push((f, true));
            }
        }
        out
    }

    fn try_bind(&mut self, i: usize, f: &Fact, flip: bool, bound: &mut Vec<String>) -> bool {
        let p = self.p;
        let slot = &p.match_[i];
        let roles = &mut self.roles;
        let mut role = |role: &str, party: i64| -> bool {
            if role.is_empty() {
                return true;
            }
            if let Some(&had) = roles.get(role) {
                return had == party;
            }
            roles.insert(role.to_string(), party);
            bound.push(role.to_string());
            true
        };
        if flip { role(&slot.subject, f.object) && role(&slot.object, f.subject) } else { role(&slot.subject, f.subject) && role(&slot.object, f.object) }
    }

    fn taken(&self, before: usize, f: &Fact) -> bool {
        self.slots[..before].iter().any(|x| x.is_some_and(|x| x.id == f.id))
    }

    fn passes_all(&self, tests: &[Test]) -> bool {
        tests.iter().all(|t| passes(t, &self.slots, &self.plan.names, &self.roles, self.c))
    }

    fn exists(&mut self, k: usize) -> bool {
        let plan = self.plan.clone();
        let candidates = self.candidates(k);
        for (f, flip) in self.ways(k, candidates) {
            if self.taken(self.present, f) {
                continue;
            }
            let mut bound = Vec::new();
            let mut ok = self.try_bind(k, f, flip, &mut bound);
            if ok {
                self.slots[k] = Some(f);
                ok = self.passes_all(&plan.absent[k]);
            }
            for r in bound {
                self.roles.remove(&r);
            }
            if ok {
                return true;
            }
        }
        false
    }

    fn bind(&mut self, i: usize) {
        if self.found.len() >= self.max {
            return;
        }
        let plan = self.plan.clone();
        if i == self.present {
            if self.passes_all(&plan.after[self.present]) && (self.present..self.slots.len()).all(|k| !self.exists(k)) {
                self.found.push((self.slots[..self.present].iter().map(|f| f.expect("bound slot")).collect(), self.roles.clone()));
            }
            return;
        }
        let candidates = self.candidates(i);
        for (f, flip) in self.ways(i, candidates) {
            if self.pinned[i].is_none() && self.taken(i, f) {
                continue;
            }
            let mut bound = Vec::new();
            if self.try_bind(i, f, flip, &mut bound) {
                self.slots[i] = Some(f);
                if self.passes_all(&plan.after[i]) {
                    self.bind(i + 1);
                }
            }
            for r in bound {
                self.roles.remove(&r);
            }
            if self.found.len() >= self.max {
                return;
            }
        }
    }
}

fn party(x: &str, slots: &[Option<&Fact>], names: &HashMap<String, usize>, roles: &HashMap<String, i64>) -> i64 {
    match x.split_once('.') {
        None => roles.get(x).copied().unwrap_or(0),
        Some((s, part)) => {
            let f = slots[names[s]].expect("bound slot");
            if part == "subject" { f.subject } else { f.object }
        }
    }
}

/// A sum written in a fact's amount: the first number (commas dropped), times a thousand,
/// million or billion when a word or letter for one follows; `None` when there is no number.
pub fn amount(text: &str) -> Option<f64> {
    let lower = crate::text::lower(text);
    let m = re!(r"([0-9][0-9,]*(?:\.[0-9]+)?) ?(thousand|million|billion|bn|k|m|b)?\b").captures(&lower)?;
    let n: f64 = m[1].replace(',', "").parse().ok()?;
    Some(match m.get(2).map_or("", |x| x.as_str()) {
        "thousand" | "k" => n * 1e3,
        "million" | "m" => n * 1e6,
        "billion" | "bn" | "b" => n * 1e9,
        _ => n,
    })
}

const CURRENCIES: [(&str, &str); 25] = [
    ("$", "usd"),
    ("€", "eur"),
    ("£", "gbp"),
    ("¥", "jpy"),
    ("₹", "inr"),
    ("₽", "rub"),
    ("usd", "usd"),
    ("eur", "eur"),
    ("gbp", "gbp"),
    ("jpy", "jpy"),
    ("chf", "chf"),
    ("cny", "cny"),
    ("inr", "inr"),
    ("rub", "rub"),
    ("dollar", "usd"),
    ("euro", "eur"),
    ("pound", "gbp"),
    ("sterling", "gbp"),
    ("yen", "jpy"),
    ("franc", "chf"),
    ("yuan", "cny"),
    ("renminbi", "cny"),
    ("rupee", "inr"),
    ("rouble", "rub"),
    ("ruble", "rub"),
];

/// The currency a sum is written in: the earliest mark or word in the text (lower case), as a
/// code; "" when none.
pub fn currency(text: &str) -> &'static str {
    let lower = crate::text::lower(text);
    let mut best = (usize::MAX, "");
    for (mark, code) in CURRENCIES {
        if let Some(at) = lower.find(mark) {
            if at < best.0 {
                best = (at, code);
            }
        }
    }
    best.1
}

/// Days since 1970-01-01 of a full date (YYYY-MM-DD); `None` otherwise.
pub fn days(date: &str) -> Option<i64> {
    if crate::text::len16(date) != 10 {
        return None;
    }
    let (year, month, day) = connections::when(date)?;
    if month <= 0 || day <= 0 {
        return None;
    }
    let (month, day) = (month as i64, day as i64);
    let y = if month <= 2 { year as i64 - 1 } else { year as i64 };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

/// Monday 0 … Sunday 6, for a full date.
fn weekday(date: &str) -> Option<i64> {
    days(date).map(|d| ((d + 3) % 7 + 7) % 7)
}

fn field<'f>(f: &'f Fact, name: &str) -> &'f str {
    match name {
        "role" => &f.role,
        "phrase" => &f.phrase,
        "quote" => &f.quote,
        "value" => &f.value,
        "place" => &f.place,
        "amount" => &f.amount,
        _ => "",
    }
}

fn count(t: &Test, slots: &[Option<&Fact>], names: &HashMap<String, usize>, roles: &HashMap<String, i64>, c: &Context) -> usize {
    let end = |x: &str| if x == "any" { None } else { Some(party(x, slots, names, roles)) };
    let (s, o) = (end(&t.args[2]), end(&t.args[3]));
    let either = t.args[0] == "either";
    let relation = [match t.args[1].strip_prefix('=') {
        Some(slot) => slots[names[slot]].expect("bound slot").relation.clone(),
        None => t.args[1].clone(),
    }];
    let pool: Box<dyn Iterator<Item = &Fact> + '_> = match (s, o) {
        (Some(sp), _) => Box::new(c.touching(sp)),
        (None, Some(op)) => Box::new(c.touching(op)),
        _ => Box::new(c.graph.facts.iter()),
    };
    let hits: Vec<&Fact> = pool
        .filter(|f| {
            fits(&f.relation, &relation)
                && ((s.is_none_or(|s| f.subject == s) && o.is_none_or(|o| f.object == o)) || (either && s.is_none_or(|s| f.object == s) && o.is_none_or(|o| f.subject == o)))
        })
        .collect();
    match t.args[4].as_str() {
        "dates" => crate::text::distinct(hits.iter().map(|f| f.date.as_str()).filter(|d| !d.is_empty())).len(),
        "families" => crate::text::distinct(hits.iter().map(|f| crate::facts::family(&f.relation))).len(),
        "relations" => crate::text::distinct(hits.iter().map(|f| f.relation.as_str())).len(),
        "subjects" => crate::text::distinct(hits.iter().map(|f| f.subject)).len(),
        "objects" => crate::text::distinct(hits.iter().filter(|f| f.object > 0).map(|f| f.object)).len(),
        "sources" => crate::text::distinct(hits.iter().map(|f| f.source)).len(),
        _ => hits.len(),
    }
}

fn passes(t: &Test, slots: &[Option<&Fact>], names: &HashMap<String, usize>, roles: &HashMap<String, i64>, c: &Context) -> bool {
    // A test naming a slot with no fact fails.
    if t.groups.is_empty() && t.slot_args.iter().any(|x| names.get(x).is_none_or(|&at| slots.get(at).is_none_or(Option::is_none))) {
        return false;
    }
    let s = |i: usize| slots[names[&t.args[i]]].expect("bound slot");
    let p = |i: usize| party(&t.args[i], slots, names, roles);
    let amt = |i: usize| amount(&s(i).amount);
    match t.op.as_str() {
        "same-relation" => s(0).relation == s(1).relation,
        "relation-in" => fits(&s(0).relation, &t.args[1].split(" or ").collect::<Vec<_>>()),
        "since-end" => {
            let (ended, later) = (s(0), s(1));
            if ended.until.is_empty() || later.date.is_empty() || !connections::before(&ended.until, &later.date) {
                return false;
            }
            let gap = connections::years(&ended.until, &later.date);
            if t.args[2] == ">=" { gap >= t.n } else { gap <= t.n }
        }
        "currency-differs" => {
            let (c0, c1) = (currency(&s(0).amount), currency(&s(1).amount));
            !c0.is_empty() && !c1.is_empty() && c0 != c1
        }
        "same-kind" => !c.kind(p(0)).is_empty() && c.kind(p(0)) == c.kind(p(1)),
        "before" => connections::before(&s(0).date, &s(1).date),
        "after" => connections::before(&s(1).date, &s(0).date),
        "within" => connections::years(&s(0).date, &s(1).date) <= t.n,
        "within-days" => match (days(&s(0).date), days(&s(1).date)) {
            (Some(a), Some(b)) => ((b - a).abs() as f64) <= t.n,
            _ => false,
        },
        "same-day" => crate::text::len16(&s(0).date) == 10 && s(0).date == s(1).date,
        "during" => {
            let (x, term) = (s(0), s(1));
            !x.date.is_empty()
                && !term.date.is_empty()
                && !connections::before(&x.date, &term.date)
                && !(!term.until.is_empty() && connections::before(&term.until, &x.date))
        }
        "ended-before" => !s(0).until.is_empty() && connections::before(&s(0).until, &s(1).date),
        "weekend" => matches!(weekday(&s(0).date), Some(5 | 6)),
        "friday" => weekday(&s(0).date) == Some(4),
        "relation" => s(0).relation == t.args[1],
        "modality" => s(0).modality == t.args[1],
        "status" => s(0).status == t.args[1],
        "times" => match (amt(0), amt(1)) {
            (Some(big), Some(small)) => small > 0.0 && big >= t.n * small,
            _ => false,
        },
        "has" => {
            let text = crate::text::lower(field(s(0), &t.args[1]));
            t.args[2].split(" or ").any(|w| text.contains(w))
        }
        "same-place" => !s(0).place.is_empty() && crate::ontology::norm(&s(0).place) == crate::ontology::norm(&s(1).place),
        "party" => s(0).object > 0,
        "round" => amt(0).is_some_and(|r| r >= 1000.0 && r % 1000.0 == 0.0),
        "amount>=" => amt(0).is_some_and(|x| x >= t.n),
        "amount<=" => amt(0).is_some_and(|x| x <= t.n),
        "under" => amt(0).is_some_and(|u| u < t.n && u >= t.n * 0.9),
        "near" => match (amt(0), amt(1)) {
            (Some(n1), Some(n2)) => n1 > 0.0 && n2 > 0.0 && (n1 - n2).abs() <= 0.1 * n1.max(n2),
            _ => false,
        },
        "circle" => roles.get(&t.args[0]).is_some_and(|&r| c.circle(r).contains(&p(1))),
        "circle-at" => roles.get(&t.args[0]).is_some_and(|&r| c.circle_at(r, &s(1).date).contains(&p(2))),
        "is" => p(0) > 0 && p(0) == p(1),
        "is-not" => p(0) != p(1),
        "kind" => c.kind(p(0)) == t.args[1],
        "fine" => {
            let fine = c.fine(p(0));
            fine == t.args[1] || fine.starts_with(&format!("{}/", t.args[1]))
        }
        "name-fits" => {
            let (a, b) = (p(0), p(1));
            let name = |x: i64| c.graph.names.get(&x).map_or("", String::as_str);
            a > 0 && b > 0 && a != b && crate::ontology::names_fit(name(a), name(b))
        }
        "source" => t.args[1].split(" or ").any(|k| k == c.source_kind(s(0).source)),
        "unnamed" => p(0) > 0 && (crate::ontology::unnamed(c.graph.names.get(&p(0)).map_or("", String::as_str)) || c.fine(p(0)) == "person/unnamed"),
        "role-fits" => crate::ontology::roles_fit(&s(0).role, &s(1).role),
        "same-source" => s(0).source == s(1).source,
        "in-case" => c.actor_set.contains(&p(0)),
        "on-board" => c.board.contains(&p(0)),
        "degree>=" => c.graph.degree.get(&p(0)).copied().unwrap_or(0) as f64 >= t.n,
        "degree<=" => c.graph.degree.get(&p(0)).copied().unwrap_or(0) as f64 <= t.n,
        "count" => {
            let n = count(t, slots, names, roles, c) as f64;
            if t.args[5] == ">=" { n >= t.n } else { n <= t.n }
        }
        "any" => t.groups.iter().any(|g| g.iter().all(|x| passes(x, slots, names, roles, c))),
        "not" => !t.groups[0].iter().all(|x| passes(x, slots, names, roles, c)),
        _ => false,
    }
}

fn fill(template: &str, slots: &[Option<&Fact>], names: &HashMap<String, usize>, roles: &HashMap<String, i64>, c: &Context) -> String {
    re!(r"\{(\w+)(?:\.(\w+))?\}")
        .replace_all(template, |m: &regex::Captures| {
            let whole = m[0].to_string();
            let name = &m[1];
            let Some(part) = m.get(2) else {
                return match roles.get(name) {
                    Some(id) => c.graph.names.get(id).cloned().unwrap_or_default(),
                    None => whole,
                };
            };
            let Some(&i) = names.get(name) else { return whole };
            let Some(f) = slots.get(i).copied().flatten() else { return String::new() };
            match part.as_str() {
                "subject" => f.subject_name.clone(),
                "object" => f.object_name.clone(),
                "target" => f.target().to_string(),
                "phrase" => crate::facts::phrase(&f.relation),
                "date" => f.date.clone(),
                "until" => f.until.clone(),
                "amount" => f.amount.clone(),
                "place" => f.place.clone(),
                "role" => f.role.clone(),
                "value" => f.value.clone(),
                _ => whole,
            }
        })
        .into_owned()
}

fn make(set: &Set, p: &Pattern, slots: &[&Fact], names: &HashMap<String, usize>, roles: &HashMap<String, i64>, c: &Context) -> Link {
    let first = slots[0];
    let last = slots[slots.len() - 1];
    let sources = crate::text::distinct(slots.iter().map(|f| f.source)).len();
    // Only a dated pattern is weighed by time (patterns.md 6).
    let near = if p.dated { 1.0 / (1.0 + connections::years(&first.date, &last.date)) } else { 1.0 };
    // Left to right, as on Windows: ((near * sources) * rarity) * strength.
    let score = near * if sources == slots.len() && slots.len() > 1 { 1.3 } else { 1.0 } * c.graph.rarity(first.subject) * p.strength;
    let mut ids: Vec<i64> = if p.key.is_empty() { slots.iter().map(|f| f.id).collect() } else { p.key.iter().map(|k| roles.get(k).copied().unwrap_or(0)).collect() };
    ids.sort();
    let filled: Vec<Option<&Fact>> = slots.iter().map(|&f| Some(f)).collect();
    let detail = std::iter::once(fill(&p.why, &filled, names, roles, c)).chain(slots.iter().map(|f| connections::line(f, &c.titles))).collect::<Vec<_>>().join("\n");
    Link {
        id: 0,
        case: 0,
        kind: set.kind.clone(),
        signature: format!("{}:{}:{}", set.kind, p.name, ids.iter().map(i64::to_string).collect::<Vec<_>>().join("-")),
        title: fill(&p.title, &filled, names, roles, c),
        detail,
        facts: slots.iter().map(|f| f.id).collect(),
        score: connections::round3(score),
        status: "new".into(),
        ..Link::default()
    }
}

/// The roles a fact gives a rule: `s` (and `o` when it has a party object), with a suffix.
fn ends(f: &Fact, suffix: &str) -> HashMap<String, i64> {
    let mut roles = HashMap::from([(format!("s{suffix}"), f.subject)]);
    if f.object > 0 {
        roles.insert(format!("o{suffix}"), f.object);
    }
    roles
}

/// The lines a rule writes for a link, in order: one per item it fires on.
pub fn rule_lines(r: &Rule, text: &str, link: &Link, facts: &[&Fact], parties: &[i64], c: &Context) -> Vec<String> {
    let mut lines = Vec::new();
    if (!r.kinds.is_empty() && !r.kinds.contains(&link.kind))
        || (!r.prefixes.is_empty() && !r.prefixes.iter().any(|x| link.pattern.starts_with(x.as_str())))
        || r.except.iter().any(|x| link.pattern.starts_with(x.as_str()))
    {
        return lines;
    }
    let any_slot = |name: &str| Slot { as_: name.to_string(), relation: vec!["any".into()], subject: String::new(), object: String::new(), party: false, absent: false, either: false };
    let head: Vec<Slot> = facts.iter().take(LINK_SLOTS.len()).enumerate().map(|(i, _)| any_slot(LINK_SLOTS[i])).collect();

    // Each item the rule is tried on: the facts it is given and the roles that start bound.
    let mut tries: Vec<(Vec<(&str, &Fact)>, HashMap<String, i64>)> = Vec::new();
    match r.each.as_str() {
        "link" => tries.push((Vec::new(), HashMap::new())),
        "fact" => {
            for &f in facts {
                tries.push((vec![("f", f)], ends(f, "")));
            }
        }
        "pair" => {
            for i in 0..facts.len() {
                for j in i + 1..facts.len() {
                    let mut roles = ends(facts[i], "");
                    roles.extend(ends(facts[j], "2"));
                    tries.push((vec![("f", facts[i]), ("f2", facts[j])], roles));
                }
            }
        }
        "party" => {
            for &party in parties {
                tries.push((Vec::new(), HashMap::from([("p".to_string(), party)])));
            }
        }
        _ => {}
    }

    for (given, roles) in tries {
        let key = (r as *const Rule as usize, format!("{}:{}", head.len(), given.iter().map(|g| g.0).collect::<Vec<_>>().join(",")));
        let had = c.layouts.borrow().get(&key).cloned();
        let pattern = match had {
            Some(p) => p,
            None => {
                let match_: Vec<Slot> = head.iter().cloned().chain(given.iter().map(|g| any_slot(g.0))).chain(r.pattern.match_.iter().cloned()).collect();
                let p = Rc::new(Pattern { match_, ..r.pattern.clone() });
                c.layouts.borrow_mut().insert(key, p.clone());
                p
            }
        };
        let mut pinned: Vec<Option<&Fact>> = vec![None; pattern.match_.len()];
        for i in 0..head.len() {
            pinned[i] = Some(facts[i]);
        }
        for (i, g) in given.iter().enumerate() {
            pinned[head.len() + i] = Some(g.1);
        }
        let found = search(&pattern, c, &pinned, &roles, false, 1);
        if !found.is_empty() == r.none {
            continue;
        }
        let names = names_of(&pattern.match_);
        lines.push(match found.first() {
            Some((slots, bound)) => fill(text, &slots.iter().map(|&f| Some(f)).collect::<Vec<_>>(), &names, bound, c),
            None => fill(text, &pinned, &names, &roles, c),
        });
    }
    lines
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
        assert_eq!(&sets.iter().map(|s| s.kind.as_str()).collect::<Vec<_>>()[..4], ["chain", "timing", "elsewhere", "similar"]);
        assert_eq!(sets.len(), 27);
    }

    #[test]
    fn days_and_sums() {
        assert_eq!(days("1970-01-01"), Some(0));
        assert_eq!(days("2024-03-01"), Some(19783));
        assert_eq!(days("2024-03"), None);
        assert_eq!(weekday("2026-12-05"), Some(5));
        assert_eq!(amount("$1.2 million"), Some(1.2e6));
        assert_eq!(amount("40,000 dollars"), Some(40000.0));
        assert_eq!(amount("none"), None);
        assert_eq!(currency("about €5m (US$6m)"), "eur");
    }
}
