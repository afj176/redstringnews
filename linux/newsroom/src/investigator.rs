//! The investigator (Investigator.cs, `shared/spec/research.md` section 5): a research loop in
//! which a local model chooses tools, then a cited draft whose every quotation is held to the
//! evidence, the subjects pinned to the board, and the case's connections and follow-ups.

use crate::desk::{is_kind, Article, Claim, Desk, Draft, Person, Picture, Subject};
use crate::dotnet_json::Json;
use crate::llm::{self, Chat};
use crate::records::{self, Finding};
use crate::research::{self, s, WebHit};
use crate::text::{self, re};
use crate::{connections, facts, semantic, snapshots, wire, Cancel, Error, Result};
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

/// Research steps before the draft, unless the `research-steps` setting says otherwise.
pub const DEFAULT_STEPS: i32 = 12;

/// The kit: groups of (key, description), from `shared/prompts/investigator-tools.txt`.
pub static KIT: LazyLock<Vec<(String, Vec<(String, String)>)>> = LazyLock::new(|| {
    let mut kit: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for line in crate::shared::prompt("investigator-tools.txt").unwrap_or_default().lines() {
        if let Some(tool) = line.strip_prefix("- ") {
            if let (Some((key, what)), Some(group)) = (tool.split_once(": "), kit.last_mut()) {
                group.1.push((key.to_string(), what.to_string()));
            }
        } else if let Some(group) = line.strip_suffix(':') {
            kit.push((group.to_string(), Vec::new()));
        }
    }
    kit
});

/// Every tool key, in kit order (`Tools.Keys`).
pub fn tools() -> Vec<String> {
    KIT.iter().flat_map(|g| g.1.iter().map(|t| t.0.clone())).collect()
}

/// A tool's description, if it is in the kit.
pub fn tool(key: &str) -> Option<String> {
    KIT.iter().flat_map(|g| g.1.iter()).find(|t| t.0 == key).map(|t| t.1.clone())
}

/// The tools follow-ups may propose.
pub fn searchable() -> Vec<String> {
    tools().into_iter().filter(|k| !matches!(k.as_str(), "images" | "media" | "compare" | "read" | "related")).collect()
}

/// The menu the model sees, limited to `only` when given.
pub fn menu(only: Option<&[String]>) -> String {
    KIT.iter()
        .map(|g| {
            let lines: Vec<String> = g.1.iter().filter(|t| only.is_none_or(|o| o.contains(&t.0))).map(|t| format!("- {}: {}", t.0, t.1)).collect();
            format!("{}:\n{}", g.0, lines.join("\n"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The register lookups a party file offers: tool, what it checks, suits people, suits
/// organizations, host.
pub const REGISTERS: [(&str, &str, bool, bool, &str); 8] = [
    ("spending", "federal contracts and grants", false, true, "usaspending.gov"),
    ("donations", "federal campaign contributions", true, true, "fec.gov"),
    ("lobbying", "federal lobbying filings", false, true, "lda.gov"),
    ("companies", "company registrations", false, true, "gleif.org"),
    ("nonprofits", "nonprofit tax filings", false, true, "propublica.org"),
    ("filings", "SEC filings", true, true, "sec.gov"),
    ("sanctions", "sanctions lists", true, true, "treas.gov"),
    ("offshore", "the Offshore Leaks database", true, true, "icij.org"),
];

/// A prompt file with `{{name}}` placeholders filled in, in one pass (values are never
/// re-expanded).
pub fn fill(file: &str, values: &[(&str, &str)]) -> Result<String> {
    let template = crate::shared::prompt(file)?;
    let mut out = String::with_capacity(template.len());
    let mut rest = template.as_str();
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        match values.iter().find(|(k, _)| after[2..].starts_with(k) && after[2 + k.len()..].starts_with("}}")) {
            Some((k, v)) => {
                out.push_str(v);
                rest = &after[k.len() + 4..];
            }
            None => {
                out.push_str("{{");
                rest = &after[2..];
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// `long.TryParse` (invariant): surrounding whitespace and a sign allowed.
fn parse_long(s_: &str) -> Option<i64> {
    let t = s_.trim();
    t.strip_prefix('+').unwrap_or(t).parse::<i64>().ok()
}

fn file_name(model: &str) -> String {
    Path::new(model).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The investigator's sentences: lines split after `.!?”"` before an ASCII capital or opening
/// quote, trimmed, longer than 20.
pub fn sentences(t: &str) -> Vec<String> {
    t.split('\n')
        .flat_map(|line| text::split_sentences(line, &['.', '!', '?', '”', '"'], |c| c.is_ascii_uppercase() || c == '“' || c == '"'))
        .map(|x| x.trim().to_string())
        .filter(|x| text::len16(x) > 20)
        .collect()
}

/// The host of a URL without `www.`, or the text itself.
fn site(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) => u.host_str().map(|h| h.replace("www.", "")).unwrap_or_default(),
        Err(_) => url.to_string(),
    }
}

/// True when a search asks for nearly the same words as one already run.
pub fn repeats(key: &str, done: &[String]) -> bool {
    let parts: Vec<&str> = key.split(' ').collect();
    let group = parts[0];
    let words: HashSet<&str> = parts[1..].iter().copied().collect();
    done.iter().any(|d| {
        if d == key {
            return true;
        }
        let other_parts: Vec<&str> = d.split(' ').collect();
        if other_parts[0] != group || matches!(group, "open" | "archive" | "domain") || words.is_empty() {
            return false;
        }
        let other: HashSet<&str> = other_parts[1..].iter().copied().collect();
        !other.is_empty() && words.intersection(&other).count() as f64 / words.union(&other).count() as f64 >= 0.75
    })
}

/// Holds every quotation to the evidence (section 5.11).
pub fn ground(draft: &Draft, evidence: &[Article]) -> Draft {
    let text_of = |a: &Article| format!("{} {}", a.title, a.body);
    let mut kept: Vec<Claim> = Vec::new();
    for claim in &draft.claims {
        let quote = text::trim_chars(claim.quote.trim(), &['"', '“', '”']).to_string();
        let cited = evidence.iter().find(|a| a.id == claim.source);
        if let Some(c) = cited {
            if text::len16(&quote) >= 12 && text::contains_ignore_case(&text_of(c), &quote) {
                kept.push(Claim { quote, ..claim.clone() });
                continue;
            }
        }
        let wanted = text::term_set(if quote.is_empty() { &claim.text } else { &quote });
        if wanted.is_empty() {
            continue;
        }
        let best = |a: &Article| -> (i64, String, f64) {
            let mut top: Option<(i64, String, f64)> = None;
            for x in sentences(&a.body).into_iter().chain(std::iter::once(a.title.clone())) {
                let score = text::term_set(&x).iter().filter(|t| wanted.contains(*t)).count() as f64 / wanted.len() as f64;
                if top.as_ref().is_none_or(|t| score > t.2) {
                    top = Some((a.id, x, score));
                }
            }
            top.unwrap_or((a.id, String::new(), 0.0))
        };
        let mut found = cited.map(best).unwrap_or((0, String::new(), 0.0));
        if found.2 < 0.6 {
            let mut elsewhere: Option<(i64, String, f64)> = None;
            for a in evidence {
                let b = best(a);
                if elsewhere.as_ref().is_none_or(|e| b.2 > e.2) {
                    elsewhere = Some(b);
                }
            }
            if let Some(e) = elsewhere {
                if e.2 >= 0.75 {
                    found = e;
                }
            }
        }
        if found.2 < 0.6 || text::len16(&found.1) < 12 {
            continue;
        }
        let sentence = if text::len16(&found.1) > 320 { text::left16(&found.1, 320) } else { found.1.clone() };
        if let Some(source) = evidence.iter().find(|a| a.id == found.0) {
            if text::contains_ignore_case(&text_of(source), &sentence) {
                kept.push(Claim { source: source.id, quote: sentence, ..claim.clone() });
            }
        }
    }
    let mut seen = HashSet::new();
    Draft { claims: kept.into_iter().filter(|c| seen.insert((c.source, c.quote.clone()))).collect(), ..draft.clone() }
}

/// Subjects the sources actually name (section 5.12).
pub fn subjects(draft: &Draft, evidence: &[Article]) -> Vec<Subject> {
    let all = evidence.iter().map(|a| format!("{} {}", a.title, a.body)).chain(draft.claims.iter().map(|c| c.text.clone())).collect::<Vec<_>>().join("\n");
    let mut seen = HashSet::new();
    draft
        .subjects
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|s_| Subject { name: text::squash(&s_.name), kind: if is_kind(&s_.kind) { s_.kind } else { "thing".into() }, role: s_.role.trim().to_string() })
        .filter(|s_| text::len16(&s_.name) > 1 && s_.name.chars().next().is_some_and(char::is_alphabetic) && text::contains_ignore_case(&all, &s_.name))
        .filter(|s_| seen.insert(text::upper(&s_.name)))
        .take(8)
        .collect()
}

fn reply_json(reply: &str) -> Result<serde_json::Value> {
    research::parse_json(reply)
}

/// One investigation's working state (C# `Investigator`).
pub struct Investigator<'a> {
    desk: &'a Desk,
    models: &'a mut dyn Chat,
    seen: Vec<(i64, String)>,
    order: Vec<i64>,
    pictures: Vec<(String, Vec<Picture>)>,
    corpus: Vec<Article>,
    hits: Vec<WebHit>,
    offered: Vec<WebHit>,
    brief: String,
}

impl<'a> Investigator<'a> {
    pub fn new(desk: &'a Desk, models: &'a mut dyn Chat) -> Investigator<'a> {
        Investigator { desk, models, seen: Vec::new(), order: Vec::new(), pictures: Vec::new(), corpus: Vec::new(), hits: Vec::new(), offered: Vec::new(), brief: String::new() }
    }

    /// The sources shown so far, in the order first shown.
    pub fn seen(&self) -> Vec<i64> {
        self.seen.iter().map(|s_| s_.0).collect()
    }

    /// Records what the model has read of a source.
    fn show(&mut self, a: &Article, t: &str) {
        match self.seen.iter_mut().find(|s_| s_.0 == a.id) {
            Some(notes) => {
                if !notes.1.contains(t) {
                    if !notes.1.is_empty() {
                        notes.1.push('\n');
                    }
                    notes.1.push_str(t);
                }
            }
            None => self.seen.push((a.id, t.to_string())),
        }
        self.order.retain(|&x| x != a.id);
        self.order.push(a.id);
    }

    fn evidence(&mut self, rows: &[Article], cap: usize) -> Result<String> {
        if rows.is_empty() {
            return crate::shared::prompt("investigator-evidence-empty.txt");
        }
        let mut lines = Vec::new();
        for a in rows.iter().take(6) {
            let excerpt = text::left16(&a.body, cap);
            self.show(a, &excerpt);
            lines.push(
                Json::object().with("source", a.id).with("Title", &a.title).with("Domain", a.domain()).with("Date", &a.date).with("excerpt", excerpt).to_compact(),
            );
        }
        Ok(lines.join("\n"))
    }

    fn stored(&mut self, title: &str, url: &str, body: &str, date: &str) -> Result<Article> {
        let kept = self.desk.keep(title, url, body, date)?;
        self.corpus.retain(|a| a.id != kept.id);
        self.corpus.insert(0, kept.clone());
        Ok(kept)
    }

    fn address(&self, arg: &str) -> String {
        let a = arg.trim();
        if let Some(n) = parse_long(a.trim_start_matches('#')) {
            if n >= 1 && n as usize <= self.hits.len() && n <= i32::MAX as i64 {
                return self.hits[n as usize - 1].url.clone();
            }
        }
        if let Some(id) = parse_long(a) {
            if let Some(stored) = self.corpus.iter().find(|x| x.id == id) {
                return stored.url.clone();
            }
        }
        a.to_string()
    }

    /// A call reduced to what it asks for, so reworded repeats are recognised.
    pub fn key(&self, tool: &str, arg: &str) -> String {
        let group = if tool == "fetch" { "open" } else { tool };
        if matches!(group, "open" | "archive" | "domain") {
            return format!("{group} {}", text::lower(self.address(arg).trim().trim_end_matches('/')));
        }
        if let Some(id) = parse_long(arg) {
            return format!("{group} {id}");
        }
        let mut words = text::terms(arg);
        words.sort();
        format!("{group} {}", words.join(" "))
    }

    /// The sources read so far and the sites they come from (distinct, ignoring case).
    fn reading(&self) -> (Vec<Article>, Vec<String>) {
        let read: Vec<Article> = self.seen.iter().filter_map(|s_| self.corpus.iter().find(|a| a.id == s_.0).cloned()).collect();
        let mut sites: Vec<String> = Vec::new();
        for a in &read {
            let d = a.domain();
            if !sites.iter().any(|x| text::upper(x) == text::upper(&d)) {
                sites.push(d);
            }
        }
        (read, sites)
    }

    /// What a reporter would do next when the model repeats itself or stops too early.
    pub fn next_best(&self, done: &[String]) -> Option<(String, String)> {
        let (read, sites) = self.reading();
        let urls: HashSet<String> = read.iter().map(|a| text::upper(a.url.trim_end_matches('/'))).collect();
        let story = text::terms(&self.brief);
        let threshold = story.len().min(2.max(story.len().div_ceil(2)));
        let mut unopened: Vec<(&WebHit, usize)> = self
            .offered
            .iter()
            .filter(|h| !urls.contains(&text::upper(h.url.trim_end_matches('/'))) && !repeats(&self.key("open", &h.url), done))
            .map(|h| (h, text::terms(&format!("{} {}", h.title, h.snippet)).iter().filter(|t| story.contains(t)).count()))
            .filter(|x| x.1 >= threshold)
            .collect();
        unopened.sort_by(|a, b| b.1.cmp(&a.1));
        let names: HashSet<String> = re!(r"\b\p{Lu}[\p{L}\p{N}-]+").find_iter(&self.brief).map(|m| text::lower(m.as_str())).filter(|n| story.contains(n)).collect();
        let named = |h: &WebHit, title_only: bool| {
            names.is_empty() || text::terms(&if title_only { h.title.clone() } else { format!("{} {}", h.title, h.snippet) }).iter().any(|t| names.contains(t))
        };
        if let Some(fresh) = unopened.iter().find(|x| !sites.iter().any(|s_| text::upper(s_) == text::upper(&site(&x.0.url))) && named(x.0, false)) {
            return Some(("open".into(), fresh.0.url.clone()));
        }
        let gist = story.iter().take(5).cloned().collect::<Vec<_>>().join(" ");
        for (tool, arg) in [("news", gist.clone()), ("web", format!("{gist} records documents"))] {
            if !repeats(&self.key(tool, &arg), done) {
                return Some((tool.into(), arg));
            }
        }
        if let Some(more) = unopened.iter().find(|x| named(x.0, true)) {
            return Some(("open".into(), more.0.url.clone()));
        }
        if !repeats(&self.key("wiki", &gist), done) {
            return Some(("wiki".into(), gist));
        }
        None
    }

    fn listing(&mut self, found: Vec<WebHit>) -> String {
        for h in &found {
            if !self.offered.iter().any(|o| o.url == h.url) {
                self.offered.push(h.clone());
            }
        }
        self.hits = found;
        if self.hits.is_empty() {
            return "No results. Try different words.".into();
        }
        self.hits
            .iter()
            .enumerate()
            .map(|(i, h)| {
                format!(
                    "{}. {} — {}{}\n   {}{}",
                    i + 1,
                    h.title,
                    h.site,
                    if h.date.is_empty() { String::new() } else { format!(" · {}", h.date) },
                    h.url,
                    if h.snippet.is_empty() { String::new() } else { format!("\n   {}", text::left16(&h.snippet, 240)) }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\nOpen a result to read it and make it citable."
    }

    /// Web search, falling back to the encyclopedia and the news index when refused.
    fn web_search(&mut self, query: &str, cancel: &Cancel) -> Result<String> {
        match research::web(query, &self.desk.setting("brave-key")?, cancel) {
            Ok(found) => Ok(self.listing(found)),
            Err(Error::Http(refused, _)) if !cancel.is_cancelled() => {
                let mut found = match research::news(query, cancel) {
                    Ok(n) => n,
                    Err(Error::Http(..)) => Vec::new(),
                    Err(e) => return Err(e),
                };
                let mut wiki = research::encyclopedia(query, cancel)?;
                wiki.append(&mut found);
                Ok(format!("Web search is unavailable right now ({refused}) Results from Wikipedia and the news index instead:\n{}", self.listing(wiki)))
            }
            Err(e) => Err(e),
        }
    }

    fn found(&self, arg: &str) -> Vec<Article> {
        wire::search(&self.corpus, arg, 12)
    }

    fn by_id(&self, id: i64) -> Option<Article> {
        self.corpus.iter().find(|a| a.id == id).cloned()
    }

    /// Runs one tool (section 5.4).
    pub fn use_tool(&mut self, tool: &str, arg: &str, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<String> {
        let id = parse_long(arg).unwrap_or(0);
        let source = parse_long(arg).and_then(|i| self.by_id(i));
        let desk = self.desk;
        match tool {
            "read" => match source {
                None => Ok("Unknown source ID.".into()),
                Some(a) => self.evidence(&[a], 2400),
            },
            "related" => match source {
                None => Ok("Unknown source ID.".into()),
                Some(a) => {
                    let others: Vec<Article> = self.corpus.iter().filter(|x| x.id != id).cloned().collect();
                    let rows = wire::search(&others, &a.title, 12);
                    self.evidence(&rows, 720)
                }
            },
            "semantic" | "search" => {
                let found = semantic::search(desk, arg, progress, cancel, false)?;
                self.corpus = desk.shareable()?;
                let rows = if found.is_empty() { self.found(arg) } else { found };
                self.evidence(&rows, 720)
            }
            "timeline" => {
                let mut rows = self.found(arg);
                rows.sort_by(|a, b| a.date.cmp(&b.date));
                self.evidence(&rows, 720)
            }
            "coverage" => {
                let mut groups: Vec<(String, usize)> = Vec::new();
                for a in self.found(arg) {
                    let d = a.domain();
                    match groups.iter_mut().find(|g| g.0 == d) {
                        Some(g) => g.1 += 1,
                        None => groups.push((d, 1)),
                    }
                }
                let c = groups.iter().map(|g| format!("{}: {}", g.0, g.1)).collect::<Vec<_>>().join(", ");
                Ok(if c.is_empty() { "Nothing stored matches.".into() } else { c })
            }
            "recent" => {
                let rows: Vec<Article> = self.corpus.iter().filter(|a| text::contains_ignore_case(&a.domain(), arg.trim())).cloned().collect();
                self.evidence(&rows, 720)
            }
            "quotes" => {
                let rows: Vec<Article> = self.corpus.iter().filter(|a| text::contains_ignore_case(&a.body, arg.trim())).cloned().collect();
                self.evidence(&rows, 720)
            }
            "leads" => {
                let l = wire::leads(&self.corpus)
                    .iter()
                    .map(|l| format!("{} · sources {}", l.anchor, l.sources.iter().take(4).map(|a| a.id.to_string()).collect::<Vec<_>>().join(",")))
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(if l.is_empty() { "No shared threads yet.".into() } else { l })
            }
            "statements" => {
                let name = arg.trim();
                let surname = name.split(' ').filter(|w| !w.is_empty()).next_back().unwrap_or(name).to_string();
                let mut lines = Vec::new();
                for a in wire::search(&self.corpus, name, 30) {
                    for s_ in sentences(&a.body) {
                        if text::contains_ignore_case(&s_, &surname) && re!(r#"(?i)[“"]|\b(said|says|told|stated|according to|wrote|denied|declined)\b"#).is_match(&s_) {
                            self.show(&a, &s_);
                            lines.push(format!("[source {}, {}] {}", a.id, a.domain(), text::left16(&s_, 400)));
                            if lines.len() == 14 {
                                return Ok(lines.join("\n"));
                            }
                        }
                    }
                }
                Ok(if lines.is_empty() { "No quoted statements found.".into() } else { lines.join("\n") })
            }
            "mentions" => {
                let mut names: Vec<String> = arg.split(['|', '&', ',']).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect();
                if names.len() < 2 {
                    names = re!(r"(?i)\s+and\s+").split(arg).map(|n| n.trim().to_string()).collect();
                }
                if names.len() < 2 {
                    return Ok("Give two names separated by |.".into());
                }
                let both: Vec<Article> =
                    self.corpus.iter().filter(|a| names.iter().all(|n| text::contains_ignore_case(&format!("{} {}", a.title, a.body), n))).cloned().collect();
                if both.is_empty() {
                    Ok(format!("No stored report names both {} and {}.", names[0], names[1]))
                } else {
                    Ok(format!("{} reports name both.\n{}", both.len(), self.evidence(&both, 720)?))
                }
            }
            "figures" => {
                let pattern = re!(
                    r"(?i)([$€£¥]\s?\d[\d,.]*\s?(million|billion|trillion|bn|m|k)?\b|\b\d[\d,.]*\s?(%|percent|per cent|million|billion|trillion|dollars|euros|pounds|people|deaths|victims|jobs|homes|tonnes|tons|acres|votes|years|months|cases|patients|residents|workers|children)\b)"
                );
                let mut lines = Vec::new();
                for a in self.found(arg) {
                    for s_ in sentences(&a.body).into_iter().filter(|s_| pattern.is_match(s_)).take(3) {
                        self.show(&a, &s_);
                        lines.push(format!("[source {}, {}] {}", a.id, a.domain(), text::left16(&s_, 360)));
                        if lines.len() == 18 {
                            return Ok(lines.join("\n"));
                        }
                    }
                }
                Ok(if lines.is_empty() { "No figures found in matching reports.".into() } else { lines.join("\n") })
            }
            "entities" => {
                let mut counts: Vec<(String, usize)> = Vec::new();
                for a in self.found(arg) {
                    let whole = format!("{} {}", a.title, a.body);
                    for m in re!(r"\b[A-Z][a-z]+(?: (?:of |de |van |von )?[A-Z][a-z]+)+").find_iter(&whole) {
                        match counts.iter_mut().find(|c| c.0 == m.as_str()) {
                            Some(c) => c.1 += 1,
                            None => counts.push((m.as_str().to_string(), 1)),
                        }
                    }
                }
                counts.sort_by(|a, b| b.1.cmp(&a.1));
                let e = counts.iter().take(24).map(|c| format!("{} ({})", c.0, c.1)).collect::<Vec<_>>().join(", ");
                Ok(if e.is_empty() { "No recurring names.".into() } else { e })
            }
            "compare" => {
                let ids: Vec<i64> = re!(r"\d+").find_iter(arg).map(|m| m.as_str().parse::<i64>().unwrap_or(0)).collect();
                let pair = if ids.len() < 2 { (None, None) } else { (self.by_id(ids[0]), self.by_id(ids[1])) };
                match pair {
                    (Some(a), Some(b)) => self.evidence(&[a, b], 1800),
                    _ => Ok("Give two stored source IDs, such as 12 | 15.".into()),
                }
            }
            "media" => {
                let m = desk
                    .exhibits()?
                    .into_iter()
                    .filter(|e| e.source == id)
                    .take(5)
                    .map(|e| format!("Unverified model observation: {}", e.description))
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(if m.is_empty() { "No exhibits attached to that source.".into() } else { m })
            }
            "web" => self.web_search(arg, cancel),
            "news" => match research::news(arg, cancel) {
                Ok(found) => Ok(self.listing(found)),
                Err(Error::Http(busy, _)) if !cancel.is_cancelled() => {
                    Ok(format!("The news index is unavailable ({busy}) Web results instead:\n{}", self.web_search(&format!("{arg} news"), cancel)?))
                }
                Err(e) => Err(e),
            },
            "open" => {
                let page = research::open(&self.address(arg), cancel)?;
                let kept = self.stored(&page.title, &page.url, &page.body, &page.date)?;
                self.evidence(&[kept], 2400)
            }
            "fetch" => match source {
                None => {
                    let page = research::open(&self.address(arg), cancel)?;
                    let kept = self.stored(&page.title, &page.url, &page.body, &page.date)?;
                    self.evidence(&[kept], 2400)
                }
                Some(src) => {
                    let page = research::open(&src.url, cancel)?;
                    let kept = self.stored(&src.title, &src.url, &page.body, &src.date)?;
                    self.evidence(&[kept], 2400)
                }
            },
            "archive" => research::archive(&self.address(arg), cancel),
            "wiki" => match research::wikipedia(arg, cancel)? {
                None => Ok("No encyclopedia article found.".into()),
                Some(page) => {
                    let kept = self.stored(&page.title, &page.url, &page.body, &page.date)?;
                    self.evidence(&[kept], 2400)
                }
            },
            "profile" => match research::profile(arg, cancel)? {
                None => Ok("No structured record found under that name.".into()),
                Some(entity) => {
                    let kept = self.stored(&format!("{} — Wikidata profile", entity.label), &entity.url(), &entity.facts, &crate::iso_now())?;
                    self.evidence(&[kept], 3000)
                }
            },
            "domain" => {
                let record = research::domain(&self.address(arg), cancel)?;
                let kept = self.stored(&record.title, &record.url, &record.body, &record.date)?;
                self.evidence(&[kept], 2000)
            }
            "place" => research::place(arg, cancel),
            "papers" => self.findings(records::papers(arg, cancel)?, "No papers found."),
            "courts" => self.findings(records::gov_info(arg, true, &desk.setting("data-gov-key")?, cancel)?, "No court opinions found."),
            "government" => self.findings(records::gov_info(arg, false, &desk.setting("data-gov-key")?, cancel)?, "No government publications found."),
            "spending" => self.findings(records::spending(arg, cancel)?, "No federal contracts or grants found."),
            "donations" => self.findings(records::donations(arg, &desk.setting("data-gov-key")?, cancel)?, "No FEC contributions found under that name."),
            "lobbying" => self.findings(records::lobbying(arg, cancel)?, "No lobbying filings found."),
            "companies" => self.findings(records::companies(arg, cancel)?, "No registered company found under that name."),
            "filings" => self.findings(records::filings(arg, cancel)?, "No SEC filings mention that."),
            "offshore" => self.findings(records::offshore(arg, cancel)?, "No similar names in the Offshore Leaks database."),
            "sanctions" => self.findings(records::sanctions(arg, desk.root(), cancel)?, "The sanctions list could not be checked."),
            "nonprofits" => self.findings(records::nonprofits(arg, cancel)?, "No nonprofit found."),
            "rules" => self.findings(records::rules(arg, &desk.setting("data-gov-key")?, cancel)?, "No federal rules or dockets found."),
            "documents" => self.findings(records::documents(arg, cancel)?, "No public documents found."),
            "history" => self.findings(records::history(arg, cancel)?, "No historic newspaper pages found."),
            "ties" => {
                let brief = self.brief.clone();
                self.findings(records::ties(arg, &brief, cancel)?, "No documented relationships found.")
            }
            "known" => self.known(arg),
            "images" => {
                let name = arg.trim().to_string();
                let found = research::pictures(&name, "thing", &self.brief, cancel, None)?;
                match self.pictures.iter_mut().find(|p| text::upper(&p.0) == text::upper(&name)) {
                    Some(p) => p.1 = found.clone(),
                    None => self.pictures.push((name.clone(), found.clone())),
                }
                if found.is_empty() {
                    Ok(format!("No freely licensed pictures of {name} found."))
                } else {
                    Ok(format!(
                        "{} pictures of {name} found. They go on the board if {name} is listed in Subjects.\n{}",
                        found.len(),
                        found.iter().take(5).enumerate().map(|(i, p)| format!("{}. {} — {}, {} ({})", i + 1, p.title, p.license, p.credit, p.origin)).collect::<Vec<_>>().join("\n")
                    ))
                }
            }
            _ => {
                let rows = self.found(arg);
                self.evidence(&rows, 720)
            }
        }
    }

    /// Records become citable sources with their facts; documents to open are listed.
    fn findings(&mut self, found: Vec<Finding>, empty: &str) -> Result<String> {
        if found.is_empty() {
            return Ok(empty.into());
        }
        let mut out = String::new();
        let mut kept = Vec::new();
        let mut learned = 0;
        for f in found.iter().filter(|f| !f.body.is_empty()) {
            let article = self.stored(&f.title, &f.url, &f.body, &f.date)?;
            if !f.facts.is_empty() {
                learned += facts::store_records(self.desk, &article, &f.facts)?;
            }
            kept.push(article);
        }
        if !kept.is_empty() {
            out.push_str(&self.evidence(&kept, 1600)?);
        }
        if learned > 0 {
            out.push_str(&format!("\n({learned} facts from these records are now on file.)"));
        }
        let listed: Vec<WebHit> = found.iter().filter(|f| f.body.is_empty()).map(|f| WebHit::new(&f.title, &f.url, &f.summary, &f.date, &f.origin)).collect();
        if !listed.is_empty() {
            let l = self.listing(listed);
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&l);
        }
        Ok(out)
    }

    /// Runs one research tool outside an investigation, keeping what it finds.
    pub fn lookup(&mut self, tool: &str, argument: &str, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<String> {
        self.corpus = self.desk.shareable()?;
        self.brief = argument.to_string();
        self.use_tool(tool, &Desk::follow_up_argument(tool, argument), progress, cancel)
    }

    /// A stored source research may use: never one marked confidential.
    fn openable(&self, id: i64) -> Result<Option<Article>> {
        if self.desk.is_confidential(id)? { Ok(None) } else { self.desk.article_by_id(id) }
    }

    /// What the newsroom already holds about a name (section 5.5).
    fn known(&mut self, name: &str) -> Result<String> {
        let desk = self.desk;
        let mut lines = Vec::new();
        let mut sources = HashSet::new();
        if let Some(actor) = desk.known(name)? {
            for f in desk.facts_about(actor.id)?.into_iter().take(16) {
                let a = match self.by_id(f.source) {
                    Some(a) => Some(a),
                    None => self.openable(f.source)?,
                };
                let Some(a) = a else { continue };
                self.show(&a, &f.quote);
                sources.insert(a.id);
                lines.push(format!(
                    "[source {}, {}{}] {}: “{}”",
                    a.id,
                    a.domain(),
                    if f.date.is_empty() { String::new() } else { format!(", {}", f.date) },
                    f.sentence(),
                    f.quote
                ));
            }
        }
        for (p, _) in desk.find(name, None, 10)? {
            if lines.len() >= 24 || !facts::named(name, &p.text, true) {
                continue;
            }
            let a = match self.by_id(p.article) {
                Some(a) => Some(a),
                None => self.openable(p.article)?,
            };
            let Some(a) = a else { continue };
            self.show(&a, &p.text);
            sources.insert(a.id);
            lines.push(format!("[source {}, {}] {}", a.id, a.domain(), text::left16(&p.text, 360)));
        }
        let mut cases = Vec::new();
        for c in desk.cases()? {
            if desk.case_sources(c.id)?.iter().any(|s_| sources.contains(s_)) {
                cases.push(format!("RSN-{:03} “{}”", c.id, c.draft.title));
            }
        }
        if !cases.is_empty() {
            lines.insert(0, format!("Already part of: {}", cases.into_iter().take(5).collect::<Vec<_>>().join("; ")));
        }
        Ok(if lines.is_empty() { format!("Nothing on file about {name} yet.") } else { lines.join("\n") })
    }

    /// For the strongest new links, asks what facts would confirm or rule them out.
    fn missing_pieces(&mut self, case_id: i64, log: &dyn Fn(&str), cancel: &Cancel) -> Result<()> {
        let desk = self.desk;
        let asked: HashSet<i64> = desk.follow_ups(case_id)?.into_iter().map(|f| f.link).collect();
        let secret = desk.confidential()?;
        let schema = llm::schema("investigator-missing-pieces-schema.json")?;
        let keys = tools();
        let menu_text = menu(Some(&searchable()));
        for link in desk.links(case_id)?.into_iter().filter(|l| matches!(l.kind.as_str(), "chain" | "timing" | "elsewhere") && !asked.contains(&l.id)).take(6) {
            if desk.facts_by_ids(&link.facts)?.iter().any(|f| secret.contains(&f.source)) {
                continue;
            }
            log(&format!("Working out what would confirm or rule out: {}", link.title));
            let prompt = fill(
                "investigator-missing-pieces.txt",
                &[("brief", &self.brief), ("link_title", &link.title), ("link_detail", &link.detail), ("menu", &menu_text)],
            )?;
            let reply = self.models.chat(&crate::shared::prompt("investigator-system.txt")?, &prompt, cancel, Some(&schema), 700)?;
            let v = reply_json(&reply)?;
            for piece in research::items(&v["Pieces"]) {
                let tool_ = s(&piece["Tool"]);
                let question = s(&piece["Question"]).trim().to_string();
                let argument = s(&piece["Argument"]).trim().to_string();
                if keys.contains(&tool_) && text::len16(&question) > 8 && text::len16(&argument) > 1 {
                    desk.add_follow_up(case_id, link.id, &question, &tool_, &argument)?;
                }
            }
        }
        Ok(())
    }

    fn catch_up(&self, log: &dyn Fn(&str), cancel: &Cancel, failure: &str) -> Result<()> {
        if let Some(v) = self.desk.vectors() {
            match v.catch_up(self.desk, log, cancel, usize::MAX) {
                Ok(_) => {}
                Err(e @ (Error::Http(..) | Error::Io(_) | Error::InvalidOperation(_))) if !cancel.is_cancelled() => log(&format!("{failure}{e}")),
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Reads a case's sources for facts, indexes them, finds connections and proposes
    /// follow-ups. Returns how many new links were found.
    pub fn connect(&mut self, case_id: i64, model: &str, log: &dyn Fn(&str), cancel: &Cancel) -> Result<usize> {
        let desk = self.desk;
        let file = desk.cases()?.into_iter().find(|c| c.id == case_id).ok_or_else(|| Error::InvalidOperation("Sequence contains no matching element".into()))?;
        if self.brief.is_empty() {
            self.brief = file.draft.title.clone();
        }
        self.models.ready(model, log, cancel)?;
        let mut sources = Vec::new();
        for id in desk.case_sources(case_id)? {
            if let Some(a) = desk.article_by_id(id)? {
                sources.push(a);
            }
        }
        let mut learned = 0;
        for (i, src) in sources.iter().enumerate() {
            log(&format!("Reading source {} of {} for facts", i + 1, sources.len()));
            match facts::read(desk, &*self.models, src, model, cancel) {
                Ok(n) => learned += n,
                Err(e @ (Error::Http(..) | Error::InvalidData(_) | Error::Other(_) | Error::Io(_))) if !cancel.is_cancelled() => {
                    log(&format!("Could not read that source for facts: {e}"))
                }
                Err(e) => return Err(e),
            }
        }
        if learned > 0 {
            log(&format!("{learned} new sourced facts on file."));
        }
        self.catch_up(log, cancel, "Search by meaning is unavailable, so similar findings are skipped: ")?;
        // Sources from the public record of enforcement also teach the schemes they describe (harvest.md 7).
        match crate::harvest::run(desk, &*self.models, &sources, log, cancel) {
            Ok(kept) if kept > 0 => log(&format!("{kept} scheme{} harvested from the public record.", plural(kept))),
            Ok(_) => {}
            Err(e @ (Error::Http(..) | Error::InvalidData(_) | Error::Other(_) | Error::Io(_))) if !cancel.is_cancelled() => log(&format!("Schemes could not be read: {e}")),
            Err(e) => return Err(e),
        }
        log("Looking for connections");
        let fresh = desk.save_links(case_id, &connections::find(desk, case_id)?)?;
        log(&if fresh.is_empty() { "No new connections.".to_string() } else { format!("{} new possible connection{} to review.", fresh.len(), plural(fresh.len())) });
        // Watched hypotheses say when they grow stronger or weaker (stories.md 6).
        for c in desk.rewatch(case_id)? {
            log(&format!("A watched hypothesis grew {}: {} to {}.", c.change, crate::stories::told(c.before), crate::stories::told(c.after)));
        }
        // The questions an investigator asks of the case's parties (packs.md 5.3).
        let asked = desk.ask_lenses(case_id)?;
        if asked > 0 {
            log(&format!("{asked} research question{} to follow up.", plural(asked)));
        }
        // Ties the shape of the graph says are probably there (learn.md 3).
        let predicted = desk.predict_ties(case_id)?;
        if predicted > 0 {
            log(&format!("{predicted} predicted tie{} to look for.", plural(predicted)));
        }
        // The model brainstorms; only what the facts bear out is shown (learn.md 4).
        match desk.brainstorm_case(case_id, &*self.models, cancel) {
            Ok(steps) if steps > 0 => log(&format!("{steps} brainstormed idea{} to check.", plural(steps))),
            Ok(_) => {}
            Err(e @ (Error::Http(..) | Error::InvalidData(_) | Error::Other(_) | Error::Io(_))) if !cancel.is_cancelled() => {
                log(&format!("Ideas could not be brainstormed: {e}"))
            }
            Err(e) => return Err(e),
        }
        // Every hypothesis meets its sceptic; the doubts become research steps (stories.md 4).
        match desk.doubt(case_id, &*self.models, cancel) {
            Ok(doubts) if doubts > 0 => log(&format!("{doubts} doubt{} about the hypotheses to check.", plural(doubts))),
            Ok(_) => {}
            Err(e @ (Error::Http(..) | Error::InvalidData(_) | Error::Other(_) | Error::Io(_))) if !cancel.is_cancelled() => {
                log(&format!("The sceptic could not be asked: {e}"))
            }
            Err(e) => return Err(e),
        }
        match self.missing_pieces(case_id, log, cancel) {
            Ok(()) => {}
            Err(e @ (Error::Http(..) | Error::InvalidData(_) | Error::Other(_) | Error::Io(_))) if !cancel.is_cancelled() => {
                log(&format!("Follow-ups could not be worked out: {e}"))
            }
            Err(e) => return Err(e),
        }
        Ok(fresh.len())
    }

    /// Runs a case's open follow-ups, adds what they find, and looks for connections again.
    pub fn follow_up(&mut self, case_id: i64, model: &str, log: &dyn Fn(&str), cancel: &Cancel) -> Result<usize> {
        let desk = self.desk;
        let file = desk.cases()?.into_iter().find(|c| c.id == case_id).ok_or_else(|| Error::InvalidOperation("Sequence contains no matching element".into()))?;
        self.brief = format!("{} {}", file.draft.title, file.draft.summary);
        self.corpus = desk.shareable()?;
        for task in desk.follow_ups(case_id)?.into_iter().filter(|f| f.status == "open").take(8) {
            cancel.check()?;
            log(&format!("{} · {}", task.tool, task.argument));
            self.hits.clear();
            let attempt = (|| -> Result<String> {
                let mut output = self.use_tool(&task.tool, &Desk::follow_up_argument(&task.tool, &task.argument), log, cancel)?;
                if !self.hits.is_empty() {
                    if let Some((t, best)) = self.next_best(&[]) {
                        if t == "open" {
                            output.push('\n');
                            output.push_str(&self.use_tool("open", &best, log, cancel)?);
                        }
                    }
                }
                Ok(output)
            })();
            let output = match attempt {
                Ok(o) => o,
                Err(e) if !cancel.is_cancelled() => format!("{} unavailable: {e}", task.tool),
                Err(e) => return Err(e),
            };
            desk.finish_follow_up(task.id, &text::left16(&output, 900))?;
        }
        desk.add_case_sources(case_id, &self.seen())?;
        self.connect(case_id, model, log, cancel)
    }

    /// Reads stored wire reports for facts, newest first, so later cases can find them.
    pub fn read_wire(&mut self, limit: i64, model: &str, log: &dyn Fn(&str), cancel: &Cancel) -> Result<usize> {
        let desk = self.desk;
        self.models.ready(model, log, cancel)?;
        let unread = desk.unread_for_facts(limit)?;
        let mut learned = 0;
        for (i, a) in unread.iter().enumerate() {
            log(&format!("Reading report {} of {} for facts", i + 1, unread.len()));
            match facts::read(desk, &*self.models, a, model, cancel) {
                Ok(n) => learned += n,
                Err(Error::Http(..) | Error::InvalidData(_) | Error::Other(_) | Error::Io(_)) if !cancel.is_cancelled() => {}
                Err(e) => return Err(e),
            }
        }
        self.catch_up(log, cancel, "Search by meaning is unavailable: ")?;
        Ok(learned)
    }

    /// The research loop and the draft (sections 5.8–5.10). Returns the new case's ID.
    pub fn investigate(&mut self, topic: &str, model: &str, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<i64> {
        let desk = self.desk;
        self.corpus = desk.shareable()?;
        self.brief = topic.to_string();
        let mut seeds = match semantic::search(desk, topic, progress, cancel, false) {
            Ok(found) => {
                self.corpus = desk.shareable()?;
                found.into_iter().take(5).collect()
            }
            Err(Error::Http(..) | Error::Io(_) | Error::InvalidOperation(_)) if !cancel.is_cancelled() => wire::search(&self.corpus, topic, 5),
            Err(e) => return Err(e),
        };
        if seeds.is_empty() {
            seeds = wire::search(&self.corpus, topic, 5);
        }
        let run = desk.begin(topic, &file_name(model))?;
        let log = |line: &str| {
            let _ = desk.log(run, line);
            progress(line);
        };
        match self.research(run, topic, model, seeds, &log, progress, cancel) {
            Ok(id) => Ok(id),
            Err(e) => {
                let _ = desk.log(run, &e.to_string());
                let _ = desk.finish(run, if cancel.is_cancelled() { "Cancelled" } else { "Failed" });
                Err(e)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn research(&mut self, run: i64, topic: &str, model: &str, seeds: Vec<Article>, log: &dyn Fn(&str), progress: &dyn Fn(&str), cancel: &Cancel) -> Result<i64> {
        let desk = self.desk;
        let system = crate::shared::prompt("investigator-system.txt")?;
        self.models.ready(model, progress, cancel)?;
        let mut history = if seeds.is_empty() { crate::shared::prompt("investigator-notebook-empty.txt")? } else { self.evidence(&seeds, 720)? };
        let menu_text = format!("{}\n{}", menu(None), crate::shared::prompt("investigator-tool-draft.txt")?);
        if seeds.len() < 3 {
            log(&format!("web · {topic}"));
            match self.web_search(topic, cancel) {
                Ok(o) => {
                    let _ = desk.call("web", true, "", run);
                    history.push_str(&format!("\nweb {topic} returned:\n{o}"));
                }
                Err(e) if !cancel.is_cancelled() => {
                    let _ = desk.call("web", false, crate::scores::note(&e.to_string()), run);
                    history.push_str(&format!("\nweb search unavailable: {e}"));
                }
                Err(e) => return Err(e),
            }
        }
        let steps = desk.setting("research-steps")?.trim().parse::<i32>().map(|n| n.clamp(3, 40)).unwrap_or(DEFAULT_STEPS);
        let context = self.models.context() as i64;
        let budget = ((context - 1800) * 3 - text::len16(&menu_text) as i64).clamp(4000, 120_000) as usize;
        let mut done = vec![self.key("web", topic)];
        let (mut repeats_, mut nudges) = (0, 0);
        let plan_schema = llm::schema("investigator-plan-schema.json")?;

        for i in 0..steps {
            let left = (steps - i) as usize;
            log(&format!("Research step {} of {steps}", i + 1));
            let length = text::len16(&history);
            if length > budget {
                history = text::slice16(&history, length - budget, budget);
            }
            let (read, sites) = self.reading();
            let urls: HashSet<String> = read.iter().map(|a| text::upper(a.url.trim_end_matches('/'))).collect();
            let unread: Vec<&WebHit> = self.offered.iter().filter(|h| !urls.contains(&text::upper(h.url.trim_end_matches('/')))).take(6).collect();
            let site_list = if sites.is_empty() { String::new() } else { format!(" ({})", sites.iter().take(8).cloned().collect::<Vec<_>>().join(", ")) };
            let unread_block = if unread.is_empty() {
                String::new()
            } else {
                format!("\nResults not opened yet:\n{}", unread.iter().map(|h| format!("- {} — {}", h.title, h.url)).collect::<Vec<_>>().join("\n"))
            };
            let status = fill(
                "investigator-status.txt",
                &[
                    ("read_count", &read.len().to_string()),
                    ("read_plural", plural(read.len())),
                    ("site_count", &sites.len().to_string()),
                    ("site_plural", plural(sites.len())),
                    ("site_list", &site_list),
                    ("unread_block", &unread_block),
                ],
            )?;
            let prompt = fill(
                "investigator-plan.txt",
                &[
                    ("topic", topic),
                    ("left", &left.to_string()),
                    ("left_plural", plural(left)),
                    ("menu", &menu_text),
                    ("done", &done.join("; ")),
                    ("status", &status),
                    ("history", &history),
                ],
            )?;
            let action = reply_json(&self.models.chat(&system, &prompt, cancel, Some(&plan_schema), 400)?)?;
            if action.get("tool").is_none_or(|t| t.is_null()) {
                return Err(Error::Other("Object reference not set to an instance of an object.".into()));
            }
            let tool_ = s(&action["tool"]);
            let arg = s(&action["argument"]).trim().to_string();
            let why = s(&action["why"]).trim().to_string();
            let act = |me: &mut Investigator, tool_: &str, arg: &str, why: &str, history: &mut String, done: &mut Vec<String>| -> Result<()> {
                done.push(me.key(tool_, arg));
                log(&format!("{tool_} · {arg}"));
                if !why.is_empty() {
                    log(&format!("Why: {why}"));
                }
                let output = match me.use_tool(tool_, arg, progress, cancel) {
                    Ok(o) => {
                        let _ = desk.call(tool_, true, "", run);
                        o
                    }
                    Err(e) if !cancel.is_cancelled() => {
                        let _ = desk.call(tool_, false, crate::scores::note(&e.to_string()), run);
                        format!("{tool_} unavailable: {e}")
                    }
                    Err(e) => return Err(e),
                };
                history.push_str(&format!("\n{tool_} {arg} returned:\n{output}"));
                desk.log(run, &text::left16(&output, 1600))?;
                Ok(())
            };
            if tool_ == "draft" {
                if sites.len() < 3 && left > 1 && nudges < 3 {
                    if let Some((t, a)) = self.next_best(&done) {
                        nudges += 1;
                        log(&format!("Only {} site{} read. Reading more before the draft.", sites.len(), plural(sites.len())));
                        act(self, &t, &a, "Confirm the story in another independent source.", &mut history, &mut done)?;
                        continue;
                    }
                }
                break;
            }
            if repeats(&self.key(&tool_, &arg), &done) {
                if let Some((t, a)) = self.next_best(&done) {
                    log(&format!("Repeat of {tool_} · {arg}. Doing something new instead."));
                    act(self, &t, &a, "Follow an unread lead instead of repeating a step.", &mut history, &mut done)?;
                    continue;
                }
                history.push('\n');
                history.push_str(&fill("investigator-repeat-note.txt", &[("tool", &tool_), ("argument", &arg)])?);
                log(&format!("Skipped a repeat: {tool_} · {arg}"));
                repeats_ += 1;
                if repeats_ >= 3 {
                    log("Research is repeating itself. Moving on to the draft.");
                    break;
                }
                continue;
            }
            act(self, &tool_, &arg, &why, &mut history, &mut done)?;
        }

        if self.seen.is_empty() {
            return Err(Error::InvalidOperation("The research found nothing citable. Add sources, or try a more specific brief.".into()));
        }
        // Newest reading first, one source from each site first, until the prompt is full.
        let packet_budget = ((context - 3400) * 3).clamp(4000, 120_000) as usize;
        let mut selected: Vec<Article> = Vec::new();
        let mut packet = String::new();
        let newest: Vec<i64> = self.order.iter().rev().copied().collect();
        let article_of = |id: i64| -> Result<Article> {
            match self.corpus.iter().find(|x| x.id == id) {
                Some(a) => Ok(a.clone()),
                None => desk.shareable()?.into_iter().find(|x| x.id == id).ok_or_else(|| Error::InvalidOperation("Sequence contains no matching element".into())),
            }
        };
        let mut firsts: Vec<i64> = Vec::new();
        let mut domains: Vec<String> = Vec::new();
        for &id in &newest {
            let d = article_of(id)?.domain();
            if !domains.contains(&d) {
                domains.push(d);
                firsts.push(id);
            }
        }
        for sid in firsts.iter().copied().chain(newest.iter().copied().filter(|x| !firsts.contains(x))) {
            let a = article_of(sid)?;
            let notes = self.seen.iter().find(|s_| s_.0 == sid).map(|s_| s_.1.clone()).unwrap_or_default();
            let t = text::left16(&notes, 3000);
            let line = Json::object().with("Source", a.id).with("Title", &a.title).with("Domain", a.domain()).with("Text", &t).to_compact();
            if text::len16(&packet) + text::len16(&line) > packet_budget && !selected.is_empty() {
                break;
            }
            packet.push_str(&line);
            packet.push_str("\r\n");
            selected.push(Article { body: t, ..a });
        }
        let mut prompt = fill("investigator-draft.txt", &[("topic", topic), ("packet", &packet)])?;
        let draft_schema = llm::schema("investigator-draft-schema.json")?;
        let mut attempt = 0;
        loop {
            log(if attempt == 0 { "Drafting cited findings" } else { "Correcting source quotations" });
            let reply = self.models.chat(&system, &prompt, cancel, Some(&draft_schema), 2600)?;
            match self.save(&reply, &selected, model, log, cancel) {
                Ok(case_id) => {
                    desk.run_case(run, case_id)?;
                    desk.finish(run, "Completed")?;
                    self.leave_pages(case_id);
                    return Ok(case_id);
                }
                Err(Error::InvalidData(message)) if attempt < 2 => {
                    prompt.push('\n');
                    prompt.push_str(&fill("investigator-draft-retry.txt", &[("error", &message)])?);
                }
                Err(e) => return Err(e),
            }
            attempt += 1;
        }
    }

    /// The pages a saved case relied on that are worth watching (`scores.md` 6), kept as setting
    /// `case-pages` for the Sources tab. Nothing is kept when there are none; errors are ignored.
    fn leave_pages(&self, case_id: i64) {
        let desk = self.desk;
        let attempt = (|| -> Result<()> {
            let read: Vec<Article> = desk.case_sources(case_id)?.into_iter().filter_map(|id| desk.article_by_id(id).ok().flatten()).collect();
            let followed = crate::sources::Followed::new(desk.feeds()?);
            let rows = crate::scores::case_pages(case_id, &read, &|url: &str| followed.is_yours(url));
            if !rows.is_empty() {
                let saved = serde_json::json!({ "case": case_id, "rows": crate::scores::saved_rows(&rows) });
                desk.set("case-pages", &saved.to_string())?;
            }
            Ok(())
        })();
        let _ = attempt;
    }

    /// Validates and saves one draft reply, then pins, keeps cited pages and connects.
    fn save(&mut self, reply: &str, selected: &[Article], model: &str, log: &dyn Fn(&str), cancel: &Cancel) -> Result<i64> {
        let desk = self.desk;
        let draft: Draft = if reply.trim() == "null" {
            return Err(Error::InvalidData("Missing draft.".into()));
        } else {
            serde_json::from_str(reply).map_err(research::json_error)?
        };
        cancel.check()?;
        let grounded = ground(&draft, selected);
        if grounded.claims.len() < draft.claims.len() {
            log(&format!("Dropped {} claim(s) whose quotation is not in the sources.", draft.claims.len() - grounded.claims.len()));
        }
        if grounded.claims.is_empty() {
            return Err(Error::InvalidData("No claim quoted its source exactly.".into()));
        }
        let subjects_ = subjects(&grounded, selected);
        let case_id = desk.save_draft(&Draft { subjects: Some(subjects_.clone()), ..grounded.clone() }, &file_name(model), selected)?;
        self.pin(case_id, &draft, &subjects_, log, cancel)?;
        desk.add_case_sources(case_id, &self.seen())?;
        if desk.setting("keep-cited")? != "off" {
            let cited: Vec<i64> = grounded.claims.iter().map(|c| c.source).collect();
            let kept = snapshots::keep_cited(desk, &cited, &|url: &str, c: &Cancel| research::raw(url, c), &|_| {}, cancel)?;
            if kept > 0 {
                log(&format!("Kept a dated copy of {kept} cited page(s)."));
            }
        }
        match self.connect(case_id, model, log, cancel) {
            Ok(_) => {}
            Err(e) if !cancel.is_cancelled() => log(&format!("Connections could not be worked out: {e}")),
            Err(e) => return Err(e),
        }
        Ok(case_id)
    }

    /// Puts the subjects on the board, finds a picture for each, and lists people for legal review.
    fn pin(&mut self, case_id: i64, draft: &Draft, subjects_: &[Subject], log: &dyn Fn(&str), cancel: &Cancel) -> Result<()> {
        let desk = self.desk;
        let people: Vec<Person> = subjects_.iter().filter(|s_| s_.kind == "person").map(|s_| Person::new(&s_.name, &s_.role, "pending")).collect();
        if !people.is_empty() {
            if let Some(file) = desk.cases()?.into_iter().find(|c| c.id == case_id) {
                let mut meta = file.meta.clone();
                meta.people = people;
                desk.save_meta(case_id, &meta)?;
            }
        }
        let context = format!("{} {} {}", draft.title, draft.summary, draft.claims.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" "));
        for s_ in subjects_ {
            desk.add_figure(case_id, &s_.name, &s_.kind, &s_.role)?;
            let attempt = (|| -> Result<()> {
                log(&format!("Finding a picture of {}", s_.name));
                let mut problems = Vec::new();
                let wanted = text::term_set(&s_.name);
                let found = match self.pictures.iter().find(|p| text::term_set(&p.0) == wanted) {
                    Some(p) => p.1.clone(),
                    None => research::pictures(&s_.name, &s_.kind, &format!("{context} {}", s_.role), cancel, Some(&mut problems))?,
                };
                let mut pinned = false;
                for choice in research::ranked(&found, &s_.kind, &s_.name, &format!("{context} {}", s_.role)).into_iter().take(3) {
                    match research::download(&choice, desk.root(), cancel) {
                        Ok(path) => {
                            desk.set_picture(case_id, &s_.name, &path, Some(&choice), false)?;
                            pinned = true;
                            break;
                        }
                        Err(Error::Http(..) | Error::InvalidData(_)) if !cancel.is_cancelled() => {}
                        Err(e) => return Err(e),
                    }
                }
                if !pinned {
                    log(&if let Some(first) = problems.first() {
                        format!("No picture for {} yet: {first} Search again from the board later.", s_.name)
                    } else {
                        format!("No safe match for {}. Choose one on the board.", s_.name)
                    });
                }
                Ok(())
            })();
            match attempt {
                Ok(()) => {}
                Err(e) if !cancel.is_cancelled() => log(&format!("No picture for {}: {e}", s_.name)),
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_parses() {
        let keys = tools();
        assert_eq!(keys.len(), 38);
        assert_eq!(keys[0], "web");
        assert_eq!(keys[37], "images");
        assert_eq!(format!("{}", menu(None)), crate::shared::prompt("investigator-tools.txt").unwrap());
        assert!(menu(Some(&searchable())).ends_with("Imagery:\n"));
    }

    #[test]
    fn repeat_vectors() {
        let done = vec!["web flint lead water".to_string()];
        assert!(repeats("web flint lead water", &done));
        assert!(repeats("web crisis flint lead water", &done));
        assert!(!repeats("web emails governor", &done));
        assert!(!repeats("news flint lead water", &done));
        assert!(!repeats("open https://b.example/x", &["open https://a.example/x".to_string()]));
    }

    /// The whole loop with a scripted model and no network: three stored reports seed the
    /// notebook, the model drafts at once, one claim is snapped to its sentence, the case is
    /// saved and connected.
    #[test]
    fn scripted_investigation() {
        let root = std::env::temp_dir().join(format!("rsn-investigate-{}", crate::guid_n()));
        let desk = Desk::open(&root).unwrap();
        desk.set("keep-cited", "off").unwrap();
        let a = desk.keep("Rivergate bridge reopens", "https://gazette.example/bridge", "The Rivergate bridge reopened on Tuesday after inspectors completed a review.", "2026-01-02").unwrap();
        desk.keep("Rivergate inspection report", "https://journal.example/report", "City engineers released the Rivergate bridge inspection report.", "2026-01-03").unwrap();
        desk.keep("Rivergate bridge traffic", "https://times.example/traffic", "Traffic returned to the Rivergate bridge after the inspection.", "2026-01-04").unwrap();
        let draft = format!(
            r#"{{"Title":"Bridge reopens","Summary":"The bridge reopened.","Claims":[{{"Text":"It reopened.","Source":{},"Quote":"the Rivergate bridge reopened on Tuesday"}},{{"Text":"Invented.","Source":{},"Quote":"The mayor resigned"}}],"OpenQuestion":"Why?","Subjects":[]}}"#,
            a.id, a.id
        );
        let mut model = llm::Scripted::new(&[r#"{"why":"Enough.","tool":"draft","argument":""}"#, &draft]);
        let lines = std::sync::Mutex::new(Vec::new());
        let id = Investigator::new(&desk, &mut model)
            .investigate("Rivergate bridge inspection", "/models/x.gguf", &|l| lines.lock().unwrap().push(l.to_string()), &Cancel::none())
            .unwrap();
        let case = desk.cases().unwrap().into_iter().find(|c| c.id == id).unwrap();
        assert_eq!(case.draft.claims.len(), 1);
        assert_eq!(case.draft.claims[0].quote, "the Rivergate bridge reopened on Tuesday");
        let asked = model.asked.lock().unwrap();
        assert!(asked[0].1.starts_with("Investigation: Rivergate bridge inspection\nYou have 12 research steps left."));
        assert!(asked[0].1.contains("Read so far: 3 sources from 3 sites"));
        assert!(asked[1].1.contains("\r\n"));
        let lines = lines.lock().unwrap();
        assert!(lines.iter().any(|l| l == "Dropped 1 claim(s) whose quotation is not in the sources."));
        assert!(lines.iter().any(|l| l == "Looking for connections"));
        assert_eq!(desk.runs().unwrap()[0].state, "Completed");
        drop(desk);
        let _ = std::fs::remove_dir_all(&root);
    }
}
