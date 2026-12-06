// windows/Newsroom/Scores.cs (scores.md): every source keeps score, the wire notices when one
// changes, the research sources show how they are doing, and the newsroom keeps finding sources
// through the ones it has. Everything here is computed on this computer from what the desk holds.
import Foundation

/// One investigator tool call (`calls`, scores.md 1.5).
public struct ResearchCall: Sendable, Equatable {
    public var id: Int64
    public var tool: String
    /// UTC "O".
    public var at: String
    public var ok: Bool
    /// `""`, `limit`, `check` or `down`.
    public var note: String
    public var run: Int64

    public init(id: Int64 = 0, tool: String, at: String, ok: Bool, note: String = "", run: Int64 = 0) {
        self.id = id; self.tool = tool; self.at = at; self.ok = ok; self.note = note; self.run = run
    }
}

/// A share and how many it is of.
public struct Share: Sendable, Equatable {
    public var share: Double
    public var count: Int
    public init(_ share: Double = 0, _ count: Int = 0) { self.share = share; self.count = count }
}

/// A feed's track record (scores.md 2).
public struct Record: Sendable, Equatable {
    public var feed: Int64
    public var stories = 0
    public var today = 0
    public var own = 0.0
    /// The last 12 calendar months, oldest first: the own share, or −1 when it had nothing.
    public var months: [Double] = Array(repeating: -1, count: 12)
    public var first = 0
    public var held = 0
    public var copiedFrom: Int64 = 0
    public var recent = Share()
    public var before = Share()
    public var month = Share()

    public init(feed: Int64, stories: Int = 0, today: Int = 0, own: Double = 0, months: [Double] = Array(repeating: -1, count: 12),
                first: Int = 0, held: Int = 0, copiedFrom: Int64 = 0, recent: Share = Share(), before: Share = Share(), month: Share = Share()) {
        self.feed = feed; self.stories = stories; self.today = today; self.own = own; self.months = months
        self.first = first; self.held = held; self.copiedFrom = copiedFrom; self.recent = recent; self.before = before; self.month = month
    }
}

/// Something the wire noticed about a source (scores.md 3).
public struct Alert: Sendable, Equatable {
    /// `changed`, `failing`, `quiet`, `copies` or `right`.
    public var kind: String
    public var key: String
    public var feed: Int64
    public var title: String
    public var detail: String
    public var action: String
    /// `quiet` only: the term to search.
    public var term = ""

    public init(kind: String, key: String, feed: Int64, title: String, detail: String, action: String, term: String = "") {
        self.kind = kind; self.key = key; self.feed = feed; self.title = title; self.detail = detail; self.action = action; self.term = term
    }

    /// The card's heading.
    public var label: String {
        switch kind {
        case "changed": return "Changed hands"
        case "failing": return "Not answering"
        case "quiet": return "Went quiet"
        case "copies": return "Adds nothing new"
        default: return "Proved right"
        }
    }
}

/// A subject the wire stopped mentioning (scores.md 3.1).
public struct QuietTerm: Sendable, Equatable {
    public var term: String
    public var days: Int
    public var sources: Int
    public var last: Date
    var weeks: Int
}

/// One research source's tile (scores.md 4.2).
public struct ResearchTile: Sendable, Equatable {
    public var name: String
    /// `red`, `amber` or `green`.
    public var dot: String
    public var line1: String
    public var line2: String
    /// A key link on line 2: `brave`, `datagov` or "".
    public var key = ""
    public var week = 0
    /// The tools the source answers through.
    public var tools: [String] = []
}

/// A host your sources keep citing (scores.md 5).
public struct Cited: Sendable, Equatable {
    public var host: String
    public var feeds: Int
    public var links: Int
    public var url: String
}

/// Everything the Sources and Stories tabs show about scores, built at once (scores.md 1.6).
public struct ScoreBoard: Sendable {
    public var built: Date
    public var records: [Int64: Record]
    public var alerts: [Alert]
    public var research: [ResearchTile]
    public var cited: [Cited]
    /// Calls of the last 30 days, for the research sources' histories.
    public var calls: [ResearchCall]

    public init(built: Date = .distantPast, records: [Int64: Record] = [:], alerts: [Alert] = [], research: [ResearchTile] = [],
                cited: [Cited] = [], calls: [ResearchCall] = []) {
        self.built = built; self.records = records; self.alerts = alerts; self.research = research; self.cited = cited; self.calls = calls
    }

    /// Alerts other than `right`.
    public var toLookAt: [Alert] { alerts.filter { $0.kind != "right" } }
}

public enum Scores {
    static let day: TimeInterval = 86400

    /// An `Index` date: UTC, invariant, assume universal.
    public static func date(_ text: String) -> Date? { Clock.parse(text)?.date(assume: Clock.utc) }

    static func round0(_ x: Double) -> Int { Int(x.rounded(.toNearestOrEven)) }

    // ---- 1.5 Research call notes -------------------------------------------------------------

    /// `limit`, `check` or `down` for a failed call's message.
    public static func note(_ message: String) -> String {
        if DotnetText.containsIgnoreCase(message, "asked us to slow down") || DotnetText.containsIgnoreCase(message, "answered 429") { return "limit" }
        if DotnetText.containsIgnoreCase(message, "human check") { return "check" }
        return "down"
    }

    // ---- 2. Track records --------------------------------------------------------------------

    struct Item {
        let article: Article
        let time: Date
        let terms: [Int]
    }

    /// What `records` works out for every article in the window, in date order.
    struct Reading {
        var items: [Item] = []
        /// The index (in `items`) of each copy's source, nil for a non-copy.
        var source: [Int?] = []
        /// Each item's story (the index of its first).
        var story: [Int] = []
        var publishers: [Int: Set<Int64>] = [:]
        var confirmed: Set<Int> = []
    }

    static func read(_ feeds: [Feed], _ articles: [Article], _ now: Date) -> Reading {
        let from = now.addingTimeInterval(-400 * day)
        var vocabulary: [Units: Int] = [:]
        var rows: [Item] = []
        for a in articles where a.feed != 0 {
            guard let t = date(a.date), t >= from else { continue }
            let terms = Index.terms(a.title).map { term -> Int in
                let key = Units(term)
                if let v = vocabulary[key] { return v }
                vocabulary[key] = vocabulary.count
                return vocabulary.count - 1
            }
            rows.append(Item(article: a, time: t, terms: terms))
        }
        rows.sort { $0.time != $1.time ? $0.time < $1.time : $0.article.id < $1.article.id }
        // Prefix filtering for Jaccard ≥ 0.6: terms in a global order, rarest first; two sets that
        // reach 0.6 share a term within each one's first |x| − ⌈0.6|x|⌉ + 1 terms.
        var df = Array(repeating: 0, count: vocabulary.count)
        for r in rows where r.terms.count >= 3 { for t in r.terms { df[t] += 1 } }
        func ordered(_ terms: [Int]) -> [Int] { terms.sorted { df[$0] != df[$1] ? df[$0] < df[$1] : $0 < $1 } }
        func prefix(_ n: Int) -> Int { n - (3 * n + 4) / 5 + 1 }
        var reading = Reading()
        reading.items = rows
        reading.source = Array(repeating: nil, count: rows.count)
        reading.story = Array(repeating: 0, count: rows.count)
        var postings: [Int: [Int]] = [:]
        let sets: [Set<Int>] = rows.map { Set($0.terms) }
        for (i, r) in rows.enumerated() {
            var source: Int? = nil
            if r.terms.count >= 3 {
                let mine = ordered(r.terms)
                var tried = Set<Int>()
                for t in mine.prefix(prefix(mine.count)) {
                    for j in postings[t] ?? [] where tried.insert(j).inserted {
                        if rows[j].article.feed == r.article.feed { continue }
                        if let s = source, s < j { continue }
                        let shared = sets[i].intersection(sets[j]).count
                        let union = sets[i].count + sets[j].count - shared
                        if 5 * shared >= 3 * union { source = j }
                    }
                }
                if source == nil {
                    for t in mine.prefix(prefix(mine.count)) { postings[t, default: []].append(i) }
                }
            }
            reading.source[i] = source
            reading.story[i] = source.map { reading.story[$0] } ?? i
        }
        let kinds = Dictionary(feeds.map { ($0.id, $0.kind) }, uniquingKeysWith: { a, _ in a })
        var within: [Int: Set<Int64>] = [:]
        for (i, r) in rows.enumerated() {
            let s = reading.story[i]
            reading.publishers[s, default: []].insert(r.article.feed)
            if r.time.timeIntervalSince(rows[s].time) <= 14 * day {
                within[s, default: []].insert(r.article.feed)
                if kinds[r.article.feed] == "records" { reading.confirmed.insert(s) }
            }
        }
        for (s, f) in within where f.count >= 3 { reading.confirmed.insert(s) }
        return reading
    }

    /// The month number (year × 12 + month − 1) of a UTC date.
    static func monthOf(_ d: Date) -> Int {
        let c = Clock.calendar(Clock.utc).dateComponents([.year, .month], from: d)
        return c.year! * 12 + c.month! - 1
    }

    /// Every feed's track record, in feed id order (scores.md 2).
    public static func records(_ feeds: [Feed], _ articles: [Article], _ now: Date) -> [Record] {
        let reading = read(feeds, articles, now)
        let rows = reading.items
        var mine: [Int64: [Int]] = [:]
        for (i, r) in rows.enumerated() { mine[r.article.feed, default: []].append(i) }
        let thisMonth = monthOf(now)
        func share(_ list: [Int]) -> Share {
            list.isEmpty ? Share(0, list.count) : Share(Double(list.filter { reading.source[$0] == nil }.count) / Double(list.count), list.count)
        }
        return feeds.sorted { $0.id < $1.id }.map { f in
            let list = mine[f.id] ?? []
            var r = Record(feed: f.id)
            r.stories = list.count
            r.today = list.filter { i in date(rows[i].article.seen).map { $0 <= now && now.timeIntervalSince($0) < day } ?? false }.count
            r.own = share(list).share
            var byMonth: [Int: [Int]] = [:]
            for i in list { byMonth[monthOf(rows[i].time), default: []].append(i) }
            r.months = (0..<12).map { k in
                let m = thisMonth - 11 + k
                guard let l = byMonth[m], !l.isEmpty else { return -1 }
                return share(l).share
            }
            let started = list.filter { reading.source[$0] == nil && (reading.publishers[$0]?.count ?? 0) >= 2 }
            r.first = started.count
            r.held = started.filter { reading.confirmed.contains($0) }.count
            var from: [Int64: Int] = [:]
            for i in list where now.timeIntervalSince(rows[i].time) <= 30 * day {
                if let s = reading.source[i] { from[rows[s].article.feed, default: 0] += 1 }
            }
            r.copiedFrom = from.sorted { $0.value != $1.value ? $0.value > $1.value : $0.key < $1.key }.first?.key ?? 0
            let age = { (i: Int) in now.timeIntervalSince(rows[i].time) }
            r.recent = share(list.filter { age($0) <= 21 * day })
            r.before = share(list.filter { age($0) > 21 * day && age($0) <= 111 * day })
            r.month = share(list.filter { age($0) <= 30 * day })
            return r
        }
    }

    /// Sorts tiles and proposals: scoops held when there are three, else own reporting × 0.8
    /// once there are ten stories, else −1.
    public static func rank(_ r: Record?) -> Double {
        guard let r else { return -1 }
        if r.first >= 3 { return Double(r.held) / Double(r.first) }
        if r.stories >= 10 { return r.own * 0.8 }
        return -1
    }

    /// A month cell's colour.
    public static func bucket(_ share: Double) -> String {
        share < 0 ? "empty" : share < 0.15 ? "none" : share < 0.4 ? "little" : share < 0.65 ? "some" : share < 0.85 ? "most" : "nearly all"
    }

    // ---- 3. Alerts ---------------------------------------------------------------------------

    /// `HH:mm` local time on the same local day as now, else `d MMM HH:mm`.
    public static func when(_ utc: Date, _ now: Date, _ offset: TimeInterval) -> String {
        let local = utc.addingTimeInterval(offset)
        let today = Clock.format(now.addingTimeInterval(offset), "yyyy-MM-dd", zone: Clock.utc)
        return Clock.format(local, Clock.format(local, "yyyy-MM-dd", zone: Clock.utc) == today ? "HH:mm" : "d MMM HH:mm", zone: Clock.utc)
    }

    static func when(_ text: String, _ now: Date, _ offset: TimeInterval) -> String {
        date(text).map { when($0, now, offset) } ?? text
    }

    /// What the wire noticed, in kind order, each feed at most once (scores.md 3).
    public static func alerts(_ feeds: [Feed], _ records: [Record], _ articles: [Article], _ now: Date, _ offset: TimeInterval,
                              _ dismissed: Set<String>) -> [Alert] {
        let on = feeds.filter(\.enabled).sorted { $0.id < $1.id }
        let byFeed = Dictionary(feeds.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        let byRecord = Dictionary(records.map { ($0.feed, $0) }, uniquingKeysWith: { a, _ in a })
        let month = Clock.format(now, "yyyy-MM", zone: Clock.utc)
        var out: [Alert] = []
        var used = Set<Int64>()
        func name(_ id: Int64) -> String { byFeed[id].map(Desk.sourceName) ?? "" }
        func other(_ id: Int64) -> String { id != 0 ? name(id) : "" }
        func add(_ a: Alert) {
            if a.feed != 0 { used.insert(a.feed) }
            out.append(a)
        }
        // 1. Changed hands.
        for f in on where f.kind == "feed" && !used.contains(f.id) {
            guard let r = byRecord[f.id], r.before.count >= 10, r.recent.count >= 10, r.before.share >= 0.3,
                  r.recent.share <= r.before.share / 2 else { continue }
            add(Alert(kind: "changed", key: "changed:\(f.id):\(month)", feed: f.id,
                      title: !other(r.copiedFrom).isEmpty ? "\(name(f.id)) now reads like \(other(r.copiedFrom))" : "\(name(f.id)) now mostly repeats other sources",
                      detail: "Own reporting fell from \(round0(r.before.share * 100))% to \(round0(r.recent.share * 100))% in three weeks.",
                      action: "Pause it"))
        }
        // 2. Not answering.
        for f in on where f.fails >= 3 && !used.contains(f.id) {
            var detail = f.status
            var action = "Pause it"
            if !f.moved.isEmpty {
                detail = "Moved to " + movedTo(f.url, f.moved)
                action = "Follow the move"
            }
            add(Alert(kind: "failing", key: "failing:\(f.id):\(f.since)", feed: f.id,
                      title: name(f.id) + (date(f.since).map { ", since " + when($0, now, offset) } ?? ""), detail: detail, action: action))
        }
        // 3. Went quiet.
        if let q = quiet(articles, now).first {
            add(Alert(kind: "quiet", key: "quiet:\(q.term):\(Clock.format(q.last, "yyyy-MM-dd", zone: Clock.utc))", feed: 0,
                      title: "Nobody has mentioned \u{201C}\(q.term)\u{201D} in \(q.days) days",
                      detail: "\(q.sources) sources covered it most weeks before.", action: "Open as a lead", term: q.term))
        }
        // 4. Adds nothing new.
        for f in on where f.kind == "feed" && !used.contains(f.id) {
            guard let r = byRecord[f.id], r.month.count >= 20, r.month.share <= 0.1 else { continue }
            let pct = round0((1 - r.month.share) * 100)
            add(Alert(kind: "copies", key: "copies:\(f.id):\(month)", feed: f.id, title: "\(name(f.id)) adds nothing new",
                      detail: !other(r.copiedFrom).isEmpty ? "\(pct)% copies of \(other(r.copiedFrom))" : "\(pct)% copies", action: "Pause it"))
        }
        // 5. Proved right: only the one with the most scoops held.
        let enabled = Set(on.map(\.id))
        let right = records.filter { enabled.contains($0.feed) && !used.contains($0.feed) && $0.first >= 5 && Double($0.held) / Double($0.first) >= 0.8 }
            .sorted { $0.held != $1.held ? $0.held > $1.held : $0.feed < $1.feed }.first
        if let r = right {
            add(Alert(kind: "right", key: "right:\(r.feed):\(month)", feed: r.feed, title: "\(name(r.feed)): \(r.held) of \(r.first) scoops held up",
                      detail: "When it reports something first, others and the record agree \(round0(100.0 * Double(r.held) / Double(r.first)))% of the time.",
                      action: "See them"))
        }
        return out.filter { !dismissed.contains($0.key) }
    }

    /// Where a feed moved: the path and query on the same host (without `www.`), else the whole address.
    public static func movedTo(_ feedUrl: String, _ moved: String) -> String {
        if let f = WebAddress.parse(feedUrl), let m = WebAddress.parse(moved), bare(f.host) == bare(m.host) { return m.path + m.query }
        return moved
    }

    /// Subjects the wire covered most weeks and then stopped mentioning (scores.md 3.1): over the
    /// last 9 weeks and 9 days, the 8 weeks before the last 9 days.
    public static func quiet(_ articles: [Article], _ now: Date) -> [QuietTerm] {
        let cut = now.addingTimeInterval(-9 * day)
        let start = cut.addingTimeInterval(-63 * day)
        struct Seen { var weeks = Set<Int>(); var sources = Set<String>(); var last = Date.distantPast; var term = "" }
        var seen: [Units: Seen] = [:]
        var recent = Set<Units>()
        func digits(_ t: String) -> Bool { t.unicodeScalars.allSatisfy { $0.properties.numericType == .decimal } }
        for a in articles {
            guard let d = date(a.date), d >= start, d <= now else { continue }
            let terms = Index.terms(a.title).filter { DotnetText.length($0) >= 4 && !digits($0) }
            if d > cut {
                for t in terms { recent.insert(Units(t)) }
                continue
            }
            let week = Int(cut.timeIntervalSince(d) / (7 * day))
            let who = a.feed != 0 ? "f\(a.feed)" : "d" + (WebAddress.parse(a.url).map { bare($0.host) } ?? a.url)
            for t in terms {
                var s = seen[Units(t)] ?? Seen(term: t)
                if d > s.last { s.last = d }
                if week < 8 {
                    s.weeks.insert(week)
                    s.sources.insert(who)
                }
                seen[Units(t)] = s
            }
        }
        return seen.filter { $0.value.weeks.count >= 6 && $0.value.sources.count >= 3 && !recent.contains($0.key) }.values
            .sorted {
                if $0.sources.count != $1.sources.count { return $0.sources.count > $1.sources.count }
                if $0.weeks.count != $1.weeks.count { return $0.weeks.count > $1.weeks.count }
                return DotnetText.ordinalLess($0.term, $1.term)
            }
            .prefix(5)
            .map { QuietTerm(term: $0.term, days: Int(now.timeIntervalSince($0.last) / day), sources: $0.sources.count, last: $0.last, weeks: $0.weeks.count) }
    }

    // ---- 4.2 Research tiles ------------------------------------------------------------------

    /// The 18 research sources and the investigator tools they answer through.
    public static let researchSources: [(name: String, tools: [String])] = [
        ("Web search", ["web"]), ("Worldwide news", ["news"]), ("Federal spending", ["spending"]),
        ("Campaign donations", ["donations"]), ("Lobbying", ["lobbying"]), ("Company registries", ["companies"]),
        ("SEC filings", ["filings"]), ("Offshore leaks", ["offshore"]), ("Sanctions lists", ["sanctions"]),
        ("Nonprofit filings", ["nonprofits"]), ("Court opinions", ["courts"]), ("Federal rules", ["rules"]),
        ("DocumentCloud", ["documents"]), ("Internet Archive", ["archive", "history"]), ("Historic newspapers", ["history"]),
        ("Research papers", ["papers"]), ("LittleSis", ["ties"]), ("Wikidata", ["wiki", "profile"]),
    ]

    static func times(_ n: Int) -> String { n == 1 ? "1 time" : "\(n) times" }

    /// How each research source is doing (scores.md 4.2), red first.
    public static func research(_ calls: [ResearchCall], _ runCases: [Int64: Int64], _ now: Date, _ offset: TimeInterval) -> [ResearchTile] {
        let week = now.addingTimeInterval(-7 * day)
        let dated = calls.enumerated().map { (call: $0.element, at: date($0.element.at) ?? .distantPast, n: $0.offset) }
            .sorted { $0.at != $1.at ? $0.at < $1.at : $0.n < $1.n }
        let tiles = researchSources.map { source -> ResearchTile in
            let mine = dated.filter { source.tools.contains($0.call.tool) }
            let answered = mine.filter { $0.call.ok && $0.at >= week }.count
            let last = mine.suffix(3)
            let down: Date? = last.count == 3 && last.allSatisfy({ !$0.call.ok && $0.call.note == "down" }) ? last.first!.at : nil
            let limited = mine.filter { !$0.call.ok && ($0.call.note == "limit" || $0.call.note == "check") && $0.at >= week }.count
            let caseId = mine.filter(\.call.ok).compactMap { runCases[$0.call.run] }.max() ?? 0
            var tile = ResearchTile(name: source.name, dot: "green", line1: "", line2: "", week: answered, tools: source.tools)
            if let down {
                tile.dot = "red"
                tile.line1 = "Not answering since \(when(down, now, offset))"
            } else if limited > 0 {
                tile.dot = "amber"
                tile.line1 = source.name == "Web search" ? "Asked for a human check \(times(limited))" : "Shared limit hit \(times(limited))"
            } else {
                tile.line1 = answered == 0 ? "No questions this week" : answered == 1 ? "1 answer this week" : "\(answered) answers this week"
            }
            if limited > 0 && source.name == "Web search" {
                tile.line2 = "Add a Brave key"
                tile.key = "brave"
            } else if limited > 0 && ["Campaign donations", "Court opinions", "Federal rules"].contains(source.name) {
                tile.line2 = "Add a free key"
                tile.key = "datagov"
            } else if caseId > 0 {
                tile.line2 = "In RSN-\(DotnetText.pad(Int(caseId), 3))"
            } else {
                tile.line2 = "Nothing in cases yet"
            }
            return tile
        }
        func colour(_ d: String) -> Int { d == "red" ? 0 : d == "amber" ? 1 : 2 }
        return tiles.sorted {
            if colour($0.dot) != colour($1.dot) { return colour($0.dot) < colour($1.dot) }
            if $0.week != $1.week { return $0.week > $1.week }
            return DotnetText.ordinalLess(DotnetText.upperInvariant($0.name), DotnetText.upperInvariant($1.name))
        }
    }

    // ---- 5. Sources your sources use ---------------------------------------------------------

    /// Hosts that are platforms, not sources.
    public static let platforms = ["facebook.com", "twitter.com", "x.com", "instagram.com", "youtube.com", "youtu.be", "tiktok.com",
                                   "linkedin.com", "t.co", "bit.ly", "google.com", "apple.com", "amazon.com", "wikipedia.org", "reddit.com",
                                   "pinterest.com", "whatsapp.com", "threads.net", "bsky.app", "archive.org"]

    /// Whether a host (any case, with or without `www.`) is a platform or one of its subdomains.
    public static func isPlatform(_ host: String) -> Bool {
        let h = DotnetText.lowerInvariant(host)
        return platforms.contains { h == $0 || h.hasSuffix("." + $0) }
    }

    static func bare(_ host: String) -> String {
        let h = DotnetText.lowerInvariant(host)
        return h.hasPrefix("www.") ? String(h.dropFirst(4)) : h
    }

    /// The `FollowsHost` rule over a list of feeds.
    static func follows(_ feeds: [Feed], _ host: String) -> Bool {
        let h = Desk.trimmedHost(host)
        for f in feeds where f.kind == "feed" {
            if let u = WebAddress.parse(f.url), Desk.trimmedHost(u.host) == h { return true }
            if let site = f.meta["site"], let s = WebAddress.parse(site), Desk.trimmedHost(s.host) == h { return true }
        }
        return false
    }

    /// Hosts at least three of your feeds link to and you do not follow (scores.md 5).
    public static func cited(_ feeds: [Feed], _ articles: [Article], _ now: Date) -> [Cited] {
        let from = now.addingTimeInterval(-30 * day)
        struct Tally { var feeds = Set<Int64>(); var links = 0; var urls: [String: Int] = [:]; var order: [String] = [] }
        var tally: [String: Tally] = [:]
        var order: [String] = []
        var verdict: [String: Bool] = [:]
        for a in articles where a.feed != 0 && !a.links.isEmpty {
            let recent = (date(a.seen).map { $0 >= from } ?? false) || (date(a.date).map { $0 >= from } ?? false)
            if !recent { continue }
            for link in DotnetText.split(a.links, "\n") {
                guard let u = WebAddress.parse(link), u.scheme == "http" || u.scheme == "https" else { continue }
                let host = bare(u.host)
                if verdict[host] == nil { verdict[host] = !isPlatform(host) && !follows(feeds, host) }
                if verdict[host] != true { continue }
                if tally[host] == nil { order.append(host) }
                var t = tally[host] ?? Tally()
                t.feeds.insert(a.feed)
                t.links += 1
                let key = Sources.authority(u) + "/"
                if t.urls[key] == nil { t.order.append(key) }
                t.urls[key, default: 0] += 1
                tally[host] = t
            }
        }
        return order.compactMap { host -> Cited? in
            let t = tally[host]!
            guard t.feeds.count >= 3 else { return nil }
            var top = t.order[0]
            for link in t.order where t.urls[link]! > t.urls[top]! { top = link }
            return Cited(host: host, feeds: t.feeds.count, links: t.links, url: top)
        }.sorted {
            if $0.feeds != $1.feeds { return $0.feeds > $1.feeds }
            if $0.links != $1.links { return $0.links > $1.links }
            return DotnetText.ordinalLess($0.host, $1.host)
        }.prefix(8).map { $0 }
    }

    // ---- 6. Cases leave sources behind -------------------------------------------------------

    /// Pages a case relied on that are worth watching: one per host, at most three (scores.md 6).
    public static func casePages(_ caseId: Int64, _ read: [Article], _ isYours: (String) -> Bool) -> [Candidate] {
        var out: [Candidate] = []
        var hosts = Set<String>()
        for a in read {
            guard let u = WebAddress.parse(a.url), u.scheme == "http" || u.scheme == "https" else { continue }
            let host = bare(u.host)
            if isPlatform(host) || isYours(a.url) || !hosts.insert(host).inserted { continue }
            let title = DotnetText.trim(a.title)
            out.append(Candidate(url: a.url, kind: "watch", name: title.isEmpty ? host : Sources.short(title, 60),
                                 detail: "watched for changes", state: "proposed", checked: true,
                                 why: "RSN-\(DotnetText.pad(Int(caseId), 3)) relied on it",
                                 meta: ["scope": "watch", "site": Sources.authority(u) + "/"]))
            if out.count == 3 { break }
        }
        return out
    }

    // ---- Saved proposals (settings `cited` and `case-pages`) ---------------------------------

    /// Rows as the JSON array `[{url, name, why, site, kind}]`.
    public static func writeRows(_ rows: [Candidate]) -> String {
        let q = Sources.relaxedQuote
        return "[" + rows.map { c in
            "{\"url\":\(q(c.url)),\"name\":\(q(c.name)),\"why\":\(q(c.why)),\"site\":\(q(c.meta["site"] ?? "")),\"kind\":\(q(c.kind))}"
        }.joined(separator: ",") + "]"
    }

    /// Proposal rows read back from `writeRows`; each proposed and checked.
    public static func readRows(_ json: JSONValue?) -> [Candidate] {
        var order = 0
        return (json?.array ?? []).compactMap { v -> Candidate? in
            let url = JSON.s(JSON.get(v, "url"))
            if url.isEmpty { return nil }
            defer { order += 1 }
            let kind = JSON.s(JSON.get(v, "kind"))
            let site = JSON.s(JSON.get(v, "site"))
            var meta: [String: String] = [:]
            if !site.isEmpty { meta["site"] = site }
            if kind == "watch" { meta["scope"] = "watch" }
            return Candidate(url: url, kind: kind.isEmpty ? "feed" : kind, name: JSON.s(JSON.get(v, "name")),
                             detail: kind == "watch" ? "watched for changes" : "", state: "proposed", checked: true,
                             why: JSON.s(JSON.get(v, "why")), meta: meta, order: order)
        }
    }

    /// The `cited` setting's rows.
    public static func citedRows(_ desk: Desk) -> [Candidate] {
        readRows((try? DotnetJSON.parse((try? desk.setting("cited", "[]")) ?? "[]")) ?? nil)
    }

    /// The `case-pages` setting: the case and its rows (case 0 when none).
    public static func casePageRows(_ desk: Desk) -> (caseId: Int64, rows: [Candidate]) {
        guard let text = try? desk.setting("case-pages"), !text.isEmpty, let v = try? DotnetJSON.parse(text) else { return (0, []) }
        return (JSON.get(v, "case")?.int ?? 0, readRows(JSON.get(v, "rows")))
    }

    /// Looks a saved case's read pages over and keeps the ones worth watching (scores.md 6).
    public static func saveCasePages(_ desk: Desk, _ caseId: Int64) throws {
        let read = try desk.caseSources(caseId).compactMap { try desk.articleById($0) }
        let rows = casePages(caseId, read) { (try? desk.isYours($0)) ?? true }
        if rows.isEmpty { return }
        try desk.set("case-pages", "{\"case\":\(caseId),\"rows\":\(writeRows(rows))}")
    }

    /// Once a local day after a refresh: the top five cited hosts are looked at, and those with
    /// a feed are kept as setting `cited` (scores.md 5).
    @MainActor
    public static func checkCited(_ desk: Desk, _ cited: [Cited], _ now: Date = Date()) async throws {
        let today = Clock.format(now, "yyyy-MM-dd")
        if try desk.setting("cited-day") == today { return }
        try desk.set("cited-day", today)
        let others = try Sources.others(desk)
        var rows: [Candidate] = []
        for c in cited.prefix(5) {
            do {
                let found = try await Sources.discover(c.url, others, false, { _ in })
                if let feed = found.first(where: { $0.state == "proposed" && $0.checked }) ?? found.first(where: { $0.state == "proposed" }) {
                    feed.why = "cited \(c.links) times by \(c.feeds) of your sources"
                    feed.checked = true
                    if feed.meta["site"] == nil { feed.meta["site"] = c.url }
                    rows.append(feed)
                }
            } catch where !Task.isCancelled {}
        }
        try desk.set("cited", writeRows(rows))
    }

    // ---- 1.6 Building it all -----------------------------------------------------------------

    /// The dismissed alert keys.
    public static func dismissed(_ desk: Desk) -> Set<String> {
        Set(DotnetText.split((try? desk.setting("dismissed-alerts")) ?? "", "\n").filter { !$0.isEmpty })
    }

    /// Dismisses an alert: its key joins `dismissed-alerts`, the last 200 kept.
    public static func dismiss(_ desk: Desk, _ key: String) throws {
        var keys = DotnetText.split(try desk.setting("dismissed-alerts"), "\n").filter { !$0.isEmpty && $0 != key }
        keys.append(key)
        try desk.set("dismissed-alerts", keys.suffix(200).joined(separator: "\n"))
    }

    /// Records, alerts, research tiles and cited hosts from what the desk holds.
    public static func build(_ desk: Desk, _ now: Date = Date()) throws -> ScoreBoard {
        let feeds = try desk.feeds()
        let articles = try desk.articles()
        let records = records(feeds, articles, now)
        let offset = TimeInterval(TimeZone.current.secondsFromGMT(for: now))
        let calls = try desk.calls(now.addingTimeInterval(-400 * day))
        return ScoreBoard(
            built: now,
            records: Dictionary(records.map { ($0.feed, $0) }, uniquingKeysWith: { a, _ in a }),
            alerts: alerts(feeds, records, articles, now, offset, dismissed(desk)),
            research: research(calls, try desk.runCases(), now, offset),
            cited: cited(feeds, articles, now),
            calls: calls.filter { (date($0.at) ?? .distantPast) >= now.addingTimeInterval(-30 * day) })
    }
}
