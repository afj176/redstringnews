// checks.md §60: track records, alerts, research tiles and sources that find sources (scores.md),
// offline. windows/Checks/Program.cs `ScoreChecks()`.
import Foundation
import NewsroomKit

private let now = Scores.date("2026-06-15T12:00:00Z")!
private let day: TimeInterval = 86400

private func A(_ id: Int64, _ feed: Int64, _ date: String, _ title: String) -> Article {
    Article(id: id, title: title, url: "https://f\(feed).example/\(id)", body: "", date: date, feed: feed)
}

private func A(_ id: Int64, _ feed: Int64, _ date: Date, _ title: String) -> Article {
    A(id, feed, Clock.iso(date), title)
}

private func F(_ id: Int64, _ kind: String, _ name: String) -> Feed {
    Feed(id: id, url: "https://f\(id).example/rss", enabled: true, status: "Ready", kind: kind, name: name)
}

private func R(_ records: [Record]) -> String {
    records.map { "\($0.feed):\($0.stories)/\(Int(($0.own * 100).rounded(.toNearestOrEven)))/\($0.first)/\($0.held)/\($0.copiedFrom)" }
        .joined(separator: " ")
}

private func show(_ a: Alert) -> String { "\(a.kind)|\(a.title)|\(a.detail)|\(a.action)" }

func scoreChecks() throws {
    // 60.1
    let rss = """
        <rss version="2.0"><channel><item><title>Story</title><link>https://news.example/story</link><description>&lt;p&gt;See &lt;a href="https://other.example/a#x"&gt;this&lt;/a&gt;, &lt;a href='/local'&gt;that&lt;/a&gt;,
        &lt;a HREF="http://www.city.gov/notice"&gt;the notice&lt;/a&gt;, &lt;a href="mailto:x@y.z"&gt;mail&lt;/a&gt; and
        &lt;a href="https://other.example/a"&gt;again&lt;/a&gt;.&lt;/p&gt;</description></item></channel></rss>
        """
    let items = try Wire.parse(rss, "https://news.example/feed")
    try check(items.count == 1
              && items[0].links == "https://other.example/a\nhttp://www.city.gov/notice"
              && items[0].body == "See this , that , the notice , mail and again ."
              && Wire.links("", "https://a.example/").isEmpty,
              "Wire items keep their outbound links")

    // 60.2, on a desk of its own.
    let root = tempPath("rsn-scores-" + DotnetText.guidN())
    defer { remove(root) }
    do {
        let desk = try Desk(root)
        defer { desk.close() }
        let f = try desk.addSource("https://courier.example/rss", "feed", "Courier", [:])!
        let stored = try desk.addArticle("A story here", "https://courier.example/1", "b", "2026-06-15T10:00:00.0000000Z", feed: f, links: "https://x.example/")
        let row = try desk.articles().first { $0.url == "https://courier.example/1" }!
        func feed() throws -> Feed { try desk.feeds().first { $0.id == f }! }
        let one = try desk.feedFailed(f)
        let since = try feed().since
        let two = try desk.feedFailed(f)
        let three = try desk.feedFailed(f)
        let failing = try feed()
        try desk.feedOk(f)
        let answered = try feed()
        try desk.feedMoved(f, "https://courier.example/rss.xml")
        let moved = try feed()
        try desk.moveFeed(f, "https://courier.example/rss.xml")
        let followed = try feed()
        try desk.call("web", true, "", 1)
        try desk.call("web", false, "check", 1)
        let calls = try desk.calls(Date().addingTimeInterval(-day))
        let run = try desk.begin("Brief", "model.gguf")
        try desk.runCase(run, 7)
        try check(stored && row.feed == f && !row.seen.isEmpty && row.links == "https://x.example/"
                  && one == 1 && two == 2 && three == 3 && !since.isEmpty && failing.since == since && failing.fails == 3
                  && answered.fails == 0 && answered.since == "" && !answered.ok.isEmpty
                  && moved.moved == "https://courier.example/rss.xml"
                  && followed.url == "https://courier.example/rss.xml" && followed.moved == "" && followed.status == "Ready"
                  && calls.count == 2 && !calls[1].ok && calls[1].note == "check"
                  && (try desk.runs()).first { $0.id == run }?.caseId == 7
                  && Scores.note("x asked us to slow down. It will…") == "limit"
                  && Scores.note("api.example answered 429.") == "limit"
                  && Scores.note("DuckDuckGo asked for a human check.") == "check"
                  && Scores.note("The operation timed out.") == "down",
                  "Articles remember their feed, feeds their health, and research calls are kept")
    }

    // 60.3
    let feeds3 = [F(1, "feed", "Courier"), F(2, "feed", "Wire"), F(3, "records", "Records")]
    var fourth = A(4, 1, "2026-06-03T09:00:00Z", "Mayor opens library branch downtown today")
    fourth.seen = "2026-06-15T11:00:00.0000000Z"
    let articles3 = [
        A(1, 1, "2026-06-01T08:00:00Z", "Water authority awards pipe contract to former board member firm"),
        A(2, 2, "2026-06-01T10:00:00Z", "Water authority awards pipe contract to former board member firm"),
        A(3, 3, "2026-06-02T09:00:00Z", "Authority awards pipe contract former board member firm notice"),
        fourth,
        A(5, 2, "2026-06-04T09:00:00Z", "Ferry service cancelled after storm damage harbor"),
        A(6, 1, "2026-06-05T09:00:00Z", "Ferry service cancelled after storm damage harbor"),
        A(7, 2, "2026-06-05T10:00:00Z", "Ok"),
        A(8, 1, "2024-01-01T00:00:00Z", "Too old to count anything here"),
    ]
    let records3 = Scores.records(feeds3, articles3, now)
    try check(R(records3) == "1:3/67/1/1/2 2:3/67/1/0/1 3:1/0/0/0/1"
              && records3[0].today == 1
              && Int((records3[0].months[11] * 100).rounded(.toNearestOrEven)) == 67
              && records3[0].months[10] == -1
              && Scores.rank(records3[0]) == -1
              && Scores.bucket(-1) == "empty" && Scores.bucket(0.1) == "none" && Scores.bucket(0.3) == "little"
              && Scores.bucket(0.5) == "some" && Scores.bucket(0.7) == "most" && Scores.bucket(0.9) == "nearly all",
              "Copies, stories and track records are counted")

    // 60.4
    var bayside = F(12, "feed", "Bayside Ledger")
    bayside = Feed(id: 12, url: "https://bayside.example/feed", enabled: true, status: "answered 404", kind: "feed", name: "Bayside Ledger",
                   fails: 4, since: "2026-06-15T09:40:00.0000000Z", moved: "https://bayside.example/rss.xml")
    var paused = F(14, "feed", "Quiet Paused")
    paused = Feed(id: 14, url: paused.url, enabled: false, status: "Ready", kind: "feed", name: "Quiet Paused", fails: 5)
    let feeds4 = [F(10, "feed", "Harbor Daily"), F(11, "feed", "Pelican Wire"), bayside, F(13, "feed", "Coastline Today"), paused]
    let records4 = [
        Record(feed: 10, copiedFrom: 11, recent: Share(0.09, 22), before: Share(0.4, 40)),
        Record(feed: 11, first: 6, held: 5),
        Record(feed: 13, copiedFrom: 11, month: Share(0.03, 30)),
    ]
    let alerts = Scores.alerts(feeds4, records4, [], now, 0, [])
    let fewer = Scores.alerts(feeds4, records4, [], now, 0, ["copies:13:2026-06"])
    try check(alerts.map(show) == [
                  "changed|Harbor Daily now reads like Pelican Wire|Own reporting fell from 40% to 9% in three weeks.|Pause it",
                  "failing|Bayside Ledger, since 09:40|Moved to /rss.xml|Follow the move",
                  "copies|Coastline Today adds nothing new|97% copies of Pelican Wire|Pause it",
                  "right|Pelican Wire: 5 of 6 scoops held up|When it reports something first, others and the record agree 83% of the time.|See them",
              ]
              && alerts.map(\.key) == ["changed:10:2026-06", "failing:12:2026-06-15T09:40:00.0000000Z", "copies:13:2026-06", "right:11:2026-06"]
              && fewer.count == 3
              && Scores.when(Scores.date("2026-06-14T09:40:00Z")!, now, 0) == "14 Jun 09:40",
              "Alerts say when a source changes hands, stops answering or adds nothing")

    // 60.5
    var articles5: [Article] = []
    for w in 0..<8 {
        let back: Double = 9 + Double(7 * w + 3)
        articles5.append(A(Int64(100 + w), Int64(1 + w % 3), now.addingTimeInterval(-back * day), "Authority audit delayed week"))
    }
    articles5.append(A(200, 1, now.addingTimeInterval(-2 * day), "Week ahead in council"))
    let quiet = Scores.quiet(articles5, now)
    let quietAlerts = Scores.alerts([], [], articles5, now, 0, [])
    try check(quiet.map { "\($0.term) \($0.days) \($0.sources)" }.joined(separator: "|") == "audit 12 3|authority 12 3|delayed 12 3"
              && quietAlerts.map(show) == ["quiet|Nobody has mentioned \u{201C}audit\u{201D} in 12 days|3 sources covered it most weeks before.|Open as a lead"],
              "A subject that went quiet is noticed")

    // 60.6
    func C(_ tool: String, _ at: Date, _ ok: Bool, _ note: String = "", _ run: Int64 = 0) -> ResearchCall {
        ResearchCall(tool: tool, at: Clock.iso(at), ok: ok, note: note, run: run)
    }
    let hour: TimeInterval = 3600
    let calls: [ResearchCall] = [
        C("web", now.addingTimeInterval(-1 * day), true, "", 1), C("web", now.addingTimeInterval(-2 * day), true, "", 1),
        C("web", now.addingTimeInterval(-3 * day), true, "", 1),
        C("web", now.addingTimeInterval(-1 * hour), false, "check"), C("web", now.addingTimeInterval(-2 * hour), false, "check"),
        C("courts", Scores.date("2026-06-15T09:40:00Z")!, false, "down"), C("courts", Scores.date("2026-06-15T10:40:00Z")!, false, "down"),
        C("courts", Scores.date("2026-06-15T11:40:00Z")!, false, "down"),
        C("companies", now.addingTimeInterval(-1 * day), true, "", 2), C("companies", now.addingTimeInterval(-1 * day), true, "", 2),
        C("donations", now.addingTimeInterval(-3 * hour), false, "limit"),
        C("history", now.addingTimeInterval(-1 * day), true),
        C("spending", now.addingTimeInterval(-20 * day), true),
    ]
    let tiles = Scores.research(calls, [2: 14], now, 0).map { "\($0.name)|\($0.dot)|\($0.line1)|\($0.line2)" }
    try check(tiles.count == 18
              && Array(tiles.prefix(7)) == [
                  "Court opinions|red|Not answering since 09:40|Nothing in cases yet",
                  "Web search|amber|Asked for a human check 2 times|Add a Brave key",
                  "Campaign donations|amber|Shared limit hit 1 time|Add a free key",
                  "Company registries|green|2 answers this week|In RSN-014",
                  "Historic newspapers|green|1 answer this week|Nothing in cases yet",
                  "Internet Archive|green|1 answer this week|Nothing in cases yet",
                  "DocumentCloud|green|No questions this week|Nothing in cases yet",
              ],
              "Research tiles show answers, limits, failures and cases")

    // 60.7
    var courier = F(4, "feed", "D")
    courier = Feed(id: 4, url: "https://courier.example/rss", enabled: true, status: "Ready", kind: "feed", name: "D")
    let feeds7 = [F(1, "feed", "A"), F(2, "feed", "B"), F(3, "feed", "C"), courier]
    let base = "https://city.gov/notice\nhttps://www.youtube.com/watch?v=1\nhttps://courier.example/x"
    let articles7 = (1...3).map { f -> Article in
        var a = A(Int64(f), Int64(f), now.addingTimeInterval(-day), "Story \(f)")
        a.links = base + (f == 1 ? "\nhttps://city.gov/other" : "") + (f <= 2 ? "\nhttps://blog.example/p" : "")
        return a
    }
    try check(Scores.cited(feeds7, articles7, now).map { "\($0.host) \($0.feeds) \($0.links) \($0.url)" } == ["city.gov 3 4 https://city.gov/"],
              "Sources your sources cite are found")

    // 60.8
    let read = [("file:///C:/x.pdf", "X"), ("https://www.youtube.com/watch?v=2", "Video"), ("https://county.example/agenda", "Board agenda"),
                ("https://courier.example/story", "Ours"), ("https://www.state.example/procurement", ""), ("https://county.example/minutes", "Minutes"),
                ("https://a.example/1", "A"), ("https://b.example/2", "B")]
        .enumerated().map { Article(id: Int64($0.offset + 1), title: $0.element.1, url: $0.element.0, body: "", date: "") }
    let pages = Scores.casePages(14, read) { $0.contains("courier.example") }
    try check(pages.map { "\($0.name)|\($0.url)|\($0.why)" } == [
                  "Board agenda|https://county.example/agenda|RSN-014 relied on it",
                  "state.example|https://www.state.example/procurement|RSN-014 relied on it",
                  "A|https://a.example/1|RSN-014 relied on it",
              ]
              && pages.allSatisfy { $0.kind == "watch" && $0.checked && $0.state == "proposed" },
              "Cases leave pages worth watching")
}
