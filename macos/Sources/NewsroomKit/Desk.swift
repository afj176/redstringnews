// The newsroom's memory: one SQLite database (desk.sqlite3) created exactly as
// shared/schema/desk.sql specifies. Mirrors windows/Newsroom/Desk.cs; the rest of `Desk`
// lives in Memory.swift and Holdings.swift, as the C# partial class does.
import CSQLite
import Foundation

// ---- Records ------------------------------------------------------------------------------

/// A source: a web page, wire story, record, paper or one of the reporter's own files.
public struct Article: Sendable, Equatable, Hashable {
    public let id: Int64
    public let title: String
    /// A normalised http(s) address, or a `file:` URI for an imported file.
    public let url: String
    public let body: String
    /// Free text: ISO "O" for wire, manual and imports, `YYYY-MM-DD`/`YYYY-MM` for papers.
    public let date: String
    /// The `feeds.id` whose refresh or backfill stored it; 0 = unknown (scores.md 1.1).
    public var feed: Int64 = 0
    /// UTC "O" when a refresh or backfill first stored it; "" otherwise.
    public var seen = ""
    /// A wire item's outbound links, joined by `\n` (scores.md 1.2).
    public var links = ""

    public init(id: Int64, title: String, url: String, body: String, date: String, feed: Int64 = 0, seen: String = "", links: String = "") {
        self.id = id
        self.title = title
        self.url = url
        self.body = body
        self.date = date
        self.feed = feed
        self.seen = seen
        self.links = links
    }

    /// Where it lives, for display: `your files` for a file, else the host without `www.`.
    public var domain: String {
        if DotnetText.startsWithIgnoreCase(url, "file:") { return "your files" }
        guard let u = WebAddress.parse(url) else { return "" }
        return u.idnHost.replacingOccurrences(of: "www.", with: "")
    }
}

/// One claim of a draft, with the source it cites and the exact quotation.
public struct Claim: Sendable, Equatable {
    public var text: String
    /// `articles.id` of the cited source.
    public var source: Int64
    public var quote: String

    public init(text: String, source: Int64, quote: String) {
        self.text = text
        self.source = source
        self.quote = quote
    }

    public func toJSON() -> JSONValue { .obj(("Text", .string(text)), ("Source", .int(source)), ("Quote", .string(quote))) }

    public init(json: JSONValue) {
        text = json["Text"]?.string ?? ""
        source = json["Source"]?.int ?? 0
        quote = json["Quote"]?.string ?? ""
    }
}

/// A person, organization, place, thing or event the story is about.
public struct Subject: Sendable, Equatable {
    public var name: String
    public var kind: String
    public var role: String

    public init(name: String, kind: String, role: String) {
        self.name = name
        self.kind = kind
        self.role = role
    }

    public func toJSON() -> JSONValue { .obj(("Name", .string(name)), ("Kind", .string(kind)), ("Role", .string(role))) }

    public init(json: JSONValue) {
        name = json["Name"]?.string ?? ""
        kind = json["Kind"]?.string ?? ""
        role = json["Role"]?.string ?? ""
    }
}

/// A case's story: headline, summary, cited claims, the open question and its subjects.
/// Stored as JSON in `cases.draft` with properties in this order (data.md 4.2).
public struct Draft: Sendable, Equatable {
    public var title: String
    public var summary: String
    public var claims: [Claim]
    public var openQuestion: String
    /// Nil for drafts saved before subjects existed (absent, not an empty list).
    public var subjects: [Subject]?

    public init(title: String, summary: String, claims: [Claim], openQuestion: String, subjects: [Subject]? = nil) {
        self.title = title
        self.summary = summary
        self.claims = claims
        self.openQuestion = openQuestion
        self.subjects = subjects
    }

    public func toJSON() -> JSONValue {
        .obj(
            ("Title", .string(title)),
            ("Summary", .string(summary)),
            ("Claims", .array(claims.map { $0.toJSON() })),
            ("OpenQuestion", .string(openQuestion)),
            ("Subjects", subjects.map { .array($0.map { $0.toJSON() }) } ?? .null))
    }

    /// The stored JSON text (`JsonSerializer.Serialize(draft)`).
    public var json: String { DotnetJSON.encode(toJSON()) }

    public init(json: JSONValue) {
        title = json["Title"]?.string ?? ""
        summary = json["Summary"]?.string ?? ""
        claims = json["Claims"]?.array?.map(Claim.init(json:)) ?? []
        openQuestion = json["OpenQuestion"]?.string ?? ""
        subjects = json["Subjects"]?.array?.map(Subject.init(json:))
    }

    /// `JsonSerializer.Deserialize<Draft>(text)`: nil for JSON `null`.
    public static func parse(_ text: String) throws -> Draft? {
        let v = try DotnetJSON.parse(text)
        return v.isNull ? nil : Draft(json: v)
    }
}

/// A subject pinned to a case board, with its picture and the picture's attribution.
public struct Figure: Sendable, Equatable {
    public let id: Int64
    public let caseId: Int64
    public let name: String
    public let kind: String
    public let role: String
    /// Absolute path of the picture, or "".
    public let file: String
    public let credit: String
    public let license: String
    public let page: String
    public let origin: String
    public let confirmed: Bool

    /// The picture file exists on this computer (`HasPicture`). See `Desk.locate` for
    /// pictures restored from another computer.
    public var hasPicture: Bool { !file.isEmpty && FileManager.default.fileExists(atPath: file) }
}

/// One named individual in a case and where the legal review stands for them.
public struct Person: Sendable, Equatable {
    public var name: String
    public var role: String
    /// `pending`, `cleared` or `flagged`.
    public var legal: String

    public init(name: String, role: String, legal: String) {
        self.name = name
        self.role = role
        self.legal = legal
    }

    public func toJSON() -> JSONValue { .obj(("Name", .string(name)), ("Role", .string(role)), ("Legal", .string(legal))) }

    public init(json: JSONValue) {
        name = json["Name"]?.string ?? ""
        role = json["Role"]?.string ?? ""
        legal = json["Legal"]?.string ?? ""
    }
}

/// A board position.
public struct Spot: Sendable, Equatable {
    public var x: Double
    public var y: Double
    public init(x: Double, y: Double) {
        self.x = x
        self.y = y
    }
}

/// Board positions by node key, in insertion order (which decides the stored JSON).
public struct Layout: Sendable, Equatable {
    public private(set) var keys: [String] = []
    private var values: [String: Spot] = [:]

    public init() {}

    public subscript(key: String) -> Spot? {
        get { values[key] }
        set {
            if let newValue {
                if values[key] == nil { keys.append(key) }
                values[key] = newValue
            } else if values.removeValue(forKey: key) != nil {
                keys.removeAll { $0 == key }
            }
        }
    }

    public var isEmpty: Bool { keys.isEmpty }
    public var count: Int { keys.count }
}

/// Editor-owned state: claim rulings, named individuals and board layout (`cases.meta`).
public struct CaseMeta: Sendable, Equatable {
    /// The ruling for each claim: `verified`, `unverified` or `disputed`.
    public var states: [String] = []
    public var people: [Person] = []
    public var layout = Layout()

    public init(states: [String] = [], people: [Person] = [], layout: Layout = Layout()) {
        self.states = states
        self.people = people
        self.layout = layout
    }

    /// The ruling for claim `i`; a missing one is `unverified`.
    public func state(_ claim: Int) -> String { claim < states.count ? states[claim] : "unverified" }

    public func verified(_ claims: Int) -> Int { (0..<max(0, claims)).filter { state($0) == "verified" }.count }

    public func toJSON() -> JSONValue {
        .obj(
            ("States", .strings(states)),
            ("People", .array(people.map { $0.toJSON() })),
            ("Layout", .object(layout.keys.map { k in
                let s = layout[k]!
                return JSONMember(k, .obj(("X", .double(s.x)), ("Y", .double(s.y))))
            })))
    }

    public var json: String { DotnetJSON.encode(toJSON()) }

    public init(json: JSONValue) {
        states = json["States"]?.array?.map { $0.string ?? "" } ?? []
        people = json["People"]?.array?.map(Person.init(json:)) ?? []
        var l = Layout()
        for m in json["Layout"]?.members ?? [] {
            l[m.key] = Spot(x: m.value["X"]?.double ?? 0, y: m.value["Y"]?.double ?? 0)
        }
        layout = l
    }
}

/// A case: its draft, where it stands in review, and the editor's state.
public struct CaseFile: Sendable, Equatable {
    public let id: Int64
    public let draft: Draft
    /// `Review`, `Published` or `Shelved`.
    public let status: String
    public let notes: String
    /// The review checklist bitmask (`Desk.checklistDone` when complete).
    public let checks: Int
    public let model: String
    public let date: String
    public let meta: CaseMeta

    /// Percent of claims ruled verified (integer division), 0 with no claims.
    public var factCheck: Int {
        draft.claims.isEmpty ? 0 : 100 * meta.verified(draft.claims.count) / draft.claims.count
    }

    /// Every named individual is cleared (true when there are none).
    public var legalClear: Bool { meta.people.allSatisfy { $0.legal == "cleared" } }
}

public struct Feed: Sendable, Equatable {
    public let id: Int64
    public let url: String
    public let enabled: Bool
    public let status: String
    /// `feed`, `records`, `search`, `watch` or `doc` (sources.md 1.1).
    public var kind = "feed"
    /// The display name; blank means the host (`Desk.sourceName`).
    public var name = ""
    /// The `meta` JSON read as strings (sources.md 1.2).
    public var meta: [String: String] = [:]
    /// UTC "O" when added through `addSource`; "" for older rows.
    public var added = ""
    /// `watch` only: the page text last seen.
    public var seen = ""
    /// Failed refreshes in a row (scores.md 1.3).
    public var fails = 0
    /// UTC "O" of the first failure of the current run of failures, "" when none.
    public var since = ""
    /// UTC "O" of the last successful refresh, "" when none.
    public var ok = ""
    /// A feed address that replaces this one (scores.md 1.4), "" when none.
    public var moved = ""

    public init(id: Int64, url: String, enabled: Bool, status: String, kind: String = "feed", name: String = "",
                meta: [String: String] = [:], added: String = "", seen: String = "",
                fails: Int = 0, since: String = "", ok: String = "", moved: String = "") {
        self.id = id; self.url = url; self.enabled = enabled; self.status = status
        self.kind = kind; self.name = name; self.meta = meta; self.added = added; self.seen = seen
        self.fails = fails; self.since = since; self.ok = ok; self.moved = moved
    }
}

/// One investigation run and its trace.
public struct Run: Sendable, Equatable {
    public let id: Int64
    public let topic: String
    public let model: String
    public let state: String
    public let trace: String
    public let date: String
    /// The case the run saved, 0 when none (scores.md 1.5).
    public var caseId: Int64 = 0
}

/// Media attached to a source, with the model's description.
public struct Exhibit: Sendable, Equatable {
    public let id: Int64
    public let source: Int64
    public let file: String
    public let description: String
    public let model: String
}

// ---- The desk ------------------------------------------------------------------------------

/// The newsroom's memory. Open one per data folder; every method is safe to call from any
/// thread (calls are serialised). Methods throw `NewsroomError` for refusals the editor should
/// read and `SQLiteError` for storage failures.
public final class Desk: @unchecked Sendable {
    let lock = NSRecursiveLock()
    var connection: SQLiteConnection?
    var inBatch = false
    var vec = false
    private var embedderValue: (any Embedder)?
    private var vectorIndex: VectorIndex?

    /// The data folder this desk lives in.
    public let root: String

    /// Opens (creating when needed) `<root>/desk.sqlite3` and runs the schema in the order of
    /// shared/schema/desk.sql. Run `Backup.applyPending` and `Protection.applyPending` first.
    public init(_ root: String) throws {
        self.root = root
        try FileManager.default.createDirectory(atPath: root, withIntermediateDirectories: true)
        connection = try SQLiteConnection(path: (root as NSString).appendingPathComponent("desk.sqlite3"))
        do {
            try exec(Schema.core)
            if try read("SELECT name FROM pragma_table_info('cases') WHERE name='meta'", map: { _ in 1 }).isEmpty {
                try exec("ALTER TABLE cases ADD COLUMN meta TEXT DEFAULT '{}'")
            }
            if try read("SELECT name FROM pragma_table_info('runs') WHERE name='date'", map: { _ in 1 }).isEmpty {
                try exec("ALTER TABLE runs ADD COLUMN date TEXT DEFAULT ''")
            }
            for (table, column, definition) in Schema.sourceColumns {
                if try read("SELECT name FROM pragma_table_info('\(table)') WHERE name=$p0", column, map: { _ in 1 }).isEmpty {
                    try exec("ALTER TABLE \(table) ADD COLUMN \(column) \(definition)")
                }
            }
            // Research calls (scores.md 1.5); a year and a bit is kept.
            try exec("CREATE TABLE IF NOT EXISTS calls(id INTEGER PRIMARY KEY,tool TEXT NOT NULL,at TEXT NOT NULL,ok INTEGER NOT NULL,note TEXT DEFAULT '',run INTEGER DEFAULT 0)")
            try exec("DELETE FROM calls WHERE at<$p0", Clock.iso(Date().addingTimeInterval(-400 * 86400)))
            // A run still marked Working belongs to a process that is gone.
            try exec("UPDATE runs SET state='Interrupted' WHERE state='Working'")
            _ = try recheckPictures()
            try openMemory()
            try openHoldings()
            try upgradePictureReaders(onMac: true)
            if try setting("feeds-seeded") != "" {
                try swapUkDefaults()
                return
            }
            for url in Desk.defaultFeeds { try addFeed(url) }
            try set("feeds-seeded", "yes")
            try set("feeds-us", "yes")
        } catch {
            close()
            throw error
        }
    }

    /// The four feeds a new newsroom starts with, in order: American by default.
    public static let defaultFeeds = [
        "https://feeds.npr.org/1001/rss.xml",
        "https://www.pbs.org/newshour/feeds/rss/headlines",
        "https://www.propublica.org/feeds/propublica/main",
        "https://www.icij.org/feed/",
    ]

    /// The UK world feeds older newsrooms were seeded with, and the US feed that takes each one's place.
    static let ukSwaps = [
        ("https://feeds.bbci.co.uk/news/world/rss.xml", "https://feeds.npr.org/1001/rss.xml"),
        ("https://www.theguardian.com/world/rss", "https://www.pbs.org/newshour/feeds/rss/headlines"),
    ]

    /// Once, in a newsroom seeded before the defaults were American: each old UK default still
    /// there is replaced by its US one. One the person removed stays removed, and the stories
    /// already stored are kept.
    func swapUkDefaults() throws {
        if try setting("feeds-us") != "" { return }
        for (old, fresh) in Desk.ukSwaps where try exec("DELETE FROM feeds WHERE url=?", old) > 0 {
            try addFeed(fresh)
        }
        try set("feeds-us", "yes")
    }

    /// Closes the database (`Dispose`). The desk cannot be used afterwards.
    public func close() {
        lock.lock()
        defer { lock.unlock() }
        connection?.close()
        connection = nil
    }

    deinit { connection?.close() }

    /// The embedding model used for search by meaning. The models code supplies it; with
    /// none, searches use words only.
    public var embedder: (any Embedder)? {
        get { lock.lock(); defer { lock.unlock() }; return embedderValue }
        set { lock.lock(); defer { lock.unlock() }; embedderValue = newValue }
    }

    /// The newsroom's search-by-meaning index (`Desk.Vectors`).
    public var vectors: VectorIndex {
        lock.lock()
        defer { lock.unlock() }
        if let vectorIndex { return vectorIndex }
        let v = VectorIndex(desk: self)
        vectorIndex = v
        return v
    }

    // ---- SQL helpers (Exec, Read, Insert in the C#) ------------------------------------

    private func conn() throws -> SQLiteConnection {
        guard let connection else { throw SQLiteError(code: SQLITE_MISUSE, message: "The memory is closed.") }
        return connection
    }

    /// Runs a statement (or batch); returns the rows changed.
    @discardableResult
    func exec(_ sql: String, _ values: SQLBindable...) throws -> Int {
        lock.lock()
        defer { lock.unlock() }
        return try conn().run(sql, values.map(\.sqlValue))
    }

    @discardableResult
    func exec(_ sql: String, values: [SQLBindable]) throws -> Int {
        lock.lock()
        defer { lock.unlock() }
        return try conn().run(sql, values.map(\.sqlValue))
    }

    /// Runs a query and maps each row.
    func read<T>(_ sql: String, _ values: SQLBindable..., map: (Row) throws -> T) throws -> [T] {
        try read(sql, values: values, map: map)
    }

    func read<T>(_ sql: String, values: [SQLBindable], map: (Row) throws -> T) throws -> [T] {
        lock.lock()
        defer { lock.unlock() }
        var rows: [T] = []
        let c = try conn()
        try withoutActuallyEscaping(map) { m in
            _ = try c.run(sql, values.map(\.sqlValue)) { rows.append(try m($0)) }
        }
        return rows
    }

    /// Runs an INSERT with ` RETURNING id` appended and returns the id.
    func insert(_ sql: String, _ values: SQLBindable...) throws -> Int64 {
        try read(sql + " RETURNING id", values: values) { $0.int64(0) }.first ?? 0
    }

    /// Runs `work` in one transaction. Nested calls join the outer one; an error rolls back
    /// and is rethrown.
    public func batch(_ work: () throws -> Void) throws {
        lock.lock()
        defer { lock.unlock() }
        if inBatch {
            try work()
            return
        }
        try exec("BEGIN")
        inBatch = true
        do {
            try work()
            inBatch = false
            try exec("COMMIT")
        } catch {
            inBatch = false
            _ = try? exec("ROLLBACK")
            throw error
        }
    }

    // ---- Settings -----------------------------------------------------------------------

    /// Brings picture reader settings to one form, once per desk (data.md 3): `auto`, `""` for off, or
    /// a path. Before 0.12.1 a Mac stored automatic as `""` and off as `off`, while other systems stored
    /// off as `""`. Each setting's name holds its model's path, which says which system wrote it, so a
    /// desk carried between systems is read as each one meant it.
    public func upgradePictureReaders(onMac: Bool) throws {
        guard try setting("projector-format").isEmpty else { return }
        let blank: [String] = try read("SELECT name FROM settings WHERE name LIKE 'projector:%' AND value=''", map: { $0.string(0) })
        for name in blank where Desk.writtenOnMac(String(name.dropFirst("projector:".count)), onMac: onMac) {
            try set(name, "auto")
        }
        try exec("UPDATE settings SET value='' WHERE name LIKE 'projector:%' AND value='off'")
        try set("projector-format", "2")
    }

    /// Whether a model path was written by a Mac: never a drive or network path; always a path under
    /// /Users/ or /Volumes/ or with a /Library/ folder; and on a Mac, any other absolute path outside
    /// the Linux places /home/, /mnt/ and /media/.
    public static func writtenOnMac(_ path: String, onMac: Bool) -> Bool {
        let chars = Array(path)
        if chars.count >= 2 && (chars[1] == ":" || path.hasPrefix("\\\\")) { return false }
        if path.hasPrefix("/Users/") || path.hasPrefix("/Volumes/") || path.contains("/Library/") { return true }
        return onMac && path.hasPrefix("/") && !path.hasPrefix("/home/") && !path.hasPrefix("/mnt/") && !path.hasPrefix("/media/")
    }

    /// A setting, or `fallback` when there is no row.
    public func setting(_ name: String, _ fallback: String = "") throws -> String {
        try read("SELECT value FROM settings WHERE name=$p0", name) { $0.string(0) }.first ?? fallback
    }

    public func set(_ name: String, _ value: String) throws {
        try exec("INSERT INTO settings VALUES($p0,$p1) ON CONFLICT(name) DO UPDATE SET value=excluded.value", name, value)
    }

    /// An absolute http(s) address without user info, or `NewsroomError.argument`
    /// `Enter an HTTP or HTTPS address.`
    public static func webUrl(_ value: String) throws -> WebAddress {
        guard let u = WebAddress.parse(value), u.scheme == "http" || u.scheme == "https", u.userInfo.isEmpty else {
            throw NewsroomError.argument("Enter an HTTP or HTTPS address.")
        }
        return u
    }

    /// A stored absolute path that may come from another computer (a restored backup).
    /// Returns the path when it exists; otherwise the same `media/…` or `snapshots/…` file
    /// under this desk's root when that exists; otherwise nil (decisions.md "Paths after
    /// restore on another machine").
    public func locate(_ path: String) -> String? {
        if path.isEmpty { return nil }
        if FileManager.default.fileExists(atPath: path) { return path }
        let unified = path.replacingOccurrences(of: "\\", with: "/")
        for folder in ["media", "snapshots"] {
            if let r = unified.range(of: "/" + folder + "/", options: .backwards) {
                let candidate = (root as NSString).appendingPathComponent(folder + "/" + unified[r.upperBound...])
                if FileManager.default.fileExists(atPath: candidate) { return candidate }
            }
        }
        return nil
    }

    // ---- Feeds --------------------------------------------------------------------------

    public func addFeed(_ url: String) throws {
        try exec("INSERT OR IGNORE INTO feeds(url) VALUES($p0)", Desk.webUrl(DotnetText.trim(url)).absoluteUri)
    }

    public func feedEnabled(_ id: Int64, _ enabled: Bool) throws {
        try exec("UPDATE feeds SET enabled=$p1 WHERE id=$p0", id, enabled)
    }

    public func feedStatus(_ id: Int64, _ status: String) throws {
        try exec("UPDATE feeds SET status=$p1 WHERE id=$p0", id, status)
    }

    public func feeds() throws -> [Feed] {
        try read("SELECT id,url,enabled,status,kind,name,meta,added,seen,fails,since,ok,moved FROM feeds ORDER BY id") { r in
            Feed(id: r.int64(0), url: r.string(1), enabled: r.bool(2), status: r.string(3),
                 kind: r.isNull(4) ? "feed" : r.string(4),
                 name: r.isNull(5) ? "" : r.string(5),
                 meta: Sources.readMeta(r.isNull(6) ? "{}" : r.string(6)),
                 added: r.isNull(7) ? "" : r.string(7),
                 seen: r.isNull(8) ? "" : r.string(8),
                 fails: r.int(9), since: r.string(10), ok: r.string(11), moved: r.string(12))
        }
    }

    // ---- Feed health (scores.md 1.3) -------------------------------------------------------

    /// A refresh answered: no failures, and now is the last good one.
    public func feedOk(_ id: Int64) throws {
        try exec("UPDATE feeds SET fails=0,since='',ok=$p1 WHERE id=$p0", id, Clock.isoNow())
    }

    /// A refresh failed. Returns the failures in a row now.
    @discardableResult
    public func feedFailed(_ id: Int64) throws -> Int {
        try exec("UPDATE feeds SET fails=COALESCE(fails,0)+1,since=CASE WHEN COALESCE(since,'')<>'' THEN since ELSE $p1 END WHERE id=$p0", id, Clock.isoNow())
        return try read("SELECT fails FROM feeds WHERE id=$p0", id) { $0.int(0) }.first ?? 0
    }

    /// Notes the address a feed seems to have moved to.
    public func feedMoved(_ id: Int64, _ url: String) throws {
        try exec("UPDATE feeds SET moved=$p1 WHERE id=$p0", id, url)
    }

    /// Follows a feed to its new address. When another row already has it, this row goes instead.
    public func moveFeed(_ id: Int64, _ url: String) throws {
        let address = try Desk.webUrl(url).absoluteUri
        if try !read("SELECT 1 FROM feeds WHERE url=$p0 AND id<>$p1", address, id, map: { _ in 1 }).isEmpty {
            try removeFeed(id)
            return
        }
        try exec("UPDATE feeds SET url=$p1,moved='',fails=0,since='',status='Ready' WHERE id=$p0", id, address)
    }

    // ---- Research calls (scores.md 1.5) -----------------------------------------------------

    /// Records one investigator tool call.
    public func call(_ tool: String, _ ok: Bool, _ note: String, _ run: Int64) throws {
        try exec("INSERT INTO calls(tool,at,ok,note,run) VALUES($p0,$p1,$p2,$p3,$p4)", tool, Clock.isoNow(), ok, note, run)
    }

    /// The calls since a time, oldest first.
    public func calls(_ sinceUtc: Date) throws -> [ResearchCall] {
        try read("SELECT id,tool,at,ok,note,run FROM calls WHERE at>=$p0 ORDER BY at,id", Clock.iso(sinceUtc)) { r in
            ResearchCall(id: r.int64(0), tool: r.string(1), at: r.string(2), ok: r.bool(3), note: r.string(4), run: r.int64(5))
        }
    }

    /// Marks the case a run saved.
    public func runCase(_ run: Int64, _ caseId: Int64) throws {
        try exec("UPDATE runs SET case_id=$p1 WHERE id=$p0", run, caseId)
    }

    /// Every run that saved a case: run id to case id.
    public func runCases() throws -> [Int64: Int64] {
        var map: [Int64: Int64] = [:]
        for (run, c) in try read("SELECT id,case_id FROM runs WHERE case_id<>0", map: { ($0.int64(0), $0.int64(1)) }) { map[run] = c }
        return map
    }

    /// Follows a source of any kind (sources.md 1.3). Returns its id when it is new.
    @discardableResult
    public func addSource(_ url: String, _ kind: String, _ name: String, _ meta: [String: String]) throws -> Int64? {
        let address = try Desk.webUrl(DotnetText.trim(url)).absoluteUri
        let added = try exec("INSERT OR IGNORE INTO feeds(url,kind,name,meta,added) VALUES($p0,$p1,$p2,$p3,$p4)",
                             address, kind, DotnetText.trim(name), Sources.writeMeta(meta), Clock.isoNow()) > 0
        return added ? try read("SELECT id FROM feeds WHERE url=$p0", address) { $0.int64(0) }.first : nil
    }

    public func watchSeen(_ id: Int64, _ text: String) throws {
        try exec("UPDATE feeds SET seen=$p1 WHERE id=$p0", id, DotnetText.prefix(text, 18000))
    }

    /// The host lower-cased without a leading `www.` and then `feeds.`.
    static func trimmedHost(_ host: String) -> String {
        var h = DotnetText.lowerInvariant(host)
        for lead in ["www.", "feeds."] where h.hasPrefix(lead) { h = DotnetText.substring(h, from: lead.count) }
        return h
    }

    /// The name shown for a source: its name, else its host without `www.` or `feeds.`.
    public static func sourceName(_ f: Feed) -> String {
        let name = DotnetText.trim(f.name)
        if !name.isEmpty { return name }
        return WebAddress.parse(f.url).map { trimmedHost($0.host) } ?? f.url
    }

    /// Whether the desk already follows this address (sources.md 1.3).
    public func isYours(_ url: String) throws -> Bool {
        let u = try Desk.webUrl(url)
        func bare(_ h: String) -> String {
            DotnetText.upperInvariant(DotnetText.startsWithIgnoreCase(h, "www.") ? DotnetText.substring(h, from: 4) : h)
        }
        let path = DotnetText.trimEnd(u.path, "/")
        for f in try feeds() {
            if DotnetText.ordinalEquals(f.url, u.absoluteUri) { return true }
            guard ["feed", "watch", "doc"].contains(f.kind), let v = WebAddress.parse(f.url) else { continue }
            if bare(v.host) == bare(u.host) && DotnetText.ordinalEquals(DotnetText.trimEnd(v.path, "/"), path) { return true }
        }
        return false
    }

    /// Whether some feed is on this host, or belongs to a site on it (sources.md 1.3).
    public func followsHost(_ host: String) throws -> Bool {
        let h = Desk.trimmedHost(host)
        for f in try feeds() where f.kind == "feed" {
            if let u = WebAddress.parse(f.url), Desk.trimmedHost(u.host) == h { return true }
            if let site = f.meta["site"], let s = WebAddress.parse(site), Desk.trimmedHost(s.host) == h { return true }
        }
        return false
    }

    public func removeFeed(_ id: Int64) throws {
        try exec("DELETE FROM feeds WHERE id=$p0", id)
    }

    // ---- Articles -----------------------------------------------------------------------

    /// A row of `SELECT * FROM articles` (or of `id,title,url,body,date,feed,seen,links`).
    static func readArticle(_ r: Row) -> Article {
        var a = Article(id: r.int64(0), title: r.string(1), url: r.string(2), body: r.string(3), date: r.string(4))
        if r.columns >= 8 {
            a.feed = r.int64(5)
            a.seen = r.string(6)
            a.links = r.string(7)
        }
        return a
    }

    /// Stores a new source and splits it into passages. False when its address is on file. A
    /// refresh or backfill passes its feed and the item's links (scores.md 1.1); nothing changes
    /// on an address already on file.
    @discardableResult
    public func addArticle(_ title: String, _ url: String, _ body: String, _ date: String, feed: Int64 = 0, links: String = "") throws -> Bool {
        let uri = try Desk.webUrl(url).withoutFragment.absoluteUri
        let added = try exec("INSERT OR IGNORE INTO articles(title,url,body,date,feed,seen,links) VALUES($p0,$p1,$p2,$p3,$p4,$p5,$p6)",
                             title, uri, body, date, feed, feed != 0 ? Clock.isoNow() : "", links) > 0
        if added, let id = try read("SELECT id FROM articles WHERE url=$p0", uri, map: { $0.int64(0) }).first {
            try chunk(id, title, body)
        }
        return added
    }

    /// Stores a researched page as a source and returns it with its id. A longer reading of a
    /// page already on file replaces the shorter one; the title is never updated.
    @discardableResult
    public func keep(_ title: String, _ url: String, _ body: String, _ date: String) throws -> Article {
        let uri = try Desk.webUrl(url).withoutFragment.absoluteUri
        let t = DotnetText.trim(title)
        let changed = try exec(
            "INSERT INTO articles(title,url,body,date) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(url) DO UPDATE SET body=excluded.body WHERE length(excluded.body)>length(articles.body)",
            t.isEmpty ? uri : t, uri, body, date) > 0
        guard let kept = try read("SELECT * FROM articles WHERE url=$p0", uri, map: Desk.readArticle).first else {
            throw NewsroomError.invalidOperation("Sequence contains no elements")
        }
        if changed { try chunk(kept.id, kept.title, kept.body) }
        return kept
    }

    /// Replaces a source's text and splits it again (`Body`).
    public func body(_ id: Int64, _ body: String) throws {
        try exec("UPDATE articles SET body=$p1 WHERE id=$p0", id, body)
        let title = try read("SELECT title FROM articles WHERE id=$p0", id) { $0.string(0) }.first ?? ""
        try chunk(id, title, body)
    }

    /// The newest stories' titles and addresses, without their text.
    public func recentTitles(_ n: Int) throws -> [(title: String, url: String)] {
        try read("SELECT title,url FROM articles ORDER BY date DESC,id DESC LIMIT $p0", n) { (title: $0.string(0), url: $0.string(1)) }
    }

    /// Every source, newest first (text order on `date`, then id).
    public func articles() throws -> [Article] {
        try read("SELECT id,title,url,body,date,feed,seen,links FROM articles ORDER BY date DESC,id DESC", map: Desk.readArticle)
    }

    // ---- Cases --------------------------------------------------------------------------

    public func cases() throws -> [CaseFile] {
        try read("SELECT id,draft,status,notes,checks,model,date,meta FROM cases ORDER BY id DESC") { r in
            let draft = try Draft.parse(r.string(1)) ?? Draft(title: "", summary: "", claims: [], openQuestion: "")
            let metaText = r.isNull(7) ? "{}" : r.string(7)
            let metaValue = try DotnetJSON.parse(metaText)
            return CaseFile(
                id: r.int64(0), draft: draft, status: r.string(2), notes: r.string(3), checks: r.int(4),
                model: r.string(5), date: r.string(6), meta: metaValue.isNull ? CaseMeta() : CaseMeta(json: metaValue))
        }
    }

    public func saveMeta(_ id: Int64, _ meta: CaseMeta) throws {
        try exec("UPDATE cases SET meta=$p1 WHERE id=$p0", id, meta.json)
    }

    /// Removes everything the sample brought and everything done in it (data.md 5.4, guide.md 4).
    public func removeSample(_ model: String, _ urls: String) throws {
        for table in ["learned_patterns", "named_patterns"] {
            try exec("DELETE FROM \(table) WHERE link IN (SELECT id FROM links WHERE case_id IN (SELECT id FROM cases WHERE model=$p0))", model)
        }
        for table in ["figures", "links", "followups", "case_sources", "hypotheses", "ideas"] {
            try exec("DELETE FROM \(table) WHERE case_id IN (SELECT id FROM cases WHERE model=$p0)", model)
        }
        let parties = try read(
            "SELECT subject FROM facts WHERE source IN (SELECT id FROM articles WHERE url LIKE $p0) "
                + "UNION SELECT object FROM facts WHERE object<>0 AND source IN (SELECT id FROM articles WHERE url LIKE $p0)",
            urls, map: { $0.int64(0) })
        try exec("DELETE FROM facts WHERE source IN (SELECT id FROM articles WHERE url LIKE $p0)", urls)
        for party in parties {
            if !(try read("SELECT 1 FROM facts WHERE subject=$p0 OR object=$p0 LIMIT 1", party, map: { _ in 1 })).isEmpty { continue }
            try exec("DELETE FROM aliases WHERE actor=$p0", party)
            try exec("DELETE FROM actors WHERE id=$p0", party)
        }
        for table in ["passages WHERE article", "facts_read WHERE source", "mentions WHERE source", "mentions_read WHERE source",
                      "misspellings WHERE source", "misspellings_read WHERE source", "source_info WHERE article",
                      "snapshots WHERE article", "vectors WHERE source"] {
            try exec("DELETE FROM \(table) IN (SELECT id FROM articles WHERE url LIKE $p0)", urls)
        }
        try exec("DELETE FROM collection_items WHERE kind='source' AND ref IN (SELECT id FROM articles WHERE url LIKE $p0)", urls)
        try exec("DELETE FROM cases WHERE model=$p0", model)
        try exec("DELETE FROM exhibits WHERE source IN (SELECT id FROM articles WHERE url LIKE $p0)", urls)
        try exec("DELETE FROM articles WHERE url LIKE $p0", urls)
    }

    /// The review checklist, in order (bit i of `cases.checks` is item i).
    public static let checklist = [
        "Quotations checked against the original sources",
        "Claims, attribution and uncertainty reviewed",
        "Legal review signed off",
        "Identifying information redacted where required",
        "Second source for every person named as a suspect",
        "Right of reply attempted for all named parties",
        "Speculation labeled as speculation, not fact",
    ]

    /// Every checklist item done: 127.
    public static var checklistDone: Int { (1 << checklist.count) - 1 }

    /// Validates and stores a draft as a new case in review. Every claim must quote, word for
    /// word, one of the evidence sources.
    public func saveDraft(_ draft: Draft, _ model: String, _ evidence: [Article]) throws -> Int64 {
        if DotnetText.isBlank(draft.title) || DotnetText.isBlank(draft.summary) || draft.claims.isEmpty || draft.claims.count > 12 {
            throw NewsroomError.invalidData("The draft needs a headline, summary and one to twelve cited claims.")
        }
        for c in draft.claims {
            let a = evidence.first { $0.id == c.source }
            let quote = DotnetText.trim(c.quote)
            guard let a, !DotnetText.isBlank(c.text), !DotnetText.isBlank(c.quote), DotnetText.length(quote) >= 12,
                  DotnetText.containsIgnoreCase(a.title + " " + a.body, quote)
            else {
                throw NewsroomError.invalidData("A claim needs an exact supporting quotation from a retrieved source.")
            }
        }
        return try insert("INSERT INTO cases(draft,model) VALUES($p0,$p1)", draft.json, model)
    }

    public func review(_ id: Int64, _ notes: String, _ checks: Int) throws {
        try exec("UPDATE cases SET notes=$p1,checks=$p2 WHERE id=$p0 AND status='Review'", id, notes, checks)
    }

    private func raw(_ id: Int64) throws -> String {
        guard let d = try read("SELECT draft FROM cases WHERE id=$p0", id, map: { $0.string(0) }).first else {
            throw NewsroomError.invalidOperation("Sequence contains no elements")
        }
        return d
    }

    /// Saves an editor's revision of a case in review. Clears the checklist and every claim
    /// ruling; sources, quotes and subjects stay.
    public func revise(_ original: CaseFile, _ title: String, _ summary: String, _ question: String, _ claims: [String]) throws {
        if DotnetText.isBlank(title) || DotnetText.isBlank(summary) || claims.count != original.draft.claims.count || claims.contains(where: { DotnetText.isBlank($0) }) {
            throw NewsroomError.argument("Provide a headline, summary, and text for each claim.")
        }
        var revised = original.draft
        revised.title = DotnetText.trim(title)
        revised.summary = DotnetText.trim(summary)
        revised.openQuestion = DotnetText.trim(question)
        revised.claims = original.draft.claims.enumerated().map { i, c in
            var c = c
            c.text = DotnetText.trim(claims[i])
            return c
        }
        let stored = try cases().first { $0.id == original.id }
        let storedJSON = stored.map { $0.draft.json } ?? "null"
        if storedJSON != original.draft.json {
            throw NewsroomError.invalidOperation("This case changed. Reopen it before editing.")
        }
        let changed = try exec(
            "UPDATE cases SET draft=$p1,checks=0,meta=json_set(meta,'$.States',json('[]')) WHERE id=$p0 AND status='Review' AND draft=$p2",
            original.id, revised.json, try raw(original.id))
        if changed != 1 {
            throw NewsroomError.invalidOperation("This case changed. Reopen it before editing.")
        }
    }

    /// Moves a case to `Published`, `Shelved` or back to `Review`.
    public func transition(_ id: Int64, _ status: String) throws {
        let changed: Int
        switch status {
        case "Published":
            guard let c = try cases().first(where: { $0.id == id }) else {
                throw NewsroomError.invalidOperation("Sequence contains no matching element")
            }
            if !c.legalClear { throw NewsroomError.invalidOperation("Clear every named individual before publishing.") }
            changed = try exec("UPDATE cases SET status='Published' WHERE id=$p0 AND status='Review' AND checks=$p1", id, Desk.checklistDone)
        case "Shelved":
            changed = try exec("UPDATE cases SET status='Shelved' WHERE id=$p0 AND status='Review'", id)
        case "Review":
            changed = try exec("UPDATE cases SET status='Review',checks=0 WHERE id=$p0 AND status IN ('Shelved','Published')", id)
        default:
            changed = 0
        }
        if changed != 1 {
            throw NewsroomError.invalidOperation("Complete the review checklist before publishing, or reopen this file for review.")
        }
    }

    // ---- Runs ---------------------------------------------------------------------------

    public func begin(_ topic: String, _ model: String) throws -> Int64 {
        try insert("INSERT INTO runs(topic,model,date) VALUES($p0,$p1,$p2)", topic, model, Clock.isoNow())
    }

    public func log(_ id: Int64, _ line: String) throws {
        try exec("UPDATE runs SET trace=trace || $p1 || char(10) WHERE id=$p0", id, line)
    }

    public func finish(_ id: Int64, _ state: String) throws {
        try exec("UPDATE runs SET state=$p1 WHERE id=$p0", id, state)
    }

    /// The newest 100 runs.
    public func runs() throws -> [Run] {
        try read("SELECT id,topic,model,state,trace,date,case_id FROM runs ORDER BY id DESC LIMIT 100") { r in
            Run(id: r.int64(0), topic: r.string(1), model: r.string(2), state: r.string(3), trace: r.string(4), date: r.isNull(5) ? "" : r.string(5),
                caseId: r.int64(6))
        }
    }

    // ---- Exhibits -----------------------------------------------------------------------

    public func exhibits() throws -> [Exhibit] {
        try read("SELECT * FROM exhibits ORDER BY id DESC") { r in
            Exhibit(id: r.int64(0), source: r.int64(1), file: r.string(2), description: r.string(3), model: r.string(4))
        }
    }

    public func exhibit(_ source: Int64, _ file: String, _ description: String, _ model: String) throws {
        try exec(
            "INSERT INTO exhibits(source,file,description,model) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(source,file) DO UPDATE SET description=excluded.description,model=excluded.model",
            source, file, description, model)
    }

    // ---- Subjects on the board ------------------------------------------------------------

    public func figures(_ caseId: Int64) throws -> [Figure] {
        try read("SELECT id,case_id,name,kind,role,file,credit,license,page,origin,confirmed FROM figures WHERE case_id=$p0 ORDER BY id", caseId) { r in
            Figure(id: r.int64(0), caseId: r.int64(1), name: r.string(2), kind: r.string(3), role: r.string(4), file: r.string(5),
                   credit: r.string(6), license: r.string(7), page: r.string(8), origin: r.string(9), confirmed: r.bool(10))
        }
    }

    /// The five kinds of subject and party.
    public static let kinds = ["person", "organization", "place", "thing", "event"]

    public func addFigure(_ caseId: Int64, _ name: String, _ kind: String, _ role: String) throws {
        let n = DotnetText.trim(name)
        if n.isEmpty { throw NewsroomError.argument("Give the subject a name.") }
        try exec(
            "INSERT INTO figures(case_id,name,kind,role) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(case_id,name) DO UPDATE SET role=CASE WHEN excluded.role<>'' THEN excluded.role ELSE figures.role END",
            caseId, n, Desk.kinds.contains(kind) ? kind : "thing", DotnetText.trim(role))
    }

    /// Pins a picture to a subject. A picture the editor chose counts as confirmed.
    public func setPicture(_ caseId: Int64, _ name: String, _ file: String, _ source: Picture?, _ confirmed: Bool) throws {
        try exec(
            "UPDATE figures SET file=$p2,credit=$p3,license=$p4,page=$p5,origin=$p6,confirmed=$p7 WHERE case_id=$p0 AND name=$p1",
            caseId, name, file, source?.credit ?? "", source?.license ?? "", source?.page ?? "",
            source?.origin ?? (file.isEmpty ? "" : "Added by the editor"), confirmed)
    }

    /// Holds automatic pictures picked under older, looser rules to the current ones. A
    /// picture the editor chose or confirmed is left alone. Returns how many were taken down.
    public func recheckPictures() throws -> Int {
        let stale = try read("SELECT f.case_id,f.name,f.kind,f.page,f.origin,f.license,c.draft,f.role FROM figures f JOIN cases c ON c.id=f.case_id WHERE f.confirmed=0 AND f.file<>''") { r -> (Int64, String, Bool) in
            let draft = try Draft.parse(r.string(6))
            let page = r.string(3)
            let last = DotnetText.split(page, "/").last ?? ""
            let title = (last.removingPercentEncoding ?? last).replacingOccurrences(of: "_", with: " ")
            let picture = Picture(url: "", thumb: "", title: title, credit: "", license: r.string(5), page: page, origin: r.string(4))
            let context = (draft.map { $0.title + " " + $0.summary + " " + $0.claims.map(\.text).joined(separator: " ") } ?? "") + " " + r.string(7)
            let fits = !Research.ranked([picture], r.string(2), r.string(1), context).isEmpty
            return (r.int64(0), r.string(1), fits)
        }.filter { !$0.2 }
        for x in stale { try setPicture(x.0, x.1, "", nil, false) }
        return stale.count
    }

    public func confirmFigure(_ caseId: Int64, _ name: String) throws {
        try exec("UPDATE figures SET confirmed=1 WHERE case_id=$p0 AND name=$p1", caseId, name)
    }

    public func removeFigure(_ caseId: Int64, _ name: String) throws {
        try exec("DELETE FROM figures WHERE case_id=$p0 AND name=$p1", caseId, name)
    }

    // ---- Legacy vectors table (kept for schema parity; nothing calls these) ----------------

    public func vector(_ id: Int64, _ model: String, _ digest: String) throws -> [UInt8]? {
        try read("SELECT data FROM vectors WHERE source=$p0 AND model=$p1 AND digest=$p2", id, model, digest) { $0.blob(0) ?? [] }.first
    }

    public func putVector(_ id: Int64, _ model: String, _ digest: String, _ data: [UInt8]) throws {
        try exec("INSERT OR REPLACE INTO vectors VALUES($p0,$p1,$p2,$p3)", id, model, digest, SQLValue.blob(data))
    }
}

/// The schema text, character for character as shared/schema/desk.sql (and the C#) has it.
enum Schema {
    static let core = """
        PRAGMA journal_mode=WAL;
        CREATE TABLE IF NOT EXISTS articles(id INTEGER PRIMARY KEY,title TEXT NOT NULL,url TEXT UNIQUE NOT NULL,body TEXT NOT NULL,date TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS feeds(id INTEGER PRIMARY KEY,url TEXT UNIQUE NOT NULL,enabled INTEGER DEFAULT 1,status TEXT DEFAULT 'Ready');
        CREATE TABLE IF NOT EXISTS cases(id INTEGER PRIMARY KEY,draft TEXT NOT NULL,status TEXT DEFAULT 'Review',notes TEXT DEFAULT '',checks INTEGER DEFAULT 0,model TEXT,date TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE TABLE IF NOT EXISTS settings(name TEXT PRIMARY KEY,value TEXT);
        CREATE TABLE IF NOT EXISTS runs(id INTEGER PRIMARY KEY,topic TEXT,model TEXT,state TEXT DEFAULT 'Working',trace TEXT DEFAULT '');
        CREATE TABLE IF NOT EXISTS exhibits(id INTEGER PRIMARY KEY,source INTEGER REFERENCES articles(id),file TEXT,description TEXT,model TEXT,UNIQUE(source,file));
        CREATE TABLE IF NOT EXISTS vectors(source INTEGER,model TEXT,digest TEXT,data BLOB,PRIMARY KEY(source,model));
        CREATE TABLE IF NOT EXISTS figures(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,name TEXT NOT NULL,kind TEXT NOT NULL,role TEXT DEFAULT '',file TEXT DEFAULT '',credit TEXT DEFAULT '',license TEXT DEFAULT '',page TEXT DEFAULT '',origin TEXT DEFAULT '',confirmed INTEGER DEFAULT 0,UNIQUE(case_id,name));
        """

    static let memory = """
        CREATE TABLE IF NOT EXISTS passages(id INTEGER PRIMARY KEY,article INTEGER NOT NULL,n INTEGER NOT NULL,text TEXT NOT NULL,embedded INTEGER DEFAULT 0,UNIQUE(article,n));
        CREATE INDEX IF NOT EXISTS passages_article ON passages(article);
        CREATE VIRTUAL TABLE IF NOT EXISTS passage_text USING fts5(text,content='passages',content_rowid='id',tokenize='porter unicode61');
        CREATE TRIGGER IF NOT EXISTS passages_ai AFTER INSERT ON passages BEGIN INSERT INTO passage_text(rowid,text) VALUES(new.id,new.text); END;
        CREATE TRIGGER IF NOT EXISTS passages_ad AFTER DELETE ON passages BEGIN INSERT INTO passage_text(passage_text,rowid,text) VALUES('delete',old.id,old.text); END;
        CREATE TABLE IF NOT EXISTS actors(id INTEGER PRIMARY KEY,name TEXT NOT NULL,kind TEXT NOT NULL,key TEXT UNIQUE NOT NULL,wikidata TEXT DEFAULT '');
        CREATE TABLE IF NOT EXISTS aliases(alias TEXT PRIMARY KEY,actor INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS facts(id INTEGER PRIMARY KEY,subject INTEGER NOT NULL,relation TEXT NOT NULL,object INTEGER NOT NULL DEFAULT 0,value TEXT NOT NULL DEFAULT '',date TEXT NOT NULL DEFAULT '',source INTEGER NOT NULL,quote TEXT NOT NULL,status TEXT DEFAULT 'found',origin TEXT DEFAULT 'model',embedded INTEGER DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP,UNIQUE(subject,relation,object,value,source));
        CREATE INDEX IF NOT EXISTS facts_subject ON facts(subject);
        CREATE INDEX IF NOT EXISTS facts_object ON facts(object);
        CREATE INDEX IF NOT EXISTS facts_source ON facts(source);
        CREATE TABLE IF NOT EXISTS facts_read(source INTEGER PRIMARY KEY,digest TEXT NOT NULL,model TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS case_sources(case_id INTEGER NOT NULL,source INTEGER NOT NULL,PRIMARY KEY(case_id,source));
        CREATE TABLE IF NOT EXISTS links(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,kind TEXT NOT NULL,signature TEXT NOT NULL,title TEXT NOT NULL,detail TEXT NOT NULL,facts TEXT NOT NULL,score REAL NOT NULL,status TEXT DEFAULT 'new',created TEXT DEFAULT CURRENT_TIMESTAMP,UNIQUE(case_id,signature));
        CREATE TABLE IF NOT EXISTS mentions(source INTEGER NOT NULL,kind TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(source,kind,value));
        CREATE INDEX IF NOT EXISTS mentions_value ON mentions(kind,value);
        CREATE TABLE IF NOT EXISTS mentions_read(source INTEGER PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS misspellings(source INTEGER NOT NULL,word TEXT NOT NULL,PRIMARY KEY(source,word));
        CREATE INDEX IF NOT EXISTS misspellings_word ON misspellings(word);
        CREATE TABLE IF NOT EXISTS misspellings_read(source INTEGER PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS followups(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,link INTEGER NOT NULL DEFAULT 0,question TEXT NOT NULL,tool TEXT NOT NULL,argument TEXT NOT NULL,status TEXT DEFAULT 'open',result TEXT DEFAULT '',UNIQUE(case_id,question));
        CREATE TABLE IF NOT EXISTS named_patterns(id INTEGER PRIMARY KEY,name TEXT UNIQUE NOT NULL,pattern TEXT NOT NULL,link INTEGER NOT NULL DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE TABLE IF NOT EXISTS harvests(id INTEGER PRIMARY KEY,source INTEGER UNIQUE NOT NULL,template TEXT NOT NULL,key TEXT NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE TABLE IF NOT EXISTS learned_patterns(id INTEGER PRIMARY KEY,name TEXT UNIQUE NOT NULL,shape TEXT UNIQUE NOT NULL,pattern TEXT NOT NULL,link INTEGER NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE TABLE IF NOT EXISTS ideas(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,idea TEXT NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE TABLE IF NOT EXISTS hypotheses(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,key TEXT NOT NULL,watched INTEGER NOT NULL DEFAULT 0,doubted INTEGER NOT NULL DEFAULT 0,score REAL NOT NULL DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP,UNIQUE(case_id,key));
        CREATE TABLE IF NOT EXISTS packs(id TEXT PRIMARY KEY,name TEXT NOT NULL,version TEXT NOT NULL,author TEXT NOT NULL,about TEXT NOT NULL DEFAULT '',sources TEXT NOT NULL DEFAULT '[]',imported TEXT DEFAULT CURRENT_TIMESTAMP);
        """

    /// Columns of sources (sources.md 1.1) and scores (scores.md 1.1, 1.3, 1.5), added on open
    /// when missing, in this order.
    static let sourceColumns: [(table: String, column: String, type: String)] = [
        ("feeds", "kind", "TEXT DEFAULT 'feed'"),
        ("feeds", "name", "TEXT DEFAULT ''"),
        ("feeds", "meta", "TEXT DEFAULT '{}'"),
        ("feeds", "added", "TEXT DEFAULT ''"),
        ("feeds", "seen", "TEXT DEFAULT ''"),
        ("feeds", "fails", "INTEGER DEFAULT 0"),
        ("feeds", "since", "TEXT DEFAULT ''"),
        ("feeds", "ok", "TEXT DEFAULT ''"),
        ("feeds", "moved", "TEXT DEFAULT ''"),
        ("articles", "feed", "INTEGER DEFAULT 0"),
        ("articles", "seen", "TEXT DEFAULT ''"),
        ("articles", "links", "TEXT DEFAULT ''"),
        ("runs", "case_id", "INTEGER DEFAULT 0"),
    ]

    /// Columns added after the first release, in this order, each only when missing
    /// (`ALTER TABLE {table} ADD COLUMN {column} {type}`).
    static let memoryColumns: [(table: String, column: String, type: String)] = [
        ("facts", "phrase", "TEXT NOT NULL DEFAULT ''"),
        ("facts", "modality", "TEXT NOT NULL DEFAULT 'stated'"),
        ("facts", "amount", "TEXT NOT NULL DEFAULT ''"),
        ("facts", "role", "TEXT NOT NULL DEFAULT ''"),
        ("facts", "place", "TEXT NOT NULL DEFAULT ''"),
        ("facts", "ends", "TEXT NOT NULL DEFAULT ''"),
        ("actors", "fine", "TEXT NOT NULL DEFAULT ''"),
        ("links", "pattern", "TEXT NOT NULL DEFAULT ''"),
        ("links", "strength", "REAL NOT NULL DEFAULT 0"),
        ("links", "confidence", "REAL NOT NULL DEFAULT 0"),
        ("links", "support", "TEXT NOT NULL DEFAULT ''"),
        ("links", "against", "TEXT NOT NULL DEFAULT ''"),
        ("links", "reason", "TEXT NOT NULL DEFAULT ''"),
    ]

    static let holdings = """
        PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS source_info(article INTEGER PRIMARY KEY,confidential INTEGER DEFAULT 0,origin TEXT DEFAULT '',sha256 TEXT DEFAULT '',added TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE INDEX IF NOT EXISTS source_info_sha ON source_info(sha256);
        CREATE TABLE IF NOT EXISTS collections(id INTEGER PRIMARY KEY,name TEXT NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE TABLE IF NOT EXISTS collection_items(id INTEGER PRIMARY KEY,collection INTEGER NOT NULL,kind TEXT NOT NULL,ref INTEGER NOT NULL,note TEXT DEFAULT '',position INTEGER DEFAULT 0,UNIQUE(collection,kind,ref));
        CREATE TABLE IF NOT EXISTS watches(id INTEGER PRIMARY KEY,query TEXT UNIQUE NOT NULL,seen INTEGER DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE TABLE IF NOT EXISTS snapshots(id INTEGER PRIMARY KEY,article INTEGER NOT NULL,taken TEXT NOT NULL,sha256 TEXT NOT NULL,file TEXT NOT NULL,archive TEXT DEFAULT '');
        """
}
