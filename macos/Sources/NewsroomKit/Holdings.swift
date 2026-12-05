// What the newsroom holds: source kinds, confidentiality, search and browse, parties,
// editing facts, collections, watched searches and kept copies (windows/Newsroom/Holdings.cs).
import Foundation

/// One thing the newsroom holds, as a search or browse result.
public struct Hit: Sendable, Equatable {
    /// source, passage, fact or party
    public let kind: String
    /// The source, passage, fact or party id.
    public let id: Int64
    /// The source it comes from (0 for a party).
    public let source: Int64
    public let title: String
    public let text: String
    public let date: String
    public let score: Double
}

/// What to narrow a search to. Empty or zero means any.
public struct Narrow: Sendable, Equatable {
    public var kind: String
    public var year: Int
    public var caseId: Int64
    public var trusted: Bool
    public var confidential: Bool

    public init(kind: String = "", year: Int = 0, caseId: Int64 = 0, trusted: Bool = false, confidential: Bool = true) {
        self.kind = kind
        self.year = year
        self.caseId = caseId
        self.trusted = trusted
        self.confidential = confidential
    }
}

/// A named collection (`Collection` in the C#; renamed so it does not hide Swift's `Collection`).
public struct KeptCollection: Sendable, Equatable {
    public let id: Int64
    public let name: String
    public let count: Int
    public let created: String
}

/// Something kept in a collection: a source, passage, fact, party or link, with a note.
public struct Kept: Sendable, Equatable {
    public let id: Int64
    public let collection: Int64
    public let kind: String
    public let ref: Int64
    public let note: String
    public let position: Int
}

/// A search the newsroom keeps running against what comes in.
public struct Watch: Sendable, Equatable {
    public let id: Int64
    public let query: String
    public let seen: Int64
    public let created: String
}

/// A dated copy of a source as it stood when it was cited.
public struct Snapshot: Sendable, Equatable {
    public let id: Int64
    public let article: Int64
    public let taken: String
    public let sha256: String
    public let file: String
    public let archive: String
}

/// A party with how much is on file about it.
public struct PartyRow: Sendable, Equatable {
    public let id: Int64
    public let name: String
    public let kind: String
    public let facts: Int
    public let sources: Int
}

/// Where a source came from, which decides how it is shown and how far it may travel.
public enum SourceKinds {
    public static let wire = "wire", web = "web", reference = "reference", record = "record", document = "document", paper = "paper", file = "file"

    public static let all: [(key: String, label: String)] = [
        (wire, "News and wire"),
        (web, "Web pages"),
        (reference, "Reference"),
        (record, "Public records"),
        (document, "Documents"),
        (paper, "Research papers"),
        (file, "Your files"),
    ]

    public static func label(_ kind: String) -> String { all.first { $0.key == kind }?.label ?? "Sources" }

    static let records = [
        "usaspending.gov", "fec.gov", "lda.gov", "lda.senate.gov", "sec.gov", "gleif.org", "icij.org/offshoreleaks", "offshoreleaks.icij.org",
        "treasury.gov", "ofac", "projects.propublica.org/nonprofits", "federalregister.gov", "regulations.gov", "govinfo.gov",
        "congress.gov", "courtlistener.com", "littlesis.org", "rdap", "opensanctions.org",
    ]
    static let documents = ["documentcloud.org", "archive.org/details", "archive.org/stream", "loc.gov", "chroniclingamerica"]
    static let papers = ["openalex.org", "pubmed", "ncbi.nlm.nih.gov", "arxiv.org", "doi.org", "crossref.org"]
    static let references = ["wikipedia.org", "wikidata.org", "openstreetmap.org", "wikimedia.org"]
    static let newsRx = Rx(#"/(news|world|politics|article|story|\d{4}/\d{2}/)"#)

    /// Kind of a source, from where it lives.
    public static func of(_ a: Article) -> String {
        if DotnetText.startsWithIgnoreCase(a.url, "file:") { return file }
        let url = DotnetText.lowerInvariant(a.url)
        if records.contains(where: { DotnetText.containsOrdinal(url, $0) }) { return record }
        if documents.contains(where: { DotnetText.containsOrdinal(url, $0) }) { return document }
        if papers.contains(where: { DotnetText.containsOrdinal(url, $0) }) { return paper }
        if references.contains(where: { DotnetText.containsOrdinal(url, $0) }) { return reference }
        return DotnetText.length(a.date) >= 4 && !DotnetText.containsOrdinal(url, "web.archive.org") && looksLikeNews(url) ? wire : web
    }

    static func looksLikeNews(_ url: String) -> Bool {
        newsRx.isMatch(url) || DotnetText.containsOrdinal(url, "bbc.") || DotnetText.containsOrdinal(url, "theguardian.")
            || DotnetText.containsOrdinal(url, "propublica.org") || DotnetText.containsOrdinal(url, "icij.org")
    }

    /// The year a source was published, when its date says.
    public static func year(_ date: String) -> Int {
        guard DotnetText.length(date) >= 4 else { return 0 }
        let head = DotnetText.prefix(date, 4)
        // int.TryParse: optional sign and surrounding whitespace, ASCII digits.
        guard let y = Int(DotnetText.trim(head)), y > 1700, y < 2200 else { return 0 }
        return y
    }
}

extension Desk {
    func openHoldings() throws {
        try exec(Schema.holdings)
    }

    // ---- Sources ----------------------------------------------------------------------

    /// Sources a web investigation may see: everything but what is marked confidential.
    public func shareable() throws -> [Article] {
        let secret = try confidential()
        return try articles().filter { !secret.contains($0.id) }
    }

    public func confidential() throws -> Set<Int64> {
        Set(try read("SELECT article FROM source_info WHERE confidential=1") { $0.int64(0) })
    }

    public func isConfidential(_ article: Int64) throws -> Bool {
        try !read("SELECT 1 FROM source_info WHERE article=$p0 AND confidential=1", article) { _ in 1 }.isEmpty
    }

    public func setConfidential(_ article: Int64, _ confidential: Bool) throws {
        try exec("INSERT INTO source_info(article,confidential) VALUES($p0,$p1) ON CONFLICT(article) DO UPDATE SET confidential=excluded.confidential", article, confidential ? 1 : 0)
    }

    /// Records where an imported file came from and its fingerprint, to spot it if it comes in again.
    public func setOrigin(_ article: Int64, _ origin: String, _ sha256: String, _ confidential: Bool) throws {
        try exec(
            "INSERT INTO source_info(article,confidential,origin,sha256) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(article) DO UPDATE SET confidential=excluded.confidential,origin=excluded.origin,sha256=excluded.sha256",
            article, confidential ? 1 : 0, origin, sha256)
    }

    /// Stores a file from this computer as a source. Its address is the file's own `file:` URI.
    @discardableResult
    public func keepFile(_ title: String, _ path: String, _ body: String, _ date: String) throws -> Article {
        let uri = WebAddress.fileUri(path)
        var kept: Article?
        try batch {
            let changed = try exec(
                "INSERT INTO articles(title,url,body,date) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(url) DO UPDATE SET title=excluded.title,body=excluded.body,date=excluded.date WHERE excluded.body<>articles.body",
                title, uri, body, date) > 0
            let k = try read("SELECT * FROM articles WHERE url=$p0", uri, map: Desk.readArticle).first!
            if changed { try chunk(k.id, k.title, k.body) }
            kept = k
        }
        return kept!
    }

    public func sourceWithFingerprint(_ sha256: String) throws -> Int64 {
        try read("SELECT article FROM source_info WHERE sha256=$p0", sha256) { $0.int64(0) }.first ?? 0
    }

    public func originOf(_ article: Int64) throws -> String {
        try read("SELECT origin FROM source_info WHERE article=$p0", article) { $0.string(0) }.first ?? ""
    }

    /// Which cases use each source.
    public func casesBySource() throws -> [Int64: [Int64]] {
        var map: [Int64: [Int64]] = [:]
        for c in try cases() {
            for s in try caseSources(c.id) { map[s, default: []].append(c.id) }
        }
        return map
    }

    /// Removes a source and everything drawn from it. Cases that cite it keep their quotes.
    public func forget(_ article: Int64) throws {
        try batch {
            for table in ["passages WHERE article", "facts WHERE source", "facts_read WHERE source", "mentions WHERE source", "mentions_read WHERE source", "misspellings WHERE source", "misspellings_read WHERE source", "case_sources WHERE source", "source_info WHERE article", "snapshots WHERE article", "exhibits WHERE source", "vectors WHERE source"] {
                try exec("DELETE FROM \(table)=$p0", article)
            }
            try exec("DELETE FROM collection_items WHERE kind='source' AND ref=$p0", article)
            try exec("DELETE FROM articles WHERE id=$p0", article)
        }
    }

    // ---- Search and browse ------------------------------------------------------------

    /// Searches everything held, by words and by meaning. With no query, lists what is held,
    /// newest first. Modes: everything, sources, passages, facts, parties.
    public func search(_ query: String, _ vector: [Float]?, _ mode: String, _ narrow: Narrow, _ limit: Int = 60) throws -> [Hit] {
        let query = DotnetText.trim(query)
        let list = try articles()
        var articles: [Int64: Article] = [:]
        for a in list { articles[a.id] = a }
        let secret = try confidential()
        let byCase: Set<Int64>? = narrow.caseId > 0 ? Set(try caseSources(narrow.caseId)) : nil
        func allowed(_ source: Int64) -> Bool {
            guard let a = articles[source] else { return false }
            if !narrow.confidential && secret.contains(source) { return false }
            if !narrow.kind.isEmpty && SourceKinds.of(a) != narrow.kind { return false }
            if let byCase, !byCase.contains(source) { return false }
            return true
        }
        func inYear(_ date: String) -> Bool { narrow.year == 0 || SourceKinds.year(date) == narrow.year }
        var hits: [Hit] = []

        if mode == "everything" || mode == "parties" {
            for p in try parties(query, mode == "parties" ? limit : 4) {
                hits.append(Hit(kind: "party", id: p.id, source: 0, title: p.name,
                                text: "\(p.facts) fact\(p.facts == 1 ? "" : "s") from \(p.sources) source\(p.sources == 1 ? "" : "s")",
                                date: "", score: Double(1000 + p.facts)))
            }
        }

        if mode == "everything" || mode == "sources" || mode == "passages" {
            if query.isEmpty {
                for a in list.filter({ allowed($0.id) && inYear($0.date) }).prefix(max(0, limit)) {
                    hits.append(Hit(kind: "source", id: a.id, source: a.id, title: a.title, text: Desk.lead(a.body), date: a.date, score: 0))
                }
            } else {
                let found = try find(query, vector, 240).filter { allowed($0.passage.article) && inYear(articles[$0.passage.article]!.date) }
                if mode == "passages" {
                    for p in found.prefix(max(0, limit)) {
                        let a = articles[p.passage.article]!
                        hits.append(Hit(kind: "passage", id: p.passage.id, source: p.passage.article, title: a.title, text: p.passage.text, date: a.date, score: p.score))
                    }
                } else {
                    // GroupBy keeps groups in order of first appearance.
                    var order: [Int64] = []
                    var groups: [Int64: [(passage: Passage, score: Double)]] = [:]
                    for p in found {
                        if groups[p.passage.article] == nil { order.append(p.passage.article) }
                        groups[p.passage.article, default: []].append(p)
                    }
                    for key in order.prefix(max(0, limit)) {
                        let g = groups[key]!
                        let a = articles[key]!
                        hits.append(Hit(kind: "source", id: a.id, source: a.id, title: a.title, text: g[0].passage.text, date: a.date, score: g.reduce(0) { $0 + $1.score }))
                    }
                }
            }
        }

        if mode == "facts" || (mode == "everything" && !query.isEmpty) {
            let facts = try findFacts(query, vector, mode == "facts" ? limit * 2 : 12)
                .filter { allowed($0.source) && (narrow.year == 0 || SourceKinds.year($0.date) == narrow.year) }
                .filter { !narrow.trusted || $0.status == "accepted" || $0.status == "record" }
            for f in facts.prefix(max(0, mode == "facts" ? limit : 8)) {
                hits.append(Hit(kind: "fact", id: f.id, source: f.source, title: f.sentence, text: f.quote, date: f.date, score: 0))
            }
        }
        return hits
    }

    static func lead(_ body: String) -> String {
        let text = DotnetText.trim(Regexes.whitespace.replace(body, " "))
        return DotnetText.length(text) > 320 ? DotnetText.prefix(text, 320) + "…" : text
    }

    /// Facts whose parties or quotation match the words, then those nearest in meaning.
    public func findFacts(_ query: String, _ vector: [Float]?, _ limit: Int) throws -> [Fact] {
        if query.isEmpty {
            return try read(Desk.factColumns + " WHERE f.status<>'rejected' ORDER BY f.id DESC LIMIT $p0", limit, map: Desk.readFact)
        }
        let terms = Array(Index.terms(query).prefix(6))
        var found: [Fact] = []
        if !terms.isEmpty {
            let clause = terms.indices.map { i in
                "(lower(f.quote) LIKE $p\(i) OR lower(s.name) LIKE $p\(i) OR lower(ifnull(o.name,'')) LIKE $p\(i) OR lower(f.value) LIKE $p\(i))"
            }.joined(separator: " AND ")
            found = try read(Desk.factColumns + " WHERE f.status<>'rejected' AND \(clause) ORDER BY f.date DESC LIMIT \(limit)",
                             values: terms.map { "%\($0)%" }, map: Desk.readFact)
        }
        if let vector, vec, found.count < limit {
            let near = try nearest(true, vector, limit).filter { $0.distance < 0.45 }.map(\.id)
            let seen = Set(found.map(\.id))
            found += try factsByIds(near.filter { !seen.contains($0) }).filter { $0.status != "rejected" }
        }
        return Array(found.prefix(max(0, limit)))
    }

    static func readParty(_ r: Row) -> PartyRow {
        PartyRow(id: r.int64(0), name: r.string(1), kind: r.string(2), facts: r.int(3), sources: r.int(4))
    }

    /// Parties whose names match, most documented first; all of them with no query.
    public func parties(_ query: String, _ limit: Int) throws -> [PartyRow] {
        let counts = "SELECT a.id,a.name,a.kind,(SELECT count(*) FROM facts f WHERE (f.subject=a.id OR f.object=a.id) AND f.status<>'rejected') n,(SELECT count(DISTINCT source) FROM facts f WHERE (f.subject=a.id OR f.object=a.id) AND f.status<>'rejected') s FROM actors a"
        let key = Desk.nameKey(query)
        let rows = DotnetText.length(key) < 2
            ? try read(counts + " ORDER BY n DESC LIMIT $p0", limit, map: Desk.readParty)
            : try read(counts + " WHERE a.id IN (SELECT actor FROM aliases WHERE alias LIKE $p0) OR a.key LIKE $p0 ORDER BY n DESC LIMIT $p1", "%\(key)%", limit, map: Desk.readParty)
        return rows.filter { $0.facts > 0 }
    }

    public func party(_ id: Int64) throws -> PartyRow? {
        if let p = try parties("", Int(Int32.max)).first(where: { $0.id == id }) { return p }
        return try actorById(id).map { PartyRow(id: $0.id, name: $0.name, kind: $0.kind, facts: 0, sources: 0) }
    }

    /// The names a party is on file under, as stored (lower case, without titles).
    public func aliases(_ actor: Int64) throws -> [String] {
        try read("SELECT alias FROM aliases WHERE actor=$p0 AND alias NOT LIKE '~%' ORDER BY length(alias) DESC", actor) { $0.string(0) }
    }

    /// Takes a name back out of a party it was wrongly merged into. The name becomes a party
    /// of its own, and facts whose quotation uses that name and not the party's own name go
    /// with it.
    public func split(_ actor: Int64, _ alias: String) throws -> Int64 {
        guard let party = try actorById(actor) else { throw NewsroomError.invalidOperation("That party is no longer on file.") }
        if Desk.nameKey(party.name) == alias {
            throw NewsroomError.invalidOperation("That is the party's own name. Split off one of its other names.")
        }
        let name = DotnetText.titleCase(alias)
        var fresh: Int64 = 0
        try batch {
            fresh = try insert("INSERT INTO actors(name,kind,key) VALUES($p0,$p1,$p2) ON CONFLICT(key) DO UPDATE SET name=excluded.name",
                               name, party.kind, alias + "#" + DotnetText.prefix(DotnetText.guidN(), 6))
            try exec("UPDATE aliases SET actor=$p1 WHERE alias=$p0", alias, fresh)
            for f in try factsAbout(actor) {
                if !Facts.named(alias, f.quote, party.kind == "person") || Facts.named(party.name, f.quote, party.kind == "person") { continue }
                if f.subject == actor {
                    try exec("UPDATE OR IGNORE facts SET subject=$p1,embedded=0 WHERE id=$p0", f.id, fresh)
                } else {
                    try exec("UPDATE OR IGNORE facts SET object=$p1,embedded=0 WHERE id=$p0", f.id, fresh)
                }
            }
        }
        return fresh
    }

    /// Joins two parties the newsroom has as separate, keeping the first's name.
    public func merge(_ keep: Int64, _ other: Int64) throws {
        if keep == other { return }
        try batch {
            try exec("UPDATE actors SET fine=(SELECT fine FROM actors WHERE id=$p0) WHERE id=$p1 AND fine=''", other, keep)
            try exec("UPDATE OR IGNORE facts SET subject=$p1 WHERE subject=$p0", other, keep)
            try exec("UPDATE OR IGNORE facts SET object=$p1 WHERE object=$p0", other, keep)
            try exec("DELETE FROM facts WHERE subject=$p0 OR object=$p0", other)
            try exec("UPDATE aliases SET actor=$p1 WHERE actor=$p0", other, keep)
            try exec("DELETE FROM actors WHERE id=$p0", other)
        }
    }

    // ---- Editing facts ----------------------------------------------------------------

    /// Corrects a fact. An editor's correction counts as checked.
    public func editFact(_ id: Int64, _ relation: String, _ other: String, _ otherKind: String, _ date: String) throws {
        guard let fact = try factsByIds([id]).first else { throw NewsroomError.invalidOperation("That fact is no longer on file.") }
        let party = Desk.kinds.contains(otherKind)
        let obj = party ? try resolve(other, otherKind, fact.source) : 0
        if party && obj == 0 { throw NewsroomError.argument("Name the other party.") }
        try exec(
            "UPDATE OR REPLACE facts SET relation=$p1,object=$p2,value=$p3,date=$p4,status='accepted',origin=CASE WHEN origin='record' THEN 'record' ELSE 'editor' END,embedded=0 WHERE id=$p0",
            id, relation, obj, party ? "" : DotnetText.trim(other), Facts.day(date))
    }

    static let editorPlainRx = Regexes.whitespace

    /// Adds a fact an editor read in a source. The quotation must be in the source, so every
    /// fact on file can be traced to words someone actually wrote.
    @discardableResult
    public func addEditorFact(_ subject: String, _ subjectKind: String, _ relation: String, _ other: String, _ otherKind: String, _ date: String, _ source: Article, _ quote: String?) throws -> Int64 {
        // An editor pastes the words, so they must be there: no loose matching to a nearby sentence.
        func plain(_ s: String) -> String {
            let swapped = s.replacingOccurrences(of: "’", with: "'").replacingOccurrences(of: "‘", with: "'")
                .replacingOccurrences(of: "“", with: "\"").replacingOccurrences(of: "”", with: "\"")
            return DotnetText.trim(DotnetText.trim(Regexes.whitespace.replace(swapped, " ")), "\"")
        }
        let wanted = plain(quote ?? "")
        let whole = plain(source.title + " " + source.body)
        let at = DotnetText.length(wanted) >= 12 ? DotnetText.indexOfIgnoreCase(whole, wanted) : -1
        if at < 0 { throw NewsroomError.argument("That quotation is not in the source. Copy the sentence exactly as it appears.") }
        let exact = DotnetText.substring(whole, at, DotnetText.length(wanted))
        let s = try resolve(subject, subjectKind, source.id)
        let party = Desk.kinds.contains(otherKind)
        let o = party ? try resolve(other, otherKind, source.id) : 0
        if s == 0 || (party && o == 0) || (!party && DotnetText.trim(other).isEmpty) {
            throw NewsroomError.argument("Name both parties.")
        }
        let id = try addFact(s, relation, o, party ? "" : other, Facts.day(date), source.id, exact, "editor")
        if id > 0 { try judgeFact(id, true) }
        return id
    }

    // ---- Resurfacing ------------------------------------------------------------------

    /// Facts in sources no case uses yet that involve parties of an open case: material that
    /// came in for nothing in particular and now matters.
    public func resurfaced(_ limit: Int) throws -> [(caseFile: CaseFile, fact: Fact)] {
        let used = try casesBySource()
        var found: [(caseFile: CaseFile, fact: Fact)] = []
        let all = try allFacts()
        for c in try cases() where c.status == "Review" {
            let sources = Set(try caseSources(c.id))
            let parties = Set(all.filter { sources.contains($0.source) }.flatMap { [$0.subject, $0.object] }.filter { $0 > 0 })
            let picked = Desk.stableDescending(all.filter { used[$0.source] == nil && (parties.contains($0.subject) || parties.contains($0.object)) }) { $0.id }
            for f in picked.prefix(3) { found.append((c, f)) }
        }
        return Array(Desk.stableDescending(found) { $0.fact.id }.prefix(max(0, limit)))
    }

    /// `OrderByDescending`: a stable sort, ties keep their order.
    static func stableDescending<T, K: Comparable>(_ items: [T], _ key: (T) -> K) -> [T] {
        items.enumerated().sorted { a, b in
            let ka = key(a.element), kb = key(b.element)
            return ka != kb ? ka > kb : a.offset < b.offset
        }.map(\.element)
    }

    /// `OrderBy`: a stable sort, ties keep their order.
    static func stableAscending<T, K: Comparable>(_ items: [T], _ key: (T) -> K) -> [T] {
        items.enumerated().sorted { a, b in
            let ka = key(a.element), kb = key(b.element)
            return ka != kb ? ka < kb : a.offset < b.offset
        }.map(\.element)
    }

    // ---- Collections ------------------------------------------------------------------

    public func collections() throws -> [KeptCollection] {
        try read("SELECT c.id,c.name,(SELECT count(*) FROM collection_items i WHERE i.collection=c.id),c.created FROM collections c ORDER BY c.id") { r in
            KeptCollection(id: r.int64(0), name: r.string(1), count: r.int(2), created: r.string(3))
        }
    }

    @discardableResult
    public func addCollection(_ name: String) throws -> Int64 {
        let n = DotnetText.trim(name)
        return try insert("INSERT INTO collections(name) VALUES($p0)", n.isEmpty ? "Untitled collection" : n)
    }

    public func renameCollection(_ id: Int64, _ name: String) throws {
        try exec("UPDATE collections SET name=$p1 WHERE id=$p0", id, DotnetText.trim(name))
    }

    public func deleteCollection(_ id: Int64) throws {
        try batch {
            try exec("DELETE FROM collection_items WHERE collection=$p0", id)
            try exec("DELETE FROM collections WHERE id=$p0", id)
        }
    }

    public func items(_ collection: Int64) throws -> [Kept] {
        try read("SELECT id,collection,kind,ref,note,position FROM collection_items WHERE collection=$p0 ORDER BY position,id", collection) { r in
            Kept(id: r.int64(0), collection: r.int64(1), kind: r.string(2), ref: r.int64(3), note: r.string(4), position: r.int(5))
        }
    }

    /// Adds things to a collection, at the end. Returns how many were new to it.
    @discardableResult
    public func addToCollection(_ collection: Int64, _ things: [(kind: String, ref: Int64)]) throws -> Int {
        var added = 0
        try batch {
            var next = try read("SELECT ifnull(max(position),0)+1 FROM collection_items WHERE collection=$p0", collection) { $0.int(0) }.first!
            for (kind, id) in things {
                added += try exec("INSERT OR IGNORE INTO collection_items(collection,kind,ref,position) VALUES($p0,$p1,$p2,$p3)", collection, kind, id, next)
                next += 1
            }
        }
        return added
    }

    public func noteItem(_ item: Int64, _ note: String) throws {
        try exec("UPDATE collection_items SET note=$p1 WHERE id=$p0", item, DotnetText.trim(note))
    }

    public func removeItem(_ item: Int64) throws {
        try exec("DELETE FROM collection_items WHERE id=$p0", item)
    }

    /// Moves an item up (negative) or down (positive) within its collection.
    public func moveItem(_ item: Int64, _ by: Int) throws {
        let col = try read("SELECT collection FROM collection_items WHERE id=$p0", item) { $0.int64(0) }.first ?? 0
        var list = try items(col)
        let at = list.firstIndex { $0.id == item } ?? -1
        // Math.Clamp(at + by, 0, Count - 1); an empty list gives max < min, which .NET rejects,
        // but then `at` is -1 and nothing moves.
        if at < 0 { return }
        let to = min(max(at + by, 0), list.count - 1)
        if to == at { return }
        let moving = list.remove(at: at)
        list.insert(moving, at: to)
        try batch {
            for (i, k) in list.enumerated() {
                try exec("UPDATE collection_items SET position=$p1 WHERE id=$p0", k.id, i)
            }
        }
    }

    // ---- Watched searches -------------------------------------------------------------

    public func watches() throws -> [Watch] {
        try read("SELECT id,query,seen,created FROM watches ORDER BY id") { r in
            Watch(id: r.int64(0), query: r.string(1), seen: r.int64(2), created: r.string(3))
        }
    }

    public func addWatch(_ query: String) throws {
        try exec("INSERT OR IGNORE INTO watches(query,seen) VALUES($p0,(SELECT ifnull(max(id),0) FROM articles))", DotnetText.trim(query))
    }

    public func dropWatch(_ id: Int64) throws {
        try exec("DELETE FROM watches WHERE id=$p0", id)
    }

    /// Marks everything held now as seen for a watched search.
    public func seenWatch(_ id: Int64) throws {
        try exec("UPDATE watches SET seen=(SELECT ifnull(max(id),0) FROM articles) WHERE id=$p0", id)
    }

    /// Sources that arrived after a watch was last looked at and match its words.
    public func fresh(_ w: Watch) throws -> Int {
        let terms = Array(Index.terms(w.query).prefix(8))
        if terms.isEmpty { return 0 }
        let match = terms.map { "\"" + $0.replacingOccurrences(of: "\"", with: "") + "\"" }.joined(separator: " AND ")
        return try read("SELECT count(DISTINCT p.article) FROM passage_text t JOIN passages p ON p.id=t.rowid WHERE passage_text MATCH $p0 AND p.article>$p1", match, w.seen) { $0.int(0) }.first ?? 0
    }

    // ---- Kept copies ------------------------------------------------------------------

    public func addSnapshot(_ article: Int64, _ taken: String, _ sha256: String, _ file: String, _ archive: String) throws {
        try exec("INSERT INTO snapshots(article,taken,sha256,file,archive) VALUES($p0,$p1,$p2,$p3,$p4)", article, taken, sha256, file, archive)
    }

    public func snapshots(_ article: Int64) throws -> [Snapshot] {
        try read("SELECT id,article,taken,sha256,file,archive FROM snapshots WHERE article=$p0 ORDER BY taken DESC", article) { r in
            Snapshot(id: r.int64(0), article: r.int64(1), taken: r.string(2), sha256: r.string(3), file: r.string(4), archive: r.string(5))
        }
    }

    /// A consistent copy of the whole database, safe to take while the app runs.
    public func copyDatabase(_ path: String) throws {
        if FileManager.default.fileExists(atPath: path) { try FileManager.default.removeItem(atPath: path) }
        try exec("VACUUM INTO $p0", path)
    }
}
