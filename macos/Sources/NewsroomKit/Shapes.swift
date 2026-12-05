// Unusual shapes (shared/spec/generate.md 1; windows/Newsroom/Shapes.cs): small connected groups
// of facts around a case that no pattern describes, kept when parties like these rarely have ties
// like these together. Nobody has to think of a shape for it to surface; an editor can name one,
// which makes it a pattern.
import Foundation

public enum Shapes {
    static func partyFact(_ f: Fact) -> Bool { f.object > 0 && f.object != f.subject }

    struct ShareKey: Hashable {
        let kind: Int
        let a: Int
        let b: Int
    }

    struct HavingKey: Hashable {
        let kind: Int
        let a: Int
    }

    /// How often parties of each kind have ties of each type: what is ordinary in this memory. A
    /// fact's type as seen from one of its parties is `out:` or `in:`, its relation's family and the
    /// other party's kind. Types are numbered in ordinal order of their text, so sorting numbers
    /// sorts the text.
    final class Rates {
        let c: Patterns.Context
        var profile: [Int64: [Int: Int]] = [:]
        var withType: [[Int64]] = []
        var types: [Int64: (out: Int, in: Int)] = [:]
        /// For parties of a kind with type a: how many, and by type how many have it once and twice.
        var having: [HavingKey: (with: Int, once: [Int], twice: [Int])] = [:]
        var shares: [ShareKey: Double] = [:]
        var kindIds: [String: Int] = [:]
        var partyKinds: [Int64: Int] = [:]

        /// A party's kind as a number (the same number for the same kind).
        func kindOf(_ party: Int64) -> Int {
            if let k = partyKinds[party] { return k }
            let text = c.kind(party)
            let k: Int
            if let had = kindIds[text] {
                k = had
            } else {
                k = kindIds.count
                kindIds[text] = k
            }
            partyKinds[party] = k
            return k
        }

        init(_ context: Patterns.Context) {
            c = context
            // Each type's text is made once, from its direction, family and kind as numbers.
            var families: [String: Int] = [:]
            var familyText: [String] = []
            var relations: [String: Int] = [:]
            var combos: [Int: Int] = [:]
            var comboText: [String] = []
            func combo(_ out: Bool, _ family: Int, _ other: Int64) -> Int {
                let kind = kindOf(other)
                let code = (family << 32) | (out ? 1 << 31 : 0) | kind
                if let k = combos[code] { return k }
                let kindText = c.kind(other)
                combos[code] = comboText.count
                comboText.append((out ? "out:" : "in:") + familyText[family] + ":" + kindText)
                return comboText.count - 1
            }
            var raw: [(out: Int, in: Int)] = []
            for f in c.graph.facts where partyFact(f) {
                let family: Int
                if let k = relations[f.relation] {
                    family = k
                } else {
                    let text = Facts.family(f.relation)
                    if let k = families[text] {
                        family = k
                    } else {
                        family = familyText.count
                        families[text] = family
                        familyText.append(text)
                    }
                    relations[f.relation] = family
                }
                raw.append((combo(true, family, f.object), combo(false, family, f.subject)))
            }
            // Numbered in ordinal order of their text.
            var number = [Int](repeating: 0, count: comboText.count)
            for (rank, at) in comboText.indices.sorted(by: { DotnetText.ordinalLess(comboText[$0], comboText[$1]) }).enumerated() {
                number[at] = rank
            }
            withType = [[Int64]](repeating: [], count: comboText.count)
            func count(_ x: Int64, _ t: Int) {
                let had = profile[x]?[t]
                if had == nil { withType[t].append(x) }
                profile[x, default: [:]][t] = (had ?? 0) + 1
            }
            var at = 0
            for f in c.graph.facts where partyFact(f) {
                let o = number[raw[at].out], i = number[raw[at].in]
                at += 1
                if types[f.id] == nil { types[f.id] = (o, i) }
                count(f.subject, o)
                count(f.object, i)
            }
        }

        /// A fact's type as its subject sees it and as its object sees it.
        func typesOf(_ f: Fact) -> (out: Int, in: Int) { types[f.id]! }

        /// Of parties of this kind with a tie of type `a`, the share that also have one of type `b`.
        func share(_ kind: Int, _ a: Int, _ b: Int) -> Double {
            let key = ShareKey(kind: kind, a: a, b: b)
            if let known = shares[key] { return known }
            let hk = HavingKey(kind: kind, a: a)
            if having[hk] == nil {
                // Of the parties of this kind with type a: how many have each type once, and twice.
                let with = withType[a].filter { kindOf($0) == kind }
                var once = [Int](repeating: 0, count: withType.count)
                var twice = [Int](repeating: 0, count: withType.count)
                for x in with {
                    for (t, n) in profile[x]! {
                        once[t] += 1
                        if n >= 2 { twice[t] += 1 }
                    }
                }
                having[hk] = (with.count, once, twice)
            }
            let h = having[hk]!
            let n = a == b ? h.twice[b] : h.once[b]
            let s = (Double(n) + 0.5) / Double(h.with + 1)
            shares[key] = s
            return s
        }
    }

    /// How surprising a group of facts is, in bits: for each party two or more of them share, in
    /// ascending id, and each of its ties' types after the first (sorted), the rarity of that type
    /// alongside the first among parties of its kind.
    static func surprise(_ c: Patterns.Context, _ rates: Rates, _ shape: [Fact]) -> Double {
        var ends: [(party: Int64, type: Int)] = []
        ends.reserveCapacity(shape.count * 2)
        for f in shape {
            let t = rates.typesOf(f)
            ends.append((f.subject, t.out))
            ends.append((f.object, t.in))
        }
        ends.sort { $0.party != $1.party ? $0.party < $1.party : $0.type < $1.type }
        var bits = 0.0
        var start = 0
        while start < ends.count {
            var end = start + 1
            while end < ends.count && ends[end].party == ends[start].party { end += 1 }
            if end - start >= 2 {
                let kind = rates.kindOf(ends[start].party)
                for i in (start + 1)..<end {
                    bits -= log2(rates.share(kind, ends[start].type, ends[i].type))
                }
            }
            start = end
        }
        return bits
    }

    /// True when the facts form one group through the parties they share.
    static func joined(_ facts: [Fact]) -> Bool {
        var reached: Set<Int64> = [facts[0].subject, facts[0].object]
        var left = Array(facts.dropFirst())
        var grew = true
        while grew && !left.isEmpty {
            grew = false
            var rest: [Fact] = []
            for f in left {
                if reached.contains(f.subject) || reached.contains(f.object) {
                    reached.insert(f.subject)
                    reached.insert(f.object)
                    grew = true
                } else {
                    rest.append(f)
                }
            }
            left = rest
        }
        return left.isEmpty
    }

    /// True when two of the facts have the same subject, relation and object.
    static func twice(_ s: [Fact]) -> Bool {
        for i in 0..<s.count {
            for j in (i + 1)..<max(i + 1, s.count)
            where s[i].subject == s[j].subject && s[i].object == s[j].object && DotnetText.ordinalEquals(s[i].relation, s[j].relation) {
                return true
            }
        }
        return false
    }

    static func key(_ facts: [Fact]) -> String { facts.map(\.id).sorted().map(String.init).joined(separator: "-") }

    static func run(_ kind: String, _ p: Patterns.Pattern, _ c: Patterns.Context) -> [Link] {
        func param(_ key: String, _ fallback: Int) -> Int { p.param(key)?.int.map { Int($0) } ?? fallback }
        let size = param("size", 4)
        let least = param("least", 3)
        let hub = param("hub", 60)
        let most = param("max", 20000)
        let floor = p.param("bits")?.double ?? 8
        let gain = p.param("gain")?.double ?? 2

        // Shapes grow only through the case's parties and their circles, and not through parties
        // tied to everything.
        var region = Set(c.actors.items)
        for a in c.actors.items { region.formUnion(c.circle(a)) }
        func through(_ x: Int64) -> Bool { region.contains(x) && (c.graph.degree[x] ?? 0) <= hub }

        var seen = Set<String>()
        var level: [[Fact]] = []
        for f in c.inCase where partyFact(f) && seen.insert(String(f.id)).inserted { level.append([f]) }
        var shapes: [[Fact]] = []
        var made = 0
        var n = 2
        while n <= size && made < most {
            var next: [[Fact]] = []
            for s in level {
                var parties: [Int64] = []
                for f in s {
                    for x in [f.subject, f.object] where !parties.contains(x) { parties.append(x) }
                }
                for x in parties where through(x) {
                    for f in c.touching(x) where partyFact(f) {
                        if made >= most || s.contains(where: { $0.id == f.id }) { continue }
                        let grown = s + [f]
                        if !seen.insert(key(grown)).inserted { continue }
                        next.append(grown)
                        made += 1
                    }
                }
            }
            if n >= least { shapes.append(contentsOf: next) }
            level = next
            n += 1
        }

        let rates = Rates(c)
        // Which links of earlier sets hold each fact, so a shape is checked against those only.
        var holding: [Int64: [Int]] = [:]
        for (i, t) in c.taken.enumerated() { for id in t { holding[id, default: []].append(i) } }
        var scored: [(facts: [Fact], bits: Double, ids: String)] = []
        for s in shapes {
            // Two sources at least, the same fact never twice, and nothing a pattern already showed.
            if !s.contains(where: { $0.source != s[0].source })
                || twice(s)
                || (holding[s[0].id] ?? []).contains(where: { i in s.allSatisfy { c.taken[i].contains($0.id) } }) {
                continue
            }
            let bits = roundNet(surprise(c, rates, s), 6)
            if bits < floor { continue }
            // Every fact must earn its place: a shape is dropped when leaving one fact out keeps it
            // connected and costs less than `gain` bits.
            let padded = s.count > least && s.contains { f in
                let rest = s.filter { $0.id != f.id }
                return joined(rest) && roundNet(surprise(c, rates, rest), 6) > bits - gain
            }
            if !padded { scored.append((s.sorted { $0.id < $1.id }, bits, key(s))) }
        }
        let ordered = scored.enumerated().sorted { x, y in
            if x.element.bits != y.element.bits { return x.element.bits > y.element.bits }
            if !DotnetText.ordinalEquals(x.element.ids, y.element.ids) { return DotnetText.ordinalLess(x.element.ids, y.element.ids) }
            return x.offset < y.offset
        }.map(\.element)
        var kept: [Set<Int64>] = []
        var out: [Link] = []
        for (facts, bits, ids) in ordered {
            if kept.contains(where: { k in facts.filter { k.contains($0.id) }.count >= facts.count - 1 }) { continue }
            kept.append(Set(facts.map(\.id)))
            let odds = Int64(1) << Int64(min(62, Int(bits.rounded(.down))))
            out.append(Connections.make(
                kind,
                "\(kind):\(p.name):\(ids)",
                "Unusual shape: " + facts.map { "\($0.subjectName) \(Facts.phrase($0.relation)) \($0.objectName)" }.joined(separator: "; "),
                "No pattern describes this, but parties like these rarely have ties like these together (rarer than 1 in \(grouped(odds))). Unusual is a reason to look, not a finding.\n"
                    + facts.map { Connections.line($0, c.titles) }.joined(separator: "\n"),
                facts.map(\.id),
                roundNet(min(1.5, bits / 16), 3)
            ))
        }
        return out
    }

    /// `N0` with the invariant culture: digits in groups of three, joined by commas.
    static func grouped(_ n: Int64) -> String {
        let digits = Array(String(n))
        var out = ""
        for (i, d) in digits.enumerated() {
            if i > 0 && (digits.count - i) % 3 == 0 { out.append(",") }
            out.append(d)
        }
        return out
    }
}
