//! Breakers and scoring (Breakers.cs, `shared/spec/breakers.md`): the reasons a connection might
//! not be what it seems, read from `shared/breakers`, and the strength and confidence every link
//! carries with its lines for and against.

use crate::connections;
use crate::memory::{Fact, Link};
use crate::ontology;
use crate::patterns::Context;
use crate::text;
use crate::{Error, Result};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Breaker {
    pub id: String,
    pub group: String,
    pub weight: f64,
    pub veto: bool,
    pub text: String,
    /// Every field but id, weight, veto and text: the breaker's parameters.
    pub params: Map<String, Value>,
    /// A breaker written as a rule (breakers.md 6); `None` for a code breaker.
    pub rule: Option<crate::patterns::Rule>,
}

/// An editor's ruling on a link, as later links are weighed by it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ruling {
    pub pattern: String,
    pub status: String,
    pub reason: String,
    pub facts: Vec<i64>,
    pub against: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub date: String,
    pub confidential: bool,
}

type Key = (i64, String, i64, String);

/// What breakers look at beyond the pattern's facts (breakers.md 2).
pub struct Evidence<'a> {
    pub all: Vec<Fact>,
    pub sources: HashMap<i64, Source>,
    fine: Box<dyn Fn(i64) -> String + 'a>,
    pub rulings: Vec<Ruling>,
    pub by_id: HashMap<i64, Fact>,
    same: HashMap<Key, Vec<Fact>>,
    touching: std::cell::OnceCell<HashMap<i64, Vec<usize>>>,
    per_source: std::cell::OnceCell<HashMap<i64, usize>>,
}

impl<'a> Evidence<'a> {
    pub fn new(all: Vec<Fact>, sources: HashMap<i64, Source>, fine: impl Fn(i64) -> String + 'a, rulings: Vec<Ruling>) -> Evidence<'a> {
        let mut by_id = HashMap::new();
        let mut same: HashMap<Key, Vec<Fact>> = HashMap::new();
        for f in &all {
            by_id.entry(f.id).or_insert_with(|| f.clone());
            same.entry((f.subject, f.relation.clone(), f.object, f.value.clone())).or_default().push(f.clone());
        }
        Evidence { all, sources, fine: Box::new(fine), rulings, by_id, same, touching: Default::default(), per_source: Default::default() }
    }

    /// The facts naming the party as subject or object, in the order of `all`.
    pub fn touching(&self, party: i64) -> impl Iterator<Item = &Fact> {
        let map = self.touching.get_or_init(|| {
            let mut map: HashMap<i64, Vec<usize>> = HashMap::new();
            for (i, f) in self.all.iter().enumerate() {
                map.entry(f.subject).or_default().push(i);
                if f.object > 0 && f.object != f.subject {
                    map.entry(f.object).or_default().push(i);
                }
            }
            map
        });
        map.get(&party).map(Vec::as_slice).unwrap_or(&[]).iter().map(|&i| &self.all[i])
    }

    /// How many facts come from the source.
    pub fn facts_from(&self, source: i64) -> usize {
        let map = self.per_source.get_or_init(|| {
            let mut map: HashMap<i64, usize> = HashMap::new();
            for f in &self.all {
                *map.entry(f.source).or_default() += 1;
            }
            map
        });
        map.get(&source).copied().unwrap_or(0)
    }

    /// A party's finer kind.
    pub fn fine(&self, id: i64) -> String {
        (self.fine)(id)
    }

    /// Stored facts with the same subject, relation, object and value, in stored order.
    fn same(&self, f: &Fact) -> &[Fact] {
        self.same.get(&(f.subject, f.relation.clone(), f.object, f.value.clone())).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn source_of(&self, id: i64) -> Source {
        self.sources.get(&id).cloned().unwrap_or_else(|| Source { id, title: format!("source {id}"), url: String::new(), date: String::new(), confidential: false })
    }
}

/// A lazily filled lookup of finer kinds from the desk (used by [`crate::connections::find`]).
pub fn cached_fine<'a>(look: impl Fn(i64) -> String + 'a) -> impl Fn(i64) -> String + 'a {
    let cache: RefCell<HashMap<i64, String>> = RefCell::new(HashMap::new());
    move |id| {
        if let Some(k) = cache.borrow().get(&id) {
            return k.clone();
        }
        let k = look(id);
        cache.borrow_mut().insert(id, k.clone());
        k
    }
}

const KNOWN: [&str; 31] = [
    "id.single-word-name",
    "id.common-name",
    "time.uncertain",
    "time.reporting-date",
    "time.tie-ended",
    "time.before-tie",
    "src.single-source",
    "src.not-independent",
    "src.opinion",
    "src.satire-or-fiction",
    "src.aggregator",
    "src.anonymous-only",
    "src.quote-weak",
    "fact.alleged",
    "fact.contradicted",
    "fact.planned-not-done",
    "fact.hedged",
    "fact.rumoured",
    "fact.amount-mismatch",
    "ruling.dismissed-similar",
    "ruling.reason",
    "safe.private-individual",
    "safe.victim",
    "safe.confidential-source",
    "safe.protected-traits",
    "safe.guilt-by-association",
    "norm.base-rate",
    "net.hub-only",
    "net.community-internal",
    "net.size-artifact",
    "net.random-baseline",
];

const CIRCLE_TIES: [&str; 6] = ["works_for", "leads", "member_of", "owns", "part_of", "founded"];

struct Loaded {
    all: Vec<Breaker>,
    reasons: Vec<(String, String)>,
}

fn loaded() -> Result<&'static Loaded> {
    static LOADED: OnceLock<std::result::Result<Loaded, String>> = OnceLock::new();
    LOADED.get_or_init(|| load().map_err(|e| e.to_string())).as_ref().map_err(|e| Error::InvalidData(e.clone()))
}

fn json(file: &str) -> Result<Value> {
    let t = crate::shared::text(&format!("breakers/{file}")).map_err(|_| Error::InvalidData(format!("Missing breaker file {file}")))?;
    Ok(serde_json::from_str(&t)?)
}

fn str_of(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn load() -> Result<Loaded> {
    let mut all: Vec<Breaker> = Vec::new();
    let mut reasons: Vec<(String, String)> = Vec::new();
    let index = json("index.json")?;
    let files = index.get("files").and_then(Value::as_array).ok_or_else(|| Error::InvalidData("breakers/index.json has no files".into()))?;
    for file in files {
        let group = json(&str_of(file))?;
        for b in read(&group, false)? {
            if all.iter().any(|x| x.id == b.id) {
                return Err(Error::InvalidData(format!("Breaker listed twice: {}", b.id)));
            }
            all.push(b);
        }
        for r in group.get("reasons").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            let key = r.get("key").map(str_of).unwrap_or_default();
            let text = r.get("text").map(str_of).unwrap_or_default();
            match reasons.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = text,
                None => reasons.push((key, text)),
            }
        }
    }
    Ok(Loaded { all, reasons })
}

/// A file's breakers (breakers.md 1). With `rules_only` (a domain pack, packs.md 2) every
/// breaker must be a rule: a pack never names code.
pub fn read(group: &Value, rules_only: bool) -> Result<Vec<Breaker>> {
    let mut list = Vec::new();
    let breakers = group.get("breakers").and_then(Value::as_array).ok_or_else(|| Error::InvalidData("A breaker file has no breakers".into()))?;
    for b in breakers {
        let o = b.as_object().ok_or_else(|| Error::InvalidData("A breaker is not an object".into()))?;
        let params: Map<String, Value> = o.iter().filter(|(k, _)| !matches!(k.as_str(), "id" | "weight" | "veto" | "text")).map(|(k, v)| (k.clone(), v.clone())).collect();
        let id = o.get("id").map(str_of).unwrap_or_default();
        let rule = if o.get("each").is_some_and(|v| !v.is_null()) { Some(crate::patterns::read_rule(b)?) } else { None };
        if rule.is_none() && (rules_only || !KNOWN.contains(&id.as_str())) {
            return Err(Error::InvalidData(format!("Unknown breaker {id}")));
        }
        list.push(Breaker {
            id,
            group: group.get("group").map(str_of).unwrap_or_default(),
            weight: o.get("weight").and_then(Value::as_f64).unwrap_or(0.0),
            veto: o.get("veto").and_then(Value::as_bool).unwrap_or(false),
            text: o.get("text").map(str_of).unwrap_or_default(),
            params,
            rule,
        });
    }
    Ok(list)
}

/// Every breaker, in index then file order.
pub fn all() -> Result<&'static [Breaker]> {
    Ok(&loaded()?.all)
}

/// The dismissal reasons (`editors.json`): key and text, in file order.
pub fn reasons() -> Result<&'static [(String, String)]> {
    Ok(&loaded()?.reasons)
}

fn reason_text(reasons: &[(String, String)], key: &str) -> Option<String> {
    reasons.iter().find(|(k, _)| k == key).map(|(_, t)| t.clone())
}

fn list(b: &Breaker, key: &str) -> Vec<String> {
    b.params.get(key).and_then(Value::as_array).map(|a| a.iter().map(str_of).collect()).unwrap_or_default()
}

/// A URL's host, lower case, without a leading `www.`.
pub fn domain(url: &str) -> String {
    let mut u = text::lower(url);
    if let Some(at) = u.find("://") {
        u = u[at + 3..].to_string();
    }
    if let Some(end) = u.find(['/', '?', '#', ':']) {
        u.truncate(end);
    }
    match u.strip_prefix("www.") {
        Some(rest) => rest.to_string(),
        None => u,
    }
}

fn in_domains(domain: &str, list: &[String]) -> bool {
    !domain.is_empty() && list.iter().any(|d| domain == d || domain.ends_with(&format!(".{d}")))
}

fn contains_any(text: &str, markers: &[String]) -> bool {
    let t = text::lower(text);
    markers.iter().any(|m| t.contains(m.as_str()))
}

struct Party {
    id: i64,
    name: String,
    kind: String,
}

/// The link's parties: subjects and party objects of its facts, first seen first.
fn parties(facts: &[&Fact]) -> Vec<Party> {
    let mut seen: Vec<Party> = Vec::new();
    for f in facts {
        if !seen.iter().any(|p| p.id == f.subject) {
            seen.push(Party { id: f.subject, name: f.subject_name.clone(), kind: f.subject_kind.clone() });
        }
        if f.object > 0 && !seen.iter().any(|p| p.id == f.object) {
            seen.push(Party { id: f.object, name: f.object_name.clone(), kind: f.object_kind.clone() });
        }
    }
    seen
}

fn parties_of(ids: &[i64], e: &Evidence) -> HashSet<i64> {
    let mut set = HashSet::new();
    for id in ids {
        if let Some(f) = e.by_id.get(id) {
            set.insert(f.subject);
            if f.object > 0 {
                set.insert(f.object);
            }
        }
    }
    set
}

fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut t = template.to_string();
    for (k, v) in values {
        t = t.replace(&format!("{{{k}}}"), v);
    }
    t
}

/// The latest of the facts' dates: replaced only by one certainly later.
fn latest(facts: &[&Fact]) -> String {
    let mut latest = String::new();
    for f in facts.iter().filter(|f| text::len16(&f.date) >= 4) {
        if latest.is_empty() || connections::before(&latest, &f.date) {
            latest = f.date.clone();
        }
    }
    latest
}

fn words(s: &str) -> Vec<String> {
    ontology::norm(s).split(' ').map(str::to_string).collect()
}

/// The lines one breaker writes for a link; none when it does not fire.
pub fn lines(b: &Breaker, link: &Link, facts: &[&Fact], c: &Context, e: &Evidence) -> Result<Vec<String>> {
    let parties = parties(facts);
    if let Some(rule) = &b.rule {
        return Ok(crate::patterns::rule_lines(rule, &b.text, link, facts, &parties.iter().map(|p| p.id).collect::<Vec<_>>(), c));
    }
    let mut lines = Vec::new();
    let source_ids = text::distinct(facts.iter().map(|f| f.source));
    let num = |key: &str, fallback: f64| b.params.get(key).and_then(Value::as_f64).unwrap_or(fallback);
    let other_end = |f: &Fact, me: i64| if f.subject == me { f.object } else { f.subject };
    match b.id.as_str() {
        "norm.base-rate" => {
            let first = facts[0];
            let kind = &first.subject_kind;
            let total = c.subjects(kind, "");
            let users = c.subjects(kind, &first.relation);
            if users as f64 >= num("min", 5.0) && users as f64 >= num("share", 0.3) * total as f64 {
                lines.push(fill(
                    &b.text,
                    &[("count", &users.to_string()), ("total", &total.to_string()), ("party", &first.subject_name), ("phrase", &crate::facts::phrase(&first.relation))],
                ));
            }
        }
        "net.hub-only" => {
            if link.kind == "chain" && parties.len() >= 3 {
                let middle = &parties[1..parties.len() - 1];
                if middle.iter().all(|p| c.graph.degree.get(&p.id).copied().unwrap_or(0) as f64 >= num("degree", 25.0)) {
                    lines.push(fill(&b.text, &[("parties", &middle.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(" and "))]));
                }
            }
        }
        "net.community-internal" => {
            if link.kind == "chain" && parties.len() >= 3 {
                let in_link: HashSet<i64> = parties.iter().map(|p| p.id).collect();
                let (first, last) = (&parties[0], &parties[parties.len() - 1]);
                let (a, z) = (c.circle(first.id), c.circle(last.id));
                let shared = a.iter().filter(|id| z.contains(id) && !in_link.contains(id)).count();
                if shared as f64 >= num("shared", 3.0) {
                    lines.push(fill(&b.text, &[("parties", &format!("{} and {}", first.name, last.name)), ("count", &shared.to_string())]));
                }
            }
        }
        "net.size-artifact" => {
            if source_ids.len() == 1 {
                let count = e.facts_from(source_ids[0]);
                if count as f64 >= num("facts", 25.0) {
                    lines.push(fill(&b.text, &[("source", &e.source_of(source_ids[0]).title), ("count", &count.to_string())]));
                }
            }
        }
        "net.random-baseline" => {
            if link.kind == "chain" && parties.len() >= 2 {
                let start = parties[0].id;
                let near: HashSet<i64> = c.graph.around(start).iter().map(|f| other_end(f, start)).filter(|&id| id > 0).collect();
                let mut reach: HashSet<i64> = near.iter().flat_map(|&n| c.graph.around(n).iter().map(move |f| other_end(f, n))).filter(|&id| id > 0).collect();
                reach.extend(near.iter().copied());
                reach.remove(&start);
                let total = c.graph.names.len() as i64 - 1;
                if total as f64 >= num("min", 20.0) && reach.len() as f64 >= num("share", 0.5) * total as f64 {
                    lines.push(fill(&b.text, &[("party", &parties[0].name), ("count", &reach.len().to_string()), ("total", &total.to_string())]));
                }
            }
        }
        "id.single-word-name" => {
            for p in parties.iter().filter(|p| p.kind == "person" && words(&p.name).len() == 1) {
                lines.push(fill(&b.text, &[("party", &p.name)]));
            }
        }
        "id.common-name" => {
            let surnames = list(b, "surnames");
            for p in parties.iter().filter(|p| p.kind == "person") {
                let w = words(&p.name);
                if (w.len() == 2 || w.len() == 3) && surnames.contains(&w[w.len() - 1]) {
                    lines.push(fill(&b.text, &[("party", &p.name)]));
                }
            }
        }
        "time.uncertain" => {
            if link.kind == "timing" {
                for f in facts.iter().filter(|f| text::len16(&f.date) == 4) {
                    lines.push(fill(&b.text, &[("fact", &f.sentence()), ("date", &f.date)]));
                }
            }
        }
        "time.reporting-date" => {
            for f in facts.iter().filter(|f| text::len16(&f.date) == 10 && e.source_of(f.source).date == f.date) {
                lines.push(fill(&b.text, &[("fact", &f.sentence()), ("date", &f.date)]));
            }
        }
        "time.tie-ended" | "time.before-tie" => {
            let latest = latest(facts);
            if !latest.is_empty() {
                let own: HashSet<i64> = facts.iter().map(|f| f.id).collect();
                for i in 0..parties.len() {
                    for j in i + 1..parties.len() {
                        let (a, z) = (parties[i].id, parties[j].id);
                        let ties: Vec<&Fact> = e
                            .touching(a)
                            .filter(|f| {
                                !own.contains(&f.id)
                                    && f.modality != "not"
                                    && CIRCLE_TIES.contains(&f.relation.as_str())
                                    && ((f.subject == a && f.object == z) || (f.subject == z && f.object == a))
                            })
                            .collect();
                        if ties.is_empty() {
                            continue;
                        }
                        if b.id == "time.tie-ended" && ties.iter().all(|t| !t.until.is_empty() && connections::before(&t.until, &latest)) {
                            lines.push(fill(&b.text, &[("date", &ties[0].until), ("fact", &ties[0].sentence())]));
                        }
                        if b.id == "time.before-tie" && ties.iter().all(|t| !t.date.is_empty() && connections::before(&latest, &t.date)) {
                            lines.push(fill(&b.text, &[("date", &ties[0].date), ("fact", &ties[0].sentence())]));
                        }
                    }
                }
            }
        }
        "src.single-source" => {
            if facts.len() >= 2 && source_ids.len() == 1 {
                lines.push(fill(&b.text, &[("source", &e.source_of(source_ids[0]).title)]));
            }
        }
        "src.not-independent" => {
            let domains: Vec<String> = source_ids.iter().map(|&id| domain(&e.source_of(id).url)).collect();
            if source_ids.len() >= 2 && !domains[0].is_empty() && domains.iter().all(|d| *d == domains[0]) {
                lines.push(fill(&b.text, &[("count", &source_ids.len().to_string()), ("domain", &domains[0])]));
            }
        }
        "src.opinion" => {
            for s in source_ids.iter().map(|&id| e.source_of(id)) {
                if contains_any(&s.url, &list(b, "paths")) || contains_any(&s.title, &list(b, "titles")) {
                    lines.push(fill(&b.text, &[("source", &s.title)]));
                }
            }
        }
        "src.satire-or-fiction" => {
            for s in source_ids.iter().map(|&id| e.source_of(id)) {
                if in_domains(&domain(&s.url), &list(b, "domains")) || contains_any(&s.title, &["satire".to_string()]) {
                    lines.push(fill(&b.text, &[("source", &s.title)]));
                }
            }
        }
        "src.aggregator" => {
            for s in source_ids.iter().map(|&id| e.source_of(id)) {
                if in_domains(&domain(&s.url), &list(b, "domains")) {
                    lines.push(fill(&b.text, &[("source", &s.title), ("domain", &domain(&s.url))]));
                }
            }
        }
        "src.anonymous-only" => {
            for f in facts.iter().filter(|f| contains_any(&f.quote, &list(b, "markers"))) {
                lines.push(fill(&b.text, &[("fact", &f.sentence())]));
            }
        }
        "src.quote-weak" => {
            for f in facts {
                let quote: HashSet<String> = words(&f.quote).into_iter().collect();
                for (name, has) in [(&f.subject_name, true), (&f.object_name, f.object > 0)] {
                    let named: Vec<String> = words(name).into_iter().filter(|w| text::len16(w) >= 3).collect();
                    if has && !named.is_empty() && !named.iter().any(|w| quote.contains(w)) {
                        lines.push(fill(&b.text, &[("fact", &f.sentence()), ("party", name)]));
                    }
                }
            }
        }
        "fact.alleged" | "fact.planned-not-done" => {
            let modality = if b.id == "fact.alleged" { "alleged" } else { "planned" };
            for f in facts.iter().filter(|f| f.modality == modality) {
                lines.push(fill(&b.text, &[("fact", &f.sentence())]));
            }
        }
        "fact.contradicted" => {
            for f in facts {
                if f.modality == "disputed" {
                    lines.push(fill(&b.text, &[("fact", &f.sentence())]));
                    continue;
                }
                if let Some(not) = e.same(f).iter().find(|o| o.source != f.source && o.modality == "not") {
                    let other = b.params.get("text-other").map(str_of).unwrap_or_default();
                    lines.push(fill(&other, &[("source", &e.source_of(not.source).title), ("fact", &f.sentence())]));
                }
            }
        }
        "fact.hedged" => {
            let markers = list(b, "markers");
            for f in facts.iter().filter(|f| f.modality == "reported" || (f.modality == "stated" && contains_any(&f.quote, &markers))) {
                lines.push(fill(&b.text, &[("fact", &f.sentence())]));
            }
        }
        "fact.rumoured" => {
            let markers = list(b, "markers");
            for f in facts.iter().filter(|f| contains_any(&f.quote, &markers)) {
                lines.push(fill(&b.text, &[("fact", &f.sentence())]));
            }
        }
        "fact.amount-mismatch" => {
            for f in facts {
                let amounts = text::distinct(e.same(f).iter().filter(|o| o.modality != "not" && !o.amount.is_empty()).map(|o| o.amount.clone()));
                if amounts.len() >= 2 {
                    lines.push(fill(&b.text, &[("fact", &f.sentence()), ("amounts", &amounts.join(", "))]));
                }
            }
        }
        "ruling.dismissed-similar" => {
            if !link.pattern.is_empty() {
                let needed = b.params.get("count").and_then(Value::as_i64).unwrap_or(2) as usize;
                let similar: Vec<HashSet<i64>> =
                    e.rulings.iter().filter(|r| r.status == "dismissed" && r.pattern == link.pattern).map(|r| parties_of(&r.facts, e)).collect();
                for p in &parties {
                    let n = similar.iter().filter(|s| s.contains(&p.id)).count();
                    if n >= needed {
                        lines.push(fill(&b.text, &[("count", &n.to_string()), ("party", &p.name)]));
                    }
                }
            }
        }
        "ruling.reason" => {
            let reasons = reasons()?;
            for r in e.rulings.iter().filter(|r| r.status == "dismissed") {
                let Some(reason) = reason_text(reasons, &r.reason) else { continue };
                let theirs = parties_of(&r.facts, e);
                let shared: Vec<&str> = parties.iter().filter(|p| theirs.contains(&p.id)).map(|p| p.name.as_str()).collect();
                if shared.len() >= 2 {
                    lines.push(fill(&b.text, &[("parties", &shared.join(" and ")), ("reason", &reason)]));
                }
            }
        }
        "safe.private-individual" => {
            for p in parties.iter().filter(|p| e.fine(p.id) == "person/private individual") {
                lines.push(fill(&b.text, &[("party", &p.name)]));
            }
        }
        "safe.victim" => {
            let kinds = list(b, "kinds");
            for f in facts.iter().filter(|f| crate::facts::family(&f.relation) == "harm" && kinds.contains(&e.fine(f.subject))) {
                lines.push(fill(&b.text, &[("party", &f.subject_name)]));
            }
        }
        "safe.confidential-source" => {
            for f in facts.iter().filter(|f| e.source_of(f.source).confidential && !c.case_sources.contains(&f.source)) {
                lines.push(fill(&b.text, &[("fact", &f.sentence())]));
            }
        }
        "safe.protected-traits" => {
            let kinds = list(b, "kinds");
            let protected = |id: i64| id > 0 && kinds.contains(&e.fine(id));
            if facts.len() >= 2 && facts.iter().all(|f| protected(f.subject) || protected(f.object)) {
                if let Some(p) = parties.iter().find(|p| protected(p.id)) {
                    lines.push(fill(&b.text, &[("party", &p.name)]));
                }
            }
        }
        "safe.guilt-by-association" => {
            let branches = list(b, "branches");
            if !facts.is_empty() && facts.iter().all(|f| branches.iter().any(|br| ontology::under(&f.relation, br))) {
                lines.push(b.text.clone());
            }
        }
        _ => {}
    }
    Ok(lines)
}

/// Weighs links (breakers.md 4): strength, confidence, lines for and against. Links a breaker
/// vetoes, or with confidence under 0.25, are left out.
pub fn judge(links: Vec<Link>, c: &Context, e: &Evidence) -> Result<Vec<Link>> {
    let mut kept = Vec::new();
    for link in links {
        if let Some((w, false)) = weigh(link, c, e)?
            && w.confidence >= 0.25
        {
            kept.push(w);
        }
    }
    Ok(kept)
}

/// One link weighed (breakers.md 4): the link with its strength, confidence and lines for and
/// against, and whether a breaker vetoed it; `None` when none of its facts is known.
pub fn weigh(link: Link, c: &Context, e: &Evidence) -> Result<Option<(Link, bool)>> {
    // The library's breakers, then the domain packs' (packs.md 4).
    let all: &[Breaker] = match &c.breaker_set {
        Some(set) => set,
        None => all()?,
    };
    {
        let facts: Vec<&Fact> = link.facts.iter().filter_map(|id| e.by_id.get(id)).collect();
        if facts.is_empty() {
            return Ok(None);
        }
        let mut support: Vec<String> = Vec::new();
        let mut against: Vec<String> = Vec::new();
        let mut weakest = f64::MAX;
        for f in &facts {
            let mut s = match f.status.as_str() {
                "record" => 2.0,
                "accepted" => 1.5,
                _ => 0.5,
            };
            let others = text::distinct(e.same(f).iter().filter(|o| o.source != f.source && o.modality != "not").map(|o| o.source)).len();
            if others > 0 {
                s += 0.5;
                support.push(format!("{}: also in {others} other source{}", f.sentence(), if others == 1 { "" } else { "s" }));
            }
            weakest = weakest.min(s);
        }
        let sources = text::distinct(facts.iter().map(|f| f.source)).len();
        let mut x = weakest + f64::min(0.75, 0.25 * (sources as f64 - 1.0));
        if sources >= 2 {
            support.push(format!("{sources} independent sources"));
        }
        let (mut accepted, mut dismissed) = (0, 0);
        if !link.pattern.is_empty() {
            for r in e.rulings.iter().filter(|r| r.pattern == link.pattern) {
                if r.status == "accepted" {
                    accepted += 1;
                } else {
                    dismissed += 1;
                }
            }
        }
        let mut record = None;
        if accepted + dismissed > 0 {
            let adjust = 0.5 * ((1.0 + accepted as f64) / (1.0 + dismissed as f64)).ln();
            x += adjust;
            if adjust > 0.0 {
                support.push(format!("Editors accepted {accepted} of {} links like this", accepted + dismissed));
            } else if adjust < 0.0 {
                record = Some(format!("ruling.record\tEditors dismissed {dismissed} of {} links like this", accepted + dismissed));
            }
        }
        let mut veto = false;
        for b in all {
            let lines = lines(b, &link, &facts, c, e)?;
            if lines.is_empty() {
                continue;
            }
            for l in &lines {
                against.push(format!("{}\t{l}", b.id));
            }
            if b.veto {
                veto = true;
                continue;
            }
            let right = e.rulings.iter().filter(|r| r.status == "dismissed" && r.against.contains(&b.id)).count();
            let wrong = e.rulings.iter().filter(|r| r.status == "accepted" && r.against.contains(&b.id)).count();
            let factor = ((1.0 + right as f64) / (1.0 + wrong as f64)).clamp(0.5, 2.0);
            let mut weight = b.weight;
            if b.id == "ruling.reason" {
                let stronger = list(b, "stronger");
                let ps = parties(&facts);
                if e.rulings.iter().any(|r| {
                    r.status == "dismissed" && stronger.contains(&r.reason) && {
                        let theirs = parties_of(&r.facts, e);
                        ps.iter().filter(|p| theirs.contains(&p.id)).count() >= 2
                    }
                }) {
                    weight *= 2.0;
                }
            }
            x -= weight * factor;
        }
        if let Some(r) = record {
            against.push(r);
        }
        let confidence = connections::round3(1.0 / (1.0 + (-x).exp()));
        let score = link.score;
        Ok(Some((
            Link {
                strength: connections::round3(f64::min(1.0, score)),
                confidence,
                score: connections::round3(score * confidence),
                support: support.join("\n"),
                against: against.join("\n"),
                ..link
            },
            veto,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_breakers_load() {
        let all = all().unwrap();
        assert_eq!(all.len(), 31 + all.iter().filter(|b| b.rule.is_some()).count());
        assert_eq!(all[0].id, "id.single-word-name");
        assert!(all.iter().find(|b| b.id == "src.satire-or-fiction").unwrap().veto);
        assert_eq!(reasons().unwrap().len(), 6);
    }

    #[test]
    fn domains_are_hosts() {
        assert_eq!(domain("HTTPS://www.Example.com:8080/a?b"), "example.com");
        assert_eq!(domain("news.example/opinion"), "news.example");
        assert_eq!(domain(""), "");
    }
}
