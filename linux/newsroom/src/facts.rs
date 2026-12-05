//! Facts: the storage side of Facts.cs. The relations a fact can state, the word-for-word
//! rules that decide whether a source supports a fact (`data.md` 8.4–8.6), and storing facts
//! a model found or a record states.
//!
//! Asking a model for facts (`Facts.Read`, `Facts.Extract`, the JSON schema and instructions)
//! belongs to the models side and is added to this module by it; [`parse`] and [`store`] are
//! what it calls with the model's answer.

use crate::desk::{Article, Desk, is_kind};
use crate::memory::FactDetail;
use crate::text::{self, re};
use crate::Result;
use regex::Regex;

/// The relations a fact can state: key, how it reads in a sentence, and the family today's
/// connection finder groups it in. The whole relation tree of `shared/ontology/relations.json`.
pub fn relations() -> Vec<(&'static str, &'static str, &'static str)> {
    crate::ontology::relations().iter().map(|r| (r.key.as_str(), r.phrase.as_str(), r.family.as_str())).collect()
}

/// The relations an editor picks from when adding or correcting a fact: the 30 everyday ones,
/// in this order. A fact's own relation is added when it is not among them.
pub const COMMON: [&str; 30] = [
    "works_for", "leads", "member_of", "appointed", "owns", "founded", "related_to", "associate_of", "paid", "funded", "donated_to", "lobbied",
    "contracted_with", "approved", "decided", "regulates", "investigated", "sued", "charged", "warned", "knew_of", "denied", "said", "met_with",
    "communicated_with", "located_in", "part_of", "affected", "caused", "other",
];

/// The picker's relations for a fact: [`COMMON`], plus the fact's own (`current`) when it is a
/// known relation not among them. Key, phrase and family.
pub fn picker(current: &str) -> Vec<(String, String, String)> {
    let extra = (!current.is_empty() && !COMMON.contains(&current) && crate::ontology::get(current).is_some()).then_some(current);
    COMMON.iter().copied().chain(extra).map(|k| (k.to_string(), phrase(k), family(k).to_string())).collect()
}

/// How a relation reads in a sentence; an unknown key with `_` as spaces.
pub fn phrase(relation: &str) -> String {
    crate::ontology::get(relation).map_or_else(|| relation.replace('_', " "), |r| r.phrase.clone())
}

/// A relation's family; `other` for an unknown key.
pub fn family(relation: &str) -> &'static str {
    crate::ontology::get(relation).map_or("other", |r| r.family.as_str())
}

/// How sure the source is that a fact happened.
pub const MODALITIES: [&str; 6] = ["stated", "alleged", "disputed", "planned", "reported", "not"];

/// A fact as a model reports it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Found {
    pub subject: String,
    pub subject_kind: String,
    pub relation: String,
    pub object: String,
    pub object_kind: String,
    pub date: String,
    pub quote: String,
    /// The finer kind of the subject (`organization/shell company`), or "".
    pub subject_type: String,
    /// One of the 29 families of the relation tree, or "".
    pub family: String,
    pub object_type: String,
    pub until: String,
    pub amount: String,
    pub role: String,
    pub place: String,
    /// `stated`, `alleged`, `disputed`, `planned`, `reported` or `not`.
    pub modality: String,
}

impl Found {
    pub fn new(subject: &str, subject_kind: &str, relation: &str, object: &str, object_kind: &str, date: &str, quote: &str) -> Found {
        Found {
            subject: subject.into(),
            subject_kind: subject_kind.into(),
            relation: relation.into(),
            object: object.into(),
            object_kind: object_kind.into(),
            date: date.into(),
            quote: quote.into(),
            modality: "stated".into(),
            ..Found::default()
        }
    }
}

/// A fact read straight from a structured record, with the record line that states it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RecordFact {
    pub subject: String,
    pub subject_kind: String,
    pub relation: String,
    pub object: String,
    pub object_kind: String,
    pub date: String,
    pub line: String,
}

impl RecordFact {
    pub fn new(subject: &str, subject_kind: &str, relation: &str, object: &str, object_kind: &str, date: &str, line: &str) -> RecordFact {
        RecordFact {
            subject: subject.into(),
            subject_kind: subject_kind.into(),
            relation: relation.into(),
            object: object.into(),
            object_kind: object_kind.into(),
            date: date.into(),
            line: line.into(),
        }
    }
}

/// The `facts_read` digest of a source version: the first 24 characters of the upper-case hex
/// SHA-256 of UTF-8 `title + "\n" + body`.
pub fn digest(title: &str, body: &str) -> String {
    crate::sha256_hex(format!("{title}\n{body}").as_bytes())[..24].to_ascii_uppercase()
}

/// Reads a model's `{"Facts":[…]}` answer. Unreadable JSON gives no facts.
pub fn parse(json: &str) -> Vec<Found> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let Some(items) = v.get("Facts").and_then(|f| f.as_array()) else { return Vec::new() };
    let field = |n: &serde_json::Value, name: &str| -> Option<String> {
        match n.get(name)? {
            serde_json::Value::Null => None,
            serde_json::Value::String(s) => Some(s.clone()),
            other => Some(other.to_string()),
        }
    };
    items
        .iter()
        .map(|n| Found {
            subject: field(n, "Subject").map(|s| s.trim().to_string()).unwrap_or_default(),
            subject_kind: field(n, "SubjectKind").unwrap_or_else(|| "thing".into()),
            relation: field(n, "Relation").unwrap_or_else(|| "other".into()),
            object: field(n, "Object").map(|s| s.trim().to_string()).unwrap_or_default(),
            object_kind: field(n, "ObjectKind").unwrap_or_else(|| "text".into()),
            date: field(n, "Date").map(|s| s.trim().to_string()).unwrap_or_default(),
            quote: field(n, "Quote").map(|s| s.trim().to_string()).unwrap_or_default(),
            subject_type: field(n, "SubjectType").map(|s| s.trim().to_string()).unwrap_or_default(),
            family: field(n, "Family").map(|s| s.trim().to_string()).unwrap_or_default(),
            object_type: field(n, "ObjectType").map(|s| s.trim().to_string()).unwrap_or_default(),
            until: field(n, "Until").map(|s| s.trim().to_string()).unwrap_or_default(),
            amount: field(n, "Amount").map(|s| s.trim().to_string()).unwrap_or_default(),
            role: field(n, "Role").map(|s| s.trim().to_string()).unwrap_or_default(),
            place: field(n, "Place").map(|s| s.trim().to_string()).unwrap_or_default(),
            modality: field(n, "Modality").map(|s| s.trim().to_string()).unwrap_or_else(|| "stated".into()),
        })
        .collect()
}

/// Keeps the facts the source supports: both parties named in it, and a quotation that is in
/// it word for word, or that closely matches one of its sentences (which then replaces it).
/// Returns how many new facts were stored.
pub fn store(desk: &Desk, source: &Article, found: &[Found]) -> Result<usize> {
    let whole = format!("{}\n{}", source.title, source.body);
    desk.batch(|| {
        let mut added = 0;
        for f in found {
            let person = f.subject_kind == "person";
            if !present(&f.subject, &whole, person) || text::len16(&f.subject) < 2 {
                continue;
            }
            let party = is_kind(&f.object_kind);
            if party && !present(&f.object, &whole, f.object_kind == "person") {
                continue;
            }
            if !party && f.object.is_empty() {
                continue;
            }
            let Some(quote) = snap(&f.quote, &format!("{} {}", f.subject, f.object), source) else { continue };
            // The passage the quotation comes from must name both parties: a sentence about
            // something else, however many words it shares, does not support the fact.
            let near = near(&whole, &quote);
            if !present(&f.subject, &near, person) || party && !present(&f.object, &near, f.object_kind == "person") {
                continue;
            }
            let subject = desk.resolve(&f.subject, if is_kind(&f.subject_kind) { &f.subject_kind } else { "thing" }, source.id)?;
            let obj = if party { desk.resolve(&f.object, &f.object_kind, source.id)? } else { 0 };
            // A party does not pay, fund or lead itself; that is a misreading.
            if subject == 0 || obj == subject {
                continue;
            }
            let relation = crate::ontology::map(&f.relation, &f.family);
            let detail = FactDetail {
                phrase: cut(f.relation.trim(), 80),
                modality: if MODALITIES.contains(&f.modality.as_str()) { f.modality.clone() } else { "stated".into() },
                amount: cut(&f.amount, 60),
                role: cut(&f.role, 80),
                place: cut(&f.place, 90),
                until: day(&f.until),
            };
            if desk.add_fact(subject, &relation, obj, if party { "" } else { &f.object }, &day(&f.date), source.id, &quote, "model", Some(&detail))? > 0 {
                added += 1;
            }
            desk.set_fine(subject, &crate::ontology::fine(if veiled(&f.subject, person) { "person/unnamed" } else { &f.subject_type }, if is_kind(&f.subject_kind) { &f.subject_kind } else { "thing" }))?;
            if party {
                desk.set_fine(obj, &crate::ontology::fine(if veiled(&f.object, f.object_kind == "person") { "person/unnamed" } else { &f.object_type }, &f.object_kind))?;
            }
        }
        Ok(added)
    })
}

/// Stores facts read from a structured record. The record's own line is the quotation.
pub fn store_records(desk: &Desk, source: &Article, found: &[RecordFact]) -> Result<usize> {
    desk.batch(|| {
        let mut added = 0;
        for f in found {
            if text::len16(f.subject.trim()) < 2 || f.object.trim().is_empty() || !source.body.contains(&f.line) {
                continue;
            }
            let subject = desk.resolve(&f.subject, &f.subject_kind, source.id)?;
            let party = is_kind(&f.object_kind);
            let obj = if party { desk.resolve(&f.object, &f.object_kind, source.id)? } else { 0 };
            if desk.add_fact(subject, &f.relation, obj, if party { "" } else { &f.object }, &day(&f.date), source.id, &f.line, "record", None)? > 0 {
                added += 1;
            }
        }
        Ok(added)
    })
}

/// Trimmed and cut to at most n characters (UTF-16 units), trailing white space removed.
fn cut(s: &str, n: usize) -> String {
    let s = s.trim();
    if text::len16(s) > n { text::left16(s, n).trim_end().to_string() } else { s.to_string() }
}

/// A date as `YYYY`, `YYYY-MM` or `YYYY-MM-DD`, or "" (years 1700–2100).
pub fn day(date: &str) -> String {
    let Some(m) = re!(r"^([0-9]{4})(?:-([0-9]{2}))?(?:-([0-9]{2}))?").captures(date) else { return String::new() };
    let year: i32 = m[1].parse().unwrap_or(0);
    if !(1700..=2100).contains(&year) {
        return String::new();
    }
    m[0].trim_end_matches('-').to_string()
}

/// The quotation with the sentence or two before it, where a pronoun's subject is named.
fn near(whole: &str, quote: &str) -> String {
    let Some((b, _)) = text::find_ignore_case(whole, quote) else { return quote.to_string() };
    let at = text::units_before(whole, b);
    let start = at.saturating_sub(240);
    let end = (at + text::len16(quote)).min(text::len16(whole));
    text::slice16(whole, start, end - start)
}

/// A person the source describes but does not name (`ontology::unnamed`).
fn veiled(name: &str, person: bool) -> bool {
    person && crate::ontology::unnamed(name)
}

/// Named, or, for an unnamed person, [`described`].
fn present(name: &str, text_: &str, person: bool) -> bool {
    if veiled(name, person) { described(name, text_) } else { named(name, text_, person) }
}

/// What says a source keeps someone's name back (research.md 6.3).
const WITHHELD: [&str; 12] = [
    "unnamed",
    "anonymous",
    "anonymity",
    "not named",
    "not be named",
    "not to be named",
    "not authorized",
    "not authorised",
    "declined to be identified",
    "declined to be named",
    "not identified",
    "familiar with",
];

const DESCRIBING: [&str; 20] =
    ["a", "an", "one", "the", "two", "three", "several", "some", "unnamed", "anonymous", "unidentified", "at", "of", "for", "and", "in", "on", "with", "from", "who"];

/// True when the text describes an unnamed person (research.md 6.3): it says a name is kept back
/// ([`WITHHELD`], lower case), and it holds, as a whole word, one word of the description longer
/// than two letters that is not an article, count or filler.
pub fn described(name: &str, text_: &str) -> bool {
    let low = text::lower(text_);
    if !WITHHELD.iter().any(|w| low.contains(w)) {
        return false;
    }
    crate::ontology::norm(name)
        .split(' ')
        .filter(|w| text::len16(w) > 2 && !DESCRIBING.contains(w))
        .any(|w| Regex::new(&format!(r"\b{}\b", regex::escape(w))).is_ok_and(|r| r.is_match(&low)))
}

/// True when the text names the party: in full, by its key, by its acronym or (for a person)
/// by surname (`data.md` 8.4).
pub fn named(name: &str, text_: &str, person: bool) -> bool {
    let name = name.trim();
    if text::len16(name) < 2 {
        return false;
    }
    if text::contains_ignore_case(text_, &text::bare(name)) {
        return true;
    }
    if let Some(m) = re!(r"\(([^)]+)\)").captures(name) {
        if text_.contains(&m[1]) {
            return true;
        }
    }
    let key = Desk::name_key(name);
    if text::len16(&key) > 1 && text::contains_ignore_case(text_, &key) {
        return true;
    }
    let initials = Desk::initials(&key);
    if text::len16(&initials) >= 3 {
        if let Ok(r) = Regex::new(&format!(r"\b{}\b", regex::escape(&text::upper(&initials)))) {
            if r.is_match(text_) {
                return true;
            }
        }
    }
    if !person {
        return false;
    }
    let parts: Vec<&str> = key.split(' ').collect();
    let last = parts[parts.len() - 1];
    parts.len() > 1
        && text::len16(last) > 3
        && Regex::new(&format!(r"(?i)\b{}\b", regex::escape(last))).is_ok_and(|r| r.is_match(text_))
}

fn sentences(body: &str) -> Vec<String> {
    body.split('\n')
        .flat_map(|line| {
            text::split_sentences(line, &['.', '!', '?', '”', '"'], |c| crate::memory::is_lu(c) || c == '“' || c == '"')
        })
        .map(|s| s.trim().to_string())
        .filter(|s| text::len16(s) > 20)
        .collect()
}

/// The quotation if the source contains it (in the source's own casing); otherwise the source
/// sentence that shares at least 60 percent of its words; otherwise `None` (`data.md` 8.6).
pub fn snap(quote: &str, hint: &str, source: &Article) -> Option<String> {
    let quote = text::trim_chars(quote.trim(), &['"', '“', '”']).to_string();
    let whole = format!("{} {}", source.title, source.body);
    if text::len16(&quote) >= 12 {
        if let Some((b, e)) = text::find_ignore_case(&whole, &quote) {
            return Some(whole[b..e].to_string());
        }
    }
    let wanted = text::term_set(if quote.is_empty() { hint } else { &quote });
    if wanted.is_empty() {
        return None;
    }
    let mut best: Option<(String, f64)> = None;
    for s in sentences(&source.body).into_iter().chain(std::iter::once(source.title.clone())) {
        let score = text::terms(&s).iter().filter(|t| wanted.contains(*t)).count() as f64 / wanted.len() as f64;
        if best.as_ref().is_none_or(|b| score > b.1) {
            best = Some((s, score));
        }
    }
    let (sentence, score) = best?;
    if score < 0.6 || text::len16(&sentence) < 12 {
        return None;
    }
    Some(if text::len16(&sentence) > 400 { text::left16(&sentence, 400) } else { sentence })
}

// ---- Asking a model (the models side of Facts.cs) ----------------------------------------------

/// The system message for reading facts (`prompts/facts-system.txt`).
pub fn system() -> Result<String> {
    crate::shared::prompt("facts-system.txt")
}

/// The reading instructions (`Facts.Instructions`): `prompts/facts-extract.txt` up to its
/// source block.
pub fn instructions() -> Result<String> {
    let template = crate::shared::prompt("facts-extract.txt")?;
    Ok(template.split("

Source title:").next().unwrap_or("").to_string())
}

/// The JSON schema the reply must follow (`prompts/facts-schema.json`), properties in order.
pub fn schema() -> Result<crate::dotnet_json::Json> {
    let v: serde_json::Value = serde_json::from_str(&crate::shared::prompt("facts-schema.json")?)?;
    Ok(crate::dotnet_json::from_value(&v))
}

/// The user message for one piece of a source: `prompts/facts-extract.txt` with `{{title}}`,
/// `{{date}}` and `{{text}}` filled in (in one pass, so source text is never re-expanded).
pub fn prompt(title: &str, date: &str, body: &str) -> Result<String> {
    let template = crate::shared::prompt("facts-extract.txt")?;
    let mut out = String::with_capacity(template.len() + body.len());
    let mut rest = template.as_str();
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let (value, skip) = if after.starts_with("{{title}}") {
            (title, 9)
        } else if after.starts_with("{{date}}") {
            (date, 8)
        } else if after.starts_with("{{text}}") {
            (body, 8)
        } else {
            ("{{", 2)
        };
        out.push_str(value);
        rest = &after[skip..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Asks the model for the facts in one piece of text (`Facts.Extract`): one chat call,
/// `max_tokens` 2800, with the facts schema. Nothing is checked or stored.
pub fn extract(models: &dyn crate::llm::Chat, title: &str, date: &str, body: &str, cancel: &crate::Cancel) -> Result<Vec<Found>> {
    let reply = models.chat(&system()?, &prompt(title, date, body)?, cancel, Some(&schema()?), 2800)?;
    Ok(parse(&reply))
}

/// Reads one source for facts unless this version of it was read before (`Facts.Read`).
/// Long sources are read in up to three windows sized to the model's context. Returns how
/// many new facts were stored.
pub fn read(desk: &Desk, models: &dyn crate::llm::Chat, source: &Article, model: &str, cancel: &crate::Cancel) -> Result<usize> {
    let body = &source.body;
    let digest = digest(&source.title, body);
    if desk.facts_read(source.id, &digest)? || text::len16(body) < 120 {
        return Ok(0);
    }
    // Three characters a token, leaving room for the instructions and the answer.
    let window = ((models.context() as i64 - 2200) * 3).clamp(3000, 24000) as usize;
    let length = text::len16(body);
    let mut added = 0;
    let (mut start, mut pass) = (0usize, 0);
    while start < length && pass < 3 {
        let part = text::slice16(body, start, window.min(length - start));
        added += store(desk, source, &extract(models, &source.title, &source.date, &part, cancel)?)?;
        start += window;
        pass += 1;
    }
    let file = std::path::Path::new(model).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    desk.mark_facts_read(source.id, &digest, &file)?;
    Ok(added)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days() {
        assert_eq!(day("2019-03-15"), "2019-03-15");
        assert_eq!(day("2019-3"), "2019");
        assert_eq!(day("1600"), "");
        assert_eq!(day(""), "");
    }

    #[test]
    fn snapping() {
        let a = Article::new(1, "City hired Veolia", "https://x/", "In February 2015, the City of Flint paid Veolia $40,000 to review the water system. Veolia's report did not mention lead. Mayor Dayne Walling praised the review.", "");
        assert_eq!(snap("Mayor Dayne Walling praised the review of Veolia work", "", &a).as_deref(), Some("Mayor Dayne Walling praised the review."));
        assert_eq!(snap("Veolia executives knew about lead in January", "", &a), None);
    }
    #[test]
    fn request_matches_fixture() {
        let story = crate::shared::fixture_json("test-story.json").unwrap();
        let r = &story["request"];
        assert_eq!(system().unwrap(), r["system"].as_str().unwrap());
        assert_eq!(instructions().unwrap(), r["instructions"].as_str().unwrap());
        let a = &story["article"];
        assert_eq!(prompt(a["title"].as_str().unwrap(), a["date"].as_str().unwrap(), a["body"].as_str().unwrap()).unwrap(), r["user"].as_str().unwrap());
        assert_eq!(schema().unwrap().to_compact(), r["schemaText"].as_str().unwrap());
    }
}
