//! Predicted ties, learned patterns and the brainstorm (Learn.cs, `shared/spec/learn.md`).
//!
//! - Learn (§2): a connection an editor accepts becomes a pattern, and every later search looks
//!   for its twin.
//! - Predict (§3): two parties tied to the same others, but not to each other, are probably tied.
//!   A prediction is never a fact; it becomes a research step.
//! - Brainstorm (§4): the model imagines connections freely; nothing it says reaches the board
//!   unless facts on record bear out every act of it. The rest become research steps.

use crate::connections::{self, round3};
use crate::desk::Desk;
use crate::dotnet_json::{self, Json};
use crate::memory::{Fact, Link};
use crate::patterns::{self, Context};
use crate::text::{self, re};
use crate::{breakers, ontology, Cancel, Result};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// Ordinal (UTF-16) comparison, as .NET's `StringComparer.Ordinal`.
fn ordinal(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// A text with every run of white space one space, trimmed, cut to `most` UTF-16 units with
/// trailing white space trimmed.
fn clean(s: &str, most: usize) -> String {
    let t = text::squash(s);
    if text::len16(&t) > most { text::left16(&t, most).trim_end().to_string() } else { t }
}

/// A name key: white space runs one space, trimmed, lower case.
fn key(s: &str) -> String {
    text::lower(&text::squash(s))
}

// ---- Learned patterns (learn.md 2) ---------------------------------------------------------

/// Where a link's pattern came from, for the reader (learn.md 2.1): what this newsroom learned
/// or named, the public record, a pack by its name, or `""` for the app's own library.
pub fn origin<'a>(pattern: &str, packs: impl IntoIterator<Item = &'a crate::packs::Pack>) -> String {
    if pattern.starts_with("learned.") {
        return "Learned here".into();
    }
    if pattern.starts_with("named.") {
        return "Named here".into();
    }
    if pattern.starts_with("harvest.") {
        return "From the public record".into();
    }
    match pattern.find('.') {
        Some(dot) if dot > 0 => packs.into_iter().find(|p| p.id == pattern[..dot]).map(|p| p.name.clone()).unwrap_or_default(),
        _ => String::new(),
    }
}

/// The pattern learned from an accepted link's facts, or `None` when there are none. Its id is
/// `learned.` and the link's pattern (or kind) made a slug; `taken` are ids in use.
pub fn learned_pattern(link: &Link, facts: &[Fact], taken: &HashSet<String>) -> Option<Value> {
    let mut p = patterns::generalise("learned", facts)?;
    let from = if link.pattern.is_empty() { &link.kind } else { &link.pattern };
    let mut slug = re!("[^a-z0-9]+").replace_all(&text::lower(from), "-").trim_matches('-').to_string();
    if slug.is_empty() {
        slug = "link".into();
    }
    let mut id = format!("learned.{slug}");
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("learned.{slug}-{n}");
        n += 1;
    }
    let title = (0..facts.len()).map(|i| format!("{{a{n}.subject}} {{a{n}.phrase}} {{a{n}.target}}", n = i + 1)).collect::<Vec<_>>().join("; ");
    let o = p.as_object_mut()?;
    o.insert("id".into(), Value::String(id.clone()));
    o.insert("name".into(), Value::String(id));
    o.insert("title".into(), Value::String(format!("Like a connection editors accepted: {title}")));
    o.insert("why".into(), Value::String("Editors accepted a connection of this shape before. Like every lead, it is a reason to look, not a finding.".into()));
    Some(p)
}

/// A pattern's shape: its slots and tests as compact JSON (the default encoder), joined by `|`.
pub fn shape(p: &Value) -> String {
    format!("{}|{}", dotnet_json::compact(&dotnet_json::from_value(&p["match"])), dotnet_json::compact(&dotnet_json::from_value(&p["where"])))
}

// ---- Predicted ties (learn.md 3) -----------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Tie {
    pub a: i64,
    pub b: i64,
    pub common: Vec<i64>,
    pub score: f64,
    pub question: String,
    pub argument: String,
}

/// At most this many ties are predicted for a case.
pub const MOST_TIES: usize = 5;

/// Parties tied to more than this many others say little about who else is tied.
pub const HUB: usize = 60;

const KINDS: [&str; 2] = ["person", "organization"];

/// A party's neighbours: the other parties of the facts that touch it, ordered by id.
fn near(c: &Context, memo: &mut HashMap<i64, Rc<BTreeSet<i64>>>, p: i64) -> Rc<BTreeSet<i64>> {
    memo.entry(p)
        .or_insert_with(|| {
            let mut s: BTreeSet<i64> = c.graph.around(p).iter().map(|f| if f.subject == p { f.object } else { f.subject }).collect();
            s.remove(&p);
            Rc::new(s)
        })
        .clone()
}

/// The case's predicted ties, best first (learn.md 3).
pub fn ties(c: &Context) -> Vec<Tie> {
    let mut memo: HashMap<i64, Rc<BTreeSet<i64>>> = HashMap::new();
    let mut parties: Vec<i64> = Vec::new();
    for f in &c.in_case {
        for p in if f.object > 0 { vec![f.subject, f.object] } else { vec![f.subject] } {
            if !parties.contains(&p) {
                parties.push(p);
            }
        }
    }
    let mut seen: HashSet<(i64, i64)> = HashSet::new();
    let mut ties = Vec::new();
    for &a in &parties {
        if !KINDS.contains(&c.kind(a)) {
            continue;
        }
        let mine = near(c, &mut memo, a);
        let mut others: BTreeSet<i64> = BTreeSet::new();
        for &n in mine.iter() {
            let around = near(c, &mut memo, n);
            if around.len() <= HUB {
                others.extend(around.iter().copied());
            }
        }
        for b in others {
            if b == a || mine.contains(&b) || !KINDS.contains(&c.kind(b)) || !seen.insert((a.min(b), a.max(b))) {
                continue;
            }
            let theirs = near(c, &mut memo, b);
            let mut common = Vec::new();
            for &n in mine.iter() {
                if theirs.contains(&n) && near(c, &mut memo, n).len() <= HUB {
                    common.push(n);
                }
            }
            if common.len() < 2 {
                continue;
            }
            let mut score = 0.0;
            for &n in &common {
                score += 1.0 / near(c, &mut memo, n).len() as f64;
            }
            ties.push(Tie { a, b, common, score: round3(score), question: String::new(), argument: String::new() });
        }
    }
    let name = |p: i64| c.graph.names.get(&p).cloned().unwrap_or_default();
    ties.sort_by(|x, y| y.score.total_cmp(&x.score).then_with(|| ordinal(&name(x.a), &name(y.a))).then_with(|| ordinal(&name(x.b), &name(y.b))));
    ties.truncate(MOST_TIES);
    for t in &mut ties {
        t.question = question(t, c);
        t.argument = format!("{} {}", name(t.a), name(t.b));
    }
    ties
}

fn question(t: &Tie, c: &Context) -> String {
    let g = &c.graph;
    let name = |p: i64| g.names.get(&p).cloned().unwrap_or_default();
    let common: HashSet<i64> = t.common.iter().copied().collect();
    let mut years = Vec::new();
    for end in [t.a, t.b] {
        for f in g.around(end) {
            if common.contains(&if f.subject == end { f.object } else { f.subject }) {
                if let Some(w) = connections::when(&f.date) {
                    years.push(w.0);
                }
            }
        }
    }
    let span = match (years.iter().min(), years.iter().max()) {
        (Some(lo), Some(hi)) if lo == hi => format!(" ({lo})"),
        (Some(lo), Some(hi)) => format!(" ({lo}–{hi})"),
        _ => String::new(),
    };
    let mut names: Vec<String> = t.common.iter().map(|&p| name(p)).collect();
    names.sort_by(|x, y| ordinal(x, y));
    let list = if names.len() <= 3 {
        format!("{} and {}", names[..names.len() - 1].join(", "), names[names.len() - 1])
    } else {
        format!("{} and {} more", names[..3].join(", "), names.len() - 3)
    };
    format!("Is there a tie between {} and {}{span}? Both are tied to {list}.", name(t.a), name(t.b))
}

// ---- The brainstorm (learn.md 4) -----------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Act {
    pub subject: String,
    pub relation: String,
    pub object: String,
}

impl Act {
    pub fn new(subject: &str, relation: &str, object: &str) -> Act {
        Act { subject: subject.into(), relation: relation.into(), object: object.into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Idea {
    pub text: String,
    pub acts: Vec<Act>,
    pub question: String,
    pub tool: String,
    pub argument: String,
}

impl Idea {
    pub fn new(text: &str, acts: Vec<Act>, question: &str, tool: &str, argument: &str) -> Idea {
        Idea { text: text.into(), acts, question: question.into(), tool: tool.into(), argument: argument.into() }
    }
}

/// At most this many ideas are kept from one answer.
pub const MOST_IDEAS: usize = 8;

/// At most this many brainstormed links are shown.
pub const SHOWN: usize = 5;

/// A member's field: its text when it is a JSON string, else "".
fn field<'v>(n: Option<&'v Value>, key: &str) -> &'v str {
    n.filter(|n| n.is_object()).and_then(|n| n.get(key)).and_then(Value::as_str).unwrap_or("")
}

/// The ideas in the model's answer (learn.md 4.1).
pub fn read(answer: &str) -> Vec<Idea> {
    let Ok(root) = serde_json::from_str::<Value>(answer) else { return Vec::new() };
    let mut ideas: Vec<Idea> = Vec::new();
    let members = root.as_object().and_then(|o| o.get("Ideas")).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    for n in members {
        if !n.is_object() {
            continue;
        }
        let text_ = clean(field(Some(n), "Idea"), 200);
        if text_.is_empty() || ideas.iter().any(|i| i.text == text_) {
            continue;
        }
        let mut acts = Vec::new();
        for a in n.get("Acts").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            let act = Act { subject: clean(field(Some(a), "Subject"), 120), relation: clean(field(Some(a), "Relation"), 80), object: clean(field(Some(a), "Object"), 120) };
            if !act.subject.is_empty() && !act.relation.is_empty() && !act.object.is_empty() && acts.len() < 4 {
                acts.push(act);
            }
        }
        let look = n.get("Look");
        let tool = text::lower(&clean(field(look, "Tool"), 20));
        ideas.push(Idea {
            text: text_,
            acts,
            question: clean(field(look, "Question"), 200),
            tool: if crate::lenses::TOOLS.contains(&tool.as_str()) { tool } else { "web".into() },
            argument: clean(field(look, "Argument"), 120),
        });
        if ideas.len() == MOST_IDEAS {
            break;
        }
    }
    ideas
}

/// The facts that bear an idea out, one per act, or `None` (learn.md 4.2): each act's parties
/// named as on record, a fact between them (either way round) whose relation falls under the
/// act's, each fact once, and at least one from the case's own sources.
pub fn proof<'c>(idea: &Idea, c: &'c Context) -> Option<Vec<&'c Fact>> {
    if idea.acts.is_empty() {
        return None;
    }
    let mut used: Vec<&Fact> = Vec::new();
    for act in &idea.acts {
        let relation = ontology::map(&act.relation, "");
        if relation == "other" {
            return None;
        }
        let (s, o) = (key(&act.subject), key(&act.object));
        let mut found: Option<&Fact> = None;
        for f in &c.graph.facts {
            if f.object == 0 || used.iter().any(|u| u.id == f.id) || !ontology::under(&f.relation, &relation) {
                continue;
            }
            let (fs, fo) = (key(&f.subject_name), key(&f.object_name));
            if (fs == s && fo == o || fs == o && fo == s) && found.map_or(true, |x| f.id < x.id) {
                found = Some(f);
            }
        }
        used.push(found?);
    }
    if used.iter().any(|f| c.case_sources.contains(&f.source)) { Some(used) } else { None }
}

/// The ideas facts bear out, as links weighed like any other (learn.md 4.2).
pub fn links(ideas: &[Idea], c: &Context) -> Result<Vec<Link>> {
    let mut found: Vec<Link> = Vec::new();
    for idea in ideas {
        let Some(facts) = proof(idea, c) else { continue };
        let ids: Vec<i64> = facts.iter().map(|f| f.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        let signature = format!("brainstorm:{}", sorted.iter().map(i64::to_string).collect::<Vec<_>>().join(","));
        if found.iter().any(|l| l.signature == signature) {
            continue;
        }
        found.push(Link {
            kind: "brainstorm".into(),
            signature,
            title: format!("Imagined, then found on the record: {}", idea.text),
            detail: facts.iter().map(|f| f.sentence()).collect::<Vec<_>>().join("\n"),
            facts: ids,
            score: 0.5,
            status: "new".into(),
            pattern: "brainstorm".into(),
            ..Link::default()
        });
    }
    let mut kept = match &c.evidence {
        Some(e) => breakers::judge(found, c, e)?,
        None => found,
    };
    kept.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| ordinal(&a.signature, &b.signature)));
    kept.truncate(SHOWN);
    Ok(kept)
}

/// What the model is shown of a case: its facts, then those touching its parties, at most 60.
pub fn lines(c: &Context) -> String {
    let mut facts: Vec<&Fact> = c.in_case.iter().collect();
    let mut ids: HashSet<i64> = facts.iter().map(|f| f.id).collect();
    for f in &c.graph.facts {
        if !ids.contains(&f.id) && (c.is_actor(f.subject) || f.object > 0 && c.is_actor(f.object)) {
            ids.insert(f.id);
            facts.push(f);
        }
    }
    // Each fact's sentence carries its date and modality.
    facts.iter().take(60).map(|f| format!("- {}", f.sentence())).collect::<Vec<_>>().join("\n")
}

/// Asks the model to brainstorm about a case (learn.md 4.3).
pub fn ask(models: &dyn crate::llm::Chat, title: &str, c: &Context, cancel: &Cancel) -> Result<Vec<Idea>> {
    let prompt = crate::shared::prompt("brainstorm-ask.txt")?.replace("{{title}}", title).replace("{{facts}}", &lines(c));
    let answer = models.chat(&crate::shared::prompt("brainstorm-system.txt")?, &prompt, cancel, Some(&crate::llm::schema("brainstorm-schema.json")?), 2000)?;
    Ok(read(&answer))
}

/// An idea as stored: compact, with the default encoder (json-encoding.md).
pub fn to_json(i: &Idea) -> String {
    Json::object()
        .with("Text", &i.text)
        .with("Acts", Json::Array(i.acts.iter().map(|a| Json::object().with("Subject", &a.subject).with("Relation", &a.relation).with("Object", &a.object)).collect()))
        .with("Question", &i.question)
        .with("Tool", &i.tool)
        .with("Argument", &i.argument)
        .to_compact()
}

/// A stored idea read back.
pub fn from_json(s: &str) -> Result<Idea> {
    let v: Value = serde_json::from_str(s)?;
    let t = |n: &Value, k: &str| n.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    Ok(Idea {
        text: t(&v, "Text"),
        acts: v.get("Acts").and_then(Value::as_array).map(|a| a.iter().map(|x| Act { subject: t(x, "Subject"), relation: t(x, "Relation"), object: t(x, "Object") }).collect()).unwrap_or_default(),
        question: t(&v, "Question"),
        tool: t(&v, "Tool"),
        argument: t(&v, "Argument"),
    })
}

impl Desk {
    /// The patterns learned from accepted links, oldest first (learn.md 2).
    pub fn learned_patterns(&self) -> Result<Vec<Value>> {
        let texts = self.read("SELECT pattern FROM learned_patterns ORDER BY id", &[], |r| r.get::<_, String>(0))?;
        texts.iter().map(|t| Ok(serde_json::from_str(t)?)).collect()
    }

    /// Learns from an accepted link (learn.md 2): its facts generalised into a pattern, unless one
    /// of the same shape was learned before. Returns the pattern's id, or "".
    pub fn learn(&self, link_id: i64) -> Result<String> {
        let Some(link) = self.link_by_id(link_id)?.filter(|l| l.status == "accepted") else { return Ok(String::new()) };
        // The sample teaches nothing (guide.md 4).
        if self.is_sample(link.case)? {
            return Ok(String::new());
        }
        let by_id: HashMap<i64, Fact> = self.facts_by_ids(&link.facts)?.into_iter().map(|f| (f.id, f)).collect();
        let facts: Vec<Fact> = link.facts.iter().filter_map(|id| by_id.get(id).cloned()).collect();
        let in_case: HashSet<i64> = self.case_sources(link.case)?.into_iter().collect();
        let facts: Vec<Fact> = facts.iter().filter(|f| in_case.contains(&f.source)).chain(facts.iter().filter(|f| !in_case.contains(&f.source))).cloned().collect();
        let taken: HashSet<String> = self.read("SELECT name FROM learned_patterns", &[], |r| r.get::<_, String>(0))?.into_iter().collect();
        let Some(pattern) = learned_pattern(&link, &facts, &taken) else { return Ok(String::new()) };
        let shape = shape(&pattern);
        if !self.read("SELECT 1 FROM learned_patterns WHERE shape=$p0", &[&shape], |_| Ok(1))?.is_empty() {
            return Ok(String::new());
        }
        let name = pattern["name"].as_str().unwrap_or("").to_string();
        self.exec("INSERT INTO learned_patterns(name,shape,pattern,link) VALUES($p0,$p1,$p2,$p3)", &[&name, &shape, &pattern.to_string(), &link_id])?;
        Ok(pattern["id"].as_str().unwrap_or("").to_string())
    }

    /// The links of a case an editor accepted or dismissed.
    pub fn ruled_links(&self, case_id: i64) -> Result<Vec<Link>> {
        let ids = self.read("SELECT id FROM links WHERE case_id=$p0 AND status IN ('accepted','dismissed') ORDER BY id", &[&case_id], |r| r.get::<_, i64>(0))?;
        let mut links = Vec::new();
        for id in ids {
            links.extend(self.link_by_id(id)?);
        }
        Ok(links)
    }

    /// Forgets the pattern learned from a link, if any.
    pub(crate) fn unlearn(&self, link_id: i64) -> Result<()> {
        self.exec("DELETE FROM learned_patterns WHERE link=$p0", &[&link_id])?;
        Ok(())
    }

    /// A case's context for prediction and brainstorming: confidential sources left out.
    fn case_context(&self, case_id: i64) -> Result<Context<'_>> {
        let confidential = self.confidential()?;
        let sources: HashSet<i64> = self.case_sources(case_id)?.into_iter().filter(|s| !confidential.contains(s)).collect();
        let usable: Vec<Fact> = connections::usable(self)?.into_iter().filter(|f| !confidential.contains(&f.source)).collect();
        let mut context = connections::context(usable, sources, &[], Default::default(), Default::default(), Some(self));
        context.fine = Box::new(breakers::cached_fine(move |id| self.fine(id).unwrap_or_default()));
        Ok(context)
    }

    /// Adds the case's predicted ties as follow-ups with no link (learn.md 3). Returns how many
    /// were added.
    pub fn predict_ties(&self, case_id: i64) -> Result<usize> {
        let before = self.follow_ups(case_id)?.len();
        for t in ties(&self.case_context(case_id)?) {
            self.add_follow_up(case_id, 0, &t.question, "web", &t.argument)?;
        }
        Ok(self.follow_ups(case_id)?.len().saturating_sub(before))
    }

    /// A case's brainstormed ideas, oldest first.
    pub fn ideas(&self, case_id: i64) -> Result<Vec<Idea>> {
        let texts = self.read("SELECT idea FROM ideas WHERE case_id=$p0 ORDER BY id", &[&case_id], |r| r.get::<_, String>(0))?;
        texts.iter().map(|t| from_json(t)).collect()
    }

    /// Keeps a case's new ideas (learn.md 4.3); each one facts do not yet bear out becomes a
    /// follow-up with no link. Returns how many follow-ups were added.
    pub fn add_ideas(&self, case_id: i64, ideas: &[Idea]) -> Result<usize> {
        let mut known: HashSet<String> = self.ideas(case_id)?.into_iter().map(|i| i.text).collect();
        let context = self.case_context(case_id)?;
        let before = self.follow_ups(case_id)?.len();
        for idea in ideas {
            if !known.insert(idea.text.clone()) {
                continue;
            }
            self.exec("INSERT INTO ideas(case_id,idea) VALUES($p0,$p1)", &[&case_id, &to_json(idea)])?;
            if proof(idea, &context).is_none() && !idea.question.is_empty() {
                self.add_follow_up(case_id, 0, &idea.question, &idea.tool, &idea.argument)?;
            }
        }
        Ok(self.follow_ups(case_id)?.len().saturating_sub(before))
    }

    /// Asks the model to brainstorm about a case and keeps its ideas (learn.md 4.3).
    pub fn brainstorm_case(&self, case_id: i64, models: &dyn crate::llm::Chat, cancel: &Cancel) -> Result<usize> {
        let file = self.cases()?.into_iter().find(|c| c.id == case_id).ok_or_else(|| crate::Error::InvalidOperation("Sequence contains no matching element".into()))?;
        let ideas = ask(models, &file.draft.title, &self.case_context(case_id)?, cancel)?;
        self.add_ideas(case_id, &ideas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_ideas() {
        assert!(read("[]").is_empty());
        assert!(read("not json").is_empty());
        assert!(read(r#"{"Ideas": 3}"#).is_empty());
        let ideas = read(r#"{"Ideas":[{"Idea":" a  b ","Acts":[{"Subject":"x","Relation":"paid","Object":"y"},{"Subject":"","Relation":"r","Object":"o"}],"Look":{"Question":"q","Tool":"COMPANIES","Argument":"z"}},{"Idea":"a b"}]}"#);
        assert_eq!(ideas.len(), 1);
        assert_eq!(ideas[0], Idea::new("a b", vec![Act::new("x", "paid", "y")], "q", "companies", "z"));
        assert_eq!(from_json(&to_json(&ideas[0])).unwrap(), ideas[0]);
    }
}
