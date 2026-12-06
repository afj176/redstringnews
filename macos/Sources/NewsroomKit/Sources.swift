// windows/Newsroom/Sources.cs (sources.md): finding, checking and following sources — what a paste
// is, which feeds a site has, whether a feed is alive and original, and which outlets, records and
// searches fit a beat. The pure parts (§2, §3) are checked offline; the lookups (§4) go through the
// research client. Lookups run on the main actor, so every desk call and every change to a row
// happens there; only the network waits are elsewhere.
import Foundation

public enum PasteKind: Sendable, Equatable { case opml, many, url, name }

public struct Paste: Sendable, Equatable {
    public var kind: PasteKind
    public var values: [String]
    public init(kind: PasteKind, values: [String]) { self.kind = kind; self.values = values }
}

public struct Found: Sendable, Equatable {
    public var url: String
    public var title: String
    public init(_ url: String, _ title: String) { self.url = url; self.title = title }
}

public struct PageFacts: Sendable, Equatable {
    public var title: String
    public var site: String
    public var published: String
    public var body: String
    public var words: Int
    public var isArticle: Bool
    public var language: String
    public var watch: [Found]
}

public struct FeedFacts: Sendable {
    public var title: String
    public var site: String
    public var language: String
    public var items: [Article]
    public var newest: Date?
    public var oldest: Date?
    public var dated: Int
    public var perDay: Double
    public var stale: Bool
}

public struct Copying: Sendable, Equatable {
    public var share: Double
    public var considered: Int
    public var of: String
    public init(_ share: Double, _ considered: Int, _ of: String) { self.share = share; self.considered = considered; self.of = of }
}

/// A source to propose that is not an outlet: a records feed or a search (sources.md 3.5).
public struct Plan: Sendable, Equatable {
    public var url: String
    public var kind: String
    public var name: String
    public var why: String
    public var scope: String
    public var needs: Bool = false
}

/// One proposed row of the add box or the first-run proposal (sources.md 4.1). Rows are changed
/// on the main actor only.
public final class Candidate: @unchecked Sendable {
    static let counter = Locked(0)

    /// A number that stays with this row for its life (the interface keys rows by it).
    public let uid: Int
    public var url = ""
    public var kind = "feed"
    public var name = ""
    public var detail = ""
    public var metric = ""
    public var tone = "plain"
    public var state = "checking"
    public var checked = false
    public var why = ""
    public var meta: [String: String] = [:]
    public var page: Research.Page?
    public var titles: [String] = []
    public var copy: Copying?
    public var perDay = 0.0
    public var place: Area?
    public var order = 0

    public init(url: String = "", kind: String = "feed", name: String = "", detail: String = "", state: String = "checking",
                checked: Bool = false, why: String = "", meta: [String: String] = [:], order: Int = 0) {
        uid = Candidate.counter.with { $0 += 1; return $0 }
        self.url = url; self.kind = kind; self.name = name; self.detail = detail; self.state = state
        self.checked = checked; self.why = why; self.meta = meta; self.order = order
    }

    /// Takes what a check found, keeping this row's place in the list.
    public func take(_ c: Candidate) {
        (url, kind, name, detail, metric, tone, state, checked, why) = (c.url, c.kind, c.name, c.detail, c.metric, c.tone, c.state, c.checked, c.why)
        (meta, page, titles, copy, perDay, place) = (c.meta, c.page, c.titles, c.copy, c.perDay, c.place)
    }
}

public enum Sources {
    // ---- 2.1 What was pasted ---------------------------------------------------------------

    static let schemeRx = Rx(#"^https?://\S+$"#, ignoreCase: true)
    static let bareRx = Rx(#"^(?:[\p{L}\p{N}-]+\.)+\p{L}{2,}(?::\d+)?(?:[/?#]\S*)?$"#)
    static let tokenSplitRx = Rx(#"[\s,]+"#)

    public static func address(_ token: String) -> String? {
        schemeRx.isMatch(token) ? token : bareRx.isMatch(token) ? "https://" + token : nil
    }

    public static func classify(_ text: String) throws -> Paste {
        let t = DotnetText.trim(text)
        if t.isEmpty { throw NewsroomError.argument("Paste a site, a feed, an article, a document or a name.") }
        if t.hasPrefix("<") && DotnetText.containsIgnoreCase(t, "<opml") { return Paste(kind: .opml, values: [t]) }
        let tokens = tokenSplitRx.split(t).filter { !$0.isEmpty }
        if tokens.count >= 2 && tokens.allSatisfy({ address($0) != nil }) {
            var seen = Set<Units>()
            let distinct = tokens.map { address($0)! }.filter { seen.insert(Units($0)).inserted }
            return Paste(kind: .many, values: Array(distinct.prefix(500)))
        }
        if tokens.count == 1, let one = address(tokens[0]) { return Paste(kind: .url, values: [one]) }
        let name = Regexes.whitespace.replace(t, " ")
        return Paste(kind: .name, values: [DotnetText.prefix(name, 120)])
    }

    // ---- 2.2 Feeds a page links to ---------------------------------------------------------

    static let attributeRx = Rx(#"\b([\w:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#, ignoreCase: true)
    static let linkTagRx = Rx(#"<link\b[^>]*>"#, ignoreCase: true)
    static let anchorTagRx = Rx(#"<a\b[^>]*>"#, ignoreCase: true)
    static let feedTypes = ["application/rss+xml", "application/atom+xml", "application/rdf+xml", "application/xml", "text/xml"]
    static let feedPathRx = Rx(#"(^|/)(feed|rss|atom)(/|\.xml|\.rss|$)|\.rss$|/(rss|feed|atom)\.xml$|[?&]feed=(rss2?|atom)"#)
    static let notAFeedRx = Rx("comments|/wp-json/|oembed", ignoreCase: true)

    /// The attributes of a tag: names compared ignoring case, the first value wins, HTML-decoded.
    static func attributes(_ tag: String) -> [FoldedUnits: String] {
        var a: [FoldedUnits: String] = [:]
        for m in attributeRx.matches(tag) {
            let value = m.matched[2] ? m.group(2) : m.matched[3] ? m.group(3) : m.group(4)
            let key = FoldedUnits(m.group(1))
            if a[key] == nil { a[key] = HTML.decode(value) }
        }
        return a
    }

    static func hostOf(_ u: WebAddress) -> String {
        DotnetText.startsWithIgnoreCase(u.host, "www.") ? DotnetText.substring(u.host, from: 4) : u.host
    }

    /// `GetLeftPart(UriPartial.Authority)`: scheme, user info, host and port.
    static func authority(_ u: WebAddress) -> String {
        u.scheme + "://" + (u.userInfo.isEmpty ? "" : u.userInfo + "@") + u.host + (u.port.map { ":\($0)" } ?? "")
    }

    static func isWeb(_ u: WebAddress) -> Bool { u.scheme == "http" || u.scheme == "https" }

    public static func feedLinks(_ html: String, _ pageUrl: String) -> [Found] {
        guard let page = WebAddress.parse(pageUrl) else { return [] }
        var found: [Found] = []
        func add(_ href: String, _ title: String) {
            guard !DotnetText.trim(href).isEmpty, let u = Http.resolve(page, DotnetText.trim(href)) else { return }
            if !isWeb(u) || notAFeedRx.isMatch(u.absoluteUri) { return }
            if found.contains(where: { DotnetText.ordinalEquals($0.url, u.absoluteUri) }) { return }
            found.append(Found(u.absoluteUri, title))
        }
        for m in linkTagRx.matches(html) {
            let a = attributes(m.value)
            let rel = Regexes.whitespace.split(DotnetText.lowerInvariant(a[FoldedUnits("rel")] ?? "")).filter { !$0.isEmpty }
            let type = DotnetText.lowerInvariant(DotnetText.trim(a[FoldedUnits("type")] ?? ""))
            let href = a[FoldedUnits("href")] ?? ""
            if rel.contains("alternate") && feedTypes.contains(type) && !DotnetText.trim(href).isEmpty {
                add(href, DotnetText.trim(a[FoldedUnits("title")] ?? ""))
            }
        }
        let host = hostOf(page)
        for m in anchorTagRx.matches(html) {
            let a = attributes(m.value)
            guard let href = a[FoldedUnits("href")], let u = Http.resolve(page, DotnetText.trim(href)) else { continue }
            if !isWeb(u) { continue }
            let h = DotnetText.upperInvariant(hostOf(u))
            let sameSite = h == DotnetText.upperInvariant(host) || h == DotnetText.upperInvariant("feeds." + host) || h == DotnetText.upperInvariant("rss." + host)
            if sameSite && feedPathRx.isMatch(DotnetText.lowerInvariant(u.path + u.query)) { add(href, "") }
        }
        return Array(found.prefix(12))
    }

    // ---- 2.3 Where feeds usually are -------------------------------------------------------

    public static func guesses(_ url: String) -> [String] {
        guard let u = WebAddress.parse(url) else { return [] }
        let root = authority(u)
        return ["/feed", "/rss", "/feed.xml", "/rss.xml", "/atom.xml", "/index.xml", "/feeds/posts/default", "/?feed=rss2"].map { root + $0 }
    }

    // ---- 2.4 / 2.5 What a page is ---------------------------------------------------------

    static let contentRx = Rx(#"content=["']([^"']*)["']"#, ignoreCase: true)

    public static func meta(_ html: String, _ names: String...) -> String {
        for name in names {
            let m = Rx(#"<meta[^>]+(?:property|name|itemprop)=["']"# + Rx.escape(name) + #"["'][^>]*>"#, ignoreCase: true).firstMatch(html)
            if let content = contentRx.firstMatch(m?.value ?? ""), !DotnetText.trim(content.group(1)).isEmpty {
                return HTML.decode(DotnetText.trim(content.group(1)))
            }
        }
        return ""
    }

    public static let defaultWatch =
        "agendas?|minutes|meetings?|press|news ?releases?|notices?|bids?|procurement|tenders?|solicitations?|public notices?|council|board"

    static let defaultWords = watchWords([])

    public static func watchWords(_ topics: [Topic]) -> Rx {
        Rx(#"\b("# + ([defaultWatch] + topics.map(\.watch)).joined(separator: "|") + #")\b"#)
    }

    static let titleRx = Rx(#"<title[^>]*>(.*?)</title>"#, ignoreCase: true, singleline: true)
    static let wordRx = Rx(#"\S+"#)
    static let articleTypeRx = Rx(#""@type"\s*:\s*"(NewsArticle|Article|ReportageNewsArticle|AnalysisNewsArticle|BlogPosting)""#)
    static let langRx = Rx(#"<html\b[^>]*\blang\s*=\s*["']?([A-Za-z]{2,3})"#, ignoreCase: true)

    public static func facts(_ html: String, _ url: String) -> PageFacts {
        let u = WebAddress.parse(url)
        var title = meta(html, "og:title", "twitter:title")
        if title.isEmpty { title = Wire.plain(titleRx.firstMatch(html)?.group(1) ?? "") }
        var site = meta(html, "og:site_name", "application-name")
        if site.isEmpty { site = u.map(hostOf) ?? "" }
        let published = Clock.offsetToIso(meta(html, "article:published_time", "datePublished", "date", "dc.date", "pubdate")) ?? ""
        let body = Wire.readable(html)
        let words = wordRx.matches(body).count
        let article = DotnetText.upperInvariant(meta(html, "og:type")) == "ARTICLE"
            || !published.isEmpty
            || articleTypeRx.isMatch(html)
            || (DotnetText.length(body) >= 1500 && DotnetText.containsIgnoreCase(html, "<article"))
        let lang = langRx.firstMatch(html)
        return PageFacts(title: title, site: site, published: published, body: body, words: words, isArticle: article,
                         language: lang.map { DotnetText.lowerInvariant($0.group(1)) } ?? "",
                         watch: watchLinks(html, url, defaultWords))
    }

    static let watchAnchorRx = Rx(#"<a\b[^>]*?href\s*=\s*["']([^"']+)["'][^>]*>(.*?)</a>"#, ignoreCase: true, singleline: true)
    static let datedPathRx = Rx(#"/(19|20)\d{2}/\d{1,2}/"#)

    public static func watchLinks(_ html: String, _ url: String, _ words: Rx) -> [Found] {
        guard let page = WebAddress.parse(url) else { return [] }
        let host = DotnetText.upperInvariant(hostOf(page))
        let itself = page.withoutFragment.absoluteUri
        var found: [Found] = []
        for m in watchAnchorRx.matches(html) {
            guard var u = Http.resolve(page, DotnetText.trim(HTML.decode(m.group(1)))), isWeb(u) else { continue }
            u = u.withoutFragment
            if DotnetText.upperInvariant(hostOf(u)) != host || DotnetText.ordinalEquals(u.absoluteUri, itself) { continue }
            let text = Wire.plain(m.group(2))
            if !words.isMatch(DotnetText.lowerInvariant(text + " " + u.path)) { continue }
            // A story, not a page that changes: a dated path or a long slug.
            let segments = DotnetText.split(DotnetText.trimEnd(u.path, "/"), "/")
            let last = segments.last ?? ""
            if datedPathRx.isMatch(u.path) || last.utf16.filter({ $0 == 0x2D }).count >= 4 { continue }
            if found.contains(where: { DotnetText.ordinalEquals($0.url, u.absoluteUri) }) { continue }
            found.append(Found(u.absoluteUri, text.isEmpty ? u.path : short(text, 60)))
            if found.count == 6 { break }
        }
        return found
    }

    /// `s` when at most `n` long, else its first `n` characters with trailing whitespace removed, plus `…`.
    public static func short(_ s: String, _ n: Int) -> String {
        DotnetText.length(s) <= n ? s : DotnetText.trimEnd(DotnetText.prefix(s, n)) + "…"
    }

    // ---- 2.6 What a feed is ----------------------------------------------------------------

    /// `XDocument.Load` of text already decoded (DTD ignored, at most 3,000,000 characters).
    static func xml(_ text: String) throws -> XElement {
        if DotnetText.length(text) > 3_000_000 {
            throw NewsroomError.invalidData("The input document has exceeded a limit set by MaxCharactersInDocument.")
        }
        return try XML.load(Array(Wire.declared(text).utf8))
    }

    static func child(_ e: XElement?, _ name: String) -> XElement? { e?.children.first { $0.localName == name } }

    public static func describe(_ xml: String, _ feedUrl: String, _ now: Date) throws -> FeedFacts {
        let items = try Wire.parse(xml, feedUrl)
        let root = try Sources.xml(xml)
        let channel = child(root, "channel")
        let head = channel ?? root
        let title = Wire.plain(child(head, "title")?.value ?? "")
        var site = ""
        if let channel {
            site = DotnetText.trim(child(channel, "link")?.value ?? "")
        } else {
            site = root.children.first { $0.localName == "link" && ($0.attribute("rel") == nil || $0.attribute("rel") == "alternate") }?
                .attribute("href") ?? ""
        }
        if !site.isEmpty {
            guard let base = WebAddress.parse(feedUrl) else { throw NewsroomError.argument("Invalid URI: The format of the URI could not be determined.") }
            site = Http.resolve(base, site)?.absoluteUri ?? ""
        }
        var language = DotnetText.trim(child(channel, "language")?.value ?? "")
        if language.isEmpty { language = root.attribute("xml:lang") ?? root.attribute("lang") ?? "" }
        language = DotnetText.length(language) >= 2 ? DotnetText.lowerInvariant(DotnetText.prefix(language, 2)) : ""
        var dates: [Date] = []
        for item in root.descendants.filter({ $0.localName == "item" || $0.localName == "entry" }).prefix(60) {
            var raw: String? = nil
            for k in ["pubDate", "published", "updated", "date"] {
                if let v = item.children.first(where: { $0.localName == k })?.value, !DotnetText.isBlank(v) {
                    raw = v
                    break
                }
            }
            if let raw, let d = Clock.parse(raw)?.date(assume: .current) { dates.append(d) }
        }
        let newest = dates.max()
        let oldest = dates.min()
        let perDay = dates.count >= 2 ? Double(dates.count) / max(1, newest!.timeIntervalSince(oldest!) / 86400) : 0
        let stale = newest.map { $0 < now.addingTimeInterval(-30 * 86400) } ?? false
        return FeedFacts(title: title, site: site, language: language, items: items, newest: newest, oldest: oldest,
                         dated: dates.count, perDay: perDay, stale: stale)
    }

    /// A double as .NET writes `Math.Round(x, MidpointRounding.ToEven)`.
    static func rounded(_ x: Double) -> String { DotnetJSON.number(x.rounded(.toNearestOrEven)) }

    public static func cadence(_ perDay: Double) -> String {
        perDay >= 1 ? "~\(rounded(perDay)) a day"
            : perDay >= 1.0 / 7 ? "~\(rounded(perDay * 7)) a week"
            : perDay > 0 ? "now and then"
            : ""
    }

    // ---- 2.7 Copies ------------------------------------------------------------------------

    public static func copies(_ titles: [String], _ others: [(title: String, label: String)]) -> Copying {
        let them = others.map { (terms: Index.termSet($0.title), label: $0.label) }.filter { $0.terms.count >= 3 }
        var considered = 0
        var copies = 0
        var votes: [(label: String, count: Int)] = []
        for t in titles {
            let mine = Index.terms(t).map(Units.init)
            if mine.count < 3 { continue }
            considered += 1
            for o in them {
                let shared = mine.filter { o.terms.contains($0) }.count
                let union = mine.count + o.terms.count - shared
                if Double(shared) / Double(union) >= 0.6 {
                    copies += 1
                    if let i = votes.firstIndex(where: { DotnetText.ordinalEquals($0.label, o.label) }) {
                        votes[i].count += 1
                    } else {
                        votes.append((o.label, 1))
                    }
                    break
                }
            }
        }
        var top = ""
        var best = 0
        for v in votes where v.count > best { (top, best) = (v.label, v.count) }
        return Copying(considered == 0 ? 0 : Double(copies) / Double(considered), considered, top)
    }

    // ---- 2.8 Watching a page ---------------------------------------------------------------

    public static func changed(_ old: String, _ now: String) -> [String] {
        let before = Set(DotnetText.split(old, "\n").map { Units(DotnetText.trim($0)) })
        var seen = Set<Units>()
        return DotnetText.split(now, "\n").map(DotnetText.trim).filter { l in
            !l.isEmpty && !before.contains(Units(l)) && seen.insert(Units(l)).inserted
        }
    }

    // ---- 2.9 OPML ------------------------------------------------------------------------

    public static func opml(_ text: String) throws -> [Found] {
        let root: XElement
        do {
            root = try xml(text)
        } catch let e as NewsroomError where e.isValidation {
            throw NewsroomError.invalidData("That file lists no feeds.")
        }
        var found: [Found] = []
        for o in ([root] + root.descendants) where o.localName == "outline" {
            guard let url = o.attribute("xmlUrl"), let u = WebAddress.parse(DotnetText.trim(url)), isWeb(u) else { continue }
            if found.contains(where: { DotnetText.ordinalEquals($0.url, u.absoluteUri) }) { continue }
            let title = DotnetText.trim(o.attribute("title") ?? o.attribute("text") ?? "")
            found.append(Found(u.absoluteUri, title))
            if found.count == 500 { break }
        }
        if found.isEmpty { throw NewsroomError.invalidData("That file lists no feeds.") }
        return found
    }

    // ---- 2.10 Mix --------------------------------------------------------------------------

    public static let parts = ["local", "regional", "national", "wire", "records", "watch"]

    public static func part(_ f: Feed) -> String {
        switch f.meta["scope"] ?? "" {
        case "": return "national"
        case "search": return "records"
        case "doc": return "watch"
        case let s where parts.contains(s): return s
        default: return "national"
        }
    }

    public static func mix(_ feeds: [Feed]) -> [(part: String, count: Int)] {
        let enabled = feeds.filter(\.enabled)
        return parts.map { p in (p, enabled.filter { part($0) == p }.count) }
    }

    public static func mix(_ rows: [Candidate]) -> [(part: String, count: Int)] {
        parts.map { p in (p, rows.filter { $0.checked && partOf($0.meta["scope"] ?? "", $0.kind) == p }.count) }
    }

    static func partOf(_ scope: String, _ kind: String) -> String {
        switch scope {
        case "":
            switch kind {
            case "records", "search": return "records"
            case "watch", "doc": return "watch"
            default: return "national"
            }
        case "search": return "records"
        case "doc": return "watch"
        case let s where parts.contains(s): return s
        default: return "national"
        }
    }

    public static func legend(_ part: String, _ n: Int) -> String {
        switch part {
        case "national": return "\(n) national and world"
        case "records": return "\(n) records and searches"
        case "watch": return "\(n) watches and documents"
        default: return "\(n) \(part)"
        }
    }

    public static func thin(_ mix: [(part: String, count: Int)]) -> String {
        var m: [String: Int] = [:]
        for x in mix { m[x.part] = x.count }
        for p in ["local", "records", "regional", "watch"] where (m[p] ?? 0) == 0 { return p }
        return ""
    }

    // ---- 3.5 / 3.6 Plans -------------------------------------------------------------------

    /// `Uri.EscapeDataString(s.Trim())`.
    static func e(_ s: String) -> String { Http.escapeData(DotnetText.trim(s)) }

    public static func gdelt(_ q: String) -> String {
        "https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=rss&maxrecords=50&sort=datedesc&timespan=1w&query=" + e(q)
    }

    static func words(_ slug: String) -> String {
        DotnetText.split(slug, "-").map { w in
            w.isEmpty ? w : DotnetText.upperInvariant(DotnetText.prefix(w, 1)) + DotnetText.substring(w, from: 1)
        }.joined(separator: " ")
    }

    static func distinct(_ s: [String]) -> [String] {
        var seen = Set<Units>()
        return s.filter { seen.insert(Units($0)).inserted }
    }

    public static func plans(_ places: [Area], _ topics: [Topic]) -> [Plan] {
        var plans: [Plan] = []
        let terms = Array(distinct(topics.flatMap(\.terms)).prefix(6))
        for p in places {
            let q = "\"\(p.name)\"" + (terms.isEmpty ? "" : " (" + terms.joined(separator: " OR ") + ")")
            plans.append(Plan(url: gdelt(q), kind: "search", name: "News mentioning \(p.name)", why: "worldwide news search", scope: "search"))
        }
        let us = places.contains { $0.country == "US" }
        if us {
            for slug in distinct(topics.flatMap(\.federal)).prefix(6) {
                plans.append(Plan(url: "https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bagencies%5D%5B%5D=\(slug)",
                                  kind: "records", name: "Federal Register: \(words(slug))", why: "federal rules and notices", scope: "records"))
            }
        }
        if us && topics.contains(where: \.courts) {
            for p in places where !p.isCountry {
                plans.append(Plan(url: "https://www.courtlistener.com/feed/search/?type=o&q=" + e("\"" + p.name + "\""),
                                  kind: "records", name: "Court opinions mentioning \(p.name)", why: "court opinions", scope: "records"))
            }
        }
        if places.contains(where: { $0.country == "GB" }) {
            for t in topics where !t.govuk.isEmpty {
                plans.append(Plan(url: "https://www.gov.uk/search/news-and-communications.atom?keywords=" + e(t.govuk),
                                  kind: "records", name: "GOV.UK: \(t.label)", why: "government announcements", scope: "records"))
            }
        }
        var seen = Set<Units>()
        return plans.filter { seen.insert(Units($0.url)).inserted }
    }

    public static func quoted(_ name: String) -> String {
        name.contains(" ") && !name.contains("\"") ? "\"\(name)\"" : name
    }

    public static func namePlans(_ name: String, _ cik: String, _ secContact: String) -> [Plan] {
        let q = quoted(name)
        var plans = [
            Plan(url: gdelt(q), kind: "search", name: "News mentioning \(name)", why: "worldwide news search", scope: "search"),
            Plan(url: "https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bterm%5D=" + e(q), kind: "records",
                 name: "Federal Register mentions of \(name)", why: "federal rules and notices", scope: "records"),
            Plan(url: "https://www.courtlistener.com/feed/search/?type=o&q=" + e(q), kind: "records",
                 name: "Court opinions mentioning \(name)", why: "court opinions", scope: "records"),
        ]
        if !cik.isEmpty {
            let url = "https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK=\(cik)&type=&dateb=&owner=include&count=40&output=atom"
            plans.append(DotnetText.trim(secContact).isEmpty
                ? Plan(url: url, kind: "records", name: "SEC filings by \(name)", why: "Add an SEC contact in Settings to follow filings", scope: "records", needs: true)
                : Plan(url: url, kind: "records", name: "SEC filings by \(name)", why: "company filings", scope: "records"))
        }
        return plans
    }

    // ---- Words shown in rows ---------------------------------------------------------------

    // English-only for now (sources.md §6): no other language is offered, proposed or translated.
    static let languageNames: [String: String] = ["en": "English"]

    public static func language(_ code: String) -> String { languageNames[code] ?? code }

    public static func ago(_ then: Date, _ now: Date) -> String {
        let seconds = now.timeIntervalSince(then)
        let minutes = seconds / 60, hours = seconds / 3600, days = seconds / 86400
        return minutes < 1 ? "just now"
            : hours < 1 ? "\(Int(minutes))m ago"
            : days < 1 ? "\(Int(hours))h ago"
            : days < 30 ? "\(Int(days))d ago"
            : Clock.format(then, "d MMM yyyy", zone: Clock.utc)
    }

    public static func join(_ parts: String...) -> String { join(parts) }
    public static func join(_ parts: [String]) -> String { parts.filter { !$0.isEmpty }.joined(separator: " · ") }

    /// `{n:N0}` in an English culture.
    static func n0(_ n: Int) -> String {
        let digits = Array(String(abs(n)))
        var out = ""
        for (i, d) in digits.enumerated() {
            if i > 0 && (digits.count - i) % 3 == 0 { out += "," }
            out.append(d)
        }
        return (n < 0 ? "-" : "") + out
    }

    // ---- Meta JSON (1.2) -------------------------------------------------------------------

    public static let metaKeys = ["scope", "place", "country", "language", "owner", "site", "why", "atlas"]

    /// A string literal as `JavaScriptEncoder.UnsafeRelaxedJsonEscaping` writes it: only quotes,
    /// backslashes, control characters, line separators, private use, non-characters and
    /// characters outside the BMP are escaped.
    static func relaxedQuote(_ s: String) -> String {
        var out = "\""
        let hex = Array("0123456789ABCDEF")
        func u(_ c: UInt16) {
            out += "\\u" + String([hex[Int(c >> 12)], hex[Int((c >> 8) & 15)], hex[Int((c >> 4) & 15)], hex[Int(c & 15)]])
        }
        for c in s.utf16 {
            switch c {
            case 0x22: out += "\\\""
            case 0x5C: out += "\\\\"
            case 0x0A: out += "\\n"
            case 0x0D: out += "\\r"
            case 0x09: out += "\\t"
            case 0x08: out += "\\b"
            case 0x0C: out += "\\f"
            case 0x00..<0x20, 0x7F...0x9F, 0x2028, 0x2029, 0xD800...0xDFFF, 0xE000...0xF8FF, 0xFDD0...0xFDEF, 0xFFFE, 0xFFFF: u(c)
            default: out += DotnetText.string([c])
            }
        }
        return out + "\""
    }

    public static func writeMeta(_ meta: [String: String]) -> String {
        let members = metaKeys.compactMap { k -> String? in
            guard let v = meta[k], !v.isEmpty else { return nil }
            return relaxedQuote(k) + ":" + relaxedQuote(v)
        }
        return "{" + members.joined(separator: ",") + "}"
    }

    public static func readMeta(_ json: String) -> [String: String] {
        var meta: [String: String] = [:]
        guard let v = try? DotnetJSON.parse(json), let members = v.members else { return meta }
        for m in members { if let s = m.value.string { meta[m.key] = s } }
        return meta
    }

    // ---- 4 Looking things up ---------------------------------------------------------------

    /// What one fetch gave back: final address, media type and text.
    public struct Fetched: Sendable {
        public var url: WebAddress
        public var media: String
        public var text: String
        public var pdf: Bool
    }

    /// A counting async lock (`SemaphoreSlim(n, n)`).
    actor Limit {
        private var free: Int
        private var waiting: [CheckedContinuation<Void, Never>] = []
        init(_ n: Int) { free = n }
        func enter() async {
            if free > 0 {
                free -= 1
                return
            }
            await withCheckedContinuation { waiting.append($0) }
        }
        func leave() {
            if waiting.isEmpty { free += 1 } else { waiting.removeFirst().resume() }
        }
    }

    static let six = Limit(6)

    /// One discovery fetch: at most 6 at once, each given up after `seconds` (4.2). Past the
    /// limit the work is cancelled and `NewsroomError.timeout` is thrown (C#: a linked token
    /// with `CancelAfter`, so a `TaskCanceledException` the caller counts as no answer).
    static func limited<T: Sendable>(_ seconds: Int = 12, _ work: @escaping @Sendable () async throws -> T) async throws -> T {
        await six.enter()
        do {
            try Task.checkCancellation()
            let r = try await modelTimeout(Double(seconds), work)
            await six.leave()
            return r
        } catch {
            await six.leave()
            throw error
        }
    }

    /// Runs the works side by side on the main actor and returns their results in order (`Task.WhenAll`).
    @MainActor
    static func together<T: Sendable>(_ works: [@MainActor @Sendable () async throws -> T]) async throws -> [T] {
        // Started now, in order, on the main actor; awaited in order. A cancelled caller cancels them all.
        let tasks = works.map { w in Task { @MainActor in try await w() } }
        return try await withTaskCancellationHandler {
            var out: [T] = []
            for t in tasks { out.append(try await t.value) }
            return out
        } onCancel: {
            for t in tasks { t.cancel() }
        }
    }

    /// `HttpRequestException`, a timeout (`TaskCanceledException`) or `IOException`.
    static func unanswered(_ e: Error) -> Bool {
        guard !Task.isCancelled, let x = e as? NewsroomError else { return false }
        switch x {
        case .http, .timeout, .io: return true
        default: return false
        }
    }

    /// The same, or `InvalidDataException` (also an XML error).
    static func unanswered(orInvalid e: Error) -> Bool {
        if unanswered(e) { return true }
        if Task.isCancelled { return false }
        if case .invalidData = e as? NewsroomError { return true }
        return false
    }

    /// `XmlException`, `InvalidDataException`, `ArgumentException` or `UriFormatException`.
    static func unreadable(_ e: Error) -> Bool {
        guard !Task.isCancelled, let x = e as? NewsroomError else { return false }
        switch x {
        case .invalidData, .argument: return true
        default: return false
        }
    }

    /// `HttpRequestException`, `InvalidDataException`, a JSON error or a timeout
    /// (`TaskCanceledException` while the caller's token is not cancelled; URLSession time-outs
    /// arrive as `.timeout`).
    static func unreachable(_ e: Error) -> Bool {
        if Task.isCancelled { return false }
        if e is JSONError { return true }
        guard let x = e as? NewsroomError else { return false }
        switch x {
        case .http, .invalidData, .timeout: return true
        default: return false
        }
    }

    /// How long one fetch may take (4.2): GDELT's searches are slow, so 90 seconds; else 12.
    public static func patience(_ url: String) -> Int {
        guard let u = WebAddress.parse(url) else { return 12 }
        return DotnetText.upperInvariant(u.host) == "API.GDELTPROJECT.ORG" ? 90 : 12
    }

    static let feedTextRx = Rx(#"<(rss|feed|rdf:RDF)\b"#, ignoreCase: true)

    static func isFeedText(_ text: String) -> Bool {
        let t = DotnetText.trimStart(text)
        return feedTextRx.isMatch(DotnetText.length(t) > 600 ? DotnetText.prefix(t, 600) : t)
    }

    static func uriHost(_ url: String) -> String { WebAddress.parse(url)?.host ?? url }

    /// 4.2: fetch and judge one feed. Fills the candidate and returns it.
    @MainActor @discardableResult
    public static func checkFeed(_ c: Candidate, _ others: [(title: String, label: String)]) async throws -> Candidate {
        do {
            let url = c.url
            let got = try await limited(patience(c.url)) { try await Research.fetchText(url) }
            let facts = try describe(got.text, c.url, Date())
            judge(c, facts, others)
        } catch let error where unanswered(error) {
            leave(c, "didn't answer")
        } catch let error where unreadable(error) {
            leave(c, "not a feed")
        }
        return c
    }

    static func leave(_ c: Candidate, _ why: String) {
        c.state = "left"
        c.checked = false
        c.detail = why
        c.metric = ""
    }

    /// The verdict on a described feed (4.2), shared by every caller.
    public static func judge(_ c: Candidate, _ facts: FeedFacts, _ others: [(title: String, label: String)]) {
        if c.name.isEmpty { c.name = facts.title.isEmpty ? uriHost(c.url) : facts.title }
        c.titles = facts.items.map(\.title)
        c.perDay = facts.perDay
        if !facts.language.isEmpty && c.meta["language"] == nil { c.meta["language"] = facts.language }
        if facts.items.isEmpty {
            leave(c, "no stories in it")
            return
        }
        if facts.stale {
            leave(c, "last story " + ago(facts.newest!, Date()))
            return
        }
        if !facts.language.isEmpty && facts.language != "en" {
            leave(c, "not in English")
            return
        }
        c.state = "proposed"
        c.detail = join(c.detail, cadence(facts.perDay))
        c.metric = facts.newest.map { "newest " + ago($0, Date()) } ?? ""
        c.tone = "plain"
        let copy = copies(c.titles, others)
        c.copy = copy
        if copy.share >= 0.5 && copy.considered >= 5 {
            c.metric = "\(rounded(copy.share * 100))% copies of \(copy.of)"
            c.tone = "warn"
        }
    }

    /// 4.3: a site's feeds. Returns the candidates found, best first and checked; or one page
    /// watch when the site has no feed.
    @MainActor
    public static func discover(_ siteUrl: String, _ others: [(title: String, label: String)], _ watchIfNone: Bool,
                                _ progress: (String) -> Void, knownFeed: String = "") async throws -> [Candidate] {
        // The atlas often knows an outlet's feed already (Wikidata P1019): when it is alive, that is it.
        if !knownFeed.isEmpty {
            let known = try await checkFeed(Candidate(url: knownFeed, meta: ["site": siteUrl]), others)
            if known.state == "proposed" {
                known.checked = true
                return [known]
            }
        }
        var found: [Found] = []
        var page: Fetched? = nil
        var pageTitle = ""
        var answered = true
        var silent = false
        do {
            let got = try await limited { try await Research.fetchText(siteUrl) }
            page = got
            if isFeedText(got.text) {
                found.append(Found(siteUrl, ""))
            } else if !got.pdf {
                found += feedLinks(got.text, got.url.absoluteUri)
                pageTitle = facts(got.text, got.url.absoluteUri).title
                if found.isEmpty && got.url.path != "/" {
                    let root = authority(got.url) + "/"
                    let home = try await limited { try await Research.fetchText(root) }
                    found += feedLinks(home.text, home.url.absoluteUri)
                }
            }
        } catch let error where unanswered(orInvalid: error) {
            // Many news sites turn programs away from their front page but still serve their
            // feeds to feed readers: the usual feed addresses are tried all the same, unless the
            // site gave no answer at all (a timeout or no connection), when they would only wait too.
            answered = page != nil
            // C#: TaskCanceledException, or HttpRequestException with no StatusCode (no
            // connection); a site that answered, even 403, still gets the guesses.
            switch error as? NewsroomError {
            case .timeout?, .http(_, .none)?: silent = page == nil
            default: silent = false
            }
        }
        let host = uriHost(siteUrl)
        if found.isEmpty && !silent {
            progress("Looking for a feed on \(host)…")
            // The usual addresses four at a time; the first in order that is a feed wins.
            let all = guesses(siteUrl)
            for start in stride(from: 0, to: all.count, by: 4) {
                let wave = Array(all[start..<min(start + 4, all.count)])
                let works: [@MainActor @Sendable () async throws -> String?] = wave.map { guess in
                    {
                        do {
                            let g = try await limited { try await Research.fetchText(guess) }
                            return isFeedText(g.text) ? guess : nil
                        } catch let error where unanswered(orInvalid: error) {
                            return nil
                        }
                    }
                }
                if let hit = try await together(works).compactMap({ $0 }).first {
                    found.append(Found(hit, ""))
                    break
                }
            }
        }
        if found.isEmpty {
            if !watchIfNone || !answered {
                let none = Candidate(url: siteUrl, kind: "feed", name: host)
                leave(none, answered ? "no feed found" : "didn't answer")
                return [none]
            }
            return [Candidate(url: page?.url.absoluteUri ?? siteUrl, kind: "watch", name: pageTitle.isEmpty ? host : pageTitle,
                              detail: "no feed, so the page is watched for changes", state: "proposed", checked: true,
                              meta: ["scope": "watch", "site": siteUrl])]
        }
        progress("Checking \(found.count) feed\(found.count == 1 ? "" : "s") on \(host)…")
        let works: [@MainActor @Sendable () async throws -> Candidate] = found.prefix(6).enumerated().map { i, l in
            { try await checkFeed(Candidate(url: l.url, name: l.title, meta: ["site": siteUrl], order: i), others) }
        }
        let done = try await together(works)
        let best = Atlas.ordered(done.filter { $0.state == "proposed" }) { x, y in
            let a = x.copy?.share ?? 0, b = y.copy?.share ?? 0
            if a != b { return a < b }
            if x.perDay != y.perDay { return x.perDay > y.perDay }
            if x.order != y.order { return x.order < y.order }
            return nil
        }.first
        for c in done {
            c.checked = c === best
            if c !== best && c.state == "proposed" { c.why = "another feed on the same site" }
        }
        return Atlas.ordered(done) { x, y in
            let a = x === best ? 0 : 1, b = y === best ? 0 : 1
            if a != b { return a < b }
            if x.order != y.order { return x.order < y.order }
            return nil
        }
    }

    /// Titles already on the desk from other hosts, for spotting copies (4.2).
    public static func others(_ desk: Desk, _ exceptHost: String? = nil) throws -> [(title: String, label: String)] {
        let except = exceptHost.flatMap { WebAddress.parse("https://" + $0) }.map { DotnetText.upperInvariant(hostOf($0)) }
        return Array(try desk.recentTitles(600)
            .map { a in (title: a.title, label: WebAddress.parse(a.url).map { hostOf($0) } ?? "") }
            .filter { except == nil || DotnetText.upperInvariant($0.label) != except! }
            .prefix(500))
    }

    // ---- 4.4 The add box -------------------------------------------------------------------

    /// What the add box found, streamed: the header once, rows as they come. Changed on the main
    /// actor only.
    public final class Lookup: @unchecked Sendable {
        public var header = ""
        public private(set) var rows: [Candidate] = []
        public var progress = ""
        public var done = false
        public var changed: () -> Void = {}

        public init() {}

        public func add(_ c: Candidate) {
            c.order = rows.count
            rows.append(c)
            changed()
        }

        public func say(_ text: String) {
            progress = text
            changed()
        }
    }

    /// Rows already checked for an earlier answer, by outlet site or URL (4.5).
    public final class Known: @unchecked Sendable {
        public var rows: [String: Candidate] = [:]
        public init() {}
        public subscript(_ key: String) -> Candidate? {
            get { rows[key] }
            set { rows[key] = newValue }
        }
    }

    @MainActor
    public static func resolve(_ desk: Desk, _ text: String, _ into: Lookup, _ languages: [String]) async throws {
        let paste = try classify(text)
        var failure: Error? = nil
        do {
            switch paste.kind {
            case .url:
                do {
                    try await resolveUrl(desk, paste.values[0], into, languages)
                } catch let error where into.rows.isEmpty && unanswered(orInvalid: error) {
                    into.header = "That address didn't answer."
                    into.add(Candidate(url: paste.values[0], name: uriHost(paste.values[0]), detail: errorMessage(error), state: "left"))
                }
            case .many:
                into.header = "\(paste.values.count) addresses."
                try await resolveMany(desk, paste.values.map { Found($0, "") }, into)
            case .opml:
                let list = try opml(paste.values[0])
                into.header = "A feed list with \(list.count) feeds."
                try await resolveMany(desk, list, into)
            case .name:
                try await resolveName(desk, paste.values[0], into, languages)
            }
        } catch {
            failure = error
        }
        // A row found along the way that the desk already follows is shown as yours.
        for c in into.rows where c.state == "proposed" && ["feed", "records", "search", "watch"].contains(c.kind) && !c.url.isEmpty {
            if (try? desk.isYours(c.url)) == true {
                c.state = "yours"
                c.checked = false
                c.detail = "you already follow this"
            }
        }
        into.done = true
        into.say("checked live just now")
        if let failure { throw failure }
    }

    static func yours(_ name: String) -> Candidate { Candidate(kind: "feed", name: name, state: "yours") }

    @MainActor
    static func resolveUrl(_ desk: Desk, _ url: String, _ into: Lookup, _ languages: [String]) async throws {
        let u = try Desk.webUrl(url)
        if try desk.isYours(u.absoluteUri) {
            into.header = "You already follow this."
            into.add(yours(u.host))
            return
        }
        into.say("Reading \(u.host)…")
        let others = try Sources.others(desk, hostOf(u))
        let got = try await Research.fetchText(u.absoluteUri)
        if got.pdf {
            let page = try await Research.open(u.absoluteUri)
            into.header = "A document."
            let c = Candidate(url: page.url, kind: "doc", name: page.title,
                              detail: "kept as a primary document · \(n0(wordRx.matches(page.body).count)) words",
                              state: "proposed", checked: true, meta: ["scope": "doc"])
            c.page = page
            into.add(c)
            return
        }
        if isFeedText(got.text) {
            into.header = "A feed."
            let c = Candidate(url: u.absoluteUri, kind: "feed", checked: true)
            judge(c, try describe(got.text, u.absoluteUri, Date()), others)
            c.checked = c.state == "proposed"
            into.add(c)
            return
        }
        let facts = Sources.facts(got.text, got.url.absoluteUri)
        let root = authority(got.url) + "/"
        if facts.isArticle {
            into.header = "An article."
            let date = facts.published.isEmpty ? "" : DotnetText.prefix(facts.published, 10)
            let story = Candidate(url: got.url.absoluteUri, kind: "story", name: facts.title.isEmpty ? got.url.host : facts.title,
                                  detail: join(facts.site, date, "\(n0(facts.words)) words"), state: "proposed", checked: true)
            story.page = Research.Page(title: facts.title, url: got.url.absoluteUri, body: facts.body,
                                       date: facts.published.isEmpty ? Clock.isoNow() : facts.published, image: "")
            into.add(story)
            let followed = try desk.followsHost(got.url.host)
            for c in try await discover(root, others, false, into.say) {
                if c.state == "left" { continue }
                if followed {
                    c.checked = false
                } else if c.checked {
                    c.why = "the site this story is from"
                }
                site(c, facts.site, root)
                into.add(c)
            }
        } else {
            into.header = got.url.path == "/" ? "A site." : "A page."
            for c in try await discover(got.url.absoluteUri, others, true, into.say) {
                site(c, facts.site, root)
                into.add(c)
            }
            for w in facts.watch.prefix(3) {
                if try !desk.isYours(w.url) { into.add(watch(w, false, "")) }
            }
        }
        try await neighbours(desk, got.url.host, into, languages, others)
    }

    static func site(_ c: Candidate, _ site: String, _ root: String) {
        if c.kind == "feed" && (c.name.isEmpty || c.name == uriHost(c.url)) && !site.isEmpty { c.name = site }
        if c.meta["site"] == nil { c.meta["site"] = root }
    }

    static func watch(_ w: Found, _ on: Bool, _ why: String) -> Candidate {
        Candidate(url: w.url, kind: "watch", name: w.title, detail: "watched for changes", state: "proposed", checked: on, why: why,
                  meta: ["scope": "watch"])
    }

    @MainActor
    static func neighbours(_ desk: Desk, _ host: String, _ into: Lookup, _ languages: [String],
                           _ others: [(title: String, label: String)]) async throws {
        guard let outlet = Atlas.byHost(host), outlet.lat != nil else { return }
        let place = Area(outlet.place, outlet.country, outlet.lat, outlet.lon)
        var near: [Pick] = []
        for p in Atlas.propose([place], languages) where p.scope == "local" && p.outlet.id != outlet.id {
            if near.count == 3 { break }
            if try !desk.followsHost(uriHost(p.outlet.site)) { near.append(p) }
        }
        if near.isEmpty { return }
        into.say("Looking for neighbours in \(outlet.place)…")
        let works: [@MainActor @Sendable () async throws -> [Candidate]] = near.map { p in
            { try await discover(p.outlet.site, others, false, { _ in }, knownFeed: p.outlet.feed) }
        }
        let found = try await together(works)
        for (i, list) in found.enumerated() {
            if let best = list.first(where: { $0.state == "proposed" }) {
                fromOutlet(best, near[i], languages)
                best.checked = false
                best.why = "also covers \(outlet.place)"
                into.add(best)
            }
        }
    }

    @MainActor
    static func resolveMany(_ desk: Desk, _ links: [Found], _ into: Lookup) async throws {
        let others = try Sources.others(desk)
        into.say("Checking \(links.count) feeds…")
        var works: [@MainActor @Sendable () async throws -> Candidate] = []
        for l in links {
            if try desk.isYours(l.url) {
                let row = yours(l.title.isEmpty ? uriHost(l.url) : l.title)
                works.append { row }
                continue
            }
            works.append {
                let c = try await checkFeed(Candidate(url: l.url, name: l.title), others)
                if c.state == "left" && c.detail == "not a feed" {
                    return try await discover(l.url, others, false, { _ in })[0]
                }
                c.checked = c.state == "proposed"
                return c
            }
        }
        for c in try await together(works) { into.add(c) }
    }

    static let placeWordsRx = Rx(#"\b(city|town|village|county|state|province|municipality|country|region|borough|district|capital|parish|township)\b"#)

    /// A Wikidata item as the add box needs it.
    public struct Entity: Sendable {
        public var id: String
        public var label: String
        public var description: String
        public var site: String
        public var lat: Double?
        public var lon: Double?
        public var cik: String
        public var kinds: [String]
    }

    public static func wikidata(_ name: String) async throws -> Entity? {
        let search = try await Research.jsonAt(
            "https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=3&format=json&search=" + e(name))
        let first = JSON.at(JSON.get(search, "search"), 0)
        guard let id = JSON.get(first, "id").map({ JSON.s($0) }) else { return nil }
        return try await item(id)
    }

    public static func item(_ id: String) async throws -> Entity? {
        let answer = try await Research.jsonAt(
            "https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels|descriptions|claims&languages=en&format=json&ids=\(id)")
        guard let e = JSON.path(answer, "entities", id) else { return nil }
        func value(_ p: String) -> JSONValue? {
            JSON.path(JSON.at(JSON.path(e, "claims", p), 0), "mainsnak", "datavalue", "value")
        }
        let coord = value("P625")
        let kinds = (JSON.path(e, "claims", "P31")?.array ?? [])
            .map { JSON.s(JSON.path($0, "mainsnak", "datavalue", "value", "id")) }
            .filter { !$0.isEmpty }
        return Entity(
            id: id,
            label: JSON.path(e, "labels", "en", "value").map { JSON.s($0) } ?? id,
            description: JSON.s(JSON.path(e, "descriptions", "en", "value")),
            site: JSON.s(value("P856")),
            lat: JSON.get(coord, "latitude")?.double,
            lon: JSON.get(coord, "longitude")?.double,
            cik: JSON.s(value("P5531")),
            kinds: kinds)
    }

    /// A place Wikidata knows, with the country of the nearest atlas town within 25 km.
    public static func nearest(_ name: String, _ lat: Double, _ lon: Double) -> Area {
        var best: (p: Area, d: Double)? = nil
        for p in Atlas.places where !p.isCountry {
            let d = Atlas.distance(lat, lon, p.lat!, p.lon!)
            // OrderBy is stable: the first of equal distances wins.
            if d <= 25 && (best == nil || d < best!.d) { best = (p, d) }
        }
        return Area(name, best?.p.country ?? "", lat, lon)
    }

    static let feedWordRx = Rx(#"\b(rss|feed|atom)\b"#, ignoreCase: true)

    /// A feed's title when it says something: not blank, not its host, no "RSS" or "feed".
    public static func plainly(_ title: String, _ url: String) -> String? {
        DotnetText.trim(title).isEmpty
            || DotnetText.upperInvariant(title) == DotnetText.upperInvariant(uriHost(url))
            || feedWordRx.isMatch(title)
            ? nil : DotnetText.trim(title)
    }

    static func isPlace(_ i: Entity) -> Bool { i.lat != nil && placeWordsRx.isMatch(i.description) }

    @MainActor
    static func resolveName(_ desk: Desk, _ name: String, _ into: Lookup, _ languages: [String]) async throws {
        let others = try Sources.others(desk)
        let first = DotnetText.trim(DotnetText.split(name, ",")[0])
        let exact = Atlas.findPlaces(first).first { DotnetText.upperInvariant($0.name) == DotnetText.upperInvariant(first) }
        if let exact {
            into.header = "A place."
            into.add(placeRow(exact))
        }
        into.say("Asking Wikidata about “\(name)”…")
        var item: Entity? = nil
        do {
            item = try await wikidata(name)
        } catch let error where unreachable(error) {}
        if let item, isPlace(item) {
            into.header = "A place."
            if exact == nil { into.add(placeRow(nearest(item.label, item.lat!, item.lon!))) }
            if !item.site.isEmpty {
                try await ownSite(desk, item.site, into, true, "\(item.label)'s own site", others, place: item.label)
            }
            return
        }
        let label = item?.label ?? name
        into.header = item == nil ? "A topic." : !item!.description.isEmpty ? "\(item!.label): \(item!.description)." : "\(item!.label)."
        if let item, !item.site.isEmpty {
            try await ownSite(desk, item.site, into, false, "its own site", others)
        }
        try await coverage(desk, label, into, others, languages)
        into.say("Checking public records…")
        let plans = namePlans(label, item?.cik ?? "", Research.secContact)
        let works: [@MainActor @Sendable () async throws -> Candidate] = plans.map { p in { try await planRow(p, others) } }
        for c in try await together(works) { into.add(c) }
        if let item {
            let list = item.kinds.contains("Q5") ? "campaign donations, LittleSis, Wikidata"
                : !item.cik.isEmpty || DotnetText.containsIgnoreCase(item.description, "company") ? "company registries, SEC filings, offshore leaks"
                : "federal spending, federal rules, court opinions"
            into.add(yours("Investigators already check \(list)"))
        }
    }

    public static func placeRow(_ s: Area) -> Candidate {
        let c = Candidate(kind: "place", name: "Build a wire for \(s.name)",
                          detail: s.isCountry ? "the whole country" : Atlas.countries[s.country] ?? "", state: "proposed")
        c.place = s
        return c
    }

    @MainActor
    static func ownSite(_ desk: Desk, _ site: String, _ into: Lookup, _ watchesOn: Bool, _ why: String,
                        _ others: [(title: String, label: String)], place: String = "") async throws {
        guard let u = WebAddress.parse(site), isWeb(u) else { return }
        // A place's own site is a public body: its feed is a record, and its rows carry its name.
        func named(_ name: String) -> String { place.isEmpty ? name : "\(place): \(name)" }
        into.say("Reading \(u.host)…")
        for c in try await discover(u.absoluteUri, others, false, into.say) {
            if c.state == "left" { continue }
            if c.checked { c.why = why }
            if c.meta["site"] == nil { c.meta["site"] = u.absoluteUri }
            if !place.isEmpty && c.kind == "feed" {
                c.kind = "records"
                c.name = named(plainly(c.name, c.url) ?? "news and notices")
                c.meta["scope"] = "records"
                c.meta["place"] = place
            }
            into.add(c)
        }
        do {
            let address = u.absoluteUri
            let home = try await limited { try await Research.fetchText(address) }
            for w in watchLinks(home.text, home.url.absoluteUri, defaultWords).prefix(4) {
                if try desk.isYours(w.url) { continue }
                let c = watch(w, watchesOn, why)
                c.name = named(c.name)
                if !place.isEmpty { c.meta["place"] = place }
                into.add(c)
            }
        } catch let error where unanswered(orInvalid: error) {}
    }

    /// 4.4 Name 2b: the outlets GDELT saw covering a name in the last three months.
    @MainActor
    static func coverage(_ desk: Desk, _ name: String, _ into: Lookup, _ others: [(title: String, label: String)],
                         _ languages: [String]) async throws {
        into.say("Asking GDELT who covered it…")
        let list: JSONValue
        do {
            list = try await Research.jsonAt(
                "https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=json&maxrecords=250&sort=datedesc&timespan=3m&query=" + e(quoted(name)))
        } catch let error where unreachable(error) {
            return
        }
        // Only outlets that write in English (GDELT names languages in English).
        let english = FoldedUnits("English")
        var counts: [(domain: String, n: Int)] = []
        for a in try JSON.arr(JSON.get(list, "articles")) {
            let d = JSON.s(JSON.get(a, "domain"))
            let lang = JSON.s(JSON.get(a, "language"))
            if d.isEmpty || (!lang.isEmpty && FoldedUnits(lang) != english) { continue }
            if let i = counts.firstIndex(where: { DotnetText.ordinalEquals($0.domain, d) }) {
                counts[i].n += 1
            } else {
                counts.append((d, 1))
            }
        }
        var eligible: [(domain: String, n: Int)] = []
        for c in counts where c.n >= 2 {
            if try !desk.followsHost(c.domain) { eligible.append(c) }
        }
        let top = Array(Atlas.ordered(eligible) { x, y in x.n != y.n ? x.n > y.n : nil }.prefix(8))
        if top.isEmpty { return }
        into.say("Finding feeds for \(top.count) outlets that covered it…")
        // Each outlet joins the list as soon as its feed is checked; the three that covered it
        // most (at least 3 times) are ticked.
        let works: [@MainActor @Sendable () async throws -> Bool] = top.enumerated().map { rank, t in
            {
                let outlet = Atlas.byHost(t.domain)
                let found = try await discover("https://\(t.domain)/", others, false, { _ in }, knownFeed: outlet?.feed ?? "")
                guard let best = found.first(where: { $0.state == "proposed" }) else { return false }
                if let outlet, best.name.isEmpty || best.name == uriHost(best.url) { best.name = outlet.name }
                best.why = "covered it \(t.n) times"
                if best.tone != "warn" { (best.metric, best.tone) = ("covered it \(t.n) times", "good") }
                best.checked = rank < 3 && t.n >= 3
                if best.meta["site"] == nil { best.meta["site"] = "https://\(t.domain)/" }
                into.add(best)
                return true
            }
        }
        _ = try await together(works)
    }

    @MainActor
    static func planRow(_ p: Plan, _ others: [(title: String, label: String)]) async throws -> Candidate {
        let c = Candidate(url: p.url, kind: p.kind, name: p.name, why: p.why, meta: ["scope": p.scope, "why": p.why])
        if p.needs {
            c.state = "needs"
            c.detail = p.why
            return c
        }
        try await checkFeed(c, others)
        if c.state == "left" && c.detail == "no stories in it" {
            c.state = "proposed"
            c.detail = "nothing yet; would watch for new ones"
            c.checked = false
        } else {
            c.checked = c.state == "proposed"
        }
        return c
    }

    static func fromOutlet(_ c: Candidate, _ p: Pick, _ languages: [String]) {
        let o = p.outlet
        c.name = o.name
        // The feed's own language first; else one the beat reads; else English; else the first listed.
        var language = c.meta["language"] ?? ""
        if language.isEmpty {
            language = o.languages.first { languages.contains($0) } ?? o.languages.first { $0 == "en" } ?? o.languages.first ?? ""
        }
        c.meta = ["scope": p.scope, "place": o.place, "country": o.country, "language": language, "owner": o.owner, "site": o.site, "atlas": o.id]
        let place = o.place.isEmpty ? (Atlas.countries[o.country] ?? o.country) : o.place
        let checkedDetail = c.detail
        c.detail = join(p.scope, place)
        if c.state == "proposed" {
            let every = Sources.cadence(c.perDay)
            if !every.isEmpty { c.detail = join(c.detail, every) }
        } else if c.state != "checking" {
            c.detail = checkedDetail
        }
    }

    // ---- 4.5 The first-run proposal --------------------------------------------------------

    public struct Beat: Sendable {
        public var places: [Area]
        public var topics: [Topic]
        public var languages: [String]
        public init(_ places: [Area], _ topics: [Topic], _ languages: [String]) {
            self.places = places; self.topics = topics; self.languages = languages
        }
    }

    final class Counter: @unchecked Sendable { var n = 0 }

    /// Proposes a whole wire for a beat (4.5). Every pick and plan is added at once as a `checking`
    /// row and filled in when its check ends, so the list grows and settles in front of the editor.
    /// Rows already checked for an earlier answer are reused by URL.
    @MainActor
    public static func propose(_ desk: Desk, _ beat: Beat, _ into: Lookup, _ known: Known) async throws {
        let others = try Sources.others(desk)
        into.header = ""
        let picks = Atlas.propose(beat.places, beat.languages)
        let plans = Sources.plans(beat.places, beat.topics)
        let total = picks.count + plans.count
        let done = Counter()
        into.say("Checking \(total) sources…")
        let tick: @MainActor @Sendable () -> Void = {
            done.n += 1
            into.say("Checking sources… \(done.n) of \(total)")
        }
        let languages = beat.languages

        // Every row joins the list now, in order; the checks run side by side afterwards.
        var outletWorks: [@MainActor @Sendable () async throws -> Candidate] = []
        for p in picks {
            let site = p.outlet.site
            if let seen = known[site] {
                into.add(seen)
                tick()
                outletWorks.append { seen }
                continue
            }
            let row = Candidate(url: site, name: p.outlet.name)
            fromOutlet(row, p, languages)
            if try desk.followsHost(uriHost(site)) {
                row.state = "yours"
                row.detail = "you already follow it"
                into.add(row)
                known[site] = row
                tick()
                outletWorks.append { row }
                continue
            }
            into.add(row)
            outletWorks.append {
                let found = try await discover(site, others, false, { _ in }, knownFeed: p.outlet.feed)
                let best = found.first { $0.state == "proposed" } ?? found[0]
                if best.state != "proposed" {
                    best.url = site
                    best.detail = best.detail == "didn't answer" ? "didn't answer" : "no feed found"
                }
                fromOutlet(best, p, languages)
                best.checked = best.state == "proposed"
                row.take(best)
                known[site] = row
                tick()
                return row
            }
        }
        var planWorks: [@MainActor @Sendable () async throws -> Candidate] = []
        for p in plans {
            if let seen = known[p.url] {
                into.add(seen)
                tick()
                continue
            }
            let row = Candidate(url: p.url, kind: p.kind, name: p.name, why: p.why, meta: ["scope": p.scope, "why": p.why])
            into.add(row)
            if try desk.isYours(p.url) {
                row.state = "yours"
                row.detail = "you already follow this"
                known[p.url] = row
                tick()
                continue
            }
            planWorks.append {
                row.take(try await planRow(p, others))
                known[p.url] = row
                tick()
                return row
            }
        }
        async let planned = together(planWorks)
        async let sites: Void = placeSites(desk, beat, others, into, known)

        let outlets = try await together(outletWorks)
        // A later pick that mostly repeats an earlier one is left out.
        var kept: [Candidate] = []
        for c in outlets where c.state == "proposed" {
            for k in kept {
                let copy = copies(c.titles, k.titles.map { (title: $0, label: k.name) })
                if copy.share >= 0.8 && copy.considered >= 5 {
                    c.state = "left"
                    c.checked = false
                    c.detail = "\(rounded(copy.share * 100))% copies of \(k.name)"
                    break
                }
            }
            if c.state == "proposed" { kept.append(c) }
        }
        into.changed()
        _ = try await planned
        try await sites
        into.done = true
        into.say("checked live just now")
    }

    /// The places' own websites (a town hall, a county): their feed when they have one, and the
    /// pages where agendas, minutes, notices and bids appear (4.5 step 3).
    @MainActor
    static func placeSites(_ desk: Desk, _ beat: Beat, _ others: [(title: String, label: String)], _ into: Lookup, _ known: Known) async throws {
        let words = watchWords(beat.topics)
        func fresh(_ url: String) -> Bool { known[url] == nil && !((try? desk.isYours(url)) ?? false) }
        for p in beat.places where !p.isCountry {
            do {
                into.say("Looking for \(p.name)'s own site…")
                let search = try await Research.jsonAt(
                    "https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=5&format=json&search=" + e(p.name))
                for hit in try JSON.arr(JSON.get(search, "search")) {
                    guard let id = JSON.get(hit, "id").map({ JSON.s($0) }), let item = try await Sources.item(id),
                          let lat = item.lat, let lon = item.lon, !item.site.isEmpty else { continue }
                    if Atlas.distance(p.lat!, p.lon!, lat, lon) > 30 { continue }
                    let why = "\(p.name)'s own site"
                    let feeds = try await discover(item.site, others, false, { _ in })
                    if let feed = feeds.first(where: { $0.state == "proposed" }), fresh(feed.url) {
                        feed.kind = "records"
                        feed.name = "\(p.name): \(plainly(feed.name, feed.url) ?? "news and notices")"
                        feed.why = why
                        feed.checked = true
                        feed.meta = ["scope": "records", "place": p.name, "country": p.country, "site": item.site, "why": why]
                        known[feed.url] = feed
                        into.add(feed)
                    }
                    let address = item.site
                    let home = try await limited { try await Research.fetchText(address) }
                    for w in watchLinks(home.text, home.url.absoluteUri, words).prefix(4) where fresh(w.url) {
                        let c = watch(w, true, why)
                        c.name = "\(p.name): \(w.title)"
                        c.detail = join("watched for changes", why)
                        c.meta["place"] = p.name
                        c.meta["country"] = p.country
                        c.meta["site"] = item.site
                        c.meta["why"] = why
                        known[w.url] = c
                        into.add(c)
                    }
                    break
                }
            } catch let error where unanswered(orInvalid: error) || unreachable(error) {}
        }
    }

    // ---- Following -------------------------------------------------------------------------

    /// Adds the checked rows (4.4 Following). Returns the new source ids and whether a story was added.
    public static func follow(_ desk: Desk, _ rows: [Candidate]) throws -> (ids: [Int64], story: Bool) {
        var ids: [Int64] = []
        var story = false
        for c in rows where c.checked && c.state == "proposed" {
            switch c.kind {
            case "story":
                if let page = c.page {
                    if try desk.addArticle(page.title, page.url, page.body, page.date) { story = true }
                }
            case "doc":
                if let doc = c.page {
                    try desk.keep(doc.title, doc.url, doc.body, doc.date)
                    if let d = try desk.addSource(doc.url, "doc", c.name, c.meta) {
                        try desk.feedEnabled(d, false)
                        ids.append(d)
                    }
                }
            case "feed", "records", "search", "watch":
                var meta = c.meta
                if !c.why.isEmpty && meta["why"] == nil { meta["why"] = c.why }
                if meta["scope"] == nil {
                    switch c.kind {
                    case "records": meta["scope"] = "records"
                    case "search": meta["scope"] = "search"
                    case "watch": meta["scope"] = "watch"
                    default: meta["scope"] = ""
                    }
                }
                if let id = try desk.addSource(c.url, c.kind, c.name, meta) { ids.append(id) }
            default:
                break
            }
        }
        return (ids, story)
    }

    // ---- 4.6 History -----------------------------------------------------------------------

    @MainActor
    public static func backfill(_ desk: Desk, _ ids: [Int64], _ progress: @escaping @Sendable (String) -> Void) async throws -> Int {
        let fresh = try await Wire.refresh(desk, progress: progress, only: Set(ids))
        let wanted = Set(ids)
        let rows = try desk.feeds().filter { wanted.contains($0.id) && ["feed", "records", "search"].contains($0.kind) }
        let since = Date().addingTimeInterval(-30 * 86400)
        let total = rows.count
        // Counts kept across the pieces, which run in their own tasks: (added, sources started).
        let tally = Locked((added: fresh, at: 0))
        // Each source is a piece (ui.md 4.5.3); HTTP, timeout, I/O, invalid-data, JSON and XML
        // errors fail only that piece, any other error ends the job.
        try await Pieces.each(rows, name: { "History: " + Desk.sourceName($0) }, body: { f in
            let at = tally.with { t in t.at += 1; return t.at }
            progress("History for \(Desk.sourceName(f)) (\(at) of \(total))")
            let index = try await Research.jsonAt(
                "https://web.archive.org/cdx/search/cdx?url=\(Sources.e(f.url))&output=json&from=\(Clock.format(since, "yyyyMMdd", zone: Clock.utc))&filter=statuscode:200&collapse=digest&limit=6")
            let stamps = (index.array ?? []).dropFirst().map { JSON.s(JSON.at($0, 1)) }.filter { !$0.isEmpty }
            var older = 0
            for stamp in stamps {
                let copy = try await Research.fetchText("https://web.archive.org/web/\(stamp)id_/\(f.url)")
                for a in try Wire.parse(copy.text, f.url) {
                    if let d = Clock.parse(a.date)?.date(assume: .current), d >= since, try desk.addArticle(a.title, a.url, a.body, a.date, feed: f.id, links: a.links) {
                        older += 1
                        tally.with { $0.added += 1 }
                    }
                }
            }
            return "\(older) older stories"
        }, failed: { _, error in
            errorMessage(error)
        }, when: { error in
            unanswered(orInvalid: error) || unreachable(error)
        })
        return tally.with { $0.added }
    }
}

extension Research {
    /// One GET through the research client (address guard, pacing, retries, SEC contact), not
    /// cached, read as text. Used to find and check sources (sources.md §4).
    public static func fetchText(_ address: String) async throws -> Sources.Fetched {
        let url = try Desk.webUrl(address)
        let res = try await send { HttpRequest("GET", url) }
        let type = res.mediaType
        var final = res.url
        if final.host == "web.archive.org" { final = url }
        let raw = res.body
        let pdf = type == "application/pdf" || raw.starts(with: Array("%PDF".utf8))
        return Sources.Fetched(url: final, media: type, text: pdf ? "" : String(decoding: raw, as: UTF8.self), pdf: pdf)
    }

    /// A JSON answer through the research client's one-hour cache.
    public static func jsonAt(_ url: String) async throws -> JSONValue { try await json(url) }
}
