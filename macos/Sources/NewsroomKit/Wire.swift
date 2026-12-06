// windows/Newsroom/Wire.cs: HTML to plain text, readable page text, the search terms every
// index and match uses, feed reading (Wire.Refresh, Wire.Parse, Wire.Extract) and the story
// clustering across publishers (Index.Leads). research.md 1.
import Foundation

public enum Wire {
    static let tagRx = Rx("<[^>]+>")
    static let dropRx = Rx(#"<(script|style|header|footer|nav|aside|form)\b[^>]*>.*?</\1>"#, ignoreCase: true, singleline: true)
    static let articleRx = Rx(#"<article\b[^>]*>(.*?)</article>"#, ignoreCase: true, singleline: true)
    static let paragraphRx = Rx(#"<(p|li|h[1-4]|td|blockquote)\b[^>]*>(.*?)</\1>"#, ignoreCase: true, singleline: true)
    static let citationRx = Rx(#"\[\s*(\d+|[a-z]|edit|citation needed)\s*\]"#)

    /// Tags removed, entities decoded, whitespace collapsed and trimmed.
    public static func plain(_ html: String) -> String {
        DotnetText.trim(Regexes.whitespace.replace(HTML.decode(tagRx.replace(html, " ")), " "))
    }

    /// The paragraphs of a page, inside its article element when it has one.
    public static func readable(_ html: String) -> String {
        let html = dropRx.replace(html, " ")
        var scope = html
        if let article = articleRx.firstMatch(html), DotnetText.length(article.group(1)) > 500 {
            scope = article.group(1)
        }
        var seen = Set<Units>()
        var paragraphs: [String] = []
        for m in paragraphRx.matches(scope) {
            let s = citationRx.replace(plain(m.group(2)), "")
            if DotnetText.length(s) > 35 && !s.contains("{{") && !s.contains("[[") && seen.insert(Units(s)).inserted {
                paragraphs.append(s)
            }
        }
        return DotnetText.prefix(paragraphs.joined(separator: "\n"), 18000)
    }
}

/// A cluster of reporting on one story (`Index.Leads`; the clustering lives with the research code).
public struct Lead: Sendable, Equatable {
    public let anchor: String
    public let sources: [Article]
    public let score: Double

    public init(anchor: String, sources: [Article], score: Double) {
        self.anchor = anchor
        self.sources = sources
        self.score = score
    }

    public var publishers: Int { Set(sources.map { Units($0.domain) }).count }
}

public enum Index {
    static let stop: Set<String> = Set("about after again against all also amid and any are around article back been before being but can could did does down each first for former friday from had has have her his how into its just latest like made make many may monday more most much new news not now off one only other our out over people report reports said says she should since some still such sunday than that the their them then there these they this those through thursday today too tuesday under update very was way wednesday were what when where which while who why will with world would year years yet you your saturday".split(separator: " ").map(String.init))

    static let termRx = Rx(#"[\p{L}\p{N}][\p{L}\p{N}-]{2,}"#)

    /// The search terms of a text: lower case words of three or more letters or digits, not
    /// stop words, each once, in order of first appearance (the order a .NET `HashSet` keeps).
    public static func terms(_ s: String) -> [String] {
        var seen = Set<Units>()
        var out: [String] = []
        for m in termRx.matches(DotnetText.lowerInvariant(s)) where !stop.contains(m.value) {
            if seen.insert(Units(m.value)).inserted { out.append(m.value) }
        }
        return out
    }

    /// `Terms(s)` as a set compared unit by unit (a .NET `HashSet<string>`).
    static func termSet(_ s: String) -> Set<Units> { Set(terms(s).map(Units.init)) }

    /// Sources ranked by shared terms, title words counting four times, newest first on ties.
    public static func search(_ rows: [Article], _ q: String, _ limit: Int = 12) -> [Article] {
        let terms = Index.termSet(q)
        let scored = rows.map { a -> (Article, Int) in
            (a, Index.terms(a.title).filter { terms.contains(Units($0)) }.count * 4 + Index.terms(a.body).filter { terms.contains(Units($0)) }.count)
        }.filter { terms.isEmpty || $0.1 > 0 }
        let sorted = scored.enumerated().sorted { x, y in
            if x.element.1 != y.element.1 { return x.element.1 > y.element.1 }
            // Dates are ISO text, where ordinal and culture order agree.
            let a = x.element.0.date, b = y.element.0.date
            if a != b { return DotnetText.ordinalLess(b, a) }
            return x.offset < y.offset
        }
        return sorted.prefix(max(0, limit)).map(\.element.0)
    }
}

/// `WebUtility.HtmlDecode`: named HTML 4 entities and numeric references that end in `;`.
public enum HTML {
    static let latin1 = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml"
    static let greekUpper = "Alpha Beta Gamma Delta Epsilon Zeta Eta Theta Iota Kappa Lambda Mu Nu Xi Omicron Pi Rho"
    static let greekUpper2 = "Sigma Tau Upsilon Phi Chi Psi Omega"
    static let greekLower = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigmaf sigma tau upsilon phi chi psi omega"
    static let others: [(String, UInt16)] = [
        ("quot", 34), ("amp", 38), ("apos", 39), ("lt", 60), ("gt", 62),
        ("OElig", 338), ("oelig", 339), ("Scaron", 352), ("scaron", 353), ("Yuml", 376), ("fnof", 402), ("circ", 710), ("tilde", 732),
        ("thetasym", 977), ("upsih", 978), ("piv", 982),
        ("ensp", 8194), ("emsp", 8195), ("thinsp", 8201), ("zwnj", 8204), ("zwj", 8205), ("lrm", 8206), ("rlm", 8207),
        ("ndash", 8211), ("mdash", 8212), ("lsquo", 8216), ("rsquo", 8217), ("sbquo", 8218), ("ldquo", 8220), ("rdquo", 8221),
        ("bdquo", 8222), ("dagger", 8224), ("Dagger", 8225), ("bull", 8226), ("hellip", 8230), ("permil", 8240), ("prime", 8242),
        ("Prime", 8243), ("lsaquo", 8249), ("rsaquo", 8250), ("oline", 8254), ("frasl", 8260), ("euro", 8364), ("image", 8465),
        ("weierp", 8472), ("real", 8476), ("trade", 8482), ("alefsym", 8501), ("larr", 8592), ("uarr", 8593), ("rarr", 8594),
        ("darr", 8595), ("harr", 8596), ("crarr", 8629), ("lArr", 8656), ("uArr", 8657), ("rArr", 8658), ("dArr", 8659),
        ("hArr", 8660), ("forall", 8704), ("part", 8706), ("exist", 8707), ("empty", 8709), ("nabla", 8711), ("isin", 8712),
        ("notin", 8713), ("ni", 8715), ("prod", 8719), ("sum", 8721), ("minus", 8722), ("lowast", 8727), ("radic", 8730),
        ("prop", 8733), ("infin", 8734), ("ang", 8736), ("and", 8743), ("or", 8744), ("cap", 8745), ("cup", 8746), ("int", 8747),
        ("there4", 8756), ("sim", 8764), ("cong", 8773), ("asymp", 8776), ("ne", 8800), ("equiv", 8801), ("le", 8804),
        ("ge", 8805), ("sub", 8834), ("sup", 8835), ("nsub", 8836), ("sube", 8838), ("supe", 8839), ("oplus", 8853),
        ("otimes", 8855), ("perp", 8869), ("sdot", 8901), ("lceil", 8968), ("rceil", 8969), ("lfloor", 8970), ("rfloor", 8971),
        ("lang", 9001), ("rang", 9002), ("loz", 9674), ("spades", 9824), ("clubs", 9827), ("hearts", 9829), ("diams", 9830),
    ]

    static let entities: [String: UInt16] = {
        var map: [String: UInt16] = [:]
        for (i, n) in latin1.split(separator: " ").enumerated() { map[String(n)] = UInt16(160 + i) }
        for (i, n) in greekUpper.split(separator: " ").enumerated() { map[String(n)] = UInt16(913 + i) }
        for (i, n) in greekUpper2.split(separator: " ").enumerated() { map[String(n)] = UInt16(931 + i) }
        for (i, n) in greekLower.split(separator: " ").enumerated() { map[String(n)] = UInt16(945 + i) }
        for (n, v) in others { map[n] = v }
        return map
    }()

    public static func decode(_ s: String) -> String {
        let u = Array(s.utf16)
        guard u.contains(0x26) else { return s }
        var out: [UInt16] = []
        out.reserveCapacity(u.count)
        var i = 0
        while i < u.count {
            let c = u[i]
            if c != 0x26 {
                out.append(c)
                i += 1
                continue
            }
            // The entity ends at the next ';' unless another '&' comes first.
            var end = i + 1
            while end < u.count && u[end] != 0x3B && u[end] != 0x26 { end += 1 }
            if end < u.count && u[end] == 0x3B {
                let entity = Array(u[(i + 1)..<end])
                if entity.count > 1 && entity[0] == 0x23 {
                    var value: UInt32? = nil
                    if entity[1] == 0x78 || entity[1] == 0x58 {
                        value = UInt32(DotnetText.string(Array(entity[2...])), radix: 16)
                    } else {
                        value = UInt32(DotnetText.string(Array(entity[1...])), radix: 10)
                    }
                    if let v = value, v > 0, v <= 0x10FFFF {
                        if v <= 0xFFFF {
                            out.append(UInt16(v))
                        } else {
                            let w = v - 0x10000
                            out.append(UInt16(0xD800 + (w >> 10)))
                            out.append(UInt16(0xDC00 + (w & 0x3FF)))
                        }
                    } else {
                        out.append(0x26)
                        out.append(contentsOf: entity)
                        out.append(0x3B)
                    }
                    i = end + 1
                    continue
                }
                if let v = entities[DotnetText.string(entity)] {
                    out.append(v)
                } else {
                    out.append(0x26)
                    out.append(contentsOf: entity)
                    out.append(0x3B)
                }
                i = end + 1
                continue
            }
            out.append(0x26)
            i += 1
        }
        return DotnetText.string(out)
    }

    /// `WebUtility.HtmlEncode`: `<`, `>`, `&`, `"`, `'` and Latin-1 160–255 as `&#N;`;
    /// characters outside the BMP as `&#N;`.
    public static func encode(_ s: String) -> String {
        var out = ""
        for scalar in s.unicodeScalars {
            switch scalar {
            case "<": out += "&lt;"
            case ">": out += "&gt;"
            case "&": out += "&amp;"
            case "\"": out += "&quot;"
            case "'": out += "&#39;"
            default:
                if (160...255).contains(scalar.value) || scalar.value > 0xFFFF {
                    out += "&#\(scalar.value);"
                } else {
                    out.unicodeScalars.append(scalar)
                }
            }
        }
        return out
    }
}

// ---- Feeds (research.md 1.2–1.6) ----------------------------------------------------------

extension Wire {
    /// The wire's own client: no address guard, system proxy, .NET's default redirects.
    static let client = HttpClient(HttpClientOptions(
        userAgent: "RedStringNews/1.0", timeout: 22, maxBytes: 3_000_000, maxRedirects: 50,
        guardAddresses: false, systemProxy: true))

    /// `HttpClient.GetStringAsync`: the text of a successful answer.
    static func getString(_ url: WebAddress) async throws -> String {
        let res = try await client.fetch(HttpRequest("GET", url))
        if !res.success { throw NewsroomError.http(Http.notSuccess(res.status)) }
        return res.text
    }

    /// The readable text of one story page, for adding it to the wire by hand.
    public static func extract(_ url: String) async throws -> String {
        let body = readable(try await getString(try Desk.webUrl(url)))
        if DotnetText.length(body) < 50 {
            throw NewsroomError.invalidData("This page has no readable article text.")
        }
        return body
    }

    /// Reads every enabled source and stores what is new, by kind (research.md 1.3, sources.md 4.7):
    /// documents are skipped, records and searches go through the research client, watched pages
    /// are compared with what was seen last. `only`, when given, limits it to those source ids.
    /// Returns how many articles were added.
    public static func refresh(_ desk: Desk, progress: @escaping @Sendable (String) -> Void, only: Set<Int64>? = nil) async throws -> Int {
        // Counts kept across the pieces, which run in their own tasks.
        let tally = Locked((count: 0, ok: 0))
        var errors: [String] = []
        // Each source is a piece of the job: stopping one skips it and the rest carry on (ui.md 4.5.3).
        let feeds = try desk.feeds().filter { $0.enabled && $0.kind != "doc" && (only == nil || only!.contains($0.id)) }
        try await Pieces.each(feeds, name: { Desk.sourceName($0) }, body: { feed in
            progress("Reading " + (try Desk.webUrl(feed.url)).host)
            let added: Int
            if feed.kind == "watch" {
                added = try await Wire.watch(desk, feed)
            } else {
                let xml = feed.kind == "records" || feed.kind == "search"
                    ? try await Research.fetchText(feed.url).text
                    : try await Wire.getString(try Desk.webUrl(feed.url))
                var n = 0
                for a in try Wire.parse(xml, feed.url) where try desk.addArticle(a.title, a.url, a.body, a.date, feed: feed.id, links: a.links) { n += 1 }
                added = n
                try desk.feedStatus(feed.id, "\(Http.shortTime(Date())) · \(added) new")
            }
            tally.with { $0.count += added; $0.ok += 1 }
            try desk.feedOk(feed.id)
            return "\(added) new"
        }, failed: { feed, error in
            try desk.feedStatus(feed.id, errorMessage(error))
            try desk.feedFailed(feed.id)
            errors.append(errorMessage(error))
            return errorMessage(error)
        })
        await findMoves(desk, only)
        let (count, ok) = tally.with { ($0.count, $0.ok) }
        if ok == 0 && !errors.isEmpty {
            throw NewsroomError.io("Feed refresh failed. " + errors[0])
        }
        return count
    }

    /// A feed that failed three times in a row may have moved: its site is searched for a feed,
    /// at most three a refresh, in id order; only enabled ones, and only the given ones when the
    /// refresh had a set (scores.md 1.4). Errors are ignored.
    @MainActor static func findMoves(_ desk: Desk, _ only: Set<Int64>?) async {
        guard let feeds = try? desk.feeds() else { return }
        func same(_ a: String, _ b: String) -> Bool {
            DotnetText.upperInvariant(DotnetText.trimEnd(a, "/")) == DotnetText.upperInvariant(DotnetText.trimEnd(b, "/"))
        }
        for f in feeds.filter({ $0.kind == "feed" && $0.enabled && $0.fails >= 3 && $0.moved.isEmpty && (only == nil || only!.contains($0.id)) }).prefix(3) {
            if Task.isCancelled { return }
            do {
                let u = try Desk.webUrl(f.url)
                let site = f.meta["site"].flatMap { $0.isEmpty ? nil : $0 } ?? Sources.authority(u) + "/"
                let others = try Sources.others(desk)
                let found = try await Sources.discover(site, others, false, { _ in })
                if let moved = found.first(where: { $0.state == "proposed" && !same($0.url, f.url) }) {
                    try desk.feedMoved(f.id, moved.url)
                }
            } catch {}
        }
    }

    /// A watched page: what is new on it since last time becomes a story (sources.md 4.7).
    static func watch(_ desk: Desk, _ feed: Feed) async throws -> Int {
        let body = try await Research.open(feed.url).body
        if feed.seen.isEmpty {
            try desk.watchSeen(feed.id, body)
            try desk.feedStatus(feed.id, "Watching since \(Http.shortTime(Date()))")
            return 0
        }
        let cut = DotnetText.prefix(body, 18000)
        let lines = Sources.changed(feed.seen, cut)
        if !DotnetText.ordinalEquals(cut, feed.seen) { try desk.watchSeen(feed.id, cut) }
        if lines.isEmpty {
            try desk.feedStatus(feed.id, "\(Http.shortTime(Date())) · nothing new")
            return 0
        }
        let added = try desk.addArticle(
            "\(Desk.sourceName(feed)): \(Sources.short(lines[0], 90))",
            changeUrl(feed.url, Date()),
            DotnetText.prefix(lines.joined(separator: "\n"), 18000),
            Clock.isoNow(), feed: feed.id)
        try desk.feedStatus(feed.id, "\(Http.shortTime(Date())) · changed")
        return added ? 1 : 0
    }

    static let hrefRx = Rx(#"<a\b[^>]*?\bhref\s*=\s*(?:"([^"]*)"|'([^']*)')"#, ignoreCase: true)

    /// The outbound links of a wire item's HTML (scores.md 1.2): `http(s)` links to other hosts
    /// than the item's (without `www.`), fragments removed, each once, at most 20, in order.
    public static func links(_ html: String, _ itemUrl: String) -> [String] {
        guard !html.isEmpty, let item = WebAddress.parse(itemUrl) else { return [] }
        let own = DotnetText.upperInvariant(Sources.hostOf(item))
        var out: [String] = []
        for m in hrefRx.matches(html) {
            let href = HTML.decode(m.matched[1] ? m.group(1) : m.group(2))
            guard let u = Http.resolve(item, DotnetText.trim(href)), u.scheme == "http" || u.scheme == "https" else { continue }
            if DotnetText.upperInvariant(Sources.hostOf(u)) == own { continue }
            let link = u.withoutFragment.absoluteUri
            if out.contains(where: { DotnetText.ordinalEquals($0, link) }) { continue }
            out.append(link)
            if out.count == 20 { break }
        }
        return out
    }

    /// The page address with `rsn-change={yyyyMMddHHmm UTC}` added as a query parameter.
    public static func changeUrl(_ url: String, _ utc: Date) -> String {
        let query = WebAddress.parse(url)?.query ?? ""
        return url + (query.isEmpty ? "?" : "&") + "rsn-change=" + Clock.format(utc, "yyyyMMddHHmm", zone: Clock.utc)
    }

    static let declarationRx = Rx(#"^(\s*<\?xml[^>]*?)encoding\s*=\s*["'][^"']*["']"#)

    /// The text is already decoded; a declared encoding no longer applies (StringReader), so the
    /// declaration is made to say UTF-8, the encoding the parser is given.
    static func declared(_ xml: String) -> String {
        declarationRx.replace(xml) { $0.group(1) + "encoding=\"UTF-8\"" }
    }

    /// The items of an RSS 0.9x/2.0, RSS 1.0 (RDF) or Atom feed, at most 60.
    public static func parse(_ xml: String, _ feed: String) throws -> [Article] {
        if DotnetText.length(xml) > 3_000_000 {
            throw NewsroomError.invalidData("The input document has exceeded a limit set by MaxCharactersInDocument.")
        }
        let root = try XML.load(Array(declared(xml).utf8))
        if !["rss", "feed", "RDF"].contains(root.localName) {
            throw NewsroomError.invalidData("Expected an RSS or Atom feed.")
        }
        guard let base = WebAddress.parse(feed) else {
            throw NewsroomError.argument("Invalid URI: The format of the URI could not be determined.")
        }
        var result: [Article] = []
        for item in root.descendants.filter({ $0.localName == "item" || $0.localName == "entry" }).prefix(60) {
            func field(_ keys: String...) -> String {
                for k in keys {
                    if let v = item.children.first(where: { $0.localName == k })?.value, !DotnetText.isBlank(v) { return v }
                }
                return ""
            }
            guard let link = item.children.first(where: { e in
                e.localName == "link" && (e.attribute("rel") == nil || e.attribute("rel") == "alternate")
            }) else { continue }
            guard let url = Http.resolve(base, link.attribute("href") ?? link.value), url.scheme == "http" || url.scheme == "https" else { continue }
            let title = plain(field("title"))
            if title.isEmpty { continue }
            let html = field("encoded", "content", "description", "summary")
            let body = plain(html)
            let date = Clock.offsetToIso(field("pubDate", "published", "updated", "date")) ?? Clock.isoNow()
            result.append(Article(id: 0, title: title, url: url.absoluteUri, body: DotnetText.prefix(body, 18000), date: date,
                                  links: links(html, url.absoluteUri).joined(separator: "\n")))
        }
        return result
    }
}

// ---- Story grouping across publishers (research.md 1.10) -----------------------------------

extension Index {
    /// `DateTime.TryParse(date, Invariant, AssumeUniversal | AdjustToUniversal)`, else 1970.
    static func when(_ date: String) -> Date {
        Clock.parse(date)?.date(assume: Clock.utc) ?? Date(timeIntervalSince1970: 0)
    }

    /// Clusters recent headlines by TF-IDF similarity across publishers. Two shared terms are
    /// required, so one common word ("government") cannot make a lead on its own.
    public static func leads(_ rows: [Article]) -> [Lead] {
        struct Row {
            let article: Article
            let terms: [String]
            let keys: [Units]
            let set: Set<Units>
            let time: Date
        }
        let corpus: [Row] = rows.prefix(500).map { a in
            let t = terms(a.title)
            let k = t.map(Units.init)
            return Row(article: a, terms: t, keys: k, set: Set(k), time: when(a.date))
        }.filter { $0.terms.count > 1 }
        if corpus.count < 2 { return [] }
        var df: [Units: Int] = [:]
        for p in corpus { for t in p.keys { df[t, default: 0] += 1 } }
        let n = Double(corpus.count)
        func idf(_ t: Units) -> Double { Foundation.log(1 + n / Double(df[t]!)) }
        let norms = corpus.map { p in sqrt(p.keys.reduce(0.0) { $0 + idf($1) * idf($1) }) }
        var postings: [Units: [Int]] = [:]
        for (i, p) in corpus.enumerated() {
            for t in p.keys where df[t]! > 1 { postings[t, default: []].append(i) }
        }
        let newest = corpus.map(\.time).max()!
        var candidates: [Lead] = []
        for i in 0..<corpus.count {
            var order: [Int] = []
            var shared: [Int: (count: Int, dot: Double)] = [:]
            for t in corpus[i].keys where df[t]! > 1 {
                for j in postings[t]! where j != i {
                    if shared[j] == nil { order.append(j) }
                    let (c, d) = shared[j] ?? (0, 0)
                    shared[j] = (c + 1, d + idf(t) * idf(t))
                }
            }
            typealias Member = (index: Int, count: Int, similarity: Double)
            var close: [Member] = []
            for j in order {
                let (c, d) = shared[j]!
                let similarity: Double = d / (norms[i] * norms[j])
                let days: Double = abs(corpus[j].time.timeIntervalSince(corpus[i].time)) / 86400
                if c >= 2 && similarity >= 0.22 && days <= 14 { close.append((index: j, count: c, similarity: similarity)) }
            }
            let members: [Member] = close.enumerated().sorted { (a: (offset: Int, element: Member), b: (offset: Int, element: Member)) -> Bool in
                a.element.similarity != b.element.similarity ? a.element.similarity > b.element.similarity : a.offset < b.offset
            }.map { $0.element }
            var titles = Set<FoldedUnits>()
            var sources: [Article] = []
            for a in [corpus[i].article] + members.map({ corpus[$0.index].article }) where titles.insert(FoldedUnits(a.title)).inserted {
                sources.append(a)
            }
            let publishers = Set(sources.map { Units($0.domain) }).count
            if publishers < 2 { continue }
            var weighted: [(term: String, weight: Double, at: Int)] = []
            for (at, key) in corpus[i].keys.enumerated() {
                let having = members.filter { corpus[$0.index].set.contains(key) }.count
                if having > 0 { weighted.append((corpus[i].terms[at], idf(key) * Double(having), at)) }
            }
            weighted.sort { $0.weight != $1.weight ? $0.weight > $1.weight : $0.at < $1.at }
            let anchor = weighted.prefix(4).map(\.term)
            let age = newest.timeIntervalSince(corpus[i].time) / 86400
            let mean = members.map(\.similarity).reduce(0, +) / Double(members.count)
            let score = mean * log2(1 + Double(publishers)) * (1 + 0.5 * exp(-age / 3))
            candidates.append(Lead(anchor: anchor.joined(separator: " "), sources: sources, score: score))
        }
        var result: [Lead] = []
        let ranked = candidates.enumerated().sorted { $0.element.score != $1.element.score ? $0.element.score > $1.element.score : $0.offset < $1.offset }.map(\.element)
        for lead in ranked {
            let ids = Set(lead.sources.map(\.id))
            if result.contains(where: { r in r.sources.filter { ids.contains($0.id) }.count * 2 >= ids.count }) { continue }
            result.append(lead)
            if result.count == 16 { break }
        }
        return result
    }
}
