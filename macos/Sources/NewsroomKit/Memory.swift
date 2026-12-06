// Passages, parties, facts, links and follow-ups (windows/Newsroom/Memory.cs).
import Foundation

/// A person, organization, place, thing or event the newsroom has facts about.
public struct Actor: Sendable, Equatable {
    public let id: Int64
    public let name: String
    public let kind: String
    public let wikidata: String
}

/// One sourced statement: who did what to whom, and when, with the exact words that say so.
/// Model-read facts start as `found`; facts read straight from an official record start as
/// `record`. Editors accept or reject either.
public struct Fact: Sendable, Equatable {
    /// The fields, held once and shared by every copy: a fact is copied often (candidate lists,
    /// slots, indexes) and a copy is then one reference instead of one per text.
    private final class Storage: Sendable {
        let id: Int64
        let subject: Int64
        let subjectName: String
        let subjectKind: String
        let relation: String
        let object: Int64
        let objectName: String
        let objectKind: String
        let value: String
        let date: String
        let source: Int64
        let quote: String
        let status: String
        let origin: String
        let modality: String
        let phrase: String
        let amount: String
        let role: String
        let place: String
        let until: String

        init(id: Int64, subject: Int64, subjectName: String, subjectKind: String, relation: String, object: Int64, objectName: String, objectKind: String, value: String, date: String, source: Int64, quote: String, status: String, origin: String, modality: String, phrase: String, amount: String, role: String, place: String, until: String) {
            self.id = id
            self.subject = subject
            self.subjectName = subjectName
            self.subjectKind = subjectKind
            self.relation = relation
            self.object = object
            self.objectName = objectName
            self.objectKind = objectKind
            self.value = value
            self.date = date
            self.source = source
            self.quote = quote
            self.status = status
            self.origin = origin
            self.modality = modality
            self.phrase = phrase
            self.amount = amount
            self.role = role
            self.place = place
            self.until = until
        }
    }

    private let storage: Storage

    public var id: Int64 { storage.id }
    public var subject: Int64 { storage.subject }
    public var subjectName: String { storage.subjectName }
    public var subjectKind: String { storage.subjectKind }
    public var relation: String { storage.relation }
    /// The other party's id, or 0 when the fact has a value instead.
    public var object: Int64 { storage.object }
    public var objectName: String { storage.objectName }
    public var objectKind: String { storage.objectKind }
    public var value: String { storage.value }
    public var date: String { storage.date }
    public var source: Int64 { storage.source }
    public var quote: String { storage.quote }
    public var status: String { storage.status }
    public var origin: String { storage.origin }
    /// How sure the source is: stated, alleged, disputed, planned, reported, or not (did not happen).
    public var modality: String { storage.modality }
    /// The source's own wording of the relation (model facts).
    public var phrase: String { storage.phrase }
    public var amount: String { storage.amount }
    public var role: String { storage.role }
    public var place: String { storage.place }
    /// When it ended (as `Facts.day`), or "".
    public var until: String { storage.until }

    public init(id: Int64, subject: Int64, subjectName: String, subjectKind: String, relation: String, object: Int64, objectName: String, objectKind: String, value: String, date: String, source: Int64, quote: String, status: String, origin: String,
                modality: String = "stated", phrase: String = "", amount: String = "", role: String = "", place: String = "", until: String = "") {
        storage = Storage(id: id, subject: subject, subjectName: subjectName, subjectKind: subjectKind, relation: relation, object: object, objectName: objectName, objectKind: objectKind, value: value, date: date, source: source, quote: quote, status: status, origin: origin, modality: modality, phrase: phrase, amount: amount, role: role, place: place, until: until)
    }

    public static func == (a: Fact, b: Fact) -> Bool {
        if a.storage === b.storage { return true }
        let x = a.storage, y = b.storage
        return x.id == y.id
            && x.subject == y.subject
            && x.subjectName == y.subjectName
            && x.subjectKind == y.subjectKind
            && x.relation == y.relation
            && x.object == y.object
            && x.objectName == y.objectName
            && x.objectKind == y.objectKind
            && x.value == y.value
            && x.date == y.date
            && x.source == y.source
            && x.quote == y.quote
            && x.status == y.status
            && x.origin == y.origin
            && x.modality == y.modality
            && x.phrase == y.phrase
            && x.amount == y.amount
            && x.role == y.role
            && x.place == y.place
            && x.until == y.until
    }

    /// The other party's name, or the value.
    public var target: String { object > 0 ? objectName : value }

    /// `Acme Builders donated to Friends of Jane Roe (2019-03)`; a fact the source does not state
    /// as plain fact says so (` [alleged]`, ` [did not happen]`).
    public var sentence: String {
        DotnetText.trim("\(subjectName) \(Facts.phrase(relation)) \(target)")
            + (date.isEmpty ? "" : " (\(date))")
            + (modality.isEmpty || modality == "stated" ? "" : modality == "not" ? " [did not happen]" : " [\(modality)]")
    }
}

/// What a fact carries beyond who, what and when: the source's own wording, how sure it is, and qualifiers.
public struct FactDetail: Sendable, Equatable {
    public let phrase: String
    public let modality: String
    public let amount: String
    public let role: String
    public let place: String
    public let until: String

    public init(phrase: String, modality: String, amount: String, role: String, place: String, until: String) {
        self.phrase = phrase
        self.modality = modality
        self.amount = amount
        self.role = role
        self.place = place
        self.until = until
    }
}

/// A piece of a stored source, small enough to search and embed on its own.
public struct Passage: Sendable, Equatable {
    public let id: Int64
    public let article: Int64
    /// 0-based piece number; piece 0 is the title.
    public let number: Int
    public let text: String
}

/// Something the connection finder noticed for a case: a chain of facts between two
/// subjects, a telling order of events, a subject that also appears elsewhere, or similar
/// reporting.
public struct Link: Sendable, Equatable {
    public let id: Int64
    public var caseId: Int64
    public let kind: String
    public let signature: String
    public let title: String
    public let detail: String
    public let facts: [Int64]
    /// The pattern's score, or once weighed, the pattern's score × confidence (breakers.md 4).
    public var score: Double
    public let status: String
    public let created: String
    /// The pattern that made it.
    public var pattern: String
    /// How much it would matter if real (0–1).
    public var strength: Double
    /// How well the evidence holds it up (0–1).
    public var confidence: Double
    /// The lines for it, joined by newlines.
    public var support: String
    /// The lines against it (`{breaker id}<TAB>{text}`), joined by newlines.
    public var against: String
    /// An editor's dismissal reason key, or "".
    public let reason: String

    public init(id: Int64, caseId: Int64, kind: String, signature: String, title: String, detail: String, facts: [Int64], score: Double, status: String, created: String,
                pattern: String = "", strength: Double = 0, confidence: Double = 0, support: String = "", against: String = "", reason: String = "") {
        self.id = id
        self.caseId = caseId
        self.kind = kind
        self.signature = signature
        self.title = title
        self.detail = detail
        self.facts = facts
        self.score = score
        self.status = status
        self.created = created
        self.pattern = pattern
        self.strength = strength
        self.confidence = confidence
        self.support = support
        self.against = against
        self.reason = reason
    }
}

/// A fact that would confirm or rule out a link, and where to look for it.
public struct FollowUp: Sendable, Equatable {
    public let id: Int64
    public let caseId: Int64
    public let link: Int64
    public let question: String
    public let tool: String
    public let argument: String
    public let status: String
    public let result: String
}

/// Holdings counts (`Desk.Holdings()`).
public struct HoldingsCount: Sendable, Equatable, CustomStringConvertible {
    public let sources: Int
    public let passages: Int
    public let embedded: Int
    public let facts: Int
    public let actors: Int
    /// The C# tuple's text: `(10, 25, 0, 6, 8)`.
    public var description: String { "(\(sources), \(passages), \(embedded), \(facts), \(actors))" }
}

extension Desk {
    /// True when sqlite-vec registered on this connection, so vectors can be searched.
    public var canSearchVectors: Bool { vec }

    func openMemory() throws {
        try exec(Schema.memory)
        // Facts and parties gained the source's wording, modality, qualifiers and finer kinds;
        // links gained their pattern, strength, confidence, for and against, and a dismissal reason.
        for (table, column, type) in Schema.memoryColumns {
            if try read("SELECT name FROM pragma_table_info('\(table)') WHERE name='\(column)'", map: { _ in 1 }).isEmpty {
                try exec("ALTER TABLE \(table) ADD COLUMN \(column) \(type)")
            }
        }
        lock.lock()
        vec = connection?.loadVec() ?? false
        lock.unlock()
        // Sources stored before passages existed are split once.
        let pending = try read("SELECT id,title,body FROM articles WHERE id NOT IN (SELECT article FROM passages)") { r in
            (r.int64(0), r.string(1), r.string(2))
        }
        if !pending.isEmpty {
            try batch {
                for (id, title, body) in pending { try chunk(id, title, body) }
            }
        }
        // Sources stored before identifiers were read are read once.
        let unread = try read("SELECT id,title,body FROM articles WHERE id NOT IN (SELECT source FROM mentions_read)") { r in
            (r.int64(0), r.string(1), r.string(2))
        }
        if !unread.isEmpty {
            try batch {
                for (id, title, body) in unread { try mention(id, title, body) }
            }
        }
        // Sources stored before misspellings were read are read once.
        let unspelt = try read("SELECT id,title,body FROM articles WHERE id NOT IN (SELECT source FROM misspellings_read)") { r in
            (r.int64(0), r.string(1), r.string(2))
        }
        if !unspelt.isEmpty {
            try batch {
                for (id, title, body) in unspelt { try misspell(id, title, body) }
            }
        }
    }

    // ---- Passages ------------------------------------------------------------------------

    static let sentenceBoundary = Rx(#"(?<=[.!?])\s+(?=[\p{Lu}“"(])"#)

    /// The title, then paragraphs packed into pieces of about 800 UTF-16 units (data.md 9).
    public static func pieces(_ title: String, _ body: String) -> [String] {
        var pieces: [String] = []
        let t = DotnetText.trim(title)
        if !t.isEmpty { pieces.append(t) }
        var current: [UInt16] = []
        func flush() {
            if !current.isEmpty { pieces.append(DotnetText.string(current)) }
            current.removeAll(keepingCapacity: true)
        }
        for raw in DotnetText.split(body, "\n") {
            let paragraph = DotnetText.trim(raw)
            if paragraph.isEmpty { continue }
            for whole in sentenceBoundary.split(paragraph) {
                let w = Array(whole.utf16)
                var start = 0
                while start < w.count {
                    let slice = w[start..<min(w.count, start + 800)]
                    if !current.isEmpty && current.count + slice.count > 800 { flush() }
                    if !current.isEmpty { current.append(0x20) }
                    current.append(contentsOf: slice)
                    start += 800
                }
            }
            if current.count > 500 { flush() }
        }
        flush()
        return pieces
    }

    /// Splits a source into passages again, replacing the old ones (and their vectors).
    func chunk(_ article: Int64, _ title: String, _ body: String) throws {
        try batch {
            let old = try read("SELECT id FROM passages WHERE article=$p0", article) { $0.int64(0) }
            if !old.isEmpty, try hasTable("passage_vectors") {
                for id in old { try exec("DELETE FROM passage_vectors WHERE rowid=$p0", id) }
            }
            try exec("DELETE FROM passages WHERE article=$p0", article)
            for (i, piece) in Desk.pieces(title, body).enumerated() {
                try exec("INSERT INTO passages(article,n,text) VALUES($p0,$p1,$p2)", article, i, piece)
            }
            try mention(article, title, body)
            try misspell(article, title, body)
        }
    }

    /// Records the known misspellings a source contains (`Ontology.misspelt` of title + newline + body).
    func misspell(_ article: Int64, _ title: String, _ body: String) throws {
        try exec("DELETE FROM misspellings WHERE source=$p0", article)
        for word in Ontology.misspelt(title + "\n" + body) {
            try exec("INSERT OR IGNORE INTO misspellings(source,word) VALUES($p0,$p1)", article, word)
        }
        try exec("INSERT OR IGNORE INTO misspellings_read(source) VALUES($p0)", article)
    }

    /// The sources that contain a misspelling, oldest first.
    public func sourcesMisspelling(_ word: String) throws -> [Int64] {
        try read("SELECT source FROM misspellings WHERE word=$p0 ORDER BY source", word) { $0.int64(0) }
    }

    /// Records the identifiers a source contains (`Identifiers.read` of title + newline + body).
    func mention(_ article: Int64, _ title: String, _ body: String) throws {
        try exec("DELETE FROM mentions WHERE source=$p0", article)
        for m in Identifiers.read(title + "\n" + body) {
            try exec("INSERT OR IGNORE INTO mentions(source,kind,value) VALUES($p0,$p1,$p2)", article, m.kind, m.value)
        }
        try exec("INSERT OR IGNORE INTO mentions_read(source) VALUES($p0)", article)
    }

    /// The identifiers a source contains, by kind then value.
    public func mentions(_ source: Int64) throws -> [Identifiers.Mention] {
        try read("SELECT kind,value FROM mentions WHERE source=$p0 ORDER BY kind,value", source) { r in
            Identifiers.Mention(kind: r.string(0), value: r.string(1))
        }
    }

    /// The sources that contain an identifier, oldest first.
    public func sourcesMentioning(_ kind: String, _ value: String) throws -> [Int64] {
        try read("SELECT source FROM mentions WHERE kind=$p0 AND value=$p1 ORDER BY source", kind, value) { $0.int64(0) }
    }

    func hasTable(_ name: String) throws -> Bool {
        try !read("SELECT 1 FROM sqlite_master WHERE name=$p0", name) { _ in 1 }.isEmpty
    }

    /// How much the memory holds.
    public func holdings() throws -> HoldingsCount {
        try read("SELECT (SELECT count(*) FROM articles),(SELECT count(*) FROM passages),(SELECT count(*) FROM passages WHERE embedded=1),(SELECT count(*) FROM facts WHERE status<>'rejected'),(SELECT count(*) FROM actors)") { r in
            HoldingsCount(sources: r.int(0), passages: r.int(1), embedded: r.int(2), facts: r.int(3), actors: r.int(4))
        }.first!
    }

    // ---- Vectors --------------------------------------------------------------------------

    /// Makes the vector tables match an embedding model. Vectors from another model are not
    /// comparable, so changing models clears them and everything is embedded again.
    public func prepareVectors(_ stamp: String, _ dimensions: Int) throws {
        if !vec {
            throw NewsroomError.invalidOperation("The vector search component (sqlite-vec) is missing from the app.")
        }
        if try setting("vector-model") == stamp, try hasTable("passage_vectors"), try hasTable("fact_vectors") { return }
        try batch {
            try exec("DROP TABLE IF EXISTS passage_vectors")
            try exec("DROP TABLE IF EXISTS fact_vectors")
            try exec("CREATE VIRTUAL TABLE passage_vectors USING vec0(embedding float[\(dimensions)] distance_metric=cosine)")
            try exec("CREATE VIRTUAL TABLE fact_vectors USING vec0(embedding float[\(dimensions)] distance_metric=cosine)")
            try exec("UPDATE passages SET embedded=0")
            try exec("UPDATE facts SET embedded=0")
            try set("vector-model", stamp)
        }
    }

    /// Passages (newest first) or facts (no order) without a vector yet.
    public func unembedded(_ facts: Bool, _ limit: Int) throws -> [(id: Int64, text: String)] {
        if facts {
            return try read("SELECT f.id, s.name || ' ' || f.relation || ' ' || CASE WHEN f.object>0 THEN o.name ELSE f.value END || '. ' || f.quote FROM facts f JOIN actors s ON s.id=f.subject LEFT JOIN actors o ON o.id=f.object WHERE f.embedded=0 LIMIT $p0", limit) { r in
                (r.int64(0), r.string(1))
            }
        }
        return try read("SELECT id,text FROM passages WHERE embedded=0 ORDER BY id DESC LIMIT $p0", limit) { r in (r.int64(0), r.string(1)) }
    }

    /// Stores vectors for passages or facts, in one transaction.
    public func putVectors(_ facts: Bool, _ rows: [(id: Int64, vector: [Float])]) throws {
        let table = facts ? "fact_vectors" : "passage_vectors"
        try batch {
            for (id, vector) in rows {
                try exec("DELETE FROM \(table) WHERE rowid=$p0", id)
                try exec("INSERT INTO \(table)(rowid,embedding) VALUES($p0,$p1)", id, SQLValue.blob(Desk.blob(vector)))
                try exec("UPDATE \(facts ? "facts" : "passages") SET embedded=1 WHERE id=$p0", id)
            }
        }
    }

    /// float32 little-endian bytes.
    static func blob(_ v: [Float]) -> [UInt8] {
        var out = [UInt8]()
        out.reserveCapacity(v.count * 4)
        for f in v {
            let b = f.bitPattern.littleEndian
            out += [UInt8(b & 0xFF), UInt8((b >> 8) & 0xFF), UInt8((b >> 16) & 0xFF), UInt8(b >> 24)]
        }
        return out
    }

    static func floats(_ b: [UInt8]) -> [Float] {
        stride(from: 0, to: b.count - b.count % 4, by: 4).map { (i: Int) -> Float in
            let b0: UInt32 = UInt32(b[i]), b1: UInt32 = UInt32(b[i + 1]) << 8
            let b2: UInt32 = UInt32(b[i + 2]) << 16, b3: UInt32 = UInt32(b[i + 3]) << 24
            return Float(bitPattern: b0 | b1 | b2 | b3)
        }
    }

    /// Nearest passages or facts to a vector, with cosine distance, nearest first.
    public func nearest(_ facts: Bool, _ vector: [Float], _ k: Int) throws -> [(id: Int64, distance: Double)] {
        let table = facts ? "fact_vectors" : "passage_vectors"
        if !vec { return [] }
        if try !hasTable(table) { return [] }
        return try read("SELECT rowid,distance FROM \(table) WHERE embedding MATCH $p0 AND k=$p1 ORDER BY distance", SQLValue.blob(Desk.blob(vector)), k) { r in
            (r.int64(0), r.double(1))
        }
    }

    /// The stored vector of a passage or fact, or nil.
    public func vectorOf(_ facts: Bool, _ id: Int64) throws -> [Float]? {
        let table = facts ? "fact_vectors" : "passage_vectors"
        if !vec { return nil }
        if try !hasTable(table) { return nil }
        return try read("SELECT embedding FROM \(table) WHERE rowid=$p0", id) { $0.blob(0) }.first.flatMap { $0 }.map(Desk.floats)
    }

    // ---- Search ---------------------------------------------------------------------------

    static func readPassage(_ r: Row) -> Passage {
        Passage(id: r.int64(0), article: r.int64(1), number: r.int(2), text: r.string(3))
    }

    static func distinct<T: Hashable>(_ items: [T]) -> [T] {
        var seen = Set<T>()
        return items.filter { seen.insert($0).inserted }
    }

    /// Passages by id, in SQLite's order for `id IN (…)`.
    public func passagesOf(_ ids: [Int64]) throws -> [Passage] {
        let list = Desk.distinct(ids)
        if list.isEmpty { return [] }
        return try read("SELECT id,article,n,text FROM passages WHERE id IN (\(list.map(String.init).joined(separator: ",")))", map: Desk.readPassage)
    }

    public func passagesOfArticle(_ article: Int64) throws -> [Passage] {
        try read("SELECT id,article,n,text FROM passages WHERE article=$p0 ORDER BY n", article, map: Desk.readPassage)
    }

    /// Word search (full text, BM25) and meaning search (vectors) together, merged by
    /// reciprocal rank with k = 30 (data.md 10.4). Either half works alone.
    public func find(_ query: String, _ vector: [Float]?, _ limit: Int = 20) throws -> [(passage: Passage, score: Double)] {
        var order: [Int64] = []
        var score: [Int64: Double] = [:]
        func add(_ id: Int64, _ v: Double) {
            if score[id] == nil { order.append(id) }
            score[id, default: 0] += v
        }
        let terms = Array(Index.terms(query).prefix(16))
        if !terms.isEmpty {
            let match = terms.map { "\"" + $0.replacingOccurrences(of: "\"", with: "") + "\"" }.joined(separator: " OR ")
            let words = try read("SELECT rowid FROM passage_text WHERE passage_text MATCH $p0 ORDER BY bm25(passage_text) LIMIT 80", match) { $0.int64(0) }
            for (i, id) in words.enumerated() { add(id, 1.0 / Double(30 + i)) }
        }
        if let vector {
            let near = try nearest(false, vector, 80)
            for (i, n) in near.enumerated() where n.distance < 0.6 { add(n.id, 1.0 / Double(30 + i)) }
        }
        // Stable sort by score, descending: ties keep insertion order.
        let top = order.enumerated().sorted { a, b in
            let sa = score[a.element]!, sb = score[b.element]!
            return sa != sb ? sa > sb : a.offset < b.offset
        }.prefix(limit).map(\.element)
        var found: [Int64: Passage] = [:]
        for p in try passagesOf(Array(top)) { found[p.id] = p }
        return top.compactMap { id in found[id].map { ($0, score[id]!) } }
    }

    public func articleById(_ id: Int64) throws -> Article? {
        try read("SELECT * FROM articles WHERE id=$p0", id, map: Desk.readArticle).first
    }

    // ---- Names ----------------------------------------------------------------------------

    static let titleRx = Rx(#"^(the|mr|mrs|ms|miss|dr|prof|professor|sir|dame|gov|governor|former|sen|senator|rep|representative|congressman|congresswoman|president|vice president|mayor|judge|justice|ceo|chairman|chairwoman|chair|director|secretary|minister|commissioner|attorney general|lt|col|gen|general|sgt|capt|captain|rev|reverend)\s+"#, ignoreCase: true)
    static let possessiveRx = Rx(#"['’]s\b"#)
    static let punctuationRx = Rx(#"[^\p{L}\p{N}&]+"#)
    static let suffixRx = Rx(#"\s+(inc|llc|ltd|corp|corporation|co|plc|sa|ag|gmbh|lp|llp|company)$"#)
    static let acronymRx = Rx(#"\(([\p{Lu}][\p{L}&.]{1,9})\)"#)
    static let shortNameRx = Rx(#"^[\p{Lu}&.]{2,8}$"#)
    static let minor: Set<String> = ["of", "the", "and", "for", "on", "in", "at", "to", "&"]

    /// A name reduced for matching: no titles, possessives, punctuation or company suffix.
    public static func nameKey(_ name: String) -> String {
        var s = DotnetText.lowerInvariant(Research.bare(name))
        s = possessiveRx.replace(s, "")
        s = DotnetText.trim(punctuationRx.replace(s, " "))
        var before = ""
        while before != s {
            before = s
            s = DotnetText.trim(titleRx.replace(s, ""))
        }
        s = DotnetText.trim(suffixRx.replace(s, ""))
        return s
    }

    /// `environmental protection agency` gives `epa`.
    public static func initials(_ key: String) -> String {
        var out: [UInt16] = []
        for w in key.split(separator: " ", omittingEmptySubsequences: true) where !minor.contains(String(w)) {
            if let first = String(w).utf16.first { out.append(first) }
        }
        return DotnetText.string(out)
    }

    func alias(_ alias: String) throws -> Int64 {
        try read("SELECT actor FROM aliases WHERE alias=$p0", alias) { $0.int64(0) }.first ?? 0
    }

    func addAlias(_ alias: String, _ actor: Int64) throws {
        if DotnetText.length(alias) > 1 {
            try exec("INSERT OR IGNORE INTO aliases(alias,actor) VALUES($p0,$p1)", alias, actor)
        }
    }

    public func actorById(_ id: Int64) throws -> Actor? {
        try read("SELECT id,name,kind,wikidata FROM actors WHERE id=$p0", id) { r in
            Actor(id: r.int64(0), name: r.string(1), kind: r.string(2), wikidata: r.string(3))
        }.first
    }

    /// The actor a name refers to, if the newsroom knows it, without creating one.
    public func known(_ name: String) throws -> Actor? {
        var id = try alias(Desk.nameKey(name))
        if id == 0, let m = Desk.acronymRx.firstMatch(name) {
            id = try alias(Desk.nameKey(m.group(1)))
        }
        // "Flint, Michigan" is Flint; "Acme Corp, Inc." is already handled by NameKey.
        if id == 0 {
            let u = Array(name.utf16)
            if let comma = u.firstIndex(of: 0x2C), comma > 1 {
                id = try alias(Desk.nameKey(DotnetText.string(u[..<comma])))
            }
        }
        return id == 0 ? nil : try actorById(id)
    }

    /// Finds or creates the actor a name refers to. "EPA", "Environmental Protection Agency"
    /// and "Environmental Protection Agency (EPA)" become one; so do "Snyder" and
    /// "Rick Snyder" when the same source names both.
    public func resolve(_ name: String, _ kind: String, _ source: Int64 = 0) throws -> Int64 {
        let key = Desk.nameKey(name)
        if DotnetText.length(key) < 2 { return 0 }
        if kind == "person" && source > 0 && Ontology.unnamed(name) {
            // An unnamed person is someone only within one source: two "unnamed officials" in two
            // sources are two parties until a pattern or an editor says otherwise (research.md 6.3).
            let scoped = "~unnamed \(source) \(key)"
            var known = try alias(scoped)
            if known == 0 {
                known = try insert(
                    "INSERT INTO actors(name,kind,key) VALUES($p0,'person',$p1) ON CONFLICT(key) DO UPDATE SET key=excluded.key",
                    DotnetText.trim(Research.bare(name)), scoped)
            }
            try addAlias(scoped, known)
            return known
        }
        var id = try alias(key)
        let acronym = Desk.acronymRx.firstMatch(name)
        let shortKey = acronym.map { Desk.nameKey($0.group(1)) } ?? ""
        if id == 0 && DotnetText.length(shortKey) > 1 { id = try alias(shortKey) }
        let words = DotnetText.split(key, " ")
        if id == 0 && kind != "person" && words.count >= 2 {
            // A long name whose initials are an acronym already on file is that acronym.
            let initials = Desk.initials(key)
            let known = DotnetText.length(initials) >= 2 ? try alias(initials) : 0
            if known > 0, let a = try actorById(known), DotnetText.ordinalEquals(DotnetText.upperInvariant(a.name), a.name) {
                id = known
                try exec("UPDATE actors SET name=$p1 WHERE id=$p0", id, DotnetText.trim(Research.bare(name)))
            }
        }
        if id == 0 && kind != "person" && Desk.shortNameRx.isMatch(DotnetText.trim(name)) {
            id = try alias("~" + key)
        }
        if id == 0 && kind == "person" && words.count == 1 && source > 0 {
            // A surname alone means the person of that surname the same source names in full.
            let full = try read("SELECT DISTINCT a.id,a.key FROM actors a JOIN facts f ON (f.subject=a.id OR f.object=a.id) WHERE f.source=$p0 AND a.kind='person'", source) { r in
                (r.int64(0), r.string(1))
            }.filter { DotnetText.endsWithOrdinal($0.1, " " + key) }
            if full.count == 1 { id = full[0].0 }
        }
        if id == 0 {
            id = try insert(
                "INSERT INTO actors(name,kind,key) VALUES($p0,$p1,$p2) ON CONFLICT(key) DO UPDATE SET key=excluded.key",
                DotnetText.trim(Research.bare(name)), Desk.kinds.contains(kind) ? kind : "thing", key)
        }
        try addAlias(key, id)
        try addAlias(shortKey, id)
        if kind != "person" && words.count >= 2 && DotnetText.length(Desk.initials(key)) >= 2 {
            try addAlias("~" + Desk.initials(key), id)
        }
        return id
    }

    static let wikidataRx = Rx(#"^Q\d+$"#)

    /// Records an actor's Wikidata id, merging any other actor with the same id.
    public func identify(_ actor: Int64, _ wikidata: String) throws {
        if actor == 0 || !Desk.wikidataRx.isMatch(wikidata) { return }
        try batch {
            for other in try read("SELECT id FROM actors WHERE wikidata=$p0 AND id<>$p1", wikidata, actor, map: { $0.int64(0) }) {
                try exec("UPDATE actors SET fine=(SELECT fine FROM actors WHERE id=$p0) WHERE id=$p1 AND fine=''", other, actor)
                try exec("UPDATE OR IGNORE facts SET subject=$p1 WHERE subject=$p0", other, actor)
                try exec("UPDATE OR IGNORE facts SET object=$p1 WHERE object=$p0", other, actor)
                try exec("DELETE FROM facts WHERE subject=$p0 OR object=$p0", other)
                try exec("UPDATE aliases SET actor=$p1 WHERE actor=$p0", other, actor)
                try exec("DELETE FROM actors WHERE id=$p0", other)
            }
            try exec("UPDATE actors SET wikidata=$p1 WHERE id=$p0", actor, wikidata)
        }
    }

    // ---- Facts ----------------------------------------------------------------------------

    static let factColumns = "SELECT f.id,f.subject,s.name,s.kind,f.relation,f.object,ifnull(o.name,''),ifnull(o.kind,''),f.value,f.date,f.source,f.quote,f.status,f.origin,f.modality,f.phrase,f.amount,f.role,f.place,f.ends FROM facts f JOIN actors s ON s.id=f.subject LEFT JOIN actors o ON o.id=f.object"

    static func readFact(_ r: Row) -> Fact {
        Fact(id: r.int64(0), subject: r.int64(1), subjectName: r.string(2), subjectKind: r.string(3), relation: r.string(4),
             object: r.int64(5), objectName: r.string(6), objectKind: r.string(7), value: r.string(8), date: r.string(9),
             source: r.int64(10), quote: r.string(11), status: r.string(12), origin: r.string(13),
             modality: r.string(14), phrase: r.string(15), amount: r.string(16), role: r.string(17), place: r.string(18), until: r.string(19))
    }

    /// Stores a fact. Returns its id, or 0 when the same fact from the same source is on file.
    @discardableResult
    public func addFact(_ subject: Int64, _ relation: String, _ obj: Int64, _ value: String, _ date: String, _ source: Int64, _ quote: String, _ origin: String, _ detail: FactDetail? = nil) throws -> Int64 {
        if subject == 0 || subject == obj { return 0 }
        let d = detail ?? FactDetail(phrase: "", modality: "stated", amount: "", role: "", place: "", until: "")
        lock.lock()
        defer { lock.unlock() }
        let added = try exec(
            "INSERT OR IGNORE INTO facts(subject,relation,object,value,date,source,quote,status,origin,phrase,modality,amount,role,place,ends) VALUES($p0,$p1,$p2,$p3,$p4,$p5,$p6,$p7,$p8,$p9,$p10,$p11,$p12,$p13,$p14)",
            subject, relation, obj, obj > 0 ? "" : DotnetText.trim(value), date, source, quote, origin == "record" ? "record" : "found", origin,
            d.phrase, d.modality, d.amount, d.role, d.place, d.until)
        return added == 0 ? 0 : try read("SELECT last_insert_rowid()") { $0.int64(0) }.first ?? 0
    }

    /// Gives a party its finer kind (as `Ontology.fine`), unless it has one already.
    public func setFine(_ actor: Int64, _ fine: String) throws {
        if actor > 0 && !fine.isEmpty {
            try exec("UPDATE actors SET fine=$p1 WHERE id=$p0 AND fine=''", actor, fine)
        }
    }

    /// A party's finer kind, or "".
    public func fine(_ actor: Int64) throws -> String {
        try read("SELECT fine FROM actors WHERE id=$p0", actor) { $0.string(0) }.first ?? ""
    }

    public func allFacts() throws -> [Fact] {
        try read(Desk.factColumns + " WHERE f.status<>'rejected'", map: Desk.readFact)
    }

    /// Facts by id, in SQLite's order for `id IN (…)` (no ORDER BY, as in the C#).
    public func factsByIds(_ ids: [Int64]) throws -> [Fact] {
        let list = Desk.distinct(ids)
        if list.isEmpty { return [] }
        return try read(Desk.factColumns + " WHERE f.id IN (\(list.map(String.init).joined(separator: ",")))", map: Desk.readFact)
    }

    public func factsAbout(_ actor: Int64) throws -> [Fact] {
        try read(Desk.factColumns + " WHERE (f.subject=$p0 OR f.object=$p0) AND f.status<>'rejected' ORDER BY f.date", actor, map: Desk.readFact)
    }

    public func factsFrom(_ sources: [Int64]) throws -> [Fact] {
        let list = Desk.distinct(sources)
        if list.isEmpty { return [] }
        return try read(Desk.factColumns + " WHERE f.source IN (\(list.map(String.init).joined(separator: ","))) AND f.status<>'rejected'", map: Desk.readFact)
    }

    public func judgeFact(_ id: Int64, _ accepted: Bool) throws {
        try exec("UPDATE facts SET status=$p1 WHERE id=$p0", id, accepted ? "accepted" : "rejected")
    }

    public func factsRead(_ source: Int64, _ digest: String) throws -> Bool {
        try !read("SELECT 1 FROM facts_read WHERE source=$p0 AND digest=$p1", source, digest) { _ in 1 }.isEmpty
    }

    public func markFactsRead(_ source: Int64, _ digest: String, _ model: String) throws {
        try exec("INSERT INTO facts_read(source,digest,model) VALUES($p0,$p1,$p2) ON CONFLICT(source) DO UPDATE SET digest=excluded.digest,model=excluded.model", source, digest, model)
    }

    /// Stored sources no model has read for facts yet, newest first.
    public func unreadForFacts(_ limit: Int) throws -> [Article] {
        try read("SELECT * FROM articles WHERE id NOT IN (SELECT source FROM facts_read) AND length(body)>200 ORDER BY date DESC LIMIT $p0", limit, map: Desk.readArticle)
    }

    // ---- Cases and their sources ----------------------------------------------------------

    public func addCaseSources(_ caseId: Int64, _ sources: [Int64]) throws {
        try batch {
            for s in Desk.distinct(sources) {
                try exec("INSERT OR IGNORE INTO case_sources(case_id,source) VALUES($p0,$p1)", caseId, s)
            }
        }
    }

    /// Every source a case drew on: what the investigation read and what its claims cite.
    public func caseSources(_ caseId: Int64) throws -> [Int64] {
        let listed = try read("SELECT source FROM case_sources WHERE case_id=$p0", caseId) { $0.int64(0) }
        let cited = try cases().first { $0.id == caseId }?.draft.claims.map(\.source) ?? []
        return Desk.distinct(listed + cited)
    }

    // ---- Links and follow-ups -------------------------------------------------------------

    static func readLink(_ r: Row) throws -> Link {
        let facts = (try? DotnetJSON.parse(r.string(6)))?.array?.compactMap { $0.int } ?? []
        return Link(id: r.int64(0), caseId: r.int64(1), kind: r.string(2), signature: r.string(3), title: r.string(4), detail: r.string(5),
                    facts: facts, score: r.double(7), status: r.string(8), created: r.string(9),
                    pattern: r.string(10), strength: r.double(11), confidence: r.double(12), support: r.string(13), against: r.string(14), reason: r.string(15))
    }

    static let linkColumns = "id,case_id,kind,signature,title,detail,facts,score,status,created,pattern,strength,confidence,support,against,reason"

    public func linkById(_ id: Int64) throws -> Link? {
        try read("SELECT \(Desk.linkColumns) FROM links WHERE id=$p0", id, map: Desk.readLink).first
    }

    public func links(_ caseId: Int64) throws -> [Link] {
        try read("SELECT \(Desk.linkColumns) FROM links WHERE case_id=$p0 AND status<>'dismissed' ORDER BY status='accepted' DESC, score DESC", caseId, map: Desk.readLink)
    }

    /// Replaces a case's unreviewed links with a fresh set. Links an editor accepted or
    /// dismissed keep that ruling and reason; new findings are returned so they can be announced.
    public func saveLinks(_ caseId: Int64, _ found: [Link]) throws -> [Link] {
        let before = Set(try read("SELECT signature FROM links WHERE case_id=$p0", caseId) { $0.string(0) })
        try batch {
            let keep = Set(found.map(\.signature))
            for stale in try read("SELECT id,signature FROM links WHERE case_id=$p0 AND status='new'", caseId, map: { ($0.int64(0), $0.string(1)) }) where !keep.contains(stale.1) {
                try exec("DELETE FROM links WHERE id=$p0", stale.0)
            }
            for l in found {
                try exec(
                    "INSERT INTO links(case_id,kind,signature,title,detail,facts,score,pattern,strength,confidence,support,against) VALUES($p0,$p1,$p2,$p3,$p4,$p5,$p6,$p7,$p8,$p9,$p10,$p11) ON CONFLICT(case_id,signature) DO UPDATE SET title=excluded.title,detail=excluded.detail,facts=excluded.facts,score=excluded.score,pattern=excluded.pattern,strength=excluded.strength,confidence=excluded.confidence,support=excluded.support,against=excluded.against",
                    caseId, l.kind, l.signature, l.title, l.detail, DotnetJSON.encode(.ints(l.facts)), l.score,
                    l.pattern, l.strength, l.confidence, l.support, l.against)
            }
        }
        return try links(caseId).filter { !before.contains($0.signature) }
    }

    /// An editor's ruling on a link. A dismissal may carry one of the reasons in
    /// shared/breakers/editors.json, which later links between the same parties are weighed by.
    public func judgeLink(_ id: Int64, _ status: String, _ reason: String = "") throws {
        let s = status == "accepted" || status == "dismissed" ? status : "new"
        try exec("UPDATE links SET status=$p1,reason=$p2 WHERE id=$p0", id, s,
                 s == "dismissed" && Breakers.reasons[Units(reason)] != nil ? reason : "")
        // An accepted link teaches its shape; one no longer accepted takes it back (learn.md 2).
        if s == "accepted" {
            _ = try learn(id)
        } else {
            try exec("DELETE FROM learned_patterns WHERE link=$p0", id)
        }
    }

    /// An editor names a link's shape: its facts become a pattern of the newsroom's own library,
    /// which every later search runs first (generate.md 3). Returns the pattern's id, or "" when
    /// there is no such link, the name has no letters or digits, or the name is taken.
    public func namePattern(_ linkId: Int64, _ name: String) throws -> String {
        guard let link = try linkById(linkId) else { return "" }
        // The sample teaches nothing (guide.md 4).
        if try isSample(link.caseId) { return "" }
        var byId: [Int64: Fact] = [:]
        for f in try factsByIds(link.facts) { byId[f.id] = f }
        let facts = link.facts.compactMap { byId[$0] }
        let inCase = Set(try caseSources(link.caseId))
        let ordered = facts.filter { inCase.contains($0.source) } + facts.filter { !inCase.contains($0.source) }
        guard let pattern = Patterns.generalise(name, ordered) else { return "" }
        let slug = pattern["name"]?.text ?? ""
        if try !read("SELECT id FROM named_patterns WHERE name=$p0", slug, map: { $0.int64(0) }).isEmpty { return "" }
        _ = try exec("INSERT INTO named_patterns(name,pattern,link) VALUES($p0,$p1,$p2)", slug, DotnetJSON.encode(pattern), linkId)
        return pattern["id"]?.text ?? ""
    }

    /// The patterns editors have named, oldest first.
    public func namedPatterns() throws -> [JSONValue] {
        try read("SELECT pattern FROM named_patterns ORDER BY id") { try DotnetJSON.parse($0.string(0)) }
    }

    /// Every link an editor accepted or dismissed, in any case, oldest first.
    public func rulings() throws -> [Breakers.Ruling] {
        try read("SELECT pattern,status,reason,facts,against FROM links WHERE status IN ('accepted','dismissed') ORDER BY id") { r in
            let facts = (try? DotnetJSON.parse(r.string(3)))?.array?.compactMap { $0.int } ?? []
            let against = DotnetText.split(r.string(4), "\n").filter { !$0.isEmpty }.map { DotnetText.split($0, "\t")[0] }
            return Breakers.Ruling(pattern: r.string(0), status: r.string(1), reason: r.string(2), facts: facts, against: against)
        }
    }

    public func followUps(_ caseId: Int64) throws -> [FollowUp] {
        try read("SELECT id,case_id,link,question,tool,argument,status,result FROM followups WHERE case_id=$p0 ORDER BY status='open' DESC, id", caseId) { r in
            FollowUp(id: r.int64(0), caseId: r.int64(1), link: r.int64(2), question: r.string(3), tool: r.string(4), argument: r.string(5), status: r.string(6), result: r.string(7))
        }
    }

    /// Tools that look up one name in a register; a list of keywords finds nothing there.
    static let namedTools: Set<String> = [
        "spending", "donations", "lobbying", "companies", "filings", "offshore", "sanctions",
        "nonprofits", "ties", "profile", "wiki", "known", "domain", "place", "images",
    ]
    static let yearOnly = Rx(#"^\d{4}$"#)
    static let yearRx = Rx(#"\s*\(?\b(1[89]|20)\d{2}\b\)?"#)

    /// What a follow-up's tool should be given: one name for a register lookup (the first of
    /// a list, without years), a short query otherwise.
    public static func followUpArgument(_ tool: String, _ argument: String?) -> String {
        let text = DotnetText.trim(DotnetText.trim(Regexes.whitespace.replace(argument ?? "", " ")), "\"“”")
        if namedTools.contains(tool) {
            let parts = text.split(whereSeparator: { ",|;/".contains($0) }).map { DotnetText.trim(String($0)) }.filter { !$0.isEmpty }
            let first = parts.first { !yearOnly.isMatch($0) } ?? ""
            return DotnetText.trim(yearRx.replace(first, ""))
        }
        if tool == "open" || tool == "fetch" || tool == "archive" { return text }
        let words = text.replacingOccurrences(of: "|", with: " ").replacingOccurrences(of: ",", with: " ").split(separator: " ", omittingEmptySubsequences: true)
        return words.prefix(10).joined(separator: " ")
    }

    public func addFollowUp(_ caseId: Int64, _ link: Int64, _ question: String, _ tool: String, _ argument: String) throws {
        let arg = Desk.followUpArgument(tool, argument)
        if DotnetText.length(arg) < 2 { return }
        // The same lookup asked twice in different words runs once.
        if try !read("SELECT 1 FROM followups WHERE case_id=$p0 AND tool=$p1 AND lower(argument)=lower($p2)", caseId, tool, arg, map: { _ in 1 }).isEmpty {
            return
        }
        try exec("INSERT OR IGNORE INTO followups(case_id,link,question,tool,argument) VALUES($p0,$p1,$p2,$p3,$p4)", caseId, link, DotnetText.trim(question), tool, arg)
    }

    public func finishFollowUp(_ id: Int64, _ result: String) throws {
        try exec("UPDATE followups SET status='done',result=$p1 WHERE id=$p0", id, result)
    }

    public func dropFollowUp(_ id: Int64) throws {
        try exec("DELETE FROM followups WHERE id=$p0", id)
    }
}
