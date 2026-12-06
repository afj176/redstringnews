// The investigator (windows/Newsroom/Investigator.cs, research.md 5): the research loop with
// its tools, citation grounding, subjects and pictures, connections and follow-ups. Prompts and
// the tool kit come from shared/prompts; the model is any `ChatModel`.
import Foundation

public final class Investigator: @unchecked Sendable {
    /// Research steps before the draft, unless the "research-steps" setting says otherwise.
    public static let defaultSteps = 12

    /// The investigator's kit, grouped the way a reporter would think of it, parsed from
    /// `investigator-tools.txt` (lines `{Group}:` and `- {key}: {description}`).
    public static let kit: [(group: String, tools: [(key: String, what: String)])] = {
        var groups: [(group: String, tools: [(key: String, what: String)])] = []
        let text = (try? Prompts.text("investigator-tools.txt")) ?? ""
        for line in DotnetText.split(text, "\n") {
            if line.hasPrefix("- ") {
                let kv = DotnetText.splitOnce(DotnetText.substring(line, from: 2), ": ")
                if kv.count == 2, !groups.isEmpty { groups[groups.count - 1].tools.append((kv[0], kv[1])) }
            } else if line.hasSuffix(":") {
                groups.append((DotnetText.prefix(line, DotnetText.length(line) - 1), []))
            }
        }
        return groups
    }()

    /// Tool keys in kit order (`Tools.Keys`).
    public static let toolKeys: [String] = kit.flatMap { $0.tools.map(\.key) }

    /// Tools a follow-up may propose.
    public static let searchable: [String] = toolKeys.filter { !["images", "media", "compare", "read", "related"].contains($0) }

    /// `Menu(only)`: the kit as the model sees it.
    public static func menu(_ only: [String]? = nil) -> String {
        kit.map { g in
            g.group + ":\n" + g.tools.filter { only == nil || only!.contains($0.key) }.map { "- \($0.key): \($0.what)" }.joined(separator: "\n")
        }.joined(separator: "\n")
    }

    /// The register lookups a party file offers when nothing from them is on file yet.
    public static let registers: [(tool: String, what: String, people: Bool, organizations: Bool, host: String)] = [
        ("spending", "federal contracts and grants", false, true, "usaspending.gov"),
        ("donations", "federal campaign contributions", true, true, "fec.gov"),
        ("lobbying", "federal lobbying filings", false, true, "lda.gov"),
        ("companies", "company registrations", false, true, "gleif.org"),
        ("nonprofits", "nonprofit tax filings", false, true, "propublica.org"),
        ("filings", "SEC filings", true, true, "sec.gov"),
        ("sanctions", "sanctions lists", true, true, "treas.gov"),
        ("offshore", "the Offshore Leaks database", true, true, "icij.org"),
    ]

    let desk: Desk
    let models: any ChatModel

    var seenIds: [Int64] = []
    var seen: [Int64: String] = [:]
    var order: [Int64] = []
    var pictures: [(name: String, found: [Picture])] = []
    var corpus: [Article] = []
    var hits: [WebHit] = []
    var offered: [WebHit] = []
    var brief = ""

    public init(_ desk: Desk, _ models: any ChatModel) {
        self.desk = desk
        self.models = models
    }

    // ---- Notes ----------------------------------------------------------------------

    /// Records what the model has read of a source, for the draft and its checks.
    func show(_ a: Article, _ text: String) {
        if seen[a.id] == nil {
            seen[a.id] = ""
            seenIds.append(a.id)
        }
        let notes = seen[a.id]!
        if !DotnetText.containsOrdinal(notes, text) {
            seen[a.id] = notes.isEmpty ? text : notes + "\n" + text
        }
        order.removeAll { $0 == a.id }
        order.append(a.id)
    }

    func evidence(_ rows: [Article], _ cap: Int = 720) throws -> String {
        if rows.isEmpty { return try Prompts.text("investigator-evidence-empty.txt") }
        return rows.prefix(6).map { a in
            let excerpt = DotnetText.prefix(a.body, cap)
            show(a, excerpt)
            return DotnetJSON.encode(.object([
                JSONMember("source", .int(a.id)), JSONMember("Title", .string(a.title)), JSONMember("Domain", .string(a.domain)),
                JSONMember("Date", .string(a.date)), JSONMember("excerpt", .string(excerpt)),
            ]))
        }.joined(separator: "\n")
    }

    func stored(_ title: String, _ url: String, _ body: String, _ date: String) throws -> Article {
        let kept = try desk.keep(title, url, body, date)
        corpus.removeAll { $0.id == kept.id }
        corpus.insert(kept, at: 0)
        return kept
    }

    static let sentenceRx = Rx(#"(?<=[.!?”"])\s+(?=[A-Z“"])"#)

    static func sentences(_ text: String) -> [String] {
        DotnetText.split(text, "\n").flatMap { sentenceRx.split($0) }.map(DotnetText.trim).filter { DotnetText.length($0) > 20 }
    }

    /// `long.TryParse` / `int.TryParse` with the integer style.
    static func parseInteger(_ s: String) -> Int64? {
        let t = DotnetText.trim(s)
        let u = Array(t.utf16)
        guard !u.isEmpty else { return nil }
        var i = 0
        if u[0] == 0x2B || u[0] == 0x2D { i = 1 }
        guard i < u.count, u[i...].allSatisfy({ $0 >= 0x30 && $0 <= 0x39 }) else { return nil }
        return Int64(t.hasPrefix("+") ? String(t.dropFirst()) : t)
    }

    func address(_ arg: String) -> String {
        let a = DotnetText.trim(arg)
        if let n = Investigator.parseInteger(DotnetText.trimStart(a, "#")), n >= Int64(Int32.min), n <= Int64(Int32.max), n >= 1, n <= Int64(hits.count) {
            return hits[Int(n) - 1].url
        }
        if let id = Investigator.parseInteger(a), let s = corpus.first(where: { $0.id == id }) { return s.url }
        return a
    }

    static func site(_ url: String) -> String {
        guard let u = WebAddress.parse(url) else { return url }
        return DotnetText.replace(u.idnHost, "www.", "")
    }

    // ---- Repeats --------------------------------------------------------------------

    /// A call reduced to what it asks for, so reworded repeats are recognised.
    public func key(_ tool: String, _ arg: String) -> String {
        let group = tool == "fetch" ? "open" : tool
        if group == "open" || group == "archive" || group == "domain" {
            return group + " " + DotnetText.lowerInvariant(DotnetText.trimEnd(DotnetText.trim(address(arg)), "/"))
        }
        if let id = Investigator.parseInteger(arg) { return group + " \(id)" }
        return group + " " + Index.terms(arg).sorted(by: DotnetText.ordinalLess).joined(separator: " ")
    }

    /// True when a search asks for nearly the same words as one already run.
    public static func repeats(_ key: String, _ done: [String]) -> Bool {
        let parts = DotnetText.split(key, " ")
        let group = parts[0]
        let words = Set(parts.dropFirst().map(Units.init))
        return done.contains { d in
            if DotnetText.ordinalEquals(d, key) { return true }
            let other = DotnetText.split(d, " ")
            if !DotnetText.ordinalEquals(other[0], group) || group == "open" || group == "archive" || group == "domain" || words.isEmpty { return false }
            let set = Set(other.dropFirst().map(Units.init))
            return !set.isEmpty && Double(words.intersection(set).count) / Double(words.union(set).count) >= 0.75
        }
    }

    /// The sources read so far and the sites they come from (ignore case, first seen).
    func reading() -> (read: [Article], sites: [String]) {
        let read = seenIds.compactMap { id in corpus.first { $0.id == id } }
        var keys = Set<FoldedUnits>()
        let sites = read.map(\.domain).filter { keys.insert(FoldedUnits($0)).inserted }
        return (read, sites)
    }

    static func trimSlash(_ s: String) -> String { DotnetText.trimEnd(s, "/") }

    static let nameRx = Rx(#"\b\p{Lu}[\p{L}\p{N}-]+"#)

    /// What a reporter would do next when the model repeats itself or stops too early.
    public func nextBest(_ done: [String]) -> (tool: String, arg: String)? {
        let (read, sites) = reading()
        let siteKeys = Set(sites.map(FoldedUnits.init))
        let urls = Set(read.map { FoldedUnits(Investigator.trimSlash($0.url)) })
        // Only results about the story: a fallback index can return pages that merely mention it.
        let story = Index.terms(brief)
        let storySet = Set(story.map(Units.init))
        let need = min(story.count, max(2, (story.count + 1) / 2))
        var scored: [(hit: WebHit, shared: Int)] = []
        for h in offered {
            if urls.contains(FoldedUnits(Investigator.trimSlash(h.url))) || Investigator.repeats(key("open", h.url), done) { continue }
            let terms: [String] = Index.terms(h.title + " " + h.snippet)
            let shared: Int = terms.filter { storySet.contains(Units($0)) }.count
            if shared >= need { scored.append((hit: h, shared: shared)) }
        }
        let ordered = scored.enumerated().sorted { (x: (offset: Int, element: (hit: WebHit, shared: Int)), y: (offset: Int, element: (hit: WebHit, shared: Int))) -> Bool in
            x.element.shared != y.element.shared ? x.element.shared > y.element.shared : x.offset < y.offset
        }
        let unopened: [WebHit] = ordered.map { $0.element.hit }
        // The brief's names mark a page that is about this story rather than a neighbouring one.
        let names = Set(Investigator.nameRx.matches(brief).map { Units(DotnetText.lowerInvariant($0.value)) }.filter { storySet.contains($0) })
        func named(_ h: WebHit, _ titleOnly: Bool) -> Bool {
            names.isEmpty || !Index.termSet(titleOnly ? h.title : h.title + " " + h.snippet).isDisjoint(with: names)
        }
        // A new site first, then a wider search, and only then more of a site already read.
        if let fresh = unopened.first(where: { !siteKeys.contains(FoldedUnits(Investigator.site($0.url))) && named($0, false) }) {
            return ("open", fresh.url)
        }
        let gist = story.prefix(5).joined(separator: " ")
        for (tool, arg) in [("news", gist), ("web", gist + " records documents")] where !Investigator.repeats(key(tool, arg), done) {
            return (tool, arg)
        }
        if let more = unopened.first(where: { named($0, true) }) { return ("open", more.url) }
        if !Investigator.repeats(key("wiki", gist), done) { return ("wiki", gist) }
        return nil
    }

    // ---- Listings -------------------------------------------------------------------

    func listing(_ found: [WebHit]) -> String {
        hits = found
        for h in found where !offered.contains(where: { DotnetText.ordinalEquals($0.url, h.url) }) { offered.append(h) }
        if found.isEmpty { return "No results. Try different words." }
        return found.enumerated().map { i, h in
            "\(i + 1). \(h.title) — \(h.site)\(h.date.isEmpty ? "" : " · " + h.date)\n   \(h.url)"
                + (h.snippet.isEmpty ? "" : "\n   " + DotnetText.prefix(h.snippet, 240))
        }.joined(separator: "\n") + "\nOpen a result to read it and make it citable."
    }

    /// Web search, falling back to the encyclopedia and the news index when search refuses.
    func webSearch(_ query: String) async throws -> String {
        do {
            return listing(try await Research.web(query, try desk.setting("brave-key")))
        } catch NewsroomError.http(let refused, _) where !Task.isCancelled {
            var found: [WebHit] = []
            do { found += try await Research.news(query) } catch NewsroomError.http {}
            found.insert(contentsOf: try await Research.encyclopedia(query), at: 0)
            return "Web search is unavailable right now (\(refused)) Results from Wikipedia and the news index instead:\n" + listing(found)
        }
    }

    static let statementRx = Rx(#"[“"]|\b(said|says|told|stated|according to|wrote|denied|declined)\b"#, ignoreCase: true)
    static let figureRx = Rx(#"([$€£¥]\s?\d[\d,.]*\s?(million|billion|trillion|bn|m|k)?\b|\b\d[\d,.]*\s?(%|percent|per cent|million|billion|trillion|dollars|euros|pounds|people|deaths|victims|jobs|homes|tonnes|tons|acres|votes|years|months|cases|patients|residents|workers|children)\b)"#, ignoreCase: true)
    static let entityRx = Rx(#"\b[A-Z][a-z]+(?: (?:of |de |van |von )?[A-Z][a-z]+)+"#)
    static let andRx = Rx(#"\s+and\s+"#, ignoreCase: true)
    static let digitsRx = Rx(#"\d+"#)

    // ---- Tools ----------------------------------------------------------------------

    func use(_ tool: String, _ arg: String, _ progress: @escaping @Sendable (String) -> Void) async throws -> String {
        let id = Investigator.parseInteger(arg) ?? 0
        let source = Investigator.parseInteger(arg) != nil ? corpus.first { $0.id == id } : nil
        func found() -> [Article] { Index.search(corpus, arg) }
        let dataKey = try desk.setting("data-gov-key")
        switch tool {
        case "read":
            return source == nil ? "Unknown source ID." : try evidence([source!], 2400)
        case "related":
            return source == nil ? "Unknown source ID." : try evidence(Index.search(corpus.filter { $0.id != id }, source!.title))
        case "semantic", "search":
            let results = try await Semantic.search(desk, arg, progress: progress)
            corpus = try desk.shareable()
            return try evidence(!results.isEmpty ? results : found())
        case "timeline":
            return try evidence(found().enumerated().sorted { x, y in
                DotnetText.ordinalEquals(x.element.date, y.element.date) ? x.offset < y.offset : DotnetText.ordinalLess(x.element.date, y.element.date)
            }.map(\.element))
        case "coverage":
            var counts: [Units: Int] = [:]
            var domains: [String] = []
            for a in found() {
                if counts[Units(a.domain)] == nil { domains.append(a.domain) }
                counts[Units(a.domain), default: 0] += 1
            }
            let c = domains.map { "\($0): \(counts[Units($0)]!)" }.joined(separator: ", ")
            return c.isEmpty ? "Nothing stored matches." : c
        case "recent":
            return try evidence(corpus.filter { DotnetText.containsIgnoreCase($0.domain, DotnetText.trim(arg)) })
        case "quotes":
            return try evidence(corpus.filter { DotnetText.containsIgnoreCase($0.body, DotnetText.trim(arg)) })
        case "leads":
            let l = Index.leads(corpus).map { $0.anchor + " · sources " + $0.sources.prefix(4).map { String($0.id) }.joined(separator: ",") }.joined(separator: "\n")
            return l.isEmpty ? "No shared threads yet." : l
        case "statements":
            let name = DotnetText.trim(arg)
            let surname = DotnetText.split(name, " ").filter { !$0.isEmpty }.last ?? name
            var lines: [String] = []
            for a in Index.search(corpus, name, 30) {
                for s in Investigator.sentences(a.body) where DotnetText.containsIgnoreCase(s, surname) && Investigator.statementRx.isMatch(s) {
                    show(a, s)
                    lines.append("[source \(a.id), \(a.domain)] \(DotnetText.prefix(s, 400))")
                    if lines.count == 14 { return lines.joined(separator: "\n") }
                }
            }
            return lines.isEmpty ? "No quoted statements found." : lines.joined(separator: "\n")
        case "mentions":
            var names = arg.split(whereSeparator: { $0 == "|" || $0 == "&" || $0 == "," }).map { DotnetText.trim(String($0)) }.filter { !$0.isEmpty }
            if names.count < 2 { names = Investigator.andRx.split(arg).map(DotnetText.trim) }
            if names.count < 2 { return "Give two names separated by |." }
            let both = corpus.filter { a in names.allSatisfy { DotnetText.containsIgnoreCase(a.title + " " + a.body, $0) } }
            return both.isEmpty ? "No stored report names both \(names[0]) and \(names[1])." : "\(both.count) reports name both.\n" + (try evidence(both))
        case "figures":
            var lines: [String] = []
            for a in found() {
                for s in Investigator.sentences(a.body).filter({ Investigator.figureRx.isMatch($0) }).prefix(3) {
                    show(a, s)
                    lines.append("[source \(a.id), \(a.domain)] \(DotnetText.prefix(s, 360))")
                    if lines.count == 18 { return lines.joined(separator: "\n") }
                }
            }
            return lines.isEmpty ? "No figures found in matching reports." : lines.joined(separator: "\n")
        case "entities":
            var counts: [Units: Int] = [:]
            var names: [String] = []
            for a in found() {
                for m in Investigator.entityRx.matches(a.title + " " + a.body) {
                    if counts[Units(m.value)] == nil { names.append(m.value) }
                    counts[Units(m.value), default: 0] += 1
                }
            }
            let e = names.enumerated().sorted { x, y in
                let a = counts[Units(x.element)]!, b = counts[Units(y.element)]!
                return a != b ? a > b : x.offset < y.offset
            }.prefix(24).map { "\($0.element) (\(counts[Units($0.element)]!))" }.joined(separator: ", ")
            return e.isEmpty ? "No recurring names." : e
        case "compare":
            let ids = Investigator.digitsRx.matches(arg).map { Int64($0.value) ?? -1 }
            let a = ids.count < 2 ? nil : corpus.first { $0.id == ids[0] }
            let b = ids.count < 2 ? nil : corpus.first { $0.id == ids[1] }
            return a == nil || b == nil ? "Give two stored source IDs, such as 12 | 15." : try evidence([a!, b!], 1800)
        case "media":
            let m = try desk.exhibits().filter { $0.source == id }.prefix(5).map { "Unverified model observation: " + $0.description }.joined(separator: "\n")
            return m.isEmpty ? "No exhibits attached to that source." : m
        case "web":
            return try await webSearch(arg)
        case "news":
            do {
                return listing(try await Research.news(arg))
            } catch NewsroomError.http(let busy, _) where !Task.isCancelled {
                // GDELT throttles hard; the open web is the next best index of coverage.
                return "The news index is unavailable (\(busy)) Web results instead:\n" + (try await webSearch(arg + " news"))
            }
        case "open":
            let page = try await Research.open(address(arg))
            return try evidence([try stored(page.title, page.url, page.body, page.date)], 2400)
        case "fetch":
            guard let source else {
                // Small models mix up fetch and open; a URL or result number means open.
                let opened = try await Research.open(address(arg))
                return try evidence([try stored(opened.title, opened.url, opened.body, opened.date)], 2400)
            }
            let page = try await Research.open(source.url)
            return try evidence([try stored(source.title, source.url, page.body, source.date)], 2400)
        case "archive":
            return try await Research.archive(address(arg))
        case "wiki":
            guard let page = try await Research.wikipedia(arg) else { return "No encyclopedia article found." }
            return try evidence([try stored(page.title, page.url, page.body, page.date)], 2400)
        case "profile":
            guard let entity = try await Research.profile(arg) else { return "No structured record found under that name." }
            return try evidence([try stored(entity.label + " — Wikidata profile", entity.url, entity.facts, Clock.isoNow())], 3000)
        case "domain":
            let record = try await Research.domain(address(arg))
            return try evidence([try stored(record.title, record.url, record.body, record.date)], 2000)
        case "place":
            return try await Research.place(arg)
        case "papers": return try findings(try await Research.papers(arg), "No papers found.")
        case "courts": return try findings(try await Research.govInfo(arg, true, dataKey), "No court opinions found.")
        case "government": return try findings(try await Research.govInfo(arg, false, dataKey), "No government publications found.")
        case "spending": return try findings(try await Research.spending(arg), "No federal contracts or grants found.")
        case "donations": return try findings(try await Research.donations(arg, dataKey), "No FEC contributions found under that name.")
        case "lobbying": return try findings(try await Research.lobbying(arg), "No lobbying filings found.")
        case "companies": return try findings(try await Research.companies(arg), "No registered company found under that name.")
        case "filings": return try findings(try await Research.filings(arg), "No SEC filings mention that.")
        case "offshore": return try findings(try await Research.offshore(arg), "No similar names in the Offshore Leaks database.")
        case "sanctions": return try findings(try await Research.sanctions(arg, desk.root), "The sanctions list could not be checked.")
        case "nonprofits": return try findings(try await Research.nonprofits(arg), "No nonprofit found.")
        case "rules": return try findings(try await Research.rules(arg, dataKey), "No federal rules or dockets found.")
        case "documents": return try findings(try await Research.documents(arg), "No public documents found.")
        case "history": return try findings(try await Research.history(arg), "No historic newspaper pages found.")
        case "ties": return try findings(try await Research.ties(arg, brief), "No documented relationships found.")
        case "known":
            return try known(arg)
        case "images":
            let name = DotnetText.trim(arg)
            let pics = try await Research.pictures(name, "thing", brief)
            if let i = pictures.firstIndex(where: { FoldedUnits($0.name) == FoldedUnits(name) }) {
                pictures[i].found = pics
            } else {
                pictures.append((name, pics))
            }
            return pics.isEmpty
                ? "No freely licensed pictures of \(name) found."
                : "\(pics.count) pictures of \(name) found. They go on the board if \(name) is listed in Subjects.\n"
                    + pics.prefix(5).enumerated().map { "\($0.offset + 1). \($0.element.title) — \($0.element.license), \($0.element.credit) (\($0.element.origin))" }.joined(separator: "\n")
        default:
            return try evidence(found())
        }
    }

    /// Records become citable sources at once, with their facts; documents to open are listed.
    func findings(_ found: [Finding], _ empty: String) throws -> String {
        if found.isEmpty { return empty }
        var text = ""
        var kept: [Article] = []
        var learned = 0
        for f in found where !f.body.isEmpty {
            let article = try stored(f.title, f.url, f.body, f.date)
            kept.append(article)
            if let facts = f.facts, !facts.isEmpty { learned += try Facts.store(desk, article, facts) }
        }
        if !kept.isEmpty { text += try evidence(kept, 1600) }
        if learned > 0 { text += "\n(\(learned) facts from these records are now on file.)" }
        let listed = found.filter { $0.body.isEmpty }.map { WebHit(title: $0.title, url: $0.url, snippet: $0.summary, date: $0.date, site: $0.origin) }
        if !listed.isEmpty { text += (text.isEmpty ? "" : "\n") + listing(listed) }
        return text
    }

    /// Runs one research tool outside an investigation, keeping what it finds in the memory.
    public func lookup(_ tool: String, _ argument: String, progress: @escaping @Sendable (String) -> Void) async throws -> String {
        corpus = try desk.shareable()
        brief = argument
        return try await use(tool, Desk.followUpArgument(tool, argument), progress)
    }

    /// A stored source research may use: never one marked confidential.
    func openable(_ id: Int64) throws -> Article? {
        try desk.isConfidential(id) ? nil : try desk.articleById(id)
    }

    /// What the newsroom already holds about a name, made citable for this investigation.
    func known(_ name: String) throws -> String {
        var lines: [String] = []
        var sources = Set<Int64>()
        if let actor = try desk.known(name) {
            for f in try desk.factsAbout(actor.id).prefix(16) {
                guard let a = try corpus.first(where: { $0.id == f.source }) ?? openable(f.source) else { continue }
                show(a, f.quote)
                sources.insert(a.id)
                lines.append("[source \(a.id), \(a.domain)\(f.date.isEmpty ? "" : ", " + f.date)] \(f.sentence): “\(f.quote)”")
            }
        }
        for (p, _) in try desk.find(name, nil, 10) {
            if lines.count >= 24 || !Facts.named(name, p.text) { continue }
            guard let a = try corpus.first(where: { $0.id == p.article }) ?? openable(p.article) else { continue }
            show(a, p.text)
            sources.insert(a.id)
            lines.append("[source \(a.id), \(a.domain)] \(DotnetText.prefix(p.text, 360))")
        }
        var cases: [String] = []
        for c in try desk.cases() where try desk.caseSources(c.id).contains(where: sources.contains) {
            cases.append("RSN-\(DotnetText.pad(Int(c.id), 3)) “\(c.draft.title)”")
        }
        if !cases.isEmpty { lines.insert("Already part of: " + cases.prefix(5).joined(separator: "; "), at: 0) }
        return lines.isEmpty ? "Nothing on file about \(name) yet." : lines.joined(separator: "\n")
    }

    // ---- Connections and follow-ups -------------------------------------------------

    static func isJSONError(_ e: Error) -> Bool { e is JSONError }

    /// `HttpRequestException or InvalidDataException or JsonException`, not cancelled.
    static func readable(_ e: Error) -> Bool {
        if Task.isCancelled { return false }
        if e is JSONError { return true }
        if let x = e as? NewsroomError { return x.isHttpOrInvalidData }
        return false
    }

    /// `HttpRequestException or IOException or InvalidOperationException`, not cancelled.
    static func unavailable(_ e: Error) -> Bool {
        if Task.isCancelled { return false }
        guard let x = e as? NewsroomError else { return false }
        switch x {
        case .http, .io, .invalidOperation: return true
        default: return false
        }
    }

    /// For the strongest new links, asks what facts would confirm or rule them out.
    func missingPieces(_ caseId: Int64, _ log: @escaping @Sendable (String) -> Void) async throws {
        let asked = Set(try desk.followUps(caseId).map(\.link))
        // A link drawn partly from confidential material is never turned into web searches.
        let secret = try desk.confidential()
        for link in try desk.links(caseId).filter({ ["chain", "timing", "elsewhere"].contains($0.kind) && !asked.contains($0.id) }).prefix(6) {
            if try desk.factsByIds(link.facts).contains(where: { secret.contains($0.source) }) { continue }
            log("Working out what would confirm or rule out: " + link.title)
            let json = try await models.chat(system: try Prompts.text("investigator-system.txt"),
                                             prompt: try Prompts.fill("investigator-missing-pieces.txt", [
                                                 "brief": brief, "link_title": link.title, "link_detail": link.detail, "menu": Investigator.menu(Investigator.searchable),
                                             ]),
                                             schema: try Prompts.text("investigator-missing-pieces-schema.json"), maxTokens: 700)
            for piece in try JSON.arr(JSON.get(try JSON.parse(json), "Pieces")) {
                let tool = JSON.s(JSON.get(piece, "Tool"))
                let question = DotnetText.trim(JSON.s(JSON.get(piece, "Question")))
                let argument = DotnetText.trim(JSON.s(JSON.get(piece, "Argument")))
                if Investigator.toolKeys.contains(tool) && DotnetText.length(question) > 8 && DotnetText.length(argument) > 1 {
                    try desk.addFollowUp(caseId, link.id, question, tool, argument)
                }
            }
        }
    }

    func caseFile(_ caseId: Int64) throws -> CaseFile {
        guard let file = try desk.cases().first(where: { $0.id == caseId }) else {
            throw NewsroomError.invalidOperation("Sequence contains no matching element")
        }
        return file
    }

    /// Reads a case's sources for facts, indexes them, finds connections and proposes
    /// follow-ups. Returns how many new links were found.
    @discardableResult
    public func connect(_ caseId: Int64, _ model: String, log: @escaping @Sendable (String) -> Void) async throws -> Int {
        let file = try caseFile(caseId)
        if brief.isEmpty { brief = file.draft.title }
        try await models.ready(model, progress: log)
        let sources = try desk.caseSources(caseId).compactMap { try desk.articleById($0) }
        var learned = 0
        for (i, s) in sources.enumerated() {
            log("Reading source \(i + 1) of \(sources.count) for facts")
            do {
                learned += try await Facts.read(desk, models, s, model)
            } catch where Investigator.readable(error) {
                log("Could not read that source for facts: " + errorMessage(error))
            }
        }
        if learned > 0 { log("\(learned) new sourced facts on file.") }
        do {
            try await desk.vectors.catchUp(progress: log)
        } catch where Investigator.unavailable(error) {
            log("Search by meaning is unavailable, so similar findings are skipped: " + errorMessage(error))
        }
        // Sources from the public record of enforcement also teach the schemes they describe (harvest.md 7).
        do {
            let kept = try await Harvest.run(desk, models, sources, log: log)
            if kept > 0 { log("\(kept) scheme\(kept == 1 ? "" : "s") harvested from the public record.") }
        } catch where Investigator.readable(error) {
            log("Schemes could not be read: " + errorMessage(error))
        }
        log("Looking for connections")
        let fresh = try desk.saveLinks(caseId, try Connections.find(desk, caseId))
        log(fresh.isEmpty ? "No new connections." : "\(fresh.count) new possible connection\(fresh.count == 1 ? "" : "s") to review.")
        // Watched hypotheses say when they grow stronger or weaker (stories.md 6).
        for c in try desk.rewatch(caseId) {
            log("A watched hypothesis grew \(c.change): \(Stories.upTo3(c.before)) to \(Stories.upTo3(c.after)).")
        }
        // The questions an investigator asks of the case's parties (packs.md 5.3).
        let asked = try desk.askLenses(caseId)
        if asked > 0 { log("\(asked) research question\(asked == 1 ? "" : "s") to follow up.") }
        // Ties the shape of the graph says are probably there (learn.md 3).
        let predicted = try desk.predictTies(caseId)
        if predicted > 0 { log("\(predicted) predicted tie\(predicted == 1 ? "" : "s") to look for.") }
        // The model brainstorms; only what the facts bear out is shown (learn.md 4).
        do {
            let steps = try await desk.brainstormCase(caseId, models)
            if steps > 0 { log("\(steps) brainstormed idea\(steps == 1 ? "" : "s") to check.") }
        } catch where Investigator.readable(error) {
            log("Ideas could not be brainstormed: " + errorMessage(error))
        }
        // Every hypothesis meets its sceptic; the doubts become research steps (stories.md 4).
        do {
            let doubts = try await desk.doubt(caseId, models)
            if doubts > 0 { log("\(doubts) doubt\(doubts == 1 ? "" : "s") about the hypotheses to check.") }
        } catch where Investigator.readable(error) {
            log("The sceptic could not be asked: " + errorMessage(error))
        }
        do {
            try await missingPieces(caseId, log)
        } catch where Investigator.readable(error) {
            log("Follow-ups could not be worked out: " + errorMessage(error))
        }
        return fresh.count
    }

    /// Runs a case's open follow-ups, adds what they find to the case, and connects again.
    public func followUp(_ caseId: Int64, _ model: String, log: @escaping @Sendable (String) -> Void) async throws -> Int {
        let file = try caseFile(caseId)
        brief = file.draft.title + " " + file.draft.summary
        corpus = try desk.shareable()
        for task in try desk.followUps(caseId).filter({ $0.status == "open" }).prefix(8) {
            try Task.checkCancellation()
            log("\(task.tool) · \(task.argument)")
            hits = []
            var output: String
            do {
                output = try await use(task.tool, Desk.followUpArgument(task.tool, task.argument), log)
                // A search that only listed results: read the most relevant one.
                if !hits.isEmpty, let best = nextBest([]), best.tool == "open" {
                    output += "\n" + (try await use("open", best.arg, log))
                }
            } catch where !Task.isCancelled {
                output = "\(task.tool) unavailable: \(errorMessage(error))"
            }
            try desk.finishFollowUp(task.id, DotnetText.prefix(output, 900))
        }
        try desk.addCaseSources(caseId, seenIds)
        return try await connect(caseId, model, log: log)
    }

    /// Reads stored wire reports for facts, newest first, so later cases can find them.
    public func readWire(_ limit: Int, _ model: String, log: @escaping @Sendable (String) -> Void) async throws -> Int {
        try await models.ready(model, progress: log)
        let unread = try desk.unreadForFacts(limit)
        var learned = 0
        for (i, a) in unread.enumerated() {
            log("Reading report \(i + 1) of \(unread.count) for facts")
            do {
                learned += try await Facts.read(desk, models, a, model)
            } catch where Investigator.readable(error) {}
        }
        do {
            try await desk.vectors.catchUp(progress: log)
        } catch where Investigator.unavailable(error) {
            log("Search by meaning is unavailable: " + errorMessage(error))
        }
        return learned
    }

    // ---- The research loop ----------------------------------------------------------

    static func fileName(_ path: String) -> String {
        let u = Array(path.utf16)
        let start = (u.lastIndex(where: { $0 == 0x2F || $0 == 0x5C }) ?? -1) + 1
        return DotnetText.string(u[start...])
    }

    /// `JsonSerializer.Deserialize<Draft>`: case-sensitive names, typed values; JSON errors
    /// (syntax or type) are `JSONError`. Nil for `null`.
    static func deserializeDraft(_ json: String) throws -> Draft? {
        guard let root = try JSON.parse(json) else { return nil }
        func bad() -> JSONError { JSONError("The JSON value could not be converted to Newsroom.Draft.") }
        guard root.members != nil else { throw bad() }
        func string(_ v: JSONValue?) throws -> String? {
            guard let v, !v.isNull else { return nil }
            guard let s = v.string else { throw bad() }
            return s
        }
        func array(_ v: JSONValue?) throws -> [JSONValue]? {
            guard let v, !v.isNull else { return nil }
            guard let a = v.array else { throw bad() }
            return a
        }
        var claims: [Claim] = []
        for c in try array(root["Claims"]) ?? [] {
            if c.isNull { continue }
            guard c.members != nil else { throw bad() }
            var source: Int64 = 0
            if let s = c["Source"], !s.isNull {
                guard case .int(let n) = s else { throw bad() }
                source = n
            }
            claims.append(Claim(text: try string(c["Text"]) ?? "", source: source, quote: try string(c["Quote"]) ?? ""))
        }
        var subjects: [Subject]? = nil
        if let list = try array(root["Subjects"]) {
            subjects = try list.filter { !$0.isNull }.map { s in
                guard s.members != nil else { throw bad() }
                return Subject(name: try string(s["Name"]) ?? "", kind: try string(s["Kind"]) ?? "", role: try string(s["Role"]) ?? "")
            }
        }
        return Draft(title: try string(root["Title"]) ?? "", summary: try string(root["Summary"]) ?? "", claims: claims,
                     openQuestion: try string(root["OpenQuestion"]) ?? "", subjects: subjects)
    }

    /// Researches a topic with the model and saves a cited draft for review. Returns the case ID.
    public func investigate(_ topic: String, _ model: String, progress: @escaping @Sendable (String) -> Void) async throws -> Int64 {
        corpus = try desk.shareable()
        brief = topic
        var seeds: [Article]
        do {
            // Everything on file, by words and meaning: earlier reporting may hold the key.
            seeds = Array(try await Semantic.search(desk, topic, progress: progress).prefix(5))
            corpus = try desk.shareable()
        } catch where Investigator.unavailable(error) {
            seeds = Index.search(corpus, topic, 5)
        }
        if seeds.isEmpty { seeds = Index.search(corpus, topic, 5) }
        let run = try desk.begin(topic, Investigator.fileName(model))
        let desk = self.desk
        let log: @Sendable (String) -> Void = { line in
            try? desk.log(run, line)
            progress(line)
        }
        do {
            try await models.ready(model, progress: progress)
            var history = seeds.isEmpty ? try Prompts.text("investigator-notebook-empty.txt") : try evidence(seeds)
            let menu = Investigator.menu() + "\n" + (try Prompts.text("investigator-tool-draft.txt"))
            // With little on file, start where a reporter would: a web search on the brief.
            if seeds.count < 3 {
                log("web · " + topic)
                do {
                    history += "\nweb " + topic + " returned:\n" + (try await webSearch(topic))
                    try? desk.call("web", true, "", run)
                } catch where !Task.isCancelled {
                    try? desk.call("web", false, Scores.note(errorMessage(error)), run)
                    history += "\nweb search unavailable: " + errorMessage(error)
                }
            }
            let steps = Investigator.parseInteger(try desk.setting("research-steps")).flatMap { $0 >= Int64(Int32.min) && $0 <= Int64(Int32.max) ? Int($0) : nil }
                .map { min(max($0, 3), 40) } ?? Investigator.defaultSteps
            // Roughly three characters a token keeps notes, menu and reply inside the context.
            let budget = min(max((models.context - 1800) * 3 - DotnetText.length(menu), 4000), 120_000)
            var done = [key("web", topic)]
            var repeats = 0
            var nudges = 0
            func perform(_ tool: String, _ arg: String, _ why: String) async throws {
                done.append(key(tool, arg))
                log(tool + " · " + arg)
                if !why.isEmpty { log("Why: " + why) }
                var output: String
                do {
                    output = try await use(tool, arg, progress)
                    try? desk.call(tool, true, "", run)
                } catch where !Task.isCancelled {
                    output = "\(tool) unavailable: \(errorMessage(error))"
                    // Every call is kept for the research tiles (scores.md 1.5).
                    try? desk.call(tool, false, Scores.note(errorMessage(error)), run)
                }
                history += "\n\(tool) \(arg) returned:\n\(output)"
                try desk.log(run, DotnetText.prefix(output, 1600))
            }
            let system = try Prompts.text("investigator-system.txt")
            for i in 0..<steps {
                let left = steps - i
                log("Research step \(i + 1) of \(steps)")
                if DotnetText.length(history) > budget {
                    history = DotnetText.substring(history, from: DotnetText.length(history) - budget)
                }
                let (read, sites) = reading()
                let urls = Set(read.map { FoldedUnits(Investigator.trimSlash($0.url)) })
                let unread = offered.filter { !urls.contains(FoldedUnits(Investigator.trimSlash($0.url))) }.prefix(6)
                let status = try Prompts.fill("investigator-status.txt", [
                    "read_count": String(read.count), "read_plural": read.count == 1 ? "" : "s",
                    "site_count": String(sites.count), "site_plural": sites.count == 1 ? "" : "s",
                    "site_list": sites.isEmpty ? "" : " (" + sites.prefix(8).joined(separator: ", ") + ")",
                    "unread_block": unread.isEmpty ? "" : "\nResults not opened yet:\n" + unread.map { "- \($0.title) — \($0.url)" }.joined(separator: "\n"),
                ])
                let prompt = try Prompts.fill("investigator-plan.txt", [
                    "topic": topic, "left": String(left), "left_plural": left == 1 ? "" : "s", "menu": menu,
                    "done": done.joined(separator: "; "), "status": status, "history": history,
                ])
                let reply = try await models.chat(system: system, prompt: prompt, schema: try Prompts.text("investigator-plan-schema.json"), maxTokens: 400)
                guard let action = try JSON.parse(reply), let toolNode = JSON.get(action, "tool") else { throw JSON.missing }
                let tool = JSON.s(toolNode)
                let arg = DotnetText.trim(JSON.s(JSON.get(action, "argument")))
                let why = DotnetText.trim(JSON.s(JSON.get(action, "why")))
                if tool == "draft" {
                    // Small models stop after one source. Read further while there is something
                    // worth reading and steps to spare.
                    if sites.count < 3 && left > 1 && nudges < 3, let more = nextBest(done) {
                        nudges += 1
                        log("Only \(sites.count) site\(sites.count == 1 ? "" : "s") read. Reading more before the draft.")
                        try await perform(more.tool, more.arg, "Confirm the story in another independent source.")
                        continue
                    }
                    break
                }
                if Investigator.repeats(key(tool, arg), done) {
                    // A repeat costs nothing new, so take the step a reporter would take instead.
                    if let instead = nextBest(done) {
                        log("Repeat of \(tool) · \(arg). Doing something new instead.")
                        try await perform(instead.tool, instead.arg, "Follow an unread lead instead of repeating a step.")
                        continue
                    }
                    history += "\n" + (try Prompts.fill("investigator-repeat-note.txt", ["tool": tool, "argument": arg]))
                    log("Skipped a repeat: \(tool) · \(arg)")
                    repeats += 1
                    if repeats >= 3 {
                        log("Research is repeating itself. Moving on to the draft.")
                        break
                    }
                    continue
                }
                try await perform(tool, arg, why)
            }

            if seen.isEmpty {
                throw NewsroomError.invalidOperation("The research found nothing citable. Add sources, or try a more specific brief.")
            }
            // Newest reading first, until the draft prompt is full; one source per site first.
            let packetBudget = min(max((models.context - 3400) * 3, 4000), 120_000)
            var selected: [Article] = []
            var packet = ""
            let newest = Array(order.reversed())
            func article(_ id: Int64) throws -> Article {
                if let a = corpus.first(where: { $0.id == id }) { return a }
                guard let a = try desk.shareable().first(where: { $0.id == id }) else {
                    throw NewsroomError.invalidOperation("Sequence contains no matching element")
                }
                return a
            }
            var domains = Set<Units>()
            var firsts: [Int64] = []
            for sid in newest where domains.insert(Units(try article(sid).domain)).inserted { firsts.append(sid) }
            for sid in firsts + newest.filter({ !firsts.contains($0) }) {
                let a = try article(sid)
                let text = DotnetText.prefix(seen[sid]!, 3000)
                let line = DotnetJSON.encode(.object([
                    JSONMember("Source", .int(a.id)), JSONMember("Title", .string(a.title)), JSONMember("Domain", .string(a.domain)), JSONMember("Text", .string(text)),
                ]))
                if DotnetText.length(packet) + DotnetText.length(line) > packetBudget && !selected.isEmpty { break }
                packet += line + DotnetText.newLine
                selected.append(Article(id: a.id, title: a.title, url: a.url, body: text, date: a.date))
            }
            var prompt = try Prompts.fill("investigator-draft.txt", ["topic": topic, "packet": packet])
            let draftSchema = try Prompts.text("investigator-draft-schema.json")
            var attempt = 0
            while true {
                log(attempt == 0 ? "Drafting cited findings" : "Correcting source quotations")
                let json = try await models.chat(system: system, prompt: prompt, schema: draftSchema, maxTokens: 2600)
                do {
                    guard let draft = try Investigator.deserializeDraft(json) else { throw NewsroomError.invalidData("Missing draft.") }
                    try Task.checkCancellation()
                    var grounded = Investigator.ground(draft, selected)
                    if grounded.claims.count < draft.claims.count {
                        log("Dropped \(draft.claims.count - grounded.claims.count) claim(s) whose quotation is not in the sources.")
                    }
                    if grounded.claims.isEmpty { throw NewsroomError.invalidData("No claim quoted its source exactly.") }
                    let subjects = Investigator.subjects(grounded, selected)
                    grounded.subjects = subjects
                    let caseId = try desk.saveDraft(grounded, Investigator.fileName(model), selected)
                    try await pin(caseId, draft, subjects, log)
                    try desk.addCaseSources(caseId, seenIds)
                    try desk.runCase(run, caseId)
                    // The pages the case leaned on may be worth watching (scores.md 6).
                    try? Scores.saveCasePages(desk, caseId)
                    // Keep each cited page as it stands now, so the story can still show it if it changes.
                    if try desk.setting("keep-cited") != "off" {
                        let kept = try await Snapshots.keepCited(desk, grounded.claims.map(\.source), progress: { _ in }, fetch: Research.fetch)
                        if kept > 0 { log("Kept a dated copy of \(kept) cited page(s).") }
                    }
                    do {
                        try await connect(caseId, model, log: log)
                    } catch where !Task.isCancelled {
                        log("Connections could not be worked out: " + errorMessage(error))
                    }
                    try desk.finish(run, "Completed")
                    return caseId
                } catch NewsroomError.invalidData(let message) where attempt < 2 {
                    prompt += "\n" + (try Prompts.fill("investigator-draft-retry.txt", ["error": message]))
                }
                attempt += 1
            }
        } catch {
            try? desk.log(run, errorMessage(error))
            try? desk.finish(run, Task.isCancelled ? "Cancelled" : "Failed")
            throw error
        }
    }

    // ---- Grounding and subjects -----------------------------------------------------

    /// Holds every quotation to the evidence. A quotation that differs only in spacing or
    /// punctuation, or paraphrases one sentence of its source, is replaced with that sentence
    /// verbatim. Claims with no such sentence in any source are dropped.
    public static func ground(_ draft: Draft, _ evidence: [Article]) -> Draft {
        var kept: [Claim] = []
        func text(_ a: Article) -> String { a.title + " " + a.body }
        for claim in draft.claims {
            let quote = DotnetText.trim(DotnetText.trim(claim.quote), "\"“”")
            let cited = evidence.first { $0.id == claim.source }
            if let cited, DotnetText.length(quote) >= 12, DotnetText.containsIgnoreCase(text(cited), quote) {
                kept.append(Claim(text: claim.text, source: claim.source, quote: quote))
                continue
            }
            let wanted = Index.termSet(quote.isEmpty ? claim.text : quote)
            if wanted.isEmpty { continue }
            func best(_ a: Article) -> (source: Article, sentence: String, score: Double) {
                var top: (source: Article, sentence: String, score: Double)? = nil
                for x in sentences(a.body) + [a.title] {
                    let score = Double(Index.terms(x).filter { wanted.contains(Units($0)) }.count) / Double(wanted.count)
                    if top == nil || score > top!.score { top = (a, x, score) }
                }
                return top!
            }
            var match: (source: Article, sentence: String, score: Double)? = cited.map(best)
            if (match?.score ?? 0) < 0.6 {
                // The model may have cited the wrong source for a sentence it did read.
                var elsewhere: (source: Article, sentence: String, score: Double)? = nil
                for e in evidence {
                    let b = best(e)
                    if elsewhere == nil || b.score > elsewhere!.score { elsewhere = b }
                }
                if let elsewhere, elsewhere.score >= 0.75 { match = elsewhere }
            }
            guard let m = match, m.score >= 0.6, DotnetText.length(m.sentence) >= 12 else { continue }
            let sentence = DotnetText.prefix(m.sentence, 320)
            if DotnetText.containsIgnoreCase(text(m.source), sentence) {
                kept.append(Claim(text: claim.text, source: m.source.id, quote: sentence))
            }
        }
        var seenPairs = Set<Units>()
        var out = draft
        out.claims = kept.filter { seenPairs.insert(Units("\($0.source)\u{0}" + $0.quote)).inserted }
        return out
    }

    /// Subjects the sources actually name. Anything the model invented is dropped.
    public static func subjects(_ draft: Draft, _ evidence: [Article]) -> [Subject] {
        let text = (evidence.map { $0.title + " " + $0.body } + draft.claims.map(\.text)).joined(separator: "\n")
        var names = Set<FoldedUnits>()
        return Array((draft.subjects ?? []).map { s in
            Subject(name: DotnetText.trim(Regexes.whitespace.replace(s.name, " ")),
                    kind: Desk.kinds.contains(s.kind) ? s.kind : "thing",
                    role: DotnetText.trim(s.role))
        }.filter { s in
            guard DotnetText.length(s.name) > 1, let first = s.name.utf16.first,
                  let scalar = Unicode.Scalar(UInt32(first)), scalar.properties.isAlphabetic,
                  DotnetText.containsIgnoreCase(text, s.name) else { return false }
            return names.insert(FoldedUnits(s.name)).inserted
        }.prefix(8))
    }

    /// Puts the subjects on the board, finds a picture for each, and lists people for legal review.
    func pin(_ caseId: Int64, _ draft: Draft, _ subjects: [Subject], _ log: @escaping @Sendable (String) -> Void) async throws {
        let people = subjects.filter { $0.kind == "person" }.map { Person(name: $0.name, role: $0.role, legal: "pending") }
        if !people.isEmpty {
            var meta = try caseFile(caseId).meta
            meta.people = people
            try desk.saveMeta(caseId, meta)
        }
        let context = draft.title + " " + draft.summary + " " + draft.claims.map(\.text).joined(separator: " ")
        for s in subjects {
            try desk.addFigure(caseId, s.name, s.kind, s.role)
            do {
                log("Finding a picture of " + s.name)
                let problems = Locked<[String]>([])
                let wanted = Index.termSet(s.name)
                let found: [Picture]
                if let known = pictures.first(where: { Index.termSet($0.name) == wanted }) {
                    found = known.found
                } else {
                    found = try await Research.pictures(s.name, s.kind, context + " " + s.role, problem: { p in problems.with { $0.append(p) } })
                }
                var pinned = false
                for choice in Research.ranked(found, s.kind, s.name, context + " " + s.role).prefix(3) {
                    do {
                        let path = try await Research.download(choice, desk.root)
                        try desk.setPicture(caseId, s.name, path, choice, false)
                        pinned = true
                        break
                    } catch let x as NewsroomError where x.isHttpOrInvalidData && !Task.isCancelled {}
                }
                if !pinned {
                    let first = problems.with { $0.first }
                    log(first != nil ? "No picture for \(s.name) yet: \(first!) Search again from the board later." : "No safe match for " + s.name + ". Choose one on the board.")
                }
            } catch where !Task.isCancelled {
                log("No picture for \(s.name): \(errorMessage(error))")
            }
        }
    }
}
