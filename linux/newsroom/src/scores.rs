//! Track records, alerts, research tiles and sources that find sources (`shared/spec/scores.md`;
//! `windows/Newsroom/Scores.cs`). Everything here works from what the desk already holds:
//! nothing is sent anywhere to score a source.

use crate::desk::{Article, Feed};
use crate::sources::{self, Candidate, Followed};
use crate::text;
use chrono::{DateTime, Datelike, Duration, Utc};
use std::collections::{HashMap, HashSet};

type Utc_ = DateTime<Utc>;


// ---- Research calls (1.5) -------------------------------------------------------------------

/// One research tool call the investigator made.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub tool: String,
    /// UTC "O".
    pub at: String,
    pub ok: bool,
    /// `''`, `limit`, `check` or `down`.
    pub note: String,
    pub run: i64,
}

impl Call {
    pub fn new(tool: &str, at: Utc_, ok: bool, note: &str, run: i64) -> Call {
        Call { tool: tool.into(), at: crate::iso(at), ok, note: note.into(), run }
    }
}

/// What a failed call's message says about it: `limit`, `check` or `down`.
pub fn note(message: &str) -> &'static str {
    let m = text::lower(message);
    if m.contains("asked us to slow down") || m.contains("answered 429") {
        "limit"
    } else if m.contains("human check") {
        "check"
    } else {
        "down"
    }
}

// ---- 2. Track records -----------------------------------------------------------------------

/// A share of non-copies and how many articles it was taken over.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Share {
    pub share: f64,
    pub count: usize,
}

impl Share {
    fn of(own: usize, count: usize) -> Share {
        Share { share: if count == 0 { 0.0 } else { own as f64 / count as f64 }, count }
    }
}

/// A feed's track record (2).
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub feed: i64,
    pub stories: usize,
    pub today: usize,
    pub own: f64,
    /// The last 12 calendar months, oldest first: the own share, or −1 when it had none.
    pub months: Vec<f64>,
    pub first: usize,
    pub held: usize,
    pub copied_from: i64,
    pub recent: Share,
    pub before: Share,
    pub month: Share,
}

impl Record {
    pub fn new(feed: i64) -> Record {
        Record {
            feed,
            stories: 0,
            today: 0,
            own: 0.0,
            months: vec![-1.0; 12],
            first: 0,
            held: 0,
            copied_from: 0,
            recent: Share::default(),
            before: Share::default(),
            month: Share::default(),
        }
    }
}

/// `DateTime.TryParse` as the index reads dates.
fn parse(date: &str) -> Option<Utc_> {
    if date.trim().is_empty() { None } else { crate::wire::parse_when(date) }
}

struct Item<'a> {
    article: &'a Article,
    date: Utc_,
    /// Term ids, in the global order (rarest first) when the title is long enough.
    terms: Vec<usize>,
    /// The index (in date order) of the article it copies.
    source: Option<usize>,
    /// The index of the story's first article.
    story: usize,
}

/// `Math.Round` (half to even).
fn round(x: f64) -> f64 {
    x.round_ties_even()
}

/// The track records of `feeds` (2), in feed id order. Copies are found with an inverted index
/// of rare title terms (prefix filtering), so the cost stays near linear in the articles.
pub fn records(feeds: &[Feed], articles: &[Article], now: Utc_) -> Vec<Record> {
    let start = now - Duration::days(400);
    let mut items: Vec<Item> = articles
        .iter()
        .filter(|a| a.feed != 0)
        .filter_map(|a| parse(&a.date).filter(|d| *d >= start).map(|d| (a, d)))
        .map(|(a, d)| Item { article: a, date: d, terms: Vec::new(), source: None, story: 0 })
        .collect();
    items.sort_by(|a, b| a.date.cmp(&b.date).then(a.article.id.cmp(&b.article.id)));

    // Terms: ids, document frequency, then a global order (rarest first, then the term).
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut names: Vec<String> = Vec::new();
    let mut raw: Vec<Vec<usize>> = Vec::with_capacity(items.len());
    for it in &items {
        let t = text::terms(&it.article.title);
        if t.len() < 3 {
            raw.push(Vec::new());
            continue;
        }
        raw.push(
            t.into_iter()
                .map(|w| {
                    let n = names.len();
                    *ids.entry(w.clone()).or_insert_with(|| {
                        names.push(w);
                        n
                    })
                })
                .collect(),
        );
    }
    let mut df = vec![0usize; names.len()];
    for r in &raw {
        for &t in r {
            df[t] += 1;
        }
    }
    let mut order: Vec<usize> = (0..names.len()).collect();
    order.sort_by(|&a, &b| df[a].cmp(&df[b]).then(names[a].cmp(&names[b])));
    let mut rank = vec![0usize; names.len()];
    for (i, &t) in order.iter().enumerate() {
        rank[t] = i;
    }
    for (it, r) in items.iter_mut().zip(raw) {
        let mut v: Vec<usize> = r.into_iter().map(|t| rank[t]).collect();
        v.sort_unstable();
        it.terms = v;
    }

    // Copies, in date order: the earliest non-copy from another feed with Jaccard >= 0.6.
    let prefix = |n: usize| (n - (3 * n) / 5 + 1).min(n);
    let overlap = |a: &[usize], b: &[usize]| {
        let (mut i, mut j, mut n) = (0, 0, 0);
        while i < a.len() && j < b.len() {
            match a[i].cmp(&b[j]) {
                std::cmp::Ordering::Less => i += 1,
                std::cmp::Ordering::Greater => j += 1,
                std::cmp::Ordering::Equal => {
                    n += 1;
                    i += 1;
                    j += 1;
                }
            }
        }
        n
    };
    let mut index: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..items.len() {
        let n = items[i].terms.len();
        if n == 0 {
            items[i].story = i;
            continue;
        }
        let mut best: Option<usize> = None;
        let mut tried: HashSet<usize> = HashSet::new();
        for t in &items[i].terms[..prefix(n)] {
            let Some(list) = index.get(t) else { continue };
            for &j in list {
                if best.is_some_and(|b| j >= b) || !tried.insert(j) {
                    continue;
                }
                let b = &items[j];
                if b.article.feed == items[i].article.feed {
                    continue;
                }
                let m = b.terms.len();
                // Jaccard >= 0.6 needs 5·shared >= 3·union; sizes too far apart cannot reach it.
                if 5 * n.min(m) < 3 * n.max(m) {
                    continue;
                }
                let shared = overlap(&items[i].terms, &b.terms);
                if 5 * shared >= 3 * (n + m - shared) {
                    best = Some(j);
                }
            }
        }
        match best {
            Some(j) => {
                items[i].source = Some(j);
                items[i].story = items[j].story;
            }
            None => {
                items[i].story = i;
                for &t in &items[i].terms[..prefix(n)] {
                    index.entry(t).or_default().push(i);
                }
            }
        }
    }

    // Stories: publishers, and whether each was confirmed within 14 days.
    let kind: HashMap<i64, &str> = feeds.iter().map(|f| (f.id, f.kind.as_str())).collect();
    let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        members.entry(it.story).or_default().push(i);
    }
    let mut started: HashMap<i64, (usize, usize)> = HashMap::new();
    for (&first, list) in &members {
        let publishers: HashSet<i64> = list.iter().map(|&i| items[i].article.feed).collect();
        if publishers.len() < 2 {
            continue;
        }
        let until = items[first].date + Duration::days(14);
        let early: Vec<usize> = list.iter().copied().filter(|&i| items[i].date <= until).collect();
        let feeds_early: HashSet<i64> = early.iter().map(|&i| items[i].article.feed).collect();
        let confirmed = feeds_early.len() >= 3 || early.iter().any(|&i| kind.get(&items[i].article.feed) == Some(&"records"));
        let e = started.entry(items[first].article.feed).or_default();
        e.0 += 1;
        if confirmed {
            e.1 += 1;
        }
    }

    let month_key = |d: Utc_| d.year() as i64 * 12 + d.month0() as i64;
    let this_month = month_key(now);
    let day = |n: i64| now - Duration::days(n);
    let mut by_feed: HashMap<i64, Vec<usize>> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        by_feed.entry(it.article.feed).or_default().push(i);
    }
    let mut out: Vec<Record> = Vec::new();
    let mut sorted: Vec<&Feed> = feeds.iter().collect();
    sorted.sort_by_key(|f| f.id);
    for f in sorted {
        let mut r = Record::new(f.id);
        let mine = by_feed.get(&f.id).cloned().unwrap_or_default();
        r.stories = mine.len();
        r.today = mine.iter().filter(|&&i| parse(&items[i].article.seen).is_some_and(|s| s >= day(1))).count();
        let own_of = |list: &mut dyn Iterator<Item = usize>| {
            let (mut own, mut all) = (0, 0);
            for i in list {
                all += 1;
                if items[i].source.is_none() {
                    own += 1;
                }
            }
            Share::of(own, all)
        };
        r.own = own_of(&mut mine.iter().copied()).share;
        for (m, cell) in r.months.iter_mut().enumerate() {
            let key = this_month - 11 + m as i64;
            let s = own_of(&mut mine.iter().copied().filter(|&i| month_key(items[i].date) == key));
            *cell = if s.count == 0 { -1.0 } else { s.share };
        }
        let (first, held) = started.get(&f.id).copied().unwrap_or_default();
        r.first = first;
        r.held = held;
        let mut sources_of: HashMap<i64, usize> = HashMap::new();
        for &i in mine.iter().filter(|&&i| items[i].date >= day(30)) {
            if let Some(j) = items[i].source {
                *sources_of.entry(items[j].article.feed).or_default() += 1;
            }
        }
        r.copied_from = sources_of.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map(|(k, _)| *k).unwrap_or(0);
        r.recent = own_of(&mut mine.iter().copied().filter(|&i| items[i].date >= day(21)));
        r.before = own_of(&mut mine.iter().copied().filter(|&i| items[i].date >= day(111) && items[i].date < day(21)));
        r.month = own_of(&mut mine.iter().copied().filter(|&i| items[i].date >= day(30)));
        out.push(r);
    }
    out
}

/// A record's rank: `Held / First` from 3 scoops, else `Own × 0.8` from 10 stories, else −1.
pub fn rank(r: &Record) -> f64 {
    if r.first >= 3 {
        r.held as f64 / r.first as f64
    } else if r.stories >= 10 {
        r.own * 0.8
    } else {
        -1.0
    }
}

/// The word for a month cell's share.
pub fn bucket(share: f64) -> &'static str {
    if share < 0.0 {
        "empty"
    } else if share < 0.15 {
        "none"
    } else if share < 0.4 {
        "little"
    } else if share < 0.65 {
        "some"
    } else if share < 0.85 {
        "most"
    } else {
        "nearly all"
    }
}

/// The local time `utc + offset` as `HH:mm` on the day of `now`, else `d MMM HH:mm`.
pub fn when(utc: Utc_, now: Utc_, offset: Duration) -> String {
    let local = (utc + offset).naive_utc();
    if local.date() == (now + offset).naive_utc().date() { local.format("%H:%M").to_string() } else { local.format("%-d %b %H:%M").to_string() }
}

// ---- 3. Alerts ------------------------------------------------------------------------------

/// Something noticed about a source.
#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    /// `changed`, `failing`, `quiet`, `copies` or `right`.
    pub kind: String,
    pub key: String,
    pub feed: i64,
    pub title: String,
    pub detail: String,
    pub action: String,
}

impl Alert {
    /// The heading a card shows for its kind.
    pub fn heading(&self) -> &'static str {
        heading(&self.kind)
    }
}

pub fn heading(kind: &str) -> &'static str {
    match kind {
        "changed" => "Changed hands",
        "failing" => "Not answering",
        "quiet" => "Went quiet",
        "copies" => "Adds nothing new",
        _ => "Proved right",
    }
}

/// A subject that went quiet (3.1).
#[derive(Clone, Debug, PartialEq)]
pub struct Quiet {
    pub term: String,
    pub days: i64,
    pub sources: usize,
    pub weeks: usize,
    pub last: Utc_,
}

fn bare_host(h: &str) -> String {
    let l = text::lower(h);
    l.strip_prefix("www.").map(str::to_string).unwrap_or(l)
}

/// Terms that were in the news most weeks from several sources and then not at all (3.1).
pub fn quiet(articles: &[Article], now: Utc_) -> Vec<Quiet> {
    let start = now - Duration::days(9 * 7 + 9);
    let recent = now - Duration::days(9);
    struct Seen {
        weeks: HashSet<i64>,
        sources: HashSet<String>,
        last: Option<Utc_>,
        lately: bool,
    }
    let mut terms: HashMap<String, Seen> = HashMap::new();
    for a in articles {
        let Some(d) = parse(&a.date) else { continue };
        if d < start || d > now {
            continue;
        }
        let source = if a.feed != 0 { format!("f{}", a.feed) } else { format!("d{}", a.domain()) };
        // Week w covers (now − 9 days − 7(w+1) days, now − 9 days − 7w days].
        let week = if d > recent { -1 } else { (recent - d).num_milliseconds() / (7 * 86_400_000) };
        for t in text::terms(&a.title) {
            if t.chars().count() < 4 || t.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let e = terms.entry(t).or_insert_with(|| Seen { weeks: HashSet::new(), sources: HashSet::new(), last: None, lately: false });
            if e.last.is_none_or(|l| d > l) {
                e.last = Some(d);
            }
            if week < 0 {
                e.lately = true;
            } else if week < 8 {
                e.weeks.insert(week);
                e.sources.insert(source.clone());
            }
        }
    }
    let mut out: Vec<Quiet> = terms
        .into_iter()
        .filter(|(_, s)| !s.lately && s.weeks.len() >= 6 && s.sources.len() >= 3)
        .map(|(term, s)| {
            let last = s.last.unwrap_or(now);
            Quiet { term, days: (now - last).num_days(), sources: s.sources.len(), weeks: s.weeks.len(), last }
        })
        .collect();
    out.sort_by(|a, b| b.sources.cmp(&a.sources).then(b.weeks.cmp(&a.weeks)).then(a.term.cmp(&b.term)));
    out.truncate(5);
    out
}

/// The alerts about the enabled sources (3), in kind order, each feed at most once; the
/// dismissed keys are left out.
pub fn alerts(feeds: &[Feed], records: &[Record], articles: &[Article], now: Utc_, offset: Duration, dismissed: &HashSet<String>) -> Vec<Alert> {
    let by_id: HashMap<i64, &Feed> = feeds.iter().map(|f| (f.id, f)).collect();
    let name = |id: i64| by_id.get(&id).map(|f| sources::source_name(f)).unwrap_or_default();
    let enabled = |id: i64| by_id.get(&id).is_some_and(|f| f.enabled);
    let is_feed = |id: i64| by_id.get(&id).is_some_and(|f| f.kind == "feed");
    let month = now.format("%Y-%m").to_string();
    let pct = |x: f64| round(x * 100.0);
    let mut out: Vec<Alert> = Vec::new();
    let mut used: HashSet<i64> = HashSet::new();
    let mut push = |a: Alert, out: &mut Vec<Alert>| {
        if a.feed != 0 && !used.insert(a.feed) {
            return;
        }
        out.push(a);
    };
    let mut recs: Vec<&Record> = records.iter().collect();
    recs.sort_by_key(|r| r.feed);
    // 1. Changed hands.
    for r in recs.iter().filter(|r| enabled(r.feed) && is_feed(r.feed)) {
        if r.before.count >= 10 && r.recent.count >= 10 && r.before.share >= 0.3 && r.recent.share <= r.before.share / 2.0 {
            let title = if r.copied_from != 0 { format!("{} now reads like {}", name(r.feed), name(r.copied_from)) } else { format!("{} now mostly repeats other sources", name(r.feed)) };
            push(
                Alert {
                    kind: "changed".into(),
                    key: format!("changed:{}:{month}", r.feed),
                    feed: r.feed,
                    title,
                    detail: format!("Own reporting fell from {}% to {}% in three weeks.", pct(r.before.share), pct(r.recent.share)),
                    action: "Pause it".into(),
                },
                &mut out,
            );
        }
    }
    // 2. Not answering.
    let mut sorted: Vec<&Feed> = feeds.iter().filter(|f| f.enabled && f.fails >= 3).collect();
    sorted.sort_by_key(|f| f.id);
    for f in sorted {
        let since = parse(&f.since).map(|s| when(s, now, offset)).unwrap_or_else(|| f.since.clone());
        let (detail, action) = if !f.moved.is_empty() {
            let place = match (url::Url::parse(&f.moved), url::Url::parse(&f.url)) {
                (Ok(m), Ok(u)) if m.host_str().map(text::lower) == u.host_str().map(text::lower) => {
                    format!("{}{}", m.path(), m.query().map(|q| format!("?{q}")).unwrap_or_default())
                }
                _ => f.moved.clone(),
            };
            (format!("Moved to {place}"), "Follow the move")
        } else {
            (f.status.clone(), "Pause it")
        };
        push(
            Alert {
                kind: "failing".into(),
                key: format!("failing:{}:{}", f.id, f.since),
                feed: f.id,
                title: format!("{}, since {since}", sources::source_name(f)),
                detail,
                action: action.into(),
            },
            &mut out,
        );
    }
    // 3. Went quiet.
    if let Some(q) = quiet(articles, now).into_iter().next() {
        push(
            Alert {
                kind: "quiet".into(),
                key: format!("quiet:{}:{}", q.term, q.last.format("%Y-%m-%d")),
                feed: 0,
                title: format!("Nobody has mentioned \u{201C}{}\u{201D} in {} days", q.term, q.days),
                detail: format!("{} sources covered it most weeks before.", q.sources),
                action: "Open as a lead".into(),
            },
            &mut out,
        );
    }
    // 4. Adds nothing new.
    for r in recs.iter().filter(|r| enabled(r.feed) && is_feed(r.feed)) {
        if r.month.count >= 20 && r.month.share <= 0.1 {
            let share = pct(1.0 - r.month.share);
            let detail = if r.copied_from != 0 { format!("{share}% copies of {}", name(r.copied_from)) } else { format!("{share}% copies") };
            push(
                Alert {
                    kind: "copies".into(),
                    key: format!("copies:{}:{month}", r.feed),
                    feed: r.feed,
                    title: format!("{} adds nothing new", name(r.feed)),
                    detail,
                    action: "Pause it".into(),
                },
                &mut out,
            );
        }
    }
    // 5. Proved right: among feeds not already alerted, only the one with the most held up.
    let alerted: HashSet<i64> = out.iter().map(|a| a.feed).filter(|f| *f != 0).collect();
    let right = recs
        .iter()
        .filter(|r| enabled(r.feed) && !alerted.contains(&r.feed) && r.first >= 5 && r.held as f64 / r.first as f64 >= 0.8)
        .max_by(|a, b| a.held.cmp(&b.held).then(b.feed.cmp(&a.feed)));
    if let Some(r) = right {
        push(
            Alert {
                kind: "right".into(),
                key: format!("right:{}:{month}", r.feed),
                feed: r.feed,
                title: format!("{}: {} of {} scoops held up", name(r.feed), r.held, r.first),
                detail: format!("When it reports something first, others and the record agree {}% of the time.", pct(r.held as f64 / r.first as f64)),
                action: "See them".into(),
            },
            &mut out,
        );
    }
    out.retain(|a| !dismissed.contains(&a.key));
    out
}

/// The alerts worth looking at: every kind but `right`.
pub fn to_look_at(alerts: &[Alert]) -> usize {
    alerts.iter().filter(|a| a.kind != "right").count()
}

// ---- 4.2 Research tiles ---------------------------------------------------------------------

/// The 18 research sources and the investigator tools that ask them.
pub const RESEARCH: [(&str, &[&str]); 18] = [
    ("Web search", &["web"]),
    ("Worldwide news", &["news"]),
    ("Federal spending", &["spending"]),
    ("Campaign donations", &["donations"]),
    ("Lobbying", &["lobbying"]),
    ("Company registries", &["companies"]),
    ("SEC filings", &["filings"]),
    ("Offshore leaks", &["offshore"]),
    ("Sanctions lists", &["sanctions"]),
    ("Nonprofit filings", &["nonprofits"]),
    ("Court opinions", &["courts"]),
    ("Federal rules", &["rules"]),
    ("DocumentCloud", &["documents"]),
    ("Internet Archive", &["archive", "history"]),
    ("Historic newspapers", &["history"]),
    ("Research papers", &["papers"]),
    ("LittleSis", &["ties"]),
    ("Wikidata", &["wiki", "profile"]),
];

/// How one research source is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct ResearchTile {
    pub name: String,
    /// `red`, `amber` or `green`.
    pub dot: String,
    pub line1: String,
    pub line2: String,
    /// True when line 2 is a link to the research keys.
    pub key: bool,
    pub week: usize,
}

fn times(n: usize) -> String {
    format!("{n} {}", if n == 1 { "time" } else { "times" })
}

/// The tools a research source's calls are recorded under.
pub fn tools_of(name: &str) -> &'static [&'static str] {
    RESEARCH.iter().find(|(n, _)| *n == name).map(|(_, t)| *t).unwrap_or(&[])
}

/// A tile for each of the 18 research sources (4.2), red first, then amber, then the busiest.
pub fn research(calls: &[Call], run_cases: &HashMap<i64, i64>, now: Utc_, offset: Duration) -> Vec<ResearchTile> {
    let week_ago = now - Duration::days(7);
    let mut dated: Vec<(Utc_, usize)> = calls.iter().enumerate().filter_map(|(i, c)| parse(&c.at).map(|d| (d, i))).collect();
    dated.sort();
    let mut out: Vec<ResearchTile> = RESEARCH
        .iter()
        .map(|(name, tools)| {
            let mine: Vec<(Utc_, &Call)> = dated.iter().filter(|(_, i)| tools.contains(&calls[*i].tool.as_str())).map(|(d, i)| (*d, &calls[*i])).collect();
            let week = mine.iter().filter(|(d, c)| c.ok && *d >= week_ago).count();
            let last3 = if mine.len() >= 3 { &mine[mine.len() - 3..] } else { &[][..] };
            let down = if !last3.is_empty() && last3.iter().all(|(_, c)| !c.ok && c.note == "down") { Some(last3[0].0) } else { None };
            let limited = mine.iter().filter(|(d, c)| !c.ok && (c.note == "limit" || c.note == "check") && *d >= week_ago).count();
            let case = mine.iter().filter(|(_, c)| c.ok).filter_map(|(_, c)| run_cases.get(&c.run).copied()).max().unwrap_or(0);
            let (dot, line1) = if let Some(d) = down {
                ("red", format!("Not answering since {}", when(d, now, offset)))
            } else if limited > 0 {
                ("amber", if *name == "Web search" { format!("Asked for a human check {}", times(limited)) } else { format!("Shared limit hit {}", times(limited)) })
            } else {
                (
                    "green",
                    match week {
                        0 => "No questions this week".to_string(),
                        1 => "1 answer this week".to_string(),
                        n => format!("{n} answers this week"),
                    },
                )
            };
            let key_link = match *name {
                "Web search" if limited > 0 => Some("Add a Brave key"),
                "Campaign donations" | "Court opinions" | "Federal rules" if limited > 0 => Some("Add a free key"),
                _ => None,
            };
            let (line2, key) = match key_link {
                Some(k) => (k.to_string(), true),
                None if case > 0 => (format!("In RSN-{case:03}"), false),
                None => ("Nothing in cases yet".to_string(), false),
            };
            ResearchTile { name: name.to_string(), dot: dot.into(), line1, line2, key, week }
        })
        .collect();
    let level = |d: &str| match d {
        "red" => 0,
        "amber" => 1,
        _ => 2,
    };
    out.sort_by(|a, b| level(&a.dot).cmp(&level(&b.dot)).then(b.week.cmp(&a.week)).then(text::lower(&a.name).cmp(&text::lower(&b.name))));
    out
}

// ---- 5. Sources your sources use -------------------------------------------------------------

/// Hosts that are platforms, not sources (with their subdomains).
pub const PLATFORMS: [&str; 20] = [
    "facebook.com",
    "twitter.com",
    "x.com",
    "instagram.com",
    "youtube.com",
    "youtu.be",
    "tiktok.com",
    "linkedin.com",
    "t.co",
    "bit.ly",
    "google.com",
    "apple.com",
    "amazon.com",
    "wikipedia.org",
    "reddit.com",
    "pinterest.com",
    "whatsapp.com",
    "threads.net",
    "bsky.app",
    "archive.org",
];

/// The platform hosts.
pub fn platforms() -> Vec<&'static str> {
    PLATFORMS.to_vec()
}

/// True when `host` is a platform or one of its subdomains.
pub fn is_platform(host: &str) -> bool {
    let h = text::lower(host);
    let h = h.trim_end_matches('.');
    platforms().iter().any(|p| h == *p || h.ends_with(&format!(".{p}")))
}

/// A host the desk's sources keep linking to.
#[derive(Clone, Debug, PartialEq)]
pub struct Cited {
    pub host: String,
    pub feeds: usize,
    pub links: usize,
    pub url: String,
}

/// The hosts at least three of the feeds linked to in the last 30 days (5), at most 8.
pub fn cited(feeds: &[Feed], articles: &[Article], now: Utc_) -> Vec<Cited> {
    let since = now - Duration::days(30);
    let followed = Followed::new(feeds.to_vec());
    struct Tally {
        feeds: HashSet<i64>,
        links: usize,
        urls: Vec<(String, usize)>,
    }
    let mut hosts: HashMap<String, Tally> = HashMap::new();
    let mut follows: HashMap<String, bool> = HashMap::new();
    for a in articles.iter().filter(|a| a.feed != 0 && !a.links.is_empty()) {
        let recent = parse(&a.seen).is_some_and(|d| d >= since) || parse(&a.date).is_some_and(|d| d >= since);
        if !recent {
            continue;
        }
        for link in a.links.split('\n').map(str::trim).filter(|l| !l.is_empty()) {
            let Ok(u) = url::Url::parse(link) else { continue };
            if !(u.scheme() == "http" || u.scheme() == "https") {
                continue;
            }
            let Some(h) = u.host_str() else { continue };
            let host = bare_host(h);
            if is_platform(&host) || *follows.entry(host.clone()).or_insert_with(|| followed.follows_host(&host)) {
                continue;
            }
            let t = hosts.entry(host).or_insert_with(|| Tally { feeds: HashSet::new(), links: 0, urls: Vec::new() });
            t.feeds.insert(a.feed);
            t.links += 1;
            // The scheme and authority of each link, counted.
            let root = format!("{}://{}{}/", u.scheme(), h, u.port().map(|p| format!(":{p}")).unwrap_or_default());
            match t.urls.iter_mut().find(|(x, _)| *x == root) {
                Some(e) => e.1 += 1,
                None => t.urls.push((root, 1)),
            }
        }
    }
    let mut out: Vec<Cited> = hosts
        .into_iter()
        .filter(|(_, t)| t.feeds.len() >= 3)
        .map(|(host, t)| {
            let mut best: Option<&(String, usize)> = None;
            for e in &t.urls {
                if best.is_none_or(|b| e.1 > b.1) {
                    best = Some(e);
                }
            }
            let url = best.map(|(root, _)| root.clone()).unwrap_or_default();
            Cited { host, feeds: t.feeds.len(), links: t.links, url }
        })
        .collect();
    out.sort_by(|a, b| b.feeds.cmp(&a.feeds).then(b.links.cmp(&a.links)).then(a.host.cmp(&b.host)));
    out.truncate(8);
    out
}

/// Why a cited host is proposed.
pub fn cited_why(c: &Cited) -> String {
    format!("cited {} times by {} of your sources", c.links, c.feeds)
}

// ---- 6. Cases leave sources behind ------------------------------------------------------------

/// The pages a case relied on that are worth watching (6): http(s), not a platform, not
/// already followed; one per host, at most 3, in source order.
pub fn case_pages(case_id: i64, read: &[Article], is_yours: &dyn Fn(&str) -> bool) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    let mut hosts: HashSet<String> = HashSet::new();
    for a in read {
        let Ok(u) = url::Url::parse(&a.url) else { continue };
        if !(u.scheme() == "http" || u.scheme() == "https") {
            continue;
        }
        let Some(h) = u.host_str() else { continue };
        let host = bare_host(h);
        if is_platform(&host) || is_yours(&a.url) || hosts.contains(&host) {
            continue;
        }
        hosts.insert(host.clone());
        let title = a.title.trim();
        let mut meta = sources::Meta::new();
        meta.insert("scope".into(), "watch".into());
        out.push(Candidate {
            url: a.url.clone(),
            kind: "watch".into(),
            name: if title.is_empty() { host } else { sources::short(title, 60) },
            detail: "watched for changes".into(),
            why: format!("RSN-{case_id:03} relied on it"),
            state: "proposed".into(),
            checked: true,
            meta,
            order: out.len(),
            ..Default::default()
        });
        if out.len() == 3 {
            break;
        }
    }
    out
}

/// A proposal saved in a setting (`cited`, `case-pages`): `{url, name, why, site, kind}`.
pub fn saved_rows(rows: &[Candidate]) -> serde_json::Value {
    serde_json::Value::Array(
        rows.iter()
            .map(|c| {
                serde_json::json!({
                    "url": c.url,
                    "name": c.name,
                    "why": c.why,
                    "site": c.meta.get("site").cloned().unwrap_or_default(),
                    "kind": c.kind,
                })
            })
            .collect(),
    )
}

/// The rows of a saved proposal, as proposed and checked candidates.
pub fn read_rows(value: &serde_json::Value) -> Vec<Candidate> {
    value
        .as_array()
        .map(|a| {
            a.iter()
                .enumerate()
                .map(|(i, r)| {
                    let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
                    let mut meta = sources::Meta::new();
                    if !s("site").is_empty() {
                        meta.insert("site".into(), s("site"));
                    }
                    let kind = if s("kind").is_empty() { "feed".to_string() } else { s("kind") };
                    if kind == "watch" {
                        meta.insert("scope".into(), "watch".into());
                    }
                    Candidate {
                        url: s("url"),
                        kind,
                        name: s("name"),
                        detail: if s("kind") == "watch" { "watched for changes".into() } else { String::new() },
                        why: s("why"),
                        state: "proposed".into(),
                        checked: true,
                        meta,
                        order: i,
                        ..Default::default()
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_and_notes() {
        assert_eq!(bucket(-1.0), "empty");
        assert_eq!(bucket(0.9), "nearly all");
        assert_eq!(note("api.example answered 429."), "limit");
        assert!(is_platform("m.youtube.com"));
        assert!(!is_platform("notyoutube.com"));
    }

    /// Records stay near linear: 60,000 articles with a shared vocabulary in well under a minute
    /// even unoptimised (prefix filtering keeps the candidate lists short).
    #[test]
    fn records_scale() {
        let now = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 6, 15, 12, 0, 0).unwrap();
        let words: Vec<String> = (0..4000).map(|i| format!("word{i:04}x")).collect();
        let feeds: Vec<Feed> = (1..=40).map(|i| Feed::new(i, &format!("https://f{i}.example/rss"), true, "Ready")).collect();
        let mut seed: u64 = 7;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize
        };
        let mut articles = Vec::new();
        for id in 0..60_000i64 {
            // A tenth repeat an earlier title from another feed.
            let title = if id > 10 && next() % 10 == 0 {
                let back: &Article = &articles[next() % articles.len()];
                back.title.clone()
            } else {
                (0..8).map(|_| words[next() % words.len()].as_str()).collect::<Vec<_>>().join(" ")
            };
            let mut a = Article::new(id, &title, &format!("https://x.example/{id}"), "", &crate::iso(now - Duration::minutes(id * 9)));
            a.feed = 1 + (next() % 40) as i64;
            articles.push(a);
        }
        let started = std::time::Instant::now();
        let r = records(&feeds, &articles, now);
        assert_eq!(r.len(), 40);
        assert!(r.iter().map(|x| x.stories).sum::<usize>() == 60_000);
        assert!(r.iter().any(|x| x.own < 1.0));
        assert!(started.elapsed().as_secs() < 60, "records took {:?}", started.elapsed());
    }
}
