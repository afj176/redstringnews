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
        public let absent: Bool
        public let either: Bool
    }

    /// One test of a pattern's `where`: an operation with its arguments, or a group.
    public struct Test: Sendable {
        /// The parts, held once and shared by every copy (tests are copied on every check).
        final class Parts: Sendable {
            let op: String
            let args: [String]
            let n: Double
            let groups: [[Test]]
            let code: Op
            let slotNames: [String]
            let refs: [Ref]
            let alts: [String]

            init(op: String, args: [String], n: Double, groups: [[Test]]) {
                self.op = op
                self.args = args
                self.n = n
                self.groups = groups
                code = Op(rawValue: op) ?? .unknown
                slotNames = Patterns.slotArgs(code, args)
                refs = args.map(Ref.init)
                alts = code == .relationIn || code == .source ? Patterns.alternatives(args[1]) : code == .has ? Patterns.alternatives(args[2]) : []
            }
        }

        let parts: Parts

        public var op: String { parts.op }
        public var args: [String] { parts.args }
        public var n: Double { parts.n }
        public var groups: [[Test]] { parts.groups }
        /// What the search reads from the text, worked out once: the operation, the slots the
        /// test names, each argument as a party, and the " or " alternatives of `relation-in`/`has`.
        var code: Op { parts.code }
        var slotNames: [String] { parts.slotNames }
        var refs: [Ref] { parts.refs }
        var alts: [String] { parts.alts }

        init(op: String, args: [String], n: Double, groups: [[Test]]) {
            parts = Parts(op: op, args: args, n: n, groups: groups)
        }
    }

    enum Op: String, Sendable {
        case before, after, within, withinDays = "within-days", sameDay = "same-day", during, endedBefore = "ended-before"
        case weekend, friday, relation, sameRelation = "same-relation", relationIn = "relation-in", sinceEnd = "since-end"
        case currencyDiffers = "currency-differs", sameKind = "same-kind", modality, has, samePlace = "same-place", party, round
        case amountAtLeast = "amount>=", amountAtMost = "amount<=", under, near, times, status, circle, circleAt = "circle-at"
        case isNot = "is-not", `is`, kind, fine, inCase = "in-case", onBoard = "on-board", degreeAtLeast = "degree>=", degreeAtMost = "degree<="
        case nameFits = "name-fits", source, unnamed, roleFits = "role-fits", sameSource = "same-source"
        case count, any, not, unknown = "\u{0}"
    }

    /// An argument naming a party: a role (`name`), or a slot's subject or object (`name.subject`).
    struct Ref: Sendable {
        let name: String
        /// 0 for a role, 1 for the slot's subject, 2 for its object.
        let end: Int8

        init(_ x: String) {
            let u = Array(x.utf16)
            if let dot = u.firstIndex(of: 0x2E) {
                name = DotnetText.string(u[..<dot])
                end = DotnetText.string(u[(dot + 1)...]) == "subject" ? 1 : 2
            } else {
                name = x
                end = 0
            }
        }
    }

    public struct Pattern: Sendable {
        public let id: String
        public let name: String
        public let title: String
        public let why: String
        public let strength: Double
        public let dated: Bool
        public var match: [Slot]
        public let `where`: [Test]
        public let `operator`: String
        /// The fields the language does not name: an operator's parameters.
        public let params: [JSONMember]
        public let fixture: String
        /// The roles whose parties make a link's signature (patterns.md 2); empty for its facts.
        public let key: [String]
        /// Each search plan made for this pattern, by the roles it is given.
        var plans = Memo<Plan>()

        func param(_ key: String) -> JSONValue? { params.first { $0.key == key }?.value }
    }

    /// One pattern file: links of one kind, with a limit and an order.
    public struct PatternSet: Sendable {
        public let kind: String
        public let limit: Int
        public let order: String
        public let patterns: [Pattern]
    }

    /// A breaker written as data (breakers.md 6): a search run for each link, fact, pair or party.
    public struct Rule: Sendable {
        public let pattern: Pattern
        public let each: String
        public let kinds: [String]
        public let prefixes: [String]
        public let none: Bool
        /// Pattern id prefixes the rule never runs on.
        public let except: [String]
        /// The rule's pattern with the slots it is given, by how many link facts and which given slots.
        var layouts = Memo<Pattern>()
    }

    /// A cache shared by copies of the value that holds it (`ConditionalWeakTable` in the C#).
    final class Memo<V>: @unchecked Sendable {
        private var items: [String: V] = [:]
        private let lock = NSLock()

        func get(_ key: String, _ make: () -> V) -> V {
            lock.lock()
            defer { lock.unlock() }
            if let v = items[key] { return v }
            let v = make()
            items[key] = v
            return v
        }
    }

    static let linkSlots = ["l1", "l2", "l3", "l4", "l5", "l6", "l7", "l8", "l9"]

    /// Reads a breaker rule (an object with `each`). Throws `invalidData` for one the engine cannot read.
    public static func readRule(_ o: JSONValue) throws -> Rule {
        let id = o["id"]?.text ?? ""
        let each = o["each"]?.text ?? ""
        if !["link", "fact", "pair", "party"].contains(each) {
            throw NewsroomError.invalidData("Unknown each \(each) in \(id)")
        }
        var preset = Set(linkSlots)
        if each == "fact" || each == "pair" { preset.insert("f") }
        if each == "pair" { preset.insert("f2") }
        let pattern = try readPattern(.object([
            JSONMember("id", .string(id)),
            JSONMember("match", o["match"] ?? .array([])),
            JSONMember("where", o["where"] ?? .array([])),
        ]), preset)
        if pattern.match.contains(where: { preset.contains($0.name) }) {
            throw NewsroomError.invalidData("A rule slot takes a given name in " + id)
        }
        func list(_ key: String) -> [String] { o[key]?.array?.map(\.text) ?? [] }
        return Rule(pattern: pattern, each: each, kinds: list("kinds"), prefixes: list("patterns"), none: o["none"]?.bool ?? false, except: list("except"))
    }

    /// The lines a rule writes for a link, in order: one per item it fires on.
    public static func ruleLines(_ r: Rule, _ text: String, _ link: Link, _ facts: [Fact], _ parties: [Int64], _ c: Context) -> [String] {
        var lines: [String] = []
        if (!r.kinds.isEmpty && !r.kinds.contains(link.kind))
            || (!r.prefixes.isEmpty && !r.prefixes.contains(where: { DotnetText.startsWithOrdinal(link.pattern, $0) }))
            || r.except.contains(where: { DotnetText.startsWithOrdinal(link.pattern, $0) }) {
            return lines
        }
        let head = facts.prefix(linkSlots.count).enumerated().map { (i, _) in
            Slot(name: linkSlots[i], relation: ["any"], subject: "", object: "", party: false, absent: false, either: false)
        }

        // Every attempt of one call gives the same slots, so they share one layout.
        var shared: Pattern?
        func attempt(_ given: [(name: String, fact: Fact)], _ roles: [String: Int64]) {
            if shared == nil {
                shared = r.layouts.get("\(head.count):" + given.map(\.name).joined(separator: ",")) {
                    var p = r.pattern
                    p.match = head + given.map { Slot(name: $0.name, relation: ["any"], subject: "", object: "", party: false, absent: false, either: false) }
                        + r.pattern.match
                    p.plans = Memo()
                    return p
                }
            }
            let layout = shared!
            let match = layout.match
            var pinned = [Fact?](repeating: nil, count: match.count)
            for i in 0..<head.count { pinned[i] = facts[i] }
            for i in 0..<given.count { pinned[head.count + i] = given[i].fact }
            let found = search(layout, c, pinned, roles, false, 1)
            if !found.isEmpty == r.none { return }
            var names: [String: Int] = [:]
            for (i, s) in match.enumerated() { names[s.name] = i }
            if let first = found.first {
                lines.append(fill(text, first.slots.map { Optional($0) }, names, first.roles, c))
            } else {
                lines.append(fill(text, pinned, names, roles, c))
            }
        }

        func ends(_ f: Fact, _ s: String, _ o: String) -> [String: Int64] {
            var roles = [s: f.subject]
            if f.object > 0 { roles[o] = f.object }
            return roles
        }

        switch r.each {
        case "link":
            attempt([], [:])
        case "fact":
            for f in facts { attempt([("f", f)], ends(f, "s", "o")) }
        case "pair":
            for i in 0..<facts.count {
                for j in (i + 1)..<max(i + 1, facts.count) {
                    attempt([("f", facts[i]), ("f2", facts[j])], ends(facts[i], "s", "o").merging(ends(facts[j], "s2", "o2")) { a, _ in a })
                }
            }
        case "party":
            for party in parties { attempt([], ["p": party]) }
        default:
            break
        }
        return lines
    }

    struct KindRelation: Hashable {
        let kind: String
        let relation: String
    }

    /// What a `count` test's number depends on.
    struct CountKey: Hashable {
        let s: Int64?
        let o: Int64?
        let either: Bool
        let relation: String
        let measure: String
    }

    struct WideKey: Hashable {
        let actor: Int64
        let date: Units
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
        /// The parties on the case's board.
        public let board: Set<Int64>
        /// What breakers weigh links by; without it links are not judged (pattern fixtures).
        public var evidence: Breakers.Evidence?
        /// A party's finer kind (`actors.fine`); "" when unknown.
        public var fine: (Int64) -> String = { _ in "" }
        /// Sources a fixture names (patterns.md 8); on a desk, sources are read from it.
        public var sources: [Int64: Article] = [:]
        private var sourceKinds: [Int64: String] = [:]

        /// A source's kind (`SourceKinds.of`); a source not known is read with an empty URL and date.
        func sourceKind(_ id: Int64) -> String {
            if let k = sourceKinds[id] { return k }
            let article = sources[id] ?? ((try? desk?.articleById(id)) ?? nil) ?? Article(id: id, title: "", url: "", body: "", date: "")
            let k = SourceKinds.of(article)
            sourceKinds[id] = k
            return k
        }
        /// A source as a fixture names it or the desk keeps it; nil when neither knows it.
        func articleOf(_ id: Int64) -> Article? { sources[id] ?? ((try? desk?.articleById(id)) ?? nil) }

        /// The pictures pinned to parties (patterns.md 7.2): a fixture's `pictures`, else the desk's board pictures.
        public var portraits: [Traces.Portrait] {
            get {
                if let p = portraitsHeld { return p }
                let p = (try? desk?.portraits()) ?? []
                portraitsHeld = p
                return p
            }
            set { portraitsHeld = newValue }
        }
        private var portraitsHeld: [Traces.Portrait]?

        /// For each source, the known misspellings it contains (patterns.md 7.2): read from a fixture's sources, else kept by the desk.
        var misspelt: [Int64: [String]] {
            if let m = misspeltHeld { return m }
            var m: [Int64: [String]] = [:]
            if let desk {
                m = (try? desk.misspelt()) ?? [:]
            } else {
                for s in sources.values { m[s.id] = Ontology.misspelt(s.title + "\n" + s.body) }
            }
            misspeltHeld = m
            return m
        }
        private var misspeltHeld: [Int64: [String]]?

        /// The breakers links are weighed by: the library's, then the domain packs' (packs.md 4).
        public var breakerSet: [Breakers.Breaker] = Breakers.all
        private var circles: [Int64: Set<Int64>] = [:]
        private var wide: [WideKey: Set<Int64>] = [:]
        private var kinds: [Int64: String]?
        private var touchingMap: [Int64: [Fact]]?
        private var touchingAt: [Int64: [Int]]?
        private var byRelation: [(relation: String, at: [Int])]?
        private var relationAt: [[String]: [Int]] = [:]
        private var actorFacts: [Fact]?
        private var subjectCounts: [String: Int]?
        private var counts: [CountKey: Int] = [:]
        /// What measures keep for the rest of the search (the case network, its groups).
        public var cache: [String: Any] = [:]
        /// The fact ids of every link earlier sets made: shapes inside one of them are not shown again.
        public var taken: [Set<Int64>] = []

        init(graph: Connections.Graph, actors: OrderedIds, ends: [Int64], caseSources: Set<Int64>, titles: [Int64: String],
             caseOf: [Int64: String], inCase: [Fact], desk: Desk?, board: Set<Int64>) {
            self.graph = graph
            self.actors = actors
            self.ends = ends
            self.caseSources = caseSources
            self.titles = titles
            self.caseOf = caseOf
            self.inCase = inCase
            self.desk = desk
            self.board = board
        }

        func circle(_ actor: Int64) -> Set<Int64> {
            if let c = circles[actor] { return c }
            let c = Connections.circle(graph, actor)
            circles[actor] = c
            return c
        }

        /// The time-aware circle of patterns.md 4.2, at a date.
        func circle(_ actor: Int64, _ date: String) -> Set<Int64> {
            let key = WideKey(actor: actor, date: Units(date))
            if let c = wide[key] { return c }
            let c = Connections.wideCircle(graph, actor, date)
            wide[key] = c
            return c
        }

        /// A party's kind, from the first usable fact that names it.
        func kind(_ party: Int64) -> String {
            if kinds == nil {
                var k: [Int64: String] = [:]
                for f in graph.facts {
                    if k[f.subject] == nil { k[f.subject] = f.subjectKind }
                    if f.object > 0 && k[f.object] == nil { k[f.object] = f.objectKind }
                }
                kinds = k
            }
            return kinds![party] ?? ""
        }

        /// Usable facts naming the party as subject or object, in fact order.
        func touching(_ party: Int64) -> [Fact] {
            if touchingMap == nil {
                var t: [Int64: [Fact]] = [:]
                var at: [Int64: [Int]] = [:]
                for (i, f) in graph.facts.enumerated() {
                    t[f.subject, default: []].append(f)
                    at[f.subject, default: []].append(i)
                    if f.object > 0 && f.object != f.subject {
                        t[f.object, default: []].append(f)
                        at[f.object, default: []].append(i)
                    }
                }
                touchingMap = t
                touchingAt = at
            }
            return touchingMap![party] ?? []
        }

        /// Usable facts naming any of the case's parties, each once, in fact order.
        func touchingActors() -> [Fact] {
            if let known = actorFacts { return known }
            let found = touching(Set(actors.items))
            actorFacts = found
            return found
        }

        /// Usable facts naming any of the parties, each once, in fact order.
        func touching(_ parties: Set<Int64>) -> [Fact] {
            if parties.count == 1 { return touching(parties.first!) }
            if touchingAt == nil { _ = touching(0) }
            var at: [Int] = []
            for p in parties { if let l = touchingAt![p] { at.append(contentsOf: l) } }
            at.sort()
            var out: [Fact] = []
            out.reserveCapacity(at.count)
            var last = -1
            for i in at where i != last {
                out.append(graph.facts[i])
                last = i
            }
            return out
        }

        /// The positions of the usable facts whose relation fits one of the entries, in fact order;
        /// nil for every fact (`any`).
        func withRelation(_ entries: [String]) -> [Int]? {
            if entries.contains("any") { return nil }
            if let known = relationAt[entries] { return known }
            if byRelation == nil {
                var index: [String: Int] = [:]
                var list: [(relation: String, at: [Int])] = []
                for (i, f) in graph.facts.enumerated() {
                    if let k = index[f.relation] {
                        list[k].at.append(i)
                    } else {
                        index[f.relation] = list.count
                        list.append((f.relation, [i]))
                    }
                }
                byRelation = list
            }
            var at: [Int] = []
            for r in byRelation! where fits(r.relation, entries) { at.append(contentsOf: r.at) }
            at.sort()
            relationAt[entries] = at
            return at
        }

        func counted(_ key: CountKey) -> Int? { counts[key] }
        func count(_ key: CountKey, _ n: Int) { counts[key] = n }

        /// How many distinct parties are the subject of a usable fact with this subject kind and,
        /// unless `relation` is "", this relation.
        public func subjects(_ kind: String, _ relation: String) -> Int {
            if subjectCounts == nil {
                // Grouped by kind and relation first; the texts are joined once per pair.
                var pairs: [KindRelation: Set<Int64>] = [:]
                for f in graph.facts {
                    pairs[KindRelation(kind: f.subjectKind, relation: f.relation), default: []].insert(f.subject)
                }
                var sets: [String: Set<Int64>] = [:]
                for (k, subjects) in pairs {
                    sets[k.kind + "\u{1}", default: []].formUnion(subjects)
                    sets[k.kind + "\u{1}" + k.relation, default: []].formUnion(subjects)
                }
                subjectCounts = sets.mapValues(\.count)
            }
            return subjectCounts![kind + "\u{1}" + relation] ?? 0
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
                          patterns: try patterns.map { try readPattern($0, []) })
    }

    static let known: Set<String> = ["id", "name", "title", "why", "strength", "dated", "match", "where", "operator", "fixture", "key"]

    /// The newsroom's own patterns (generate.md 3): a set run before the library.
    public static func named(_ patterns: [JSONValue]) throws -> PatternSet {
        PatternSet(kind: "chain", limit: 10, order: "score", patterns: try patterns.map { try readPattern($0, []) })
    }

    static let wordOnly = Rx("^" + w + "+$")

    /// A link's facts as a pattern an editor names (generate.md 3): one slot per fact in order with
    /// its relation, parties as roles in order of first appearance with their kinds, and every
    /// order between two facts that is certain. Nil when the name has no letters or digits.
    public static func generalise(_ name: String, _ facts: [Fact]) -> JSONValue? {
        let clean = DotnetText.trim(DotnetText.replace(DotnetText.replace(name, "{", ""), "}", ""))
        // [^a-z0-9]+ → "-", then "-" trimmed from both ends.
        var slugUnits: [UInt16] = []
        var inRun = false
        for u in DotnetText.lowerInvariant(clean).utf16 {
            if (u >= 0x61 && u <= 0x7A) || (u >= 0x30 && u <= 0x39) {
                slugUnits.append(u)
                inRun = false
            } else if !inRun {
                slugUnits.append(0x2D)
                inRun = true
            }
        }
        let slug = DotnetText.trim(DotnetText.string(slugUnits), "-")
        if slug.isEmpty || facts.isEmpty { return nil }
        var roles: [(id: Int64, kind: String)] = []
        func role(_ id: Int64, _ kind: String) -> String {
            var i = roles.firstIndex { $0.id == id } ?? -1
            if i < 0 {
                roles.append((id, kind))
                i = roles.count - 1
            }
            return "p\(i + 1)"
        }
        var match: [JSONValue] = []
        for (i, f) in facts.enumerated() {
            var slot = [JSONMember("as", .string("a\(i + 1)")), JSONMember("relation", .array([.string(f.relation)])),
                        JSONMember("subject", .string(role(f.subject, f.subjectKind)))]
            if f.object > 0 { slot.append(JSONMember("object", .string(role(f.object, f.objectKind)))) }
            match.append(.object(slot))
        }
        var tests: [JSONValue] = []
        for (i, r) in roles.enumerated() where wordOnly.isMatch(r.kind) {
            tests.append(.string("kind(p\(i + 1)) is \(r.kind)"))
        }
        for i in 0..<facts.count {
            for j in (i + 1)..<max(i + 1, facts.count) {
                if Connections.before(facts[i].date, facts[j].date) {
                    tests.append(.string("a\(i + 1) before a\(j + 1)"))
                } else if Connections.before(facts[j].date, facts[i].date) {
                    tests.append(.string("a\(j + 1) before a\(i + 1)"))
                }
            }
        }
        let title = clean + ": " + facts.indices.map { "{a\($0 + 1).subject} {a\($0 + 1).phrase} {a\($0 + 1).target}" }.joined(separator: "; ")
        return .object([
            JSONMember("id", .string("named." + slug)),
            JSONMember("name", .string("named." + slug)),
            JSONMember("title", .string(title)),
            JSONMember("why", .string("A shape an editor named “\(clean)”. Like every lead, it is a reason to look, not a finding.")),
            JSONMember("strength", .double(1.0)),
            JSONMember("dated", .bool(facts.allSatisfy { DotnetText.length($0.date) >= 4 })),
            JSONMember("match", .array(match)),
            JSONMember("where", .array(tests)),
        ])
    }

    /// Reads a pattern; `preset` names slots a breaker rule is given (breakers.md 6).
    static func readPattern(_ p: JSONValue, _ preset: Set<String>) throws -> Pattern {
        let id = p["id"]?.text ?? ""
        let match = try (p["match"]?.array ?? []).map { s -> Slot in
            guard let relation = s["relation"]?.array else { throw NewsroomError.invalidData("A slot needs a relation list.") }
            return Slot(name: s["as"]?.text ?? "", relation: relation.map(\.text), subject: s["subject"]?.text ?? "",
                        object: s["object"]?.text ?? "", party: s["party"]?.bool ?? false,
                        absent: s["absent"]?.bool ?? false, either: s["either"]?.bool ?? false)
        }
        let tests = try (p["where"]?.array ?? []).map(readTest)
        let slotNames = Set(match.map(\.name)).union(preset)
        let absent = Set(match.filter(\.absent).map(\.name))
        let afterFirstAbsent = match.drop { !$0.absent }
        if afterFirstAbsent.contains(where: { !$0.absent }) || (!match.isEmpty && match[0].absent && preset.isEmpty) {
            throw NewsroomError.invalidData("Absent slots come last, after at least one other, in \(id)")
        }
        func knownSlots(_ t: Test) throws {
            for g in t.groups { for x in g { try knownSlots(x) } }
            let named = slotsOf(t)
            for x in slotArgs(t) where !slotNames.contains(x) {
                throw NewsroomError.invalidData("Test names no slot of \(id): \(x)")
            }
            if named.filter({ absent.contains($0) }).count > 1 {
                throw NewsroomError.invalidData("A test names two absent slots in \(id)")
            }
        }
        for t in tests { try knownSlots(t) }
        let name = p["name"]?.text ?? ""
        return Pattern(
            id: id,
            name: name.isEmpty ? id : name,
            title: p["title"]?.text ?? "",
            why: p["why"]?.text ?? "",
            strength: p["strength"]?.double ?? 1,
            dated: p["dated"]?.bool ?? false,
            match: match,
            where: tests,
            operator: p["operator"]?.text ?? "",
            params: (p.members ?? []).filter { !known.contains($0.key) },
            fixture: p["fixture"]?.text ?? "",
            key: p["key"]?.array?.map(\.text) ?? []
        )
    }

    // .NET `\w` is [\p{L}\p{Mn}\p{Nd}\p{Pc}]; written out so ICU reads the same characters.
    static let w = "[\\p{L}\\p{Mn}\\p{Nd}\\p{Pc}]"
    static let wc = "\\p{L}\\p{Mn}\\p{Nd}\\p{Pc}"
    static let x = "(\(w)+(?:\\.(?:subject|object))?)"
    static let num = "([0-9]+(?:\\.[0-9]+)?)"

    /// Test forms: a pattern, the operation it reads as, which groups are arguments, and which is the number.
    static let forms: [(form: Rx, op: String, args: [Int], number: Int)] = [
        (Rx("^(\(w)+) before (\(w)+)$"), "before", [1, 2], 0),
        (Rx("^(\(w)+) after (\(w)+)$"), "after", [1, 2], 0),
        (Rx("^within\\((\(w)+), (\(w)+), " + num + "\\)$"), "within", [1, 2], 3),
        (Rx("^within-days\\((\(w)+), (\(w)+), " + num + "\\)$"), "within-days", [1, 2], 3),
        (Rx("^(\(w)+) same-day (\(w)+)$"), "same-day", [1, 2], 0),
        (Rx("^(\(w)+) during (\(w)+)$"), "during", [1, 2], 0),
        (Rx("^(\(w)+) ended-before (\(w)+)$"), "ended-before", [1, 2], 0),
        (Rx("^weekend\\((\(w)+)\\)$"), "weekend", [1], 0),
        (Rx("^friday\\((\(w)+)\\)$"), "friday", [1], 0),
        (Rx("^(\(w)+)\\.relation is (\(w)+)$"), "relation", [1, 2], 0),
        (Rx("^(\(w)+)\\.relation is (\(w)+)\\.relation$"), "same-relation", [1, 2], 0),
        (Rx("^(\(w)+)\\.relation in ([\(wc):]+(?: or [\(wc):]+)*)$"), "relation-in", [1, 2], 0),
        (Rx("^since-end\\((\(w)+), (\(w)+)\\) (>=|<=) " + num + "$"), "since-end", [1, 2, 3], 4),
        (Rx("^currency\\((\(w)+)\\) is not currency\\((\(w)+)\\)$"), "currency-differs", [1, 2], 0),
        (Rx("^kind\\(" + x + "\\) is kind\\(" + x + "\\)$"), "same-kind", [1, 2], 0),
        (Rx("^(\(w)+)\\.modality is (\(w)+)$"), "modality", [1, 2], 0),
        (Rx("^(\(w)+)\\.(role|phrase|quote|value|place|amount) has ([a-z0-9 '$.-]+(?: or [a-z0-9 '$.-]+)*)$"), "has", [1, 2, 3], 0),
        (Rx("^(\(w)+)\\.place is (\(w)+)\\.place$"), "same-place", [1, 2], 0),
        (Rx("^(\(w)+) has party$"), "party", [1], 0),
        (Rx("^amount\\((\(w)+)\\) round$"), "round", [1], 0),
        (Rx("^amount\\((\(w)+)\\) >= " + num + "$"), "amount>=", [1], 2),
        (Rx("^amount\\((\(w)+)\\) <= " + num + "$"), "amount<=", [1], 2),
        (Rx("^amount\\((\(w)+)\\) under " + num + "$"), "under", [1], 2),
        (Rx("^amount\\((\(w)+)\\) near amount\\((\(w)+)\\)$"), "near", [1, 2], 0),
        (Rx("^amount\\((\(w)+)\\) >= " + num + " x amount\\((\(w)+)\\)$"), "times", [1, 3], 2),
        (Rx("^(\(w)+)\\.status is (\(w)+)$"), "status", [1, 2], 0),
        (Rx("^circle\\((\(w)+)\\) has " + x + "$"), "circle", [1, 2], 0),
        (Rx("^circle\\((\(w)+) at (\(w)+)\\) has " + x + "$"), "circle-at", [1, 2, 3], 0),
        (Rx("^" + x + " is not " + x + "$"), "is-not", [1, 2], 0),
        (Rx("^" + x + " is " + x + "$"), "is", [1, 2], 0),
        (Rx("^kind\\(" + x + "\\) is (\(w)+)$"), "kind", [1, 2], 0),
        (Rx("^fine\\(" + x + "\\) is ([a-z /-]+)$"), "fine", [1, 2], 0),
        (Rx("^name\\(" + x + "\\) fits name\\(" + x + "\\)$"), "name-fits", [1, 2], 0),
        (Rx("^(\\w+)\\.source is ([a-z]+(?: or [a-z]+)*)$"), "source", [1, 2], 0),
        (Rx("^unnamed\\(" + x + "\\)$"), "unnamed", [1], 0),
        (Rx("^role\\((\(w)+)\\) fits role\\((\(w)+)\\)$"), "role-fits", [1, 2], 0),
        (Rx("^(\(w)+) same-source (\(w)+)$"), "same-source", [1, 2], 0),
        (Rx("^" + x + " in case$"), "in-case", [1], 0),
        (Rx("^" + x + " on board$"), "on-board", [1], 0),
        (Rx("^degree\\(" + x + "\\) >= " + num + "$"), "degree>=", [1], 2),
        (Rx("^degree\\(" + x + "\\) <= " + num + "$"), "degree<=", [1], 2),
        (Rx("^(count|either)\\(([\(wc):=]+), (any|\(w)+(?:\\.(?:subject|object))?), (any|\(w)+(?:\\.(?:subject|object))?), "
            + "(facts|dates|families|relations|subjects|objects|sources)\\) (>=|<=) " + num + "$"), "count", [1, 2, 3, 4, 5, 6], 7),
    ]

    /// One test string or group. Throws `invalidData` for one the engine cannot read.
    public static func readTest(_ node: JSONValue) throws -> Test {
        if node.members != nil {
            if let any = node["any"]?.array {
                let groups = try any.map { l -> [Test] in
                    guard let list = l.array else { throw NewsroomError.invalidData("An any group holds lists of tests.") }
                    return try list.map(readTest)
                }
                return Test(op: "any", args: [], n: 0, groups: groups)
            }
            if let not = node["not"]?.array {
                return Test(op: "not", args: [], n: 0, groups: [try not.map(readTest)])
            }
            throw NewsroomError.invalidData("Unknown test group " + DotnetJSON.encode(node))
        }
        let s = node.text
        for (form, op, args, number) in forms {
            if let m = form.firstMatch(s) {
                return Test(op: op, args: args.map { m.group($0) }, n: number > 0 ? Double(m.group(number)) ?? 0 : 0, groups: [])
            }
        }
        throw NewsroomError.invalidData("Unknown test " + s)
    }

    /// The slot named before a `.subject`/`.object`, or "" for a bare role.
    static func slotOf(_ x: String) -> String {
        let u = Array(x.utf16)
        guard let dot = u.firstIndex(of: 0x2E) else { return "" }
        return DotnetText.string(u[..<dot])
    }

    /// The arguments of a test that must name slots of the pattern.
    static func slotArgs(_ t: Test) -> [String] { t.slotNames }

    /// The arguments of a test that must name slots, from its parts (a test the engine makes for
    /// itself may have fewer arguments: those missing read as "").
    static func slotArgs(_ op: Op, _ args: [String]) -> [String] {
        func a(_ i: Int) -> String { i < args.count ? args[i] : "" }
        switch op {
        case .before, .after, .within, .withinDays, .sameDay, .during, .endedBefore, .samePlace, .near,
             .sameRelation, .sinceEnd, .currencyDiffers, .times, .roleFits, .sameSource:
            return [a(0), a(1)]
        case .weekend, .friday, .relation, .relationIn, .modality, .status, .has, .party, .round, .amountAtLeast, .amountAtMost, .under, .source:
            return [a(0)]
        case .circleAt:
            return [a(1), slotOf(a(2))].filter { !$0.isEmpty }
        case .circle, .is, .isNot, .sameKind, .nameFits, .kind, .fine, .unnamed, .inCase, .onBoard, .degreeAtLeast, .degreeAtMost:
            let take = op == .circle || op == .is || op == .isNot || op == .sameKind || op == .nameFits ? 2 : 1
            return args.prefix(take).map(slotOf).filter { !$0.isEmpty }
        case .count:
            return [slotOf(a(2)), slotOf(a(3)), a(1).hasPrefix("=") ? String(a(1).dropFirst()) : ""].filter { !$0.isEmpty }
        default:
            return []
        }
    }

    /// Every slot a test (and its groups) names.
    static func slotsOf(_ t: Test) -> Set<String> {
        var set = Set(slotArgs(t))
        for g in t.groups { for x in g { set.formUnion(slotsOf(x)) } }
        return set
    }

    /// Every link a set makes for the context: in pattern order, each signature once, weighed by
    /// the breakers when there is evidence, then ordered and limited.
    public static func run(_ set: PatternSet, _ c: Context) throws -> [Link] {
        var seen = Set<Units>()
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
            return Connections.elsewhere(c)
        case "similar":
            guard let desk = c.desk else { return [] }
            return try Connections.similar(desk, c.inCase, c.caseSources, c.titles, c.caseOf, distance: p.param("distance")?.double ?? 0.2)
        case "network":
            return try Network.run(set.kind, p, c)
        case "shape":
            return Shapes.run(set.kind, p, c)
        case "routes":
            return Reach.routes(set.kind, c, Int(p.param("most")?.int ?? 3))
        case "crosscase":
            return Reach.crossCase(set.kind, c, Int(p.param("most")?.int ?? 3))
        case "closure":
            return Reach.closure(set.kind, c, Int(p.param("most")?.int ?? 3))
        case "samephoto":
            return Traces.samePhoto(set.kind, c)
        case "typo":
            return Traces.typo(set.kind, c, Int(p.param("rare")?.int ?? 4))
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
        var names: [String: Int] = [:]
        for (i, s) in p.match.enumerated() { names[s.name] = i }
        var links: [Link] = []
        var seen = Set<Units>()
        for found in search(p, c, [Fact?](repeating: nil, count: p.match.count), [:], true, Int.max) {
            let link = make(set, p, found.slots, names, found.roles, c)
            if seen.insert(Units(link.signature)).inserted { links.append(link) }
        }
        return links
    }

    /// What a search knows before it starts: which tests run after which slot, and what each slot must touch.
    final class Plan: @unchecked Sendable {
        let present: Int
        let names: [String: Int]
        let after: [[Test]]
        let touches: [Test?]
        let absent: [[Test]]
        let dead: Bool
        /// Each slot's relation entries, read once.
        let relations: [Relations]
        /// Whether each slot needs a fact with another party.
        let party: [Bool]

        init(present: Int, names: [String: Int], after: [[Test]], touches: [Test?], absent: [[Test]], dead: Bool, match: [Slot]) {
            self.present = present
            self.names = names
            self.after = after
            self.touches = touches
            self.absent = absent
            self.dead = dead
            relations = match.map { Relations($0.relation) }
            party = match.map { $0.party || !$0.object.isEmpty }
        }
    }

    /// A slot's relation entries as `fits` reads them, the prefixes taken off once.
    struct Relations {
        let any: Bool
        let entries: [String]
        let families: [String]
        let under: [String]

        init(_ entries: [String]) {
            any = entries.contains("any")
            self.entries = entries
            families = entries.filter { $0.hasPrefix("family:") }.map { String($0.dropFirst(7)) }
            under = entries.filter { $0.hasPrefix("under:") }.map { String($0.dropFirst(6)) }
        }

        /// `fits(relation, entries)`.
        func fits(_ relation: String) -> Bool {
            if any { return true }
            for e in entries where e == relation { return true }
            if !families.isEmpty {
                let family = Facts.family(relation)
                for e in families where family == e { return true }
            }
            for e in under where Ontology.under(relation, e) { return true }
            return false
        }
    }

    static func planned(_ p: Pattern, _ givenRoles: Dictionary<String, Int64>.Keys) -> Plan {
        let given = givenRoles.sorted(by: DotnetText.ordinalLess)
        return p.plans.get(given.joined(separator: ",")) { makePlan(p, Set(given)) }
    }

    /// Every argument of a test and of the tests in its groups.
    static func tokens(_ t: Test) -> [String] {
        var out = t.args
        for g in t.groups { for x in g { out.append(contentsOf: tokens(x)) } }
        return out
    }

    /// The text before the first `.`, or all of it.
    static func head(_ x: String) -> String {
        let u = Array(x.utf16)
        guard let dot = u.firstIndex(of: 0x2E) else { return x }
        return DotnetText.string(u[..<dot])
    }

    static func makePlan(_ p: Pattern, _ given: Set<String>) -> Plan {
        let present = p.match.filter { !$0.absent }.count
        var names: [String: Int] = [:]
        for (i, s) in p.match.enumerated() { names[s.name] = i }
        let absentNames = Set(p.match.filter(\.absent).map(\.name))
        let plain = p.where.filter { slotsOf($0).isDisjoint(with: absentNames) }

        // Each plain test runs as soon as every slot it names is filled and every role it names
        // is bound; tests are pure, so the matches are the same, found sooner.
        func bound(_ role: String) -> Int {
            if given.contains(role) { return -1 }
            for k in 0..<present where p.match[k].subject == role || p.match[k].object == role { return k }
            return present
        }
        var roleNames = given
        for m in p.match {
            if !m.subject.isEmpty { roleNames.insert(m.subject) }
            if !m.object.isEmpty { roleNames.insert(m.object) }
        }
        func ready(_ t: Test) -> Int {
            var at = 0
            for x in tokens(t) {
                let name = x.hasPrefix("=") ? String(x.dropFirst()) : head(x)
                if let k = names[name] {
                    at = max(at, k)
                } else if roleNames.contains(name) {
                    at = max(at, bound(name))
                }
            }
            return at
        }
        var after = [[Test]](repeating: [], count: present + 1)
        for t in plain { after[min(ready(t), present)].append(t) }

        // A slot with no bound end may still have to touch known parties: when a plain test says
        // one of its ends is a party known before it, or is in a known circle (in every branch of
        // an "any" group), only facts touching those parties can fit.
        func end(_ x: String, _ k: Int) -> Bool { x == p.match[k].name + ".subject" || x == p.match[k].name + ".object" }
        func known(_ k: Int, _ xs: [String]) -> Bool {
            xs.allSatisfy { x in !x.contains(".") || names[head(x)] != nil }
                && ready(Test(op: "", args: xs, n: 0, groups: [])) < min(k, present)
        }
        func touch(_ t: Test, _ k: Int) -> Test? {
            switch t.op {
            case "is":
                if end(t.args[0], k) && known(k, [t.args[1]]) { return Test(op: "is", args: [t.args[1]], n: 0, groups: []) }
                if end(t.args[1], k) && known(k, [t.args[0]]) { return Test(op: "is", args: [t.args[0]], n: 0, groups: []) }
                return nil
            case "circle":
                return end(t.args[1], k) && known(k, [t.args[0]]) ? t : nil
            // The circle at the slot's own date is unknown until it is filled, but it lies
            // within the circle at no date, where every tie holds.
            case "circle-at":
                if !end(t.args[2], k) || !known(k, [t.args[0]]) { return nil }
                if t.args[1] == p.match[k].name { return Test(op: "circle-at", args: [t.args[0], ""], n: 0, groups: []) }
                return known(k, [t.args[1]]) ? t : nil
            case "any":
                var each: [Test] = []
                for g in t.groups {
                    var first: Test?
                    for x in g {
                        if let hit = touch(x, k) {
                            first = hit
                            break
                        }
                    }
                    guard let first else { return nil }
                    each.append(first)
                }
                return Test(op: "any", args: [], n: 0, groups: [each])
            default:
                return nil
            }
        }
        var absent = [[Test]](repeating: [], count: p.match.count)
        for k in present..<p.match.count { absent[k] = p.where.filter { slotsOf($0).contains(p.match[k].name) } }
        var touches = [Test?](repeating: nil, count: p.match.count)
        for k in 0..<p.match.count {
            for t in k < present ? plain : absent[k] {
                if let hit = touch(t, k) {
                    touches[k] = hit
                    break
                }
            }
        }
        return Plan(present: present, names: names, after: after, touches: touches, absent: absent,
                    // A test naming a slot with no fact fails, so nothing can match.
                    dead: plain.contains { slotArgs($0).contains { names[$0] == nil } }, match: p.match)
    }

    /// Every way the pattern's present slots fill, in search order: slot by slot, candidate facts in
    /// fact order, each fact as written before reversed. A pinned slot holds the one fact given; a
    /// fact fills one unpinned slot at most and never one a pinned slot holds. Roles in `given`
    /// start bound. With `anchor` the first slot's fact must touch the case's parties. Stops after
    /// `max` results.
    static func search(_ p: Pattern, _ c: Context, _ pinned: [Fact?], _ given: [String: Int64], _ anchor: Bool, _ max: Int)
        -> [(slots: [Fact], roles: [String: Int64])] {
        let plan = planned(p, given.keys)
        var found: [(slots: [Fact], roles: [String: Int64])] = []
        if plan.dead { return found }
        let relations = plan.relations, needsParty = plan.party, dated = p.dated
        func fit(_ i: Int, _ f: Fact) -> Bool {
            (!needsParty[i] || f.object > 0)
                && (!dated || DotnetText.length(f.date) >= 4)
                && (!anchor || i > 0 || c.actors.contains(f.subject) || c.actors.contains(f.object))
                && relations[i].fits(f.relation)
        }
        var everything = [[Fact]?](repeating: nil, count: p.match.count)
        let present = plan.present
        var slots = [Fact?](repeating: nil, count: p.match.count)
        var roles = given
        let names = plan.names
        let after = plan.after
        let touches = plan.touches

        func near(_ t: Test, _ into: inout Set<Int64>) {
            switch t.code {
            case .is:
                into.insert(party(t.refs[0], slots, names, roles))
            case .circle:
                into.formUnion(c.circle(roles[t.args[0]] ?? 0))
            case .circleAt:
                into.formUnion(c.circle(roles[t.args[0]] ?? 0, t.args[1].isEmpty ? "" : slots[names[t.args[1]]!]!.date))
            case .any:
                for x in t.groups[0] { near(x, &into) }
            default:
                break
            }
        }

        // A slot's candidates, in fact order. When its subject or object role is already bound
        // only facts touching that party can fit, so only those are looked at: the search finds
        // the same things in the same order. Likewise when a test says one end of the slot's
        // fact is a party already known, or in a known circle.
        func candidates(_ i: Int) -> [Fact] {
            if let fixed = pinned[i] { return [fixed] }
            let s = p.match[i]
            if !s.subject.isEmpty, let a = roles[s.subject] { return c.touching(a).filter { fit(i, $0) } }
            if !s.object.isEmpty, let b = roles[s.object] { return c.touching(b).filter { fit(i, $0) } }
            if let touch = touches[i] {
                var parties = Set<Int64>()
                near(touch, &parties)
                return c.touching(parties).filter { fit(i, $0) }
            }
            if let all = everything[i] { return all }
            let all: [Fact]
            if anchor && i == 0 && !c.actors.contains(0) {
                // The first slot must touch the case's parties: only their facts can fit.
                all = c.touchingActors().filter { fit(i, $0) }
            } else if let at = c.withRelation(s.relation) {
                var list: [Fact] = []
                for k in at where fit(i, c.graph.facts[k]) { list.append(c.graph.facts[k]) }
                all = list
            } else {
                all = c.graph.facts.filter { fit(i, $0) }
            }
            everything[i] = all
            return all
        }

        func tryBind(_ slot: Slot, _ f: Fact, _ flip: Bool, _ bound: inout [String]) -> Bool {
            func role(_ name: String, _ party: Int64, _ bound: inout [String]) -> Bool {
                if name.isEmpty { return true }
                if let had = roles[name] { return had == party }
                roles[name] = party
                bound.append(name)
                return true
            }
            return flip
                ? role(slot.subject, f.object, &bound) && role(slot.object, f.subject, &bound)
                : role(slot.subject, f.subject, &bound) && role(slot.object, f.object, &bound)
        }

        // A slot that may match either way round binds its roles to the fact as written, then
        // reversed; the fact itself stays as written.
        func ways(_ slot: Slot, _ f: Fact) -> Int { slot.either && f.object > 0 && f.object != f.subject ? 2 : 1 }

        func taken(_ before: Int, _ f: Fact) -> Bool {
            for j in 0..<before where slots[j]!.id == f.id { return true }
            return false
        }

        func exists(_ k: Int) -> Bool {
            let slot = p.match[k]
            let tests = plan.absent[k]
            for f in candidates(k) {
                if taken(present, f) { continue }
                for way in 0..<ways(slot, f) {
                    var bound: [String] = []
                    var ok = tryBind(slot, f, way == 1, &bound)
                    if ok {
                        slots[k] = f
                        ok = tests.allSatisfy { passes($0, slots, names, roles, c) }
                    }
                    for r in bound { roles[r] = nil }
                    if ok { return true }
                }
            }
            return false
        }

        func bind(_ i: Int) {
            if found.count >= max { return }
            if i == present {
                if after[present].allSatisfy({ passes($0, slots, names, roles, c) }) && (present..<slots.count).allSatisfy({ !exists($0) }) {
                    found.append((slots[..<present].map { $0! }, roles))
                }
                return
            }
            let slot = p.match[i]
            for f in candidates(i) {
                if pinned[i] == nil && taken(i, f) { continue }
                for way in 0..<ways(slot, f) {
                    var bound: [String] = []
                    if tryBind(slot, f, way == 1, &bound) {
                        slots[i] = f
                        if after[i].allSatisfy({ passes($0, slots, names, roles, c) }) { bind(i + 1) }
                    }
                    for r in bound { roles[r] = nil }
                    if found.count >= max { return }
                }
            }
        }

        bind(0)
        return found
    }

    static func party(_ x: String, _ slots: [Fact?], _ names: [String: Int], _ roles: [String: Int64]) -> Int64 {
        party(Ref(x), slots, names, roles)
    }

    static func party(_ r: Ref, _ slots: [Fact?], _ names: [String: Int], _ roles: [String: Int64]) -> Int64 {
        if r.end == 0 { return roles[r.name] ?? 0 }
        let f = slots[names[r.name]!]!
        return r.end == 1 ? f.subject : f.object
    }

    static let amountRx = Rx("([0-9][0-9,]*(?:\\.[0-9]+)?) ?(thousand|million|billion|bn|k|m|b)?\\b")

    /// A sum written in a fact's amount: the first number (commas dropped), times a thousand,
    /// million or billion when a word or letter for one follows; nil when there is no number.
    public static func amount(_ text: String) -> Double? {
        guard let m = amountRx.firstMatch(DotnetText.lowerInvariant(text)) else { return nil }
        guard let n = Double(DotnetText.replace(m.group(1), ",", "")) else { return nil }
        switch m.group(2) {
        case "thousand", "k": return n * 1e3
        case "million", "m": return n * 1e6
        case "billion", "bn", "b": return n * 1e9
        default: return n
        }
    }

    static let currencies: [(mark: String, code: String)] = [
        ("$", "usd"), ("€", "eur"), ("£", "gbp"), ("¥", "jpy"), ("₹", "inr"), ("₽", "rub"),
        ("usd", "usd"), ("eur", "eur"), ("gbp", "gbp"), ("jpy", "jpy"), ("chf", "chf"), ("cny", "cny"), ("inr", "inr"), ("rub", "rub"),
        ("dollar", "usd"), ("euro", "eur"), ("pound", "gbp"), ("sterling", "gbp"), ("yen", "jpy"), ("franc", "chf"), ("yuan", "cny"),
        ("renminbi", "cny"), ("rupee", "inr"), ("rouble", "rub"), ("ruble", "rub"),
    ]

    /// The currency a sum is written in: the earliest mark or word in the text (lower case), as a code; "" when none.
    public static func currency(_ text: String) -> String {
        let lower = Array(DotnetText.lowerInvariant(text).utf16)
        var best = (at: Int.max, code: "")
        for (mark, code) in currencies {
            let at = DotnetText.indexOfOrdinal(lower, Array(mark.utf16))
            if at >= 0 && at < best.at { best = (at, code) }
        }
        return best.code
    }

    /// Days since 1970-01-01 of a full date (YYYY-MM-DD); nil otherwise.
    public static func days(_ date: String) -> Int64? {
        guard DotnetText.length(date) == 10, let w = Connections.when(date), w.month > 0, w.day > 0 else { return nil }
        let month = Int64(w.month), day = Int64(w.day)
        let y: Int64 = month <= 2 ? Int64(w.year) - 1 : Int64(w.year)
        let era: Int64 = (y >= 0 ? y : y - 399) / 400
        let yoe = y - era * 400
        let doy = (153 * (month + (month > 2 ? -3 : 9)) + 2) / 5 + day - 1
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        return era * 146097 + doe - 719468
    }

    /// Monday 0 … Sunday 6, for a full date.
    static func weekday(_ date: String) -> Int? {
        guard let d = days(date) else { return nil }
        return Int(((d + 3) % 7 + 7) % 7)
    }

    static func field(_ f: Fact, _ name: String) -> String {
        switch name {
        case "role": return f.role
        case "phrase": return f.phrase
        case "quote": return f.quote
        case "value": return f.value
        case "place": return f.place
        case "amount": return f.amount
        default: return ""
        }
    }

    /// Splits on " or ".
    static func alternatives(_ s: String) -> [String] {
        let u = Array(s.utf16)
        let sep = Array(" or ".utf16)
        var parts: [String] = []
        var at = 0
        while true {
            let i = DotnetText.indexOfOrdinal(u, sep, from: at)
            if i < 0 { break }
            parts.append(DotnetText.string(u[at..<i]))
            at = i + sep.count
        }
        parts.append(DotnetText.string(u[at...]))
        return parts
    }

    static func count(_ t: Test, _ slots: [Fact?], _ names: [String: Int], _ roles: [String: Int64], _ c: Context) -> Int {
        func end(_ i: Int) -> Int64? { t.args[i] == "any" ? nil : party(t.refs[i], slots, names, roles) }
        let s = end(2), o = end(3)
        let either = t.args[0] == "either"
        let relation = t.args[1].hasPrefix("=") ? [slots[names[String(t.args[1].dropFirst())]!]!.relation] : [t.args[1]]
        // The number depends on the parties, the relation and the measure only: each is counted once.
        let key = CountKey(s: s, o: o, either: either, relation: relation[0], measure: t.args[4])
        if let known = c.counted(key) { return known }
        let n = counting(s, o, either, relation, t.args[4], c)
        c.count(key, n)
        return n
    }

    static func counting(_ s: Int64?, _ o: Int64?, _ either: Bool, _ relation: [String], _ measure: String, _ c: Context) -> Int {
        // With no party given, only facts of the relation can count: those, in fact order.
        let pool = s.map { c.touching($0) } ?? o.map { c.touching($0) }
            ?? c.withRelation(relation).map { $0.map { c.graph.facts[$0] } } ?? c.graph.facts
        let hits = pool.filter { f in
            fits(f.relation, relation)
                && (((s == nil || f.subject == s!) && (o == nil || f.object == o!))
                    || (either && (s == nil || f.object == s!) && (o == nil || f.subject == o!)))
        }
        switch measure {
        case "dates": return Set(hits.map(\.date).filter { !$0.isEmpty }.map(Units.init)).count
        case "families": return Set(hits.map { Units(Facts.family($0.relation)) }).count
        case "relations": return Set(hits.map { Units($0.relation) }).count
        case "subjects": return Set(hits.map(\.subject)).count
        case "objects": return Set(hits.filter { $0.object > 0 }.map(\.object)).count
        case "sources": return Set(hits.map(\.source)).count
        default: return hits.count
        }
    }

    static func passes(_ t: Test, _ slots: [Fact?], _ names: [String: Int], _ roles: [String: Int64], _ c: Context) -> Bool {
        if t.groups.isEmpty && t.slotNames.contains(where: { x in
            guard let at = names[x] else { return true }
            return slots[at] == nil
        }) {
            return false
        }
        func S(_ i: Int) -> Fact { slots[names[t.args[i]]!]! }
        func P(_ i: Int) -> Int64 { party(t.refs[i], slots, names, roles) }
        switch t.code {
        case .sameRelation:
            return S(0).relation == S(1).relation
        case .relationIn:
            return fits(S(0).relation, t.alts)
        case .sinceEnd:
            let ended = S(0), later = S(1)
            if ended.until.isEmpty || later.date.isEmpty || !Connections.before(ended.until, later.date) { return false }
            let gap = Connections.years(ended.until, later.date)
            return t.args[2] == ">=" ? gap >= t.n : gap <= t.n
        case .currencyDiffers:
            let c0 = currency(S(0).amount), c1 = currency(S(1).amount)
            return !c0.isEmpty && !c1.isEmpty && c0 != c1
        case .sameKind:
            return !c.kind(P(0)).isEmpty && c.kind(P(0)) == c.kind(P(1))
        case .before:
            return Connections.before(S(0).date, S(1).date)
        case .after:
            return Connections.before(S(1).date, S(0).date)
        case .within:
            return Connections.years(S(0).date, S(1).date) <= t.n
        case .withinDays:
            guard let a = days(S(0).date), let b = days(S(1).date) else { return false }
            return Double(abs(b - a)) <= t.n
        case .sameDay:
            return DotnetText.length(S(0).date) == 10 && DotnetText.ordinalEquals(S(0).date, S(1).date)
        case .during:
            let x = S(0), term = S(1)
            return !x.date.isEmpty && !term.date.isEmpty && !Connections.before(x.date, term.date)
                && !(!term.until.isEmpty && Connections.before(term.until, x.date))
        case .endedBefore:
            return !S(0).until.isEmpty && Connections.before(S(0).until, S(1).date)
        case .weekend:
            let d = weekday(S(0).date)
            return d == 5 || d == 6
        case .friday:
            return weekday(S(0).date) == 4
        case .relation:
            return S(0).relation == t.args[1]
        case .modality:
            return S(0).modality == t.args[1]
        case .status:
            return S(0).status == t.args[1]
        case .times:
            guard let big = amount(S(0).amount), let small = amount(S(1).amount) else { return false }
            return small > 0 && big >= t.n * small
        case .has:
            let text = DotnetText.lowerInvariant(field(S(0), t.args[1]))
            return t.alts.contains { DotnetText.containsOrdinal(text, $0) }
        case .samePlace:
            return !S(0).place.isEmpty && DotnetText.ordinalEquals(Ontology.norm(S(0).place), Ontology.norm(S(1).place))
        case .party:
            return S(0).object > 0
        case .round:
            guard let r = amount(S(0).amount) else { return false }
            return r >= 1000 && r.truncatingRemainder(dividingBy: 1000) == 0
        case .amountAtLeast:
            guard let v = amount(S(0).amount) else { return false }
            return v >= t.n
        case .amountAtMost:
            guard let v = amount(S(0).amount) else { return false }
            return v <= t.n
        case .under:
            guard let u = amount(S(0).amount) else { return false }
            return u < t.n && u >= t.n * 0.9
        case .near:
            guard let n1 = amount(S(0).amount), let n2 = amount(S(1).amount) else { return false }
            return n1 > 0 && n2 > 0 && abs(n1 - n2) <= 0.1 * Swift.max(n1, n2)
        case .circle:
            guard let r = roles[t.args[0]] else { return false }
            return c.circle(r).contains(P(1))
        case .circleAt:
            guard let r = roles[t.args[0]] else { return false }
            return c.circle(r, S(1).date).contains(P(2))
        case .is:
            return P(0) > 0 && P(0) == P(1)
        case .isNot:
            return P(0) != P(1)
        case .kind:
            return c.kind(P(0)) == t.args[1]
        case .nameFits:
            let a = P(0), b = P(1)
            return a > 0 && b > 0 && a != b && Ontology.namesFit(c.graph.names[a] ?? "", c.graph.names[b] ?? "")
        case .source:
            return t.alts.contains(c.sourceKind(S(0).source))
        case .fine:
            let fine = c.fine(P(0))
            return DotnetText.ordinalEquals(fine, t.args[1]) || DotnetText.startsWithOrdinal(fine, t.args[1] + "/")
        case .unnamed:
            return P(0) > 0 && (Ontology.unnamed(c.graph.names[P(0)] ?? "") || c.fine(P(0)) == "person/unnamed")
        case .roleFits:
            return Ontology.rolesFit(S(0).role, S(1).role)
        case .sameSource:
            return S(0).source == S(1).source
        case .inCase:
            return c.actors.contains(P(0))
        case .onBoard:
            return c.board.contains(P(0))
        case .degreeAtLeast:
            return Double(c.graph.degree[P(0)] ?? 0) >= t.n
        case .degreeAtMost:
            return Double(c.graph.degree[P(0)] ?? 0) <= t.n
        case .count:
            let n = Double(count(t, slots, names, roles, c))
            return t.args[5] == ">=" ? n >= t.n : n <= t.n
        case .any:
            return t.groups.contains { g in g.allSatisfy { passes($0, slots, names, roles, c) } }
        case .not:
            return !t.groups[0].allSatisfy { passes($0, slots, names, roles, c) }
        default:
            return false
        }
    }

    static let placeholder = Rx("\\{(\(w)+)(?:\\.(\(w)+))?\\}")

    static func fill(_ template: String, _ slots: [Fact?], _ names: [String: Int], _ roles: [String: Int64], _ c: Context) -> String {
        placeholder.replace(template) { m in
            let name = m.group(1)
            if !(m.matched.count > 2 && m.matched[2]) {
                guard let id = roles[name] else { return m.value }
                return c.graph.names[id] ?? ""
            }
            guard let i = names[name] else { return m.value }
            guard i < slots.count, let f = slots[i] else { return "" }
            switch m.group(2) {
            case "subject": return f.subjectName
            case "object": return f.objectName
            case "target": return f.target
            case "phrase": return Facts.phrase(f.relation)
            case "date": return f.date
            case "until": return f.until
            case "amount": return f.amount
            case "place": return f.place
            case "role": return f.role
            case "value": return f.value
            default: return m.value
            }
        }
    }

    static func make(_ set: PatternSet, _ p: Pattern, _ slots: [Fact], _ names: [String: Int], _ roles: [String: Int64], _ c: Context) -> Link {
        let first = slots[0]
        let last = slots[slots.count - 1]
        let sources = Set(slots.map(\.source)).count
        // Left to right, as patterns.md 6 and Patterns.cs compute it.
        let near = p.dated ? 1 / (1 + Connections.years(first.date, last.date)) : 1
        let score = near * (sources == slots.count && slots.count > 1 ? 1.3 : 1) * c.graph.rarity(first.subject) * p.strength
        let ids = p.key.isEmpty ? slots.map(\.id).sorted() : p.key.map { roles[$0] ?? 0 }.sorted()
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
