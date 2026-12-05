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

    /// Everything worth showing for a case, best first in each kind.
    public static func find(_ desk: Desk, _ caseId: Int64) throws -> [Link] {
        let sources = Set(try desk.caseSources(caseId))
        let all = try usable(desk)
        let graph = Graph.of(all)
        let inCase = all.filter { sources.contains($0.source) }
        var actors = OrderedIds()
        for f in inCase {
            actors.insert(f.subject)
            if f.object > 0 { actors.insert(f.object) }
        }
        var board = OrderedIds()
        for f in try desk.figures(caseId) {
            let id = try desk.known(f.name)?.id ?? 0
            if id > 0 { board.insert(id) }
        }
        for b in board.items { actors.insert(b) }
        let titles = try sourceTitles(desk, all)
        let caseOf = try caseOfSource(desk, caseId)
        var found: [Link] = []
        found += chains(graph, ends(graph, inCase, board), sources, titles).prefix(12)
        found += timing(graph, actors, sources, titles).prefix(10)
        found += elsewhere(graph, actors, sources, titles, caseOf).prefix(10)
        found += try similar(desk, inCase, sources, titles, caseOf).prefix(8)
        return found.map { l in
            Link(id: l.id, caseId: caseId, kind: l.kind, signature: l.signature, title: l.title, detail: l.detail, facts: l.facts, score: l.score, status: l.status, created: l.created)
        }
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

    static func line(_ f: Fact, _ titles: [Int64: String]) -> String {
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

    /// Paths of two to four facts between subjects that no single fact connects.
    public static func chains(_ graph: Graph, _ ends: [Int64], _ caseSources: Set<Int64>, _ titles: [Int64: String]) -> [Link] {
        var results: [Link] = []
        for start in ends {
            // Breadth-first, keeping the path of facts that reached each party.
            var reached: [Int64: [Fact]] = [start: []]
            var frontier = [start]
            var depth = 0
            while depth < 4 && !frontier.isEmpty {
                var next: [Int64] = []
                for node in frontier {
                    // Parties tied to everything are not followed past: they explain nothing.
                    if node != start && (graph.degree[node] ?? 0) > 60 { continue }
                    for f in graph.around(node).prefix(200) {
                        let other = f.subject == node ? f.object : f.subject
                        if reached[other] != nil { continue }
                        reached[other] = reached[node]! + [f]
                        next.append(other)
                    }
                }
                frontier = next
                depth += 1
            }
            for end in ends where end > start && reached[end] != nil {
                let path = reached[end]!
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

    // ---- Timing ---------------------------------------------------------------------

    /// A date as comparable parts; nil when there is none.
    public static func when(_ date: String) -> (year: Int, month: Int, day: Int)? {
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

    static func years(_ first: String, _ second: String) -> Double {
        guard let a = when(first), let b = when(second) else { return 9 }
        return abs(Double(b.year - a.year) + Double(b.month - a.month) / 12.0)
    }

    /// A party with the organizations it works for or leads, and the people working for it.
    static func circle(_ graph: Graph, _ actor: Int64) -> Set<Int64> {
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

    /// Orders of events reporters look for: money then a favor; a warning then a denial or
    /// decision; a job then oversight of the same party (or the reverse).
    static func timing(_ graph: Graph, _ actors: OrderedIds, _ caseSources: Set<Int64>, _ titles: [Int64: String]) -> [Link] {
        let dated = graph.facts.filter { DotnetText.length($0.date) >= 4 }
        let relevant = dated.filter { actors.contains($0.subject) || actors.contains($0.object) }
        var results: [Link] = []
        func link(_ kind: String, _ title: String, _ first: Fact, _ second: Fact, _ why: String) -> Link {
            let sources = Set([first.source, second.source]).count
            let score = (1 / (1 + years(first.date, second.date))) * (sources == 2 ? 1.3 : 1) * graph.rarity(first.subject) * 2
            return make("timing", "timing:\(kind):\(min(first.id, second.id))-\(max(first.id, second.id))", title,
                        why + "\n" + line(first, titles) + "\n" + line(second, titles), [first.id, second.id], score)
        }
        for money in relevant where Facts.family(money.relation) == "money" && money.object > 0 {
            let payer = circle(graph, money.subject)
            let payee = circle(graph, money.object)
            for favor in dated where Facts.family(favor.relation) == "favor" && favor.object > 0 && favor.id != money.id
                && before(money.date, favor.date) && years(money.date, favor.date) <= 4 {
                if (payee.contains(favor.subject) && payer.contains(favor.object)) || (payee.contains(favor.object) && payer.contains(favor.subject)) {
                    results.append(link("money-favor",
                                        "\(money.subjectName) \(Facts.phrase(money.relation)) \(money.objectName) (\(money.date)), then \(favor.subjectName) \(Facts.phrase(favor.relation)) \(favor.objectName) (\(favor.date))",
                                        money, favor, "Money, then a favor between the same circles. Timing alone proves nothing; look for who decided and why."))
                }
            }
        }
        for warning in relevant where Facts.family(warning.relation) == "warning" {
            let knower = warning.relation == "warned" && warning.object > 0 ? warning.object : warning.subject
            let around = circle(graph, knower)
            for after in dated where ["denied", "said", "decided", "approved"].contains(after.relation) && around.contains(after.subject)
                && after.id != warning.id && before(warning.date, after.date) && years(warning.date, after.date) <= 5 {
                results.append(link("knew-then",
                                    "\(graph.names[knower] ?? warning.subjectName) was warned or knew (\(warning.date)), then \(after.subjectName) \(Facts.phrase(after.relation)) \(after.target) (\(after.date))",
                                    warning, after, "Knowledge before a public statement or decision. Check what was said or done, and what was known at that moment."))
            }
        }
        for job in relevant where (job.relation == "works_for" || job.relation == "leads") && job.object > 0 {
            for oversight in dated where ["regulates", "approved", "decided", "investigated"].contains(oversight.relation) && oversight.id != job.id {
                let sameParty = oversight.object == job.object && circle(graph, oversight.subject).contains(job.subject)
                if !sameParty || years(job.date, oversight.date) > 6 { continue }
                if before(job.date, oversight.date) || before(oversight.date, job.date) {
                    results.append(link("revolving-door",
                                        "\(job.subjectName) \(Facts.phrase(job.relation)) \(job.objectName) (\(job.date)) and \(oversight.subjectName) \(Facts.phrase(oversight.relation)) \(oversight.objectName) (\(oversight.date))",
                                        job, oversight, "A job with a party and oversight of the same party, close in time."))
                }
            }
        }
        var seen = Set<Units>()
        return byScore(results.filter { seen.insert(Units($0.signature)).inserted })
    }

    // ---- Elsewhere ------------------------------------------------------------------

    /// Subjects of this case that turn up in other cases or in reporting the case never used.
    static func elsewhere(_ graph: Graph, _ actors: OrderedIds, _ caseSources: Set<Int64>, _ titles: [Int64: String], _ caseOf: [Int64: String]) -> [Link] {
        var out: [Link] = []
        for actor in actors.items {
            let outside = graph.facts.filter { ($0.subject == actor || $0.object == actor) && !caseSources.contains($0.source) }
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
    public static func similar(_ desk: Desk, _ inCase: [Fact], _ caseSources: Set<Int64>, _ titles: [Int64: String], _ caseOf: [Int64: String]) throws -> [Link] {
        var seen = Set<Int64>()
        var out: [Link] = []
        for f in inCase {
            guard let vector = try desk.vectorOf(true, f.id) else { continue }
            let near = try desk.nearest(true, vector, 10).filter { $0.distance < 0.2 && $0.id != f.id }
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
