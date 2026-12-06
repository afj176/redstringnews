//! The scheme harvester (Harvest.cs, `shared/spec/harvest.md`): reads prosecuted, audited and
//! exposed cases from the public record and turns each into a scheme template, its parties made
//! roles and its acts put in order. Templates of the same shape merge, and how many real cases
//! share a shape says how common the scheme is. The merged templates run on every case as
//! patterns, each traceable to its cases.
//!
//! Only the reading is done by the model. Everything from its answer on is exact, so every
//! platform makes the same templates from the same answer.

use crate::desk::{Article, Desk};
use crate::dotnet_json::Json;
use crate::packs::{self, Pack};
use crate::patterns::{self, Set};
use crate::text::{self, re};
use crate::{connections, facts, ontology, Cancel, Error, Result};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Role {
    pub kind: String,
    pub fine: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Act {
    pub relation: String,
    pub subject: i64,
    /// The object's role number, or 0 for no object.
    pub object: i64,
    pub date: String,
}

/// One case's scheme: its words, then its shape (harvest.md 3).
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub name: String,
    pub summary: String,
    pub outcome: String,
    pub caught: String,
    pub flags: Vec<String>,
    pub records: Vec<String>,
    pub defences: Vec<String>,
    pub roles: Vec<Role>,
    pub acts: Vec<Act>,
    pub order: Vec<String>,
    pub key: String,
}

/// Templates of one shape, merged (harvest.md 4).
#[derive(Clone, Debug, PartialEq)]
pub struct Scheme {
    pub id: String,
    pub first: Template,
    pub sources: Vec<i64>,
    pub flags: Vec<String>,
    pub records: Vec<String>,
    pub defences: Vec<String>,
    pub caught: Vec<String>,
    /// Each outcome with how many templates have it, in ordinal order.
    pub outcomes: BTreeMap<String, usize>,
}

impl Scheme {
    /// How many sources the scheme was seen in.
    pub fn count(&self) -> usize {
        self.sources.len()
    }
}

pub const OUTCOMES: [&str; 8] = ["charged", "convicted", "pleaded", "settled", "fined", "debarred", "audited", "other"];

const PARTIES: [&str; 5] = ["person", "organization", "place", "thing", "event"];

/// Hosts of the public record (`shared/harvest/sources.json`); their subdomains count too.
pub fn domains() -> Result<&'static [String]> {
    static DOMAINS: OnceLock<std::result::Result<Vec<String>, String>> = OnceLock::new();
    DOMAINS
        .get_or_init(|| {
            let load = || -> Result<Vec<String>> {
                let v: Value = serde_json::from_str(&crate::shared::text("harvest/sources.json")?)?;
                Ok(v.get("domains").and_then(Value::as_array).map(|a| a.iter().map(|d| d.as_str().map_or_else(|| d.to_string(), str::to_string)).collect()).unwrap_or_default())
            };
            load().map_err(|e| e.to_string())
        })
        .as_ref()
        .map(Vec::as_slice)
        .map_err(|e| Error::InvalidData(e.clone()))
}

/// The feeds of enforcement news an editor can follow in one step (harvest.md 7.1), each a name
/// and an address, in file order.
pub fn feeds() -> Result<&'static [(String, String)]> {
    static FEEDS: OnceLock<std::result::Result<Vec<(String, String)>, String>> = OnceLock::new();
    FEEDS
        .get_or_init(|| {
            let load = || -> Result<Vec<(String, String)>> {
                let v: Value = serde_json::from_str(&crate::shared::text("harvest/sources.json")?)?;
                let field = |f: &Value, key: &str| f.get(key).and_then(Value::as_str).unwrap_or("").to_string();
                Ok(v.get("feeds").and_then(Value::as_array).map(|a| a.iter().map(|f| (field(f, "name"), field(f, "url"))).collect()).unwrap_or_default())
            };
            load().map_err(|e| e.to_string())
        })
        .as_ref()
        .map(Vec::as_slice)
        .map_err(|e| Error::InvalidData(e.clone()))
}

/// How many records of the wire are read after one refresh (harvest.md 7.2).
pub const EACH_REFRESH: usize = 5;

/// Whether a source is from the public record of enforcement (harvest.md 2).
pub fn is_record(url: &str) -> bool {
    let host = crate::breakers::domain(url);
    !host.is_empty() && domains().unwrap_or(&[]).iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// A text with every run of white space one space, trimmed, cut to `most` UTF-16 units with
/// trailing white space trimmed.
fn clean(s: &str, most: usize) -> String {
    let t = text::squash(s);
    if text::len16(&t) > most { text::left16(&t, most).trim_end().to_string() } else { t }
}

/// `string.Equals(a, b, StringComparison.OrdinalIgnoreCase)`.
fn same(a: &str, b: &str) -> bool {
    a.chars().map(text::upper_char).eq(b.chars().map(text::upper_char))
}

fn clean_list(list: Option<&Value>, each: usize, most: usize) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for n in list.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
        let s = clean(n.as_str().unwrap_or(""), each);
        if !s.is_empty() && !kept.iter().any(|k| same(k, &s)) && kept.len() < most {
            kept.push(s);
        }
    }
    kept
}

/// A party name: white space runs one space, trimmed, lower case.
fn party_name(s: &str) -> String {
    text::lower(&text::squash(s))
}

/// A party's role number (from 1), adding it as the next role the first time; 0 for none.
fn role_of<'a>(names: &mut Vec<&'a str>, roles: &mut Vec<Role>, n: &'a str, kind: &str, fine: &str) -> i64 {
    if n.is_empty() {
        return 0;
    }
    let i = names.iter().position(|x| *x == n).unwrap_or_else(|| {
        names.push(n);
        roles.push(Role { kind: kind.to_string(), fine: fine.to_string() });
        names.len() - 1
    });
    i as i64 + 1
}

struct Raw {
    s: String,
    s_kind: String,
    s_fine: String,
    rel: String,
    o: String,
    o_kind: String,
    o_fine: String,
    date: String,
}

/// A case's template from the model's answer (harvest.md 3), or `None` when the answer has no
/// scheme of at least two acts between at least two parties.
pub fn read(answer: &str) -> Option<Template> {
    let root: Value = serde_json::from_str(answer).ok()?;
    if !root.is_object() {
        return None;
    }
    let scheme = root.get("Scheme").filter(|s| s.is_object());
    let field = |key: &str| scheme.and_then(|s| s.get(key)).and_then(Value::as_str).unwrap_or("");
    let name = clean(field("Name"), 80);
    if name.is_empty() {
        return None;
    }
    let outcome = text::lower(&clean(field("Outcome"), 20));
    let mut acts: Vec<Raw> = Vec::new();
    for f in facts::parse(answer) {
        if f.modality == "not" || f.modality == "planned" || !PARTIES.contains(&f.subject_kind.as_str()) {
            continue;
        }
        let s = party_name(&f.subject);
        if s.is_empty() {
            continue;
        }
        let relation = ontology::map(&f.relation, &f.family);
        if relation == "other" {
            continue;
        }
        let object = party_name(&f.object);
        let party = PARTIES.contains(&f.object_kind.as_str()) && !object.is_empty();
        let o = if party { object } else { String::new() };
        if o == s {
            continue;
        }
        acts.push(Raw {
            s_fine: ontology::fine(&f.subject_type, &f.subject_kind),
            s,
            s_kind: f.subject_kind.clone(),
            rel: relation,
            o,
            o_kind: if party { f.object_kind.clone() } else { String::new() },
            o_fine: if party { ontology::fine(&f.object_type, &f.object_kind) } else { String::new() },
            date: facts::day(&f.date),
        });
    }
    if acts.is_empty() {
        return None;
    }
    // Joined to the first act, in order; each act once; at most six.
    let mut joined: HashSet<&str> = HashSet::from([acts[0].s.as_str()]);
    if !acts[0].o.is_empty() {
        joined.insert(&acts[0].o);
    }
    let mut keep = vec![0usize];
    let mut grew = true;
    while grew {
        grew = false;
        for (i, a) in acts.iter().enumerate().skip(1) {
            if !keep.contains(&i) && (joined.contains(a.s.as_str()) || !a.o.is_empty() && joined.contains(a.o.as_str())) {
                keep.push(i);
                joined.insert(&a.s);
                if !a.o.is_empty() {
                    joined.insert(&a.o);
                }
                grew = true;
            }
        }
    }
    keep.sort_unstable();
    let mut seen: HashSet<(&str, &str, &str)> = HashSet::new();
    let kept: Vec<&Raw> = keep.iter().map(|&i| &acts[i]).filter(|a| seen.insert((&a.rel, &a.s, &a.o))).take(6).collect();
    // Roles: each party the first time it appears, subject then object, numbered from 1.
    let mut names: Vec<&str> = Vec::new();
    let mut roles: Vec<Role> = Vec::new();
    let mut shaped: Vec<Act> = Vec::new();
    for a in &kept {
        let s = role_of(&mut names, &mut roles, &a.s, &a.s_kind, &a.s_fine);
        let o = role_of(&mut names, &mut roles, &a.o, &a.o_kind, &a.o_fine);
        shaped.push(Act { relation: a.rel.clone(), subject: s, object: o, date: a.date.clone() });
    }
    if shaped.len() < 2 || roles.len() < 2 {
        return None;
    }
    let mut order = Vec::new();
    for i in 0..shaped.len() {
        for j in i + 1..shaped.len() {
            if connections::before(&shaped[i].date, &shaped[j].date) {
                order.push(format!("a{} before a{}", i + 1, j + 1));
            } else if connections::before(&shaped[j].date, &shaped[i].date) {
                order.push(format!("a{} before a{}", j + 1, i + 1));
            }
        }
    }
    let key = format!(
        "{}|{}|{}",
        shaped.iter().map(|a| format!("{}(p{},{})", a.relation, a.subject, if a.object > 0 { format!("p{}", a.object) } else { String::new() })).collect::<Vec<_>>().join(";"),
        roles.iter().enumerate().map(|(i, r)| format!("p{}:{}", i + 1, r.kind)).collect::<Vec<_>>().join(","),
        order.join(",")
    );
    Some(Template {
        name,
        summary: clean(field("Summary"), 300),
        outcome: if OUTCOMES.contains(&outcome.as_str()) { outcome } else { "other".into() },
        caught: clean(field("Caught"), 200),
        flags: clean_list(scheme.and_then(|s| s.get("Flags")), 120, 8),
        records: clean_list(scheme.and_then(|s| s.get("Records")), 120, 6),
        defences: clean_list(scheme.and_then(|s| s.get("Defences")), 120, 6),
        roles,
        acts: shaped,
        order,
        key,
    })
}

/// A template as stored (harvest.md 5): compact, with the default encoder (json-encoding.md).
pub fn to_json(t: &Template) -> String {
    Json::object()
        .with("Name", &t.name)
        .with("Summary", &t.summary)
        .with("Outcome", &t.outcome)
        .with("Caught", &t.caught)
        .with("Flags", t.flags.clone())
        .with("Records", t.records.clone())
        .with("Defences", t.defences.clone())
        .with("Roles", Json::Array(t.roles.iter().map(|r| Json::object().with("Kind", &r.kind).with("Fine", &r.fine)).collect()))
        .with(
            "Acts",
            Json::Array(t.acts.iter().map(|a| Json::object().with("Relation", &a.relation).with("Subject", a.subject).with("Object", a.object).with("Date", &a.date)).collect()),
        )
        .with("Order", t.order.clone())
        .with("Key", &t.key)
        .to_compact()
}

/// A stored template read back.
pub fn from_json(s: &str) -> Result<Template> {
    let v: Value = serde_json::from_str(s)?;
    let text_of = |n: &Value, key: &str| n.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let list = |key: &str| -> Vec<String> { v.get(key).and_then(Value::as_array).map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default() };
    let items = |key: &str| -> &[Value] { v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) };
    Ok(Template {
        name: text_of(&v, "Name"),
        summary: text_of(&v, "Summary"),
        outcome: text_of(&v, "Outcome"),
        caught: text_of(&v, "Caught"),
        flags: list("Flags"),
        records: list("Records"),
        defences: list("Defences"),
        roles: items("Roles").iter().map(|r| Role { kind: text_of(r, "Kind"), fine: text_of(r, "Fine") }).collect(),
        acts: items("Acts")
            .iter()
            .map(|a| Act {
                relation: text_of(a, "Relation"),
                subject: a.get("Subject").and_then(Value::as_i64).unwrap_or(0),
                object: a.get("Object").and_then(Value::as_i64).unwrap_or(0),
                date: text_of(a, "Date"),
            })
            .collect(),
        order: list("Order"),
        key: text_of(&v, "Key"),
    })
}

fn slug(name: &str) -> String {
    let mut s = re!("[^a-z0-9]+").replace_all(&text::lower(name), "-").trim_matches('-').to_string();
    if text::len16(&s) > 60 {
        s = text::left16(&s, 60).trim_matches('-').to_string();
    }
    if s.is_empty() { "scheme".into() } else { s }
}

fn union<'a>(lists: impl IntoIterator<Item = &'a [String]>, most: usize) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for s in lists.into_iter().flatten() {
        if !all.iter().any(|k| same(k, s)) && all.len() < most {
            all.push(s.clone());
        }
    }
    all
}

/// Merges templates of the same shape (harvest.md 4). `harvests` are the cases' templates by
/// source; schemes come in the order their first source does.
pub fn library(harvests: &[(i64, Template)]) -> Vec<Scheme> {
    let mut sorted: Vec<&(i64, Template)> = harvests.iter().collect();
    sorted.sort_by_key(|h| h.0);
    let mut groups: Vec<Vec<&(i64, Template)>> = Vec::new();
    let mut by_key: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for h in sorted {
        match by_key.get(h.1.key.as_str()) {
            Some(&g) => groups[g].push(h),
            None => {
                by_key.insert(&h.1.key, groups.len());
                groups.push(vec![h]);
            }
        }
    }
    let mut ids: HashSet<String> = HashSet::new();
    let mut schemes = Vec::new();
    for g in groups {
        let slug = slug(&g[0].1.name);
        let mut id = format!("harvest.{slug}");
        let mut n = 2;
        while !ids.insert(id.clone()) {
            id = format!("harvest.{slug}-{n}");
            n += 1;
        }
        let mut outcomes = BTreeMap::new();
        for (_, t) in g.iter().map(|h| (h.0, &h.1)) {
            *outcomes.entry(t.outcome.clone()).or_insert(0) += 1;
        }
        let caught: Vec<Vec<String>> = g.iter().map(|h| if h.1.caught.is_empty() { Vec::new() } else { vec![h.1.caught.clone()] }).collect();
        schemes.push(Scheme {
            id,
            first: g[0].1.clone(),
            sources: text::distinct(g.iter().map(|h| h.0)),
            flags: union(g.iter().map(|h| h.1.flags.as_slice()), 12),
            records: union(g.iter().map(|h| h.1.records.as_slice()), 12),
            defences: union(g.iter().map(|h| h.1.defences.as_slice()), 12),
            caught: union(caught.iter().map(Vec::as_slice), 6),
            outcomes,
        });
    }
    schemes
}

/// A scheme as a pattern (harvest.md 6).
pub fn pattern(s: &Scheme) -> Value {
    let t = &s.first;
    let mut match_ = Vec::new();
    for (i, a) in t.acts.iter().enumerate() {
        let family = ontology::get(&a.relation).is_some_and(|r| r.parent.is_empty());
        let mut slot = Map::new();
        slot.insert("as".into(), Value::from(format!("a{}", i + 1)));
        slot.insert("relation".into(), Value::from(vec![if family { format!("under:{}", a.relation) } else { a.relation.clone() }]));
        slot.insert("subject".into(), Value::from(format!("p{}", a.subject)));
        if a.object > 0 {
            slot.insert("object".into(), Value::from(format!("p{}", a.object)));
        }
        match_.push(Value::Object(slot));
    }
    let mut where_ = Vec::new();
    for (i, r) in t.roles.iter().enumerate() {
        if re!(r"^\w+$").is_match(&r.kind) {
            where_.push(Value::from(format!("kind(p{}) is {}", i + 1, r.kind)));
        }
    }
    where_.extend(t.order.iter().map(|o| Value::from(o.as_str())));
    let cases = if s.count() == 1 { "1 case".to_string() } else { format!("{} cases", s.count()) };
    let acts = (0..t.acts.len()).map(|i| format!("{{a{n}.subject}} {{a{n}.phrase}} {{a{n}.target}}", n = i + 1)).collect::<Vec<_>>().join("; ");
    let strength = 1.0 + 0.1 * (s.count().saturating_sub(1).min(5) as f64);
    // A whole strength is written as an integer, as .NET writes the double.
    let strength = if strength.fract() == 0.0 { Value::from(strength as i64) } else { Value::from(strength) };
    serde_json::json!({
        "id": s.id,
        "name": s.id,
        "title": format!("{} ({cases} on the record): {acts}", t.name),
        "why": format!("{}A scheme seen in {cases} on the public record. Like every lead, it is a reason to look, not a finding.", if t.summary.is_empty() { String::new() } else { format!("{} ", t.summary) }),
        "strength": strength,
        "dated": t.acts.iter().all(|a| text::len16(&a.date) >= 4),
        "match": match_,
        "where": where_,
    })
}

/// The harvested schemes as one set, run after the packs and before the library (harvest.md 6).
pub fn set(schemes: &[Scheme]) -> Result<Set> {
    patterns::named(&schemes.iter().map(pattern).collect::<Vec<_>>())
}

/// The wire's records of enforcement not read yet (harvest.md 7.2): newest first, as the wire
/// lists them, at most `most`.
pub fn waiting(desk: &Desk, most: usize) -> Result<Vec<Article>> {
    let mut found = Vec::new();
    for a in desk.articles()? {
        if found.len() >= most {
            break;
        }
        if is_record(&a.url) && !desk.harvested(a.id)? {
            found.push(a);
        }
    }
    Ok(found)
}

/// After a refresh: reads the records waiting on the wire. A wire item often holds only a
/// summary, so a body under 1500 characters is replaced by the page's own text when the page
/// opens and says more. The model is made ready first, as an investigation does. Returns how
/// many templates were kept.
pub fn wire(desk: &Desk, models: &mut dyn crate::llm::Chat, log: &dyn Fn(&str), cancel: &Cancel) -> Result<usize> {
    let waiting = waiting(desk, EACH_REFRESH)?;
    if waiting.is_empty() {
        return Ok(0);
    }
    models.ready(&desk.setting("model")?, log, cancel)?;
    let mut full = Vec::new();
    for mut a in waiting {
        if text::len16(&a.body) < 1500 {
            match crate::research::open(&a.url, cancel) {
                Ok(page) => {
                    if text::len16(&page.body) > text::len16(&a.body) {
                        a.body = page.body;
                    }
                }
                // A page that does not open leaves the body as it is.
                Err(Error::Http(..) | Error::Timeout(_) | Error::InvalidData(_) | Error::Io(_) | Error::Argument(_)) if !cancel.is_cancelled() => {}
                Err(e) => return Err(e),
            }
        }
        full.push(a);
    }
    run(desk, models, &full, log, cancel)
}

/// Reads the sources of the public record not read before (harvest.md 7), and keeps each one's
/// template, or that it has none. Returns how many templates were kept.
pub fn run(desk: &Desk, models: &dyn crate::llm::Chat, sources: &[Article], log: &dyn Fn(&str), cancel: &Cancel) -> Result<usize> {
    let mut todo = Vec::new();
    for a in sources {
        if is_record(&a.url) && !desk.harvested(a.id)? {
            todo.push(a);
        }
    }
    let mut kept = 0;
    for a in todo {
        log(&format!("Reading the scheme in: {}", a.title));
        let window = ((models.context() as i64 - 2400) * 3).clamp(3000, 24000) as usize;
        let body = if text::len16(&a.body) > window { text::left16(&a.body, window) } else { a.body.clone() };
        let prompt = crate::shared::prompt("harvest-extract.txt")?.replace("{{title}}", &a.title).replace("{{date}}", &a.date).replace("{{text}}", &body);
        let answer = models.chat(&crate::shared::prompt("harvest-system.txt")?, &prompt, cancel, Some(&crate::llm::schema("harvest-schema.json")?), 3000)?;
        let t = read(&answer);
        desk.add_harvest(a.id, t.as_ref())?;
        if t.is_some() {
            kept += 1;
        }
    }
    Ok(kept)
}

impl Desk {
    /// Keeps a source's template, or that it has none (harvest.md 5).
    pub fn add_harvest(&self, source: i64, template: Option<&Template>) -> Result<()> {
        let json = template.map(to_json).unwrap_or_default();
        let key = template.map(|t| t.key.clone()).unwrap_or_default();
        self.exec(
            "INSERT INTO harvests(source,template,key) VALUES($p0,$p1,$p2) ON CONFLICT(source) DO UPDATE SET template=excluded.template,key=excluded.key",
            &[&source, &json, &key],
        )?;
        Ok(())
    }

    /// Whether every feed of enforcement news is on the wire (harvest.md 7.1).
    pub fn follows_enforcement(&self) -> Result<bool> {
        let have: HashSet<String> = self.feeds()?.into_iter().map(|f| f.url).collect();
        for (_, url) in feeds()? {
            if !have.contains(Desk::web_url(url)?.as_str()) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Adds the feeds of enforcement news not on the wire yet, named; returns how many were added.
    pub fn follow_enforcement(&self) -> Result<usize> {
        let have: HashSet<String> = self.feeds()?.into_iter().map(|f| f.url).collect();
        let mut added = 0;
        for (name, url) in feeds()? {
            let address = Desk::web_url(url)?.to_string();
            if have.contains(&address) {
                continue;
            }
            self.add_feed(&address)?;
            self.exec("UPDATE feeds SET name=$p1 WHERE url=$p0 AND ifnull(name,'')=''", &[&address, name])?;
            added += 1;
        }
        Ok(added)
    }

    /// Whether a source was read by the harvester.
    pub fn harvested(&self, source: i64) -> Result<bool> {
        Ok(!self.read("SELECT 1 FROM harvests WHERE source=$p0", &[&source], |_| Ok(()))?.is_empty())
    }

    /// Every source's template, by source.
    pub fn harvests(&self) -> Result<Vec<(i64, Template)>> {
        let rows = self.read("SELECT source,template FROM harvests WHERE template<>'' ORDER BY source", &[], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        rows.into_iter().map(|(s, t)| Ok((s, from_json(&t)?))).collect()
    }

    /// The harvested schemes, merged by shape.
    pub fn harvest_library(&self) -> Result<Vec<Scheme>> {
        Ok(library(&self.harvests()?))
    }

    /// Writes the harvested schemes as a pack (harvest.md 8), each traceable to its cases: the
    /// pack's sources are the titles and addresses of the cases behind them.
    pub fn export_harvest(&self, folder: &Path, id: &str, name: &str, author: &str, about: &str) -> Result<Pack> {
        let schemes = self.harvest_library()?;
        let mut patterns_ = Vec::new();
        for s in &schemes {
            let mut p = pattern(s);
            let rest = s.id.strip_prefix("harvest.").unwrap_or(&s.id);
            if let Some(o) = p.as_object_mut() {
                o.insert("id".into(), Value::String(format!("{id}.{rest}")));
                o.insert("name".into(), Value::String(format!("{id}.{rest}")));
            }
            patterns_.push(p);
        }
        let mut ids = text::distinct(schemes.iter().flat_map(|s| s.sources.iter().copied()));
        ids.sort_unstable();
        let mut sources = Vec::new();
        for source in ids {
            if let Some(a) = self.article_by_id(source)? {
                sources.push(format!("{} ({})", a.title, a.url));
            }
        }
        if sources.is_empty() {
            sources.push(format!("Schemes harvested by {author}"));
        }
        packs::write_pack(folder, id, name, author, about, &sources, patterns_, "chain")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaning() {
        assert_eq!(clean("  a \t\n b  ", 80), "a b");
        assert_eq!(clean("abc def", 4), "abc");
        assert_eq!(clean_list(Some(&serde_json::json!(["A", "a", 3, " ", "b"])), 10, 8), ["A", "b"]);
        assert_eq!(clean_list(Some(&serde_json::json!("x")), 10, 8), Vec::<String>::new());
        assert_eq!(slug("Kickbacks for County Paving!"), "kickbacks-for-county-paving");
        assert_eq!(slug("!!!"), "scheme");
    }

    #[test]
    fn not_a_scheme() {
        assert!(read("[1]").is_none());
        assert!(read("not json").is_none());
        assert!(read(r#"{"Scheme":{"Name":5}}"#).is_none());
        assert!(read(r#"{"Scheme":{"Name":"x"},"Facts":[]}"#).is_none());
    }
}
