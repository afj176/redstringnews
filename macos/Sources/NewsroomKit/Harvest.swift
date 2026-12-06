// The scheme harvester (shared/spec/harvest.md; windows/Newsroom/Harvest.cs): reads prosecuted,
// audited and exposed cases from the public record and turns each into a scheme template, its
// parties made roles and its acts put in order. Templates of the same shape merge, and how many
// real cases share a shape says how common the scheme is. The merged templates run on every case
// as patterns, each traceable to its cases.
//
// Only the reading is done by the model. Everything from its answer on is exact, so every
// platform makes the same templates from the same answer.
import Foundation

public enum Harvest {
    public struct Role: Sendable, Equatable {
        public let kind: String
        public let fine: String
    }

    public struct Act: Sendable, Equatable {
        public let relation: String
        public let subject: Int
        public let object: Int
        public let date: String
    }

    /// One case's scheme: its words, then its shape (harvest.md 3).
    public struct Template: Sendable, Equatable {
        public let name: String
        public let summary: String
        public let outcome: String
        public let caught: String
        public let flags: [String]
        public let records: [String]
        public let defences: [String]
        public let roles: [Role]
        public let acts: [Act]
        public let order: [String]
        public let key: String
    }

    /// Templates of one shape, merged (harvest.md 4).
    public struct Scheme: Sendable {
        public let id: String
        public let first: Template
        public let sources: [Int64]
        public let flags: [String]
        public let records: [String]
        public let defences: [String]
        public let caught: [String]
        /// Each outcome with how many templates have it, in ordinal order.
        public let outcomes: [(key: String, value: Int)]

        public var count: Int { sources.count }
    }

    public static let outcomes = ["charged", "convicted", "pleaded", "settled", "fined", "debarred", "audited", "other"]

    static let parties = ["person", "organization", "place", "thing", "event"]

    /// Hosts of the public record (`shared/harvest/sources.json`); their subdomains count too.
    public static let domains: [String] = {
        do {
            return (try Shared.json("harvest/sources.json")["domains"]?.array ?? []).map(\.text)
        } catch {
            fatalError("The hosts of the public record cannot be read: \(error)")
        }
    }()

    /// The feeds of enforcement news an editor can follow in one step (harvest.md 7.1).
    public static let feeds: [(name: String, url: String)] = {
        do {
            return (try Shared.json("harvest/sources.json")["feeds"]?.array ?? []).map {
                (name: $0["name"]?.text ?? "", url: $0["url"]?.text ?? "")
            }
        } catch {
            fatalError("The feeds of enforcement news cannot be read: \(error)")
        }
    }()

    /// How many records of the wire are read after one refresh (harvest.md 7.2).
    public static let eachRefresh = 5

    /// Whether a source is from the public record of enforcement (harvest.md 2).
    public static func isRecord(_ url: String) -> Bool {
        let host = Breakers.domain(url)
        return !host.isEmpty && domains.contains { DotnetText.ordinalEquals(host, $0) || DotnetText.endsWithOrdinal(host, "." + $0) }
    }

    static func has(_ list: [String], _ s: String) -> Bool { list.contains { DotnetText.ordinalEquals($0, s) } }

    /// `Regex.Replace(s, @"\s+", " ")`: every run of .NET whitespace one space.
    static func spaced(_ s: String) -> String {
        var out: [UInt16] = []
        var inRun = false
        for u in s.utf16 {
            if DotnetText.isWhiteSpace(u) {
                if !inRun { out.append(0x20) }
                inRun = true
            } else {
                out.append(u)
                inRun = false
            }
        }
        return DotnetText.string(out)
    }

    static func clean(_ s: String, _ most: Int) -> String {
        let t = DotnetText.trim(spaced(s))
        return DotnetText.length(t) > most ? DotnetText.trimEnd(DotnetText.prefix(t, most)) : t
    }

    /// `string.Equals(a, b, StringComparison.OrdinalIgnoreCase)`.
    static func sameIgnoringCase(_ a: String, _ b: String) -> Bool {
        DotnetText.length(a) == DotnetText.length(b) && DotnetText.startsWithIgnoreCase(a, b)
    }

    static func cleanList(_ list: JSONValue?, _ each: Int, _ most: Int) -> [String] {
        var kept: [String] = []
        for n in list?.array ?? [] {
            let s = clean(n.string ?? "", each)
            if !s.isEmpty && !kept.contains(where: { sameIgnoringCase($0, s) }) && kept.count < most { kept.append(s) }
        }
        return kept
    }

    static func partyName(_ s: String) -> String { DotnetText.lowerInvariant(DotnetText.trim(spaced(s))) }

    private struct Found {
        let s: String
        let sKind: String
        let sFine: String
        let rel: String
        let o: String
        let oKind: String
        let oFine: String
        let date: String
    }

    /// A case's template from the model's answer (harvest.md 3), or nil when the answer has no
    /// scheme of at least two acts between at least two parties.
    public static func read(_ answer: String) -> Template? {
        guard let root = try? DotnetJSON.parse(answer), root.members != nil else { return nil }
        let scheme = root["Scheme"].flatMap { $0.members != nil ? $0 : nil }
        func text(_ key: String) -> String { scheme?[key]?.string ?? "" }
        let name = clean(text("Name"), 80)
        if name.isEmpty { return nil }
        let outcome = DotnetText.lowerInvariant(clean(text("Outcome"), 20))
        var acts: [Found] = []
        for f in Facts.parse(answer) {
            if f.modality == "not" || f.modality == "planned" || !has(parties, f.subjectKind) { continue }
            let s = partyName(f.subject)
            if s.isEmpty { continue }
            let relation = Ontology.map(f.relation, f.family)
            if relation == "other" { continue }
            let objectName = partyName(f.object)
            let party = has(parties, f.objectKind) && !objectName.isEmpty
            let o = party ? objectName : ""
            if DotnetText.ordinalEquals(o, s) { continue }
            acts.append(Found(s: s, sKind: f.subjectKind, sFine: Ontology.fine(f.subjectType, f.subjectKind), rel: relation, o: o,
                              oKind: party ? f.objectKind : "", oFine: party ? Ontology.fine(f.objectType, f.objectKind) : "",
                              date: Facts.day(f.date)))
        }
        if acts.isEmpty { return nil }
        // Joined to the first act, in order; each act once; at most six.
        var joined: Set<Units> = [Units(acts[0].s)]
        if !acts[0].o.isEmpty { joined.insert(Units(acts[0].o)) }
        var keep: Set<Int> = [0]
        var grew = true
        while grew {
            grew = false
            for i in 1..<max(1, acts.count) where !keep.contains(i)
                && (joined.contains(Units(acts[i].s)) || (!acts[i].o.isEmpty && joined.contains(Units(acts[i].o)))) {
                keep.insert(i)
                joined.insert(Units(acts[i].s))
                if !acts[i].o.isEmpty { joined.insert(Units(acts[i].o)) }
                grew = true
            }
        }
        var seen = Set<Units>()
        var kept: [Found] = []
        for i in keep.sorted() {
            let a = acts[i]
            if seen.insert(Units(a.rel + "\u{0}" + a.s + "\u{0}" + a.o)).inserted { kept.append(a) }
        }
        if kept.count > 6 { kept = Array(kept.prefix(6)) }
        var names: [Units: Int] = [:]
        var roles: [Role] = []
        func roleOf(_ n: String, _ kind: String, _ fine: String) -> Int {
            if n.isEmpty { return 0 }
            if let i = names[Units(n)] { return i }
            roles.append(Role(kind: kind, fine: fine))
            names[Units(n)] = roles.count
            return roles.count
        }
        var shaped: [Act] = []
        for a in kept {
            let s = roleOf(a.s, a.sKind, a.sFine)
            let o = roleOf(a.o, a.oKind, a.oFine)
            shaped.append(Act(relation: a.rel, subject: s, object: o, date: a.date))
        }
        if shaped.count < 2 || roles.count < 2 { return nil }
        var order: [String] = []
        for i in 0..<shaped.count {
            for j in (i + 1)..<max(i + 1, shaped.count) {
                if Connections.before(shaped[i].date, shaped[j].date) {
                    order.append("a\(i + 1) before a\(j + 1)")
                } else if Connections.before(shaped[j].date, shaped[i].date) {
                    order.append("a\(j + 1) before a\(i + 1)")
                }
            }
        }
        let key = shaped.map { "\($0.relation)(p\($0.subject),\($0.object > 0 ? "p\($0.object)" : ""))" }.joined(separator: ";")
            + "|" + roles.enumerated().map { "p\($0.offset + 1):\($0.element.kind)" }.joined(separator: ",")
            + "|" + order.joined(separator: ",")
        return Template(name: name, summary: clean(text("Summary"), 300), outcome: has(outcomes, outcome) ? outcome : "other",
                        caught: clean(text("Caught"), 200), flags: cleanList(scheme?["Flags"], 120, 8),
                        records: cleanList(scheme?["Records"], 120, 6), defences: cleanList(scheme?["Defences"], 120, 6),
                        roles: roles, acts: shaped, order: order, key: key)
    }

    /// A template as stored (harvest.md 5): compact, with the default encoder (json-encoding.md).
    public static func toJson(_ t: Template) -> String {
        DotnetJSON.encode(JSONValue.obj(
            ("Name", .string(t.name)), ("Summary", .string(t.summary)), ("Outcome", .string(t.outcome)), ("Caught", .string(t.caught)),
            ("Flags", JSONValue.strings(t.flags)), ("Records", JSONValue.strings(t.records)), ("Defences", JSONValue.strings(t.defences)),
            ("Roles", .array(t.roles.map { JSONValue.obj(("Kind", .string($0.kind)), ("Fine", .string($0.fine))) })),
            ("Acts", .array(t.acts.map {
                JSONValue.obj(("Relation", .string($0.relation)), ("Subject", .int(Int64($0.subject))), ("Object", .int(Int64($0.object))),
                              ("Date", .string($0.date)))
            })),
            ("Order", JSONValue.strings(t.order)), ("Key", .string(t.key))
        ))
    }

    /// A template from its stored JSON. Throws `invalidData` when it is not JSON.
    public static func fromJson(_ s: String) throws -> Template {
        let n = try DotnetJSON.parse(s)
        func str(_ v: JSONValue?, _ key: String) -> String { v?[key]?.string ?? "" }
        func list(_ key: String) -> [String] { (n[key]?.array ?? []).map { $0.string ?? "" } }
        return Template(
            name: str(n, "Name"), summary: str(n, "Summary"), outcome: str(n, "Outcome"), caught: str(n, "Caught"),
            flags: list("Flags"), records: list("Records"), defences: list("Defences"),
            roles: (n["Roles"]?.array ?? []).map { Role(kind: str($0, "Kind"), fine: str($0, "Fine")) },
            acts: (n["Acts"]?.array ?? []).map {
                Act(relation: str($0, "Relation"), subject: Int($0["Subject"]?.int ?? 0), object: Int($0["Object"]?.int ?? 0), date: str($0, "Date"))
            },
            order: list("Order"), key: str(n, "Key"))
    }

    static func slug(_ name: String) -> String {
        // [^a-z0-9]+ → "-", then "-" trimmed from both ends; at most 60, trimmed again.
        var units: [UInt16] = []
        var inRun = false
        for u in DotnetText.lowerInvariant(name).utf16 {
            if (u >= 0x61 && u <= 0x7A) || (u >= 0x30 && u <= 0x39) {
                units.append(u)
                inRun = false
            } else if !inRun {
                units.append(0x2D)
                inRun = true
            }
        }
        var s = DotnetText.trim(DotnetText.string(units), "-")
        if DotnetText.length(s) > 60 { s = DotnetText.trim(DotnetText.prefix(s, 60), "-") }
        return s.isEmpty ? "scheme" : s
    }

    static func union(_ lists: [[String]], _ most: Int) -> [String] {
        var all: [String] = []
        for s in lists.joined() where !all.contains(where: { sameIgnoringCase($0, s) }) && all.count < most { all.append(s) }
        return all
    }

    /// Merges templates of the same shape (harvest.md 4). `harvests` are the cases' templates by
    /// source; schemes come in the order their first source does.
    public static func library(_ harvests: [(source: Int64, template: Template)]) -> [Scheme] {
        var groups: [[(source: Int64, template: Template)]] = []
        var byKey: [Units: Int] = [:]
        // A stable sort by source, as OrderBy.
        let sorted = harvests.enumerated().sorted { a, b in
            a.element.source != b.element.source ? a.element.source < b.element.source : a.offset < b.offset
        }.map(\.element)
        for h in sorted {
            let k = Units(h.template.key)
            if let g = byKey[k] {
                groups[g].append(h)
            } else {
                byKey[k] = groups.count
                groups.append([h])
            }
        }
        var ids = Set<Units>()
        var schemes: [Scheme] = []
        for g in groups {
            let s = slug(g[0].template.name)
            var id = "harvest." + s
            var n = 2
            while !ids.insert(Units(id)).inserted {
                id = "harvest.\(s)-\(n)"
                n += 1
            }
            var counts: [String: Int] = [:]
            for h in g { counts[h.template.outcome, default: 0] += 1 }
            let outcomes = counts.keys.sorted(by: DotnetText.ordinalLess).map { (key: $0, value: counts[$0]!) }
            var sources: [Int64] = []
            for h in g where !sources.contains(h.source) { sources.append(h.source) }
            schemes.append(Scheme(
                id: id, first: g[0].template, sources: sources,
                flags: union(g.map(\.template.flags), 12), records: union(g.map(\.template.records), 12),
                defences: union(g.map(\.template.defences), 12),
                caught: union(g.map { $0.template.caught.isEmpty ? [] : [$0.template.caught] }, 6),
                outcomes: outcomes))
        }
        return schemes
    }

    /// A scheme as a pattern (harvest.md 6).
    public static func pattern(_ s: Scheme) -> JSONValue {
        let t = s.first
        var match: [JSONValue] = []
        for (i, a) in t.acts.enumerated() {
            let family = Ontology.get(a.relation).map { $0.parent.isEmpty } ?? false
            var slot: [JSONMember] = [
                JSONMember("as", .string("a\(i + 1)")),
                JSONMember("relation", JSONValue.strings([family ? "under:" + a.relation : a.relation])),
                JSONMember("subject", .string("p\(a.subject)")),
            ]
            if a.object > 0 { slot.append(JSONMember("object", .string("p\(a.object)"))) }
            match.append(.object(slot))
        }
        var `where`: [String] = []
        for (i, r) in t.roles.enumerated() where Patterns.wordOnly.isMatch(r.kind) { `where`.append("kind(p\(i + 1)) is \(r.kind)") }
        `where` += t.order
        let cases = s.count == 1 ? "1 case" : "\(s.count) cases"
        let title = "\(t.name) (\(cases) on the record): "
            + t.acts.indices.map { "{a\($0 + 1).subject} {a\($0 + 1).phrase} {a\($0 + 1).target}" }.joined(separator: "; ")
        let why = (t.summary.isEmpty ? "" : t.summary + " ")
            + "A scheme seen in \(cases) on the public record. Like every lead, it is a reason to look, not a finding."
        return JSONValue.obj(
            ("id", .string(s.id)), ("name", .string(s.id)), ("title", .string(title)), ("why", .string(why)),
            ("strength", .double(1.0 + 0.1 * Double(min(s.count - 1, 5)))),
            ("dated", .bool(t.acts.allSatisfy { DotnetText.length($0.date) >= 4 })),
            ("match", .array(match)), ("where", JSONValue.strings(`where`))
        )
    }

    /// The harvested schemes as one set, run after the packs and before the library (harvest.md 6).
    public static func set(_ schemes: [Scheme]) throws -> Patterns.PatternSet {
        try Patterns.named(schemes.map(pattern))
    }

    /// The wire's records of enforcement not read yet (harvest.md 7.2): newest first, as the wire
    /// lists them, at most `most`.
    public static func waiting(_ desk: Desk, _ most: Int = eachRefresh) throws -> [Article] {
        var found: [Article] = []
        for a in try desk.articles() where isRecord(a.url) {
            if found.count >= most { break }
            if try !desk.harvested(a.id) { found.append(a) }
        }
        return found
    }

    /// After a refresh: reads the records waiting on the wire, the model made ready first. A wire
    /// item often holds only a summary, so a body under 1500 characters is replaced by the page's
    /// own text when the page opens and says more. Returns how many templates were kept.
    public static func wire(_ desk: Desk, _ models: any ChatModel, log: @escaping @Sendable (String) -> Void) async throws -> Int {
        let records = try waiting(desk)
        if records.isEmpty { return 0 }
        try await models.ready(try desk.setting("model"), progress: log)
        var full: [Article] = []
        for a in records {
            var text = a.body
            if DotnetText.length(text) < 1500 {
                do {
                    let page = try await Research.open(a.url)
                    if DotnetText.length(page.body) > DotnetText.length(text) { text = page.body }
                } catch let e as NewsroomError where Harvest.unopened(e) && !Task.isCancelled {
                    // A page that does not open leaves the body as it is.
                }
            }
            full.append(Article(id: a.id, title: a.title, url: a.url, body: text, date: a.date, feed: a.feed, seen: a.seen, links: a.links))
        }
        return try await run(desk, models, full, log: log)
    }

    /// `HttpRequestException or InvalidDataException or IOException or ArgumentException`, and a
    /// request that timed out: the page did not open.
    static func unopened(_ e: NewsroomError) -> Bool {
        switch e {
        case .http, .invalidData, .io, .argument, .timeout: return true
        default: return false
        }
    }

    /// Reads the sources of the public record not read before (harvest.md 7), and keeps each one's
    /// template, or that it has none. Returns how many templates were kept.
    public static func run(_ desk: Desk, _ models: any ChatModel, _ sources: [Article], log: (String) -> Void) async throws -> Int {
        var kept = 0
        var todo: [Article] = []
        for a in sources where isRecord(a.url) {
            if try !desk.harvested(a.id) { todo.append(a) }
        }
        for a in todo {
            log("Reading the scheme in: " + a.title)
            let window = min(max((models.context - 2400) * 3, 3000), 24000)
            let text = DotnetText.length(a.body) > window ? DotnetText.prefix(a.body, window) : a.body
            var prompt = try Prompts.text("harvest-extract.txt")
            prompt = DotnetText.replace(prompt, "{{title}}", a.title)
            prompt = DotnetText.replace(prompt, "{{date}}", a.date)
            prompt = DotnetText.replace(prompt, "{{text}}", text)
            let answer = try await models.chat(system: try Prompts.text("harvest-system.txt"), prompt: prompt,
                                               schema: try Prompts.text("harvest-schema.json"), maxTokens: 3000)
            let t = read(answer)
            try desk.addHarvest(a.id, t)
            if t != nil { kept += 1 }
        }
        return kept
    }
}

extension Desk {
    /// Keeps a source's template, or that it has none (harvest.md 5).
    public func addHarvest(_ source: Int64, _ template: Harvest.Template?) throws {
        try exec(
            "INSERT INTO harvests(source,template,key) VALUES($p0,$p1,$p2) ON CONFLICT(source) DO UPDATE SET template=excluded.template,key=excluded.key",
            source, template.map(Harvest.toJson) ?? "", template?.key ?? ""
        )
    }

    /// Whether every feed of enforcement news is on the wire (harvest.md 7.1).
    public func followsEnforcement() throws -> Bool {
        let have = Set(try feeds().map { Units($0.url) })
        for f in Harvest.feeds {
            if !have.contains(Units(try Desk.webUrl(f.url).absoluteUri)) { return false }
        }
        return true
    }

    /// Adds the feeds of enforcement news not on the wire yet, named; returns how many were added.
    @discardableResult
    public func followEnforcement() throws -> Int {
        let have = Set(try feeds().map { Units($0.url) })
        var added = 0
        for f in Harvest.feeds {
            let address = try Desk.webUrl(f.url).absoluteUri
            if have.contains(Units(address)) { continue }
            try addFeed(address)
            try exec("UPDATE feeds SET name=$p1 WHERE url=$p0 AND ifnull(name,'')=''", address, f.name)
            added += 1
        }
        return added
    }

    /// Whether a source was read by the harvester.
    public func harvested(_ source: Int64) throws -> Bool {
        !(try read("SELECT 1 FROM harvests WHERE source=$p0", source, map: { _ in 1 })).isEmpty
    }

    /// Every source's template, by source.
    public func harvests() throws -> [(source: Int64, template: Harvest.Template)] {
        try read("SELECT source,template FROM harvests WHERE template<>'' ORDER BY source", map: { r in
            (source: r.int64(0), template: try Harvest.fromJson(r.string(1)))
        })
    }

    /// The harvested schemes, merged by shape.
    public func harvestLibrary() throws -> [Harvest.Scheme] { Harvest.library(try harvests()) }

    /// Writes the harvested schemes as a pack (harvest.md 8), each traceable to its cases: the
    /// pack's sources are the titles and addresses of the cases behind them.
    @discardableResult
    public func exportHarvest(_ folder: String, _ id: String, _ name: String, _ author: String, _ about: String) throws -> Packs.Pack {
        let schemes = try harvestLibrary()
        var patterns: [JSONValue] = []
        for s in schemes {
            let full = id + "." + DotnetText.substring(s.id, from: DotnetText.length("harvest."))
            let p = Harvest.pattern(s).members ?? []
            patterns.append(.object(p.map { $0.key == "id" || $0.key == "name" ? JSONMember($0.key, .string(full)) : $0 }))
        }
        var sources: [String] = []
        for source in Set(schemes.flatMap(\.sources)).sorted() {
            if let a = try articleById(source) { sources.append("\(a.title) (\(a.url))") }
        }
        if sources.isEmpty { sources.append("Schemes harvested by " + author) }
        return try writePack(folder, id, name, author, about, sources, patterns, "chain")
    }
}
