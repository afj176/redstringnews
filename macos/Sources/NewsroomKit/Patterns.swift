// The pattern engine (shared/spec/patterns.md; windows/Newsroom/Patterns.cs): connections written
// as data in shared/patterns, matched exhaustively against sourced facts. Every platform runs the
// same patterns the same way.
import Foundation

public enum Patterns {
    public struct Slot: Sendable {
        public let name: String
        public let relation: [String]
        public let subject: String
        public let object: String
        public let party: Bool
    }

    /// One test of a pattern's `where`: an operation with its arguments, or a group.
    public struct Test: Sendable {
        public let op: String
        public let a: String
        public let b: String
        public let n: Double
        public let groups: [[Test]]
    }

    public struct Pattern: Sendable {
        public let id: String
        public let name: String
        public let title: String
        public let why: String
        public let strength: Double
        public let dated: Bool
        public let match: [Slot]
        public let `where`: [Test]
        public let `operator`: String
        /// The fields the language does not name: an operator's parameters.
        public let params: [JSONMember]
        public let fixture: String

        func param(_ key: String) -> JSONValue? { params.first { $0.key == key }?.value }
    }

    /// One pattern file: links of one kind, with a limit and an order.
    public struct PatternSet: Sendable {
        public let kind: String
        public let limit: Int
        public let order: String
        public let patterns: [Pattern]
    }

    /// What a case gives the engine: the facts, its parties, and how to describe sources.
    public final class Context {
        public let graph: Connections.Graph
        let actors: OrderedIds
        public let ends: [Int64]
        public let caseSources: Set<Int64>
        public let titles: [Int64: String]
        public let caseOf: [Int64: String]
        public let inCase: [Fact]
        public let desk: Desk?
        /// What breakers weigh links by; without it links are not judged (pattern fixtures).
        public var evidence: Breakers.Evidence?
        private var circles: [Int64: Set<Int64>] = [:]

        init(graph: Connections.Graph, actors: OrderedIds, ends: [Int64], caseSources: Set<Int64>, titles: [Int64: String],
             caseOf: [Int64: String], inCase: [Fact], desk: Desk?) {
            self.graph = graph
            self.actors = actors
            self.ends = ends
            self.caseSources = caseSources
            self.titles = titles
            self.caseOf = caseOf
            self.inCase = inCase
            self.desk = desk
        }

        func circle(_ actor: Int64) -> Set<Int64> {
            if let c = circles[actor] { return c }
            let c = Connections.circle(graph, actor)
            circles[actor] = c
            return c
        }
    }

    /// Every set of `shared/patterns/index.json`, in order. A file the engine cannot read is a
    /// broken app, as with the ontology.
    public static let sets: [PatternSet] = {
        do {
            return try load()
        } catch {
            fatalError("The pattern files cannot be read: \(error)")
        }
    }()

    static func load() throws -> [PatternSet] {
        try (Shared.json("patterns/index.json")["files"]?.array ?? []).map { f in
            try readSet(try Shared.json("patterns/" + f.text))
        }
    }

    /// One pattern file. Throws `invalidData` for a test, group or slot the engine cannot read.
    public static func readSet(_ file: JSONValue) throws -> PatternSet {
        guard let limit = file["limit"]?.int, let patterns = file["patterns"]?.array else {
            throw NewsroomError.invalidData("A pattern file needs a limit and patterns.")
        }
        return PatternSet(kind: file["kind"]?.text ?? "", limit: Int(limit), order: file["order"]?.text ?? "",
                          patterns: try patterns.map(readPattern))
    }

    static let known: Swift.Set<String> = ["id", "name", "title", "why", "strength", "dated", "match", "where", "operator", "fixture"]

    static func readPattern(_ p: JSONValue) throws -> Pattern {
        let match = try (p["match"]?.array ?? []).map { s -> Slot in
            guard let relation = s["relation"]?.array else { throw NewsroomError.invalidData("A slot needs a relation list.") }
            return Slot(name: s["as"]?.text ?? "", relation: relation.map(\.text), subject: s["subject"]?.text ?? "",
                        object: s["object"]?.text ?? "", party: s["party"]?.bool ?? false)
        }
        let tests = try (p["where"]?.array ?? []).map(readTest)
        // A test naming a slot the pattern does not have cannot be read either.
        let slotNames = Swift.Set(match.map(\.name))
        func slotsOk(_ t: Test) -> Bool {
            switch t.op {
            case "before", "within": return slotNames.contains(t.a) && slotNames.contains(t.b)
            case "relation", "party": return slotNames.contains(t.a)
            case "circle":
                guard let dot = t.b.firstIndex(of: ".") else { return true }
                return slotNames.contains(String(t.b[..<dot]))
            default: return t.groups.allSatisfy { $0.allSatisfy(slotsOk) }
            }
        }
        if let bad = tests.first(where: { !slotsOk($0) }) {
            throw NewsroomError.invalidData("A test names a slot the pattern does not have: \(bad.op) \(bad.a) \(bad.b)")
        }
        return Pattern(
            id: p["id"]?.text ?? "",
            name: p["name"]?.text ?? "",
            title: p["title"]?.text ?? "",
            why: p["why"]?.text ?? "",
            strength: p["strength"]?.double ?? 1,
            dated: p["dated"]?.bool ?? false,
            match: match,
            where: tests,
            operator: p["operator"]?.text ?? "",
            params: (p.members ?? []).filter { !known.contains($0.key) },
            fixture: p["fixture"]?.text ?? ""
        )
    }

    // Windows uses .NET `\w` (Unicode word characters); every test string in shared/patterns is
    // ASCII, so ASCII [A-Za-z0-9_] reads them the same way.
    static let word = "[A-Za-z0-9_]+"
    static let beforeRx = Rx("^(\(word)) before (\(word))$")
    static let withinRx = Rx("^within\\((\(word)), (\(word)), ([0-9]+(?:\\.[0-9]+)?)\\)$")
    static let circleRx = Rx("^circle\\((\(word))\\) has (\(word)(?:\\.(?:subject|object))?)$")
    static let relationRx = Rx("^(\(word))\\.relation is (\(word))$")
    static let partyRx = Rx("^(\(word)) has party$")

    /// One test string or group. Throws `invalidData` for one the engine cannot read.
    public static func readTest(_ node: JSONValue) throws -> Test {
        if node.members != nil {
            if let any = node["any"]?.array {
                let groups = try any.map { l -> [Test] in
                    guard let list = l.array else { throw NewsroomError.invalidData("An any group holds lists of tests.") }
                    return try list.map(readTest)
                }
                return Test(op: "any", a: "", b: "", n: 0, groups: groups)
            }
            if let not = node["not"]?.array {
                return Test(op: "not", a: "", b: "", n: 0, groups: [try not.map(readTest)])
            }
            throw NewsroomError.invalidData("Unknown test group " + DotnetJSON.encode(node))
        }
        let s = node.text
        if let m = beforeRx.firstMatch(s) { return Test(op: "before", a: m.group(1), b: m.group(2), n: 0, groups: []) }
        if let m = withinRx.firstMatch(s), let n = Double(m.group(3)) { return Test(op: "within", a: m.group(1), b: m.group(2), n: n, groups: []) }
        if let m = circleRx.firstMatch(s) { return Test(op: "circle", a: m.group(1), b: m.group(2), n: 0, groups: []) }
        if let m = relationRx.firstMatch(s) { return Test(op: "relation", a: m.group(1), b: m.group(2), n: 0, groups: []) }
        if let m = partyRx.firstMatch(s) { return Test(op: "party", a: m.group(1), b: "", n: 0, groups: []) }
        throw NewsroomError.invalidData("Unknown test " + s)
    }

    /// Every link a set makes for the context: in pattern order, each signature once, weighed by
    /// the breakers when there is evidence, then ordered and limited.
    public static func run(_ set: PatternSet, _ c: Context) throws -> [Link] {
        var seen = Swift.Set<Units>()
        var links: [Link] = []
        for p in set.patterns {
            for l in try run(set, p, c) where seen.insert(Units(l.signature)).inserted {
                var marked = l
                marked.pattern = p.id
                links.append(marked)
            }
        }
        if let e = c.evidence { links = Breakers.judge(links, c, e) }
        if set.order == "score" {
            // OrderByDescending(score).ThenBy(signature, ordinal): stable.
            links = links.enumerated().sorted { x, y in
                if x.element.score != y.element.score { return x.element.score > y.element.score }
                if !DotnetText.ordinalEquals(x.element.signature, y.element.signature) {
                    return DotnetText.ordinalLess(x.element.signature, y.element.signature)
                }
                return x.offset < y.offset
            }.map(\.element)
        }
        return Array(links.prefix(set.limit))
    }

    /// Every link one pattern makes for the context, in the order it finds them.
    public static func run(_ set: PatternSet, _ p: Pattern, _ c: Context) throws -> [Link] {
        switch p.operator {
        case "chain":
            return Connections.chains(c.graph, c.ends, c.caseSources, c.titles,
                                      depth: Int(p.param("depth")?.int ?? 4), hub: Int(p.param("hub")?.int ?? 60))
        case "elsewhere":
            return Connections.elsewhere(c.graph, c.actors, c.caseSources, c.titles, c.caseOf)
        case "similar":
            guard let desk = c.desk else { return [] }
            return try Connections.similar(desk, c.inCase, c.caseSources, c.titles, c.caseOf, distance: p.param("distance")?.double ?? 0.2)
        case "":
            return matches(set, p, c)
        default:
            throw NewsroomError.invalidData("Unknown operator " + p.operator)
        }
    }

    static func fits(_ relation: String, _ entries: [String]) -> Bool {
        for e in entries {
            if e == "any" || e == relation { return true }
            if e.hasPrefix("family:") && Facts.family(relation) == String(e.dropFirst(7)) { return true }
            if e.hasPrefix("under:") && Ontology.under(relation, String(e.dropFirst(6))) { return true }
        }
        return false
    }

    static func matches(_ set: PatternSet, _ p: Pattern, _ c: Context) -> [Link] {
        let candidates: [[Fact]] = p.match.enumerated().map { (i, s) in
            c.graph.facts.filter { f in
                fits(f.relation, s.relation)
                    && ((!s.party && s.object.isEmpty) || f.object > 0)
                    && (!p.dated || DotnetText.length(f.date) >= 4)
                    // Slot 1 is anchored to the case's parties.
                    && (i > 0 || c.actors.contains(f.subject) || c.actors.contains(f.object))
            }
        }
        var names: [String: Int] = [:]
        for (i, s) in p.match.enumerated() { names[s.name] = i }
        var slots: [Fact] = []
        var roles: [String: Int64] = [:]
        var links: [Link] = []

        func bind(_ i: Int) {
            if i == p.match.count {
                if p.where.allSatisfy({ passes($0, slots, names, roles, c) }) {
                    links.append(make(set, p, slots, names, roles, c))
                }
                return
            }
            let slot = p.match[i]
            for f in candidates[i] {
                if slots.contains(where: { $0.id == f.id }) { continue }
                var bound: [String] = []
                func role(_ name: String, _ party: Int64) -> Bool {
                    if name.isEmpty { return true }
                    if let had = roles[name] { return had == party }
                    roles[name] = party
                    bound.append(name)
                    return true
                }
                if role(slot.subject, f.subject) && role(slot.object, f.object) {
                    slots.append(f)
                    bind(i + 1)
                    slots.removeLast()
                }
                for r in bound { roles[r] = nil }
            }
        }

        bind(0)
        return links
    }

    static func party(_ x: String, _ slots: [Fact], _ names: [String: Int], _ roles: [String: Int64]) -> Int64 {
        guard let dot = x.firstIndex(of: ".") else { return roles[x] ?? 0 }
        let f = slots[names[String(x[..<dot])]!]
        return x[x.index(after: dot)...] == "subject" ? f.subject : f.object
    }

    static func passes(_ t: Test, _ slots: [Fact], _ names: [String: Int], _ roles: [String: Int64], _ c: Context) -> Bool {
        switch t.op {
        case "before": return Connections.before(slots[names[t.a]!].date, slots[names[t.b]!].date)
        case "within": return Connections.years(slots[names[t.a]!].date, slots[names[t.b]!].date) <= t.n
        case "circle":
            guard let r = roles[t.a] else { return false }
            return c.circle(r).contains(party(t.b, slots, names, roles))
        case "relation": return slots[names[t.a]!].relation == t.b
        case "party": return slots[names[t.a]!].object > 0
        case "any": return t.groups.contains { g in g.allSatisfy { passes($0, slots, names, roles, c) } }
        case "not": return !t.groups[0].allSatisfy { passes($0, slots, names, roles, c) }
        default: return false
        }
    }

    // ASCII word characters, as above.
    static let placeholder = Rx("\\{([A-Za-z0-9_]+)(?:\\.([A-Za-z0-9_]+))?\\}")

    static func fill(_ template: String, _ slots: [Fact], _ names: [String: Int], _ roles: [String: Int64], _ c: Context) -> String {
        placeholder.replace(template) { m in
            let name = m.group(1)
            if !(m.matched.count > 2 && m.matched[2]) {
                guard let id = roles[name] else { return m.value }
                return c.graph.names[id] ?? ""
            }
            guard let i = names[name] else { return m.value }
            let f = slots[i]
            switch m.group(2) {
            case "subject": return f.subjectName
            case "object": return f.objectName
            case "target": return f.target
            case "phrase": return Facts.phrase(f.relation)
            case "date": return f.date
            default: return m.value
            }
        }
    }

    static func make(_ set: PatternSet, _ p: Pattern, _ slots: [Fact], _ names: [String: Int], _ roles: [String: Int64], _ c: Context) -> Link {
        let first = slots[0]
        let last = slots[slots.count - 1]
        let sources = Swift.Set(slots.map(\.source)).count
        // Left to right, as patterns.md 6 and Patterns.cs compute it.
        let score = 1 / (1 + Connections.years(first.date, last.date)) * (sources == slots.count && slots.count > 1 ? 1.3 : 1)
            * c.graph.rarity(first.subject) * p.strength
        let ids = slots.map(\.id).sorted()
        return Connections.make(
            set.kind,
            "\(set.kind):\(p.name):\(ids.map(String.init).joined(separator: "-"))",
            fill(p.title, slots, names, roles, c),
            fill(p.why, slots, names, roles, c) + "\n" + slots.map { Connections.line($0, c.titles) }.joined(separator: "\n"),
            slots.map(\.id),
            score
        )
    }
}
