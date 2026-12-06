// Web research (windows/Newsroom/Research.cs, research.md 2–3): the guarded client, pacing,
// resting, the one-hour cache, search, pages, reference works and pictures. Only the public
// internet is reached; hosts that resolve to this computer or the local network are refused.
import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
#if canImport(PDFKit)
import PDFKit
#endif

/// A JSON parse error (`System.Text.Json.JsonException`), kept apart from invalid data because
/// the C# catches the two separately.
public struct JSONError: Error, LocalizedError, CustomStringConvertible, Sendable {
    public let message: String
    public init(_ message: String) { self.message = message }
    public var errorDescription: String? { message }
    public var description: String { message }
}

/// `JsonNode` helpers with the C# semantics. A JSON null is an absent node.
enum JSON {
    /// `JsonNode.Parse(text)`: JSON errors become `JSONError`; `null` is nil.
    static func parse(_ text: String) throws -> JSONValue? {
        do {
            let v = try DotnetJSON.parse(text)
            return v.isNull ? nil : v
        } catch let e as NewsroomError {
            throw JSONError(e.message)
        }
    }

    /// `n?.ToString() ?? ""`: a string's text, a number's or boolean's JSON, an object or
    /// array as indented JSON.
    static func s(_ n: JSONValue?) -> String {
        guard let n else { return "" }
        switch n {
        case .null: return ""
        case .string(let t): return t
        case .array, .object: return DotnetJSON.encodeIndented(n)
        default: return DotnetJSON.encode(n)
        }
    }

    /// `n?.AsArray() ?? []`.
    static func arr(_ n: JSONValue?) throws -> [JSONValue] {
        guard let n, !n.isNull else { return [] }
        guard let a = n.array else { throw NewsroomError.invalidOperation("The node must be of type 'JsonArray'.") }
        return a
    }

    /// `n?.AsObject()`, members in order (nil when absent).
    static func obj(_ n: JSONValue?) throws -> [JSONMember]? {
        guard let n, !n.isNull else { return nil }
        guard let m = n.members else { throw NewsroomError.invalidOperation("The node must be of type 'JsonObject'.") }
        return m
    }

    /// An array element, or nil when the array is shorter (or it is not an array).
    static func at(_ n: JSONValue?, _ i: Int) -> JSONValue? {
        guard let v = n?[i], !v.isNull else { return nil }
        return v
    }

    /// `n?[key]`, with a JSON null as nil.
    static func get(_ n: JSONValue?, _ key: String) -> JSONValue? {
        guard let v = n?[key], !v.isNull else { return nil }
        return v
    }

    /// `n?[a]?[b]…`.
    static func path(_ n: JSONValue?, _ keys: String...) -> JSONValue? {
        var v = n
        for k in keys { v = get(v, k) }
        return v
    }

    /// `node?.GetValue<int>()` for an index; nil when absent.
    static func int(_ n: JSONValue?) -> Int? { n?.int.map { Int($0) } }

    /// A NullReferenceException in the C# (`x!`).
    static var missing: NewsroomError { .invalidOperation("Object reference not set to an instance of an object.") }
}

extension Research {
    public static let agent = "RedStringNews/1.0 (desktop investigative newsroom)"

    static let secContactValue = Locked("")

    /// An optional contact address the editor gave for SEC's fair-access policy.
    public static var secContact: String {
        get { secContactValue.with { $0 } }
        set { secContactValue.with { $0 = newValue } }
    }

    static let web = HttpClient(HttpClientOptions(
        userAgent: agent, acceptLanguage: "en", timeout: 45, maxBytes: 10_000_000, maxRedirects: 6,
        guardAddresses: true, systemProxy: false))

    /// True for textual addresses on the public internet (research.md 2.2).
    public static func isPublic(_ address: String) -> Bool {
        guard var b = Http.addressBytes(address) else { return false }
        if b.count == 16 && b[0..<10].allSatisfy({ $0 == 0 }) && b[10] == 0xFF && b[11] == 0xFF {
            b = Array(b[12..<16])
        }
        if b.count == 4 {
            return !(b[0] == 0 || b[0] == 10 || b[0] == 127
                || b[0] >= 224
                || (b[0] == 169 && b[1] == 254)
                || (b[0] == 172 && b[1] >= 16 && b[1] < 32)
                || (b[0] == 192 && b[1] == 168)
                || (b[0] == 100 && b[1] >= 64 && b[1] < 128)
                || (b[0] == 198 && (b[1] == 18 || b[1] == 19)))
        }
        let zero = b.allSatisfy { $0 == 0 }
        let loopback = b[0..<15].allSatisfy { $0 == 0 } && b[15] == 1
        return !(zero || loopback
            || (b[0] == 0xFE && (b[1] & 0xC0) == 0x80)
            || (b[0] == 0xFE && (b[1] & 0xC0) == 0xC0)
            || b[0] == 0xFF
            || (b[0] & 0xFE) == 0xFC)
    }

    // ---- Pacing ---------------------------------------------------------------------

    static let spacing: [String: TimeInterval] = [
        "api.gdeltproject.org": 5.5,
        "nominatim.openstreetmap.org": 1.1,
        "html.duckduckgo.com": 2,
        "lite.duckduckgo.com": 2,
        "api.openverse.org": 1,
        "www.wikidata.org": 1,
        "commons.wikimedia.org": 0.35,
        "en.wikipedia.org": 0.35,
        "upload.wikimedia.org": 0.5,
        "web.archive.org": 1,
    ]
    static let lastCall = Locked<[String: Date]>([:])
    static let pace = AsyncGate()
    /// GDELT: one request at a time (research.md 2.3).
    static let single = AsyncGate()

    static func sleep(_ seconds: TimeInterval) async throws {
        if seconds > 0 { try await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000)) }
    }

    static func wait(_ u: WebAddress) async throws {
        guard let gap = spacing[u.host] else { return }
        await pace.enter()
        do {
            let due = (lastCall.with { $0[u.host] } ?? .distantPast).addingTimeInterval(gap).timeIntervalSinceNow
            try await sleep(due)
            lastCall.with { $0[u.host] = Date() }
            await pace.leave()
        } catch {
            await pace.leave()
            throw error
        }
    }

    // ---- Resting --------------------------------------------------------------------

    static let restingUntil = Locked<[String: Date]>([:])

    public static func rest(_ host: String, _ span: TimeInterval) {
        restingUntil.with { $0[host] = Date().addingTimeInterval(span) }
    }

    public static func resting(_ host: String) -> Bool {
        restingUntil.with { $0[host] }.map { $0 > Date() } ?? false
    }

    /// `Send`: resting, the SEC contact, pacing, and up to two retries on 429/5xx. Returns only
    /// successful answers.
    static func send(_ request: @escaping () throws -> HttpRequest) async throws -> HttpResponse {
        var attempt = 0
        while true {
            var message = try request()
            let host = message.url.host
            if resting(host) {
                let until = restingUntil.with { $0[host] } ?? Date()
                throw NewsroomError.http("\(host) asked us to slow down. It will be tried again after \(Http.shortTime(until)).", status: 429)
            }
            let contact = secContact
            if !contact.isEmpty && DotnetText.endsWithOrdinal(host, "sec.gov") {
                message.headers.append(("User-Agent", "RedStringNews/1.0 " + contact))
            }
            // GDELT counts its interval from the previous answer, and answers can take many
            // seconds: one request at a time, and the interval starts when the answer is in.
            let alone = host == "api.gdeltproject.org"
            if alone { await single.enter() }
            let res: HttpResponse
            do {
                try await wait(message.url)
                res = try await web.fetch(message)
            } catch {
                if alone {
                    lastCall.with { $0[host] = Date() }
                    await single.leave()
                }
                throw error
            }
            if alone {
                lastCall.with { $0[host] = Date() }
                await single.leave()
            }
            if attempt < 2 && (res.status == 429 || res.status >= 500) {
                let after = res.retryAfter ?? (DotnetText.containsOrdinal(host, "gdelt") ? 6.5 : 2 + Double(attempt) * 3)
                try await sleep(min(max(after, 1), 12))
                attempt += 1
                continue
            }
            if !res.success {
                if res.status == 429 {
                    rest(host, min(max(res.retryAfter ?? 120, 60), 600))
                }
                throw NewsroomError.http("\(host) answered \(res.status).", status: res.status)
            }
            return res
        }
    }

    // ---- Cache ----------------------------------------------------------------------

    static let answers = Locked<[Units: (at: Date, text: String)]>([:])
    static let fresh: TimeInterval = 3600

    static func remembered(_ key: String) -> String? {
        answers.with { a in
            guard let e = a[Units(key)], Date().timeIntervalSince(e.at) < fresh else { return nil }
            return e.text
        }
    }

    static func remember(_ key: String, _ text: String) {
        answers.with { a in
            if a.count >= 400 {
                for old in a.sorted(by: { $0.value.at < $1.value.at }).prefix(100) { a.removeValue(forKey: old.key) }
            }
            a[Units(key)] = (Date(), text)
        }
    }

    static func forget(_ key: String) {
        _ = answers.with { $0.removeValue(forKey: Units(key)) }
    }

    static func get(_ url: String) async throws -> String {
        if let known = remembered(url) { return known }
        let res = try await send { try HttpRequest("GET", url) }
        let text = res.text
        if !DotnetText.trim(text).isEmpty { remember(url, text) }
        return text
    }

    static func json(_ url: String) async throws -> JSONValue {
        var attempt = 0
        while true {
            let text = try await get(url)
            do {
                if !DotnetText.trim(text).isEmpty, let node = try JSON.parse(text) { return node }
            } catch is JSONError where attempt == 0 {}
            forget(url)
            if attempt > 0 {
                throw NewsroomError.invalidData("No usable answer from " + (WebAddress.parse(url)?.host ?? "") + ".")
            }
            try await sleep(1.5)
            attempt += 1
        }
    }

    static func e(_ s: String) -> String { Http.escapeData(DotnetText.trim(s)) }

    static func S(_ n: JSONValue?) -> String { JSON.s(n) }

    // ---- Search ---------------------------------------------------------------------

    static func hitJSON(_ h: WebHit) -> JSONValue {
        .object([JSONMember("Title", .string(h.title)), JSONMember("Url", .string(h.url)), JSONMember("Snippet", .string(h.snippet)),
                 JSONMember("Date", .string(h.date)), JSONMember("Site", .string(h.site))])
    }

    /// General web search: Brave when the editor added a key, DuckDuckGo's HTML pages otherwise.
    public static func web(_ query: String, _ braveKey: String) async throws -> [WebHit] {
        let key = "web:" + DotnetText.lowerInvariant(DotnetText.trim(query))
        if let known = remembered(key), let list = try? DotnetJSON.parse(known).array {
            return list.map { h in WebHit(title: S(h["Title"]), url: S(h["Url"]), snippet: S(h["Snippet"]), date: S(h["Date"]), site: S(h["Site"])) }
        }
        let found = try await search(query, braveKey)
        if !found.isEmpty { remember(key, DotnetJSON.encode(.array(found.map(hitJSON)))) }
        return found
    }

    static func search(_ query: String, _ braveKey: String) async throws -> [WebHit] {
        if !braveKey.isEmpty {
            do {
                let res = try await send {
                    try HttpRequest("GET", "https://api.search.brave.com/res/v1/web/search?count=10&q=" + e(query),
                                    headers: [("X-Subscription-Token", braveKey), ("Accept", "application/json")])
                }
                let json = try JSON.parse(res.text)
                let hits = try JSON.arr(JSON.path(json, "web", "results")).map { r in
                    WebHit(title: Wire.plain(S(r["title"])), url: S(r["url"]), snippet: Wire.plain(S(r["description"])),
                           date: S(r["page_age"]), site: S(JSON.path(r, "meta_url", "hostname")))
                }.filter { $0.url.hasPrefix("http") }
                if !hits.isEmpty { return hits }
            } catch let x as NewsroomError {
                guard case .http = x else { throw x }
            }
        }
        // DuckDuckGo has two keyless front ends. When one asks for a human check it is left
        // alone for half an hour and the other is tried; answering the check is not ours to do.
        var refused: String? = nil
        let fronts: [(String, (String) -> [WebHit])] = [("html.duckduckgo.com", parseDuckDuckGo), ("lite.duckduckgo.com", parseDuckDuckGoLite)]
        for (host, parse) in fronts {
            do {
                let answer = try await send {
                    try HttpRequest("POST", "https://\(host)/\(host.hasPrefix("lite") ? "lite" : "html")/",
                                    headers: [("Content-Type", "application/x-www-form-urlencoded")],
                                    body: HttpRequest.form([("q", query), ("kl", "wt-wt")]))
                }
                let html = answer.text
                let found = parse(html)
                if !found.isEmpty || !challenged(html) { return found }
                rest(host, 30 * 60)
                refused = "DuckDuckGo asked for a human check."
            } catch let x as NewsroomError {
                guard case .http(let m, _) = x else { throw x }
                refused = m
            }
        }
        throw NewsroomError.http((refused ?? "Web search failed.")
            + " Searching again later should work, or add a Brave Search key under Source wire → Web research.")
    }

    static func challenged(_ html: String) -> Bool {
        DotnetText.containsIgnoreCase(html, "anomaly") || DotnetText.containsIgnoreCase(html, "challenge-form")
    }

    static let liteSplitRx = Rx(#"(?=<a[^>]*class=['"]result-link['"])"#)
    static let liteLinkRx = Rx(#"href="([^"]+)"[^>]*class=['"]result-link['"][^>]*>(.*?)</a>"#, singleline: true)
    static let liteLinkRx2 = Rx(#"class=['"]result-link['"][^>]*href="([^"]+)"[^>]*>(.*?)</a>"#, singleline: true)
    static let liteSnippetRx = Rx(#"class=['"]result-snippet['"][^>]*>(.*?)</td>"#, singleline: true)
    static let htmlSplitRx = Rx(#"(?=<a[^>]*class="result__a")"#)
    static let htmlLinkRx = Rx(#"class="result__a"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#, singleline: true)
    static let htmlSnippetRx = Rx(#"class="result__snippet"[^>]*>(.*?)</a>"#, singleline: true)
    static let uddgRx = Rx(#"[?&]uddg=([^&]+)"#)

    static func duckHit(_ link: RxMatch, _ snippet: RxMatch?) -> WebHit? {
        var href = HTML.decode(link.group(1))
        if href.hasPrefix("//") { href = "https:" + href }
        if let redirect = uddgRx.firstMatch(href) { href = Http.unescapeData(redirect.group(1)) }
        guard let url = WebAddress.parse(href), url.scheme == "http" || url.scheme == "https",
              !DotnetText.endsWithOrdinal(url.host, "duckduckgo.com") else { return nil }
        return WebHit(title: Wire.plain(link.group(2)), url: url.absoluteUri, snippet: Wire.plain(snippet?.group(1) ?? ""),
                      date: "", site: DotnetText.replace(url.host, "www.", ""))
    }

    static func distinctHits(_ hits: [WebHit]) -> [WebHit] {
        var seen = Set<Units>()
        return Array(hits.filter { seen.insert(Units($0.url)).inserted }.prefix(10))
    }

    public static func parseDuckDuckGoLite(_ html: String) -> [WebHit] {
        var hits: [WebHit] = []
        for block in liteSplitRx.split(html).dropFirst() {
            guard let link = liteLinkRx.firstMatch(block) ?? liteLinkRx2.firstMatch(block) else { continue }
            if let h = duckHit(link, liteSnippetRx.firstMatch(block)) { hits.append(h) }
        }
        return distinctHits(hits)
    }

    public static func parseDuckDuckGo(_ html: String) -> [WebHit] {
        var hits: [WebHit] = []
        for block in htmlSplitRx.split(html).dropFirst() {
            guard let link = htmlLinkRx.firstMatch(block) else { continue }
            if let h = duckHit(link, htmlSnippetRx.firstMatch(block)) { hits.append(h) }
        }
        return distinctHits(hits)
    }

    /// Encyclopedia articles matching a query, for when general search is unavailable.
    public static func encyclopedia(_ query: String) async throws -> [WebHit] {
        let json = try await self.json("https://en.wikipedia.org/w/api.php?action=query&list=search&srlimit=8&srprop=snippet|timestamp&format=json&srsearch=" + e(query))
        return try JSON.arr(JSON.path(json, "query", "search")).map { r in
            let t = S(r["timestamp"])
            return WebHit(title: S(r["title"]), url: "https://en.wikipedia.org/wiki/" + Http.escapeData(DotnetText.replace(S(r["title"]), " ", "_")),
                          snippet: Wire.plain(S(r["snippet"])), date: DotnetText.length(t) >= 10 ? DotnetText.prefix(t, 10) : "", site: "en.wikipedia.org")
        }
    }

    static let gdeltPunctuationRx = Rx(#"[^\p{L}\p{N}\s'-]"#)

    /// Worldwide news coverage from the GDELT index, newest first.
    public static func news(_ query: String) async throws -> [WebHit] {
        let words = DotnetText.split(gdeltPunctuationRx.replace(query, " "), " ").filter { !$0.isEmpty }
        let terms = query.contains("\"") ? query
            : words.count > 1 && words.count <= 3 ? "\"" + words.joined(separator: " ") + "\""
            : words.prefix(8).joined(separator: " ")
        let json = try await self.json("https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=json&maxrecords=15&sort=datedesc&timespan=3m&query="
            + e(terms + " sourcelang:english"))
        return try JSON.arr(json["articles"]).map { a in
            WebHit(title: Wire.plain(S(a["title"])), url: S(a["url"]), snippet: S(a["sourcecountry"]), date: stamp(S(a["seendate"])), site: S(a["domain"]))
        }.filter { $0.url.hasPrefix("http") }
    }

    static func stamp(_ gdelt: String) -> String {
        DotnetText.length(gdelt) >= 8
            ? "\(DotnetText.prefix(gdelt, 4))-\(DotnetText.substring(gdelt, 4, 2))-\(DotnetText.substring(gdelt, 6, 2))" : gdelt
    }

    // ---- Pages ----------------------------------------------------------------------

    public struct Page: Sendable, Equatable {
        public var title: String
        public var url: String
        public var body: String
        public var date: String
        public var image: String

        public init(title: String, url: String, body: String, date: String, image: String) {
            self.title = title
            self.url = url
            self.body = body
            self.date = date
            self.image = image
        }
    }

    static let waybackRx = Rx("answered (401|403|429|451)|slow down")

    /// Reads a public web page as plain article text.
    public static func open(_ address: String) async throws -> Page {
        let url = try Desk.webUrl(DotnetText.trim(address))
        if let document = try await document(url) { return document }
        if (url.host == "en.wikipedia.org" || url.host == "en.m.wikipedia.org") && url.path.hasPrefix("/wiki/") {
            let title = DotnetText.replace(Http.unescapeData(DotnetText.substring(url.path, from: 6)), "_", " ")
            if let article = try await wikipediaPage(title) { return article }
        }
        do {
            let res = try await send { HttpRequest("GET", url) }
            return try read(res, url)
        } catch NewsroomError.http(let refused, _) where waybackRx.isMatch(refused) {
            // Many publishers turn away anything that is not a browser. The Wayback Machine's
            // copy of the same page is a fair stand-in, and is labelled as one.
            do {
                let year = Calendar(identifier: .gregorian).dateComponents(in: Clock.utc, from: Date()).year ?? 1970
                let copy = "https://web.archive.org/web/\(year)id_/\(url.absoluteUri)"
                let res = try await send { try HttpRequest("GET", copy) }
                var page = try read(res, url)
                page.title += " (Wayback Machine copy)"
                page.url = url.absoluteUri
                return page
            } catch let x as NewsroomError where !Task.isCancelled && x.isHttpOrInvalidData {
                throw NewsroomError.http(refused + " No archived copy could be read either.")
            }
        }
    }

    static let cloudRx = Rx(#"documentcloud\.org/documents/(\d+)"#)
    static let archiveDetailsRx = Rx(#"archive\.org/details/([^/?#]+)"#)

    /// The full text behind document viewers: DocumentCloud's text layer and the Internet
    /// Archive's OCR text.
    static func document(_ url: WebAddress) async throws -> Page? {
        do {
            if let cloud = cloudRx.firstMatch(url.absoluteUri) {
                let id = cloud.group(1)
                let meta = try await json("https://api.www.documentcloud.org/api/documents/\(id)/")
                let text = try await get("\(S(meta["asset_url"]))documents/\(id)/\(S(meta["slug"])).txt")
                return Page(title: S(meta["title"]), url: url.absoluteUri, body: clean(text), date: S(meta["created_at"]), image: "")
            }
            if let archive = archiveDetailsRx.firstMatch(url.absoluteUri) {
                let id = archive.group(1)
                let meta = try await json("https://archive.org/metadata/\(id)")
                let names = try JSON.arr(meta["files"]).map { S($0["name"]) }
                    .filter { DotnetText.length($0) >= 4 && DotnetText.lowerInvariant(DotnetText.substring($0, from: DotnetText.length($0) - 4)) == ".txt" }
                let file = names.first { DotnetText.endsWithOrdinal($0, "_djvu.txt") } ?? names.first
                let title = S(JSON.path(meta, "metadata", "title"))
                let description = Wire.plain(S(JSON.path(meta, "metadata", "description")))
                let text: String
                if let file {
                    text = try await get("https://archive.org/download/\(id)/\(Http.escapeData(file))")
                } else {
                    text = description
                }
                if DotnetText.length(DotnetText.trim(text)) < 50 { return nil }
                return Page(title: title.isEmpty ? id : title, url: url.absoluteUri, body: clean(text), date: S(JSON.path(meta, "metadata", "date")), image: "")
            }
        } catch let x as NewsroomError where !Task.isCancelled && x.isHttpOrInvalidData {}
        return nil
    }

    static let spacesRx = Rx(#"[ \t]+"#)
    static let manyLinesRx = Rx(#"\n{3,}"#)

    static func clean(_ text: String) -> String {
        var t = spacesRx.replace(DotnetText.replace(text, "\r", ""), " ")
        t = DotnetText.trim(manyLinesRx.replace(t, "\n\n"))
        return DotnetText.prefix(t, 60000)
    }

    static let titleRx = Rx(#"<title[^>]*>(.*?)</title>"#, ignoreCase: true, singleline: true)
    static let contentRx = Rx(#"content=["']([^"']*)["']"#, ignoreCase: true)

    static func read(_ res: HttpResponse, _ url: WebAddress) throws -> Page {
        let type = res.mediaType
        var final = res.url
        if final.host == "web.archive.org" { final = url }
        let raw = res.body
        // Reports, filings and court records are often PDFs.
        if type == "application/pdf" || raw.starts(with: Array("%PDF".utf8)) { return try pdf(raw, final) }
        if !type.isEmpty && !DotnetText.containsOrdinal(type, "html") && !DotnetText.containsOrdinal(type, "xml") && !type.hasPrefix("text/") {
            throw NewsroomError.invalidData("That address is \(type), not a readable page.")
        }
        let html = String(decoding: raw, as: UTF8.self)
        func meta(_ names: String...) -> String {
            for name in names {
                let m = Rx(#"<meta[^>]+(?:property|name|itemprop)=["']"# + Rx.escape(name) + #"["'][^>]*>"#, ignoreCase: true).firstMatch(html)
                if let content = contentRx.firstMatch(m?.value ?? ""), !DotnetText.trim(content.group(1)).isEmpty {
                    return HTML.decode(DotnetText.trim(content.group(1)))
                }
            }
            return ""
        }
        var title = meta("og:title", "twitter:title")
        if title.isEmpty { title = Wire.plain(titleRx.firstMatch(html)?.group(1) ?? "") }
        let date = Clock.offsetToIso(meta("article:published_time", "datePublished", "date", "dc.date", "pubdate")) ?? Clock.isoNow()
        var image = meta("og:image", "twitter:image")
        if !image.isEmpty, let absolute = Http.resolve(final, image) { image = absolute.absoluteUri }
        var body = Wire.readable(html)
        if DotnetText.length(body) < 50 {
            let description = meta("og:description", "description")
            guard DotnetText.length(description) >= 50 else { throw NewsroomError.invalidData("This page has no readable text.") }
            body = description
        }
        return Page(title: title.isEmpty ? final.host : title, url: final.absoluteUri, body: body, date: date, image: image)
    }

    /// PDF text (research.md 2.9). PDFKit on macOS; elsewhere there is no PDF reader.
    static func pdf(_ bytes: [UInt8], _ url: WebAddress) throws -> Page {
        #if canImport(PDFKit)
        guard let document = PDFDocument(data: Data(bytes)) else {
            throw NewsroomError.invalidData("This PDF could not be read.")
        }
        var text = ""
        for i in 0..<min(document.pageCount, 60) {
            let words = document.page(at: i)?.string ?? ""
            text += DotnetText.trim(spacesRx.replace(words, " ")) + DotnetText.newLine
            if DotnetText.length(text) > 18000 { break }
        }
        let body = DotnetText.trim(manyLinesRx.replace(text, "\n\n"))
        if DotnetText.length(body) < 50 {
            throw NewsroomError.invalidData("This PDF has no text layer. It may be a scan.")
        }
        var title = (document.documentAttributes?[PDFDocumentAttribute.titleAttribute] as? String) ?? ""
        if DotnetText.isBlank(title) { title = pdfName(url) }
        return Page(title: DotnetText.trim(title) + " (PDF)", url: url.absoluteUri, body: DotnetText.prefix(body, 18000), date: Clock.isoNow(), image: "")
        #else
        throw NewsroomError.notSupported("PDF text is not available on this system.")
        #endif
    }

    /// `Path.GetFileNameWithoutExtension(path)` unescaped, `_` and `-` as spaces.
    static func pdfName(_ url: WebAddress) -> String {
        let name = fileNameWithoutExtension(url.path)
        return DotnetText.replace(DotnetText.replace(Http.unescapeData(name), "_", " "), "-", " ")
    }

    static func fileNameWithoutExtension(_ path: String) -> String {
        let u = Array(path.utf16)
        let start = (u.lastIndex(where: { $0 == 0x2F || $0 == 0x5C }) ?? -1) + 1
        let name = Array(u[start...])
        if let dot = name.lastIndex(of: 0x2E) { return DotnetText.string(name[..<dot]) }
        return DotnetText.string(name)
    }

    // ---- Reference works ------------------------------------------------------------

    /// The best-matching English Wikipedia article as plain text.
    public static func wikipedia(_ subject: String) async throws -> Page? {
        let found = try await json("https://en.wikipedia.org/w/api.php?action=query&list=search&srlimit=1&format=json&srsearch=" + e(subject))
        let title = S(JSON.get(JSON.at(JSON.path(found, "query", "search"), 0), "title"))
        return title.isEmpty ? nil : try await wikipediaPage(title)
    }

    static let doubleLinesRx = Rx(#"\n{2,}"#)

    /// One English Wikipedia article by title, as clean plain text.
    public static func wikipediaPage(_ title: String) async throws -> Page? {
        let json = try await self.json("https://en.wikipedia.org/w/api.php?action=query&prop=extracts|pageimages&explaintext=1&exsectionformat=plain&redirects=1&piprop=original&format=json&titles="
            + e(title))
        let page = try JSON.obj(JSON.path(json, "query", "pages"))?.first?.value
        var text = S(JSON.get(page, "extract"))
        if text.isEmpty { return nil }
        text = doubleLinesRx.replace(text, "\n")
        let resolved = S(JSON.get(page, "title"))
        let name = resolved.isEmpty ? title : resolved
        return Page(title: name + " — Wikipedia", url: "https://en.wikipedia.org/wiki/" + Http.escapeData(DotnetText.replace(name, " ", "_")),
                    body: DotnetText.prefix(text, 18000), date: Clock.isoNow(), image: S(JSON.path(page, "original", "source")))
    }

    static let profileFacts: [(id: String, name: String)] = [
        ("P31", "Is a"), ("P106", "Occupation"), ("P39", "Position held"), ("P108", "Employer"), ("P102", "Political party"),
        ("P463", "Member of"), ("P27", "Citizenship"), ("P569", "Born"), ("P19", "Birthplace"), ("P570", "Died"),
        ("P69", "Educated at"), ("P26", "Spouse"), ("P22", "Father"), ("P25", "Mother"), ("P17", "Country"),
        ("P131", "Located in"), ("P159", "Headquarters"), ("P571", "Founded"), ("P576", "Dissolved"), ("P112", "Founded by"),
        ("P169", "Chief executive"), ("P488", "Chair"), ("P35", "Head of state"), ("P6", "Head of government"), ("P127", "Owned by"),
        ("P749", "Parent organization"), ("P355", "Subsidiary"), ("P452", "Industry"), ("P1128", "Employees"), ("P2139", "Revenue"),
        ("P1082", "Population"), ("P625", "Coordinates"), ("P856", "Website"),
    ]

    /// Structured facts for the best Wikidata match.
    public static func profile(_ subject: String) async throws -> Entity? {
        let found = try await json("https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=1&format=json&search=" + e(subject))
        let id = S(JSON.get(JSON.at(found["search"], 0), "id"))
        return id.isEmpty ? nil : try await describe(id)
    }

    static let qidRx = Rx(#"@(Q\d+)"#)

    static func describe(_ id: String) async throws -> Entity {
        let json = try await self.json("https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels|descriptions|claims&languages=en&format=json&ids=\(id)")
        guard let entity = JSON.get(JSON.get(json, "entities"), id) else { throw JSON.missing }
        let claims = JSON.get(entity, "claims")
        _ = try JSON.obj(claims)
        var rows: [(name: String, values: [String])] = []
        var wanted: [String] = []
        var wantedSet = Set<Units>()
        for (pid, name) in profileFacts {
            guard let list = JSON.get(claims, pid)?.array else { continue }
            var values: [String] = []
            for claim in list.filter({ S(JSON.get($0, "rank")) != "deprecated" }).prefix(6) {
                let data = JSON.path(claim, "mainsnak", "datavalue")
                let value = JSON.get(data, "value")
                var text: String
                switch S(JSON.get(data, "type")) {
                case "wikibase-entityid": text = "@" + S(JSON.get(value, "id"))
                case "time": text = wdate(S(JSON.get(value, "time")))
                case "quantity":
                    let unit = S(JSON.get(value, "unit"))
                    var suffix = ""
                    if DotnetText.containsOrdinal(unit, "/entity/Q"), let slash = unit.utf16.lastIndex(of: 0x2F) {
                        suffix = " @" + DotnetText.substring(unit, from: unit.utf16.distance(from: unit.utf16.startIndex, to: slash) + 1)
                    }
                    text = DotnetText.trimStart(S(JSON.get(value, "amount")), "+") + suffix
                case "globecoordinate": text = "\(S(JSON.get(value, "latitude"))), \(S(JSON.get(value, "longitude")))"
                case "monolingualtext": text = S(JSON.get(value, "text"))
                case "string": text = S(value)
                default: text = ""
                }
                // A held position or employer reads better with its dates.
                let qualifiers = JSON.get(claim, "qualifiers")
                _ = try JSON.obj(qualifiers)
                let from = wdate(S(JSON.path(JSON.at(JSON.get(qualifiers, "P580"), 0), "datavalue", "value", "time")))
                let to = wdate(S(JSON.path(JSON.at(JSON.get(qualifiers, "P582"), 0), "datavalue", "value", "time")))
                if !from.isEmpty || !to.isEmpty { text += " (\(from)–\(to))" }
                for m in qidRx.matches(text) where wantedSet.insert(Units(m.group(1))).inserted { wanted.append(m.group(1)) }
                if !text.isEmpty { values.append(text) }
            }
            if !values.isEmpty { rows.append((name, values)) }
        }
        let labels = try await self.labels(wanted)
        let label = S(JSON.path(entity, "labels", "en", "value"))
        let description = S(JSON.path(entity, "descriptions", "en", "value"))
        var lines = "\(label): \(description).\n"
        for (name, values) in rows {
            lines += name + ": " + values.map { v in qidRx.replace(v) { m in labels[Units(m.group(1))] ?? m.group(1) } }.joined(separator: "; ") + DotnetText.newLine
        }
        func file(_ pid: String) -> String { S(JSON.path(JSON.at(JSON.get(claims, pid), 0), "mainsnak", "datavalue", "value")) }
        return Entity(id: id, label: label, description: description, facts: DotnetText.trim(lines), image: file("P18"), logo: file("P154"))
    }

    static let wdateRx = Rx(#"^[+-]?(\d{4})-(\d{2})-(\d{2})"#)

    static func wdate(_ wikidata: String) -> String {
        guard let m = wdateRx.firstMatch(wikidata) else { return "" }
        return m.group(2) == "00" ? m.group(1)
            : m.group(3) == "00" ? "\(m.group(1))-\(m.group(2))"
            : "\(m.group(1))-\(m.group(2))-\(m.group(3))"
    }

    static func labels(_ ids: [String]) async throws -> [Units: String] {
        var labels: [Units: String] = [:]
        var start = 0
        while start < ids.count {
            let batch = ids[start..<min(start + 50, ids.count)]
            start += 50
            let json = try await self.json("https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels&languages=en&format=json&ids=" + batch.joined(separator: "|"))
            for m in try JSON.obj(JSON.get(json, "entities")) ?? [] {
                let l = S(JSON.path(m.value, "labels", "en", "value"))
                if !l.isEmpty { labels[Units(m.key)] = l }
            }
        }
        return labels
    }

    /// Where a place is, according to OpenStreetMap.
    public static func place(_ name: String) async throws -> String {
        let json = try await self.json("https://nominatim.openstreetmap.org/search?format=jsonv2&limit=3&q=" + e(name))
        guard let list = json.array else { throw NewsroomError.invalidOperation("The node must be of type 'JsonArray'.") }
        let rows = list.map { p in
            "\(S(JSON.get(p, "display_name"))) (\(S(JSON.get(p, "addresstype"))), \(S(JSON.get(p, "type")))) at \(S(JSON.get(p, "lat"))), \(S(JSON.get(p, "lon")))"
        }
        return rows.isEmpty ? "No place found by that name." : rows.joined(separator: "\n") + "\nMap data © OpenStreetMap contributors."
    }

    static let domainRx = Rx(#"^[a-z0-9-]+(\.[a-z0-9-]+)+$"#)

    /// Registration record for a domain name (RDAP).
    public static func domain(_ address: String) async throws -> Page {
        var host = DotnetText.trim(address)
        if let u = WebAddress.parse(host) { host = u.host }
        host = DotnetText.lowerInvariant(DotnetText.trim(host, "/"))
        if host.hasPrefix("www.") { host = DotnetText.substring(host, from: 4) }
        if !domainRx.isMatch(host) { throw NewsroomError.argument("Give a domain name such as example.com.") }
        let json = try await self.json("https://rdap.org/domain/" + host)
        var lines = ["Domain: " + host]
        for ev in try JSON.arr(JSON.get(json, "events")) {
            let action = S(JSON.get(ev, "eventAction"))
            let when = S(JSON.get(ev, "eventDate"))
            if !action.isEmpty && DotnetText.length(when) >= 10 {
                lines.append("\(DotnetText.upperInvariant(DotnetText.prefix(action, 1)) + DotnetText.substring(action, from: 1)): \(DotnetText.prefix(when, 10))")
            }
        }
        for entity in try JSON.arr(JSON.get(json, "entities")) {
            let roles = try JSON.arr(JSON.get(entity, "roles")).map(S).joined(separator: ", ")
            let card = JSON.at(JSON.get(entity, "vcardArray"), 1)?.array
            let field = card?.first { f in let k = S(JSON.at(f, 0)); return k == "fn" || k == "org" }
            let name = S(JSON.at(field, 3))
            if !name.isEmpty && !DotnetText.containsIgnoreCase(name, "REDACTED") { lines.append("\(roles): \(name)") }
        }
        let status = try JSON.arr(JSON.get(json, "status")).map(S)
        if !status.isEmpty { lines.append("Status: " + status.joined(separator: ", ")) }
        let ns = try JSON.arr(JSON.get(json, "nameservers")).map { DotnetText.lowerInvariant(S(JSON.get($0, "ldhName"))) }
        if !ns.isEmpty { lines.append("Name servers: " + ns.joined(separator: ", ")) }
        return Page(title: "Domain registration record for " + host, url: "https://rdap.org/domain/" + host,
                    body: lines.joined(separator: "\n"), date: Clock.isoNow(), image: "")
    }

    /// The bytes of a public page as served now, with its media type, through the guarded client.
    public static func raw(_ url: String) async throws -> (bytes: [UInt8], mediaType: String) {
        let res = try await send { try HttpRequest("GET", url) }
        return (res.body, res.mediaType)
    }

    /// `Snapshots.Fetch` for kept copies of cited pages (media type lower case).
    public static let fetch: Snapshots.Fetch = { url in
        let r = try await raw(url)
        return (r.bytes, DotnetText.lowerInvariant(r.mediaType))
    }

    /// When the Internet Archive first and last saw an address.
    public static func archive(_ address: String) async throws -> String {
        let target = DotnetText.trim(address)
        func cdx(_ limit: Int) -> String {
            "https://web.archive.org/cdx/search/cdx?output=json&fl=timestamp,original,statuscode&filter=statuscode:200&limit=\(limit)&url=" + e(target)
        }
        func rows(_ text: String) throws -> [JSONValue]? {
            guard let n = try JSON.parse(text) else { return nil }
            guard let a = n.array else { throw NewsroomError.invalidOperation("The node must be of type 'JsonArray'.") }
            return a
        }
        let first = try rows(try await get(cdx(1)))
        let last = try rows(try await get(cdx(-1)))
        guard let first, first.count > 1 else { return "The Internet Archive has no capture of that address." }
        func when(_ row: JSONValue?) -> String {
            let t = S(JSON.at(row, 0))
            return DotnetText.length(t) >= 8 ? "\(DotnetText.prefix(t, 4))-\(DotnetText.substring(t, 4, 2))-\(DotnetText.substring(t, 6, 2))" : t
        }
        func link(_ row: JSONValue?) -> String { "https://web.archive.org/web/\(S(JSON.at(row, 0)))/\(S(JSON.at(row, 1)))" }
        var lines = ["First capture: \(when(first[1])) · \(link(first[1]))"]
        if let last, last.count > 1 { lines.append("Latest capture: \(when(last[last.count - 1])) · \(link(last[last.count - 1]))") }
        lines.append("Open a capture link to read the page as it was then.")
        return lines.joined(separator: "\n")
    }

    // ---- Imagery --------------------------------------------------------------------

    /// True for the errors a picture source may fail with and be skipped.
    static func skippable(_ error: Error) -> Bool {
        if Task.isCancelled { return false }
        if error is JSONError { return true }
        if let x = error as? NewsroomError {
            switch x {
            case .http, .invalidData, .timeout: return true
            default: return false
            }
        }
        return false
    }

    /// Freely licensed candidate images of a subject: Wikidata's own image first, then
    /// Wikimedia Commons, then Openverse (not for people).
    public static func pictures(_ subject: String, _ kind: String, _ context: String, problem: (@Sendable (String) -> Void)? = nil) async throws -> [Picture] {
        var found: [Picture] = []
        func attempt(_ source: () async throws -> [Picture]) async throws {
            do {
                found += try await source()
            } catch where skippable(error) {
                problem?(errorMessage(error))
            }
        }
        try await attempt {
            let entity: Entity?
            do {
                entity = try await match(subject, context)
            } catch NewsroomError.http(let busy, _) where !Task.isCancelled {
                // Wikidata is throttling; Wikipedia's article on the same subject, held to the
                // same namesake checks, carries the same lead picture.
                problem?(busy)
                return try await wikipediaLead(subject, context)
            }
            guard let entity else { return [] }
            let file = !entity.image.isEmpty ? entity.image : kind == "organization" ? entity.logo : ""
            if file.isEmpty { return [] }
            return try await commons("titles=" + e("File:" + file)).map { p in
                Picture(url: p.url, thumb: p.thumb, title: p.title, credit: p.credit, license: p.license, page: p.page, origin: "Wikidata · " + entity.description)
            }
        }
        let bareSubject = bare(subject)
        try await attempt { try await commons("generator=search&gsrnamespace=6&gsrlimit=10&gsrsearch=" + e(bareSubject + " filetype:bitmap")) }
        if kind != "person" { try await attempt { try await openverse(bareSubject) } }
        var seen = Set<Units>()
        return Array(found.filter { seen.insert(Units($0.url)).inserted }.prefix(18))
    }

    /// The Wikidata entity this story means; namesakes are rejected.
    public static func match(_ subject: String, _ context: String) async throws -> Entity? {
        let subject = bare(subject)
        let found = try await json("https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=5&format=json&search=" + e(subject))
        var checkedFacts = 0
        for hit in try JSON.arr(JSON.get(found, "search")) {
            let label = S(JSON.get(hit, "label")), description = S(JSON.get(hit, "description"))
            if !covers(label, description, subject) { continue }
            if fits(label, description, subject, context) { return try await describe(S(JSON.get(hit, "id"))) }
            // A short description ("American politician") can hide the match; the record's
            // facts ("Governor of Michigan") settle it.
            let n = checkedFacts
            checkedFacts += 1
            if n < 3 {
                let entity = try await describe(S(JSON.get(hit, "id")))
                if fits(label, entity.facts, subject, context) { return entity }
            }
        }
        return nil
    }

    /// The lead picture of the Wikipedia article this story means, for when Wikidata is busy.
    static func wikipediaLead(_ subject: String, _ context: String) async throws -> [Picture] {
        let subject = bare(subject)
        let json = try await self.json("https://en.wikipedia.org/w/api.php?action=query&format=json&redirects=1&generator=search&gsrlimit=5&prop=pageimages|description|extracts&piprop=name&exintro=1&explaintext=1&exsentences=3&exlimit=5&gsrsearch="
            + e(subject))
        let pages = (try JSON.obj(JSON.path(json, "query", "pages")) ?? []).map(\.value).enumerated()
            .sorted { a, b in
                let x = JSON.int(JSON.get(a.element, "index")) ?? 99, y = JSON.int(JSON.get(b.element, "index")) ?? 99
                return x != y ? x < y : a.offset < b.offset
            }.map(\.element)
        for page in pages {
            let label = S(JSON.get(page, "title")), description = S(JSON.get(page, "description")), image = S(JSON.get(page, "pageimage"))
            if !covers(label, description, subject) { continue }
            if !fits(label, description, subject, context) && !fits(label, description + " " + S(JSON.get(page, "extract")), subject, context) { continue }
            if image.isEmpty { return [] }
            return try await commons("titles=" + e("File:" + image)).map { p in
                Picture(url: p.url, thumb: p.thumb, title: p.title, credit: p.credit, license: p.license, page: p.page,
                        origin: "Wikipedia · " + (description.isEmpty ? label : description))
            }
        }
        return []
    }

    static func commons(_ selector: String) async throws -> [Picture] {
        let json = try await self.json("https://commons.wikimedia.org/w/api.php?action=query&format=json&prop=imageinfo&iiprop=url|mime|extmetadata&iiurlwidth=960&iiextmetadatafilter=Artist|LicenseShortName|ObjectName&"
            + selector)
        guard let pages = try JSON.obj(JSON.path(json, "query", "pages")) else { return [] }
        var list: [(order: Int, at: Int, picture: Picture)] = []
        for (i, member) in pages.enumerated() {
            let page = member.value
            guard let info = JSON.at(JSON.get(page, "imageinfo"), 0) else { continue }
            let mime = S(JSON.get(info, "mime"))
            if !mime.hasPrefix("image/") { continue }
            let meta = JSON.get(info, "extmetadata")
            func m(_ key: String) -> String { Wire.plain(S(JSON.path(meta, key, "value"))) }
            var title = m("ObjectName")
            if title.isEmpty { title = fileNameWithoutExtension(DotnetText.replace(S(JSON.get(page, "title")), "File:", "")) }
            let thumb = S(JSON.get(info, "thumburl"))
            let url = S(JSON.get(info, "url"))
            list.append((JSON.int(JSON.get(page, "index")) ?? 0, i,
                         Picture(url: url, thumb: thumb.isEmpty ? url : thumb, title: title, credit: m("Artist"), license: m("LicenseShortName"),
                                 page: S(JSON.get(info, "descriptionurl")), origin: "Wikimedia Commons")))
        }
        return list.sorted { $0.order != $1.order ? $0.order < $1.order : $0.at < $1.at }.map(\.picture)
    }

    static func openverse(_ subject: String) async throws -> [Picture] {
        let json = try await self.json("https://api.openverse.org/v1/images/?page_size=10&mature=false&license_type=commercial&q=" + e(subject))
        return try JSON.arr(JSON.get(json, "results")).map { r in
            let thumb = S(JSON.get(r, "thumbnail"))
            let license = DotnetText.trim(DotnetText.replace(DotnetText.replace(
                "CC \(DotnetText.upperInvariant(S(JSON.get(r, "license")))) \(S(JSON.get(r, "license_version")))", "CC PDM", "Public domain"), "CC CC0", "CC0"))
            return Picture(url: S(JSON.get(r, "url")), thumb: thumb.isEmpty ? S(JSON.get(r, "url")) : thumb, title: Wire.plain(S(JSON.get(r, "title"))),
                           credit: S(JSON.get(r, "creator")), license: license, page: S(JSON.get(r, "foreign_landing_url")),
                           origin: "Openverse · " + S(JSON.get(r, "source")))
        }.filter { $0.url.hasPrefix("http") }
    }

    /// The lead image a publisher set for one of its pages. Rights stay with them.
    public static func leadImage(_ source: Article) async throws -> Picture? {
        let page = try await open(source.url)
        return page.image.hasPrefix("http")
            ? Picture(url: page.image, thumb: page.image, title: source.title, credit: source.domain, license: "Publisher's image, rights reserved", page: source.url, origin: source.domain)
            : nil
    }

    /// Saves an image under media/ by content hash. Only real image files are kept.
    public static func download(_ picture: Picture, _ root: String) async throws -> String {
        var data: [UInt8]
        do {
            data = try await bytes(picture.thumb)
        } catch NewsroomError.http where !picture.url.isEmpty && picture.url != picture.thumb {
            data = try await bytes(picture.url)
        }
        guard let ext = sniff(data) else { throw NewsroomError.invalidData("That address did not return a picture.") }
        let folder = (root as NSString).appendingPathComponent("media")
        try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        let path = (folder as NSString).appendingPathComponent(DotnetText.hexUpper(SHA256Hasher.hash(data)) + ext)
        if !FileManager.default.fileExists(atPath: path) { try Data(data).write(to: URL(fileURLWithPath: path)) }
        return path
    }

    /// Raw bytes of a picture, through the same public-internet-only client.
    public static func bytes(_ url: String) async throws -> [UInt8] {
        let address = try Desk.webUrl(url)
        return try await send { HttpRequest("GET", address) }.body
    }
}

extension NewsroomError {
    /// `HttpRequestException or InvalidDataException`.
    var isHttpOrInvalidData: Bool {
        switch self {
        case .http, .invalidData: return true
        default: return false
        }
    }
}
