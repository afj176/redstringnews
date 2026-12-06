//! Checks 59.1–59.10 (`checks.md` §3d): finding, checking and following sources
//! (`sources.md`), offline. Same names and order as `SourceChecks()` in `windows/Checks/Program.cs`.

use super::{Run, Stop, pass, reject};
use newsroom::atlas::{self, Area};
use newsroom::desk::Desk;
use newsroom::sources::{self, Copying, Found, PasteKind};
use newsroom::wire;
use std::collections::HashMap;

fn rows(links: &[Found]) -> String {
    links.iter().map(|l| format!("{} {}", l.url, l.title).trim_end().to_string()).collect::<Vec<_>>().join(" | ")
}

fn meta(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> chrono::DateTime<chrono::Utc> {
    use chrono::TimeZone;
    chrono::Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
}

pub fn source_checks() -> Run<()> {
    // 59.1
    let url = sources::classify("  https://example.com/feed ")?;
    let bare = sources::classify("example.com")?;
    let many = sources::classify("a.example/x, b.example\na.example/x")?;
    let name = sources::classify("Northbrook   Water Authority")?;
    let opml = sources::classify("<?xml version=\"1.0\"?><opml version=\"2.0\"></opml>")?;
    let corp = sources::classify("Acme Corp.")?;
    reject(sources::classify("   "))?;
    pass(
        "Pastes are told apart",
        url.kind == PasteKind::Url
            && url.values == ["https://example.com/feed"]
            && bare.kind == PasteKind::Url
            && bare.values == ["https://example.com"]
            && many.kind == PasteKind::Many
            && many.values.join(" ") == "https://a.example/x https://b.example"
            && name.kind == PasteKind::Name
            && name.values == ["Northbrook Water Authority"]
            && opml.kind == PasteKind::Opml
            && corp.kind == PasteKind::Name,
    )?;

    // 59.2
    let home = r#"<html><head><link rel="alternate" type="application/rss+xml" title="News" href="/feed/">
<link rel="alternate" type="application/rss+xml" href="/comments/feed/"><link rel="stylesheet" href="/s.css">
<LINK REL="Alternate" TYPE="application/atom+xml" HREF="https://www.example.org/atom.xml"></head>
<body><a href="https://rss.example.org/rss.xml">RSS</a><a href="/about">About</a>
<a href="https://other.example/feed">Theirs</a><a href='/news/?feed=rss2'>Posts</a><a href="/feed/">Again</a></body></html>"#;
    let feeds = sources::feed_links(home, "https://www.example.org/news")?;
    pass(
        "Feeds are found on a page and where they usually are",
        rows(&feeds) == "https://www.example.org/feed/ News | https://www.example.org/atom.xml | https://rss.example.org/rss.xml | https://www.example.org/news/?feed=rss2"
            && sources::guesses("https://www.example.org/news?x=1")?.join(" ")
                == "https://www.example.org/feed https://www.example.org/rss https://www.example.org/feed.xml https://www.example.org/rss.xml https://www.example.org/atom.xml https://www.example.org/index.xml https://www.example.org/feeds/posts/default https://www.example.org/?feed=rss2",
    )?;

    // 59.3
    let story = r#"<html lang="en-GB"><head><title>Ignored | Site</title><meta property="og:title" content="Council &amp; the water deal">
<meta property="og:site_name" content="Northbrook Courier"><meta property="article:published_time" content="2026-03-04T05:00:00-05:00"></head>
<body><article><p>The council voted on Tuesday to award the water contract to Kestrel.</p></article>
<a href="/agendas">Meeting agendas</a><a href="/minutes/2026#top">Minutes</a><a href="/sports">Sports</a>
<a href="https://other.example/agendas">Theirs</a><a href="/story/1">Council</a></body></html>"#;
    let facts = sources::facts(story, "https://www.example.org/story/1")?;
    let village = sources::facts("<html><head><title> Northbrook  Village </title></head><body><p>Welcome</p></body></html>", "https://www.example.org/")?;
    let courts: Vec<atlas::Topic> = atlas::topics().iter().filter(|t| t.key == "courts").cloned().collect();
    let town = r#"<a href="/court/calendar">Calendar</a><a href="/sports">Sports</a><a href="/court/calendar">Again</a><a href="/news">Press room</a>"#;
    pass(
        "Pages are read for what they are and what to watch",
        facts.title == "Council & the water deal"
            && facts.site == "Northbrook Courier"
            && facts.published.starts_with("2026-03-04T10:00:00")
            && facts.words == 12
            && facts.is_article
            && facts.language == "en"
            && rows(&facts.watch) == "https://www.example.org/agendas Meeting agendas | https://www.example.org/minutes/2026 Minutes"
            && village.title == "Northbrook Village"
            && village.site == "example.org"
            && !village.is_article
            && village.language.is_empty()
            && village.published.is_empty()
            && rows(&sources::watch_links(town, "https://town.example/", &sources::watch_words(&[]))?) == "https://town.example/news Press room"
            && rows(&sources::watch_links(town, "https://town.example/", &sources::watch_words(&courts))?)
                == "https://town.example/court/calendar Calendar | https://town.example/news Press room",
    )?;

    // 59.4
    let rss = r#"<rss version="2.0"><channel><title>Northbrook &lt;b&gt;Courier&lt;/b&gt;</title><link>https://courier.example/</link><language>en-us</language>
<item><title>Council approves water contract</title><link>https://courier.example/a</link><pubDate>Tue, 03 Mar 2026 10:00:00 GMT</pubDate></item>
<item><title>School board meets</title><link>/b</link><pubDate>Sun, 01 Mar 2026 10:00:00 GMT</pubDate></item>
<item><title>Undated note</title><link>https://courier.example/c</link></item>
</channel></rss>"#;
    let now = utc(2026, 3, 5, 0, 0);
    let described = sources::describe(rss, "https://courier.example/feed", now)?;
    let atom = sources::describe(
        r#"<feed xmlns="http://www.w3.org/2005/Atom" xml:lang="fr-FR"><title>Le Fil</title><link rel="self" href="/atom.xml"/><link href="/"/><entry><title>Un</title><link href="https://fil.example/1"/><updated>2026-03-04T00:00:00Z</updated></entry></feed>"#,
        "https://fil.example/atom.xml",
        now,
    )?;
    let mut courier_row = sources::Candidate { url: "https://courier.example/feed".into(), ..Default::default() };
    sources::judge(&mut courier_row, &described, &[]);
    let mut fil_row = sources::Candidate { url: "https://fil.example/atom.xml".into(), ..Default::default() };
    sources::judge(&mut fil_row, &atom, &[]);
    pass(
        "Feeds are described: name, site, language and how often",
        described.title == "Northbrook Courier"
            && described.site == "https://courier.example/"
            && described.language == "en"
            && described.items.len() == 3
            && described.items[1].url == "https://courier.example/b"
            && described.dated == 2
            && described.newest == Some(utc(2026, 3, 3, 10, 0))
            && described.oldest == Some(utc(2026, 3, 1, 10, 0))
            && described.per_day == 1.0
            && !described.stale
            && sources::describe(rss, "https://courier.example/feed", now + chrono::Duration::days(60))?.stale
            && atom.title == "Le Fil"
            && atom.site == "https://fil.example/"
            && atom.language == "fr"
            && atom.dated == 1
            && atom.per_day == 0.0
            && courier_row.state == "proposed"
            && courier_row.name == "Northbrook Courier"
            && courier_row.detail == "~1 a day"
            && fil_row.state == "left"
            && fil_row.name == "Le Fil"
            && fil_row.detail == "not in English"
            && sources::cadence(1.0) == "~1 a day"
            && sources::cadence(2.5) == "~2 a day"
            && sources::cadence(0.5) == "~4 a week"
            && sources::cadence(0.1) == "now and then"
            && sources::cadence(0.0).is_empty()
            && sources::plainly("evanstonil - RSS", "https://city.example/rss.xml").is_none()
            && sources::plainly(" City Feed ", "https://city.example/").is_none()
            && sources::plainly("city.example", "https://city.example/rss").is_none()
            && sources::plainly("  ", "https://city.example/rss").is_none()
            && sources::plainly(" Feedback and News ", "https://city.example/rss").as_deref() == Some("Feedback and News")
            && sources::patience("https://API.gdeltproject.org/api/v2/doc/doc?query=x") == 90
            && sources::patience("https://city.example/rss") == 12,
    )?;

    // 59.5
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let copy = sources::copies(
        &s(&["Council approves new water contract with Kestrel", "School board meets Tuesday night downtown", "Hi there"]),
        &[("Mayor resigns after budget dispute".into(), "Gazette".into()), ("Council approves new water contract for Kestrel firm".into(), "Courier".into())],
    );
    let list = sources::opml(
        r#"<opml version="2.0"><body><outline text="News"><outline text="Courier" xmlUrl="https://courier.example/feed"/><outline title="Gazette" text="g" xmlUrl=" https://gazette.example/rss "/><outline text="Dup" xmlUrl="https://courier.example/feed"/><outline text="Bad" xmlUrl="ftp://x.example/f"/></outline></body></opml>"#,
    )?;
    reject(sources::opml("<html><body></body></html>"))?;
    reject(sources::opml("not a list"))?;
    pass(
        "Copies, changes and feed lists are read",
        copy == Copying { share: 0.5, considered: 2, of: "Courier".into() }
            && sources::copies(&s(&["Hi"]), &[]) == Copying { share: 0.0, considered: 0, of: String::new() }
            && sources::changed("a\nb\n c ", "b\nc\nd\n\n d\ne").join("|") == "d|e"
            && rows(&list) == "https://courier.example/feed Courier | https://gazette.example/rss Gazette"
            && wire::change_url("https://x.example/a?b=1", utc(2026, 3, 5, 14, 7)) == "https://x.example/a?b=1&rsn-change=202603051407"
            && wire::change_url("https://x.example/a", utc(2026, 3, 5, 14, 7)) == "https://x.example/a?rsn-change=202603051407",
    )?;

    // 59.6 and 59.7, on a desk of their own.
    let root = std::env::temp_dir().join(format!("rsn-sources-{}", newsroom::guid_n()));
    let outcome = (|| -> Run<()> {
        let desk = Desk::open(&root)?;
        let courier = desk.add_source(
            " https://courier.example/feed ",
            "feed",
            " Northbrook Courier ",
            &meta(&[("site", "https://www.courier.example/"), ("country", "US"), ("place", "Northbrook"), ("scope", "local"), ("owner", "")]),
        )?;
        let search = desk.add_source(&sources::gdelt("\"Northbrook\""), "search", "News mentioning Northbrook", &meta(&[("scope", "search")]))?;
        let watch = desk.add_source("https://www.northbrook.example/agendas", "watch", "Northbrook: Agendas", &meta(&[("scope", "watch")]))?;
        let again = desk.add_source("https://courier.example/feed", "feed", "Again", &HashMap::new())?;
        let watch = watch.ok_or_else(|| Stop::Error("Nullable object must have a value.".into()))?;
        desk.watch_seen(watch, "line one\nline two")?;
        let all = desk.feeds()?;
        let mine = all.iter().find(|f| Some(f.id) == courier).cloned().ok_or_else(|| Stop::Error("Sequence contains no matching element".into()))?;
        let bbc = all.iter().find(|f| f.url == "https://feeds.bbci.co.uk/news/world/rss.xml").cloned().ok_or_else(|| Stop::Error("Sequence contains no matching element".into()))?;
        let m = sources::read_meta(r#"{"scope":"wire","n":3,"x":"y"}"#);
        pass(
            "Sources keep their kind, name and details",
            courier.is_some()
                && search.is_some()
                && again.is_none()
                && mine.kind == "feed"
                && mine.name == "Northbrook Courier"
                && mine.enabled
                && mine.status == "Ready"
                && mine.meta.len() == 4
                && mine.meta["site"] == "https://www.courier.example/"
                && chrono::DateTime::parse_from_rfc3339(&mine.added).is_ok()
                && bbc.kind == "feed"
                && bbc.name.is_empty()
                && bbc.added.is_empty()
                && bbc.seen.is_empty()
                && bbc.meta.is_empty()
                && all.iter().find(|f| f.id == watch).is_some_and(|f| f.seen == "line one\nline two")
                && Desk::source_name(&mine) == "Northbrook Courier"
                && Desk::source_name(&bbc) == "bbci.co.uk"
                && sources::write_meta(&meta(&[("why", "its own site"), ("owner", ""), ("scope", "local"), ("atlas", "Q10"), ("place", "Zürich")]))
                    == r#"{"scope":"local","place":"Zürich","why":"its own site","atlas":"Q10"}"#
                && m.len() == 2
                && m["scope"] == "wire"
                && sources::read_meta("not json").is_empty()
                && desk.is_yours("https://courier.example/feed")?
                && desk.is_yours("http://www.courier.example/feed/")?
                && !desk.is_yours("https://courier.example/other")?
                && desk.is_yours(&sources::gdelt("\"Northbrook\""))?
                && !desk.is_yours(&sources::gdelt("\"Glenview\""))?
                && desk.is_yours("https://northbrook.example/agendas/")?
                && desk.follows_host("courier.example")?
                && desk.follows_host("WWW.courier.example")?
                && desk.follows_host("bbci.co.uk")?
                && !desk.follows_host("northbrook.example")?
                && !desk.follows_host("api.gdeltproject.org")?,
        )?;
        desk.feed_enabled(bbc.id, false)?;
        let mix = sources::mix(&desk.feeds()?);
        let ones: Vec<(&str, usize)> = sources::PARTS.iter().map(|p| (*p, 1)).collect();
        let zeros: Vec<(&str, usize)> = sources::PARTS.iter().map(|p| (*p, 0)).collect();
        pass(
            "The wire's mix shows what is thin",
            mix.iter().map(|(p, n)| sources::legend(p, *n)).collect::<Vec<_>>().join(", ")
                == "1 local, 0 regional, 3 national and world, 0 wire, 1 records and searches, 1 watches and documents"
                && sources::thin(&mix) == "regional"
                && sources::thin(&ones).is_empty()
                && sources::thin(&zeros) == "local",
        )
    })();
    let _ = std::fs::remove_dir_all(&root);
    outcome?;

    // 59.8
    let outlets_tsv = "id\tname\tsite\tlat\tlon\tplace\tcountry\tlanguages\tkind\towner\tlinks\n\
Q10\tNorthbrook Courier\thttps://courier.example/\t42.1275\t-87.8290\tNorthbrook\tUS\ten\tpaper\tCourier Group\t2\tpublished\thttps://courier.example/rss\n\
Q11\tNorthbrook Online\thttps://nbonline.example/\t42.13\t-87.83\tNorthbrook\tUS\t\tonline\t\t0\n\
Q12\tWNBK Radio\thttps://wnbk.example/\t42.12\t-87.84\tNorthbrook\tUS\ten\tbroadcast\t\t1\n\
Q13\tGlenview Gazette\thttps://gazette.example/\t42.07\t-87.79\tGlenview\tUS\ten\tpaper\tcourier group\t1\n\
Q14\tMilwaukee Journal\thttps://journal.example/\t43.0389\t-87.9065\tMilwaukee\tUS\ten\tpaper\t\t12\n\
Q15\tLe Quotidien\thttps://quotidien.example/\t48.85\t2.35\tParis\tFR\tfr\tpaper\t\t60\n\
Q16\tNational Daily\thttps://national.example/\t\t\tCapital\tUS\ten\tpaper\t\t30\n\
Q17\tSmall National\thttps://small.example/\t\t\t\tUS\ten\tpaper\t\t5\n\
Q18\tUS Wire\thttps://wire.example/\t\t\t\tUS\ten\twire\t\t20\n\
Q19\tSemanal\thttps://semanal.example/\t42.128\t-87.829\tNorthbrook\tUS\tes\tpaper\t\t3\n\
Q20\tShort row\thttps://short.example/\n\
Q21\tHeadquartered Here\thttps://hq.example/\t42.1275\t-87.8290\tNorthbrook\tUS\ten\tonline\t\t9\theadquarters\tnot a feed\n\
Q22\tNorthbrook Movies\thttps://movies.example/\t42.1275\t-87.8290\tNorthbrook\tUS\ten\tchannel\t\t1\tpublished\t\n";
    let (outlets, countries) = atlas::read(outlets_tsv, "iso\tname\nDE\tGermany\nFR\tFrance\nUS\tUnited States\n");
    let places = atlas::make_places(&outlets, &countries);
    let single = |name: &str| -> Run<Area> {
        let found: Vec<&Area> = places.iter().filter(|p| p.name == name).collect();
        if found.len() == 1 { Ok(found[0].clone()) } else { Err(Stop::Error("Sequence contains no matching element".into())) }
    };
    let northbrook = single("Northbrook")?;
    let en = vec!["en".to_string()];
    let picks = atlas::propose_from(&outlets, std::slice::from_ref(&northbrook), &en);
    let any_language = atlas::propose_from(&outlets, std::slice::from_ref(&northbrook), &[]);
    let france = atlas::propose_from(&outlets, &[single("France")?], &["fr".to_string()]);
    let milwaukee = atlas::distance(42.1275, -87.829, 43.0389, -87.9065);
    let names = |v: Vec<Area>| v.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(" ");
    pass(
        "The atlas proposes local, regional, national and wire outlets",
        outlets.len() == 12
            && outlets[0].located == "published"
            && outlets[0].feed == "https://courier.example/rss"
            && outlets[0].covers()
            && outlets[1].located.is_empty()
            && outlets[1].feed.is_empty()
            && outlets[1].covers()
            && outlets[10].feed.is_empty()
            && !outlets[10].covers()
            && !outlets[11].covers()
            && outlets[1].languages.is_empty()
            && outlets[6].lat.is_none()
            && northbrook.country == "US"
            && northbrook.lat == Some(42.1275)
            && northbrook.lon == Some(-87.829)
            && northbrook.outlets == 6
            && places.iter().map(|p| format!("{} {} {}", p.name, p.country, p.outlets)).collect::<Vec<_>>().join(" | ")
                == "Northbrook US 6 | Glenview US 1 | Milwaukee US 1 | Paris FR 1 | France FR 1 | United States US 11"
            && names(atlas::find_places_in(&places, "north")) == "Northbrook"
            && names(atlas::find_places_in(&places, "an")) == "France"
            && names(atlas::find_places_in(&places, "  ")).is_empty()
            && milwaukee > 100.0
            && milwaukee < 103.0
            && picks.iter().map(|p| format!("{}:{}", p.outlet.id, p.scope)).collect::<Vec<_>>().join(" ") == "Q10:local Q11:local Q12:local Q14:regional Q16:national Q21:national Q18:wire"
            && picks[3].distance.is_some_and(|d| d > 100.0)
            && picks[4].distance.is_none()
            && picks[5].distance.is_none()
            && any_language.iter().map(|p| p.outlet.id.clone()).collect::<Vec<_>>().join(" ") == "Q10 Q19 Q11 Q12 Q14 Q16 Q21 Q18"
            && france.iter().map(|p| format!("{}:{}", p.outlet.id, p.scope)).collect::<Vec<_>>().join(" ") == "Q15:national"
            && atlas::own_site("https://news.example/")
            && atlas::own_site("https://www.bbc.co.uk/radiokent/")
            && !atlas::own_site("https://archive.example/papers/19132")
            && !atlas::own_site("http://lists.example/ethnic.HTM")
            && !atlas::own_site("https://news.example/?id=4")
            && !atlas::own_site("not a url"),
    )?;

    // 59.9
    let beat: Vec<atlas::Topic> = atlas::topics().iter().filter(|t| t.key == "contracts" || t.key == "courts").cloned().collect();
    let plans = sources::plans(std::slice::from_ref(&northbrook), &beat);
    let london = sources::plans(&[Area::new("London", "GB", Some(51.5072), Some(-0.1276))], &courts);
    let named = sources::name_plans("Kestrel Holdings", "0001234567", "");
    let contact = sources::name_plans("Kestrel", "", "desk@example.org");
    let whole = sources::plans(&[single("United States")?], &[]);
    pass(
        "Records and searches are planned for a beat and a name",
        plans.iter().map(|p| format!("{} {}", p.kind, p.name)).collect::<Vec<_>>().join(" | ")
            == "search News mentioning Northbrook | records Federal Register: General Services Administration | records Federal Register: Small Business Administration | records Federal Register: Justice Department | records Court opinions mentioning Northbrook"
            && plans[0].url == "https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=rss&maxrecords=50&sort=datedesc&timespan=1w&query=%22Northbrook%22%20%28contract%20OR%20procurement%20OR%20bid%20OR%20tender%20OR%20no-bid%20OR%20court%29"
            && plans[1].url == "https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bagencies%5D%5B%5D=general-services-administration"
            && plans[4].url == "https://www.courtlistener.com/feed/search/?type=o&q=%22Northbrook%22"
            && plans[0].scope == "search"
            && plans[1].scope == "records"
            && plans[0].why == "worldwide news search"
            && london.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(" | ") == "News mentioning London | GOV.UK: Courts"
            && london[1].url == "https://www.gov.uk/search/news-and-communications.atom?keywords=courts"
            && whole.len() == 1
            && whole[0].url.ends_with("query=%22United%20States%22")
            && named.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(" | ")
                == "News mentioning Kestrel Holdings | Federal Register mentions of Kestrel Holdings | Court opinions mentioning Kestrel Holdings | SEC filings by Kestrel Holdings"
            && named[1].url == "https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bterm%5D=%22Kestrel%20Holdings%22"
            && named[3].needs
            && named[3].why == "Add an SEC contact in Settings to follow filings"
            && named[3].url == "https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK=0001234567&type=&dateb=&owner=include&count=40&output=atom"
            && contact.len() == 3
            && contact[2].url == "https://www.courtlistener.com/feed/search/?type=o&q=Kestrel",
    )?;

    // 59.10
    pass(
        "The atlas ships with the app",
        atlas::outlets().len() > 10000
            && atlas::outlets().iter().all(|o| o.site.starts_with("http") && matches!(o.kind.as_str(), "paper" | "online" | "broadcast" | "channel" | "wire" | "magazine"))
            && atlas::countries().len() > 150
            && atlas::home("us").is_some_and(|h| h.name == "United States" && h.is_country())
            && atlas::topics().iter().map(|t| t.key.clone()).collect::<Vec<_>>().join(",")
                == "local-government,contracts,courts,environment,health,labor,elections,education,policing,housing,business,technology,transport,energy",
    )?;
    Ok(())
}
