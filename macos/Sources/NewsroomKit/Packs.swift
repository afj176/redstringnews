// Domain packs (shared/spec/packs.md; windows/Newsroom/Packs.cs): folders of data that teach the
// app a field, its schemes as patterns, its red flags as breaker rules, its institutions as
// domains and its questions as lenses. A pack is only ever read, never run, so sharing one is
// safe. Some come with the app; an editor can import more and export the newsroom's own named
// patterns as one.
import Foundation

public enum Packs {
    public struct Pack: Sendable {
        public let id: String
        public let name: String
        public let version: String
        public let author: String
        public let about: String
        public let sources: [String]
        public let sets: [Patterns.PatternSet]
        public let breakers: [Breakers.Breaker]
        public let domains: [Lenses.Domain]
        public let lenses: [Lenses.Lens]
        /// The files that were read, by path inside the pack (`/` between folders).
        public let files: [String: [UInt8]]

        /// The paths of `files` in ordinal order.
        public var paths: [String] { files.keys.sorted(by: DotnetText.ordinalLess) }
    }

    static let slug = Rx(#"^[a-z0-9]+(-[a-z0-9]+)*$"#)
    static let fileName = Rx(#"^[a-z0-9]+(-[a-z0-9]+)*\.json$"#)
    static let fixtureName = Rx(#"^[a-z0-9]+([.-][a-z0-9]+)*\.json$"#)

    /// Words a pack id may not be: the first part of every id of the app's own library.
    public static let reserved: Set<String> = {
        var reserved: Set<String> = ["named"]
        let ids = Patterns.sets.flatMap { $0.patterns.map(\.id) } + Breakers.all.map(\.id) + Lenses.all.map(\.id) + Lenses.domains.map(\.id)
        for id in ids { reserved.insert(DotnetText.split(id, ".")[0]) }
        return reserved
    }()

    /// The packs that come with the app, in `shared/packs/index.json` order.
    public static let builtin: [Pack] = {
        do {
            return try (Shared.json("packs/index.json")["packs"]?.array ?? []).map { p in
                try read { name in Shared.url("packs/\(p.text)/\(name)").flatMap { fileBytes($0.path) } }
            }
        } catch {
            fatalError("The packs that come with the app cannot be read: \(error)")
        }
    }()

    /// The bytes of a plain file, or nil when there is none.
    static func fileBytes(_ path: String) -> [UInt8]? {
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory), !isDirectory.boolValue,
              let data = FileManager.default.contents(atPath: path) else { return nil }
        return [UInt8](data)
    }

    static func refuse(_ message: String) -> NewsroomError { NewsroomError.invalidData(message) }

    static func json(_ bytes: [UInt8], _ name: String) throws -> JSONValue {
        do {
            return try DotnetJSON.parse(bytes: bytes)
        } catch {
            throw refuse(name + " is not JSON: " + errorMessage(error))
        }
    }

    static func text(_ n: JSONValue, _ key: String) throws -> String {
        let s = DotnetText.trim(n[key]?.string ?? "")
        if s.isEmpty { throw refuse("The pack has no " + key) }
        return s
    }

    static func names(_ n: JSONValue, _ key: String) throws -> [String] {
        guard let v = n[key], !v.isNull else { return [] }
        guard let a = v.array else { throw refuse(key + " must list file names") }
        return try a.map { x in
            guard let s = x.string else { throw refuse(key + " must list file names") }
            return s
        }
    }

    /// Reads and checks a pack (packs.md 3). `file` gives a file of the pack by its path inside the
    /// pack (`pack.json`, `fixtures/patterns/x.json`), or nil when there is none. Only the files the
    /// pack names are read. A pack that breaks a rule is refused whole (`invalidData`).
    public static func read(_ file: (String) -> [UInt8]?) throws -> Pack {
        do {
            return try readChecked(file)
        } catch let e as NewsroomError {
            if case .invalidData = e { throw e }
            throw refuse("The pack could not be read: " + errorMessage(e))
        } catch {
            throw refuse("The pack could not be read: " + errorMessage(error))
        }
    }

    static func readChecked(_ file: (String) -> [UInt8]?) throws -> Pack {
        var files: [String: [UInt8]] = [:]
        func take(_ name: String) -> [UInt8]? {
            let bytes = file(name)
            if let bytes { files[name] = bytes }
            return bytes
        }
        guard let manifestBytes = take("pack.json") else { throw refuse("There is no pack.json") }
        let manifest = try json(manifestBytes, "pack.json")
        if manifest.members == nil { throw refuse("pack.json is not an object") }
        let id = try text(manifest, "id")
        if !slug.isMatch(id) { throw refuse("The pack id must be lower-case letters and digits joined by hyphens: " + id) }
        if reserved.contains(id) { throw refuse("The pack id is taken by the app's own library: " + id) }
        let prefix = id + "."
        let sources = try names(manifest, "sources").map { DotnetText.trim($0) }
        if sources.isEmpty || sources.contains(where: { $0.isEmpty }) { throw refuse("The pack must name its sources") }
        var sets: [Patterns.PatternSet] = []
        var ids = Set<Units>()
        for name in try names(manifest, "patterns") {
            if !fileName.isMatch(name) { throw refuse("A pattern file must be a plain .json name: " + name) }
            guard let bytes = take(name) else { throw refuse("Missing " + name) }
            let set = try Patterns.readSet(try json(bytes, name))
            for p in set.patterns {
                if !DotnetText.startsWithOrdinal(p.id, prefix) || !DotnetText.startsWithOrdinal(p.name, prefix) || !ids.insert(Units(p.id)).inserted {
                    throw refuse("Pattern \(p.id) must be named \(prefix)… and listed once")
                }
                if !p.fixture.isEmpty && (!DotnetText.startsWithOrdinal(p.fixture, "patterns/")
                    || !fixtureName.isMatch(DotnetText.substring(p.fixture, from: 9)) || take("fixtures/" + p.fixture) == nil) {
                    throw refuse("Missing fixture " + p.fixture)
                }
            }
            sets.append(set)
        }
        var breakers: [Breakers.Breaker] = []
        for name in try names(manifest, "breakers") {
            if !fileName.isMatch(name) { throw refuse("A breaker file must be a plain .json name: " + name) }
            guard let bytes = take(name) else { throw refuse("Missing " + name) }
            for b in try Breakers.read(try json(bytes, name), rulesOnly: true) {
                if !DotnetText.startsWithOrdinal(b.id, prefix) || !ids.insert(Units(b.id)).inserted {
                    throw refuse("Breaker \(b.id) must be named \(prefix)… and listed once")
                }
                if fixtureName.isMatch(b.id + ".json") { _ = take("fixtures/breakers/\(b.id).json") }
                breakers.append(b)
            }
        }
        return Pack(id: id, name: try text(manifest, "name"), version: try text(manifest, "version"), author: try text(manifest, "author"),
                    about: try text(manifest, "about"), sources: sources, sets: sets, breakers: breakers,
                    domains: try Lenses.readDomains(manifest["domains"], prefix), lenses: try Lenses.readLenses(manifest["lenses"], prefix),
                    files: files)
    }

    /// Reads a pack from a folder on disk.
    public static func readFolder(_ folder: String) throws -> Pack {
        try read { name in fileBytes((folder as NSString).appendingPathComponent(name)) }
    }
}

extension Desk {
    var packsFolder: String { (root as NSString).appendingPathComponent("packs") }

    /// The packs the newsroom imported, by id. A pack whose folder no longer reads is left out.
    public func importedPacks() throws -> [Packs.Pack] {
        var packs: [Packs.Pack] = []
        for id in try read("SELECT id FROM packs ORDER BY id", map: { $0.string(0) }) {
            if let pack = try? Packs.readFolder((packsFolder as NSString).appendingPathComponent(id)) { packs.append(pack) }
        }
        return packs
    }

    /// Every pack a case is searched with: those that come with the app, then the imported ones.
    public func allPacks() throws -> [Packs.Pack] { Packs.builtin + (try importedPacks()) }

    /// Checks a pack folder and copies the files it names into the memory folder, replacing an
    /// earlier version of the same pack (packs.md 6). Throws `invalidData` when the pack breaks a
    /// rule or has the id of a pack that comes with the app.
    @discardableResult
    public func importPack(_ folder: String) throws -> Packs.Pack {
        let pack = try Packs.readFolder(folder)
        if Packs.builtin.contains(where: { DotnetText.ordinalEquals($0.id, pack.id) }) {
            throw NewsroomError.invalidData("A pack with this id comes with the app: " + pack.id)
        }
        let fm = FileManager.default
        let target = (packsFolder as NSString).appendingPathComponent(pack.id)
        let temp = target + ".partial"
        if fm.fileExists(atPath: temp) { try fm.removeItem(atPath: temp) }
        for name in pack.paths {
            let path = (temp as NSString).appendingPathComponent(name)
            try fm.createDirectory(atPath: (path as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
            try Data(pack.files[name]!).write(to: URL(fileURLWithPath: path))
        }
        if fm.fileExists(atPath: target) { try fm.removeItem(atPath: target) }
        try fm.moveItem(atPath: temp, toPath: target)
        try exec(
            "INSERT INTO packs(id,name,version,author,about,sources) VALUES($p0,$p1,$p2,$p3,$p4,$p5) ON CONFLICT(id) DO UPDATE SET name=excluded.name,version=excluded.version,author=excluded.author,about=excluded.about,sources=excluded.sources,imported=CURRENT_TIMESTAMP",
            pack.id, pack.name, pack.version, pack.author, pack.about, DotnetJSON.encode(JSONValue.strings(pack.sources))
        )
        return pack
    }

    /// Forgets an imported pack and deletes its copy.
    public func removePack(_ id: String) throws {
        try exec("DELETE FROM packs WHERE id=$p0", id)
        let folder = (packsFolder as NSString).appendingPathComponent(id)
        if !id.isEmpty && !id.contains(".") && !id.contains("/") && !id.contains("\\") && FileManager.default.fileExists(atPath: folder) {
            try FileManager.default.removeItem(atPath: folder)
        }
    }

    /// Writes the newsroom's named patterns (generate.md 3) to a folder as a pack another newsroom
    /// can import (packs.md 7), and returns it as read back.
    @discardableResult
    public func exportPack(_ folder: String, _ id: String, _ name: String, _ author: String, _ about: String) throws -> Packs.Pack {
        var patterns: [JSONValue] = []
        for p in try namedPatterns() {
            let rest = DotnetText.substring(p["id"]?.text ?? "", from: DotnetText.length("named."))
            var members: [JSONMember] = []
            for m in p.members ?? [] where m.key != "fixture" {
                members.append(m.key == "id" || m.key == "name" ? JSONMember(m.key, .string(id + "." + rest)) : m)
            }
            if !members.contains(where: { $0.key == "id" }) { members.append(JSONMember("id", .string(id + "." + rest))) }
            if !members.contains(where: { $0.key == "name" }) { members.append(JSONMember("name", .string(id + "." + rest))) }
            patterns.append(.object(members))
        }
        return try writePack(folder, id, name, author, about, ["Patterns named by the editors of " + author], patterns, "chain")
    }

    /// Writes a pack of one pattern file to a folder and reads it back (packs.md 7).
    func writePack(_ folder: String, _ id: String, _ name: String, _ author: String, _ about: String, _ sources: [String],
                   _ patterns: [JSONValue], _ kind: String) throws -> Packs.Pack {
        let manifest = JSONValue.obj(
            ("id", .string(id)), ("name", .string(name)), ("version", .string("1")), ("author", .string(author)), ("about", .string(about)),
            ("sources", JSONValue.strings(sources)),
            ("patterns", JSONValue.strings(patterns.isEmpty ? [] : ["patterns.json"]))
        )
        // UTF-8 without a byte-order mark, indented, ending with a newline.
        func write(_ v: JSONValue, _ file: String) throws {
            let text = DotnetJSON.encodeIndented(v).replacingOccurrences(of: "\r\n", with: "\n") + "\n"
            try Data(text.utf8).write(to: URL(fileURLWithPath: (folder as NSString).appendingPathComponent(file)))
        }
        try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        try write(manifest, "pack.json")
        if !patterns.isEmpty {
            try write(JSONValue.obj(("kind", .string(kind)), ("limit", .int(10)), ("order", .string("score")), ("patterns", .array(patterns))),
                      "patterns.json")
        }
        return try Packs.readFolder(folder)
    }

    /// Asks the lenses' questions about a case's parties (packs.md 5.3) and adds them as follow-ups
    /// with no link. Parties named only in confidential sources are not asked about. Returns how
    /// many follow-ups were added.
    @discardableResult
    public func askLenses(_ caseId: Int64) throws -> Int {
        let secret = try confidential()
        let usable = try Connections.usable(self)
        let sources = try caseSources(caseId).filter { !secret.contains($0) }
        let context = Connections.context(usable, sources, [], [:], [:], self)
        var fine: [Int64: String] = [:]
        context.fine = { id in
            if let k = fine[id] { return k }
            let k = (try? self.fine(id)) ?? ""
            fine[id] = k
            return k
        }
        let packs = try allPacks()
        let questions = Lenses.ask(context, Lenses.all + packs.flatMap(\.lenses), Lenses.domains + packs.flatMap(\.domains))
        let before = try followUps(caseId).count
        for q in questions { try addFollowUp(caseId, 0, q.text, q.tool, q.argument) }
        return try followUps(caseId).count - before
    }
}
