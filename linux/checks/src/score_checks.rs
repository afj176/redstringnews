//! Checks 60.1–60.8 (`checks.md` §3e): track records, alerts, research tiles and sources that
//! find sources (`scores.md`), offline. Same names and order as the Windows runner.

use super::{Run, Stop, pass};
use chrono::{DateTime, Duration, TimeZone, Utc};
use newsroom::desk::{Article, Desk, Feed};
use newsroom::scores::{self, Call, Record, Share};
use newsroom::wire;
use std::collections::{HashMap, HashSet};

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 6, 15, 12, 0, 0).unwrap()
}

/// `A(id, feed, date, title)`.
fn a(id: i64, feed: i64, date: DateTime<Utc>, title: &str) -> Article {
    let mut x = Article::new(id, title, &format!("https://f{feed}.example/{id}"), "", &newsroom::iso(date));
    x.feed = feed;
    x
}

fn at(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text).map(|d| d.with_timezone(&Utc)).unwrap_or_default()
}

/// `F(id, kind, name)`.
fn f(id: i64, kind: &str, name: &str) -> Feed {
    let mut x = Feed::new(id, &format!("https://f{id}.example/rss"), true, "Ready");
    x.kind = kind.into();
    x.name = name.into();
    x
}

fn r(records: &[Record]) -> String {
    records
        .iter()
        .map(|x| format!("{}:{}/{}/{}/{}/{}", x.feed, x.stories, (x.own * 100.0).round_ties_even(), x.first, x.held, x.copied_from))
        .collect::<Vec<_>>()
        .join(" ")
}

fn alert_rows(alerts: &[scores::Alert]) -> Vec<String> {
    alerts.iter().map(|x| format!("{}|{}|{}|{}", x.kind, x.title, x.detail, x.action)).collect()
}

pub fn score_checks() -> Run<()> {
    let now = now();
    let day = Duration::days(1);
    let hour = Duration::hours(1);

    // 60.1
    let xml = "<rss version=\"2.0\"><channel><title>News</title><item><title>Story</title><link>https://news.example/story</link><description>&lt;p&gt;See &lt;a href=\"https://other.example/a#x\"&gt;this&lt;/a&gt;, &lt;a href='/local'&gt;that&lt;/a&gt;,\n&lt;a HREF=\"http://www.city.gov/notice\"&gt;the notice&lt;/a&gt;, &lt;a href=\"mailto:x@y.z\"&gt;mail&lt;/a&gt; and\n&lt;a href=\"https://other.example/a\"&gt;again&lt;/a&gt;.&lt;/p&gt;</description></item></channel></rss>";
    let items = wire::parse(xml, "https://news.example/feed")?;
    pass(
        "Wire items keep their outbound links",
        items.len() == 1
            && items[0].links == "https://other.example/a\nhttp://www.city.gov/notice"
            && items[0].body
                == wire::plain(
                    "<p>See <a href=\"https://other.example/a#x\">this</a>, <a href='/local'>that</a>,
<a HREF=\"http://www.city.gov/notice\">the notice</a>, <a href=\"mailto:x@y.z\">mail</a> and
<a href=\"https://other.example/a\">again</a>.</p>"
                )
            && wire::links("", "https://a.example/").is_empty(),
    )?;

    // 60.2, on a desk of its own.
    let root = std::env::temp_dir().join(format!("rsn-scores-{}", newsroom::guid_n()));
    let outcome = (|| -> Run<()> {
        let desk = Desk::open(&root)?;
        let id = desk.add_source("https://courier.example/rss", "feed", "Courier", &HashMap::new())?.ok_or_else(|| Stop::Error("Nullable object must have a value.".into()))?;
        let added = desk.add_article_from("A story here", "https://courier.example/1", "b", "2026-06-15T10:00:00.0000000Z", id, "https://x.example/")?;
        let stored = desk.articles()?.into_iter().find(|x| x.url == "https://courier.example/1").ok_or_else(|| Stop::Error("Sequence contains no matching element".into()))?;
        let feed = |desk: &Desk| -> Run<Feed> { desk.feeds()?.into_iter().find(|x| x.id == id).ok_or_else(|| Stop::Error("Sequence contains no matching element".into())) };
        let counts = [desk.feed_failed(id)?, desk.feed_failed(id)?];
        let since = feed(&desk)?.since;
        let third = desk.feed_failed(id)?;
        let failing = feed(&desk)?;
        desk.feed_ok(id)?;
        let fine = feed(&desk)?;
        desk.feed_moved(id, "https://courier.example/rss.xml")?;
        let moved = feed(&desk)?;
        desk.move_feed(id, "https://courier.example/rss.xml")?;
        let followed = feed(&desk)?;
        desk.call("web", true, "", 1)?;
        desk.call("web", false, "check", 1)?;
        let calls = desk.calls(chrono::Utc::now() - day)?;
        let run = desk.begin("A topic", "model.gguf")?;
        desk.run_case(run, 14)?;
        let cases = desk.run_cases()?;
        pass(
            "Articles remember their feed, feeds their health, and research calls are kept",
            added
                && stored.feed == id
                && !stored.seen.is_empty()
                && stored.links == "https://x.example/"
                && counts == [1, 2]
                && third == 3
                && !since.is_empty()
                && failing.since == since
                && failing.fails == 3
                && fine.fails == 0
                && fine.since.is_empty()
                && !fine.ok.is_empty()
                && moved.moved == "https://courier.example/rss.xml"
                && followed.url == "https://courier.example/rss.xml"
                && followed.moved.is_empty()
                && followed.status == "Ready"
                && followed.fails == 0
                && calls.len() == 2
                && !calls[1].ok
                && calls[1].note == "check"
                && cases.get(&run) == Some(&14)
                && scores::note("x asked us to slow down. It will…") == "limit"
                && scores::note("api.example answered 429.") == "limit"
                && scores::note("DuckDuckGo asked for a human check.") == "check"
                && scores::note("The operation timed out.") == "down",
        )
    })();
    let _ = std::fs::remove_dir_all(&root);
    outcome?;

    // 60.3
    let feeds = vec![f(1, "feed", "Courier"), f(2, "feed", "Wire"), f(3, "records", "Records")];
    let water = "Water authority awards pipe contract to former board member firm";
    let ferry = "Ferry service cancelled after storm damage harbor";
    let mut articles = vec![
        a(1, 1, at("2026-06-01T08:00:00Z"), water),
        a(2, 2, at("2026-06-01T10:00:00Z"), water),
        a(3, 3, at("2026-06-02T09:00:00Z"), "Authority awards pipe contract former board member firm notice"),
        a(4, 1, at("2026-06-03T09:00:00Z"), "Mayor opens library branch downtown today"),
        a(5, 2, at("2026-06-04T09:00:00Z"), ferry),
        a(6, 1, at("2026-06-05T09:00:00Z"), ferry),
        a(7, 2, at("2026-06-05T10:00:00Z"), "Ok"),
        a(8, 1, at("2024-01-01T00:00:00Z"), "Too old to count anything here"),
    ];
    articles[3].seen = "2026-06-15T11:00:00.0000000Z".into();
    let records = scores::records(&feeds, &articles, now);
    pass(
        "Copies, stories and track records are counted",
        r(&records) == "1:3/67/1/1/2 2:3/67/1/0/1 3:1/0/0/0/1"
            && records[0].today == 1
            && (records[0].months[11] * 100.0).round_ties_even() == 67.0
            && records[0].months[10] == -1.0
            && scores::rank(&records[0]) == -1.0
            && scores::bucket(-1.0) == "empty"
            && scores::bucket(0.1) == "none"
            && scores::bucket(0.3) == "little"
            && scores::bucket(0.5) == "some"
            && scores::bucket(0.7) == "most"
            && scores::bucket(0.9) == "nearly all",
    )?;

    // 60.4
    let mut bayside = f(12, "feed", "Bayside Ledger");
    bayside.url = "https://bayside.example/feed".into();
    bayside.fails = 4;
    bayside.since = "2026-06-15T09:40:00.0000000Z".into();
    bayside.moved = "https://bayside.example/rss.xml".into();
    bayside.status = "answered 404".into();
    let mut paused = f(14, "feed", "Quiet Paused");
    paused.enabled = false;
    paused.fails = 5;
    let feeds = vec![f(10, "feed", "Harbor Daily"), f(11, "feed", "Pelican Wire"), bayside, f(13, "feed", "Coastline Today"), paused];
    let mut harbor = Record::new(10);
    harbor.before = Share { share: 0.4, count: 40 };
    harbor.recent = Share { share: 0.09, count: 22 };
    harbor.copied_from = 11;
    let mut pelican = Record::new(11);
    pelican.first = 6;
    pelican.held = 5;
    let mut coastline = Record::new(13);
    coastline.month = Share { share: 0.03, count: 30 };
    coastline.copied_from = 11;
    let records = vec![harbor, pelican, coastline];
    let alerts = scores::alerts(&feeds, &records, &[], now, Duration::zero(), &HashSet::new());
    let dismissed: HashSet<String> = ["copies:13:2026-06".to_string()].into_iter().collect();
    pass(
        "Alerts say when a source changes hands, stops answering or adds nothing",
        alert_rows(&alerts)
            == [
                "changed|Harbor Daily now reads like Pelican Wire|Own reporting fell from 40% to 9% in three weeks.|Pause it",
                "failing|Bayside Ledger, since 09:40|Moved to /rss.xml|Follow the move",
                "copies|Coastline Today adds nothing new|97% copies of Pelican Wire|Pause it",
                "right|Pelican Wire: 5 of 6 scoops held up|When it reports something first, others and the record agree 83% of the time.|See them",
            ]
            && alerts.iter().map(|x| x.key.as_str()).collect::<Vec<_>>()
                == ["changed:10:2026-06", "failing:12:2026-06-15T09:40:00.0000000Z", "copies:13:2026-06", "right:11:2026-06"]
            && scores::alerts(&feeds, &records, &[], now, Duration::zero(), &dismissed).len() == 3
            && scores::when(at("2026-06-14T09:40:00Z"), now, Duration::zero()) == "14 Jun 09:40",
    )?;

    // 60.5
    let mut articles: Vec<Article> =
        (0..8).map(|w: i64| a(100 + w, 1 + w % 3, now - Duration::days(9) - Duration::days(7 * w + 3), "Authority audit delayed week")).collect();
    articles.push(a(200, 1, now - Duration::days(2), "Week ahead in council"));
    let quiet = scores::quiet(&articles, now);
    let alerts = scores::alerts(&[], &[], &articles, now, Duration::zero(), &HashSet::new());
    pass(
        "A subject that went quiet is noticed",
        quiet.iter().map(|q| format!("{} {} {}", q.term, q.days, q.sources)).collect::<Vec<_>>().join("|") == "audit 12 3|authority 12 3|delayed 12 3"
            && alert_rows(&alerts) == ["quiet|Nobody has mentioned \u{201C}audit\u{201D} in 12 days|3 sources covered it most weeks before.|Open as a lead"],
    )?;

    // 60.6
    let nine40 = at("2026-06-15T09:40:00Z");
    let calls = vec![
        Call::new("web", now - day, true, "", 1),
        Call::new("web", now - day * 2, true, "", 1),
        Call::new("web", now - day * 3, true, "", 1),
        Call::new("web", now - hour, false, "check", 0),
        Call::new("web", now - hour * 2, false, "check", 0),
        Call::new("courts", nine40, false, "down", 0),
        Call::new("courts", nine40 + hour, false, "down", 0),
        Call::new("courts", nine40 + hour * 2, false, "down", 0),
        Call::new("companies", now - day, true, "", 2),
        Call::new("companies", now - day, true, "", 2),
        Call::new("donations", now - hour * 3, false, "limit", 0),
        Call::new("history", now - day, true, "", 0),
        Call::new("spending", now - day * 20, true, "", 0),
    ];
    let run_cases: HashMap<i64, i64> = [(2, 14)].into_iter().collect();
    let tiles = scores::research(&calls, &run_cases, now, Duration::zero());
    let shown: Vec<String> = tiles.iter().map(|t| format!("{}|{}|{}|{}", t.name, t.dot, t.line1, t.line2)).collect();
    pass(
        "Research tiles show answers, limits, failures and cases",
        tiles.len() == 18
            && shown[..7]
                == [
                    "Court opinions|red|Not answering since 09:40|Nothing in cases yet",
                    "Web search|amber|Asked for a human check 2 times|Add a Brave key",
                    "Campaign donations|amber|Shared limit hit 1 time|Add a free key",
                    "Company registries|green|2 answers this week|In RSN-014",
                    "Historic newspapers|green|1 answer this week|Nothing in cases yet",
                    "Internet Archive|green|1 answer this week|Nothing in cases yet",
                    "DocumentCloud|green|No questions this week|Nothing in cases yet",
                ],
    )?;

    // 60.7
    let mut d = f(4, "feed", "D");
    d.url = "https://courier.example/rss".into();
    let feeds = vec![f(1, "feed", "A"), f(2, "feed", "B"), f(3, "feed", "C"), d];
    let common = "https://city.gov/notice\nhttps://www.youtube.com/watch?v=1\nhttps://courier.example/x";
    let articles: Vec<Article> = (1..=3)
        .map(|feed| {
            let mut x = a(feed, feed, now - day, &format!("Story {feed}"));
            let mut links = common.to_string();
            if feed == 1 {
                links.push_str("\nhttps://city.gov/other");
            }
            if feed <= 2 {
                links.push_str("\nhttps://blog.example/p");
            }
            x.links = links;
            x
        })
        .collect();
    pass(
        "Sources your sources cite are found",
        scores::cited(&feeds, &articles, now).iter().map(|c| format!("{} {} {} {}", c.host, c.feeds, c.links, c.url)).collect::<Vec<_>>() == ["city.gov 3 4 https://city.gov/"],
    )?;

    // 60.8
    let read: Vec<Article> = [
        ("file:///C:/x.pdf", "X"),
        ("https://www.youtube.com/watch?v=2", "Video"),
        ("https://county.example/agenda", "Board agenda"),
        ("https://courier.example/story", "Ours"),
        ("https://www.state.example/procurement", ""),
        ("https://county.example/minutes", "Minutes"),
        ("https://a.example/1", "A"),
        ("https://b.example/2", "B"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (url, title))| Article::new(i as i64 + 1, title, url, "", ""))
    .collect();
    let pages = scores::case_pages(14, &read, &|url: &str| url.contains("courier.example"));
    pass(
        "Cases leave pages worth watching",
        pages.iter().map(|c| format!("{}|{}|{}", c.name, c.url, c.why)).collect::<Vec<_>>()
            == [
                "Board agenda|https://county.example/agenda|RSN-014 relied on it",
                "state.example|https://www.state.example/procurement|RSN-014 relied on it",
                "A|https://a.example/1|RSN-014 relied on it",
            ]
            && pages.iter().all(|c| c.kind == "watch" && c.checked && c.state == "proposed"),
    )?;
    Ok(())
}
