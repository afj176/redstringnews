// Connections between stored facts (windows/Newsroom/Connections.cs, research.md 7): chains of
// sourced facts tying subjects together through others, telling orders of events, subjects that
// turn up in other cases and older reporting, and similar findings elsewhere. Everything is a
// lead for an editor to check, never a finding.
import Foundation

/// An insertion-ordered set of ids (`HashSet<long>` enumerates in insertion order when nothing
/// is removed).
struct OrderedIds {
    private(set) var items: [Int64] = []
    private var set = Set<Int64>()

    init(_ ids: [Int64] = []) { for i in ids { insert(i) } }

    @discardableResult mutating func insert(_ id: Int64) -> Bool {
        if !set.insert(id).inserted { return false }
        items.append(id)
        return true
    }

    func contains(_ id: Int64) -> Bool { set.contains(id) }
    var count: Int { items.count }
}

/// `Math.Round(value, digits)`: scale, round half to even, scale back.
func roundNet(_ value: Double, _ digits: Int) -> Double {
    let p = pow(10.0, Double(digits))
    return (value * p).rounded(.toNearestOrEven) / p
}

public enum Connections {
    public struct Graph {
        public let facts: [Fact]
        public let degree: [Int64: Int]
        public let edges: [Int64: [Fact]]
        public let names: [Int64: String]

        public static func of(_ facts: [Fact]) -> Graph {
            var degree: [Int64: Int] = [:]
            var edges: [Int64: [Fact]] = [:]
            var names: [Int64: String] = [:]
            for f in facts {
                names[f.subject] = f.subjectName
                degree[f.subject, default: 0] += 1
                if f.object == 0 { continue }
                names[f.object] = f.objectName
                degree[f.object, default: 0] += 1
                edges[f.subject, default: []].append(f)
                edges[f.object, default: []].append(f)
            }
            return Graph(facts: facts, degree: degree, edges: edges, names: names)
        }

        /// How much a tie through this party tells: little for parties tied to everything.
        public func rarity(_ actor: Int64) -> Double { 1 / log2(2 + Double(degree[actor] ?? 0)) }

        public func around(_ actor: Int64) -> [Fact] { edges[actor] ?? [] }
    }

    /// The facts connections are made from: all but rejected ones, and those the source says did not happen.
    public static func usable(_ desk: Desk) throws -> [Fact] {
        try desk.allFacts().filter { $0.modality != "not" }
    }

    /// Everything worth showing for a case: the named patterns, the domain packs' sets, then every
    /// set of shared/patterns, run through the pattern engine (patterns.md 1), best first in each kind.
    public static func find(_ desk: Desk, _ caseId: Int64) throws -> [Link] {
        let all = try usable(desk)
        var board: [Int64] = []
        for f in try desk.figures(caseId) {
            let id = try desk.known(f.name)?.id ?? 0
            if id > 0 { board.append(id) }
        }
        let c = context(all, try desk.caseSources(caseId), board, try sourceTitles(desk, all), try caseOfSource(desk, caseId), desk)
        // One lookup of finer kinds, shared by the patterns and the breakers.
        var fine: [Int64: String] = [:]
        c.fine = { id in
            if let k = fine[id] { return k }
            let k = (try? desk.fine(id)) ?? ""
            fine[id] = k
            return k
        }
        c.evidence = try evidence(desk, c.fine)
        // The newsroom's named patterns run first (generate.md 3), then the learned ones (learn.md 2),
        // the domain packs' (packs.md 4), the harvested schemes (harvest.md 6) and the library; last,
        // the brainstormed ideas the facts bear out (learn.md 4).
        let named = try desk.namedPatterns()
        let learned = try desk.learnedPatterns()
        let packs = try desk.allPacks()
        let harvested = try desk.harvestLibrary()
        c.breakerSet = Breakers.all + packs.flatMap(\.breakers)
        let sets = (named.isEmpty ? [] : [try Patterns.named(named)]) + (learned.isEmpty ? [] : [try Patterns.named(learned)])
            + packs.flatMap(\.sets) + (harvested.isEmpty ? [] : [try Harvest.set(harvested)]) + Patterns.sets
        var found = try runSets(sets, c)
        if !learned.isEmpty {
            // A learned pattern finding a link editors already ruled on in this case is not news.
            let ruled = try desk.ruledLinks(caseId).map { $0.facts.sorted() }
            let at = named.isEmpty ? 0 : 1
            found[at] = found[at].filter { l in
                let mine = l.facts.sorted()
                return !ruled.contains { $0 == mine }
            }
        }
        let ideas = try desk.ideas(caseId)
        if !ideas.isEmpty { found.append(Brainstorm.links(ideas, c)) }
        return capped(found).map { l in
            var withCase = l
            withCase.caseId = caseId
            return withCase
        }
    }

    /// Every set's links, set by set; each set's links are known to the sets after it, so a shape a
    /// pattern already showed is not shown again (generate.md 1).
    public static func runSets(_ sets: [Patterns.PatternSet], _ context: Patterns.Context) throws -> [[Link]] {
        var all: [[Link]] = []
        for set in sets {
            let links = try Patterns.run(set, context)
            context.taken.append(contentsOf: links.map { Set($0.facts) })
            all.append(links)
        }
        return all
    }

    /// At most this many links are shown for a case (patterns.md 1).
    public static let cap = 60

    /// Keeps at most `cap` links: each set's first, then each set's second, and so on, sets in
    /// index order; the kept links stay in set order, each set in its own order.
    public static func capped(_ sets: [[Link]]) -> [Link] {
        var keep = Set<[Int]>()
        var round = 0
        while keep.count < cap && sets.contains(where: { round < $0.count }) {
            var i = 0
            while i < sets.count && keep.count < cap {
                if round < sets[i].count { keep.insert([i, round]) }
                i += 1
            }
            round += 1
        }
        var out: [Link] = []
        for (i, s) in sets.enumerated() {
            for (j, l) in s.enumerated() where keep.contains([i, j]) { out.append(l) }
        }
        return out
    }

    /// What the breakers weigh a desk's links by (breakers.md 2): every stored fact, its sources,
    /// the parties' finer kinds and the editors' rulings.
    static func evidence(_ desk: Desk, _ fine: @escaping (Int64) -> String) throws -> Breakers.Evidence {
        let stored = try desk.allFacts()
        let confidential = try desk.confidential()
        var sources: [Int64: Breakers.Source] = [:]
        for f in stored where sources[f.source] == nil {
            let id = f.source
            if let a = try desk.articleById(id) {
                sources[id] = Breakers.Source(id: id, title: a.title, url: a.url,
                                              date: DotnetText.length(a.date) > 10 ? DotnetText.prefix(a.date, 10) : a.date,
                                              confidential: confidential.contains(id))
            } else {
                sources[id] = Breakers.Source(id: id, title: "source \(id)", url: "", date: "", confidential: confidential.contains(id))
            }
        }
        return Breakers.Evidence(all: stored, sources: sources, fine: fine, rulings: try desk.rulings())
    }

    /// What the pattern engine works from: the usable facts, the case's sources, and its board.
    public static func context(_ usable: [Fact], _ caseSources: [Int64], _ board: [Int64], _ titles: [Int64: String],
                               _ caseOf: [Int64: String], _ desk: Desk?) -> Patterns.Context {
        let sources = Set(caseSources)
        let boardIds = OrderedIds(board)
        let graph = Graph.of(usable)
        let inCase = usable.filter { sources.contains($0.source) }
        var actors = OrderedIds()
        for f in inCase {
            actors.insert(f.subject)
            if f.object > 0 { actors.insert(f.object) }
        }
        for b in boardIds.items { actors.insert(b) }
        return Patterns.Context(graph: graph, actors: actors, ends: ends(graph, inCase, boardIds), caseSources: sources,
                                titles: titles, caseOf: caseOf, inCase: inCase, desk: desk, board: Set(board))
    }

    static func sourceTitles(_ desk: Desk, _ facts: [Fact]) throws -> [Int64: String] {
        var titles: [Int64: String] = [:]
        for f in facts where titles[f.source] == nil {
            titles[f.source] = try desk.articleById(f.source).map { "\($0.title) (\($0.domain))" } ?? "source \(f.source)"
        }
        return titles
    }

    /// For each source used by another case, that case's file number.
    static func caseOfSource(_ desk: Desk, _ caseId: Int64) throws -> [Int64: String] {
        var map: [Int64: String] = [:]
        for c in try desk.cases() where c.id != caseId {
            for s in try desk.caseSources(c.id) where map[s] == nil {
                map[s] = "case RSN-\(DotnetText.pad(Int(c.id), 3)) “\(c.draft.title)”"
            }
        }
        return map
    }

    /// The subjects chains should join: the board's, then the case's most-mentioned.
    static func ends(_ graph: Graph, _ inCase: [Fact], _ board: OrderedIds) -> [Int64] {
        var counts: [Int64: Int] = [:]
        var order: [Int64] = []
        for f in inCase {
            for a in f.object > 0 ? [f.subject, f.object] : [f.subject] {
                if counts[a] == nil { order.append(a) }
                counts[a, default: 0] += 1
            }
        }
        let ranked = order.enumerated().sorted { x, y in
            counts[x.element]! != counts[y.element]! ? counts[x.element]! > counts[y.element]! : x.offset < y.offset
        }.map(\.element)
        var seen = OrderedIds()
        for a in board.items + ranked { seen.insert(a) }
        return Array(seen.items.filter { graph.edges[$0] != nil }.prefix(14))
    }

    public static func line(_ f: Fact, _ titles: [Int64: String]) -> String {
        "\(f.sentence). “\(f.quote)” — \(titles[f.source] ?? "source \(f.source)") [fact \(f.id)]"
    }

    /// Ordered by score descending, ties keeping their order (LINQ's stable sort).
    static func byScore(_ links: [Link]) -> [Link] {
        links.enumerated().sorted { $0.element.score != $1.element.score ? $0.element.score > $1.element.score : $0.offset < $1.offset }.map(\.element)
    }

    static func make(_ kind: String, _ signature: String, _ title: String, _ detail: String, _ facts: [Int64], _ score: Double) -> Link {
        Link(id: 0, caseId: 0, kind: kind, signature: signature, title: title, detail: detail, facts: facts, score: roundNet(score, 3), status: "new", created: "")
    }

    // ---- Chains ---------------------------------------------------------------------

    /// Paths of two to `depth` facts between subjects that no single fact connects, not through
    /// parties with more than `hub` facts.
    public static func chains(_ graph: Graph, _ ends: [Int64], _ caseSources: Set<Int64>, _ titles: [Int64: String], depth depthLimit: Int = 4, hub: Int = 60) -> [Link] {
        var results: [Link] = []
        for start in ends {
            // Breadth-first, keeping the fact that reached each party and the party it came from:
            // a party's path is its predecessor's path and that fact.
            var reached: [Int64: (from: Int64, fact: Fact?)] = [start: (start, nil)]
            var frontier = [start]
            var depth = 0
            while depth < depthLimit && !frontier.isEmpty {
                var next: [Int64] = []
                for node in frontier {
                    // Parties tied to everything are not followed past: they explain nothing.
                    if node != start && (graph.degree[node] ?? 0) > hub { continue }
                    for f in graph.around(node).prefix(200) {
                        let other = f.subject == node ? f.object : f.subject
                        if reached[other] != nil { continue }
                        reached[other] = (node, f)
                        next.append(other)
                    }
                }
                frontier = next
                depth += 1
            }
            for end in ends where end > start && reached[end] != nil {
                var path: [Fact] = []
                var back = end
                while let step = reached[back], let f = step.fact {
                    path.append(f)
                    back = step.from
                }
                path.reverse()
                if path.count < 2 { continue }
                var middle: [Int64] = []
                var at = start
                for f in path {
                    at = f.subject == at ? f.object : f.subject
                    if at != end { middle.append(at) }
                }
                let sources = Set(path.map(\.source)).count
                // One article telling its own story is not a hidden link.
                if sources == 1 && path.count == 2 { continue }
                let outside = path.contains { !caseSources.contains($0.source) }
                let mean = path.map { $0.status == "accepted" || $0.status == "record" ? 1.2 : 1.0 }.reduce(0, +) / Double(path.count)
                let score = middle.reduce(1.0) { $0 * graph.rarity($1) * 1.6 }
                    * (0.5 + 0.5 * Double(sources) / Double(path.count))
                    * (outside ? 1.3 : 1)
                    * mean
                    / Double(path.count - 1).squareRoot()
                let names = middle.map { graph.names[$0] ?? "?" }
                results.append(make(
                    "chain",
                    "chain:\(min(start, end))-\(max(start, end)):\(middle.map(String.init).joined(separator: ","))",
                    "\(graph.names[start]!) ↔ \(graph.names[end]!) through \(names.joined(separator: ", "))",
                    "\(path.count) sourced facts from \(sources) source\(sources == 1 ? "" : "s")\(outside ? ", some from outside this case" : ""):\n"
                        + path.map { line($0, titles) }.joined(separator: "\n"),
                    path.map(\.id), score))
            }
        }
        // A party tied to everything would otherwise link every pair it touches: keep its best few.
        var groups: [String: [Link]] = [:]
        var order: [String] = []
        for l in byScore(results) {
            let key = DotnetText.split(l.signature, ":")[2]
            if groups[key] == nil { order.append(key) }
            groups[key, default: []].append(l)
        }
        return byScore(order.flatMap { groups[$0]!.prefix(3) })
    }

    // ---- Dates and circles (used by the timing patterns) ------------------------------

    /// A date as comparable parts; nil when there is none.
    public static func when(_ date: String) -> (year: Int, month: Int, day: Int)? {
        // Text of digits and dashes only (every stored date) is read in one pass, exactly as the
        // split below reads it: an empty or too large part is missing (-1 here).
        var fy = -1, fm = -1, fd = -1
        var at = 0, digits = 0, value = 0
        var plain = true
        func close() {
            let part = digits == 0 ? -1 : value
            if at == 0 { fy = part } else if at == 1 { fm = part } else if at == 2 { fd = part }
        }
        for b in date.utf8 {
            if b == 0x2D {
                close()
                at += 1
                digits = 0
                value = 0
            } else if b >= 0x30 && b <= 0x39 {
                digits += 1
                if value >= 0 { value = value * 10 + Int(b - 0x30) }
                if value > Int(Int32.max) { value = -1 }
            } else {
                plain = false
                break
            }
        }
        if plain {
            close()
            guard fy >= 1700 else { return nil }
            return (fy, max(fm, 0), max(fd, 0))
        }
        let p = DotnetText.split(date, "-")
        guard let y = netInt(p[0]), y >= 1700 else { return nil }
        let m = p.count > 1 ? netInt(p[1]) ?? 0 : 0
        let d = p.count > 2 ? netInt(p[2]) ?? 0 : 0
        return (y, m, d)
    }

    /// `int.TryParse(s)` (integer style: surrounding white space and a sign allowed).
    static func netInt(_ s: String) -> Int? {
        let t = DotnetText.trim(s)
        guard !t.isEmpty, t.utf16.enumerated().allSatisfy({ (i, c) in (c >= 0x30 && c <= 0x39) || (i == 0 && (c == 0x2B || c == 0x2D) && t.utf16.count > 1) }) else { return nil }
        guard let v = Int64(t), v >= Int64(Int32.min), v <= Int64(Int32.max) else { return nil }
        return Int(v)
    }

    /// True only when the first date is clearly before the second.
    public static func before(_ first: String, _ second: String) -> Bool {
        guard let a = when(first), let b = when(second) else { return false }
        if a.year != b.year { return a.year < b.year }
        if a.month == 0 || b.month == 0 || a.month != b.month { return a.month > 0 && b.month > 0 && a.month < b.month }
        return a.day > 0 && b.day > 0 && a.day < b.day
    }

    public static func years(_ first: String, _ second: String) -> Double {
        guard let a = when(first), let b = when(second) else { return 9 }
        return abs(Double(b.year - a.year) + Double(b.month - a.month) / 12.0)
    }

    /// A party with the organizations it works for or leads, and the people working for it.
    public static func circle(_ graph: Graph, _ actor: Int64) -> Set<Int64> {
        func tie(_ f: Fact) -> Bool { ["works_for", "leads", "member_of", "owns", "part_of", "founded"].contains(f.relation) }
        var circle: Set<Int64> = [actor]
        let near = graph.around(actor).filter(tie).map { $0.subject == actor ? $0.object : $0.subject }
        circle.formUnion(near)
        // One step further through the people around it.
        for person in near where (graph.degree[person] ?? 0) <= 60 {
            for f in graph.around(person) where (f.relation == "works_for" || f.relation == "leads") && f.subject == person {
                circle.insert(f.object)
            }
        }
        return circle
    }

    /// Branches of the relation tree that put parties in one another's circle (patterns.md 4.2).
    static let circleBranches = ["identity", "kinship", "governance", "ownership", "employment", "membership"]

    /// True when a tie held at the date: it did not certainly begin after it or end before it.
    public static func held(_ tie: Fact, _ date: String) -> Bool {
        date.isEmpty || (!(!tie.date.isEmpty && before(date, tie.date)) && !(!tie.until.isEmpty && before(tie.until, date)))
    }

    /// The time-aware circle: the party, every party tied to it at the date through identity,
    /// kinship, governance, ownership, employment or membership (either direction), and from each
    /// of those one step further through identity and ownership. Parties with more than 60 facts
    /// are not followed.
    public static func wideCircle(_ graph: Graph, _ actor: Int64, _ date: String) -> Set<Int64> {
        var circle: Set<Int64> = [actor]
        var further: [Int64] = []
        for f in graph.around(actor) {
            guard circleBranches.contains(where: { Ontology.under(f.relation, $0) }), held(f, date) else { continue }
            let other = f.subject == actor ? f.object : f.subject
            if circle.insert(other).inserted { further.append(other) }
        }
        for near in further where (graph.degree[near] ?? 0) <= 60 {
            for f in graph.around(near) where (Ontology.under(f.relation, "identity") || Ontology.under(f.relation, "ownership")) && held(f, date) {
                circle.insert(f.subject == near ? f.object : f.subject)
            }
        }
        return circle
    }

    // ---- Elsewhere ------------------------------------------------------------------

    /// Subjects of this case that turn up in other cases or in reporting the case never used.
    static func elsewhere(_ context: Patterns.Context) -> [Link] {
        let graph = context.graph, caseSources = context.caseSources, titles = context.titles, caseOf = context.caseOf
        var out: [Link] = []
        for actor in context.actors.items {
            // The facts naming the actor, in fact order (0 is no party: every fact without one names it).
            let naming = actor == 0 ? graph.facts.filter { $0.subject == actor || $0.object == actor } : context.touching(actor)
            let outside = naming.filter { !caseSources.contains($0.source) }
            if outside.isEmpty || graph.names[actor] == nil { continue }
            var cases: [String] = []
            for f in outside { if let c = caseOf[f.source], !cases.contains(where: { DotnetText.ordinalEquals($0, c) }) { cases.append(c) } }
            var detail = ""
            if !cases.isEmpty { detail += "Also in " + cases.joined(separator: "; ") + "." + DotnetText.newLine }
            let ordered = outside.enumerated().sorted { x, y in
                let a = caseOf[x.element.source] != nil, b = caseOf[y.element.source] != nil
                if a != b { return a }
                if !DotnetText.ordinalEquals(x.element.date, y.element.date) { return DotnetText.ordinalLess(y.element.date, x.element.date) }
                return x.offset < y.offset
            }.map(\.element)
            for f in ordered.prefix(8) { detail += line(f, titles) + DotnetText.newLine }
            let score = Double(min(outside.count, 8)) * graph.rarity(actor) * (cases.isEmpty ? 1 : 1.5) / 4
            let n = Set(outside.map(\.source)).count
            out.append(make("elsewhere", "elsewhere:\(actor)",
                            "\(graph.names[actor]!) also appears in \(n) other source\(n == 1 ? "" : "s")\(cases.isEmpty ? "" : ", including \(cases.count) other case\(cases.count == 1 ? "" : "s")")",
                            DotnetText.trimEnd(detail), outside.prefix(8).map(\.id), score))
        }
        return out
    }

    // ---- Similar --------------------------------------------------------------------

    /// Facts elsewhere in the newsroom that say nearly the same thing as this case's facts.
    public static func similar(_ desk: Desk, _ inCase: [Fact], _ caseSources: Set<Int64>, _ titles: [Int64: String], _ caseOf: [Int64: String], distance: Double = 0.2) throws -> [Link] {
        var seen = Set<Int64>()
        var out: [Link] = []
        for f in inCase {
            guard let vector = try desk.vectorOf(true, f.id) else { continue }
            let near = try desk.nearest(true, vector, 10).filter { $0.distance < distance && $0.id != f.id }
            let others = try desk.factsByIds(near.map(\.id)).filter { $0.modality != "not" && !caseSources.contains($0.source) && seen.insert($0.id).inserted }
            if others.isEmpty { continue }
            var places: [String] = []
            for o in others { if let c = caseOf[o.source], !places.contains(where: { DotnetText.ordinalEquals($0, c) }) { places.append(c) } }
            let whereText: String = places.isEmpty ? "" : "In " + places.joined(separator: "; ") + ".\n"
            let thisCase: String = "This case: " + line(f, titles) + "\n"
            let elsewhere: String = others.prefix(4).map { (o: Fact) -> String in "Elsewhere: " + line(o, titles) }.joined(separator: "\n")
            let detail: String = whereText + thisCase + elsewhere
            out.append(make("similar", "similar:\(f.id)", "Similar finding elsewhere: \(f.sentence)", detail,
                            [f.id] + others.prefix(4).map(\.id), 0.4 + 0.2 * Double(others.count) + (places.isEmpty ? 0 : 0.5)))
        }
        return out
    }
}
