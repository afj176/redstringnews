//! From connections to stories (Stories.cs, `shared/spec/stories.md`): a case's links that share
//! parties and fit in time are grouped into hypotheses. Each says what it rests on, what argues
//! against it (the innocent account and any rival), what would settle it, and what a sceptic
//! doubts.

use crate::connections;
use crate::desk::Desk;
use crate::memory::{Fact, Link};
use crate::patterns::Context;
use crate::text::{self, re};
use crate::{Cancel, Result, breakers, ontology};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub party: i64,
    pub name: String,
    pub kind: String,
    pub links: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub link: i64,
    pub question: String,
    pub tool: String,
    pub argument: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub fact: i64,
    pub guilty: String,
    pub innocent: String,
    pub rival: String,
}

#[derive(Clone, Debug)]
pub struct Hypothesis {
    pub key: String,
    pub account: String,
    pub score: f64,
    pub cast: Vec<Member>,
    pub links: Vec<Link>,
    pub timeline: Vec<Fact>,
    pub money: Vec<i64>,
    pub motive: Vec<i64>,
    pub means: Vec<i64>,
    pub opportunity: Vec<i64>,
    pub innocent: Vec<String>,
    pub rival: Vec<String>,
    pub matrix: Vec<Row>,
    pub settle: Vec<Step>,
}

/// Links further apart than this many years do not belong to one account.
pub const YEARS: i32 = 5;

/// At most this many hypotheses for a case.
pub const MOST: usize = 5;

/// At most this many settle steps for a hypothesis.
pub const STEPS: usize = 6;

const INNOCENT_GROUPS: [&str; 2] = ["alt.", "norm."];

/// Ordinal (UTF-16) comparison, as .NET's `StringComparer.Ordinal`.
fn ordinal(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Scores high first, as `OrderByDescending` on doubles.
fn high_first(a: f64, b: f64) -> Ordering {
    b.partial_cmp(&a).unwrap_or(Ordering::Equal)
}

fn settle_file() -> Result<&'static Value> {
    static SETTLE: OnceLock<std::result::Result<Value, String>> = OnceLock::new();
    SETTLE
        .get_or_init(|| crate::shared::text("stories/settle.json").and_then(|t| Ok(serde_json::from_str(&t)?)).map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| crate::Error::Other(e.clone()))
}

fn parties(f: &Fact) -> Vec<i64> {
    if f.object > 0 { vec![f.subject, f.object] } else { vec![f.subject] }
}

fn year(f: &Fact) -> Option<i32> {
    connections::when(&f.date).map(|w| w.0)
}

/// The case's hypotheses (stories.md 2): links joined when they share a party and fit in time,
/// groups of at least two links, best first.
pub fn build(links: &[Link], facts: &HashMap<i64, Fact>, c: &Context) -> Vec<Hypothesis> {
    let usable: Vec<(&Link, Vec<&Fact>)> =
        links.iter().map(|l| (l, l.facts.iter().filter_map(|id| facts.get(id)).collect::<Vec<_>>())).filter(|x| !x.1.is_empty()).collect();
    let n = usable.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], i: usize) -> usize {
        if parent[i] == i {
            return i;
        }
        let r = root(parent, parent[i]);
        parent[i] = r;
        r
    }
    let party_sets: Vec<HashSet<i64>> = usable.iter().map(|x| x.1.iter().flat_map(|f| parties(f)).collect()).collect();
    let years: Vec<Vec<i32>> = usable.iter().map(|x| x.1.iter().filter_map(|f| year(f)).collect()).collect();
    for i in 0..n {
        for j in i + 1..n {
            if party_sets[i].is_disjoint(&party_sets[j]) {
                continue;
            }
            if !years[i].is_empty() && !years[j].is_empty() {
                let (min_i, max_i) = (*years[i].iter().min().unwrap(), *years[i].iter().max().unwrap());
                let (min_j, max_j) = (*years[j].iter().min().unwrap(), *years[j].iter().max().unwrap());
                if min_i.max(min_j) - max_i.min(max_j) > YEARS {
                    continue;
                }
            }
            let (a, b) = (root(&mut parent, i), root(&mut parent, j));
            if a != b {
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut at: HashMap<usize, usize> = HashMap::new();
    for i in 0..n {
        let r = root(&mut parent, i);
        let g = *at.entry(r).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(i);
    }
    // A group needs two links and two parties; of hypotheses with the same key, the best is kept.
    let mut built: Vec<Hypothesis> = groups
        .iter()
        .filter(|g| g.len() >= 2 && g.iter().flat_map(|&i| party_sets[i].iter()).collect::<HashSet<_>>().len() >= 2)
        .map(|g| make(&g.iter().map(|&i| (usable[i].0, usable[i].1.clone())).collect::<Vec<_>>(), c))
        .collect();
    built.sort_by(|a, b| high_first(a.score, b.score).then_with(|| ordinal(&a.key, &b.key)));
    let mut keys: HashSet<String> = HashSet::new();
    built.retain(|h| keys.insert(h.key.clone()));
    built.truncate(MOST);
    built
}

fn make(group: &[(&Link, Vec<&Fact>)], c: &Context) -> Hypothesis {
    let names = &c.graph.names;
    let name_of = |p: i64| names.get(&p).cloned().unwrap_or_default();
    // The cast: each party with how many links it is in, most first, then first appearance.
    let mut order: Vec<i64> = Vec::new();
    let mut count: HashMap<i64, usize> = HashMap::new();
    for (_, fs) in group {
        for p in text::distinct(fs.iter().flat_map(|f| parties(f))) {
            if !count.contains_key(&p) {
                order.push(p);
            }
            *count.entry(p).or_default() += 1;
        }
    }
    let mut ranked: Vec<(usize, i64)> = order.iter().copied().enumerate().collect();
    ranked.sort_by(|x, y| count[&y.1].cmp(&count[&x.1]).then(x.0.cmp(&y.0)));
    let cast: Vec<Member> = ranked.iter().map(|&(_, p)| Member { party: p, name: name_of(p), kind: c.kind(p).to_string(), links: count[&p] }).collect();
    let mut first_two: Vec<i64> = cast.iter().take(2).map(|m| m.party).collect();
    first_two.sort_unstable();
    let key = format!("h:{}", first_two.iter().map(i64::to_string).collect::<Vec<_>>().join(","));

    // The timeline: every fact once, dated ones by date, then the undated, each by id.
    let mut seen_facts = HashSet::new();
    let all: Vec<&Fact> = group.iter().flat_map(|x| x.1.iter().copied()).filter(|f| seen_facts.insert(f.id)).collect();
    let mut dated: Vec<(&Fact, (i32, i32, i32))> = all.iter().filter_map(|f| connections::when(&f.date).map(|w| (*f, w))).collect();
    dated.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
    let mut undated: Vec<&Fact> = all.iter().copied().filter(|f| connections::when(&f.date).is_none()).collect();
    undated.sort_by_key(|f| f.id);
    let timeline: Vec<&Fact> = dated.into_iter().map(|x| x.0).chain(undated).collect();
    let of = |families: &[&str]| -> Vec<i64> { timeline.iter().filter(|f| families.contains(&ontology::top(&f.relation).as_str())).map(|f| f.id).collect() };

    let mut sum = 0.0;
    for (l, _) in group {
        sum += l.score;
    }
    let score = connections::round3(sum);
    let ys: Vec<i32> = timeline.iter().filter_map(|f| year(f)).collect();
    let span = match (ys.iter().min(), ys.iter().max()) {
        (Some(lo), Some(hi)) if lo == hi => format!("{lo}"),
        (Some(lo), Some(hi)) => format!("{lo}–{hi}"),
        _ => "undated".to_string(),
    };
    let mut by_strength: Vec<&Link> = group.iter().map(|x| x.0).collect();
    by_strength.sort_by(|a, b| high_first(a.score, b.score).then_with(|| ordinal(&a.signature, &b.signature)));
    let strongest = by_strength[0];
    let cast_name = |i: usize| cast.get(i).map(|m| m.name.as_str()).unwrap_or("");
    let account = format!("{} and {}: {} connections, {span}. Strongest: {}", cast_name(0), cast_name(1), group.len(), strongest.title);

    // The innocent account: what the breakers that look for innocent explanations said.
    let mut innocent: Vec<String> = Vec::new();
    let mut explained: HashSet<i64> = HashSet::new();
    for (link, fs) in group {
        for line in link.against.split('\n').filter(|l| !l.is_empty()) {
            let Some(tab) = line.find('\t') else { continue };
            if !INNOCENT_GROUPS.iter().any(|g| line.starts_with(g)) {
                continue;
            }
            let t = &line[tab + 1..];
            if !innocent.iter().any(|x| x == t) {
                innocent.push(t.to_string());
            }
            explained.extend(fs.iter().map(|f| f.id));
        }
    }

    // The rival: others the same party favoured about the same time.
    let cast_ids: HashSet<i64> = cast.iter().map(|m| m.party).collect();
    let mut rival_facts: HashSet<i64> = HashSet::new();
    let mut rival: Vec<String> = Vec::new();
    for f in timeline.iter().filter(|f| f.object > 0 && ontology::top(&f.relation) == "favor") {
        let others = text::distinct(
            c.graph
                .around(f.subject)
                .iter()
                .filter(|g| {
                    g.subject == f.subject
                        && g.object > 0
                        && !cast_ids.contains(&g.object)
                        && ontology::top(&g.relation) == "favor"
                        && match (year(f), year(g)) {
                            (Some(a), Some(b)) => (a - b).abs() <= 2,
                            _ => true,
                        }
                })
                .map(|g| name_of(g.object)),
        );
        let mut others = others;
        others.sort_by(|a, b| ordinal(a, b));
        if others.is_empty() {
            continue;
        }
        rival_facts.insert(f.id);
        let more = if others.len() > 3 { format!(" and {} more", others.len() - 3) } else { String::new() };
        let line = format!("{} also favoured {}{more}: someone else may have gained.", f.subject_name, others.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
        if !rival.contains(&line) {
            rival.push(line);
        }
    }

    // Analysis of competing hypotheses: each fact for, against or neutral in each account.
    let matrix: Vec<Row> = timeline
        .iter()
        .map(|f| Row {
            fact: f.id,
            guilty: "for".into(),
            innocent: if explained.contains(&f.id) {
                "for"
            } else if f.status == "record" || f.status == "accepted" {
                "against"
            } else {
                "neutral"
            }
            .into(),
            rival: if rival_facts.contains(&f.id) { "for" } else { "neutral" }.into(),
        })
        .collect();

    let mut ordered: Vec<&(&Link, Vec<&Fact>)> = group.iter().collect();
    ordered.sort_by(|a, b| high_first(a.0.score, b.0.score).then_with(|| ordinal(&a.0.signature, &b.0.signature)));
    let mut steps: Vec<Step> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (link, fs) in ordered {
        for s in settle(link, fs) {
            if steps.len() < STEPS && seen.insert(format!("{}\n{}", s.tool, text::lower(&Desk::follow_up_argument(&s.tool, &s.argument)))) {
                steps.push(s);
            }
        }
    }

    Hypothesis {
        key,
        account,
        score,
        money: of(&["money"]),
        motive: of(&["favor", "politics"]),
        means: of(&["office", "governance", "regulation"]),
        opportunity: of(&["kinship", "social", "employment", "membership", "ownership", "contact"]),
        cast,
        links: group.iter().map(|x| x.0.clone()).collect(),
        timeline: timeline.iter().map(|f| (*f).clone()).collect(),
        innocent,
        rival,
        matrix,
        settle: steps,
    }
}

/// Fills a settle template with the facts given (stories.md 5).
fn fill(template: &str, facts: &[&Fact]) -> String {
    let filled = re!(r"\{f(\d+)\.(subject|phrase|target|year)\}").replace_all(template, |m: &regex::Captures| {
        let Some(f) = m[1].parse::<usize>().ok().filter(|&i| i >= 1 && i <= facts.len()).map(|i| facts[i - 1]) else { return String::new() };
        match &m[2] {
            "subject" => f.subject_name.clone(),
            "phrase" => crate::facts::phrase(&f.relation),
            "target" => f.target().to_string(),
            _ => year(f).map(|y| y.to_string()).unwrap_or_default(),
        }
    });
    text::squash(&filled)
}

fn json_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn from_templates(list: Option<&Value>, link: i64, facts: &[&Fact], steps: &mut Vec<Step>) {
    for t in list.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
        steps.push(Step { link, question: fill(&json_text(&t["ask"]), facts), tool: json_text(&t["tool"]), argument: fill(&json_text(&t["argument"]), facts) });
    }
}

/// The steps that would settle a link (stories.md 5): its pattern's, then each fact's family's.
pub fn settle(link: &Link, facts: &[&Fact]) -> Vec<Step> {
    let Ok(file) = settle_file() else { return Vec::new() };
    let mut steps = Vec::new();
    from_templates(file.get("patterns").and_then(|p| p.get(&link.pattern)), link.id, facts, &mut steps);
    for f in facts {
        let family = file.get("families").and_then(|p| p.get(ontology::top(&f.relation))).filter(|v| !v.is_null());
        from_templates(family.or_else(|| file.get("default")), link.id, &[*f], &mut steps);
    }
    steps
}

/// A hypothesis for the drafting desk (stories.md 7): its account, cited facts and what argues
/// against it.
pub fn brief(h: &Hypothesis, titles: &HashMap<i64, String>) -> String {
    let mut lines = vec![format!("Account: {}", h.account), "Facts:".to_string()];
    for f in &h.timeline {
        let title = titles.get(&f.source).cloned().unwrap_or_else(|| format!("source {}", f.source));
        lines.push(format!("- {} [{title}]", f.sentence()));
    }
    lines.push("Against:".into());
    lines.extend(h.innocent.iter().chain(&h.rival).map(|s| format!("- {s}")));
    if h.innocent.is_empty() && h.rival.is_empty() {
        lines.push("- Nothing on record argues against it yet; say what is not known.".into());
    }
    lines.join("\n")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Doubt {
    pub text: String,
    pub question: String,
    pub tool: String,
    pub argument: String,
}

impl Doubt {
    pub fn new(text: &str, question: &str, tool: &str, argument: &str) -> Doubt {
        Doubt { text: text.into(), question: question.into(), tool: tool.into(), argument: argument.into() }
    }
}

/// A text with every run of white space one space, trimmed, cut to `most` UTF-16 units with
/// trailing white space trimmed.
fn clean(s: &str, most: usize) -> String {
    let t = text::squash(s);
    if text::len16(&t) > most { text::left16(&t, most).trim_end().to_string() } else { t }
}

/// A member's field: its text when it is a JSON string, else "".
fn field<'v>(n: &'v Value, key: &str) -> &'v str {
    n.as_object().and_then(|o| o.get(key)).and_then(Value::as_str).unwrap_or("")
}

/// The sceptic's doubts (stories.md 4): at most 5, each with a question to settle it.
pub fn doubts(answer: &str) -> Vec<Doubt> {
    let Ok(root) = serde_json::from_str::<Value>(answer) else { return Vec::new() };
    let mut doubts: Vec<Doubt> = Vec::new();
    for n in root.as_object().and_then(|o| o.get("Doubts")).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
        let text_ = clean(field(n, "Doubt"), 200);
        let question = clean(field(n, "Question"), 200);
        if text_.is_empty() || question.is_empty() || doubts.iter().any(|d| d.text == text_) {
            continue;
        }
        let tool = text::lower(&clean(field(n, "Tool"), 20));
        doubts.push(Doubt {
            text: text_,
            question,
            tool: if crate::lenses::TOOLS.contains(&tool.as_str()) { tool } else { "web".into() },
            argument: clean(field(n, "Argument"), 120),
        });
        if doubts.len() == 5 {
            break;
        }
    }
    doubts
}

/// Asks the sceptic what would make a hypothesis wrong (stories.md 4).
pub fn ask(models: &dyn crate::llm::Chat, h: &Hypothesis, cancel: &Cancel) -> Result<Vec<Doubt>> {
    let facts = h.timeline.iter().map(|f| format!("- {}", f.sentence())).collect::<Vec<_>>().join("\n");
    let against = h.innocent.iter().chain(&h.rival).map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n");
    let prompt = crate::shared::prompt("sceptic-ask.txt")?
        .replace("{{account}}", &h.account)
        .replace("{{facts}}", &facts)
        .replace("{{against}}", if against.is_empty() { "- (none on record)" } else { &against });
    let answer = models.chat(&crate::shared::prompt("sceptic-system.txt")?, &prompt, cancel, Some(&crate::llm::schema("sceptic-schema.json")?), 1500)?;
    Ok(doubts(&answer))
}

/// A score as told to an editor: up to 3 decimals (.NET `0.###`).
pub fn told(x: f64) -> String {
    let s = format!("{:.3}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "-0".to_string() } else { s.to_string() }
}

/// A change in a watched hypothesis (stories.md 6).
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub key: String,
    pub change: String,
    pub before: f64,
    pub after: f64,
}

impl Desk {
    /// A case's hypotheses (stories.md 2), from its links that are not dismissed.
    pub fn hypotheses(&self, case_id: i64) -> Result<Vec<Hypothesis>> {
        let links = self.links(case_id)?;
        let ids = text::distinct(links.iter().flat_map(|l| l.facts.iter().copied()));
        let facts: HashMap<i64, Fact> = self.facts_by_ids(&ids)?.into_iter().map(|f| (f.id, f)).collect();
        let sources: HashSet<i64> = self.case_sources(case_id)?.into_iter().collect();
        let mut context = connections::context(connections::usable(self)?, sources, &[], HashMap::new(), HashMap::new(), Some(self));
        context.fine = Box::new(breakers::cached_fine(move |id| self.fine(id).unwrap_or_default()));
        Ok(build(&links, &facts, &context))
    }

    /// Adds a hypothesis's settle steps as follow-ups, each with its link (stories.md 5). Returns
    /// how many were added.
    pub fn add_settle(&self, case_id: i64, key: &str) -> Result<usize> {
        let Some(h) = self.hypotheses(case_id)?.into_iter().find(|h| h.key == key) else { return Ok(0) };
        let before = self.follow_ups(case_id)?.len();
        for s in &h.settle {
            self.add_follow_up(case_id, s.link, &s.question, &s.tool, &s.argument)?;
        }
        Ok(self.follow_ups(case_id)?.len().saturating_sub(before))
    }

    /// Keeps the sceptic's doubts about a hypothesis as follow-ups with no link (stories.md 4).
    /// Returns how many were added.
    pub fn add_doubts(&self, case_id: i64, key: &str, doubts: &[Doubt]) -> Result<usize> {
        let before = self.follow_ups(case_id)?.len();
        for d in doubts {
            self.add_follow_up(case_id, 0, &d.question, &d.tool, &d.argument)?;
        }
        self.exec("INSERT INTO hypotheses(case_id,key,doubted) VALUES($p0,$p1,1) ON CONFLICT(case_id,key) DO UPDATE SET doubted=1", &[&case_id, &key])?;
        Ok(self.follow_ups(case_id)?.len().saturating_sub(before))
    }

    /// Whether the sceptic has been asked about a hypothesis.
    pub fn doubted(&self, case_id: i64, key: &str) -> Result<bool> {
        Ok(!self.read("SELECT 1 FROM hypotheses WHERE case_id=$p0 AND key=$p1 AND doubted=1", &[&case_id, &key], |_| Ok(1))?.is_empty())
    }

    /// Whether an editor watches a hypothesis.
    pub fn watched(&self, case_id: i64, key: &str) -> Result<bool> {
        Ok(!self.read("SELECT 1 FROM hypotheses WHERE case_id=$p0 AND key=$p1 AND watched=1", &[&case_id, &key], |_| Ok(1))?.is_empty())
    }

    /// Asks the sceptic about the case's hypotheses not yet doubted, at most 3 (stories.md 4).
    /// Returns the follow-ups added.
    pub fn doubt(&self, case_id: i64, models: &dyn crate::llm::Chat, cancel: &Cancel) -> Result<usize> {
        let mut added = 0;
        let mut asked = 0;
        for h in self.hypotheses(case_id)? {
            if asked == 3 {
                break;
            }
            if self.doubted(case_id, &h.key)? {
                continue;
            }
            asked += 1;
            let doubts = ask(models, &h, cancel)?;
            added += self.add_doubts(case_id, &h.key, &doubts)?;
        }
        Ok(added)
    }

    /// Watches a hypothesis (stories.md 6): its score now is the mark later changes are told against.
    pub fn watch_hypothesis(&self, case_id: i64, key: &str) -> Result<()> {
        let score = self.hypotheses(case_id)?.into_iter().find(|h| h.key == key).map_or(0.0, |h| h.score);
        self.exec(
            "INSERT INTO hypotheses(case_id,key,watched,score) VALUES($p0,$p1,1,$p2) ON CONFLICT(case_id,key) DO UPDATE SET watched=1,score=excluded.score",
            &[&case_id, &key, &score],
        )?;
        Ok(())
    }

    pub fn unwatch_hypothesis(&self, case_id: i64, key: &str) -> Result<()> {
        self.exec("UPDATE hypotheses SET watched=0 WHERE case_id=$p0 AND key=$p1", &[&case_id, &key])?;
        Ok(())
    }

    /// The watched hypotheses whose score changed since last told (stories.md 6), as `stronger`
    /// or `weaker`, each with the score before and after; the new score is kept.
    pub fn rewatch(&self, case_id: i64) -> Result<Vec<Change>> {
        let mut now: HashMap<String, f64> = HashMap::new();
        for h in self.hypotheses(case_id)? {
            now.entry(h.key).or_insert(h.score);
        }
        let mut changes = Vec::new();
        let watched = self.read("SELECT key,score FROM hypotheses WHERE case_id=$p0 AND watched=1 ORDER BY id", &[&case_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
        })?;
        for (key, before) in watched {
            let after = now.get(&key).copied().unwrap_or(0.0);
            if after == before {
                continue;
            }
            self.exec("UPDATE hypotheses SET score=$p2 WHERE case_id=$p0 AND key=$p1", &[&case_id, &key, &after])?;
            changes.push(Change { change: if after > before { "stronger" } else { "weaker" }.into(), key, before, after });
        }
        Ok(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_doubts() {
        assert!(doubts("[]").is_empty());
        assert!(doubts("not json").is_empty());
        assert!(doubts(r#"{"Doubts": {}}"#).is_empty());
        let d = doubts(r#"{"Doubts":[{"Doubt":" a  b ","Question":"q","Tool":"COMPANIES","Argument":"z"},{"Doubt":"a b","Question":"r"},{"Doubt":"c","Question":"s","Tool":"nope"},3]}"#);
        assert_eq!(d, vec![Doubt::new("a b", "q", "companies", "z"), Doubt::new("c", "s", "web", "")]);
    }

    #[test]
    fn told_scores() {
        assert_eq!(told(1.772), "1.772");
        assert_eq!(told(1.7), "1.7");
        assert_eq!(told(2.0), "2");
        assert_eq!(told(0.0), "0");
    }
}
