//! The questions an investigator asks (Lenses.cs, `shared/spec/packs.md` 5): lenses ("who really
//! owns it?") crossed with domains (an industry, a kind of institution, a kind of ownership, a
//! kind of place). For a case, the questions that touch its parties become research steps, each
//! naming the tool to ask.

use crate::desk::Desk;
use crate::patterns::Context;
use crate::text::{self, re};
use crate::{Error, Result};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Lens {
    pub id: String,
    pub ask: String,
    pub kinds: Vec<String>,
    pub groups: Vec<String>,
    pub tool: String,
    pub argument: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Domain {
    pub id: String,
    pub group: String,
    pub name: String,
    pub words: String,
    pub when: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub party: i64,
    pub lens: String,
    pub domain: String,
    pub text: String,
    pub tool: String,
    pub argument: String,
}

/// The kinds of domain.
pub const GROUPS: [&str; 4] = ["industry", "institution", "ownership", "place"];

/// The research tools a lens may send its question to (the investigator's own).
pub const TOOLS: [&str; 28] = [
    "web", "known", "timeline", "statements", "mentions", "courts", "spending", "donations", "lobbying", "companies", "filings", "offshore", "sanctions",
    "nonprofits", "rules", "government", "documents", "history", "ties", "wiki", "profile", "domain", "place", "papers", "figures", "quotes", "coverage",
    "leads",
];

/// At most this many questions are asked for a case.
pub const MOST: usize = 8;

struct Loaded {
    lenses: Vec<Lens>,
    domains: Vec<Domain>,
}

fn loaded() -> Result<&'static Loaded> {
    static LOADED: OnceLock<std::result::Result<Loaded, String>> = OnceLock::new();
    LOADED.get_or_init(|| load().map_err(|e| e.to_string())).as_ref().map_err(|e| Error::InvalidData(e.clone()))
}

fn json(file: &str) -> Result<Value> {
    let t = crate::shared::text(&format!("lenses/{file}")).map_err(|_| Error::InvalidData(format!("Missing lens file {file}")))?;
    Ok(serde_json::from_str(&t)?)
}

fn load() -> Result<Loaded> {
    let lenses = read_lenses(json("lenses.json")?.get("lenses"), "")?;
    let mut domains: Vec<Domain> = crate::ontology::industries()
        .iter()
        .map(|i| Domain {
            id: format!("industry.{}", re!("[^a-z0-9]+").replace_all(&text::lower(i), "-").trim_matches('-')),
            group: "industry".into(),
            name: i.clone(),
            words: format!("{i} businesses"),
            when: vec![format!("industry {i}")],
        })
        .collect();
    domains.extend(read_domains(json("domains.json")?.get("domains"), "")?);
    Ok(Loaded { lenses, domains })
}

/// The lenses of `shared/lenses/lenses.json`, in order.
pub fn all() -> Result<&'static [Lens]> {
    Ok(&loaded()?.lenses)
}

/// Every industry of the ontology, then the domains of `shared/lenses/domains.json`.
pub fn domains() -> Result<&'static [Domain]> {
    Ok(&loaded()?.domains)
}

fn text_of(n: &Value, key: &str, what: &str) -> Result<String> {
    let s = match n.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.trim().to_string(),
        Some(_) => return Err(Error::InvalidData(format!("{what} has a {key} that is not text"))),
    };
    if s.is_empty() { Err(Error::InvalidData(format!("{what} has no {key}"))) } else { Ok(s) }
}

fn words(n: &Value, key: &str, what: &str) -> Result<Vec<String>> {
    match n.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| x.as_str().map(str::to_string).ok_or_else(|| Error::InvalidData(format!("{what} lists something that is not text in {key}"))))
            .collect(),
        Some(_) => Err(Error::InvalidData(format!("{what} has a {key} that is not a list"))),
    }
}

fn id_of(n: &Value, prefix: &str, what: &str) -> Result<String> {
    let s = text_of(n, "id", what)?;
    if !re!(r"^[a-z0-9]+([.-][a-z0-9]+)*$").is_match(&s) || !s.starts_with(prefix) {
        return Err(Error::InvalidData(format!("{what} id {s} must start with {prefix}")));
    }
    Ok(s)
}

fn items<'v>(list: Option<&'v Value>, what: &str) -> Result<&'v [Value]> {
    match list {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(a)) => Ok(a),
        Some(_) => Err(Error::InvalidData(format!("The {what} are not a list"))),
    }
}

/// Lenses from a JSON list; every id starts with `prefix`.
pub fn read_lenses(list: Option<&Value>, prefix: &str) -> Result<Vec<Lens>> {
    let mut lenses: Vec<Lens> = Vec::new();
    for n in items(list, "lenses")? {
        let what = "A lens";
        let lens = Lens {
            id: id_of(n, prefix, what)?,
            ask: text_of(n, "ask", what)?,
            kinds: words(n, "kinds", what)?,
            groups: words(n, "groups", what)?,
            tool: text_of(n, "tool", what)?,
            argument: text_of(n, "argument", what)?,
        };
        if !TOOLS.contains(&lens.tool.as_str())
            || lens.groups.iter().any(|g| !GROUPS.contains(&g.as_str()))
            || !(lens.ask.contains("{party}") || lens.ask.contains("{domain}"))
        {
            return Err(Error::InvalidData(format!("Lens {} names an unknown tool or group, or neither {{party}} nor {{domain}}", lens.id)));
        }
        if lenses.iter().any(|l| l.id == lens.id) {
            return Err(Error::InvalidData(format!("Lens listed twice: {}", lens.id)));
        }
        lenses.push(lens);
    }
    Ok(lenses)
}

/// Domains from a JSON list; every id starts with `prefix`.
pub fn read_domains(list: Option<&Value>, prefix: &str) -> Result<Vec<Domain>> {
    let mut domains: Vec<Domain> = Vec::new();
    for n in items(list, "domains")? {
        let what = "A domain";
        let d = Domain {
            id: id_of(n, prefix, what)?,
            group: text_of(n, "group", what)?,
            name: text_of(n, "name", what)?,
            words: text_of(n, "words", what)?,
            when: words(n, "when", what)?,
        };
        if !GROUPS.contains(&d.group.as_str()) || d.when.is_empty() || d.when.iter().any(|w| !re!(r"^(industry|fine|kind) \S.*$|^name has \S.*$").is_match(w)) {
            return Err(Error::InvalidData(format!("Domain {} has an unknown group or test", d.id)));
        }
        if domains.iter().any(|x| x.id == d.id) {
            return Err(Error::InvalidData(format!("Domain listed twice: {}", d.id)));
        }
        domains.push(d);
    }
    Ok(domains)
}

fn fits(lens: &Lens, d: &Domain) -> bool {
    lens.groups.is_empty() || lens.groups.contains(&d.group)
}

/// How many questions the lenses ask across all the domains: each lens in each domain it fits.
pub fn crossing(lenses: &[Lens], domains: &[Domain]) -> i64 {
    lenses.iter().map(|l| domains.iter().filter(|d| fits(l, d)).count() as i64).sum()
}

/// Lower case, every run of characters other than letters and digits one space, with a space
/// either side.
fn spaced(s: &str) -> String {
    format!(" {} ", re!(r"[^\p{L}\p{N}]+").replace_all(&text::lower(s), " ").trim())
}

/// .NET `string.Equals(a, b, StringComparison.OrdinalIgnoreCase)`.
fn same_ignoring_case(a: &str, b: &str) -> bool {
    a == b || text::upper(a) == text::upper(b)
}

/// Whether the party belongs to the domain: any one of its tests holds.
pub fn belongs(d: &Domain, party: i64, c: &Context) -> bool {
    for w in &d.when {
        if let Some(words) = w.strip_prefix("name has ") {
            let name = c.graph.names.get(&party).map_or("", String::as_str);
            if spaced(name).contains(&spaced(words)) {
                return true;
            }
            continue;
        }
        let Some((test, value)) = w.split_once(' ') else { continue };
        let ok = match test {
            "industry" => c
                .touching(party)
                .any(|f| f.subject == party && f.relation == "in_industry" && (same_ignoring_case(&f.object_name, value) || same_ignoring_case(&f.value, value))),
            "fine" => {
                let k = c.fine(party);
                k == value || k.starts_with(&format!("{value}/"))
            }
            _ => c.kind(party) == value,
        };
        if ok {
            return true;
        }
    }
    false
}

/// A name with `'s`, or only `'` when it ends in s.
fn possessive(name: &str) -> String {
    if name.ends_with('s') || name.ends_with('S') { format!("{name}'") } else { format!("{name}'s") }
}

/// The case's questions (packs.md 5.3): for each case party, in order of first appearance in
/// the case's facts, the lenses of its domains, then the lenses for every party, each only when
/// it fits the party's kind; then a round from party to party until [`MOST`] are asked, each
/// tool and argument, and each question, once.
pub fn ask(c: &Context, lenses: &[Lens], domains: &[Domain]) -> Vec<Question> {
    let mut parties: Vec<i64> = Vec::new();
    for f in &c.in_case {
        let pair: &[i64] = if f.object > 0 { &[f.subject, f.object] } else { &[f.subject] };
        for &p in pair {
            if !parties.contains(&p) {
                parties.push(p);
            }
        }
    }
    let mut lists: Vec<Vec<Question>> = Vec::new();
    for &p in &parties {
        let name = c.graph.names.get(&p).cloned().unwrap_or_default();
        let kind = c.kind(p).to_string();
        let mine: Vec<&Domain> = domains.iter().filter(|d| belongs(d, p, c)).collect();
        let mut list = Vec::new();
        let fill = |s: &str, d: Option<&Domain>| s.replace("{party}'s", &possessive(&name)).replace("{party}", &name).replace("{domain}", d.map_or("", |d| d.words.as_str()));
        // The lenses of the party's own domains come first, then those for every party.
        for lens in lenses.iter().filter(|l| !l.groups.is_empty()).chain(lenses.iter().filter(|l| l.groups.is_empty())) {
            if !lens.kinds.is_empty() && !lens.kinds.contains(&kind) {
                continue;
            }
            let question = |d: Option<&Domain>| Question {
                party: p,
                lens: lens.id.clone(),
                domain: d.map(|d| d.id.clone()).unwrap_or_default(),
                text: fill(&lens.ask, d),
                tool: lens.tool.clone(),
                argument: fill(&lens.argument, d),
            };
            if lens.ask.contains("{domain}") || lens.argument.contains("{domain}") {
                list.extend(mine.iter().filter(|d| fits(lens, d)).map(|d| question(Some(d))));
            } else if lens.groups.is_empty() || mine.iter().any(|d| fits(lens, d)) {
                list.push(question(None));
            }
        }
        lists.push(list);
    }
    let mut asked: Vec<Question> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut round = 0;
    while asked.len() < MOST && lists.iter().any(|l| round < l.len()) {
        for list in &lists {
            if asked.len() >= MOST || round >= list.len() {
                continue;
            }
            let q = &list[round];
            let argument = Desk::follow_up_argument(&q.tool, &q.argument);
            let tool = format!("{}\n{}", q.tool, text::lower(&argument));
            let said = format!("\t{}", q.text);
            if text::len16(&argument) < 2 || seen.contains(&tool) || seen.contains(&said) {
                continue;
            }
            seen.insert(tool);
            seen.insert(said);
            asked.push(q.clone());
        }
        round += 1;
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_lenses_load() {
        let lenses = all().unwrap();
        assert!(!lenses.is_empty());
        let domains = domains().unwrap();
        assert_eq!(domains.iter().filter(|d| d.group == "industry").count(), crate::ontology::industries().len());
        assert!(domains.iter().all(|d| re!(r"^[a-z0-9]+([.-][a-z0-9]+)*$").is_match(&d.id)));
    }

    #[test]
    fn names_are_spaced() {
        assert_eq!(spaced("Port-Council, Inc."), " port council inc ");
        assert!(spaced("The Port Council").contains(&spaced("port council")));
        assert!(!spaced("Sport Councils").contains(&spaced("port council")));
        assert_eq!(possessive("Tern Logistics"), "Tern Logistics'");
        assert_eq!(possessive("Port Council"), "Port Council's");
    }
}
