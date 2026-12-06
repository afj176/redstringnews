//! Finding, checking and following sources (Sources.cs, `shared/spec/sources.md`): what a paste
//! is, which feeds a site has, whether a feed is alive and original, and which outlets, records
//! and searches fit a beat.
//!
//! The network parts are blocking and run their checks on threads of their own (at most six
//! fetches at a time). They never touch the desk: the caller takes a [`DeskView`] (what is
//! followed and the recent titles) on its own thread first, so every desk call stays there.

use crate::atlas::{self, Area, Pick, Topic};
use crate::desk::{Desk, Feed};
use crate::research::{self, Page, Request};
use crate::text::{self, re};
use crate::{Cancel, Error, Result};
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use url::Url;

pub type Meta = HashMap<String, String>;

/// A progress callback that may be called from any check's thread.
pub type Say<'a> = &'a (dyn Fn(&str) + Sync);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- Records ------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteKind {
    Opml,
    Many,
    Url,
    Name,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paste {
    pub kind: PasteKind,
    pub values: Vec<String>,
}

/// A link found on a page: its address and title.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub url: String,
    pub title: String,
}

impl Found {
    fn new(url: &str, title: &str) -> Found {
        Found { url: url.into(), title: title.into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageFacts {
    pub title: String,
    pub site: String,
    pub published: String,
    pub body: String,
    pub words: usize,
    pub is_article: bool,
    pub language: String,
    pub watch: Vec<Found>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FeedFacts {
    pub title: String,
    pub site: String,
    pub language: String,
    pub items: Vec<crate::desk::Article>,
    pub newest: Option<chrono::DateTime<chrono::Utc>>,
    pub oldest: Option<chrono::DateTime<chrono::Utc>>,
    pub dated: usize,
    pub per_day: f64,
    pub stale: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Copying {
    pub share: f64,
    pub considered: usize,
    pub of: String,
}

/// A source to propose that is not an outlet: a records feed or a search (sources.md 3.5).
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub url: String,
    pub kind: String,
    pub name: String,
    pub why: String,
    pub scope: String,
    pub needs: bool,
}

impl Plan {
    fn new(url: String, kind: &str, name: String, why: &str, scope: &str) -> Plan {
        Plan { url, kind: kind.into(), name, why: why.into(), scope: scope.into(), needs: false }
    }
}

/// One proposed row of the add box or the first-run proposal (sources.md 4.1).
#[derive(Clone, Debug)]
pub struct Candidate {
    pub url: String,
    pub kind: String,
    pub name: String,
    pub detail: String,
    pub metric: String,
    /// `good`, `warn`, `bad` or `plain`.
    pub tone: String,
    /// `checking`, `proposed`, `yours`, `left` or `needs`.
    pub state: String,
    pub checked: bool,
    pub why: String,
    pub meta: Meta,
    pub page: Option<Page>,
    pub titles: Vec<String>,
    pub copy: Option<Copying>,
    pub per_day: f64,
    pub place: Option<Area>,
    pub order: usize,
}

impl Default for Candidate {
    fn default() -> Self {
        Candidate {
            url: String::new(),
            kind: "feed".into(),
            name: String::new(),
            detail: String::new(),
            metric: String::new(),
            tone: "plain".into(),
            state: "checking".into(),
            checked: false,
            why: String::new(),
            meta: Meta::new(),
            page: None,
            titles: Vec::new(),
            copy: None,
            per_day: 0.0,
            place: None,
            order: 0,
        }
    }
}

impl Candidate {
    fn at(url: &str) -> Candidate {
        Candidate { url: url.into(), ..Default::default() }
    }

    /// Takes what a check found, keeping this row's place in the list.
    pub fn take(&mut self, c: Candidate) {
        let order = self.order;
        *self = c;
        self.order = order;
    }
}

fn meta_of(pairs: &[(&str, &str)]) -> Meta {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

// ---- 2.1 What was pasted ------------------------------------------------------------------

/// A token as an address: itself when it starts with http(s), `https://` + it when it looks
/// like a host name, else none.
pub fn address(token: &str) -> Option<String> {
    if re!(r"(?i)^https?://\S+$").is_match(token) {
        Some(token.to_string())
    } else if re!(r"^(?:[\p{L}\p{N}-]+\.)+\p{L}{2,}(?::\d+)?(?:[/?#]\S*)?$").is_match(token) {
        Some(format!("https://{token}"))
    } else {
        None
    }
}

pub fn classify(text: &str) -> Result<Paste> {
    let t = text.trim();
    if t.is_empty() {
        return Err(Error::Argument("Paste a site, a feed, an article, a document or a name.".into()));
    }
    if t.starts_with('<') && text::contains_ignore_case(t, "<opml") {
        return Ok(Paste { kind: PasteKind::Opml, values: vec![t.to_string()] });
    }
    let tokens: Vec<&str> = re!(r"[\s,]+").split(t).filter(|s| !s.is_empty()).collect();
    if tokens.len() >= 2 && tokens.iter().all(|s| address(s).is_some()) {
        let all = text::distinct(tokens.iter().filter_map(|s| address(s)));
        return Ok(Paste { kind: PasteKind::Many, values: all.into_iter().take(500).collect() });
    }
    if tokens.len() == 1 {
        if let Some(one) = address(tokens[0]) {
            return Ok(Paste { kind: PasteKind::Url, values: vec![one] });
        }
    }
    let name = re!(r"\s+").replace_all(t, " ").into_owned();
    Ok(Paste { kind: PasteKind::Name, values: vec![text::left16(&name, 120)] })
}

// ---- 2.2 Feeds a page links to ------------------------------------------------------------

fn attributes(tag: &str) -> HashMap<String, String> {
    let mut a = HashMap::new();
    for m in re!(r#"(?i)\b([\w:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#).captures_iter(tag) {
        let value = m.get(2).or(m.get(3)).or(m.get(4)).map(|x| x.as_str()).unwrap_or("");
        a.entry(text::lower(&m[1])).or_insert_with(|| text::html_decode(value));
    }
    a
}

const FEED_TYPES: [&str; 5] = ["application/rss+xml", "application/atom+xml", "application/rdf+xml", "application/xml", "text/xml"];

/// The host without a leading `www.`.
fn host_of(u: &Url) -> String {
    let h = u.host_str().unwrap_or("");
    if h.len() >= 4 && h[..4].eq_ignore_ascii_case("www.") { h[4..].to_string() } else { h.to_string() }
}

fn host(url: &str) -> String {
    Url::parse(url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default()
}

/// `AbsolutePath + Query`.
fn path_and_query(u: &Url) -> String {
    match u.query() {
        Some(q) => format!("{}?{q}", u.path()),
        None => u.path().to_string(),
    }
}

/// `GetLeftPart(UriPartial.Authority)`: scheme and authority.
fn authority(u: &Url) -> String {
    u[..url::Position::BeforePath].to_string()
}

fn web(u: &Url) -> bool {
    u.scheme() == "http" || u.scheme() == "https"
}

pub fn feed_links(html: &str, page_url: &str) -> Result<Vec<Found>> {
    let page = research::uri(page_url)?;
    let mut found: Vec<Found> = Vec::new();
    let add = |found: &mut Vec<Found>, href: &str, title: &str| {
        let href = href.trim();
        if href.is_empty() {
            return;
        }
        let Ok(u) = page.join(href) else { return };
        if !web(&u) || re!(r"(?i)comments|/wp-json/|oembed").is_match(u.as_str()) {
            return;
        }
        if found.iter().any(|f| f.url == u.as_str()) {
            return;
        }
        found.push(Found::new(u.as_str(), title));
    };
    for m in re!(r"(?i)<link\b[^>]*>").find_iter(html) {
        let a = attributes(m.as_str());
        let rel = text::lower(a.get("rel").map(String::as_str).unwrap_or(""));
        let kind = text::lower(a.get("type").map(String::as_str).unwrap_or("").trim());
        let href = a.get("href").cloned().unwrap_or_default();
        if rel.split_whitespace().any(|r| r == "alternate") && FEED_TYPES.contains(&kind.as_str()) && !href.trim().is_empty() {
            add(&mut found, &href, a.get("title").map(|s| s.trim()).unwrap_or(""));
        }
    }
    let home = host_of(&page);
    for m in re!(r"(?i)<a\b[^>]*>").find_iter(html) {
        let a = attributes(m.as_str());
        let Some(href) = a.get("href") else { continue };
        let Ok(u) = page.join(href.trim()) else { continue };
        if !web(&u) {
            continue;
        }
        let h = host_of(&u);
        let same = h.eq_ignore_ascii_case(&home) || h.eq_ignore_ascii_case(&format!("feeds.{home}")) || h.eq_ignore_ascii_case(&format!("rss.{home}"));
        if same && re!(r"(^|/)(feed|rss|atom)(/|\.xml|\.rss|$)|\.rss$|/(rss|feed|atom)\.xml$|[?&]feed=(rss2?|atom)").is_match(&text::lower(&path_and_query(&u))) {
            add(&mut found, href, "");
        }
    }
    found.truncate(12);
    Ok(found)
}

// ---- 2.3 Where feeds usually are ------------------------------------------------------------

pub fn guesses(url: &str) -> Result<Vec<String>> {
    let u = research::uri(url)?;
    let root = authority(&u);
    Ok(["/feed", "/rss", "/feed.xml", "/rss.xml", "/atom.xml", "/index.xml", "/feeds/posts/default", "/?feed=rss2"].iter().map(|p| format!("{root}{p}")).collect())
}

// ---- 2.4 / 2.5 What a page is ---------------------------------------------------------------

/// The first non-blank `content` of a `<meta>` named one of `names` (`research.md` 2.8 step 5).
pub fn meta(html: &str, names: &[&str]) -> String {
    for name in names {
        let pattern = format!(r#"(?i)<meta[^>]+(?:property|name|itemprop)=["']{}["'][^>]*>"#, regex::escape(name));
        let Ok(r) = Regex::new(&pattern) else { continue };
        let tag = r.find(html).map(|m| m.as_str()).unwrap_or("");
        if let Some(c) = re!(r#"(?i)content=["']([^"']*)["']"#).captures(tag) {
            if !c[1].trim().is_empty() {
                return text::html_decode(c[1].trim());
            }
        }
    }
    String::new()
}

pub const DEFAULT_WATCH: &str = "agendas?|minutes|meetings?|press|news ?releases?|notices?|bids?|procurement|tenders?|solicitations?|public notices?|council|board";

/// The words that make a link worth watching: the defaults plus each topic's.
pub fn watch_words(topics: &[Topic]) -> Regex {
    let mut parts = vec![DEFAULT_WATCH.to_string()];
    parts.extend(topics.iter().map(|t| t.watch.clone()));
    Regex::new(&format!(r"\b({})\b", parts.join("|"))).unwrap_or_else(|_| Regex::new(&format!(r"\b({DEFAULT_WATCH})\b")).unwrap())
}

pub fn facts(html: &str, url: &str) -> Result<PageFacts> {
    let u = research::uri(url)?;
    let mut title = meta(html, &["og:title", "twitter:title"]);
    if title.is_empty() {
        title = text::plain(re!(r"(?is)<title[^>]*>(.*?)</title>").captures(html).and_then(|c| c.get(1)).map(|m| m.as_str()).unwrap_or(""));
    }
    let mut site = meta(html, &["og:site_name", "application-name"]);
    if site.is_empty() {
        site = host_of(&u);
    }
    let published = research::parse_date_offset(&meta(html, &["article:published_time", "datePublished", "date", "dc.date", "pubdate"])).map(crate::iso).unwrap_or_default();
    let body = text::readable(html);
    let words = re!(r"\S+").find_iter(&body).count();
    let article = meta(html, &["og:type"]).eq_ignore_ascii_case("article")
        || !published.is_empty()
        || re!(r#""@type"\s*:\s*"(NewsArticle|Article|ReportageNewsArticle|AnalysisNewsArticle|BlogPosting)""#).is_match(html)
        || (text::len16(&body) >= 1500 && text::contains_ignore_case(html, "<article"));
    let lang = re!(r#"(?i)<html\b[^>]*\blang\s*=\s*["']?([A-Za-z]{2,3})"#).captures(html).map(|c| text::lower(&c[1])).unwrap_or_default();
    Ok(PageFacts { title, site, published, body, words, is_article: article, language: lang, watch: watch_links(html, url, &watch_words(&[]))? })
}

pub fn watch_links(html: &str, url: &str, words: &Regex) -> Result<Vec<Found>> {
    let mut page = research::uri(url)?;
    let home = host_of(&page);
    page.set_fragment(None);
    let mut found: Vec<Found> = Vec::new();
    for m in re!(r#"(?is)<a\b[^>]*?href\s*=\s*["']([^"']+)["'][^>]*>(.*?)</a>"#).captures_iter(html) {
        let Ok(mut u) = page.join(text::html_decode(&m[1]).trim()) else { continue };
        if !web(&u) {
            continue;
        }
        u.set_fragment(None);
        if !host_of(&u).eq_ignore_ascii_case(&home) || u.as_str() == page.as_str() {
            continue;
        }
        let t = text::plain(&m[2]);
        if !words.is_match(&text::lower(&format!("{t} {}", u.path()))) {
            continue;
        }
        // A story, not a page that changes: a dated path or a long slug.
        let last = u.path().trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
        if re!(r"/(19|20)\d{2}/\d{1,2}/").is_match(u.path()) || last.matches('-').count() >= 4 {
            continue;
        }
        if found.iter().any(|f| f.url == u.as_str()) {
            continue;
        }
        let shown = if t.is_empty() { u.path().to_string() } else { short(&t, 60) };
        found.push(Found::new(u.as_str(), &shown));
        if found.len() == 6 {
            break;
        }
    }
    Ok(found)
}

/// `s` when at most `n` long, else its first `n` characters, trimmed, plus `…`.
pub fn short(s: &str, n: usize) -> String {
    if text::len16(s) <= n { s.to_string() } else { format!("{}…", text::left16(s, n).trim_end()) }
}

// ---- 2.6 What a feed is ---------------------------------------------------------------------

fn xml(xml: &str) -> Result<roxmltree::Document<'_>> {
    if text::len16(xml) > 3_000_000 {
        return Err(Error::Other("The XML document exceeds the maximum number of characters.".into()));
    }
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    roxmltree::Document::parse_with_options(xml, options).map_err(|e| Error::Other(e.to_string()))
}

fn value(n: roxmltree::Node) -> String {
    n.descendants().filter(|d| d.is_text()).map(|d| d.text().unwrap_or("")).collect()
}

fn child<'a, 'i>(e: Option<roxmltree::Node<'a, 'i>>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    e?.children().find(|x| x.is_element() && x.tag_name().name() == name)
}

pub fn describe(source: &str, feed_url: &str, now: chrono::DateTime<chrono::Utc>) -> Result<FeedFacts> {
    let items = crate::wire::parse(source, feed_url)?;
    let doc = xml(source)?;
    let root = doc.root_element();
    let channel = child(Some(root), "channel");
    let head = channel.unwrap_or(root);
    let title = text::plain(&child(Some(head), "title").map(value).unwrap_or_default());
    let mut site = match channel {
        Some(c) => child(Some(c), "link").map(|l| value(l).trim().to_string()).unwrap_or_default(),
        None => root
            .children()
            .find(|e| e.is_element() && e.tag_name().name() == "link" && e.attribute("rel").is_none_or(|r| r == "alternate"))
            .and_then(|e| e.attribute("href"))
            .unwrap_or("")
            .to_string(),
    };
    if !site.is_empty() {
        site = research::uri(feed_url).ok().and_then(|b| b.join(&site).ok()).map(|u| u.to_string()).unwrap_or_default();
    }
    let mut language = child(channel, "language").map(|l| value(l).trim().to_string()).unwrap_or_default();
    if language.is_empty() {
        language = root.attribute(("http://www.w3.org/XML/1998/namespace", "lang")).unwrap_or("").to_string();
    }
    let language = if text::len16(&language) >= 2 { text::lower(&text::left16(&language, 2)) } else { String::new() };
    let mut dates = Vec::new();
    for item in root.descendants().filter(|x| x.is_element() && matches!(x.tag_name().name(), "item" | "entry")).take(60) {
        let raw = ["pubDate", "published", "updated", "date"]
            .iter()
            .filter_map(|k| item.children().find(|e| e.is_element() && e.tag_name().name() == *k).map(value))
            .find(|x| !x.trim().is_empty());
        if let Some(d) = raw.and_then(|r| research::parse_date_offset(&r)) {
            dates.push(d);
        }
    }
    let newest = dates.iter().max().copied();
    let oldest = dates.iter().min().copied();
    let per_day = match (newest, oldest) {
        (Some(n), Some(o)) if dates.len() >= 2 => dates.len() as f64 / f64::max(1.0, (n - o).num_milliseconds() as f64 / 86_400_000.0),
        _ => 0.0,
    };
    let stale = newest.is_some_and(|n| n < now - chrono::Duration::days(30));
    Ok(FeedFacts { title, site, language, items, newest, oldest, dated: dates.len(), per_day, stale })
}

/// `{x}` for a whole double, as .NET writes it.
fn whole(x: f64) -> String {
    format!("{}", x.round_ties_even())
}

pub fn cadence(per_day: f64) -> String {
    if per_day >= 1.0 {
        format!("~{} a day", whole(per_day))
    } else if per_day >= 1.0 / 7.0 {
        format!("~{} a week", whole(per_day * 7.0))
    } else if per_day > 0.0 {
        "now and then".into()
    } else {
        String::new()
    }
}

// ---- 2.7 Copies -----------------------------------------------------------------------------

pub fn copies(titles: &[String], others: &[(String, String)]) -> Copying {
    let them: Vec<(HashSet<String>, &str)> =
        others.iter().map(|(t, l)| (text::term_set(t), l.as_str())).filter(|o| o.0.len() >= 3).collect();
    let mut considered = 0;
    let mut n = 0;
    let mut votes: Vec<(String, usize)> = Vec::new();
    for t in titles {
        let mine = text::terms(t);
        if mine.len() < 3 {
            continue;
        }
        considered += 1;
        for (terms, label) in &them {
            let shared = mine.iter().filter(|x| terms.contains(*x)).count();
            let union = mine.len() + terms.len() - shared;
            if shared as f64 / union as f64 >= 0.6 {
                n += 1;
                match votes.iter_mut().find(|v| v.0 == *label) {
                    Some(v) => v.1 += 1,
                    None => votes.push((label.to_string(), 1)),
                }
                break;
            }
        }
    }
    let mut top = String::new();
    let mut best = 0;
    for (label, count) in votes {
        if count > best {
            top = label;
            best = count;
        }
    }
    Copying { share: if considered == 0 { 0.0 } else { n as f64 / considered as f64 }, considered, of: top }
}

// ---- 2.8 Watching a page --------------------------------------------------------------------

pub fn changed(old: &str, now: &str) -> Vec<String> {
    let before: HashSet<&str> = old.split('\n').map(str::trim).collect();
    text::distinct(now.split('\n').map(str::trim).filter(|l| !l.is_empty() && !before.contains(l)).map(String::from))
}

// ---- 2.9 OPML -------------------------------------------------------------------------------

pub fn opml(source: &str) -> Result<Vec<Found>> {
    let none = || Error::InvalidData("That file lists no feeds.".into());
    let doc = xml(source).map_err(|_| none())?;
    let mut found: Vec<Found> = Vec::new();
    for o in doc.descendants().filter(|e| e.is_element() && e.tag_name().name() == "outline") {
        let Some(u) = o.attribute("xmlUrl").and_then(|u| Url::parse(u.trim()).ok()) else { continue };
        if !web(&u) || found.iter().any(|f| f.url == u.as_str()) {
            continue;
        }
        let title = o.attribute("title").or(o.attribute("text")).unwrap_or("").trim().to_string();
        found.push(Found::new(u.as_str(), &title));
        if found.len() == 500 {
            break;
        }
    }
    if found.is_empty() {
        return Err(none());
    }
    Ok(found)
}

// ---- 2.10 Mix -------------------------------------------------------------------------------

pub const PARTS: [&str; 6] = ["local", "regional", "national", "wire", "records", "watch"];

/// The part of the mix a followed source counts in.
pub fn part(f: &Feed) -> &'static str {
    match f.meta.get("scope").map(String::as_str).unwrap_or("") {
        "search" => "records",
        "doc" => "watch",
        s => PARTS.iter().find(|p| **p == s).copied().unwrap_or("national"),
    }
}

pub fn mix(feeds: &[Feed]) -> Vec<(&'static str, usize)> {
    PARTS.iter().map(|p| (*p, feeds.iter().filter(|f| f.enabled && part(f) == *p).count())).collect()
}

fn part_of(scope: &str, kind: &str) -> &'static str {
    match scope {
        "" => match kind {
            "records" | "search" => "records",
            "watch" | "doc" => "watch",
            _ => "national",
        },
        "search" => "records",
        "doc" => "watch",
        s => PARTS.iter().find(|p| **p == s).copied().unwrap_or("national"),
    }
}

/// The mix of the checked rows.
pub fn mix_rows(rows: &[Candidate]) -> Vec<(&'static str, usize)> {
    PARTS
        .iter()
        .map(|p| (*p, rows.iter().filter(|r| r.checked && part_of(r.meta.get("scope").map(String::as_str).unwrap_or(""), &r.kind) == *p).count()))
        .collect()
}

pub fn legend(part: &str, n: usize) -> String {
    match part {
        "national" => format!("{n} national and world"),
        "records" => format!("{n} records and searches"),
        "watch" => format!("{n} watches and documents"),
        _ => format!("{n} {part}"),
    }
}

/// The first of local, records, regional, watch with nothing in it, else "".
pub fn thin(mix: &[(&str, usize)]) -> String {
    for p in ["local", "records", "regional", "watch"] {
        if mix.iter().find(|m| m.0 == p).map(|m| m.1).unwrap_or(0) == 0 {
            return p.into();
        }
    }
    String::new()
}

// ---- 3.5 / 3.6 Plans ------------------------------------------------------------------------

fn e(s: &str) -> String {
    research::e(s)
}

pub fn gdelt(q: &str) -> String {
    format!("https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=rss&maxrecords=50&sort=datedesc&timespan=1w&query={}", e(q))
}

fn words(slug: &str) -> String {
    slug.split('-')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                None => String::new(),
                Some(f) => format!("{}{}", text::upper_char(f), c.as_str()),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn plans(places: &[Area], topics: &[Topic]) -> Vec<Plan> {
    let mut plans = Vec::new();
    let terms: Vec<String> = text::distinct(topics.iter().flat_map(|t| t.terms.iter().cloned())).into_iter().take(6).collect();
    for p in places {
        let q = format!("\"{}\"{}", p.name, if terms.is_empty() { String::new() } else { format!(" ({})", terms.join(" OR ")) });
        plans.push(Plan::new(gdelt(&q), "search", format!("News mentioning {}", p.name), "worldwide news search", "search"));
    }
    let us = places.iter().any(|p| p.country == "US");
    if us {
        for slug in text::distinct(topics.iter().flat_map(|t| t.federal.iter().cloned())).into_iter().take(6) {
            plans.push(Plan::new(
                format!("https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bagencies%5D%5B%5D={slug}"),
                "records",
                format!("Federal Register: {}", words(&slug)),
                "federal rules and notices",
                "records",
            ));
        }
    }
    if us && topics.iter().any(|t| t.courts) {
        for p in places.iter().filter(|p| !p.is_country()) {
            plans.push(Plan::new(
                format!("https://www.courtlistener.com/feed/search/?type=o&q={}", e(&format!("\"{}\"", p.name))),
                "records",
                format!("Court opinions mentioning {}", p.name),
                "court opinions",
                "records",
            ));
        }
    }
    if places.iter().any(|p| p.country == "GB") {
        for t in topics.iter().filter(|t| !t.govuk.is_empty()) {
            plans.push(Plan::new(
                format!("https://www.gov.uk/search/news-and-communications.atom?keywords={}", e(&t.govuk)),
                "records",
                format!("GOV.UK: {}", t.label),
                "government announcements",
                "records",
            ));
        }
    }
    let mut seen = HashSet::new();
    plans.retain(|p| seen.insert(p.url.clone()));
    plans
}

/// The name in quotes when it has a space and no quote.
pub fn quoted(name: &str) -> String {
    if name.contains(' ') && !name.contains('"') { format!("\"{name}\"") } else { name.to_string() }
}

pub fn name_plans(name: &str, cik: &str, sec_contact: &str) -> Vec<Plan> {
    let q = quoted(name);
    let mut plans = vec![
        Plan::new(gdelt(&q), "search", format!("News mentioning {name}"), "worldwide news search", "search"),
        Plan::new(
            format!("https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bterm%5D={}", e(&q)),
            "records",
            format!("Federal Register mentions of {name}"),
            "federal rules and notices",
            "records",
        ),
        Plan::new(format!("https://www.courtlistener.com/feed/search/?type=o&q={}", e(&q)), "records", format!("Court opinions mentioning {name}"), "court opinions", "records"),
    ];
    if !cik.is_empty() {
        let url = format!("https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK={cik}&type=&dateb=&owner=include&count=40&output=atom");
        if !sec_contact.trim().is_empty() {
            plans.push(Plan::new(url, "records", format!("SEC filings by {name}"), "company filings", "records"));
        } else {
            let mut p = Plan::new(url, "records", format!("SEC filings by {name}"), "Add an SEC contact in Settings to follow filings", "records");
            p.needs = true;
            plans.push(p);
        }
    }
    plans
}

// ---- Words shown in rows ----------------------------------------------------------------------

pub fn language(code: &str) -> String {
    match code {
        "en" => "English",
        "es" => "Spanish",
        "fr" => "French",
        "de" => "German",
        "pt" => "Portuguese",
        "it" => "Italian",
        "nl" => "Dutch",
        "ar" => "Arabic",
        "zh" => "Chinese",
        "ru" => "Russian",
        "ja" => "Japanese",
        "uk" => "Ukrainian",
        "pl" => "Polish",
        "tr" => "Turkish",
        other => other,
    }
    .to_string()
}

pub fn ago(then: chrono::DateTime<chrono::Utc>, now: chrono::DateTime<chrono::Utc>) -> String {
    let ms = (now - then).num_milliseconds() as f64;
    let minutes = ms / 60_000.0;
    let hours = minutes / 60.0;
    let days = hours / 24.0;
    if minutes < 1.0 {
        "just now".into()
    } else if hours < 1.0 {
        format!("{}m ago", minutes as i64)
    } else if days < 1.0 {
        format!("{}h ago", hours as i64)
    } else if days < 30.0 {
        format!("{}d ago", days as i64)
    } else {
        then.format("%-d %b %Y").to_string()
    }
}

/// The non-empty parts joined by ` · `.
pub fn join(parts: &[&str]) -> String {
    parts.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" · ")
}

/// `{n:N0}`: thousands separated by commas.
fn n0(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// ---- Meta JSON (1.2) ----------------------------------------------------------------------

pub const META_KEYS: [&str; 8] = ["scope", "place", "country", "language", "owner", "site", "why", "atlas"];

/// A JSON string as `JavaScriptEncoder.UnsafeRelaxedJsonEscaping` writes it.
fn relaxed(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (0x7F..=0x9F).contains(&(c as u32)) || matches!(c, '\u{2028}' | '\u{2029}' | '\u{FEFF}') => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The meta object: string values in the spec's key order, only when non-empty.
pub fn write_meta(meta: &Meta) -> String {
    let parts: Vec<String> = META_KEYS
        .iter()
        .filter_map(|k| meta.get(*k).filter(|v| !v.is_empty()).map(|v| format!("{}:{}", relaxed(k), relaxed(v))))
        .collect();
    format!("{{{}}}", parts.join(","))
}

/// Reads stored meta: string values only; anything unreadable reads as empty.
pub fn read_meta(json: &str) -> Meta {
    match serde_json::from_str::<Value>(json) {
        Ok(Value::Object(o)) => o.into_iter().filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string()))).collect(),
        _ => Meta::new(),
    }
}

// ---- Followed sources (1.3), without the desk ------------------------------------------------

fn trimmed(host: &str) -> String {
    let mut h = text::lower(host);
    for lead in ["www.", "feeds."] {
        if let Some(rest) = h.strip_prefix(lead) {
            h = rest.to_string();
        }
    }
    h
}

/// `Name` when not blank, else the URL host with `www.` and `feeds.` removed.
pub fn source_name(f: &Feed) -> String {
    if !f.name.trim().is_empty() {
        return f.name.trim().to_string();
    }
    match Url::parse(&f.url).ok().and_then(|u| u.host_str().map(trimmed)) {
        Some(h) => h,
        None => f.url.clone(),
    }
}

/// What the desk follows, read once so checks on other threads can ask.
#[derive(Clone, Debug, Default)]
pub struct Followed(pub Vec<Feed>);

impl Followed {
    pub fn new(feeds: Vec<Feed>) -> Followed {
        Followed(feeds)
    }

    pub fn is_yours(&self, url: &str) -> bool {
        let Ok(u) = Desk::web_url(url) else { return false };
        let bare = |h: &str| -> String { if h.len() >= 4 && h[..4].eq_ignore_ascii_case("www.") { h[4..].to_string() } else { h.to_string() } };
        for f in &self.0 {
            if f.url == u.as_str() {
                return true;
            }
            if !matches!(f.kind.as_str(), "feed" | "watch" | "doc") {
                continue;
            }
            let Ok(v) = Url::parse(&f.url) else { continue };
            if bare(v.host_str().unwrap_or("")).eq_ignore_ascii_case(&bare(u.host_str().unwrap_or("")))
                && v.path().trim_end_matches('/') == u.path().trim_end_matches('/')
            {
                return true;
            }
        }
        false
    }

    pub fn follows_host(&self, host: &str) -> bool {
        let h = trimmed(host);
        self.0.iter().filter(|f| f.kind == "feed").any(|f| {
            Url::parse(&f.url).ok().and_then(|u| u.host_str().map(trimmed)).is_some_and(|x| x == h)
                || f.meta.get("site").and_then(|s| Url::parse(s).ok()).and_then(|u| u.host_str().map(trimmed)).is_some_and(|x| x == h)
        })
    }
}

/// What a lookup needs from the desk, read on the desk's thread before the checks start.
#[derive(Clone, Debug, Default)]
pub struct DeskView {
    pub followed: Followed,
    /// The newest stories' (title, url), at most 600.
    pub recent: Vec<(String, String)>,
}

impl DeskView {
    pub fn of(desk: &Desk) -> Result<DeskView> {
        Ok(DeskView { followed: Followed::new(desk.feeds()?), recent: desk.recent_titles(600)? })
    }

    /// Titles already on the desk from other hosts, for spotting copies (4.2).
    pub fn others(&self, except_host: Option<&str>) -> Vec<(String, String)> {
        let except = except_host.map(|h| Url::parse(&format!("https://{h}")).map(|u| host_of(&u)).unwrap_or_else(|_| h.to_string()));
        self.recent
            .iter()
            .map(|(t, u)| (t.clone(), Url::parse(u).map(|u| host_of(&u)).unwrap_or_default()))
            .filter(|(_, l)| except.as_ref().is_none_or(|x| !l.eq_ignore_ascii_case(x)))
            .take(500)
            .collect()
    }
}

// ---- 4 Looking things up ----------------------------------------------------------------------

/// What one fetch gave back: final address, media type and text.
#[derive(Clone, Debug)]
pub struct Fetched {
    pub url: Url,
    pub media: String,
    pub text: String,
    pub pdf: bool,
}

/// One GET through the research client (address guard, pacing, retries, SEC contact), not
/// cached, read as UTF-8 text (`Research.Fetch`).
pub fn fetch(address: &str, cancel: &Cancel) -> Result<Fetched> {
    let url = Desk::web_url(address)?;
    let res = research::send(&Request::get(url.clone()), cancel)?;
    let fin = if res.url.host_str() == Some("web.archive.org") { url } else { res.url.clone() };
    let pdf = res.media == "application/pdf" || res.bytes.starts_with(b"%PDF");
    Ok(Fetched { url: fin, media: res.media.clone(), text: if pdf { String::new() } else { String::from_utf8_lossy(&res.bytes).into_owned() }, pdf })
}

/// A JSON answer through the research client's one-hour cache (`Research.JsonAt`).
pub fn json_at(url: &str, cancel: &Cancel) -> Result<Value> {
    research::json(url, cancel)
}

/// At most six discovery fetches at a time.
struct Six {
    free: Mutex<usize>,
    wake: Condvar,
}

static SIX: Six = Six { free: Mutex::new(6), wake: Condvar::new() };

/// One discovery fetch: at most 6 at once, each given up after `seconds` (12, or 90 for GDELT,
/// which answers slowly and one request at a time; 4.2). A fetch given up is a timeout.
fn limited(cancel: &Cancel, address: &str, seconds: u64) -> Result<Fetched> {
    {
        let mut free = lock(&SIX.free);
        while *free == 0 {
            cancel.check()?;
            free = SIX.wake.wait_timeout(free, std::time::Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0;
        }
        *free -= 1;
    }
    let r = patiently(cancel, address, seconds);
    *lock(&SIX.free) += 1;
    SIX.wake.notify_one();
    r
}

/// The fetch on a thread of its own, under a token linked to `cancel` that is cancelled after
/// `seconds`; the wait ends then even when the request itself is still out.
fn patiently(cancel: &Cancel, address: &str, seconds: u64) -> Result<Fetched> {
    let linked = Cancel::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let (a, l) = (address.to_string(), linked.clone());
    std::thread::spawn(move || {
        let _ = tx.send(fetch(&a, &l));
    });
    let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(r) => return r,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Err(Error::Other("A fetch stopped unexpectedly.".into())),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if cancel.is_cancelled() {
                    linked.cancel();
                    return Err(Error::Cancelled);
                }
                if std::time::Instant::now() >= until {
                    linked.cancel();
                    return Err(Error::Timeout("A task was canceled.".into()));
                }
            }
        }
    }
}

/// Seconds a discovery fetch of this address may take (4.2).
pub fn patience(url: &str) -> u64 {
    match Url::parse(url) {
        Ok(u) if u.host_str().is_some_and(|h| h.eq_ignore_ascii_case("api.gdeltproject.org")) => 90,
        _ => 12,
    }
}

type Job<'a, T> = Box<dyn FnOnce() -> Result<T> + Send + 'a>;

/// Runs jobs on threads of their own (at most 32 at once) and returns their results in order;
/// the first error, in order, is returned after every job has ended.
fn all<'a, T: Send + 'a>(jobs: Vec<Job<'a, T>>) -> Result<Vec<T>> {
    let n = jobs.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    let queue = Mutex::new(jobs.into_iter().enumerate().collect::<VecDeque<_>>());
    let results: Mutex<Vec<Option<Result<T>>>> = Mutex::new((0..n).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..n.min(32) {
            s.spawn(|| {
                loop {
                    let next = lock(&queue).pop_front();
                    let Some((i, job)) = next else { break };
                    let r = job();
                    lock(&results)[i] = Some(r);
                }
            });
        }
    });
    results.into_inner().unwrap_or_else(|e| e.into_inner()).into_iter().map(|r| r.unwrap_or_else(|| Err(Error::Other("A check stopped unexpectedly.".into())))).collect()
}

fn is_feed_text(t: &str) -> bool {
    let s = t.trim_start();
    re!(r"(?i)<(rss|feed|rdf:RDF)\b").is_match(&text::left16(s, 600))
}

/// A network failure: the source didn't answer.
fn unanswered(e: &Error) -> bool {
    matches!(e, Error::Http(..) | Error::Timeout(_) | Error::Io(_))
}

fn leave(c: &mut Candidate, why: &str) {
    c.state = "left".into();
    c.checked = false;
    c.detail = why.into();
    c.metric = String::new();
}

/// 4.2: fetch and judge one feed, filling the candidate.
pub fn check_feed(c: &mut Candidate, others: &[(String, String)], cancel: &Cancel) -> Result<()> {
    let attempt = limited(cancel, &c.url, patience(&c.url)).and_then(|got| describe(&got.text, &c.url, chrono::Utc::now()));
    match attempt {
        Ok(facts) => judge(c, &facts, others),
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(_) if cancel.is_cancelled() => return Err(Error::Cancelled),
        Err(e) if unanswered(&e) => leave(c, "didn't answer"),
        Err(_) => leave(c, "not a feed"),
    }
    Ok(())
}

/// The verdict on a described feed (4.2), shared by every caller.
pub fn judge(c: &mut Candidate, facts: &FeedFacts, others: &[(String, String)]) {
    let now = chrono::Utc::now();
    if c.name.is_empty() {
        c.name = if facts.title.is_empty() { host(&c.url) } else { facts.title.clone() };
    }
    c.titles = facts.items.iter().map(|i| i.title.clone()).collect();
    c.per_day = facts.per_day;
    if !facts.language.is_empty() && !c.meta.contains_key("language") {
        c.meta.insert("language".into(), facts.language.clone());
    }
    if facts.items.is_empty() {
        leave(c, "no stories in it");
        return;
    }
    if facts.stale {
        leave(c, &format!("last story {}", ago(facts.newest.unwrap_or(now), now)));
        return;
    }
    c.state = "proposed".into();
    let lang = language(c.meta.get("language").map(String::as_str).unwrap_or(""));
    c.detail = join(&[&c.detail, &cadence(facts.per_day), &lang]);
    c.metric = facts.newest.map(|n| format!("newest {}", ago(n, now))).unwrap_or_default();
    c.tone = "plain".into();
    let copy = copies(&c.titles, others);
    if copy.share >= 0.5 && copy.considered >= 5 {
        c.metric = format!("{}% copies of {}", whole(copy.share * 100.0), copy.of);
        c.tone = "warn".into();
    }
    c.copy = Some(copy);
}

fn quiet(_: &str) {}

/// 4.3: a site's feeds, best first and checked; or one page watch when the site has none.
pub fn discover(site_url: &str, others: &[(String, String)], watch_if_none: bool, progress: Say, cancel: &Cancel, known_feed: &str) -> Result<Vec<Candidate>> {
    // The atlas often knows an outlet's feed already (Wikidata P1019): when it is alive, that is it.
    if !known_feed.is_empty() {
        let mut known = Candidate { meta: meta_of(&[("site", site_url)]), ..Candidate::at(known_feed) };
        check_feed(&mut known, others, cancel)?;
        if known.state == "proposed" {
            known.checked = true;
            return Ok(vec![known]);
        }
    }
    let site_host = host(site_url);
    let mut found: Vec<Found> = Vec::new();
    let mut page: Option<Fetched> = None;
    let mut page_title = String::new();
    let mut answered = true;
    let mut silent = false;
    let first = (|| -> Result<()> {
        let got = limited(cancel, site_url, 12)?;
        page = Some(got.clone());
        if is_feed_text(&got.text) {
            found.push(Found::new(site_url, ""));
        } else if !got.pdf {
            found.extend(feed_links(&got.text, got.url.as_str())?);
            page_title = facts(&got.text, got.url.as_str())?.title;
            if found.is_empty() && got.url.path() != "/" {
                let root = format!("{}/", authority(&got.url));
                let home = limited(cancel, &root, 12)?;
                found.extend(feed_links(&home.text, home.url.as_str())?);
            }
        }
        Ok(())
    })();
    match first {
        Ok(()) => {}
        Err(e) if !cancel.is_cancelled() && (unanswered(&e) || matches!(e, Error::InvalidData(_))) => {
            // Many news sites turn programs away from their front page but still serve their
            // feeds to feed readers: the usual feed addresses are tried all the same, unless the
            // site gave no answer at all (a timeout or no connection), when they would only wait too.
            answered = page.is_some();
            silent = page.is_none() && matches!(e, Error::Timeout(_) | Error::Http(_, None));
        }
        Err(e) => return Err(e),
    }
    if found.is_empty() && !silent {
        progress(&format!("Looking for a feed on {site_host}…"));
        // The usual addresses four at a time; the first in order that is a feed wins.
        for wave in guesses(site_url)?.chunks(4) {
            let jobs: Vec<Job<Option<String>>> = wave
                .iter()
                .map(|guess| {
                    Box::new(move || match limited(cancel, guess, 12) {
                        Ok(g) => Ok(if is_feed_text(&g.text) { Some(guess.clone()) } else { None }),
                        Err(e) if !cancel.is_cancelled() && (unanswered(&e) || matches!(e, Error::Other(_) | Error::InvalidData(_))) => Ok(None),
                        Err(e) => Err(e),
                    }) as Job<Option<String>>
                })
                .collect();
            if let Some(hit) = all(jobs)?.into_iter().flatten().next() {
                found.push(Found::new(&hit, ""));
                break;
            }
        }
    }
    if found.is_empty() {
        if !watch_if_none || !answered {
            let mut none = Candidate { kind: "feed".into(), name: site_host.clone(), ..Candidate::at(site_url) };
            leave(&mut none, if answered { "no feed found" } else { "didn't answer" });
            return Ok(vec![none]);
        }
        return Ok(vec![Candidate {
            url: page.as_ref().map(|p| p.url.to_string()).unwrap_or_else(|| site_url.to_string()),
            kind: "watch".into(),
            name: if page_title.is_empty() { site_host } else { page_title },
            detail: "no feed, so the page is watched for changes".into(),
            state: "proposed".into(),
            checked: true,
            meta: meta_of(&[("scope", "watch"), ("site", site_url)]),
            ..Default::default()
        }]);
    }
    progress(&format!("Checking {} feed{} on {site_host}…", found.len(), if found.len() == 1 { "" } else { "s" }));
    let jobs: Vec<Job<Candidate>> = found
        .iter()
        .take(6)
        .enumerate()
        .map(|(i, l)| {
            let mut c = Candidate { name: l.title.clone(), order: i, meta: meta_of(&[("site", site_url)]), ..Candidate::at(&l.url) };
            Box::new(move || {
                check_feed(&mut c, others, cancel)?;
                Ok(c)
            }) as Job<Candidate>
        })
        .collect();
    let mut done = all(jobs)?;
    let best = done
        .iter()
        .enumerate()
        .filter(|(_, c)| c.state == "proposed")
        .min_by(|(_, a), (_, b)| {
            let sa = a.copy.as_ref().map(|x| x.share).unwrap_or(0.0);
            let sb = b.copy.as_ref().map(|x| x.share).unwrap_or(0.0);
            sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal).then(b.per_day.partial_cmp(&a.per_day).unwrap_or(std::cmp::Ordering::Equal)).then(a.order.cmp(&b.order))
        })
        .map(|(i, _)| i);
    for (i, c) in done.iter_mut().enumerate() {
        c.checked = Some(i) == best;
        if Some(i) != best && c.state == "proposed" {
            c.why = "another feed on the same site".into();
        }
    }
    let mut ordered: Vec<(bool, Candidate)> = done.into_iter().enumerate().map(|(i, c)| (Some(i) != best, c)).collect();
    ordered.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.order.cmp(&b.1.order)));
    Ok(ordered.into_iter().map(|x| x.1).collect())
}

// ---- 4.4 The add box ----------------------------------------------------------------------

/// A row of a lookup, shared so a check can fill it in place and the editor can tick it.
pub type Row = Arc<Mutex<Candidate>>;

#[derive(Default)]
struct LookupState {
    header: String,
    rows: Vec<Row>,
    progress: String,
    done: bool,
}

/// What the add box or the proposal found, streamed: a header, rows as they come, progress.
#[derive(Default)]
pub struct Lookup {
    state: Mutex<LookupState>,
    dirty: AtomicBool,
}

impl Lookup {
    pub fn new() -> Lookup {
        Lookup::default()
    }

    pub fn header(&self) -> String {
        lock(&self.state).header.clone()
    }

    pub fn set_header(&self, h: &str) {
        lock(&self.state).header = h.to_string();
        self.changed();
    }

    pub fn progress(&self) -> String {
        lock(&self.state).progress.clone()
    }

    pub fn is_done(&self) -> bool {
        lock(&self.state).done
    }

    pub fn set_done(&self) {
        lock(&self.state).done = true;
        self.changed();
    }

    /// Adds a row at the end of the list.
    pub fn add(&self, c: Candidate) -> Row {
        let row = Arc::new(Mutex::new(c));
        self.add_row(row.clone());
        row
    }

    /// Adds a row that may already be in another list (a proposal reusing an earlier check).
    pub fn add_row(&self, row: Row) {
        let n = {
            let mut s = lock(&self.state);
            s.rows.push(row.clone());
            s.rows.len() - 1
        };
        lock(&row).order = n;
        self.changed();
    }

    pub fn say(&self, text: &str) {
        lock(&self.state).progress = text.to_string();
        self.changed();
    }

    pub fn changed(&self) {
        self.dirty.store(true, Ordering::SeqCst);
    }

    /// True once after any change (the screen repaints then).
    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::SeqCst)
    }

    pub fn rows(&self) -> Vec<Row> {
        lock(&self.state).rows.clone()
    }

    /// A copy of every row as it is now.
    pub fn snapshot(&self) -> Vec<Candidate> {
        self.rows().iter().map(|r| lock(r).clone()).collect()
    }
}

/// Looks a paste up (4.4).
pub fn resolve(view: &DeskView, text: &str, into: &Lookup, languages: &[String], cancel: &Cancel) -> Result<()> {
    let paste = classify(text)?;
    let result = (|| -> Result<()> {
        match paste.kind {
            PasteKind::Url => match resolve_url(view, &paste.values[0], into, languages, cancel) {
                Err(e) if !cancel.is_cancelled() && into.rows().is_empty() && (unanswered(&e) || matches!(e, Error::InvalidData(_))) => {
                    into.set_header("That address didn't answer.");
                    into.add(Candidate { name: host(&paste.values[0]), state: "left".into(), detail: e.to_string(), ..Candidate::at(&paste.values[0]) });
                    Ok(())
                }
                other => other,
            },
            PasteKind::Many => {
                into.set_header(&format!("{} addresses.", paste.values.len()));
                resolve_many(view, paste.values.iter().map(|v| Found::new(v, "")).collect(), into, cancel)
            }
            PasteKind::Opml => {
                let list = opml(&paste.values[0])?;
                into.set_header(&format!("A feed list with {} feeds.", list.len()));
                resolve_many(view, list, into, cancel)
            }
            PasteKind::Name => resolve_name(view, &paste.values[0], into, languages, cancel),
        }
    })();
    // A row found along the way that the desk already follows is shown as yours.
    for row in into.rows() {
        let mut c = lock(&row);
        if c.state == "proposed" && matches!(c.kind.as_str(), "feed" | "records" | "search" | "watch") && !c.url.is_empty() && view.followed.is_yours(&c.url) {
            c.state = "yours".into();
            c.checked = false;
            c.detail = "you already follow this".into();
        }
    }
    lock(&into.state).done = true;
    into.say("checked live just now");
    result
}

fn yours(name: &str) -> Candidate {
    Candidate { name: name.into(), state: "yours".into(), kind: "feed".into(), ..Default::default() }
}

fn resolve_url(view: &DeskView, url: &str, into: &Lookup, languages: &[String], cancel: &Cancel) -> Result<()> {
    let u = Desk::web_url(url)?;
    let u_host = u.host_str().unwrap_or("").to_string();
    if view.followed.is_yours(u.as_str()) {
        into.set_header("You already follow this.");
        into.add(yours(&u_host));
        return Ok(());
    }
    into.say(&format!("Reading {u_host}…"));
    let others = view.others(Some(&host_of(&u)));
    let got = fetch(u.as_str(), cancel)?;
    if got.pdf {
        let page = research::open(u.as_str(), cancel)?;
        into.set_header("A document.");
        let words = re!(r"\S+").find_iter(&page.body).count();
        into.add(Candidate {
            url: page.url.clone(),
            kind: "doc".into(),
            name: page.title.clone(),
            detail: format!("kept as a primary document · {} words", n0(words)),
            state: "proposed".into(),
            checked: true,
            page: Some(page),
            meta: meta_of(&[("scope", "doc")]),
            ..Default::default()
        });
        return Ok(());
    }
    if is_feed_text(&got.text) {
        into.set_header("A feed.");
        let mut c = Candidate { kind: "feed".into(), checked: true, ..Candidate::at(u.as_str()) };
        judge(&mut c, &describe(&got.text, u.as_str(), chrono::Utc::now())?, &others);
        c.checked = c.state == "proposed";
        into.add(c);
        return Ok(());
    }
    let facts = facts(&got.text, got.url.as_str())?;
    let root = format!("{}/", authority(&got.url));
    let say = |s: &str| into.say(s);
    if facts.is_article {
        into.set_header("An article.");
        let date = if facts.published.is_empty() { String::new() } else { text::left16(&facts.published, 10) };
        into.add(Candidate {
            url: got.url.to_string(),
            kind: "story".into(),
            name: if facts.title.is_empty() { got.url.host_str().unwrap_or("").to_string() } else { facts.title.clone() },
            detail: join(&[&facts.site, &date, &format!("{} words", n0(facts.words))]),
            state: "proposed".into(),
            checked: true,
            page: Some(Page {
                title: facts.title.clone(),
                url: got.url.to_string(),
                body: facts.body.clone(),
                date: if facts.published.is_empty() { crate::iso_now() } else { facts.published.clone() },
                image: String::new(),
            }),
            ..Default::default()
        });
        let followed = view.followed.follows_host(got.url.host_str().unwrap_or(""));
        for mut c in discover(&root, &others, false, &say, cancel, "")? {
            if c.state == "left" {
                continue;
            }
            if followed {
                c.checked = false;
            } else if c.checked {
                c.why = "the site this story is from".into();
            }
            site(&mut c, &facts.site, &root);
            into.add(c);
        }
    } else {
        into.set_header(if got.url.path() == "/" { "A site." } else { "A page." });
        for mut c in discover(got.url.as_str(), &others, true, &say, cancel, "")? {
            site(&mut c, &facts.site, &root);
            into.add(c);
        }
        for w in facts.watch.iter().take(3) {
            if !view.followed.is_yours(&w.url) {
                into.add(watch(w, false, ""));
            }
        }
    }
    neighbours(view, got.url.host_str().unwrap_or(""), into, languages, &others, cancel)
}

fn site(c: &mut Candidate, site: &str, root: &str) {
    if c.kind == "feed" && (c.name.is_empty() || c.name == host(&c.url)) && !site.is_empty() {
        c.name = site.to_string();
    }
    c.meta.entry("site".into()).or_insert_with(|| root.to_string());
}

fn watch(w: &Found, on: bool, why: &str) -> Candidate {
    Candidate {
        url: w.url.clone(),
        kind: "watch".into(),
        name: w.title.clone(),
        detail: "watched for changes".into(),
        state: "proposed".into(),
        checked: on,
        why: why.into(),
        meta: meta_of(&[("scope", "watch")]),
        ..Default::default()
    }
}

fn neighbours(view: &DeskView, host_name: &str, into: &Lookup, languages: &[String], others: &[(String, String)], cancel: &Cancel) -> Result<()> {
    let Some(outlet) = atlas::by_host(host_name) else { return Ok(()) };
    if outlet.lat.is_none() {
        return Ok(());
    }
    let place = Area::new(&outlet.place, &outlet.country, outlet.lat, outlet.lon);
    let near: Vec<Pick> = atlas::propose(&[place], languages)
        .into_iter()
        .filter(|p| p.scope == "local" && p.outlet.id != outlet.id && !view.followed.follows_host(&host(&p.outlet.site)))
        .take(3)
        .collect();
    if near.is_empty() {
        return Ok(());
    }
    into.say(&format!("Looking for neighbours in {}…", outlet.place));
    let jobs: Vec<Job<Vec<Candidate>>> = near.iter().map(|p| Box::new(move || discover(&p.outlet.site, others, false, &quiet, cancel, &p.outlet.feed)) as Job<Vec<Candidate>>).collect();
    let found = all(jobs)?;
    for (i, list) in found.into_iter().enumerate() {
        if let Some(mut best) = list.into_iter().find(|c| c.state == "proposed") {
            from_outlet(&mut best, &near[i], languages);
            best.checked = false;
            best.why = format!("also covers {}", outlet.place);
            into.add(best);
        }
    }
    Ok(())
}

fn resolve_many(view: &DeskView, links: Vec<Found>, into: &Lookup, cancel: &Cancel) -> Result<()> {
    let others = view.others(None);
    into.say(&format!("Checking {} feeds…", links.len()));
    let others = &others;
    let jobs: Vec<Job<Candidate>> = links
        .into_iter()
        .map(|l| {
            Box::new(move || {
                if view.followed.is_yours(&l.url) {
                    return Ok(yours(&if l.title.is_empty() { host(&l.url) } else { l.title.clone() }));
                }
                let mut c = Candidate { name: l.title.clone(), ..Candidate::at(&l.url) };
                check_feed(&mut c, others, cancel)?;
                if c.state == "left" && c.detail == "not a feed" {
                    return Ok(discover(&l.url, others, false, &quiet, cancel, "")?.remove(0));
                }
                c.checked = c.state == "proposed";
                Ok(c)
            }) as Job<Candidate>
        })
        .collect();
    for c in all(jobs)? {
        into.add(c);
    }
    Ok(())
}

/// A Wikidata item as the add box needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub id: String,
    pub label: String,
    pub description: String,
    pub site: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub cik: String,
    pub kinds: Vec<String>,
}

pub fn wikidata(name: &str, cancel: &Cancel) -> Result<Option<Entity>> {
    let search = json_at(&format!("https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=3&format=json&search={}", e(name)), cancel)?;
    let Some(id) = search["search"].as_array().and_then(|a| a.first()).map(|h| research::s(&h["id"])).filter(|s| !s.is_empty()) else { return Ok(None) };
    item(&id, cancel)
}

pub fn item(id: &str, cancel: &Cancel) -> Result<Option<Entity>> {
    let all = json_at(&format!("https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels|descriptions|claims&languages=en&format=json&ids={id}"), cancel)?;
    let e = &all["entities"][id];
    if e.is_null() {
        return Ok(None);
    }
    let value = |p: &str| -> &Value { e["claims"][p].as_array().and_then(|a| a.first()).map(|c| &c["mainsnak"]["datavalue"]["value"]).unwrap_or(&Value::Null) };
    let coord = value("P625");
    let kinds = research::items(&e["claims"]["P31"]).iter().map(|c| research::s(&c["mainsnak"]["datavalue"]["value"]["id"])).filter(|s| !s.is_empty()).collect();
    let label = research::s(&e["labels"]["en"]["value"]);
    Ok(Some(Entity {
        id: id.into(),
        label: if label.is_empty() && e["labels"]["en"]["value"].is_null() { id.to_string() } else { label },
        description: research::s(&e["descriptions"]["en"]["value"]),
        site: research::s(value("P856")),
        lat: coord["latitude"].as_f64(),
        lon: coord["longitude"].as_f64(),
        cik: research::s(value("P5531")),
        kinds,
    }))
}

/// A place Wikidata knows, with the country of the nearest atlas town within 25 km.
pub fn nearest(name: &str, lat: f64, lon: f64) -> Area {
    let near = atlas::places()
        .iter()
        .filter(|p| !p.is_country())
        .map(|p| (p, atlas::distance(lat, lon, p.lat.unwrap_or(0.0), p.lon.unwrap_or(0.0))))
        .filter(|x| x.1 <= 25.0)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    Area::new(name, near.map(|n| n.0.country.as_str()).unwrap_or(""), Some(lat), Some(lon))
}

/// A feed's title when it says something: not blank, not its host, no "RSS" or "feed".
pub fn plainly(title: &str, url: &str) -> Option<String> {
    if title.trim().is_empty() || title.eq_ignore_ascii_case(&host(url)) || re!(r"(?i)\b(rss|feed|atom)\b").is_match(title) {
        None
    } else {
        Some(title.trim().to_string())
    }
}

fn is_place(i: &Entity) -> bool {
    i.lat.is_some() && re!(r"\b(city|town|village|county|state|province|municipality|country|region|borough|district|capital|parish|township)\b").is_match(&i.description)
}

/// Wikidata's errors that the add box goes on without (.NET HttpRequest, InvalidData, Json).
fn shrugged(e: &Error) -> bool {
    matches!(e, Error::Http(..) | Error::Timeout(_) | Error::InvalidData(_) | Error::Other(_))
}

fn resolve_name(view: &DeskView, name: &str, into: &Lookup, languages: &[String], cancel: &Cancel) -> Result<()> {
    let others = view.others(None);
    let first = name.split(',').next().unwrap_or("").trim().to_string();
    let exact = atlas::find_places(&first).into_iter().find(|p| text::upper(&p.name) == text::upper(&first));
    if let Some(x) = &exact {
        into.set_header("A place.");
        into.add(place_row(x));
    }
    into.say(&format!("Asking Wikidata about “{name}”…"));
    let item = match wikidata(name, cancel) {
        Ok(i) => i,
        Err(e) if !cancel.is_cancelled() && shrugged(&e) => None,
        Err(e) => return Err(e),
    };
    if let Some(i) = item.as_ref().filter(|i| is_place(i)) {
        into.set_header("A place.");
        if exact.is_none() {
            into.add(place_row(&nearest(&i.label, i.lat.unwrap_or(0.0), i.lon.unwrap_or(0.0))));
        }
        if !i.site.is_empty() {
            own_site(view, &i.site, into, true, &format!("{}'s own site", i.label), &others, cancel, &i.label)?;
        }
        return Ok(());
    }
    let label = item.as_ref().map(|i| i.label.clone()).unwrap_or_else(|| name.to_string());
    into.set_header(&match &item {
        None => "A topic.".to_string(),
        Some(i) if !i.description.is_empty() => format!("{}: {}.", i.label, i.description),
        Some(i) => format!("{}.", i.label),
    });
    if let Some(i) = item.as_ref().filter(|i| !i.site.is_empty()) {
        own_site(view, &i.site, into, false, "its own site", &others, cancel, "")?;
    }
    coverage(view, &label, into, &others, languages, cancel)?;
    into.say("Checking public records…");
    let plans = name_plans(&label, item.as_ref().map(|i| i.cik.as_str()).unwrap_or(""), &research::sec_contact());
    let others_ref = &others;
    let jobs: Vec<Job<Candidate>> = plans.into_iter().map(|p| Box::new(move || plan_row(&p, others_ref, cancel)) as Job<Candidate>).collect();
    for c in all(jobs)? {
        into.add(c);
    }
    if let Some(i) = &item {
        let list = if i.kinds.iter().any(|k| k == "Q5") {
            "campaign donations, LittleSis, Wikidata"
        } else if !i.cik.is_empty() || text::contains_ignore_case(&i.description, "company") {
            "company registries, SEC filings, offshore leaks"
        } else {
            "federal spending, federal rules, court opinions"
        };
        into.add(yours(&format!("Investigators already check {list}")));
    }
    Ok(())
}

pub fn place_row(s: &Area) -> Candidate {
    Candidate {
        kind: "place".into(),
        name: format!("Build a wire for {}", s.name),
        detail: if s.is_country() { "the whole country".into() } else { atlas::countries().get(&s.country).unwrap_or("").to_string() },
        state: "proposed".into(),
        place: Some(s.clone()),
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn own_site(view: &DeskView, site: &str, into: &Lookup, watches_on: bool, why: &str, others: &[(String, String)], cancel: &Cancel, place: &str) -> Result<()> {
    let Ok(u) = Url::parse(site) else { return Ok(()) };
    if !web(&u) {
        return Ok(());
    }
    // A place's own site is a public body: its feed is a record, and its rows carry its name.
    let named = |n: &str| if place.is_empty() { n.to_string() } else { format!("{place}: {n}") };
    into.say(&format!("Reading {}…", u.host_str().unwrap_or("")));
    let say = |s: &str| into.say(s);
    for mut c in discover(u.as_str(), others, false, &say, cancel, "")? {
        if c.state == "left" {
            continue;
        }
        if c.checked {
            c.why = why.into();
        }
        c.meta.entry("site".into()).or_insert_with(|| u.to_string());
        if !place.is_empty() && c.kind == "feed" {
            c.kind = "records".into();
            c.name = named(&plainly(&c.name, &c.url).unwrap_or_else(|| "news and notices".into()));
            c.meta.insert("scope".into(), "records".into());
            c.meta.insert("place".into(), place.into());
        }
        into.add(c);
    }
    let home = limited(cancel, u.as_str(), 12).and_then(|home| watch_links(&home.text, home.url.as_str(), &watch_words(&[])));
    match home {
        Ok(links) => {
            for w in links.iter().take(4) {
                if !view.followed.is_yours(&w.url) {
                    let mut c = watch(w, watches_on, why);
                    c.name = named(&c.name);
                    if !place.is_empty() {
                        c.meta.insert("place".into(), place.into());
                    }
                    into.add(c);
                }
            }
        }
        Err(e) if !cancel.is_cancelled() && (unanswered(&e) || matches!(e, Error::InvalidData(_))) => {}
        Err(e) => return Err(e),
    }
    Ok(())
}

/// 4.4 Name 2b: the outlets GDELT saw covering a name in the last three months.
fn coverage(view: &DeskView, name: &str, into: &Lookup, others: &[(String, String)], languages: &[String], cancel: &Cancel) -> Result<()> {
    into.say("Asking GDELT who covered it…");
    let list = match json_at(
        &format!("https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=json&maxrecords=250&sort=datedesc&timespan=3m&query={}", e(&quoted(name))),
        cancel,
    ) {
        Ok(l) => l,
        Err(e) if !cancel.is_cancelled() && shrugged(&e) => return Ok(()),
        Err(e) => return Err(e),
    };
    // Only outlets that write in the beat's languages (GDELT names them in English).
    let speaks: HashSet<String> = languages.iter().map(|l| text::upper(&language(l))).collect();
    let mut counts: Vec<(String, usize)> = Vec::new();
    for a in research::items(&list["articles"]) {
        let d = research::s(&a["domain"]);
        let lang = research::s(&a["language"]);
        if d.is_empty() || (!speaks.is_empty() && !lang.is_empty() && !speaks.contains(&text::upper(&lang))) {
            continue;
        }
        match counts.iter_mut().find(|c| c.0 == d) {
            Some(c) => c.1 += 1,
            None => counts.push((d, 1)),
        }
    }
    let mut top: Vec<(String, usize)> = counts.into_iter().filter(|c| c.1 >= 2 && !view.followed.follows_host(&c.0)).collect();
    top.sort_by(|a, b| b.1.cmp(&a.1));
    top.truncate(8);
    if top.is_empty() {
        return Ok(());
    }
    into.say(&format!("Finding feeds for {} outlets that covered it…", top.len()));
    // Each outlet joins the list as soon as its feed is checked; the three that covered it
    // most (at least 3 times) are ticked.
    let jobs: Vec<Job<()>> = top
        .into_iter()
        .enumerate()
        .map(|(rank, (domain, n))| {
            Box::new(move || {
                let outlet = atlas::by_host(&domain);
                let found = discover(&format!("https://{domain}/"), others, false, &quiet, cancel, outlet.map(|o| o.feed.as_str()).unwrap_or(""))?;
                let Some(mut best) = found.into_iter().find(|c| c.state == "proposed") else { return Ok(()) };
                if let Some(o) = outlet {
                    if best.name.is_empty() || best.name == host(&best.url) {
                        best.name = o.name.clone();
                    }
                }
                best.why = format!("covered it {n} times");
                if best.tone != "warn" {
                    best.metric = format!("covered it {n} times");
                    best.tone = "good".into();
                }
                best.checked = rank < 3 && n >= 3;
                best.meta.entry("site".into()).or_insert_with(|| format!("https://{domain}/"));
                into.add(best);
                Ok(())
            }) as Job<()>
        })
        .collect();
    all(jobs)?;
    Ok(())
}

fn plan_row(p: &Plan, others: &[(String, String)], cancel: &Cancel) -> Result<Candidate> {
    let mut c = Candidate {
        kind: p.kind.clone(),
        name: p.name.clone(),
        why: p.why.clone(),
        meta: meta_of(&[("scope", &p.scope), ("why", &p.why)]),
        ..Candidate::at(&p.url)
    };
    if p.needs {
        c.state = "needs".into();
        c.detail = p.why.clone();
        return Ok(c);
    }
    check_feed(&mut c, others, cancel)?;
    if c.state == "left" && c.detail == "no stories in it" {
        c.state = "proposed".into();
        c.detail = "nothing yet; would watch for new ones".into();
        c.checked = false;
    } else {
        c.checked = c.state == "proposed";
    }
    Ok(c)
}

fn from_outlet(c: &mut Candidate, p: &Pick, languages: &[String]) {
    let o = &p.outlet;
    c.name = o.name.clone();
    // The feed's own language first; else one the beat reads; else English; else the first listed.
    let mut lang = c.meta.get("language").cloned().unwrap_or_default();
    if lang.is_empty() {
        lang = o
            .languages
            .iter()
            .find(|l| languages.contains(l))
            .or_else(|| o.languages.iter().find(|l| *l == "en"))
            .or_else(|| o.languages.first())
            .cloned()
            .unwrap_or_default();
    }
    c.meta = meta_of(&[
        ("scope", &p.scope),
        ("place", &o.place),
        ("country", &o.country),
        ("language", &lang),
        ("owner", &o.owner),
        ("site", &o.site),
        ("atlas", &o.id),
    ]);
    let place = if o.place.is_empty() { atlas::countries().name_or(&o.country, &o.country).to_string() } else { o.place.clone() };
    let checked_detail = c.detail.clone();
    c.detail = join(&[&p.scope, &place, &language(&lang)]);
    if c.state == "proposed" {
        let cad = cadence(c.per_day);
        if !cad.is_empty() {
            c.detail = join(&[&c.detail, &cad]);
        }
    } else if c.state != "checking" {
        c.detail = checked_detail;
    }
}

// ---- 4.5 The first-run proposal -----------------------------------------------------------

/// A beat: where, what about, in which languages.
#[derive(Clone, Debug, Default)]
pub struct Beat {
    pub places: Vec<Area>,
    pub topics: Vec<Topic>,
    pub languages: Vec<String>,
}

/// Rows already checked for an earlier answer, by outlet site or plan URL.
pub type Known = Mutex<HashMap<String, Row>>;

/// Proposes a whole wire for a beat (4.5). Every pick and plan is added at once as a
/// `checking` row and filled in when its check ends; rows already checked for an earlier
/// answer are reused by URL.
pub fn propose(view: &DeskView, beat: &Beat, into: &Lookup, known: &Known, cancel: &Cancel) -> Result<()> {
    let others = view.others(None);
    into.set_header("");
    let picks = atlas::propose(&beat.places, &beat.languages);
    let plans = plans(&beat.places, &beat.topics);
    let total = picks.len() + plans.len();
    into.say(&format!("Checking {total} sources…"));
    let done = AtomicUsize::new(0);
    let tick = || into.say(&format!("Checking sources… {} of {total}", done.fetch_add(1, Ordering::SeqCst) + 1));
    let keep = |key: &str, row: &Row| {
        lock(known).insert(key.to_string(), row.clone());
    };

    // Every row joins the list first, in order; the checks then fill them in.
    let mut outlet_rows: Vec<Row> = Vec::new();
    let mut outlet_work: Vec<(Row, &Pick)> = Vec::new();
    for p in &picks {
        let seen = lock(known).get(&p.outlet.site).cloned();
        if let Some(seen) = seen {
            into.add_row(seen.clone());
            tick();
            outlet_rows.push(seen);
            continue;
        }
        let mut row = Candidate { name: p.outlet.name.clone(), ..Candidate::at(&p.outlet.site) };
        from_outlet(&mut row, p, &beat.languages);
        if view.followed.follows_host(&host(&p.outlet.site)) {
            row.state = "yours".into();
            row.detail = "you already follow it".into();
            let r = into.add(row);
            keep(&p.outlet.site, &r);
            tick();
            outlet_rows.push(r);
            continue;
        }
        let r = into.add(row);
        outlet_rows.push(r.clone());
        outlet_work.push((r, p));
    }
    let mut plan_work: Vec<(Row, &Plan)> = Vec::new();
    for p in &plans {
        let seen = lock(known).get(&p.url).cloned();
        if let Some(seen) = seen {
            into.add_row(seen);
            tick();
            continue;
        }
        let r = into.add(Candidate {
            kind: p.kind.clone(),
            name: p.name.clone(),
            why: p.why.clone(),
            meta: meta_of(&[("scope", &p.scope), ("why", &p.why)]),
            ..Candidate::at(&p.url)
        });
        if view.followed.is_yours(&p.url) {
            {
                let mut c = lock(&r);
                c.state = "yours".into();
                c.detail = "you already follow this".into();
            }
            keep(&p.url, &r);
            tick();
            continue;
        }
        plan_work.push((r, p));
    }

    let others = &others;
    let (tick, keep) = (&tick, &keep);
    std::thread::scope(|s| -> Result<()> {
        let sites = s.spawn(|| place_sites(view, beat, others, into, known, cancel));
        let planned = s.spawn(|| {
            let jobs: Vec<Job<()>> = plan_work
                .iter()
                .map(|(row, p)| {
                    Box::new(move || {
                        let c = plan_row(p, others, cancel)?;
                        lock(row).take(c);
                        into.changed();
                        keep(&p.url, row);
                        tick();
                        Ok(())
                    }) as Job<()>
                })
                .collect();
            all(jobs).map(|_| ())
        });
        let jobs: Vec<Job<()>> = outlet_work
            .iter()
            .map(|(row, p)| {
                let languages = &beat.languages;
                Box::new(move || {
                    let mut found = discover(&p.outlet.site, others, false, &quiet, cancel, &p.outlet.feed)?;
                    let at = found.iter().position(|c| c.state == "proposed").unwrap_or(0);
                    let mut best = found.swap_remove(at);
                    if best.state != "proposed" {
                        best.url = p.outlet.site.clone();
                        best.detail = if best.detail == "didn't answer" { "didn't answer".into() } else { "no feed found".into() };
                    }
                    from_outlet(&mut best, p, languages);
                    best.checked = best.state == "proposed";
                    lock(row).take(best);
                    into.changed();
                    keep(&p.outlet.site, row);
                    tick();
                    Ok(())
                }) as Job<()>
            })
            .collect();
        let outlets = all(jobs);
        if outlets.is_ok() {
            // A later pick that mostly repeats an earlier one is left out.
            let mut kept: Vec<(Vec<String>, String)> = Vec::new();
            let mut seen_rows: Vec<*const Mutex<Candidate>> = Vec::new();
            for row in &outlet_rows {
                if seen_rows.contains(&Arc::as_ptr(row)) {
                    continue;
                }
                seen_rows.push(Arc::as_ptr(row));
                let mut c = lock(row);
                if c.state != "proposed" {
                    continue;
                }
                for (titles, name) in &kept {
                    let pairs: Vec<(String, String)> = titles.iter().map(|t| (t.clone(), name.clone())).collect();
                    let copy = copies(&c.titles, &pairs);
                    if copy.share >= 0.8 && copy.considered >= 5 {
                        c.state = "left".into();
                        c.checked = false;
                        c.detail = format!("{}% copies of {name}", whole(copy.share * 100.0));
                        break;
                    }
                }
                if c.state == "proposed" {
                    kept.push((c.titles.clone(), c.name.clone()));
                }
            }
            into.changed();
        }
        let planned = planned.join().unwrap_or_else(|_| Err(Error::Other("A check stopped unexpectedly.".into())));
        let sites = sites.join().unwrap_or_else(|_| Err(Error::Other("A check stopped unexpectedly.".into())));
        outlets?;
        planned?;
        sites
    })?;
    lock(&into.state).done = true;
    into.say("checked live just now");
    Ok(())
}

/// The places' own websites (a town hall, a county): their feed when they have one, and the
/// pages where agendas, minutes, notices and bids appear (4.5 step 3).
fn place_sites(view: &DeskView, beat: &Beat, others: &[(String, String)], into: &Lookup, known: &Known, cancel: &Cancel) -> Result<()> {
    let words = watch_words(&beat.topics);
    let fresh = |url: &str| !lock(known).contains_key(url) && !view.followed.is_yours(url);
    for p in beat.places.iter().filter(|p| !p.is_country()) {
        let attempt = (|| -> Result<()> {
            into.say(&format!("Looking for {}'s own site…", p.name));
            let search = json_at(&format!("https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=5&format=json&search={}", e(&p.name)), cancel)?;
            for hit in research::items(&search["search"]) {
                let id = research::s(&hit["id"]);
                if id.is_empty() {
                    continue;
                }
                let Some(i) = item(&id, cancel)? else { continue };
                let (Some(lat), Some(lon)) = (i.lat, i.lon) else { continue };
                if i.site.is_empty() || atlas::distance(p.lat.unwrap_or(0.0), p.lon.unwrap_or(0.0), lat, lon) > 30.0 {
                    continue;
                }
                let why = format!("{}'s own site", p.name);
                let feeds = discover(&i.site, others, false, &quiet, cancel, "")?;
                if let Some(mut feed) = feeds.into_iter().find(|c| c.state == "proposed") {
                    if fresh(&feed.url) {
                        feed.kind = "records".into();
                        feed.name = format!("{}: {}", p.name, plainly(&feed.name, &feed.url).unwrap_or_else(|| "news and notices".into()));
                        feed.why = why.clone();
                        feed.checked = true;
                        feed.meta = meta_of(&[("scope", "records"), ("place", &p.name), ("country", &p.country), ("site", &i.site), ("why", &why)]);
                        let key = feed.url.clone();
                        let row = into.add(feed);
                        lock(known).insert(key, row);
                    }
                }
                let home = limited(cancel, &i.site, 12)?;
                for w in watch_links(&home.text, home.url.as_str(), &words)?.iter().take(4) {
                    if !fresh(&w.url) {
                        continue;
                    }
                    let mut c = watch(w, true, &why);
                    c.name = format!("{}: {}", p.name, w.title);
                    c.detail = join(&["watched for changes", &why]);
                    c.meta.insert("place".into(), p.name.clone());
                    c.meta.insert("country".into(), p.country.clone());
                    c.meta.insert("site".into(), i.site.clone());
                    c.meta.insert("why".into(), why.clone());
                    let row = into.add(c);
                    lock(known).insert(w.url.clone(), row);
                }
                break;
            }
            Ok(())
        })();
        match attempt {
            Ok(()) => {}
            Err(e) if !cancel.is_cancelled() && (unanswered(&e) || matches!(e, Error::InvalidData(_) | Error::Other(_))) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

// ---- Following ----------------------------------------------------------------------------

/// Adds the checked rows (4.4 Following). Returns the new source ids and whether a story was added.
pub fn follow(desk: &Desk, rows: &[Candidate]) -> Result<(Vec<i64>, bool)> {
    let mut ids = Vec::new();
    let mut story = false;
    for c in rows.iter().filter(|r| r.checked && r.state == "proposed") {
        match c.kind.as_str() {
            "story" => {
                if let Some(page) = &c.page {
                    story |= desk.add_article(&page.title, &page.url, &page.body, &page.date)?;
                }
            }
            "doc" => {
                if let Some(doc) = &c.page {
                    desk.keep(&doc.title, &doc.url, &doc.body, &doc.date)?;
                    if let Some(d) = desk.add_source(&doc.url, "doc", &c.name, &c.meta)? {
                        desk.feed_enabled(d, false)?;
                        ids.push(d);
                    }
                }
            }
            "feed" | "records" | "search" | "watch" => {
                let mut meta = c.meta.clone();
                if !c.why.is_empty() {
                    meta.entry("why".into()).or_insert_with(|| c.why.clone());
                }
                if !meta.contains_key("scope") {
                    let scope = match c.kind.as_str() {
                        "records" => "records",
                        "search" => "search",
                        "watch" => "watch",
                        _ => "",
                    };
                    meta.insert("scope".into(), scope.into());
                }
                if let Some(id) = desk.add_source(&c.url, &c.kind, &c.name, &meta)? {
                    ids.push(id);
                }
            }
            _ => {}
        }
    }
    Ok((ids, story))
}

// ---- 4.6 History --------------------------------------------------------------------------

/// Refreshes new sources, then reads the last 30 days of each from the Wayback Machine.
pub fn backfill(desk: &Desk, ids: &[i64], progress: &dyn Fn(&str), cancel: &Cancel) -> Result<usize> {
    let mut added = crate::wire::refresh_only(desk, progress, cancel, Some(ids))?;
    let rows: Vec<Feed> = desk.feeds()?.into_iter().filter(|f| ids.contains(&f.id) && matches!(f.kind.as_str(), "feed" | "records" | "search")).collect();
    let since = chrono::Utc::now() - chrono::Duration::days(30);
    for (i, f) in rows.iter().enumerate() {
        cancel.check()?;
        progress(&format!("History for {} ({} of {})", source_name(f), i + 1, rows.len()));
        let mut n = 0;
        let attempt = (|| -> Result<()> {
            let index = json_at(
                &format!(
                    "https://web.archive.org/cdx/search/cdx?url={}&output=json&from={}&filter=statuscode:200&collapse=digest&limit=6",
                    e(&f.url),
                    since.format("%Y%m%d")
                ),
                cancel,
            )?;
            let stamps: Vec<String> =
                research::items(&index).iter().skip(1).map(|r| r.as_array().and_then(|a| a.get(1)).map(research::s).unwrap_or_default()).filter(|s| !s.is_empty()).collect();
            for stamp in stamps {
                let copy = fetch(&format!("https://web.archive.org/web/{stamp}id_/{}", f.url), cancel)?;
                for a in crate::wire::parse(&copy.text, &f.url)? {
                    let dated = chrono::DateTime::parse_from_rfc3339(&a.date).map(|d| d.with_timezone(&chrono::Utc) >= since).unwrap_or(false);
                    if dated && desk.add_article_from(&a.title, &a.url, &a.body, &a.date, f.id, &a.links)? {
                        n += 1;
                    }
                }
            }
            Ok(())
        })();
        added += n;
        match attempt {
            Ok(()) => {}
            Err(e) if !cancel.is_cancelled() && (unanswered(&e) || matches!(e, Error::InvalidData(_) | Error::Other(_))) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(added)
}
