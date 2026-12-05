// The structure of a case's network (shared/spec/generate.md 2; windows/Newsroom/Network.cs):
// brokers, linchpins, inner circles, shell stars, rising players, repeated playbooks, deliberate
// distance, factions and their go-betweens, unusual pairings, introductions, networks that change
// after an event, and the gaps between what the records show and what the reporting says. Every
// link rests on sourced facts.
import Foundation

public enum Network {
    struct Pair: Hashable, Comparable {
        let a: Int64
        let b: Int64

        init(_ x: Int64, _ y: Int64) {
            a = min(x, y)
            b = max(x, y)
        }

        static func < (l: Pair, r: Pair) -> Bool { l.a != r.a ? l.a < r.a : l.b < r.b }
    }

    /// The case network: the case's parties, every party one fact away from them with at most
    /// `hub` facts, and every party fact between two of those parties.
    final class Net {
        let nodes: [Int64]
        let adj: [Int64: [Int64]]
        let ties: [Pair: [Fact]]
        /// The pairs, in the order first tied.
        let pairs: [Pair]

        init(nodes: [Int64], adj: [Int64: [Int64]], ties: [Pair: [Fact]], pairs: [Pair]) {
            self.nodes = nodes
            self.adj = adj
            self.ties = ties
            self.pairs = pairs
        }

        func near(_ p: Int64) -> [Int64] { adj[p] ?? [] }

        func between(_ a: Int64, _ b: Int64) -> [Fact] { ties[Pair(a, b)] ?? [] }
    }

    static func partyFact(_ f: Fact) -> Bool { f.object > 0 && f.object != f.subject }

    static func of(_ c: Patterns.Context, _ hub: Int) -> Net {
        let key = "net:\(hub)"
        if let had = c.cache[key] as? Net { return had }
        var nodes = Set(c.actors.items)
        for a in c.actors.items {
            for f in c.touching(a) where partyFact(f) {
                let other = f.subject == a ? f.object : f.subject
                if c.actors.contains(other) || (c.graph.degree[other] ?? 0) <= hub { nodes.insert(other) }
            }
        }
        var ties: [Pair: [Fact]] = [:]
        var pairs: [Pair] = []
        var adj: [Int64: Set<Int64>] = [:]
        for f in c.graph.facts where partyFact(f) {
            if !nodes.contains(f.subject) || !nodes.contains(f.object) { continue }
            let k = Pair(f.subject, f.object)
            if ties[k] == nil { pairs.append(k) }
            ties[k, default: []].append(f)
            adj[f.subject, default: []].insert(f.object)
            adj[f.object, default: []].insert(f.subject)
        }
        let net = Net(nodes: nodes.sorted(), adj: adj.mapValues { $0.sorted() }, ties: ties, pairs: pairs)
        c.cache[key] = net
        return net
    }

    static func param(_ p: Patterns.Pattern, _ key: String, _ fallback: Int) -> Int { p.param(key)?.int.map { Int($0) } ?? fallback }

    static func param(_ p: Patterns.Pattern, _ key: String, _ fallback: Double) -> Double { p.param(key)?.double ?? fallback }

    static func name(_ c: Patterns.Context, _ id: Int64) -> String { c.graph.names[id] ?? "?" }

    static func make(_ kind: String, _ p: Patterns.Pattern, _ ids: [Int64], _ title: String, _ facts: [Fact], _ score: Double, _ c: Patterns.Context) -> Link {
        Connections.make(
            kind,
            "\(kind):\(p.name):\(ids.sorted().map(String.init).joined(separator: "-"))",
            title,
            p.why + "\n" + facts.map { Connections.line($0, c.titles) }.joined(separator: "\n"),
            facts.map(\.id),
            score
        )
    }

    /// The links one network measure makes: its `most` best, by score, ties by signature.
    static func run(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context) throws -> [Link] {
        let hub = param(p, "hub", 60)
        let net = of(c, hub)
        let actors = c.actors.items.sorted()
        let links = try measures(kind, p, c, net, actors, hub)
        let ordered = links.enumerated().sorted { x, y in
            if x.element.score != y.element.score { return x.element.score > y.element.score }
            if !DotnetText.ordinalEquals(x.element.signature, y.element.signature) {
                return DotnetText.ordinalLess(x.element.signature, y.element.signature)
            }
            return x.offset < y.offset
        }.map(\.element)
        return Array(ordered.prefix(param(p, "most", 10)))
    }

    static func measures(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ net: Net, _ actors: [Int64], _ hub: Int) throws -> [Link] {
        let measure = p.param("measure")?.text ?? ""
        switch measure {
        case "cut-point": return cutPoints(kind, p, c, net, actors)
        case "bridge": return bridges(kind, p, c, net)
        case "clique": return cliques(kind, p, c, net)
        case "star-of-shells": return stars(kind, p, c, net)
        case "hub-new": return rising(kind, p, c, actors)
        case "mirror": return mirrors(kind, p, c, actors, hub)
        case "structural-hole": return holes(kind, p, c, net, actors)
        case "community": return goBetweens(kind, p, c, net)
        case "homophily-break": return pairings(kind, p, c, net)
        case "triangle-closure": return introductions(kind, p, c, net, hub)
        case "ego-change": return changes(kind, p, c, actors)
        case "centrality-gap": return recordsOnly(kind, p, c, actors)
        case "coverage-gap": return coverageOnly(kind, p, c, actors)
        default: throw NewsroomError.invalidData("Unknown network measure " + measure)
        }
    }

    /// The groups left when `cut` is taken out, from its neighbours in order.
    static func parts(_ cut: Int64, _ near: (Int64) -> [Int64]) -> [[Int64]] {
        var seen: Set<Int64> = [cut]
        var parts: [[Int64]] = []
        for start in near(cut) {
            if !seen.insert(start).inserted { continue }
            var part = [start]
            var i = 0
            while i < part.count {
                for n in near(part[i]) where seen.insert(n).inserted { part.append(n) }
                i += 1
            }
            parts.append(part)
        }
        return parts
    }

    // net.cut-point: a case party whose removal splits the case's own network.
    static func cutPoints(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ net: Net, _ actors: [Int64]) -> [Link] {
        let least = param(p, "min", 2)
        let inCase = Set(actors)
        func near(_ x: Int64) -> [Int64] { net.near(x).filter { inCase.contains($0) } }
        var out: [Link] = []
        for a in actors {
            let around = near(a)
            if around.count < 2 { continue }
            let big = parts(a, near).filter { $0.count >= least }
            if big.count < 2 { continue }
            let facts = around.prefix(9).map { net.between(a, $0)[0] }
            out.append(make(kind, p, [a], "Without \(name(c, a)), the case's parties fall into \(big.count) separate groups", facts,
                            0.5 * Double(big.count) * c.graph.rarity(a), c))
        }
        return out
    }

    // net.bridge: a party outside the case that alone joins groups of the case's parties.
    static func bridges(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ net: Net) -> [Link] {
        let least = param(p, "min", 1)
        var out: [Link] = []
        for q in net.nodes {
            if c.actors.contains(q) || net.near(q).filter({ c.actors.contains($0) }).count < 2 { continue }
            let groups = parts(q, net.near).filter { g in g.filter { c.actors.contains($0) }.count >= least }
            if groups.count < 2 { continue }
            let facts = groups.prefix(9).map { g -> Fact in
                let inGroup = Set(g)
                return net.between(q, net.near(q).first { inGroup.contains($0) }!)[0]
            }
            let x = groups[0].filter { c.actors.contains($0) }.min()!
            let y = groups[1].filter { c.actors.contains($0) }.min()!
            let more = groups.count > 2 ? " and \(groups.count - 2) more group\(groups.count == 3 ? "" : "s")" : ""
            out.append(make(kind, p, [q], "\(name(c, q)), outside the case, alone joins \(name(c, x)) and \(name(c, y))\(more)", facts,
                            Double(groups.count) * c.graph.rarity(q), c))
        }
        return out
    }

    // net.clique: maximal groups of at least `size` parties all tied to one another.
    static func cliques(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ net: Net) -> [Link] {
        let size = param(p, "size", 4)
        let limit = param(p, "max", 200)
        let keep = Set(net.nodes.filter { net.near($0).count >= size - 1 })
        func n(_ v: Int64) -> [Int64] { net.near(v).filter { keep.contains($0) } }
        var found: [[Int64]] = []
        func grow(_ r: [Int64], _ pool: [Int64], _ done: [Int64]) {
            if found.count >= limit { return }
            if pool.isEmpty && done.isEmpty {
                if r.count >= size && r.contains(where: { c.actors.contains($0) }) { found.append(r.sorted()) }
                return
            }
            var pool = pool
            var done = done
            for v in pool {
                let near = Set(n(v))
                grow(r + [v], pool.filter { near.contains($0) }, done.filter { near.contains($0) })
                if let at = pool.firstIndex(of: v) { pool.remove(at: at) }
                done.append(v)
            }
        }
        grow([], net.nodes.filter { keep.contains($0) }, [])
        var out: [Link] = []
        for members in found {
            var facts: [Fact] = []
            for i in 0..<members.count {
                for j in (i + 1)..<max(i + 1, members.count) { facts.append(net.between(members[i], members[j])[0]) }
            }
            out.append(make(kind, p, members, "\(members.count) parties all tied to one another: \(members.map { name(c, $0) }.joined(separator: ", "))",
                            Array(facts.prefix(9)), 0.2 * Double(members.count), c))
        }
        return out
    }

    // net.star-of-shells: one party at the centre of many organizations tied to little else.
    static func stars(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ net: Net) -> [Link] {
        let least = param(p, "min", 4)
        let thin = param(p, "thin", 3)
        var out: [Link] = []
        for centre in net.nodes {
            let shells = net.near(centre).filter { c.kind($0) == "organization" && (c.graph.degree[$0] ?? 0) <= thin }
            if shells.count < least || !(c.actors.contains(centre) || shells.contains(where: { c.actors.contains($0) })) { continue }
            let facts = shells.prefix(9).map { net.between(centre, $0)[0] }
            out.append(make(kind, p, [centre], "\(name(c, centre)) is at the centre of \(shells.count) organizations tied to little else", facts,
                            min(1.5, 0.25 * Double(shells.count)), c))
        }
        return out
    }

    // net.hub-new: a case party whose facts crowd into its last two years.
    static func rising(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ actors: [Int64]) -> [Link] {
        let least = param(p, "min", 5)
        let ratio = param(p, "ratio", 3.0)
        var out: [Link] = []
        for a in actors {
            let dated = c.touching(a).compactMap { f in Connections.when(f.date).map { (f, $0.year) } }
            if dated.isEmpty { continue }
            let last = dated.map(\.1).max()!
            let recent = dated.filter { $0.1 >= last - 1 }.map(\.0)
            let earlier = dated.count - recent.count
            if recent.count < least || earlier < 1 || Double(recent.count) < ratio * Double(earlier) { continue }
            out.append(make(kind, p, [a], "\(name(c, a)) has \(recent.count) facts in \(last - 1)–\(last), after \(earlier) before",
                            Array(recent.prefix(9)), Double(recent.count) / Double(dated.count), c))
        }
        return out
    }

    struct Window: Hashable {
        let packed: Int
        let codes: [Int]
    }

    struct StepParts: Hashable {
        let relation: String
        let kind: String
    }

    // net.mirror: two parties that made the same moves in the same order with different others.
    static func mirrors(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ actors: [Int64], _ hub: Int) -> [Link] {
        let steps = param(p, "steps", 3)
        var dated: [Int64: [(f: Fact, y: Int, m: Int, d: Int)]] = [:]
        for f in c.graph.facts where partyFact(f) {
            if let w = Connections.when(f.date) { dated[f.subject, default: []].append((f, w.year, w.month, w.day)) }
        }
        var moves: [Int64: [Fact]] = [:]
        for (party, l) in dated {
            // Stable: by year, month and day, then fact order.
            moves[party] = l.enumerated().sorted { x, y in
                let a = x.element, b = y.element
                if a.y != b.y { return a.y < b.y }
                if a.m != b.m { return a.m < b.m }
                if a.d != b.d { return a.d < b.d }
                return x.offset < y.offset
            }.map(\.element.f)
        }
        // Each step as a number, so a run of steps is a short list of numbers.
        var stepIds: [String: Int] = [:]
        // The same relation and kind make the same step: its number is found once by its text.
        var byParts: [StepParts: Int] = [:]
        var codes: [Int64: [Int]] = [:]
        for (party, l) in moves {
            codes[party] = l.map { f in
                let kind = c.kind(f.object)
                let parts = StepParts(relation: f.relation, kind: kind)
                if let id = byParts[parts] { return id }
                let step = f.relation + ">" + kind
                let id: Int
                if let had = stepIds[step] {
                    id = had
                } else {
                    id = stepIds.count
                    stepIds[step] = id
                }
                byParts[parts] = id
                return id
            }
        }
        // A run of steps as one number when the numbers fit in an Int (each step a digit in base
        // `count + 1`), else as the list itself: either way equal runs, and only they, are equal keys.
        let base = stepIds.count + 1
        var packs = steps >= 0
        var room = 1
        for _ in 0..<max(steps, 0) where packs {
            let (next, over) = room.multipliedReportingOverflow(by: base)
            if over { packs = false } else { room = next }
        }
        func key(_ party: Int64, _ at: Int) -> Window {
            let l = codes[party]!
            if packs {
                var n = 0
                for i in at..<(at + steps) { n = n * base + l[i] + 1 }
                return Window(packed: n, codes: [])
            }
            return Window(packed: 0, codes: Array(l[at..<(at + steps)]))
        }
        var index: [Window: [(party: Int64, at: Int)]] = [:]
        for party in moves.keys.sorted() {
            if (c.graph.degree[party] ?? 0) > hub { continue }
            let l = moves[party]!
            var at = 0
            while at + steps <= l.count {
                index[key(party, at), default: []].append((party, at))
                at += 1
            }
        }
        var done = Set<Pair>()
        var out: [Link] = []
        for a in actors {
            guard let mine = moves[a] else { continue }
            var at = 0
            while at + steps <= mine.count {
                defer { at += 1 }
                let own = Array(mine[at..<(at + steps)])
                var others = Set(own.map(\.object))
                others.insert(a)
                for (q, at2) in index[key(a, at)] ?? [] {
                    if q == a || done.contains(Pair(a, q)) { continue }
                    let theirs = Array(moves[q]![at2..<(at2 + steps)])
                    if others.contains(q) || theirs.contains(where: { others.contains($0.object) }) { continue }
                    done.insert(Pair(a, q))
                    let phrases = own.map { Facts.phrase($0.relation) }.joined(separator: ", ")
                    out.append(make(kind, p, [a, q], "\(name(c, a)) and \(name(c, q)) made the same \(steps) moves in the same order: \(phrases)",
                                    own + theirs, c.graph.rarity(a) + c.graph.rarity(q), c))
                }
            }
        }
        return out
    }

    // net.structural-hole: two case parties with many contacts in common and no tie of their own.
    static func holes(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ net: Net, _ actors: [Int64]) -> [Link] {
        let shared = param(p, "shared", 3)
        var out: [Link] = []
        for i in 0..<actors.count {
            for j in (i + 1)..<max(i + 1, actors.count) {
                let a = actors[i], b = actors[j]
                if !net.between(a, b).isEmpty { continue }
                let theirs = Set(net.near(b))
                let common = net.near(a).filter { theirs.contains($0) }
                if common.count < shared { continue }
                let facts = common.prefix(4).flatMap { m in [net.between(a, m)[0], net.between(b, m)[0]] }
                out.append(make(kind, p, [a, b], "\(name(c, a)) and \(name(c, b)) share \(common.count) contacts but are not tied to each other", facts,
                                min(1.5, 0.25 * Double(common.count)), c))
            }
        }
        return out
    }

    /// Groups by label propagation: in rounds, each party takes the label most of its neighbours have (ties: the smallest).
    static func labels(_ c: Patterns.Context, _ net: Net, _ rounds: Int) -> [Int64: Int64] {
        let key = "labels:\(rounds)"
        if let known = c.cache[key] as? [Int64: Int64] { return known }
        var label: [Int64: Int64] = [:]
        for v in net.nodes { label[v] = v }
        var round = 0
        while round < rounds {
            var changed = false
            for v in net.nodes {
                let near = net.near(v)
                if near.isEmpty { continue }
                var counts: [Int64: Int] = [:]
                for n in near { counts[label[n]!, default: 0] += 1 }
                var best = Int64.max, most = 0
                for (l, k) in counts where k > most || (k == most && l < best) {
                    best = l
                    most = k
                }
                if best != label[v]! {
                    label[v] = best
                    changed = true
                }
            }
            if !changed { break }
            round += 1
        }
        c.cache[key] = label
        return label
    }

    static func sizes(_ label: [Int64: Int64]) -> [Int64: Int] {
        var sizes: [Int64: Int] = [:]
        for l in label.values { sizes[l, default: 0] += 1 }
        return sizes
    }

    // net.community: case parties whose ties reach into two or more of the case's groups.
    static func goBetweens(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ net: Net) -> [Link] {
        let least = param(p, "min", 3)
        let label = labels(c, net, param(p, "rounds", 20))
        let size = sizes(label)
        var out: [Link] = []
        for v in net.nodes where c.actors.contains(v) {
            let reach = Set(net.near(v).map { label[$0]! }.filter { size[$0]! >= least }).sorted()
            if reach.count < 2 { continue }
            let facts = reach.prefix(9).map { l in net.between(v, net.near(v).first { label[$0]! == l }!)[0] }
            out.append(make(kind, p, [v], "\(name(c, v)) moves between \(reach.count) groups in the case", facts, min(1.5, 0.3 * Double(reach.count)), c))
        }
        return out
    }

    // net.homophily-break: the one tie between two groups that otherwise never mix.
    static func pairings(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ net: Net) -> [Link] {
        let least = param(p, "min", 3)
        let label = labels(c, net, param(p, "rounds", 20))
        let size = sizes(label)
        var across: [Pair: Int] = [:]
        for k in net.pairs where label[k.a]! != label[k.b]! {
            across[Pair(label[k.a]!, label[k.b]!), default: 0] += 1
        }
        var out: [Link] = []
        for k in net.pairs.sorted() {
            let a = k.a, b = k.b
            let la = label[a]!, lb = label[b]!
            if la == lb || size[la]! < least || size[lb]! < least || across[Pair(la, lb)]! != 1 { continue }
            if !c.actors.contains(a) && !c.actors.contains(b) { continue }
            out.append(make(kind, p, [a, b], "\(name(c, a)) and \(name(c, b)) are tied, though their groups otherwise never mix",
                            Array(net.between(a, b).prefix(9)), c.graph.rarity(a) + c.graph.rarity(b), c))
        }
        return out
    }

    // net.triangle-closure: two parties tied to a third, and only later to each other.
    static func introductions(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ net: Net, _ hub: Int) -> [Link] {
        var out: [Link] = []
        for b in net.nodes {
            if (c.graph.degree[b] ?? 0) > hub { continue }
            let near = net.near(b).compactMap { x in net.between(b, x).first { Connections.when($0.date) != nil }.map { (x, $0) } }
            for i in 0..<near.count {
                for j in (i + 1)..<max(i + 1, near.count) {
                    let (x, f1) = near[i]
                    let (z, f2) = near[j]
                    let later = net.between(x, z)
                    if later.isEmpty || !later.allSatisfy({ Connections.before(f1.date, $0.date) && Connections.before(f2.date, $0.date) }) { continue }
                    if !c.actors.contains(x) && !c.actors.contains(z) && !c.actors.contains(b) { continue }
                    let f3 = later[0]
                    let facts = [f1, f2, f3]
                    out.append(make(kind, p, facts.map(\.id),
                                    "\(name(c, x)) and \(name(c, z)) were both tied to \(name(c, b)) before they were tied to each other (\(f3.date))",
                                    facts, 2 * c.graph.rarity(b), c))
                }
            }
        }
        return out
    }

    static let events = ["scrutiny", "harm", "power"]

    // net.ego-change: a case party whose ties after an event are mostly new.
    static func changes(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ actors: [Int64]) -> [Link] {
        let least = param(p, "min", 3)
        let overlap = param(p, "overlap", 0.2)
        var out: [Link] = []
        for a in actors {
            let ties = c.touching(a).filter { partyFact($0) && Connections.when($0.date) != nil }
            func other(_ f: Fact) -> Int64 { f.subject == a ? f.object : f.subject }
            for e in ties where events.contains(Facts.family(e.relation)) {
                let before = ties.filter { Connections.before($0.date, e.date) }
                let after = ties.filter { Connections.before(e.date, $0.date) }
                let was = Set(before.map(other))
                let now = Set(after.map(other))
                if was.count < least || now.count < least { continue }
                let both = was.filter { now.contains($0) }.count
                let share = Double(both) / Double(was.count + now.count - both)
                if share > overlap { continue }
                out.append(make(kind, p, [a], "\(name(c, a))'s ties changed after \(e.sentence): \(was.count) parties before, \(now.count) after, \(both) in both",
                                [e] + before.prefix(4) + after.prefix(4), 1 - share, c))
                break
            }
        }
        return out
    }

    // net.centrality-gap: a case party that is mostly in the records and barely in the reporting.
    static func recordsOnly(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ actors: [Int64]) -> [Link] {
        let least = param(p, "min", 4)
        let share = param(p, "share", 0.75)
        var out: [Link] = []
        for a in actors {
            let facts = c.touching(a)
            let records = facts.filter { $0.status == "record" }
            let reported = Set(facts.filter { $0.status != "record" }.map(\.source)).count
            if facts.count < least || Double(records.count) < share * Double(facts.count) || reported > 1 { continue }
            out.append(make(kind, p, [a], "\(name(c, a)) is in \(records.count) record lines but barely in the reporting",
                            Array(records.prefix(9)), min(1.5, Double(records.count) / 8.0), c))
        }
        return out
    }

    // net.coverage-gap: a case party in many sources that say very little about it.
    static func coverageOnly(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context, _ actors: [Int64]) -> [Link] {
        let least = param(p, "min", 5)
        let most = param(p, "facts", 2)
        var out: [Link] = []
        for a in actors {
            let facts = c.touching(a)
            let sources = Set(facts.map(\.source)).count
            var seen = Set<Breakers.SameKey>()
            let said = facts.filter { seen.insert(Breakers.SameKey($0)).inserted }
            if sources < least || said.count > most { continue }
            out.append(make(kind, p, [a], "\(name(c, a)) is in \(sources) sources, which say only \(said.count) thing\(said.count == 1 ? "" : "s") about it",
                            Array(said.prefix(9)), min(1.0, Double(sources) / 10.0), c))
        }
        return out
    }
}
