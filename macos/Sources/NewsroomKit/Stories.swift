// From connections to stories (shared/spec/stories.md; windows/Newsroom/Stories.cs): a case's
// links that share parties and fit in time are grouped into hypotheses. Each says what it rests
// on, what argues against it (the innocent account and any rival), what would settle it, and what
// a sceptic doubts.
import Foundation

public enum Stories {
    public struct Member: Sendable, Equatable {
        public let party: Int64
        public let name: String
        public let kind: String
        public let links: Int
    }

    public struct Step: Sendable, Equatable {
        public let link: Int64
        public let question: String
        public let tool: String
        public let argument: String
    }

    public struct Row: Sendable, Equatable {
        public let fact: Int64
        public let guilty: String
        public let innocent: String
        public let rival: String
    }

    public struct Hypothesis: Sendable {
        public let key: String
        public let account: String
        public let score: Double
        public let cast: [Member]
        public let links: [Link]
        public let timeline: [Fact]
        public let money: [Int64]
        public let motive: [Int64]
        public let means: [Int64]
        public let opportunity: [Int64]
        public let innocent: [String]
        public let rival: [String]
        public let matrix: [Row]
        public let settle: [Step]
    }

    public struct Doubt: Sendable, Equatable {
        public let text: String
        public let question: String
        public let tool: String
        public let argument: String

        public init(_ text: String, _ question: String, _ tool: String, _ argument: String) {
            self.text = text
            self.question = question
            self.tool = tool
            self.argument = argument
        }
    }

    /// Links further apart than this many years do not belong to one account.
    public static let years = 5

    /// At most this many hypotheses for a case, and this many steps for each.
    public static let most = 5
    public static let steps = 6

    static let settleFile: JSONValue = (try? Shared.json("stories/settle.json")) ?? .null

    static let innocentGroups = ["alt.", "norm."]

    static func parties(_ f: Fact) -> [Int64] { f.object > 0 ? [f.subject, f.object] : [f.subject] }

    static func year(_ f: Fact) -> Int? { Connections.when(f.date)?.year }

    /// The case's hypotheses (stories.md 2): links joined when they share a party and fit in time,
    /// groups of at least two links, best first.
    public static func build(_ links: [Link], _ facts: [Int64: Fact], _ c: Patterns.Context) -> [Hypothesis] {
        let usable: [(link: Link, facts: [Fact])] = links.map { l in (l, l.facts.compactMap { facts[$0] }) }.filter { !$0.facts.isEmpty }
        let n = usable.count
        var parent = Array(0..<n)
        func root(_ i: Int) -> Int {
            var r = i
            while parent[r] != r { r = parent[r] }
            var j = i
            while parent[j] != r {
                let next = parent[j]
                parent[j] = r
                j = next
            }
            return r
        }
        let partySets = usable.map { Set($0.facts.flatMap(parties)) }
        let yearLists = usable.map { $0.facts.compactMap(year) }
        for i in 0..<n {
            for j in (i + 1)..<n {
                if partySets[i].isDisjoint(with: partySets[j]) { continue }
                let (yi, yj) = (yearLists[i], yearLists[j])
                if !yi.isEmpty && !yj.isEmpty && max(yi.min()!, yj.min()!) - min(yi.max()!, yj.max()!) > years { continue }
                let (a, b) = (root(i), root(j))
                if a != b { parent[max(a, b)] = min(a, b) }
            }
        }
        var groups: [[Int]] = []
        var at: [Int: Int] = [:]
        for i in 0..<n {
            let r = root(i)
            if let g = at[r] {
                groups[g].append(i)
            } else {
                at[r] = groups.count
                groups.append([i])
            }
        }
        // A group needs two links and two parties; of hypotheses with the same key, the best is kept.
        let built = groups.filter { g in g.count >= 2 && g.reduce(into: Set<Int64>()) { $0.formUnion(partySets[$1]) }.count >= 2 }
            .map { make($0.map { usable[$0] }, c) }
        let ordered = built.enumerated().sorted { x, y in
            if x.element.score != y.element.score { return x.element.score > y.element.score }
            if !DotnetText.ordinalEquals(x.element.key, y.element.key) { return DotnetText.ordinalLess(x.element.key, y.element.key) }
            return x.offset < y.offset
        }.map(\.element)
        var keys = Set<String>()
        return Array(ordered.filter { keys.insert($0.key).inserted }.prefix(most))
    }

    static func make(_ group: [(link: Link, facts: [Fact])], _ c: Patterns.Context) -> Hypothesis {
        let names = c.graph.names
        // The cast: each party with how many links it is in, most first, then first appearance.
        var order: [Int64] = []
        var count: [Int64: Int] = [:]
        for (_, fs) in group {
            var once = Set<Int64>()
            for p in fs.flatMap(parties) where once.insert(p).inserted {
                if count[p] == nil { order.append(p) }
                count[p, default: 0] += 1
            }
        }
        let cast = order.enumerated().sorted { x, y in
            let (a, b) = (count[x.element]!, count[y.element]!)
            return a != b ? a > b : x.offset < y.offset
        }.map { Member(party: $0.element, name: names[$0.element] ?? "", kind: c.kind($0.element), links: count[$0.element]!) }
        let key = "h:" + cast.prefix(2).map(\.party).sorted().map(String.init).joined(separator: ",")

        // The timeline: every fact once, dated ones by date, then the undated, each by id.
        var seenFacts = Set<Int64>()
        var all: [Fact] = []
        for (_, fs) in group { for f in fs where seenFacts.insert(f.id).inserted { all.append(f) } }
        let dated = all.compactMap { f in Connections.when(f.date).map { (f, $0) } }.sorted { x, y in
            if x.1.year != y.1.year { return x.1.year < y.1.year }
            if x.1.month != y.1.month { return x.1.month < y.1.month }
            if x.1.day != y.1.day { return x.1.day < y.1.day }
            return x.0.id < y.0.id
        }.map(\.0)
        let timeline = dated + all.filter { Connections.when($0.date) == nil }.sorted { $0.id < $1.id }
        func of(_ families: [String]) -> [Int64] { timeline.filter { families.contains(Ontology.top($0.relation)) }.map(\.id) }

        var sum = 0.0
        for x in group { sum += x.link.score }
        let score = roundNet(sum, 3)
        let ys = timeline.compactMap(year)
        let span: String
        if let lo = ys.min(), let hi = ys.max() {
            span = lo == hi ? "\(lo)" : "\(lo)\u{2013}\(hi)"
        } else {
            span = "undated"
        }
        let strongest = group.map(\.link).enumerated().sorted { x, y in
            if x.element.score != y.element.score { return x.element.score > y.element.score }
            if !DotnetText.ordinalEquals(x.element.signature, y.element.signature) {
                return DotnetText.ordinalLess(x.element.signature, y.element.signature)
            }
            return x.offset < y.offset
        }[0].element
        let account = "\(cast[0].name) and \(cast[1].name): \(group.count) connections, \(span). Strongest: \(strongest.title)"

        // The innocent account: what the breakers that look for innocent explanations said.
        var innocent: [String] = []
        var explained = Set<Int64>()
        for (link, fs) in group {
            for line in DotnetText.split(link.against, "\n") where !line.isEmpty {
                let u = Array(line.utf16)
                guard let tab = u.firstIndex(of: 0x09), innocentGroups.contains(where: { DotnetText.startsWithOrdinal(line, $0) }) else { continue }
                let text = DotnetText.string(u[(tab + 1)...])
                if !innocent.contains(where: { DotnetText.ordinalEquals($0, text) }) { innocent.append(text) }
                for f in fs { explained.insert(f.id) }
            }
        }

        // The rival: others the same party favoured about the same time.
        let castIds = Set(cast.map(\.party))
        var rivalFacts = Set<Int64>()
        var rival: [String] = []
        for f in timeline where f.object > 0 && Ontology.top(f.relation) == "favor" {
            var others: [String] = []
            for g in c.graph.around(f.subject)
            where g.subject == f.subject && g.object > 0 && !castIds.contains(g.object) && Ontology.top(g.relation) == "favor" {
                if let a = year(f), let b = year(g), abs(a - b) > 2 { continue }
                let name = names[g.object] ?? ""
                if !others.contains(where: { DotnetText.ordinalEquals($0, name) }) { others.append(name) }
            }
            if others.isEmpty { continue }
            others.sort(by: DotnetText.ordinalLess)
            rivalFacts.insert(f.id)
            let more = others.count > 3 ? " and \(others.count - 3) more" : ""
            let line = "\(f.subjectName) also favoured \(others.prefix(3).joined(separator: ", "))\(more): someone else may have gained."
            if !rival.contains(where: { DotnetText.ordinalEquals($0, line) }) { rival.append(line) }
        }

        // Analysis of competing hypotheses: each fact for, against or neutral in each account.
        let matrix = timeline.map { f in
            Row(fact: f.id, guilty: "for",
                innocent: explained.contains(f.id) ? "for" : (f.status == "record" || f.status == "accepted") ? "against" : "neutral",
                rival: rivalFacts.contains(f.id) ? "for" : "neutral")
        }

        var chosen: [Step] = []
        var seen = Set<String>()
        let byScore = group.enumerated().sorted { x, y in
            if x.element.link.score != y.element.link.score { return x.element.link.score > y.element.link.score }
            if !DotnetText.ordinalEquals(x.element.link.signature, y.element.link.signature) {
                return DotnetText.ordinalLess(x.element.link.signature, y.element.link.signature)
            }
            return x.offset < y.offset
        }.map(\.element)
        for (link, fs) in byScore {
            for s in settle(link, fs) where chosen.count < steps {
                if seen.insert(s.tool + "\n" + DotnetText.lowerInvariant(Desk.followUpArgument(s.tool, s.argument))).inserted { chosen.append(s) }
            }
        }

        return Hypothesis(key: key, account: account, score: score, cast: cast, links: group.map(\.link), timeline: timeline,
                          money: of(["money"]), motive: of(["favor", "politics"]), means: of(["office", "governance", "regulation"]),
                          opportunity: of(["kinship", "social", "employment", "membership", "ownership", "contact"]),
                          innocent: innocent, rival: rival, matrix: matrix, settle: chosen)
    }

    static let slot = Rx(#"\{f(\d+)\.(subject|phrase|target|year)\}"#)

    /// A step template filled with the facts given, every run of whitespace one space, trimmed.
    static func fill(_ template: String, _ facts: [Fact]) -> String {
        let filled = slot.replace(template) { m in
            guard let n = Int(m.group(1)), n >= 1, n <= facts.count else { return "" }
            let f = facts[n - 1]
            switch m.group(2) {
            case "subject": return f.subjectName
            case "phrase": return Facts.phrase(f.relation)
            case "target": return f.target
            default: return year(f).map(String.init) ?? ""
            }
        }
        return DotnetText.trim(Harvest.spaced(filled))
    }

    static func fromTemplates(_ list: JSONValue?, _ link: Int64, _ facts: [Fact]) -> [Step] {
        (list?.array ?? []).map { t in
            Step(link: link, question: fill(t["ask"]?.text ?? "", facts), tool: t["tool"]?.text ?? "", argument: fill(t["argument"]?.text ?? "", facts))
        }
    }

    /// The steps that would settle a link (stories.md 5): its pattern's, then each fact's family's.
    public static func settle(_ link: Link, _ facts: [Fact]) -> [Step] {
        var out = fromTemplates(settleFile["patterns"]?[link.pattern], link.id, facts)
        for f in facts {
            let family = settleFile["families"]?[Ontology.top(f.relation)]
            out += fromTemplates(family ?? settleFile["default"], link.id, [f])
        }
        return out
    }

    /// A hypothesis for the drafting desk (stories.md 7): its account, cited facts and what argues against it.
    public static func brief(_ h: Hypothesis, _ titles: [Int64: String]) -> String {
        var lines = ["Account: " + h.account, "Facts:"]
        lines += h.timeline.map { "- \($0.sentence) [\(titles[$0.source] ?? "source \($0.source)")]" }
        lines.append("Against:")
        lines += (h.innocent + h.rival).map { "- " + $0 }
        if h.innocent.isEmpty && h.rival.isEmpty { lines.append("- Nothing on record argues against it yet; say what is not known.") }
        return lines.joined(separator: "\n")
    }

    /// A member's text when it is a JSON string, else "".
    static func text(_ n: JSONValue, _ key: String) -> String {
        guard n.members != nil else { return "" }
        return n[key]?.string ?? ""
    }

    /// The sceptic's doubts (stories.md 4): at most 5, each with a question to settle it.
    public static func doubts(_ answer: String) -> [Doubt] {
        guard let root = try? DotnetJSON.parse(answer), root.members != nil, let list = root["Doubts"]?.array else { return [] }
        var out: [Doubt] = []
        for n in list {
            let t = Harvest.clean(text(n, "Doubt"), 200)
            let question = Harvest.clean(text(n, "Question"), 200)
            if t.isEmpty || question.isEmpty || out.contains(where: { DotnetText.ordinalEquals($0.text, t) }) { continue }
            let tool = DotnetText.lowerInvariant(Harvest.clean(text(n, "Tool"), 20))
            out.append(Doubt(t, question, Lenses.tools.contains { DotnetText.ordinalEquals($0, tool) } ? tool : "web",
                             Harvest.clean(text(n, "Argument"), 120)))
            if out.count == 5 { break }
        }
        return out
    }

    /// Asks the sceptic what would make a hypothesis wrong (stories.md 4).
    public static func ask(_ models: any ChatModel, _ h: Hypothesis) async throws -> [Doubt] {
        let facts = h.timeline.map { "- " + $0.sentence }.joined(separator: "\n")
        let against = (h.innocent + h.rival).map { "- " + $0 }.joined(separator: "\n")
        var prompt = try Prompts.text("sceptic-ask.txt")
        prompt = DotnetText.replace(prompt, "{{account}}", h.account)
        prompt = DotnetText.replace(prompt, "{{facts}}", facts)
        prompt = DotnetText.replace(prompt, "{{against}}", against.isEmpty ? "- (none on record)" : against)
        let answer = try await models.chat(system: try Prompts.text("sceptic-system.txt"), prompt: prompt,
                                           schema: try Prompts.text("sceptic-schema.json"), maxTokens: 1500)
        return doubts(answer)
    }

    /// `value.ToString("0.###")`: the double to 15 significant digits, rounded half away from zero
    /// to at most 3 decimals, trailing zeros dropped.
    public static func upTo3(_ value: Double) -> String {
        if value == 0 || !value.isFinite { return "0" }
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
        var fraction = DotnetText.pad(n % 1000, 3)
        while fraction.hasSuffix("0") { fraction.removeLast() }
        return "\(sign)\(n / 1000)" + (fraction.isEmpty ? "" : "." + fraction)
    }
}

extension Desk {
    /// A case's hypotheses (stories.md 2), from its links that are not dismissed.
    public func hypotheses(_ caseId: Int64) throws -> [Stories.Hypothesis] {
        let links = try self.links(caseId)
        var facts: [Int64: Fact] = [:]
        for f in try factsByIds(links.flatMap(\.facts)) { facts[f.id] = f }
        let context = Connections.context(try Connections.usable(self), try caseSources(caseId), [], [:], [:], self)
        var fine: [Int64: String] = [:]
        context.fine = { id in
            if let k = fine[id] { return k }
            let k = (try? self.fine(id)) ?? ""
            fine[id] = k
            return k
        }
        return Stories.build(links, facts, context)
    }

    /// Adds a hypothesis's settle steps as follow-ups, each with its link (stories.md 5). Returns how many were added.
    @discardableResult
    public func addSettle(_ caseId: Int64, _ key: String) throws -> Int {
        guard let h = try hypotheses(caseId).first(where: { $0.key == key }) else { return 0 }
        let before = try followUps(caseId).count
        for s in h.settle { try addFollowUp(caseId, s.link, s.question, s.tool, s.argument) }
        return try followUps(caseId).count - before
    }

    /// Keeps the sceptic's doubts about a hypothesis as follow-ups with no link, once per hypothesis (stories.md 4).
    @discardableResult
    public func addDoubts(_ caseId: Int64, _ key: String, _ doubts: [Stories.Doubt]) throws -> Int {
        let before = try followUps(caseId).count
        for d in doubts { try addFollowUp(caseId, 0, d.question, d.tool, d.argument) }
        try exec("INSERT INTO hypotheses(case_id,key,doubted) VALUES($p0,$p1,1) ON CONFLICT(case_id,key) DO UPDATE SET doubted=1", caseId, key)
        return try followUps(caseId).count - before
    }

    /// Whether the sceptic has been asked about a hypothesis.
    public func doubted(_ caseId: Int64, _ key: String) throws -> Bool {
        try !read("SELECT 1 FROM hypotheses WHERE case_id=$p0 AND key=$p1 AND doubted=1", caseId, key) { _ in 1 }.isEmpty
    }

    /// Whether an editor watches a hypothesis.
    public func watched(_ caseId: Int64, _ key: String) throws -> Bool {
        try !read("SELECT 1 FROM hypotheses WHERE case_id=$p0 AND key=$p1 AND watched=1", caseId, key) { _ in 1 }.isEmpty
    }

    /// Asks the sceptic about the case's hypotheses not yet doubted, at most 3 (stories.md 4). Returns follow-ups added.
    @discardableResult
    public func doubt(_ caseId: Int64, _ models: any ChatModel) async throws -> Int {
        var added = 0
        var asked = 0
        for h in try hypotheses(caseId) where asked < 3 {
            if try doubted(caseId, h.key) { continue }
            asked += 1
            added += try addDoubts(caseId, h.key, try await Stories.ask(models, h))
        }
        return added
    }

    /// Watches a hypothesis (stories.md 6): its score now is the mark later changes are told against.
    public func watchHypothesis(_ caseId: Int64, _ key: String) throws {
        let score = try hypotheses(caseId).first { $0.key == key }?.score ?? 0
        try exec("INSERT INTO hypotheses(case_id,key,watched,score) VALUES($p0,$p1,1,$p2) ON CONFLICT(case_id,key) DO UPDATE SET watched=1,score=excluded.score",
                 caseId, key, score)
    }

    public func unwatchHypothesis(_ caseId: Int64, _ key: String) throws {
        try exec("UPDATE hypotheses SET watched=0 WHERE case_id=$p0 AND key=$p1", caseId, key)
    }

    /// The watched hypotheses whose score changed since last told (stories.md 6), as `stronger` or
    /// `weaker`, each with the score before and after; the new score is kept.
    public func rewatch(_ caseId: Int64) throws -> [(key: String, change: String, before: Double, after: Double)] {
        var now: [String: Double] = [:]
        for h in try hypotheses(caseId) where now[h.key] == nil { now[h.key] = h.score }
        var changes: [(key: String, change: String, before: Double, after: Double)] = []
        let watched = try read("SELECT key,score FROM hypotheses WHERE case_id=$p0 AND watched=1 ORDER BY id", caseId) { ($0.string(0), $0.double(1)) }
        for (key, before) in watched {
            let after = now[key] ?? 0
            if after == before { continue }
            changes.append((key, after > before ? "stronger" : "weaker", before, after))
            try exec("UPDATE hypotheses SET score=$p2 WHERE case_id=$p0 AND key=$p1", caseId, key, after)
        }
        return changes
    }
}
