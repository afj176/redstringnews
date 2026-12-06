// checks.md §59: finding, checking and following sources (sources.md), offline; and the live mode
// `--sources <paste>` / `--propose <place> <topics>` (checks.md §4). windows/Checks/Program.cs
// `SourceChecks()` and its `--sources` block.
import Foundation
import NewsroomKit

private func rows(_ links: [Found]) -> String {
    links.map { DotnetText.trimEnd("\($0.url) \($0.title)") }.joined(separator: " | ")
}

private func utc(_ y: Int, _ m: Int, _ d: Int, _ h: Int = 0, _ mi: Int = 0) -> Date {
    var c = DateComponents()
    (c.year, c.month, c.day, c.hour, c.minute) = (y, m, d, h, mi)
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(identifier: "UTC")!
    return cal.date(from: c)!
}

func sourceChecks() throws {
    // 59.1
    let url = try Sources.classify("  https://example.com/feed ")
    let bare = try Sources.classify("example.com")
    let many = try Sources.classify("a.example/x, b.example\na.example/x")
    let name = try Sources.classify("Northbrook   Water Authority")
    let opml = try Sources.classify("<?xml version=\"1.0\"?><opml version=\"2.0\"></opml>")
    let corp = try Sources.classify("Acme Corp.")
    try reject { _ = try Sources.classify("   ") }
    try check(url == Paste(kind: .url, values: ["https://example.com/feed"])
              && bare == Paste(kind: .url, values: ["https://example.com"])
              && many.kind == .many
              && many.values.joined(separator: " ") == "https://a.example/x https://b.example"
              && name == Paste(kind: .name, values: ["Northbrook Water Authority"])
              && opml.kind == .opml
              && corp.kind == .name,
              "Pastes are told apart")

    // 59.2
    let home = """
        <html><head><link rel="alternate" type="application/rss+xml" title="News" href="/feed/">
        <link rel="alternate" type="application/rss+xml" href="/comments/feed/"><link rel="stylesheet" href="/s.css">
        <LINK REL="Alternate" TYPE="application/atom+xml" HREF="https://www.example.org/atom.xml"></head>
        <body><a href="https://rss.example.org/rss.xml">RSS</a><a href="/about">About</a>
        <a href="https://other.example/feed">Theirs</a><a href='/news/?feed=rss2'>Posts</a><a href="/feed/">Again</a></body></html>
        """
    let feeds = Sources.feedLinks(home, "https://www.example.org/news")
    try check(rows(feeds)
              == "https://www.example.org/feed/ News | https://www.example.org/atom.xml | https://rss.example.org/rss.xml | https://www.example.org/news/?feed=rss2"
              && Sources.guesses("https://www.example.org/news?x=1").joined(separator: " ")
              == "https://www.example.org/feed https://www.example.org/rss https://www.example.org/feed.xml https://www.example.org/rss.xml https://www.example.org/atom.xml https://www.example.org/index.xml https://www.example.org/feeds/posts/default https://www.example.org/?feed=rss2",
              "Feeds are found on a page and where they usually are")

    // 59.3
    let story = """
        <html lang="en-GB"><head><title>Ignored | Site</title><meta property="og:title" content="Council &amp; the water deal">
        <meta property="og:site_name" content="Northbrook Courier"><meta property="article:published_time" content="2026-03-04T05:00:00-05:00"></head>
        <body><article><p>The council voted on Tuesday to award the water contract to Kestrel.</p></article>
        <a href="/agendas">Meeting agendas</a><a href="/minutes/2026#top">Minutes</a><a href="/sports">Sports</a>
        <a href="https://other.example/agendas">Theirs</a><a href="/story/1">Council</a></body></html>
        """
    let facts = Sources.facts(story, "https://www.example.org/story/1")
    let village = Sources.facts("<html><head><title> Northbrook  Village </title></head><body><p>Welcome</p></body></html>", "https://www.example.org/")
    let courts = Atlas.topics.filter { $0.key == "courts" }
    let town = #"<a href="/court/calendar">Calendar</a><a href="/sports">Sports</a><a href="/court/calendar">Again</a><a href="/news">Press room</a>"#
    try check(facts.title == "Council & the water deal"
              && facts.site == "Northbrook Courier"
              && facts.published.hasPrefix("2026-03-04T10:00:00")
              && facts.words == 12
              && facts.isArticle
              && facts.language == "en"
              && rows(facts.watch) == "https://www.example.org/agendas Meeting agendas | https://www.example.org/minutes/2026 Minutes"
              && village.title == "Northbrook Village" && village.site == "example.org" && !village.isArticle
              && village.language == "" && village.published == ""
              && rows(Sources.watchLinks(town, "https://town.example/", Sources.watchWords([]))) == "https://town.example/news Press room"
              && rows(Sources.watchLinks(town, "https://town.example/", Sources.watchWords(courts)))
              == "https://town.example/court/calendar Calendar | https://town.example/news Press room",
              "Pages are read for what they are and what to watch")

    // 59.4
    let rss = """
        <rss version="2.0"><channel><title>Northbrook &lt;b&gt;Courier&lt;/b&gt;</title><link>https://courier.example/</link><language>en-us</language>
        <item><title>Council approves water contract</title><link>https://courier.example/a</link><pubDate>Tue, 03 Mar 2026 10:00:00 GMT</pubDate></item>
        <item><title>School board meets</title><link>/b</link><pubDate>Sun, 01 Mar 2026 10:00:00 GMT</pubDate></item>
        <item><title>Undated note</title><link>https://courier.example/c</link></item>
        </channel></rss>
        """
    let now = utc(2026, 3, 5)
    let described = try Sources.describe(rss, "https://courier.example/feed", now)
    let atom = try Sources.describe(
        #"<feed xmlns="http://www.w3.org/2005/Atom" xml:lang="fr-FR"><title>Le Fil</title><link rel="self" href="/atom.xml"/><link href="/"/><entry><title>Un</title><link href="https://fil.example/1"/><updated>2026-03-04T00:00:00Z</updated></entry></feed>"#,
        "https://fil.example/atom.xml", now)
    let courierRow = Candidate(url: "https://courier.example/feed")
    Sources.judge(courierRow, described, [])
    let filRow = Candidate(url: "https://fil.example/atom.xml")
    Sources.judge(filRow, atom, [])
    try check(described.title == "Northbrook Courier"
              && described.site == "https://courier.example/"
              && described.language == "en"
              && described.items.count == 3
              && described.items[1].url == "https://courier.example/b"
              && described.dated == 2
              && described.newest == utc(2026, 3, 3, 10)
              && described.oldest == utc(2026, 3, 1, 10)
              && described.perDay == 1
              && !described.stale
              && (try Sources.describe(rss, "https://courier.example/feed", now.addingTimeInterval(60 * 86400))).stale
              && atom.title == "Le Fil" && atom.site == "https://fil.example/" && atom.language == "fr" && atom.dated == 1 && atom.perDay == 0
              && courierRow.state == "proposed" && courierRow.name == "Northbrook Courier" && courierRow.detail == "~1 a day"
              && filRow.state == "left" && filRow.name == "Le Fil" && filRow.detail == "not in English"
              && Sources.cadence(1) == "~1 a day"
              && Sources.cadence(2.5) == "~2 a day"
              && Sources.cadence(0.5) == "~4 a week"
              && Sources.cadence(0.1) == "now and then"
              && Sources.cadence(0) == ""
              && Sources.plainly("evanstonil - RSS", "https://city.example/rss.xml") == nil
              && Sources.plainly(" City Feed ", "https://city.example/") == nil
              && Sources.plainly("city.example", "https://city.example/rss") == nil
              && Sources.plainly("  ", "https://city.example/rss") == nil
              && Sources.plainly(" Feedback and News ", "https://city.example/rss") == "Feedback and News"
              && Sources.patience("https://API.gdeltproject.org/api/v2/doc/doc?query=x") == 90 && Sources.patience("https://city.example/rss") == 12,
              "Feeds are described: name, site, language and how often")

    // 59.5
    let copy = Sources.copies(
        ["Council approves new water contract with Kestrel", "School board meets Tuesday night downtown", "Hi there"],
        [(title: "Mayor resigns after budget dispute", label: "Gazette"), (title: "Council approves new water contract for Kestrel firm", label: "Courier")])
    let list = try Sources.opml(
        #"<opml version="2.0"><body><outline text="News"><outline text="Courier" xmlUrl="https://courier.example/feed"/><outline title="Gazette" text="g" xmlUrl=" https://gazette.example/rss "/><outline text="Dup" xmlUrl="https://courier.example/feed"/><outline text="Bad" xmlUrl="ftp://x.example/f"/></outline></body></opml>"#)
    try reject { _ = try Sources.opml("<html><body></body></html>") }
    try reject { _ = try Sources.opml("not a list") }
    try check(copy == Copying(0.5, 2, "Courier")
              && Sources.copies(["Hi"], []) == Copying(0, 0, "")
              && Sources.changed("a\nb\n c ", "b\nc\nd\n\n d\ne").joined(separator: "|") == "d|e"
              && rows(list) == "https://courier.example/feed Courier | https://gazette.example/rss Gazette"
              && Wire.changeUrl("https://x.example/a?b=1", utc(2026, 3, 5, 14, 7)) == "https://x.example/a?b=1&rsn-change=202603051407"
              && Wire.changeUrl("https://x.example/a", utc(2026, 3, 5, 14, 7)) == "https://x.example/a?rsn-change=202603051407",
              "Copies, changes and feed lists are read")

    // 59.6 and 59.7, on a desk of their own.
    let root = tempPath("rsn-sources-" + DotnetText.guidN())
    defer { remove(root) }
    do {
        let desk = try Desk(root)
        defer { desk.close() }
        let courier = try desk.addSource(" https://courier.example/feed ", "feed", " Northbrook Courier ",
                                         ["site": "https://www.courier.example/", "country": "US", "place": "Northbrook", "scope": "local", "owner": ""])
        let search = try desk.addSource(Sources.gdelt("\"Northbrook\""), "search", "News mentioning Northbrook", ["scope": "search"])
        let watch = try desk.addSource("https://www.northbrook.example/agendas", "watch", "Northbrook: Agendas", ["scope": "watch"])
        let again = try desk.addSource("https://courier.example/feed", "feed", "Again", [:])
        try desk.watchSeen(watch!, "line one\nline two")
        let all = try desk.feeds()
        let mine = all.first { $0.id == courier }!
        let bbc = all.first { $0.url == "https://feeds.bbci.co.uk/news/world/rss.xml" }!
        let read = Sources.readMeta(#"{"scope":"wire","n":3,"x":"y"}"#)
        try check(courier != nil && search != nil && again == nil
                  && mine.kind == "feed" && mine.name == "Northbrook Courier" && mine.enabled && mine.status == "Ready"
                  && mine.meta.count == 4
                  && mine.meta["site"] == "https://www.courier.example/"
                  && Clock.parse(mine.added) != nil
                  && bbc.kind == "feed" && bbc.name == "" && bbc.added == "" && bbc.seen == ""
                  && bbc.meta.isEmpty
                  && all.first { $0.id == watch }!.seen == "line one\nline two"
                  && Desk.sourceName(mine) == "Northbrook Courier"
                  && Desk.sourceName(bbc) == "bbci.co.uk"
                  && Sources.writeMeta(["why": "its own site", "owner": "", "scope": "local", "atlas": "Q10", "place": "Zürich"])
                  == #"{"scope":"local","place":"Zürich","why":"its own site","atlas":"Q10"}"#
                  && read.count == 2 && read["scope"] == "wire"
                  && Sources.readMeta("not json").isEmpty
                  && desk.isYours("https://courier.example/feed")
                  && desk.isYours("http://www.courier.example/feed/")
                  && !desk.isYours("https://courier.example/other")
                  && desk.isYours(Sources.gdelt("\"Northbrook\""))
                  && !desk.isYours(Sources.gdelt("\"Glenview\""))
                  && desk.isYours("https://northbrook.example/agendas/")
                  && desk.followsHost("courier.example")
                  && desk.followsHost("WWW.courier.example")
                  && desk.followsHost("bbci.co.uk")
                  && !desk.followsHost("northbrook.example")
                  && !desk.followsHost("api.gdeltproject.org"),
                  "Sources keep their kind, name and details")
        try desk.feedEnabled(bbc.id, false)
        let mix = Sources.mix(try desk.feeds())
        try check(mix.map { Sources.legend($0.part, $0.count) }.joined(separator: ", ")
                  == "1 local, 0 regional, 3 national and world, 0 wire, 1 records and searches, 1 watches and documents"
                  && Sources.thin(mix) == "regional"
                  && Sources.thin(Sources.parts.map { (part: $0, count: 1) }) == ""
                  && Sources.thin(Sources.parts.map { (part: $0, count: 0) }) == "local",
                  "The wire's mix shows what is thin")
    }

    // 59.8
    let (outlets, countries) = Atlas.read([
        "id\tname\tsite\tlat\tlon\tplace\tcountry\tlanguages\tkind\towner\tlinks",
        "Q10\tNorthbrook Courier\thttps://courier.example/\t42.1275\t-87.8290\tNorthbrook\tUS\ten\tpaper\tCourier Group\t2\tpublished\thttps://courier.example/rss",
        "Q11\tNorthbrook Online\thttps://nbonline.example/\t42.13\t-87.83\tNorthbrook\tUS\t\tonline\t\t0",
        "Q12\tWNBK Radio\thttps://wnbk.example/\t42.12\t-87.84\tNorthbrook\tUS\ten\tbroadcast\t\t1",
        "Q13\tGlenview Gazette\thttps://gazette.example/\t42.07\t-87.79\tGlenview\tUS\ten\tpaper\tcourier group\t1",
        "Q14\tMilwaukee Journal\thttps://journal.example/\t43.0389\t-87.9065\tMilwaukee\tUS\ten\tpaper\t\t12",
        "Q15\tLe Quotidien\thttps://quotidien.example/\t48.85\t2.35\tParis\tFR\tfr\tpaper\t\t60",
        "Q16\tNational Daily\thttps://national.example/\t\t\tCapital\tUS\ten\tpaper\t\t30",
        "Q17\tSmall National\thttps://small.example/\t\t\t\tUS\ten\tpaper\t\t5",
        "Q18\tUS Wire\thttps://wire.example/\t\t\t\tUS\ten\twire\t\t20",
        "Q19\tSemanal\thttps://semanal.example/\t42.128\t-87.829\tNorthbrook\tUS\tes\tpaper\t\t3",
        "Q20\tShort row\thttps://short.example/",
        "Q21\tHeadquartered Here\thttps://hq.example/\t42.1275\t-87.8290\tNorthbrook\tUS\ten\tonline\t\t9\theadquarters\tnot a feed",
        "Q22\tNorthbrook Movies\thttps://movies.example/\t42.1275\t-87.8290\tNorthbrook\tUS\ten\tchannel\t\t1\tpublished\t",
    ].joined(separator: "\n"), "iso\tname\nDE\tGermany\nFR\tFrance\nUS\tUnited States\n")
    let places = Atlas.makePlaces(outlets, countries)
    let northbrook = places.first { $0.name == "Northbrook" }!
    let picks = Atlas.propose(outlets, [northbrook], ["en"])
    let anyLanguage = Atlas.propose(outlets, [northbrook], [])
    let france = Atlas.propose(outlets, [places.first { $0.name == "France" }!], ["fr"])
    let milwaukee = Atlas.distance(42.1275, -87.829, 43.0389, -87.9065)
    try check(outlets.count == 12
              && outlets[0].located == "published" && outlets[0].feed == "https://courier.example/rss" && outlets[0].covers
              && outlets[1].located == "" && outlets[1].feed == "" && outlets[1].covers
              && outlets[10].feed == "" && !outlets[10].covers
              && !outlets[11].covers
              && outlets[1].languages.isEmpty
              && outlets[6].lat == nil
              && places.filter({ $0.name == "Northbrook" }).count == 1
              && northbrook.country == "US" && northbrook.lat == 42.1275 && northbrook.lon == -87.829 && northbrook.outlets == 6
              && places.map { "\($0.name) \($0.country) \($0.outlets)" }.joined(separator: " | ")
              == "Northbrook US 6 | Glenview US 1 | Milwaukee US 1 | Paris FR 1 | France FR 1 | United States US 11"
              && Atlas.findPlaces(places, "north").map(\.name).joined(separator: " ") == "Northbrook"
              && Atlas.findPlaces(places, "an").map(\.name).joined(separator: " ") == "France"
              && Atlas.findPlaces(places, "  ").map(\.name).joined(separator: " ") == ""
              && milwaukee > 100 && milwaukee < 103
              && picks.map { "\($0.outlet.id):\($0.scope)" }.joined(separator: " ") == "Q10:local Q11:local Q12:local Q14:regional Q16:national Q21:national Q18:wire"
              && picks[3].distance! > 100 && picks[4].distance == nil && picks[5].distance == nil
              && anyLanguage.map(\.outlet.id).joined(separator: " ") == "Q10 Q19 Q11 Q12 Q14 Q16 Q21 Q18"
              && france.map { "\($0.outlet.id):\($0.scope)" }.joined(separator: " ") == "Q15:national"
              && Atlas.ownSite("https://news.example/") && Atlas.ownSite("https://www.bbc.co.uk/radiokent/")
              && !Atlas.ownSite("https://archive.example/papers/19132") && !Atlas.ownSite("http://lists.example/ethnic.HTM")
              && !Atlas.ownSite("https://news.example/?id=4") && !Atlas.ownSite("not a url"),
              "The atlas proposes local, regional, national and wire outlets")

    // 59.9
    let beat = Atlas.topics.filter { $0.key == "contracts" || $0.key == "courts" }
    let plans = Sources.plans([northbrook], beat)
    let london = Sources.plans([Area("London", "GB", 51.5072, -0.1276)], courts)
    let named = Sources.namePlans("Kestrel Holdings", "0001234567", "")
    let contact = Sources.namePlans("Kestrel", "", "desk@example.org")
    let wholeCountry = Sources.plans([places.first { $0.name == "United States" }!], [])
    try check(plans.map { "\($0.kind) \($0.name)" }.joined(separator: " | ")
              == "search News mentioning Northbrook | records Federal Register: General Services Administration | records Federal Register: Small Business Administration | records Federal Register: Justice Department | records Court opinions mentioning Northbrook"
              && plans[0].url == "https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=rss&maxrecords=50&sort=datedesc&timespan=1w&query=%22Northbrook%22%20%28contract%20OR%20procurement%20OR%20bid%20OR%20tender%20OR%20no-bid%20OR%20court%29"
              && plans[1].url == "https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bagencies%5D%5B%5D=general-services-administration"
              && plans[4].url == "https://www.courtlistener.com/feed/search/?type=o&q=%22Northbrook%22"
              && plans[0].scope == "search" && plans[1].scope == "records" && plans[0].why == "worldwide news search"
              && london.map(\.name).joined(separator: " | ") == "News mentioning London | GOV.UK: Courts"
              && london[1].url == "https://www.gov.uk/search/news-and-communications.atom?keywords=courts"
              && wholeCountry.count == 1 && wholeCountry[0].url.hasSuffix("query=%22United%20States%22")
              && named.map(\.name).joined(separator: " | ") == "News mentioning Kestrel Holdings | Federal Register mentions of Kestrel Holdings | Court opinions mentioning Kestrel Holdings | SEC filings by Kestrel Holdings"
              && named[1].url == "https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bterm%5D=%22Kestrel%20Holdings%22"
              && named[3].needs && named[3].why == "Add an SEC contact in Settings to follow filings"
              && named[3].url == "https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK=0001234567&type=&dateb=&owner=include&count=40&output=atom"
              && contact.count == 3
              && contact[2].url == "https://www.courtlistener.com/feed/search/?type=o&q=Kestrel",
              "Records and searches are planned for a beat and a name")

    // 59.10
    let kinds = ["paper", "online", "broadcast", "channel", "wire", "magazine"]
    try check(Atlas.outlets.count > 10000
              && Atlas.outlets.allSatisfy { $0.site.hasPrefix("http") && kinds.contains($0.kind) }
              && Atlas.countries.count > 150
              && Atlas.home("us").map { $0.name == "United States" && $0.isCountry } == true
              && Atlas.topics.map(\.key).joined(separator: ",")
              == "local-government,contracts,courts,environment,health,labor,elections,education,policing,housing,business,technology,transport,energy",
              "The atlas ships with the app")
}

/// `--sources <paste>` looks a paste up live; `--propose <place> <topic,topic>` proposes a wire.
@MainActor func sourcesLive(_ desk: Desk) async throws {
    func pad(_ s: String, _ n: Int) -> String { s + String(repeating: " ", count: max(0, n - DotnetText.length(s))) }
    func show(_ l: Sources.Lookup) {
        print("== \(l.header)")
        for c in l.rows {
            print("[\(c.checked ? "x" : " ")] \(pad(c.state, 8)) \(pad(c.kind, 7)) \(c.name) · \(c.detail) · \(c.metric) · \(c.why) · \(c.url)")
        }
    }
    let lookup = Sources.Lookup()
    let started = Date()
    if CommandLine.arguments.contains("--sources") {
        try await Sources.resolve(desk, try argument("--sources", 1), lookup, ["en"])
    } else {
        guard let place = Atlas.findPlaces(try argument("--propose", 1)).first else {
            throw NewsroomError.invalidOperation("Sequence contains no elements")
        }
        let keys = DotnetText.split(try argument("--propose", 2), ",")
        let topics = Atlas.topics.filter { keys.contains($0.key) }
        print("Beat: \(Atlas.show(place)) · \(topics.map(\.label).joined(separator: ", "))")
        try await Sources.propose(desk, Sources.Beat([place], topics, ["en"]), lookup, Sources.Known())
    }
    show(lookup)
    print(String(format: "%.1fs", Date().timeIntervalSince(started)))
}
