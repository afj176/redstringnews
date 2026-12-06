//! The wire (Wire.cs, `shared/spec/research.md` section 1): reading RSS and Atom feeds into
//! the desk, adding one story by hand, and the word index (`Index` on Windows: terms, keyword
//! search and story grouping across publishers).

use crate::desk::{Article, Desk};
use crate::research::{self, Profile, Request};
use crate::text;
use crate::{Cancel, Error, Result};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

pub use crate::text::{plain, readable, terms};

const WIRE: Profile = Profile { agent: "RedStringNews/1.0", timeout: 22, max: 3_000_000, guard: false };

static CLIENT: LazyLock<std::result::Result<reqwest::blocking::Client, String>> = LazyLock::new(|| research::wire_client(&WIRE));

/// `HttpClient.GetStringAsync` with the wire client.
fn get_string(url: &str, cancel: &Cancel) -> Result<String> {
    let client = CLIENT.as_ref().map_err(|e| Error::http(e.clone()))?;
    let res = research::execute(client, &WIRE, &Request::get(research::uri(url)?), cancel)?;
    if !res.success() {
        let reason = reqwest::StatusCode::from_u16(res.status).ok().and_then(|s| s.canonical_reason()).unwrap_or("");
        return Err(Error::http(format!("Response status code does not indicate success: {} ({reason}).", res.status)));
    }
    Ok(res.text())
}

/// Reads one story from a page by hand (`Wire.Extract`).
pub fn extract(url: &str, cancel: &Cancel) -> Result<String> {
    let body = readable(&get_string(Desk::web_url(url)?.as_str(), cancel)?);
    if text::len16(&body) < 50 {
        return Err(Error::InvalidData("This page has no readable article text.".into()));
    }
    Ok(body)
}

/// Reads every enabled source into the desk. Returns how many new stories were stored.
pub fn refresh(desk: &Desk, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<usize> {
    refresh_only(desk, progress, cancel, None)
}

/// Reads the enabled sources, by kind (`sources.md` 4.7); `only`, when given, limits it to those
/// source ids. Documents are skipped; records and searches go through the research client;
/// watched pages are compared with what was seen last time.
pub fn refresh_only(desk: &Desk, progress: &dyn Fn(&str), cancel: &Cancel, only: Option<&[i64]>) -> Result<usize> {
    let mut count = 0;
    let mut ok = 0;
    let mut errors: Vec<String> = Vec::new();
    for feed in desk.feeds()?.into_iter().filter(|f| f.enabled && f.kind != "doc" && only.is_none_or(|o| o.contains(&f.id))) {
        cancel.check()?;
        progress(&format!("Reading {}", Desk::web_url(&feed.url)?.host_str().unwrap_or("")));
        if feed.kind == "watch" {
            match watch(desk, &feed, cancel) {
                Ok(n) => {
                    count += n;
                    ok += 1;
                    desk.feed_ok(feed.id)?;
                }
                Err(e) if !cancel.is_cancelled() => {
                    desk.feed_status(feed.id, &e.to_string())?;
                    desk.feed_failed(feed.id)?;
                    errors.push(e.to_string());
                }
                Err(e) => return Err(e),
            }
            continue;
        }
        let attempt = (|| -> Result<usize> {
            let xml = if feed.kind == "records" || feed.kind == "search" { crate::sources::fetch(&feed.url, cancel)?.text } else { get_string(&feed.url, cancel)? };
            let rows = parse(&xml, &feed.url)?;
            let mut added = 0;
            for a in rows {
                if desk.add_article_from(&a.title, &a.url, &a.body, &a.date, feed.id, &a.links)? {
                    added += 1;
                }
            }
            Ok(added)
        })();
        match attempt {
            Ok(added) => {
                count += added;
                ok += 1;
                desk.feed_status(feed.id, &format!("{} · {added} new", research::short_time(chrono::Local::now())))?;
                desk.feed_ok(feed.id)?;
            }
            Err(e) if !cancel.is_cancelled() => {
                desk.feed_status(feed.id, &e.to_string())?;
                desk.feed_failed(feed.id)?;
                errors.push(e.to_string());
            }
            Err(e) => return Err(e),
        }
    }
    find_moves(desk, cancel, only)?;
    if ok == 0 && !errors.is_empty() {
        return Err(Error::Io(std::io::Error::other(format!("Feed refresh failed. {}", errors[0]))));
    }
    Ok(count)
}

/// After a refresh, a feed that has failed three times in a row is looked for again on its site
/// (`scores.md` 1.4): enabled feeds only (only the given ones when the refresh had a set), at
/// most three searches, in feed id order; errors are ignored.
fn find_moves(desk: &Desk, cancel: &Cancel, only: Option<&[i64]>) -> Result<()> {
    let failing: Vec<crate::desk::Feed> = desk
        .feeds()?
        .into_iter()
        .filter(|f| f.enabled && f.kind == "feed" && f.fails >= 3 && f.moved.is_empty() && only.is_none_or(|o| o.contains(&f.id)))
        .take(3)
        .collect();
    if failing.is_empty() {
        return Ok(());
    }
    let view = crate::sources::DeskView::of(desk)?;
    let bare = |u: &str| text::lower(u.trim_end_matches('/'));
    for f in failing {
        cancel.check()?;
        let site = match f.meta.get("site").filter(|s| !s.trim().is_empty()) {
            Some(s) => s.clone(),
            None => match url::Url::parse(&f.url) {
                Ok(u) => format!("{}://{}/", u.scheme(), u.host_str().map(|h| match u.port() {
                    Some(p) => format!("{h}:{p}"),
                    None => h.to_string(),
                }).unwrap_or_default()),
                Err(_) => continue,
            },
        };
        let host = url::Url::parse(&site).ok().and_then(|u| u.host_str().map(str::to_string));
        let others = view.others(host.as_deref());
        match crate::sources::discover(&site, &others, false, &|_| {}, cancel, "") {
            Ok(found) => {
                if let Some(c) = found.iter().find(|c| c.state == "proposed" && bare(&c.url) != bare(&f.url)) {
                    desk.feed_moved(f.id, &c.url)?;
                }
            }
            Err(_) if cancel.is_cancelled() => return Err(Error::Cancelled),
            Err(_) => {}
        }
    }
    Ok(())
}

/// A watched page: what is new on it since last time becomes a story (`sources.md` 4.7).
fn watch(desk: &Desk, feed: &crate::desk::Feed, cancel: &Cancel) -> Result<usize> {
    let body = research::open(&feed.url, cancel)?.body;
    let time = research::short_time(chrono::Local::now());
    if feed.seen.is_empty() {
        desk.watch_seen(feed.id, &body)?;
        desk.feed_status(feed.id, &format!("Watching since {time}"))?;
        return Ok(0);
    }
    let cut = text::left16(&body, 18000);
    let lines = crate::sources::changed(&feed.seen, &cut);
    if cut != feed.seen {
        desk.watch_seen(feed.id, &cut)?;
    }
    if lines.is_empty() {
        desk.feed_status(feed.id, &format!("{time} · nothing new"))?;
        return Ok(0);
    }
    let now = chrono::Utc::now();
    let added = desk.add_article_from(
        &format!("{}: {}", Desk::source_name(feed), crate::sources::short(&lines[0], 90)),
        &change_url(&feed.url, now),
        &text::left16(&lines.join("\n"), 18000),
        &crate::iso(now),
        feed.id,
        "",
    )?;
    desk.feed_status(feed.id, &format!("{time} · changed"))?;
    Ok(if added { 1 } else { 0 })
}

/// The page address with `rsn-change={yyyyMMddHHmm UTC}` added, so each change is its own story.
pub fn change_url(url: &str, utc: chrono::DateTime<chrono::Utc>) -> String {
    let has_query = url::Url::parse(url).map(|u| u.query().is_some_and(|q| !q.is_empty())).unwrap_or(false);
    format!("{url}{}rsn-change={}", if has_query { "&" } else { "?" }, utc.format("%Y%m%d%H%M"))
}

/// Parses an RSS 0.9x/2.0, RSS 1.0 (RDF) or Atom feed into stories (ids 0).
pub fn parse(xml: &str, feed: &str) -> Result<Vec<Article>> {
    if text::len16(xml) > 3_000_000 {
        return Err(Error::InvalidData("The XML document exceeds the maximum number of characters.".into()));
    }
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(xml, options).map_err(|e| Error::Other(e.to_string()))?;
    let root = doc.root_element();
    if !matches!(root.tag_name().name(), "rss" | "feed" | "RDF") {
        return Err(Error::InvalidData("Expected an RSS or Atom feed.".into()));
    }
    let base = url::Url::parse(feed).map_err(|_| Error::Other(format!("Invalid URI: {feed}")))?;
    let mut result = Vec::new();
    let items = root.descendants().filter(|n| n.is_element() && matches!(n.tag_name().name(), "item" | "entry")).take(60);
    for item in items {
        let value = |n: roxmltree::Node| n.descendants().filter(|d| d.is_text()).map(|d| d.text().unwrap_or("")).collect::<String>();
        let field = |keys: &[&str]| -> String {
            keys.iter()
                .filter_map(|k| item.children().find(|c| c.is_element() && c.tag_name().name() == *k).map(value))
                .find(|x| !x.trim().is_empty())
                .unwrap_or_default()
        };
        let link = item.children().find(|c| {
            c.is_element() && c.tag_name().name() == "link" && c.attribute("rel").is_none_or(|r| r == "alternate")
        });
        let Some(link) = link else { continue };
        let target = link.attribute("href").map(str::to_string).unwrap_or_else(|| value(link));
        let Ok(url) = base.join(&target) else { continue };
        if !(url.scheme() == "http" || url.scheme() == "https") {
            continue;
        }
        let title = plain(&field(&["title"]));
        if title.is_empty() {
            continue;
        }
        let html = field(&["encoded", "content", "description", "summary"]);
        let found = links(&html, url.as_str());
        let body = plain(&html);
        let date = research::parse_date_offset(&field(&["pubDate", "published", "updated", "date"])).unwrap_or_else(chrono::Utc::now);
        let mut a = Article::new(0, &title, url.as_str(), &text::left16(&body, 18000), &crate::iso(date));
        a.links = found.join("\n");
        result.push(a);
    }
    Ok(result)
}

/// The outbound links of a wire item's HTML (`scores.md` 1.2): every `<a href>`, resolved
/// against the item's address, http(s) only, on another host than the item's (`www.` aside),
/// without fragment, once each, at most 20, in order.
pub fn links(html: &str, item_url: &str) -> Vec<String> {
    let Ok(base) = url::Url::parse(item_url) else { return Vec::new() };
    let bare = |h: &str| -> String {
        let l = text::lower(h);
        l.strip_prefix("www.").map(str::to_string).unwrap_or(l)
    };
    let own = bare(base.host_str().unwrap_or(""));
    let mut out: Vec<String> = Vec::new();
    for c in text::re!(r#"(?is)<a\b[^>]*?\bhref\s*=\s*(?:"([^"]*)"|'([^']*)')"#).captures_iter(html) {
        let raw = c.get(1).or_else(|| c.get(2)).map(|m| m.as_str()).unwrap_or("");
        let target = text::html_decode(raw.trim());
        let Ok(mut u) = base.join(&target) else { continue };
        if !(u.scheme() == "http" || u.scheme() == "https") {
            continue;
        }
        let Some(host) = u.host_str() else { continue };
        if bare(host) == own {
            continue;
        }
        u.set_fragment(None);
        let s = u.to_string();
        if !out.contains(&s) {
            out.push(s);
            if out.len() == 20 {
                break;
            }
        }
    }
    out
}

/// `DateTime.TryParse` as the index reads dates (UTC, invariant, assume universal); `None`
/// when it does not parse.
pub fn parse_when(date: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
    let v = date.trim();
    if let Ok(d) = DateTime::parse_from_rfc3339(v) {
        return Some(d.with_timezone(&Utc));
    }
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(n) = NaiveDateTime::parse_from_str(v, f) {
            return Some(Utc.from_utc_datetime(&n));
        }
    }
    for f in ["%Y-%m-%d", "%Y/%m/%d", "%m/%d/%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(v, f) {
            return Some(Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap_or_default()));
        }
    }
    if let Ok(d) = DateTime::parse_from_rfc2822(v) {
        return Some(d.with_timezone(&Utc));
    }
    None
}

// ---- The index ----------------------------------------------------------------------------

/// A story several publishers share.
#[derive(Clone, Debug, PartialEq)]
pub struct Lead {
    pub anchor: String,
    pub sources: Vec<Article>,
    pub score: f64,
}

impl Lead {
    /// How many different publishers carry it.
    pub fn publishers(&self) -> usize {
        self.sources.iter().map(Article::domain).collect::<HashSet<_>>().len()
    }
}

/// Keyword search: title words count four times, body words once (`Index.Search`).
pub fn search(rows: &[Article], q: &str, limit: usize) -> Vec<Article> {
    let wanted = text::term_set(q);
    let mut scored: Vec<(&Article, usize)> = rows
        .iter()
        .map(|a| {
            let t = text::terms(&a.title).iter().filter(|x| wanted.contains(*x)).count();
            let b = text::terms(&a.body).iter().filter(|x| wanted.contains(*x)).count();
            (a, t * 4 + b)
        })
        .filter(|p| wanted.is_empty() || p.1 > 0)
        .collect();
    scored.sort_by(|x, y| y.1.cmp(&x.1).then_with(|| y.0.date.cmp(&x.0.date)));
    scored.into_iter().take(limit).map(|p| p.0.clone()).collect()
}

/// `DateTime.TryParse(date, Invariant, AdjustToUniversal | AssumeUniversal)`, else 1970.
fn when(date: &str) -> chrono::DateTime<chrono::Utc> {
    parse_when(date).unwrap_or(chrono::DateTime::<chrono::Utc>::UNIX_EPOCH)
}

/// Clusters recent headlines by TF-IDF similarity across publishers (`Index.Leads`).
pub fn leads(rows: &[Article]) -> Vec<Lead> {
    struct Row<'a> {
        article: &'a Article,
        terms: Vec<String>,
        set: HashSet<String>,
        time: chrono::DateTime<chrono::Utc>,
    }
    let corpus: Vec<Row> = rows
        .iter()
        .take(500)
        .map(|a| {
            let t = text::terms(&a.title);
            Row { article: a, set: t.iter().cloned().collect(), terms: t, time: when(&a.date) }
        })
        .filter(|r| r.terms.len() > 1)
        .collect();
    if corpus.len() < 2 {
        return Vec::new();
    }
    let mut df: HashMap<&str, usize> = HashMap::new();
    for r in &corpus {
        for t in &r.terms {
            *df.entry(t.as_str()).or_insert(0) += 1;
        }
    }
    let n = corpus.len() as f64;
    let idf = |t: &str| (1.0 + n / df[t] as f64).ln();
    let norms: Vec<f64> = corpus.iter().map(|r| r.terms.iter().map(|t| idf(t) * idf(t)).sum::<f64>().sqrt()).collect();
    let mut postings: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, r) in corpus.iter().enumerate() {
        for t in r.terms.iter().filter(|t| df[t.as_str()] > 1) {
            postings.entry(t.as_str()).or_default().push(i);
        }
    }
    let newest = corpus.iter().map(|r| r.time).max().unwrap_or_default();
    let mut candidates: Vec<Lead> = Vec::new();
    for i in 0..corpus.len() {
        let mut order: Vec<usize> = Vec::new();
        let mut shared: HashMap<usize, (usize, f64)> = HashMap::new();
        for t in corpus[i].terms.iter().filter(|t| df[t.as_str()] > 1) {
            for &j in &postings[t.as_str()] {
                if j != i {
                    let e = shared.entry(j).or_insert_with(|| {
                        order.push(j);
                        (0, 0.0)
                    });
                    e.0 += 1;
                    e.1 += idf(t) * idf(t);
                }
            }
        }
        let mut members: Vec<(usize, f64)> = order
            .iter()
            .map(|&j| (j, shared[&j].0, shared[&j].1 / (norms[i] * norms[j])))
            .filter(|&(j, count, sim)| count >= 2 && sim >= 0.22 && ((corpus[j].time - corpus[i].time).num_milliseconds() as f64 / 86_400_000.0).abs() <= 14.0)
            .map(|(j, _, sim)| (j, sim))
            .collect();
        members.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let mut sources: Vec<Article> = Vec::new();
        for a in std::iter::once(corpus[i].article).chain(members.iter().map(|m| corpus[m.0].article)) {
            let key = text::upper(&a.title);
            if !sources.iter().any(|s| text::upper(&s.title) == key) {
                sources.push(a.clone());
            }
        }
        let publishers = sources.iter().map(Article::domain).collect::<HashSet<_>>().len();
        if publishers < 2 {
            continue;
        }
        let have = |t: &str| members.iter().filter(|m| corpus[m.0].set.contains(t)).count();
        let mut anchor: Vec<&String> = corpus[i].terms.iter().filter(|t| have(t) > 0).collect();
        anchor.sort_by(|a, b| (idf(b) * have(b) as f64).partial_cmp(&(idf(a) * have(a) as f64)).unwrap_or(std::cmp::Ordering::Equal));
        let age = (newest - corpus[i].time).num_milliseconds() as f64 / 86_400_000.0;
        let mean = members.iter().map(|m| m.1).sum::<f64>() / members.len() as f64;
        let score = mean * (1.0 + publishers as f64).log2() * (1.0 + 0.5 * (-age / 3.0).exp());
        candidates.push(Lead { anchor: anchor.into_iter().take(4).cloned().collect::<Vec<_>>().join(" "), sources, score });
    }
    candidates.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    let mut result: Vec<Lead> = Vec::new();
    for lead in candidates {
        let ids: HashSet<i64> = lead.sources.iter().map(|a| a.id).collect();
        if result.iter().any(|r| r.sources.iter().filter(|a| ids.contains(&a.id)).count() * 2 >= ids.len()) {
            continue;
        }
        result.push(lead);
        if result.len() == 16 {
            break;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feeds() {
        let rows = parse("<rss><channel><item><title>A &amp; B title</title><link>https://g.example/x#y</link><description>Body</description><pubDate>Tue, 03 Jun 2008 11:05:30 GMT</pubDate></item></channel></rss>", "https://g.example/rss").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "A & B title");
        assert_eq!(rows[0].date, "2008-06-03T11:05:30.0000000Z");
        let atom = parse(r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><title>T</title><link rel="self" href="/no"/><link href="/yes"/></entry></feed>"#, "https://j.example/atom").unwrap();
        assert_eq!(atom[0].url, "https://j.example/yes");
        assert!(parse("<html/>", "https://x.example/").is_err());
    }
}
