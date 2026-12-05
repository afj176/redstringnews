// The path operators of patterns.md 7.1: every shortest route between two ends, a case party's
// routes into parties only other cases know, and, for board parties nothing joins, the one source
// that names a party on each side.

import Foundation

public enum Reach {
    static func name(_ g: Connections.Graph, _ p: Int64) -> String { g.names[p] ?? "?" }

    static func lines(_ c: Patterns.Context, _ facts: [Int64]) -> String {
        var byId: [Int64: Fact] = [:]
        for f in c.graph.facts { byId[f.id] = f }
        return facts.map { Connections.line(byId[$0]!, c.titles) }.joined(separator: "\n")
    }

    static func distinct(_ ids: [Int64]) -> [Int64] {
        var seen = Set<Int64>()
        return ids.filter { seen.insert($0).inserted }
    }

    /// The parties a fact names: its subject, and its object when there is one.
    static func parties(_ f: Fact) -> [Int64] { f.object > 0 ? [f.subject, f.object] : [f.subject] }

    /// How many facts each party is from a, up to max, never passing through a party with more
    /// than `WhyNot.hub` facts other than a.
    public static func distances(_ c: Patterns.Context, _ a: Int64, _ max: Int) -> [Int64: Int] {
        let g = c.graph
        var depth: [Int64: Int] = [a: 0]
        var frontier: [Int64] = [a]
        var d = 1
        while d <= max && !frontier.isEmpty {
            var next: [Int64] = []
            for p in frontier {
                if p != a && (g.degree[p] ?? 0) > WhyNot.hub { continue }
                let near = Set(g.around(p).map { $0.subject == p ? $0.object : $0.subject }.filter { $0 != p }).sorted()
                for q in near where depth[q] == nil {
                    depth[q] = d
                    next.append(q)
                }
            }
            frontier = next
            d += 1
        }
        return depth
    }

    /// chain.all-short: for each pair of ends with two or more shortest routes of 2 to 4 facts, one link naming them.
    public static func routes(_ kind: String, _ c: Patterns.Context, _ most: Int) -> [Link] {
        let g = c.graph
        var links: [Link] = []
        for i in 0..<c.ends.count {
            for j in (i + 1)..<max(c.ends.count, i + 1) {
                let a = c.ends[i], b = c.ends[j]
                let paths = WhyNot.shortest(c, a, b, false).filter { $0.facts.count >= 2 }
                if paths.count < 2 { continue }
                let shown = Array(paths.prefix(most))
                let through = shown.map { p in p.parties[1..<(p.parties.count - 1)].map { name(g, $0) }.joined(separator: " and ") }.joined(separator: "; ")
                let more = paths.count > most ? "; and \(paths.count - most) more" : ""
                let facts = distinct(shown.flatMap(\.facts))
                let len = paths[0].facts.count
                links.append(Connections.make(
                    kind, "\(kind):routes:\(min(a, b))-\(max(a, b))",
                    "\(name(g, a)) ↔ \(name(g, b)): \(paths.count) routes of \(len) facts, through \(through)\(more)",
                    "Every shortest route between them:\n" + lines(c, facts),
                    facts, Double(min(paths.count, most)) / (2.0 * Double(len))))
            }
        }
        return links
    }

    /// chain.cross-case: for each end, the nearest parties that only other cases' sources name:
    /// no fact from the case or from a source of no case.
    public static func crossCase(_ kind: String, _ c: Patterns.Context, _ most: Int) -> [Link] {
        let g = c.graph
        var elsewhere = Set<Int64>()
        var label: [Int64: String] = [:]
        for f in g.facts {
            for p in parties(f) {
                if !c.caseSources.contains(f.source), let l = c.caseOf[f.source] {
                    if label[p] == nil { label[p] = l }
                } else {
                    elsewhere.insert(p)
                }
            }
        }
        var links: [Link] = []
        for a in c.ends {
            let found = distances(c, a, WhyNot.depth)
                .filter { $0.value > 0 && !elsewhere.contains($0.key) && label[$0.key] != nil }
                .sorted { ($0.value, $0.key) < ($1.value, $1.key) }
                .prefix(most).map(\.key)
            for b in found {
                let path = WhyNot.shortest(c, a, b, false)[0]
                let middle = path.parties[1..<(path.parties.count - 1)].map { name(g, $0) }.joined(separator: ", ")
                let l = label[b]!
                links.append(Connections.make(
                    kind, "\(kind):cross-case:\(a)-\(b)",
                    path.facts.count == 1 ? "\(name(g, a)) is tied directly to \(name(g, b)), of \(l)" : "\(name(g, a)) reaches \(name(g, b)), of \(l), through \(middle)",
                    "Only other cases' sources name \(name(g, b)), first \(l):\n" + lines(c, path.facts),
                    path.facts, 1.5 * g.rarity(b) / Double(path.facts.count)))
            }
        }
        return links
    }

    /// chain.board-closure: for board parties no path joins, a party near each that one source
    /// names, with no fact between them.
    public static func closure(_ kind: String, _ c: Patterns.Context, _ most: Int) -> [Link] {
        let g = c.graph
        var named: [Int64: [Int64: Int64]] = [:]
        var sourcesOf: [Int64: Set<Int64>] = [:]
        for f in g.facts {
            for p in parties(f) {
                if let id = named[f.source]?[p], id <= f.id {} else { named[f.source, default: [:]][p] = f.id }
                sourcesOf[p, default: []].insert(f.source)
            }
        }
        let board = c.board.filter { g.names[$0] != nil }.sorted()
        var links: [Link] = []
        pairs: for i in 0..<board.count {
            for j in (i + 1)..<max(board.count, i + 1) {
                if links.count >= most { break pairs }
                let a = board[i], b = board[j]
                if !WhyNot.shortest(c, a, b, false).isEmpty { continue }
                let da = distances(c, a, 2), db = distances(c, b, 2)
                var best: (gap: Int, s: Int64, x: Int64, y: Int64)?
                for (x, dx) in da.sorted(by: { $0.key < $1.key }) {
                    for s in (sourcesOf[x] ?? []).sorted() {
                        for y in (named[s] ?? [:]).keys.sorted() {
                            guard let dy = db[y], y != x, dx + dy + 1 <= WhyNot.depth,
                                  !g.around(x).contains(where: { $0.subject == y || $0.object == y }) else { continue }
                            let here = (gap: dx + dy, s: s, x: x, y: y)
                            if let w = best, (here.gap, here.s, here.x, here.y) >= (w.gap, w.s, w.x, w.y) { continue }
                            best = here
                        }
                    }
                }
                guard let k = best else { continue }
                var all: [Int64] = k.x == a ? [] : WhyNot.shortest(c, a, k.x, false)[0].facts
                all.append(named[k.s]![k.x]!)
                all.append(named[k.s]![k.y]!)
                if k.y != b { all += WhyNot.shortest(c, k.y, b, false)[0].facts }
                let facts = distinct(all)
                let title = c.titles[k.s] ?? "source \(k.s)"
                links.append(Connections.make(
                    kind, "\(kind):closure:\(a)-\(b)",
                    "No sourced path joins \(name(g, a)) and \(name(g, b)); \(name(g, k.x)) and \(name(g, k.y)) are both named in \(title), and a tie between them would close the gap",
                    "Read \(title) for a tie between \(name(g, k.x)) and \(name(g, k.y)); nothing on file joins them yet.\n" + lines(c, facts),
                    facts, 0.6 / (1.0 + Double(k.gap))))
            }
        }
        return links
    }
}
