// Predicted ties, learned patterns and the brainstorm (shared/spec/learn.md; windows/Newsroom/Learn.cs).
// A connection an editor accepts becomes a pattern that looks for its twin; ties the shape of the
// graph says are probably there become research steps; the model imagines connections freely, and
// only those facts on record bear out reach the board.
import Foundation

/// The newsroom's own judgement becomes patterns (learn.md 2).
public enum Learned {
    /// `[^a-z0-9]+` → `-` over the lower-case text, trimmed of `-`; `link` when empty.
    static func slug(_ from: String) -> String {
        var units: [UInt16] = []
        var inRun = false
        for u in DotnetText.lowerInvariant(from).utf16 {
            if (u >= 0x61 && u <= 0x7A) || (u >= 0x30 && u <= 0x39) {
                units.append(u)
                inRun = false
            } else if !inRun {
                units.append(0x2D)
                inRun = true
            }
        }
        let s = DotnetText.trim(DotnetText.string(units), "-")
        return s.isEmpty ? "link" : s
    }

    /// Where a link's pattern came from, for the reader (learn.md 2.1): what this newsroom
    /// learned or named, the public record, a pack by its name, or "" for the app's own library.
    public static func origin(_ pattern: String, _ packs: [Packs.Pack]) -> String {
        if DotnetText.startsWithOrdinal(pattern, "learned.") { return "Learned here" }
        if DotnetText.startsWithOrdinal(pattern, "named.") { return "Named here" }
        if DotnetText.startsWithOrdinal(pattern, "harvest.") { return "From the public record" }
        let units = Array(pattern.utf16)
        guard let dot = units.firstIndex(of: 0x2E), dot > 0 else { return "" }
        let id = DotnetText.string(units[..<dot])
        return packs.first { DotnetText.ordinalEquals($0.id, id) }?.name ?? ""
    }

    /// The pattern learned from an accepted link's facts, or nil when there are none. Its id is
    /// `learned.` and the link's pattern (or kind) made a slug; `taken` are ids in use.
    public static func pattern(_ link: Link, _ facts: [Fact], _ taken: Set<String>) -> JSONValue? {
        guard let p = Patterns.generalise("learned", facts), var members = p.members else { return nil }
        let s = slug(link.pattern.isEmpty ? link.kind : link.pattern)
        var id = "learned." + s
        var n = 2
        while taken.contains(id) {
            id = "learned.\(s)-\(n)"
            n += 1
        }
        func set(_ key: String, _ value: String) {
            if let i = members.firstIndex(where: { DotnetText.ordinalEquals($0.key, key) }) {
                members[i] = JSONMember(key, .string(value))
            } else {
                members.append(JSONMember(key, .string(value)))
            }
        }
        set("id", id)
        set("name", id)
        set("title", "Like a connection editors accepted: "
            + facts.indices.map { "{a\($0 + 1).subject} {a\($0 + 1).phrase} {a\($0 + 1).target}" }.joined(separator: "; "))
        set("why", "Editors accepted a connection of this shape before. Like every lead, it is a reason to look, not a finding.")
        return .object(members)
    }

    /// A pattern's shape: its slots and tests, which two learned patterns must not share.
    public static func shape(_ p: JSONValue) -> String {
        DotnetJSON.encode(p["match"] ?? .null) + "|" + DotnetJSON.encode(p["where"] ?? .null)
    }
}

/// The ties that are probably there (learn.md 3): two parties tied to the same others but not to
/// each other. A prediction is never a fact; it becomes a research step.
public enum Predict {
    public struct Tie: Sendable {
        public let a: Int64
        public let b: Int64
        public let common: [Int64]
        public let score: Double
        public var question: String
        public var argument: String
    }

    /// At most this many ties are predicted for a case.
    public static let most = 5

    /// Parties tied to more than this many others say little about who else is tied.
    public static let hub = 60

    static func predicts(_ kind: String) -> Bool { kind == "person" || kind == "organization" }

    private struct Near {
        let sorted: [Int64]
        let set: Set<Int64>
    }

    /// The case's predicted ties, best first (learn.md 3).
    public static func ties(_ c: Patterns.Context) -> [Tie] {
        let g = c.graph
        var near: [Int64: Near] = [:]
        func neighbours(_ p: Int64) -> Near {
            if let s = near[p] { return s }
            var set = Set<Int64>()
            for f in g.around(p) { set.insert(f.subject == p ? f.object : f.subject) }
            set.remove(p)
            let n = Near(sorted: set.sorted(), set: set)
            near[p] = n
            return n
        }
        var parties = OrderedIds()
        for f in c.inCase {
            parties.insert(f.subject)
            if f.object > 0 { parties.insert(f.object) }
        }
        var seen = Set<[Int64]>()
        var ties: [Tie] = []
        for a in parties.items {
            if !predicts(c.kind(a)) { continue }
            let mine = neighbours(a)
            var others = Set<Int64>()
            for n in mine.sorted where neighbours(n).sorted.count <= hub { others.formUnion(neighbours(n).set) }
            for b in others.sorted() {
                if b == a || mine.set.contains(b) || !predicts(c.kind(b)) || !seen.insert([min(a, b), max(a, b)]).inserted { continue }
                let theirs = neighbours(b).set
                let common = mine.sorted.filter { theirs.contains($0) && neighbours($0).sorted.count <= hub }
                if common.count < 2 { continue }
                var score = 0.0
                for n in common { score += 1.0 / Double(neighbours(n).sorted.count) }
                ties.append(Tie(a: a, b: b, common: common, score: roundNet(score, 3), question: "", argument: ""))
            }
        }
        func name(_ p: Int64) -> String { g.names[p] ?? "" }
        // A stable sort: score high first, then a's name, then b's, ordinal.
        let ordered = ties.enumerated().sorted { x, y in
            let (s, t) = (x.element, y.element)
            if s.score != t.score { return s.score > t.score }
            let (sa, ta) = (name(s.a), name(t.a))
            if !DotnetText.ordinalEquals(sa, ta) { return DotnetText.ordinalLess(sa, ta) }
            let (sb, tb) = (name(s.b), name(t.b))
            if !DotnetText.ordinalEquals(sb, tb) { return DotnetText.ordinalLess(sb, tb) }
            return x.offset < y.offset
        }.map(\.element)
        return ordered.prefix(most).map { t in
            var tie = t
            tie.question = question(t, c)
            tie.argument = name(t.a) + " " + name(t.b)
            return tie
        }
    }

    static func question(_ t: Tie, _ c: Patterns.Context) -> String {
        let g = c.graph
        let common = Set(t.common)
        var years: [Int] = []
        for end in [t.a, t.b] {
            for f in g.around(end) where common.contains(f.subject == end ? f.object : f.subject) {
                if let w = Connections.when(f.date) { years.append(w.year) }
            }
        }
        var span = ""
        if let lo = years.min(), let hi = years.max() {
            span = lo == hi ? " (\(lo))" : " (\(lo)\u{2013}\(hi))"
        }
        let names = t.common.map { g.names[$0] ?? "" }.sorted(by: DotnetText.ordinalLess)
        let list = names.count <= 3
            ? names.prefix(names.count - 1).joined(separator: ", ") + " and " + names[names.count - 1]
            : names.prefix(3).joined(separator: ", ") + " and \(names.count - 3) more"
        return "Is there a tie between \(g.names[t.a] ?? "") and \(g.names[t.b] ?? "")\(span)? Both are tied to \(list)."
    }
}

/// The model brainstorms connections freely (learn.md 4); nothing it says reaches the board
/// unless facts on record bear every act of it out. The rest become research steps.
public enum Brainstorm {
    public struct Act: Sendable, Equatable {
        public let subject: String
        public let relation: String
        public let object: String

        public init(_ subject: String, _ relation: String, _ object: String) {
            self.subject = subject
            self.relation = relation
            self.object = object
        }
    }

    public struct Idea: Sendable, Equatable {
        public let text: String
        public let acts: [Act]
        public let question: String
        public let tool: String
        public let argument: String

        public init(_ text: String, _ acts: [Act], _ question: String, _ tool: String, _ argument: String) {
            self.text = text
            self.acts = acts
            self.question = question
            self.tool = tool
            self.argument = argument
        }
    }

    /// At most this many ideas are kept from one answer, and this many links shown.
    public static let most = 8
    public static let shown = 5

    /// A member's text when it is a JSON string, else "".
    static func text(_ n: JSONValue?, _ key: String) -> String {
        guard let n, n.members != nil else { return "" }
        return n[key]?.string ?? ""
    }

    /// The ideas in the model's answer (learn.md 4.1).
    public static func read(_ answer: String) -> [Idea] {
        guard let root = try? DotnetJSON.parse(answer), root.members != nil, let list = root["Ideas"]?.array else { return [] }
        var ideas: [Idea] = []
        for n in list {
            if n.members == nil { continue }
            let t = Harvest.clean(text(n, "Idea"), 200)
            if t.isEmpty || ideas.contains(where: { DotnetText.ordinalEquals($0.text, t) }) { continue }
            var acts: [Act] = []
            for a in n["Acts"]?.array ?? [] {
                let act = Act(Harvest.clean(text(a, "Subject"), 120), Harvest.clean(text(a, "Relation"), 80), Harvest.clean(text(a, "Object"), 120))
                if !act.subject.isEmpty && !act.relation.isEmpty && !act.object.isEmpty && acts.count < 4 { acts.append(act) }
            }
            let look = n["Look"]
            let tool = DotnetText.lowerInvariant(Harvest.clean(text(look, "Tool"), 20))
            ideas.append(Idea(t, acts, Harvest.clean(text(look, "Question"), 200),
                              Lenses.tools.contains { DotnetText.ordinalEquals($0, tool) } ? tool : "web",
                              Harvest.clean(text(look, "Argument"), 120)))
            if ideas.count == most { break }
        }
        return ideas
    }

    /// The facts that bear an idea out, one per act, or nil (learn.md 4.2).
    public static func proof(_ idea: Idea, _ c: Patterns.Context) -> [Fact]? {
        if idea.acts.isEmpty { return nil }
        var used: [Fact] = []
        var usedIds = Set<Int64>()
        for act in idea.acts {
            let relation = Ontology.map(act.relation, "")
            if relation == "other" { return nil }
            let s = Units(Harvest.partyName(act.subject)), o = Units(Harvest.partyName(act.object))
            var found: Fact?
            for f in c.graph.facts {
                if f.object == 0 || (usedIds.contains(f.id) && used.contains(f)) || !Ontology.under(f.relation, relation) { continue }
                let fs = Units(Harvest.partyName(f.subjectName)), fo = Units(Harvest.partyName(f.objectName))
                if ((fs == s && fo == o) || (fs == o && fo == s)) && (found == nil || f.id < found!.id) { found = f }
            }
            guard let found else { return nil }
            used.append(found)
            usedIds.insert(found.id)
        }
        return used.contains { c.caseSources.contains($0.source) } ? used : nil
    }

    /// The ideas facts bear out, as links weighed like any other (learn.md 4.2).
    public static func links(_ ideas: [Idea], _ c: Patterns.Context) -> [Link] {
        var links: [Link] = []
        for idea in ideas {
            guard let facts = proof(idea, c) else { continue }
            let ids = facts.map(\.id)
            let signature = "brainstorm:" + ids.sorted().map(String.init).joined(separator: ",")
            if links.contains(where: { $0.signature == signature }) { continue }
            links.append(Link(id: 0, caseId: 0, kind: "brainstorm", signature: signature, title: "Imagined, then found on the record: " + idea.text,
                              detail: facts.map(\.sentence).joined(separator: "\n"), facts: ids, score: 0.5, status: "new", created: "",
                              pattern: "brainstorm"))
        }
        var kept = links
        if let e = c.evidence { kept = Breakers.judge(kept, c, e) }
        return Array(kept.enumerated().sorted { x, y in
            if x.element.score != y.element.score { return x.element.score > y.element.score }
            if !DotnetText.ordinalEquals(x.element.signature, y.element.signature) {
                return DotnetText.ordinalLess(x.element.signature, y.element.signature)
            }
            return x.offset < y.offset
        }.map(\.element).prefix(shown))
    }

    /// What the model is shown of a case: its facts, then those touching its parties, at most 60.
    public static func lines(_ c: Patterns.Context) -> String {
        var facts = c.inCase
        for f in c.graph.facts where !facts.contains(f) && (c.actors.contains(f.subject) || (f.object > 0 && c.actors.contains(f.object))) {
            facts.append(f)
        }
        // The sentence already carries the fact's date and modality.
        return facts.prefix(60).map { "- " + $0.sentence }.joined(separator: "\n")
    }

    /// Asks the model to brainstorm about a case (learn.md 4.3).
    public static func ask(_ models: any ChatModel, _ title: String, _ c: Patterns.Context) async throws -> [Idea] {
        var prompt = try Prompts.text("brainstorm-ask.txt")
        prompt = DotnetText.replace(prompt, "{{title}}", title)
        prompt = DotnetText.replace(prompt, "{{facts}}", lines(c))
        let answer = try await models.chat(system: try Prompts.text("brainstorm-system.txt"), prompt: prompt,
                                           schema: try Prompts.text("brainstorm-schema.json"), maxTokens: 2000)
        return read(answer)
    }

    /// An idea as stored: compact, with the default encoder (json-encoding.md).
    public static func toJson(_ i: Idea) -> String {
        DotnetJSON.encode(JSONValue.obj(
            ("Text", .string(i.text)),
            ("Acts", .array(i.acts.map { JSONValue.obj(("Subject", .string($0.subject)), ("Relation", .string($0.relation)), ("Object", .string($0.object))) })),
            ("Question", .string(i.question)), ("Tool", .string(i.tool)), ("Argument", .string(i.argument))
        ))
    }

    /// An idea from its stored JSON. Throws when it is not JSON.
    public static func fromJson(_ s: String) throws -> Idea {
        let n = try DotnetJSON.parse(s)
        func str(_ v: JSONValue?, _ key: String) -> String { v?[key]?.string ?? "" }
        return Idea(str(n, "Text"), (n["Acts"]?.array ?? []).map { Act(str($0, "Subject"), str($0, "Relation"), str($0, "Object")) },
                    str(n, "Question"), str(n, "Tool"), str(n, "Argument"))
    }
}

extension Desk {
    /// The patterns learned from accepted links, oldest first (learn.md 2).
    public func learnedPatterns() throws -> [JSONValue] {
        try read("SELECT pattern FROM learned_patterns ORDER BY id") { try DotnetJSON.parse($0.string(0)) }
    }

    /// Learns from an accepted link (learn.md 2): its facts generalised into a pattern, unless one
    /// of the same shape was learned before. Returns the pattern's id, or "".
    @discardableResult
    public func learn(_ linkId: Int64) throws -> String {
        guard let link = try linkById(linkId), link.status == "accepted" else { return "" }
        // The sample teaches nothing (guide.md 4).
        if try isSample(link.caseId) { return "" }
        var byId: [Int64: Fact] = [:]
        for f in try factsByIds(link.facts) { byId[f.id] = f }
        let facts = link.facts.compactMap { byId[$0] }
        let inCase = Set(try caseSources(link.caseId))
        let ordered = facts.filter { inCase.contains($0.source) } + facts.filter { !inCase.contains($0.source) }
        let taken = Set(try read("SELECT name FROM learned_patterns") { $0.string(0) })
        guard let pattern = Learned.pattern(link, ordered, taken) else { return "" }
        let shape = Learned.shape(pattern)
        if try !read("SELECT 1 FROM learned_patterns WHERE shape=$p0", shape, map: { _ in 1 }).isEmpty { return "" }
        try exec("INSERT INTO learned_patterns(name,shape,pattern,link) VALUES($p0,$p1,$p2,$p3)",
                 pattern["name"]?.text ?? "", shape, DotnetJSON.encode(pattern), linkId)
        return pattern["id"]?.text ?? ""
    }

    /// The links of a case an editor accepted or dismissed.
    public func ruledLinks(_ caseId: Int64) throws -> [Link] {
        try read("SELECT \(Desk.linkColumns) FROM links WHERE case_id=$p0 AND status IN ('accepted','dismissed') ORDER BY id", caseId, map: Desk.readLink)
    }

    /// A case's context for prediction and brainstorming: confidential sources left out.
    func caseContext(_ caseId: Int64) throws -> Patterns.Context {
        let secret = try confidential()
        let sources = try caseSources(caseId).filter { !secret.contains($0) }
        let usable = try Connections.usable(self).filter { !secret.contains($0.source) }
        let context = Connections.context(usable, sources, [], [:], [:], self)
        var fine: [Int64: String] = [:]
        context.fine = { id in
            if let k = fine[id] { return k }
            let k = (try? self.fine(id)) ?? ""
            fine[id] = k
            return k
        }
        return context
    }

    /// Adds the case's predicted ties as follow-ups with no link (learn.md 3). Returns how many were added.
    @discardableResult
    public func predictTies(_ caseId: Int64) throws -> Int {
        let before = try followUps(caseId).count
        for t in Predict.ties(try caseContext(caseId)) { try addFollowUp(caseId, 0, t.question, "web", t.argument) }
        return try followUps(caseId).count - before
    }

    /// A case's brainstormed ideas, oldest first.
    public func ideas(_ caseId: Int64) throws -> [Brainstorm.Idea] {
        try read("SELECT idea FROM ideas WHERE case_id=$p0 ORDER BY id", caseId) { try Brainstorm.fromJson($0.string(0)) }
    }

    /// Keeps a case's new ideas (learn.md 4.3); each one facts do not yet bear out becomes a
    /// follow-up with no link. Returns how many follow-ups were added.
    @discardableResult
    public func addIdeas(_ caseId: Int64, _ ideas: [Brainstorm.Idea]) throws -> Int {
        var known = Set(try self.ideas(caseId).map { Units($0.text) })
        let context = try caseContext(caseId)
        let before = try followUps(caseId).count
        for idea in ideas {
            if !known.insert(Units(idea.text)).inserted { continue }
            try exec("INSERT INTO ideas(case_id,idea) VALUES($p0,$p1)", caseId, Brainstorm.toJson(idea))
            if Brainstorm.proof(idea, context) == nil && !idea.question.isEmpty {
                try addFollowUp(caseId, 0, idea.question, idea.tool, idea.argument)
            }
        }
        return try followUps(caseId).count - before
    }

    /// Asks the model to brainstorm about a case and keeps its ideas (learn.md 4.3).
    @discardableResult
    public func brainstormCase(_ caseId: Int64, _ models: any ChatModel) async throws -> Int {
        let title = try cases().first { $0.id == caseId }?.draft.title ?? ""
        return try addIdeas(caseId, try await Brainstorm.ask(models, title, try caseContext(caseId)))
    }
}
