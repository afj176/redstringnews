// Facts: relations, checking a model's facts against their source, and storing them
// (windows/Newsroom/Facts.cs). Asking a model for facts (`Facts.Read` / `Facts.Extract`) uses
// the shared prompts (facts-system.txt, facts-extract.txt, facts-schema.json) and is in an
// extension of `Facts` below.
import Foundation

/// A fact read straight from a structured record, with the record line that states it.
public struct RecordFact: Sendable, Equatable {
    public let subject: String
    public let subjectKind: String
    public let relation: String
    public let object: String
    public let objectKind: String
    public let date: String
    public let line: String

    public init(subject: String, subjectKind: String, relation: String, object: String, objectKind: String, date: String, line: String) {
        self.subject = subject
        self.subjectKind = subjectKind
        self.relation = relation
        self.object = object
        self.objectKind = objectKind
        self.date = date
        self.line = line
    }
}

/// Reads sources for facts: who did what to whom, and when. Every fact keeps the exact words
/// of its source, held to the same word-for-word standard as a draft's claims.
public enum Facts {
    /// The relations a fact can state, with how each reads in a sentence and the family today's
    /// connection finder groups it in: the whole relation tree of shared/ontology/relations.json.
    public static var relations: [(key: String, phrase: String, family: String)] {
        Ontology.relations.map { ($0.key, $0.phrase, $0.family) }
    }

    /// The relations an editor picks from when adding or correcting a fact: the 30 everyday ones,
    /// in this order. A fact's own relation is added when it is not among them.
    public static let common = [
        "works_for", "leads", "member_of", "appointed", "owns", "founded", "related_to", "associate_of",
        "paid", "funded", "donated_to", "lobbied", "contracted_with", "approved", "decided", "regulates",
        "investigated", "sued", "charged", "warned", "knew_of", "denied", "said", "met_with",
        "communicated_with", "located_in", "part_of", "affected", "caused", "other",
    ]

    /// The picker's relations for a fact: Common, plus the fact's own when it is not among them.
    public static func picker(_ current: String = "") -> [(key: String, phrase: String, family: String)] {
        let extra = !current.isEmpty && !common.contains(current) && Ontology.get(current) != nil ? [current] : []
        return (common + extra).map { ($0, phrase($0), family($0)) }
    }

    public static func phrase(_ relation: String) -> String {
        Ontology.get(relation)?.phrase ?? relation.replacingOccurrences(of: "_", with: " ")
    }

    public static func family(_ relation: String) -> String {
        Ontology.get(relation)?.family ?? "other"
    }

    /// How sure the source is that a fact happened.
    public static let modalities = ["stated", "alleged", "disputed", "planned", "reported", "not"]

    static let kinds = ["person", "organization", "place", "thing", "event"]

    /// The version stamp of a source for `Desk.factsRead`: the first 24 upper-case hex digits
    /// of SHA-256 over UTF-8 `title + "\n" + body`.
    public static func digest(_ source: Article) -> String {
        DotnetText.prefix(DotnetText.hexUpper(SHA256Hasher.hash(Array((source.title + "\n" + source.body).utf8))), 24)
    }

    /// A fact as a model gave it, before any checking.
    public struct Found: Sendable, Equatable {
        public let subject: String
        public let subjectKind: String
        public let relation: String
        public let object: String
        public let objectKind: String
        public let date: String
        public let quote: String
        public let subjectType: String
        public let family: String
        public let objectType: String
        public let until: String
        public let amount: String
        public let role: String
        public let place: String
        public let modality: String

        public init(subject: String, subjectKind: String, relation: String, object: String, objectKind: String, date: String, quote: String,
                    subjectType: String = "", family: String = "", objectType: String = "", until: String = "", amount: String = "",
                    role: String = "", place: String = "", modality: String = "stated") {
            self.subject = subject
            self.subjectKind = subjectKind
            self.relation = relation
            self.object = object
            self.objectKind = objectKind
            self.date = date
            self.quote = quote
            self.subjectType = subjectType
            self.family = family
            self.objectType = objectType
            self.until = until
            self.amount = amount
            self.role = role
            self.place = place
            self.modality = modality
        }
    }

    /// The model's answer, or nothing when it is not valid JSON.
    public static func parse(_ json: String) -> [Found] {
        guard let root = try? DotnetJSON.parse(json) else { return [] }
        guard let facts = root["Facts"] else { return [] }
        guard let items = facts.array else { return [] }  // AsArray on a non-array throws in .NET (not a JsonException).
        return items.map { n in
            Found(subject: DotnetText.trim(n["Subject"]?.text ?? ""),
                  subjectKind: n["SubjectKind"]?.text ?? "thing",
                  relation: n["Relation"]?.text ?? "other",
                  object: DotnetText.trim(n["Object"]?.text ?? ""),
                  objectKind: n["ObjectKind"]?.text ?? "text",
                  date: DotnetText.trim(n["Date"]?.text ?? ""),
                  quote: DotnetText.trim(n["Quote"]?.text ?? ""),
                  subjectType: DotnetText.trim(n["SubjectType"]?.text ?? ""),
                  family: DotnetText.trim(n["Family"]?.text ?? ""),
                  objectType: DotnetText.trim(n["ObjectType"]?.text ?? ""),
                  until: DotnetText.trim(n["Until"]?.text ?? ""),
                  amount: DotnetText.trim(n["Amount"]?.text ?? ""),
                  role: DotnetText.trim(n["Role"]?.text ?? ""),
                  place: DotnetText.trim(n["Place"]?.text ?? ""),
                  modality: DotnetText.trim(n["Modality"]?.text ?? "stated"))
        }
    }

    /// Keeps the facts the source supports: both parties named in it, and a quotation that is
    /// in it word for word, or that closely matches one of its sentences (which then replaces it).
    @discardableResult
    public static func store(_ desk: Desk, _ source: Article, _ found: [Found]) throws -> Int {
        let whole = source.title + "\n" + source.body
        var added = 0
        try desk.batch {
            for f in found {
                let person = f.subjectKind == "person"
                if !present(f.subject, whole, person) || DotnetText.length(f.subject) < 2 { continue }
                let party = kinds.contains(f.objectKind)
                if party && !present(f.object, whole, f.objectKind == "person") { continue }
                if !party && f.object.isEmpty { continue }
                guard let quote = snap(f.quote, f.subject + " " + f.object, source) else { continue }
                // The passage the quotation comes from must name both parties: a sentence about
                // something else, however many words it shares, does not support the fact.
                let around = near(whole, quote)
                if !present(f.subject, around, person) || (party && !present(f.object, around, f.objectKind == "person")) { continue }
                let subject = try desk.resolve(f.subject, kinds.contains(f.subjectKind) ? f.subjectKind : "thing", source.id)
                let obj = party ? try desk.resolve(f.object, f.objectKind, source.id) : 0
                // A party does not pay, fund or lead itself; that is a misreading.
                if subject == 0 || obj == subject { continue }
                let relation = Ontology.map(f.relation, f.family)
                let detail = FactDetail(
                    phrase: cut(DotnetText.trim(f.relation), 80),
                    modality: modalities.contains(f.modality) ? f.modality : "stated",
                    amount: cut(f.amount, 60),
                    role: cut(f.role, 80),
                    place: cut(f.place, 90),
                    until: day(f.until))
                if try desk.addFact(subject, relation, obj, party ? "" : f.object, day(f.date), source.id, quote, "model", detail) > 0 {
                    added += 1
                }
                try desk.setFine(subject, Ontology.fine(veiled(f.subject, person) ? "person/unnamed" : f.subjectType, kinds.contains(f.subjectKind) ? f.subjectKind : "thing"))
                if party {
                    try desk.setFine(obj, Ontology.fine(veiled(f.object, f.objectKind == "person") ? "person/unnamed" : f.objectType, f.objectKind))
                }
            }
        }
        return added
    }

    /// Stores facts read from a structured record. The record's own line is the quotation.
    @discardableResult
    public static func store(_ desk: Desk, _ source: Article, _ found: [RecordFact]) throws -> Int {
        var added = 0
        try desk.batch {
            for f in found {
                if DotnetText.length(DotnetText.trim(f.subject)) < 2 || DotnetText.trim(f.object).isEmpty || !DotnetText.containsOrdinal(source.body, f.line) {
                    continue
                }
                let subject = try desk.resolve(f.subject, f.subjectKind, source.id)
                let party = kinds.contains(f.objectKind)
                let obj = party ? try desk.resolve(f.object, f.objectKind, source.id) : 0
                if try desk.addFact(subject, f.relation, obj, party ? "" : f.object, day(f.date), source.id, f.line, "record") > 0 {
                    added += 1
                }
            }
        }
        return added
    }

    /// Trimmed and cut to at most n characters.
    static func cut(_ s: String, _ n: Int) -> String {
        let t = DotnetText.trim(s)
        return DotnetText.length(t) > n ? DotnetText.trimEnd(DotnetText.prefix(t, n)) : t
    }

    static let dayRx = Rx(#"^(\d{4})(?:-(\d{2}))?(?:-(\d{2}))?"#)

    /// A date as YYYY, YYYY-MM or YYYY-MM-DD, or empty.
    public static func day(_ date: String?) -> String {
        guard let m = dayRx.firstMatch(date ?? ""), let y = Int(m.group(1)), y >= 1700, y <= 2100 else { return "" }
        return DotnetText.trimEnd(m.value, "-")
    }

    /// The quotation with the sentence or two before it, where a pronoun's subject is named.
    static func near(_ whole: String, _ quote: String) -> String {
        let at = DotnetText.indexOfIgnoreCase(whole, quote)
        if at < 0 { return quote }
        let start = max(0, at - 240)
        let end = min(DotnetText.length(whole), at + DotnetText.length(quote))
        return DotnetText.substring(whole, start, end - start)
    }

    /// A person the source describes but does not name (`Ontology.unnamed`).
    static func veiled(_ name: String, _ person: Bool) -> Bool { person && Ontology.unnamed(name) }

    /// Named, or, for an unnamed person, `described`.
    static func present(_ name: String, _ text: String, _ person: Bool) -> Bool {
        veiled(name, person) ? described(name, text) : named(name, text, person)
    }

    /// What says a source keeps someone's name back (research.md 6.3).
    static let withheld: [String] = [
        "unnamed", "anonymous", "anonymity", "not named", "not be named", "not to be named", "not authorized",
        "not authorised", "declined to be identified", "declined to be named", "not identified", "familiar with",
    ]

    static let describing: Set<String> = [
        "a", "an", "one", "the", "two", "three", "several", "some", "unnamed", "anonymous", "unidentified",
        "at", "of", "for", "and", "in", "on", "with", "from", "who",
    ]

    /// True when the text describes an unnamed person (research.md 6.3): it says a name is kept back
    /// (`withheld`, lower case), and it holds, as a whole word, one word of the description longer
    /// than two letters that is not an article, count or filler.
    public static func described(_ name: String, _ text: String) -> Bool {
        let low = DotnetText.lowerInvariant(text)
        if !withheld.contains(where: { DotnetText.containsOrdinal(low, $0) }) { return false }
        return Ontology.norm(name).split(separator: " ").map(String.init)
            .filter { DotnetText.length($0) > 2 && !describing.contains($0) }
            .contains { Rx(#"\b"# + Rx.escape($0) + #"\b"#).isMatch(low) }
    }

    static let parenRx = Rx(#"\(([^)]+)\)"#)

    /// True when the text names the party, in full, by surname, or by acronym.
    public static func named(_ name: String, _ text: String, _ person: Bool = true) -> Bool {
        let name = DotnetText.trim(name)
        if DotnetText.length(name) < 2 { return false }
        if DotnetText.containsIgnoreCase(text, Research.bare(name)) { return true }
        if let acronym = parenRx.firstMatch(name), DotnetText.containsOrdinal(text, acronym.group(1)) { return true }
        let key = Desk.nameKey(name)
        if DotnetText.length(key) > 1 && DotnetText.containsIgnoreCase(text, key) { return true }
        let initials = Desk.initials(key)
        if DotnetText.length(initials) >= 3 && Rx(#"\b"# + Rx.escape(DotnetText.upperInvariant(initials)) + #"\b"#).isMatch(text) { return true }
        if !person { return false }
        let parts = DotnetText.split(key, " ")
        guard parts.count > 1, let last = parts.last, DotnetText.length(last) > 3 else { return false }
        return Rx(#"\b"# + Rx.escape(last) + #"\b"#, ignoreCase: true).isMatch(text)
    }

    static let sentenceRx = Rx(#"(?<=[.!?”"])\s+(?=[\p{Lu}“"])"#)

    static func sentences(_ text: String) -> [String] {
        DotnetText.split(text, "\n").flatMap { sentenceRx.split($0) }.map { DotnetText.trim($0) }.filter { DotnetText.length($0) > 20 }
    }

    /// The quotation if the source contains it; otherwise the source sentence that shares at
    /// least 60 percent of its words; otherwise nil.
    public static func snap(_ quote: String?, _ hint: String, _ source: Article) -> String? {
        let quote = DotnetText.trim(DotnetText.trim(quote ?? ""), "\"“”")
        let whole = source.title + " " + source.body
        if DotnetText.length(quote) >= 12 {
            let at = DotnetText.indexOfIgnoreCase(whole, quote)
            if at >= 0 { return DotnetText.substring(whole, at, DotnetText.length(quote)) }
        }
        let wanted = Set(Index.terms(quote.isEmpty ? hint : quote))
        if wanted.isEmpty { return nil }
        var best: (sentence: String, score: Double)? = nil
        for s in sentences(source.body) + [source.title] {
            let score = Double(Index.terms(s).filter(wanted.contains).count) / Double(wanted.count)
            if best == nil || score > best!.score { best = (s, score) }
        }
        guard let b = best, b.score >= 0.6, DotnetText.length(b.sentence) >= 12 else { return nil }
        return DotnetText.length(b.sentence) > 400 ? DotnetText.prefix(b.sentence, 400) : b.sentence
    }
}

// ---- Reading sources with the model (research.md 6.2) -----------------------------------------

extension Facts {
    /// Reads one source for facts, unless this version of it was read before. Returns how many
    /// new facts were stored.
    public static func read(_ desk: Desk, _ models: any ChatModel, _ source: Article, _ model: String) async throws -> Int {
        let text = source.body
        let stamp = digest(source)
        if try desk.factsRead(source.id, stamp) || DotnetText.length(text) < 120 { return 0 }
        // Three characters a token, leaving room for the instructions and the answer.
        let window = min(max((models.context - 2200) * 3, 3000), 24000)
        let units = Array(text.utf16)
        var added = 0
        var start = 0
        var pass = 0
        while start < units.count && pass < 3 {
            let part = DotnetText.string(units[start..<min(start + window, units.count)])
            added += try store(desk, source, try await extract(models, source.title, source.date, part))
            start += window
            pass += 1
        }
        try desk.markFactsRead(source.id, stamp, (model as NSString).lastPathComponent)
        return added
    }

    /// Asks the model for the facts in one piece of text. Nothing is checked or stored.
    public static func extract(_ models: any ChatModel, _ title: String, _ date: String, _ text: String) async throws -> [Found] {
        parse(try await models.chat(system: try Prompts.text("facts-system.txt"),
                                    prompt: try Prompts.fill("facts-extract.txt", ["title": title, "date": date, "text": text]),
                                    schema: try Prompts.text("facts-schema.json"), maxTokens: 2800))
    }
}
