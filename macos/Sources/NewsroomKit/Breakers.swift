// Breakers and scoring (shared/spec/breakers.md; windows/Newsroom/Breakers.cs): the reasons a
// connection might not be what it seems, read from shared/breakers, and the strength and
// confidence every link carries with its lines for and against.
import Foundation

public enum Breakers {
    public struct Breaker: Sendable {
        public let id: String
        public let group: String
        public let weight: Double
        public let veto: Bool
        public let text: String
        /// Every field but id, weight, veto and text: the breaker's parameters.
        public let params: [JSONMember]
        /// The rule a breaker with `each` runs (breakers.md 6); nil for a code breaker.
        public let rule: Patterns.Rule?

        func param(_ key: String) -> JSONValue? { params.first { DotnetText.ordinalEquals($0.key, key) }?.value }
    }

    /// An editor's ruling on a link, as later links are weighed by it.
    public struct Ruling: Sendable {
        public let pattern: String
        public let status: String
        public let reason: String
        public let facts: [Int64]
        public let against: [String]

        public init(pattern: String, status: String, reason: String, facts: [Int64], against: [String]) {
            self.pattern = pattern
            self.status = status
            self.reason = reason
            self.facts = facts
            self.against = against
        }
    }

    public struct Source: Sendable {
        public let id: Int64
        public let title: String
        public let url: String
        public let date: String
        public let confidential: Bool

        public init(id: Int64, title: String, url: String, date: String, confidential: Bool) {
            self.id = id
            self.title = title
            self.url = url
            self.date = date
            self.confidential = confidential
        }
    }

    /// Facts with the same subject, relation, object and value (ordinal).
    struct SameKey: Hashable {
        let subject: Int64
        let relation: String
        let object: Int64
        let value: String

        init(_ f: Fact) {
            subject = f.subject
            relation = f.relation
            object = f.object
            value = f.value
        }

        // Ordinal, as the C# tuple compares strings; texts equal unit by unit hash alike.
        static func == (a: SameKey, b: SameKey) -> Bool {
            a.subject == b.subject && a.object == b.object
                && DotnetText.ordinalEquals(a.relation, b.relation) && DotnetText.ordinalEquals(a.value, b.value)
        }

        func hash(into h: inout Hasher) {
            h.combine(subject)
            h.combine(object)
            h.combine(relation)
            h.combine(value)
        }
    }

    /// What breakers look at beyond the pattern's facts (breakers.md 2).
    public final class Evidence {
        public let all: [Fact]
        public let sources: [Int64: Source]
        public let fine: (Int64) -> String
        public let rulings: [Ruling]
        public let byId: [Int64: Fact]
        let same: [SameKey: [Fact]]

        public init(all: [Fact], sources: [Int64: Source], fine: @escaping (Int64) -> String, rulings: [Ruling]) {
            self.all = all
            self.sources = sources
            self.fine = fine
            self.rulings = rulings
            var byId: [Int64: Fact] = [:]
            var same: [SameKey: [Fact]] = [:]
            byId.reserveCapacity(all.count)
            same.reserveCapacity(all.count)
            for f in all {
                if byId[f.id] == nil { byId[f.id] = f }
                same[SameKey(f), default: []].append(f)
            }
            self.byId = byId
            self.same = same
        }

        public func sourceOf(_ id: Int64) -> Source {
            sources[id] ?? Source(id: id, title: "source \(id)", url: "", date: "", confidential: false)
        }

        func sameAs(_ f: Fact) -> [Fact] { same[SameKey(f)] ?? [] }

        private var touchingMap: [Int64: [Fact]]?
        private var perSource: [Int64: Int]?

        /// The facts naming the party as subject or object, in the order of `all`.
        public func touching(_ party: Int64) -> [Fact] {
            if touchingMap == nil {
                var t: [Int64: [Fact]] = [:]
                for f in all {
                    t[f.subject, default: []].append(f)
                    if f.object > 0 && f.object != f.subject { t[f.object, default: []].append(f) }
                }
                touchingMap = t
            }
            return touchingMap![party] ?? []
        }

        /// How many facts come from the source.
        public func factsFrom(_ source: Int64) -> Int {
            if perSource == nil {
                var n: [Int64: Int] = [:]
                for f in all { n[f.source, default: 0] += 1 }
                perSource = n
            }
            return perSource![source] ?? 0
        }
    }

    static let known: [String] = [
        "id.single-word-name", "id.common-name",
        "time.uncertain", "time.reporting-date", "time.tie-ended", "time.before-tie",
        "src.single-source", "src.not-independent", "src.opinion", "src.satire-or-fiction", "src.aggregator", "src.anonymous-only", "src.quote-weak",
        "fact.alleged", "fact.contradicted", "fact.planned-not-done", "fact.hedged", "fact.rumoured", "fact.amount-mismatch",
        "ruling.dismissed-similar", "ruling.reason",
        "safe.private-individual", "safe.victim", "safe.confidential-source", "safe.protected-traits", "safe.guilt-by-association",
        "norm.base-rate", "net.hub-only", "net.community-internal", "net.size-artifact", "net.random-baseline",
    ]

    static let loaded: (all: [Breaker], reasons: [Units: String]) = {
        do {
            return try load()
        } catch {
            fatalError("The breaker files cannot be read: \(error)")
        }
    }()

    /// Every breaker of `shared/breakers/index.json`, in index then file order.
    public static var all: [Breaker] { loaded.all }

    /// The dismissal reasons (`editors.json` `reasons`), by key (ordinal).
    static var reasons: [Units: String] { loaded.reasons }

    /// The text of a dismissal reason key, or nil when it is not one.
    public static func reason(_ key: String) -> String? { reasons[Units(key)] }

    /// The dismissal reasons in file order (`Breakers.Reasons` as Windows enumerates it), for the Dismiss menu.
    public static let reasonList: [(key: String, text: String)] = {
        var list: [(key: String, text: String)] = []
        for file in (try? Shared.json("breakers/index.json"))?["files"]?.array ?? [] {
            for r in (try? Shared.json("breakers/" + file.text))?["reasons"]?.array ?? [] {
                let key = r["key"]?.text ?? ""
                if let i = list.firstIndex(where: { DotnetText.ordinalEquals($0.key, key) }) {
                    list[i].text = r["text"]?.text ?? ""
                } else {
                    list.append((key, r["text"]?.text ?? ""))
                }
            }
        }
        return list
    }()

    /// Reads shared/breakers. Throws `invalidData` for a breaker id no code runs.
    static func load() throws -> (all: [Breaker], reasons: [Units: String]) {
        var all: [Breaker] = []
        var reasons: [Units: String] = [:]
        for file in try Shared.json("breakers/index.json")["files"]?.array ?? [] {
            let group = try Shared.json("breakers/" + file.text)
            for b in try read(group, rulesOnly: false) {
                if all.contains(where: { DotnetText.ordinalEquals($0.id, b.id) }) {
                    throw NewsroomError.invalidData("Breaker listed twice: " + b.id)
                }
                all.append(b)
            }
            for r in group["reasons"]?.array ?? [] {
                reasons[Units(r["key"]?.text ?? "")] = r["text"]?.text ?? ""
            }
        }
        return (all, reasons)
    }

    /// A file's breakers (breakers.md 1). With `rulesOnly` (a domain pack, packs.md 2) every
    /// breaker must be a rule: a pack never names code.
    public static func read(_ group: JSONValue, rulesOnly: Bool) throws -> [Breaker] {
        var list: [Breaker] = []
        for o in group["breakers"]?.array ?? [] {
            let id = o["id"]?.text ?? ""
            let extra = (o.members ?? []).filter { !["id", "weight", "veto", "text"].contains($0.key) }
            let rule = o["each"].map { !$0.isNull } ?? false ? try Patterns.readRule(o) : nil
            if rule == nil && (rulesOnly || !known.contains(where: { DotnetText.ordinalEquals($0, id) })) {
                throw NewsroomError.invalidData("Unknown breaker " + id)
            }
            list.append(Breaker(id: id, group: group["group"]?.text ?? "", weight: o["weight"]?.double ?? 0,
                                veto: o["veto"]?.bool ?? false, text: o["text"]?.text ?? "", params: extra, rule: rule))
        }
        return list
    }

    static func list(_ b: Breaker, _ key: String) -> [String] { b.param(key)?.array?.map(\.text) ?? [] }

    static func has(_ list: [String], _ s: String) -> Bool { list.contains { DotnetText.ordinalEquals($0, s) } }

    static let circleTies = ["works_for", "leads", "member_of", "owns", "part_of", "founded"]

    /// A URL's host, lower case, without a leading `www.`.
    public static func domain(_ url: String) -> String {
        var u = Array(DotnetText.lowerInvariant(url).utf16)
        let at = DotnetText.indexOfOrdinal(u, Array("://".utf16))
        if at >= 0 { u = Array(u[(at + 3)...]) }
        if let end = u.firstIndex(where: { $0 == 0x2F || $0 == 0x3F || $0 == 0x23 || $0 == 0x3A }) {
            u = Array(u[..<end])
        }
        let d = DotnetText.string(u)
        return DotnetText.startsWithOrdinal(d, "www.") ? DotnetText.substring(d, from: 4) : d
    }

    static func inDomains(_ domain: String, _ list: [String]) -> Bool {
        !domain.isEmpty && list.contains { DotnetText.ordinalEquals(domain, $0) || DotnetText.endsWithOrdinal(domain, "." + $0) }
    }

    static func containsAny(_ text: String, _ markers: [String]) -> Bool {
        let t = DotnetText.lowerInvariant(text)
        return markers.contains { DotnetText.containsOrdinal(t, $0) }
    }

    struct Party {
        let id: Int64
        let name: String
        let kind: String
    }

    /// The link's parties: subjects and party objects of its facts, first seen first.
    static func parties(_ facts: [Fact]) -> [Party] {
        var seen: [Party] = []
        for f in facts {
            if !seen.contains(where: { $0.id == f.subject }) { seen.append(Party(id: f.subject, name: f.subjectName, kind: f.subjectKind)) }
            if f.object > 0 && !seen.contains(where: { $0.id == f.object }) { seen.append(Party(id: f.object, name: f.objectName, kind: f.objectKind)) }
        }
        return seen
    }

    static func partiesOf(_ factIds: [Int64], _ e: Evidence) -> Set<Int64> {
        var set = Set<Int64>()
        for id in factIds {
            if let f = e.byId[id] {
                set.insert(f.subject)
                if f.object > 0 { set.insert(f.object) }
            }
        }
        return set
    }

    static func fill(_ text: String, _ values: [(String, String)]) -> String {
        var t = text
        for (k, v) in values { t = DotnetText.replace(t, "{" + k + "}", v) }
        return t
    }

    /// The latest of the facts' dates: replaced only by one certainly later.
    static func latest(_ facts: [Fact]) -> String {
        var latest = ""
        for f in facts where DotnetText.length(f.date) >= 4 {
            if latest.isEmpty || Connections.before(latest, f.date) { latest = f.date }
        }
        return latest
    }

    /// `Ontology.Norm(s).Split(' ')`.
    static func words(_ s: String) -> [String] { DotnetText.split(Ontology.norm(s), " ") }

    /// Distinct, in first-seen order.
    static func distinct(_ ids: [Int64]) -> [Int64] {
        var seen = Set<Int64>()
        return ids.filter { seen.insert($0).inserted }
    }

    /// The lines one breaker writes for a link; none when it does not fire.
    public static func lines(_ b: Breaker, _ link: Link, _ facts: [Fact], _ c: Patterns.Context, _ e: Evidence) -> [String] {
        let parties = Breakers.parties(facts)
        if let rule = b.rule {
            return Patterns.ruleLines(rule, b.text, link, facts, parties.map(\.id), c)
        }
        var lines: [String] = []
        let sourceIds = distinct(facts.map(\.source))
        func num(_ key: String, _ fallback: Double) -> Double { b.param(key)?.double ?? fallback }
        switch b.id {
        case "norm.base-rate":
            let first = facts[0]
            let kind = first.subjectKind
            let total = c.subjects(kind, "")
            let users = c.subjects(kind, first.relation)
            if Double(users) >= num("min", 5) && Double(users) >= num("share", 0.3) * Double(total) {
                lines.append(fill(b.text, [("count", String(users)), ("total", String(total)), ("party", first.subjectName),
                                           ("phrase", Facts.phrase(first.relation))]))
            }
        case "net.hub-only":
            let middle = parties.count >= 2 ? Array(parties[1..<(parties.count - 1)]) : []
            if link.kind == "chain" && parties.count >= 3 && middle.allSatisfy({ Double(c.graph.degree[$0.id] ?? 0) >= num("degree", 25) }) {
                lines.append(fill(b.text, [("parties", middle.map(\.name).joined(separator: " and "))]))
            }
        case "net.community-internal":
            if link.kind == "chain" && parties.count >= 3 {
                let inLink = Set(parties.map(\.id))
                let shared = c.circle(parties[0].id).intersection(c.circle(parties[parties.count - 1].id)).filter { !inLink.contains($0) }.count
                if Double(shared) >= num("shared", 3) {
                    lines.append(fill(b.text, [("parties", parties[0].name + " and " + parties[parties.count - 1].name), ("count", String(shared))]))
                }
            }
        case "net.size-artifact":
            if sourceIds.count == 1 {
                let count = e.factsFrom(sourceIds[0])
                if Double(count) >= num("facts", 25) {
                    lines.append(fill(b.text, [("source", e.sourceOf(sourceIds[0]).title), ("count", String(count))]))
                }
            }
        case "net.random-baseline":
            if link.kind == "chain" && parties.count >= 2 {
                let start = parties[0].id
                let near = Set(c.graph.around(start).map { $0.subject == start ? $0.object : $0.subject }.filter { $0 > 0 })
                var reach = near
                for n in near {
                    for f in c.graph.around(n) {
                        let other = f.subject == n ? f.object : f.subject
                        if other > 0 { reach.insert(other) }
                    }
                }
                reach.remove(start)
                let total = c.graph.names.count - 1
                if Double(total) >= num("min", 20) && Double(reach.count) >= num("share", 0.5) * Double(total) {
                    lines.append(fill(b.text, [("party", parties[0].name), ("count", String(reach.count)), ("total", String(total))]))
                }
            }
        case "id.single-word-name":
            for p in parties where p.kind == "person" && words(p.name).count == 1 {
                lines.append(fill(b.text, [("party", p.name)]))
            }
        case "id.common-name":
            let surnames = list(b, "surnames")
            for p in parties where p.kind == "person" {
                let w = words(p.name)
                if (w.count == 2 || w.count == 3) && has(surnames, w[w.count - 1]) {
                    lines.append(fill(b.text, [("party", p.name)]))
                }
            }
        case "time.uncertain":
            if link.kind == "timing" {
                for f in facts where DotnetText.length(f.date) == 4 {
                    lines.append(fill(b.text, [("fact", f.sentence), ("date", f.date)]))
                }
            }
        case "time.reporting-date":
            for f in facts where DotnetText.length(f.date) == 10 && DotnetText.ordinalEquals(e.sourceOf(f.source).date, f.date) {
                lines.append(fill(b.text, [("fact", f.sentence), ("date", f.date)]))
            }
        case "time.tie-ended", "time.before-tie":
            let latest = Breakers.latest(facts)
            if latest.isEmpty { break }
            let own = Set(facts.map(\.id))
            for i in 0..<parties.count {
                for j in (i + 1)..<max(i + 1, parties.count) {
                    let a = parties[i].id, z = parties[j].id
                    let ties = e.touching(a).filter { f in
                        !own.contains(f.id) && f.modality != "not" && circleTies.contains(f.relation)
                            && ((f.subject == a && f.object == z) || (f.subject == z && f.object == a))
                    }
                    if ties.isEmpty { continue }
                    if b.id == "time.tie-ended" && ties.allSatisfy({ !$0.until.isEmpty && Connections.before($0.until, latest) }) {
                        lines.append(fill(b.text, [("date", ties[0].until), ("fact", ties[0].sentence)]))
                    }
                    if b.id == "time.before-tie" && ties.allSatisfy({ !$0.date.isEmpty && Connections.before(latest, $0.date) }) {
                        lines.append(fill(b.text, [("date", ties[0].date), ("fact", ties[0].sentence)]))
                    }
                }
            }
        case "src.single-source":
            if facts.count >= 2 && sourceIds.count == 1 {
                lines.append(fill(b.text, [("source", e.sourceOf(sourceIds[0]).title)]))
            }
        case "src.not-independent":
            let domains = sourceIds.map { domain(e.sourceOf($0).url) }
            if sourceIds.count >= 2 && !domains[0].isEmpty && domains.allSatisfy({ DotnetText.ordinalEquals($0, domains[0]) }) {
                lines.append(fill(b.text, [("count", String(sourceIds.count)), ("domain", domains[0])]))
            }
        case "src.opinion":
            for s in sourceIds.map(e.sourceOf) where containsAny(s.url, list(b, "paths")) || containsAny(s.title, list(b, "titles")) {
                lines.append(fill(b.text, [("source", s.title)]))
            }
        case "src.satire-or-fiction":
            for s in sourceIds.map(e.sourceOf) where inDomains(domain(s.url), list(b, "domains")) || containsAny(s.title, ["satire"]) {
                lines.append(fill(b.text, [("source", s.title)]))
            }
        case "src.aggregator":
            for s in sourceIds.map(e.sourceOf) where inDomains(domain(s.url), list(b, "domains")) {
                lines.append(fill(b.text, [("source", s.title), ("domain", domain(s.url))]))
            }
        case "src.anonymous-only":
            for f in facts where containsAny(f.quote, list(b, "markers")) {
                lines.append(fill(b.text, [("fact", f.sentence)]))
            }
        case "src.quote-weak":
            for f in facts {
                let quote = Set(words(f.quote).map(Units.init))
                for (name, present) in [(f.subjectName, true), (f.objectName, f.object > 0)] {
                    let w = words(name).filter { DotnetText.length($0) >= 3 }
                    if present && !w.isEmpty && !w.contains(where: { quote.contains(Units($0)) }) {
                        lines.append(fill(b.text, [("fact", f.sentence), ("party", name)]))
                    }
                }
            }
        case "fact.alleged", "fact.planned-not-done":
            let modality = b.id == "fact.alleged" ? "alleged" : "planned"
            for f in facts where f.modality == modality {
                lines.append(fill(b.text, [("fact", f.sentence)]))
            }
        case "fact.contradicted":
            for f in facts {
                if f.modality == "disputed" {
                    lines.append(fill(b.text, [("fact", f.sentence)]))
                    continue
                }
                if let not = e.sameAs(f).first(where: { $0.source != f.source && $0.modality == "not" }) {
                    lines.append(fill(b.param("text-other")?.text ?? "", [("source", e.sourceOf(not.source).title), ("fact", f.sentence)]))
                }
            }
        case "fact.hedged":
            for f in facts where f.modality == "reported" || (f.modality == "stated" && containsAny(f.quote, list(b, "markers"))) {
                lines.append(fill(b.text, [("fact", f.sentence)]))
            }
        case "fact.rumoured":
            for f in facts where containsAny(f.quote, list(b, "markers")) {
                lines.append(fill(b.text, [("fact", f.sentence)]))
            }
        case "fact.amount-mismatch":
            for f in facts {
                var seen = Set<Units>()
                var amounts: [String] = []
                for o in e.sameAs(f) where o.modality != "not" && !o.amount.isEmpty && seen.insert(Units(o.amount)).inserted {
                    amounts.append(o.amount)
                }
                if amounts.count >= 2 {
                    lines.append(fill(b.text, [("fact", f.sentence), ("amounts", amounts.joined(separator: ", "))]))
                }
            }
        case "ruling.dismissed-similar":
            if link.pattern.isEmpty { break }
            let needed = Int(b.param("count")?.int ?? 2)
            let similar = e.rulings.filter { $0.status == "dismissed" && DotnetText.ordinalEquals($0.pattern, link.pattern) }.map { partiesOf($0.facts, e) }
            for p in parties {
                let n = similar.filter { $0.contains(p.id) }.count
                if n >= needed { lines.append(fill(b.text, [("count", String(n)), ("party", p.name)])) }
            }
        case "ruling.reason":
            for r in e.rulings where r.status == "dismissed" {
                guard let text = reasons[Units(r.reason)] else { continue }
                let theirs = partiesOf(r.facts, e)
                let shared = parties.filter { theirs.contains($0.id) }.map(\.name)
                if shared.count >= 2 {
                    lines.append(fill(b.text, [("parties", shared.joined(separator: " and ")), ("reason", text)]))
                }
            }
        case "safe.private-individual":
            for p in parties where e.fine(p.id) == "person/private individual" {
                lines.append(fill(b.text, [("party", p.name)]))
            }
        case "safe.victim":
            let kinds = list(b, "kinds")
            for f in facts where Facts.family(f.relation) == "harm" && has(kinds, e.fine(f.subject)) {
                lines.append(fill(b.text, [("party", f.subjectName)]))
            }
        case "safe.confidential-source":
            for f in facts where e.sourceOf(f.source).confidential && !c.caseSources.contains(f.source) {
                lines.append(fill(b.text, [("fact", f.sentence)]))
            }
        case "safe.protected-traits":
            let kinds = list(b, "kinds")
            func protected(_ id: Int64) -> Bool { id > 0 && has(kinds, e.fine(id)) }
            if facts.count >= 2 && facts.allSatisfy({ protected($0.subject) || protected($0.object) }),
               let p = parties.first(where: { protected($0.id) }) {
                lines.append(fill(b.text, [("party", p.name)]))
            }
        case "safe.guilt-by-association":
            let branches = list(b, "branches")
            if !facts.isEmpty && facts.allSatisfy({ f in branches.contains { Ontology.under(f.relation, $0) } }) {
                lines.append(b.text)
            }
        default:
            break
        }
        return lines
    }

    /// Weighs links (breakers.md 4): strength, confidence, lines for and against. Links a breaker
    /// vetoes, or with confidence under 0.25, are left out.
    public static func judge(_ links: [Link], _ c: Patterns.Context, _ e: Evidence) -> [Link] {
        var kept: [Link] = []
        for link in links {
            if let w = weigh(link, c, e), !w.veto, w.link.confidence >= 0.25 { kept.append(w.link) }
        }
        return kept
    }

    /// One link weighed (breakers.md 4): the link with its strength, confidence and lines for and
    /// against, and whether a breaker vetoed it; nil when none of its facts is known.
    public static func weigh(_ link: Link, _ c: Patterns.Context, _ e: Evidence) -> (link: Link, veto: Bool)? {
        do {
            let facts = link.facts.compactMap { e.byId[$0] }
            if facts.isEmpty { return nil }
            var support: [String] = []
            var against: [String] = []
            var weakest = Double.greatestFiniteMagnitude
            for f in facts {
                var s = f.status == "record" ? 2.0 : f.status == "accepted" ? 1.5 : 0.5
                let others = distinct(e.sameAs(f).filter { $0.source != f.source && $0.modality != "not" }.map(\.source)).count
                if others > 0 {
                    s += 0.5
                    support.append("\(f.sentence): also in \(others) other source\(others == 1 ? "" : "s")")
                }
                weakest = min(weakest, s)
            }
            let sources = distinct(facts.map(\.source)).count
            var x = weakest + min(0.75, 0.25 * Double(sources - 1))
            if sources >= 2 { support.append("\(sources) independent sources") }
            var accepted = 0, dismissed = 0
            if !link.pattern.isEmpty {
                for r in e.rulings where DotnetText.ordinalEquals(r.pattern, link.pattern) {
                    if r.status == "accepted" { accepted += 1 } else { dismissed += 1 }
                }
            }
            var record: String? = nil
            if accepted + dismissed > 0 {
                let adjust = 0.5 * Foundation.log((1.0 + Double(accepted)) / (1.0 + Double(dismissed)))
                x += adjust
                if adjust > 0 {
                    support.append("Editors accepted \(accepted) of \(accepted + dismissed) links like this")
                } else if adjust < 0 {
                    record = "ruling.record\tEditors dismissed \(dismissed) of \(accepted + dismissed) links like this"
                }
            }
            var veto = false
            for b in c.breakerSet {
                let lines = Breakers.lines(b, link, facts, c, e)
                if lines.isEmpty { continue }
                for l in lines { against.append(b.id + "\t" + l) }
                if b.veto {
                    veto = true
                    continue
                }
                let right = e.rulings.filter { $0.status == "dismissed" && has($0.against, b.id) }.count
                let wrong = e.rulings.filter { $0.status == "accepted" && has($0.against, b.id) }.count
                let factor = Swift.min(2, Swift.max(0.5, (1.0 + Double(right)) / (1.0 + Double(wrong))))
                var weight = b.weight
                if b.id == "ruling.reason" && e.rulings.contains(where: { r in
                    r.status == "dismissed" && has(list(b, "stronger"), r.reason)
                        && parties(facts).filter { partiesOf(r.facts, e).contains($0.id) }.count >= 2
                }) {
                    weight *= 2
                }
                x -= weight * factor
            }
            if let record { against.append(record) }
            let confidence = roundNet(1 / (1 + Foundation.exp(-x)), 3)
            var l = link
            l.strength = roundNet(Swift.min(1, link.score), 3)
            l.confidence = confidence
            l.score = roundNet(link.score * confidence, 3)
            l.support = support.joined(separator: "\n")
            l.against = against.joined(separator: "\n")
            return (l, veto)
        }
    }
}
