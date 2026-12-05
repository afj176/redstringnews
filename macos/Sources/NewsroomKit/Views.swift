// The board's views (shared/spec/board.md; windows/Newsroom/Views.cs): the layers strings are drawn
// in, the filters over a case's links, and why two parties are not connected.
import Foundation

/// The layers strings are drawn in (board.md 1): each relation family belongs to one, and a link's
/// layer is that of most of its facts.
public enum Layers {
    public struct Layer: Sendable, Equatable {
        public let id: String
        public let name: String
        public let string: String
        public let text: String
        public let families: [String]
    }

    /// The layers of `design/layers.json`, in file order.
    public static let all: [Layer] = {
        let file = (try? Shared.json("design/layers.json")) ?? .null
        return (file["layers"]?.array ?? []).map { n in
            Layer(id: n["id"]?.text ?? "", name: n["name"]?.text ?? "", string: n["string"]?.text ?? "", text: n["text"]?.text ?? "",
                  families: (n["families"]?.array ?? []).map(\.text))
        }
    }()

    /// The layer of a relation, by its family; the last layer when none holds it.
    public static func of(_ relation: String) -> Layer {
        let family = Ontology.top(relation)
        return all.first { $0.families.contains { DotnetText.ordinalEquals($0, family) } } ?? all[all.count - 1]
    }

    /// A link's layer: the one most of its facts are in, the earliest of those on a tie.
    public static func of(_ facts: [Fact]) -> Layer {
        if facts.isEmpty { return all[all.count - 1] }
        let layers = facts.map { of($0.relation) }
        var best = layers[0], bestCount = -1
        for l in layers {
            let n = layers.filter { DotnetText.ordinalEquals($0.id, l.id) }.count
            if n > bestCount {
                best = l
                bestCount = n
            }
        }
        return best
    }

    /// A string's width on the board: confidence makes it heavier.
    public static func width(_ confidence: Double) -> Double {
        roundNet(1.2 + 2.4 * Swift.min(Swift.max(confidence, 0), 1), 1)
    }
}

/// What an editor asks the connections list to show (board.md 2).
public struct LinkFilter: Sendable, Equatable {
    /// Below this score a link is a weak lead, shown only when asked for.
    public static let weakScore = 0.5

    public var layer: String
    public var pattern: String
    public var party: Int64
    public var from: Int
    public var to: Int
    public var confidence: Double
    public var weak: Bool
    public var dismissed: Bool

    public init(layer: String = "", pattern: String = "", party: Int64 = 0, from: Int = 0, to: Int = 0, confidence: Double = 0,
                weak: Bool = false, dismissed: Bool = false) {
        self.layer = layer
        self.pattern = pattern
        self.party = party
        self.from = from
        self.to = to
        self.confidence = confidence
        self.weak = weak
        self.dismissed = dismissed
    }

    public func keeps(_ link: Link, _ facts: [Fact]) -> Bool {
        if DotnetText.ordinalEquals(link.status, "dismissed") && !dismissed { return false }
        if link.score < LinkFilter.weakScore && !weak { return false }
        if link.confidence < confidence { return false }
        if !pattern.isEmpty && !DotnetText.ordinalEquals(link.pattern, pattern) { return false }
        if !layer.isEmpty && !DotnetText.ordinalEquals(Layers.of(facts).id, layer) { return false }
        if party != 0 && !facts.contains(where: { $0.subject == party || $0.object == party }) { return false }
        if from != 0 || to != 0 {
            let years = facts.compactMap { Connections.when($0.date)?.year }
            if !years.contains(where: { y in (from == 0 || y >= from) && (to == 0 || y <= to) }) { return false }
        }
        return true
    }

    /// The links the filter keeps, in their order.
    public func apply(_ links: [Link], _ facts: [Int64: Fact]) -> [Link] {
        links.filter { l in keeps(l, l.facts.compactMap { facts[$0] }) }
    }
}

/// Why are two parties not connected? (board.md 3): the nearest paths of facts between them, and
/// for each what stopped it being shown.
public enum WhyNot {
    public struct Path: Sendable, Equatable {
        public let facts: [Int64]
        public let confidence: Double
        public let lines: [String]
    }

    /// Paths are at most this many facts long, and at most this many are shown.
    public static let depth = 4
    public static let most = 3
    /// A party tied by more facts than this is not followed through, as the chain finder does not.
    public static let hub = 60

    /// The nearest paths, or none when no chain of at most `depth` facts joins them.
    public static func ask(_ c: Patterns.Context, _ a: Int64, _ b: Int64) -> [Path] {
        let g = c.graph
        if a == b || g.names[a] == nil || g.names[b] == nil { return [] }
        var paths = shortest(c, a, b, false)
        var throughHub = false
        if paths.isEmpty {
            paths = shortest(c, a, b, true)
            throughHub = !paths.isEmpty
        }
        var result: [Path] = []
        for (parties, facts) in paths.prefix(most) {
            var lines: [String] = []
            if throughHub && parties.count > 2 {
                for p in parties[1..<(parties.count - 1)] where (g.degree[p] ?? 0) > hub {
                    lines.append("\(g.names[p] ?? "") is in \(g.degree[p] ?? 0) facts, too many for a tie through it to say anything.")
                }
            }
            let link = Link(id: 0, caseId: 0, kind: "chain", signature: "why:" + facts.map(String.init).joined(separator: "-"), title: "", detail: "",
                            facts: facts, score: 1, status: "new", created: "")
            var confidence = 1.0, veto = false
            if let e = c.evidence, let w = Breakers.weigh(link, c, e) {
                confidence = w.link.confidence
                veto = w.veto
                for line in DotnetText.split(w.link.against, "\n") where !line.isEmpty {
                    lines.append(DotnetText.splitOnce(line, "\t").last ?? line)
                }
            }
            lines.append(
                veto ? "A breaker rules it out."
                    : confidence < 0.25 ? "Too weak to show: confidence \(fixed3(confidence))."
                    : throughHub ? "Only a party tied to everything joins them."
                    : "Nothing stops it: no pattern asks for this shape."
            )
            result.append(Path(facts: facts, confidence: confidence, lines: lines))
        }
        return result
    }

    /// Every shortest path from a to b of at most `depth` facts, each hop by its lowest fact id; ordered by fact ids.
    static func shortest(_ c: Patterns.Context, _ a: Int64, _ b: Int64, _ hubs: Bool) -> [(parties: [Int64], facts: [Int64])] {
        let g = c.graph
        var near: [Int64: [Int64: Int64]] = [:]
        func nearOf(_ p: Int64) -> [Int64: Int64] {
            if let s = near[p] { return s }
            var s: [Int64: Int64] = [:]
            for f in g.around(p) {
                let other = f.subject == p ? f.object : f.subject
                if other != p, s[other].map({ f.id < $0 }) ?? true { s[other] = f.id }
            }
            near[p] = s
            return s
        }
        var depthOf: [Int64: Int] = [a: 0]
        var before: [Int64: [Int64]] = [:]
        var frontier: [Int64] = [a]
        var d = 1
        while d <= depth && !frontier.isEmpty && depthOf[b] == nil {
            var next: [Int64] = []
            for p in frontier {
                if p != a && !hubs && (g.degree[p] ?? 0) > hub { continue }
                for q in nearOf(p).keys.sorted() {
                    if let dq = depthOf[q], dq < d { continue }
                    if depthOf[q] == nil {
                        depthOf[q] = d
                        next.append(q)
                    }
                    before[q, default: []].append(p)
                }
            }
            frontier = next
            d += 1
        }
        if depthOf[b] == nil { return [] }
        var paths: [(parties: [Int64], facts: [Int64])] = []
        func walk(_ p: Int64, _ back: [Int64]) {
            if p == a {
                let parties = Array((back + [a]).reversed())
                var facts: [Int64] = []
                for i in 0..<(parties.count - 1) { facts.append(nearOf(parties[i])[parties[i + 1]] ?? 0) }
                paths.append((parties, facts))
                return
            }
            for q in Array(Set(before[p] ?? [])).sorted() { walk(q, back + [p]) }
        }
        walk(b, [])
        func less(_ x: [Int64], _ y: [Int64]) -> Bool {
            for i in 0..<Swift.min(x.count, y.count) where x[i] != y[i] { return x[i] < y[i] }
            return x.count < y.count
        }
        // A stable sort, as LINQ's OrderBy is.
        return paths.enumerated().sorted { x, y in
            if less(x.element.facts, y.element.facts) { return true }
            if less(y.element.facts, x.element.facts) { return false }
            return x.offset < y.offset
        }.map(\.element)
    }

    /// `value.ToString("0.000")` in the invariant culture: the double to 15 significant digits,
    /// then rounded half away from zero to 3 decimals.
    public static func fixed3(_ value: Double) -> String {
        if value == 0 || !value.isFinite { return "0.000" }
        let e = String(format: "%.14e", abs(value))
        let parts = e.split(separator: "e")
        let digits = Array(parts[0].replacingOccurrences(of: ".", with: "")).map { Int(String($0))! }
        let exponent = Int(parts[1])!
        let keep = exponent + 4
        var n = 0
        if keep >= 0 {
            for k in 0..<keep { n = n * 10 + (k < digits.count ? digits[k] : 0) }
            if keep < digits.count && digits[keep] >= 5 { n += 1 }
        }
        let sign = value < 0 && n > 0 ? "-" : ""
        return "\(sign)\(n / 1000).\(DotnetText.pad(n % 1000, 3))"
    }
}

extension Desk {
    /// Every link of a case, dismissed ones too: accepted first, dismissed last, then by score (high first).
    public func allLinks(_ caseId: Int64) throws -> [Link] {
        try read("SELECT \(Desk.linkColumns) FROM links WHERE case_id=$p0 ORDER BY status='accepted' DESC, status='dismissed', score DESC",
                 caseId, map: Desk.readLink)
    }

    /// Why two parties of the case are not connected (board.md 3), on everything on file.
    public func whyNotConnected(_ caseId: Int64, _ a: Int64, _ b: Int64) throws -> [WhyNot.Path] {
        let all = try Connections.usable(self)
        let context = Connections.context(all, try caseSources(caseId), [], [:], [:], self)
        var fine: [Int64: String] = [:]
        context.fine = { id in
            if let k = fine[id] { return k }
            let k = (try? self.fine(id)) ?? ""
            fine[id] = k
            return k
        }
        context.evidence = try Connections.evidence(self, context.fine)
        context.breakerSet = Breakers.all + (try allPacks()).flatMap(\.breakers)
        return WhyNot.ask(context, a, b)
    }
}
