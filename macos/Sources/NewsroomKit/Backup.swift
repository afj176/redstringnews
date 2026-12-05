// The whole newsroom in one file (windows/Newsroom/Backup.cs, data.md 12): the memory
// database, pictures and media, and kept copies of cited pages. Models are left out.
// Restoring happens at the next start, before anything opens the database, and keeps what
// was there.
import Foundation

public enum Backup {
    static let pending = "restore.pending"
    static let folders = ["media", "snapshots", "packs"]

    /// What a backup holds (`backup.json`).
    public struct Contents: Sendable, Equatable {
        public let created: String
        public let machine: String
        public let files: Int
        public let bytes: Int64
        public let sources: Int
        public let facts: Int
        public let cases: Int

        public init(created: String, machine: String, files: Int, bytes: Int64, sources: Int, facts: Int, cases: Int) {
            self.created = created
            self.machine = machine
            self.files = files
            self.bytes = bytes
            self.sources = sources
            self.facts = facts
            self.cases = cases
        }

        /// Property names and order exactly as data.md 12.3.
        public func toJSON() -> JSONValue {
            .obj(("Created", .string(created)), ("Machine", .string(machine)), ("Files", .int(Int64(files))),
                 ("Bytes", .int(bytes)), ("Sources", .int(Int64(sources))), ("Facts", .int(Int64(facts))), ("Cases", .int(Int64(cases))))
        }

        public init(json: JSONValue) {
            created = json["Created"]?.string ?? ""
            machine = json["Machine"]?.string ?? ""
            files = Int(json["Files"]?.int ?? 0)
            bytes = json["Bytes"]?.int ?? 0
            sources = Int(json["Sources"]?.int ?? 0)
            facts = Int(json["Facts"]?.int ?? 0)
            cases = Int(json["Cases"]?.int ?? 0)
        }
    }

    /// The `Machine` value this app writes.
    public static var machine: String {
        #if os(macOS)
        return "macOS"
        #else
        return "Linux"
        #endif
    }

    static var tempFolder: String { NSTemporaryDirectory() }

    /// Every file under `folder`, recursively, as (absolute path, relative path with `/`).
    static func files(under folder: String) -> [(String, String)] {
        var out: [(String, String)] = []
        let fm = FileManager.default
        guard let walker = fm.enumerator(atPath: folder) else { return out }
        while let rel = walker.nextObject() as? String {
            let full = (folder as NSString).appendingPathComponent(rel)
            var dir: ObjCBool = false
            if fm.fileExists(atPath: full, isDirectory: &dir), !dir.boolValue {
                out.append((full, rel.replacingOccurrences(of: "\\", with: "/")))
            }
        }
        return out
    }

    static func isDirectory(_ path: String) -> Bool {
        var dir: ObjCBool = false
        return FileManager.default.fileExists(atPath: path, isDirectory: &dir) && dir.boolValue
    }

    /// Writes a backup to `path` and returns what it holds.
    @discardableResult
    public static func create(_ desk: Desk, _ path: String, progress: (String) -> Void) throws -> Contents {
        let temp = path + ".partial"
        let db = (tempFolder as NSString).appendingPathComponent("rsn-backup-\(DotnetText.guidN()).sqlite3")
        let fm = FileManager.default
        defer {
            try? fm.removeItem(atPath: db)
            if fm.fileExists(atPath: temp) { try? fm.removeItem(atPath: temp) }
        }
        progress("Copying the memory")
        try desk.copyDatabase(db)
        var files = 0
        var bytes: Int64 = 0
        var sums = TextBuilder()
        let zip = try ZipWriter(path: temp)
        func add(_ file: String, _ name: String) throws {
            try Task.checkCancellation()
            try zip.add(name, file: file, level: .fastest)
            sums.appendLine("\(DotnetText.hexLower(try SHA256Hasher.hash(file: file)))  \(name)")
            files += 1
            bytes += ((try fm.attributesOfItem(atPath: file))[.size] as? NSNumber)?.int64Value ?? 0
        }
        let about: Contents
        do {
            try add(db, "desk.sqlite3")
            for folder in folders {
                let full = (desk.root as NSString).appendingPathComponent(folder)
                if !isDirectory(full) { continue }
                progress("Adding \(folder)")
                for (file, rel) in Backup.files(under: full) { try add(file, folder + "/" + rel) }
            }
            about = Contents(created: Clock.isoNow(), machine: machine, files: files, bytes: bytes,
                             sources: try desk.articles().count, facts: try desk.holdings().facts, cases: try desk.cases().count)
            try zip.add("checksums.sha256", Array(sums.text.utf8), level: .optimal)
            try zip.add("backup.json", Array(DotnetJSON.encodeIndented(about.toJSON()).utf8), level: .optimal)
            progress("Finishing")
            try zip.close()
        } catch {
            try? zip.close()
            throw error
        }
        if fm.fileExists(atPath: path) { try fm.removeItem(atPath: path) }
        try fm.moveItem(atPath: temp, toPath: path)
        return about
    }

    /// Reads what a backup holds, and checks every file against its checksum.
    public static func inspect(_ path: String) throws -> Contents {
        let zip = try ZipReader(path: path)
        defer { zip.close() }
        guard let about = zip.entry("backup.json") else { throw NewsroomError.invalidData("This is not a Red String News backup.") }
        if zip.entry("desk.sqlite3") == nil { throw NewsroomError.invalidData("This backup has no memory in it.") }
        let json = try DotnetJSON.parse(try zip.text(about))
        if json.isNull { throw NewsroomError.invalidData("The backup's description is unreadable.") }
        let contents = Contents(json: json)
        if let sums = zip.entry("checksums.sha256") {
            for line in lines(try zip.text(sums)) {
                let parts = DotnetText.splitOnce(line, "  ")
                if parts.count != 2 { continue }
                guard let entry = zip.entry(parts[1]) else { throw NewsroomError.invalidData("The backup is missing \(parts[1]).") }
                if DotnetText.hexUpper(try zip.sha256(entry)).lowercased() != DotnetText.lowerInvariant(parts[0]) {
                    throw NewsroomError.invalidData("\(parts[1]) in the backup is damaged.")
                }
            }
        }
        return contents
    }

    /// `StreamReader.ReadLine` over a whole text: CRLF, LF or CR end a line; no empty last line.
    static func lines(_ text: String) -> [String] {
        var out: [String] = []
        var current: [UInt16] = []
        let u = Array(text.utf16)
        var i = 0
        while i < u.count {
            let c = u[i]
            if c == 0x0D || c == 0x0A {
                out.append(DotnetText.string(current))
                current.removeAll()
                if c == 0x0D && i + 1 < u.count && u[i + 1] == 0x0A { i += 1 }
            } else {
                current.append(c)
            }
            i += 1
        }
        if !current.isEmpty { out.append(DotnetText.string(current)) }
        return out
    }

    /// Sets a checked backup to be restored at the next start.
    public static func stage(_ root: String, _ path: String) throws {
        _ = try inspect(path)
        try WebAddress.fullPath(path).write(toFile: (root as NSString).appendingPathComponent(pending), atomically: false, encoding: .utf8)
    }

    public static func staged(_ root: String) -> Bool {
        FileManager.default.fileExists(atPath: (root as NSString).appendingPathComponent(pending))
    }

    public static func unstage(_ root: String) {
        try? FileManager.default.removeItem(atPath: (root as NSString).appendingPathComponent(pending))
    }

    /// Restores a staged backup. Call before opening the desk. What was there moves to a
    /// before-restore folder rather than being deleted. Returns that folder, or "" when
    /// nothing was staged.
    @discardableResult
    public static func applyPending(_ root: String) throws -> String {
        let fm = FileManager.default
        let marker = (root as NSString).appendingPathComponent(pending)
        if !fm.fileExists(atPath: marker) { return "" }
        let path = DotnetText.trim(try readText(marker))
        try fm.removeItem(atPath: marker)
        if !fm.fileExists(atPath: path) || isDirectory(path) { return "" }
        let keep = (root as NSString).appendingPathComponent("before-restore-" + Clock.format(Date(), "yyyyMMdd-HHmmss"))
        try fm.createDirectory(atPath: keep, withIntermediateDirectories: true)
        for f in ["desk.sqlite3", "desk.sqlite3-wal", "desk.sqlite3-shm"] {
            let p = (root as NSString).appendingPathComponent(f)
            if fm.fileExists(atPath: p) && !isDirectory(p) {
                try fm.moveItem(atPath: p, toPath: (keep as NSString).appendingPathComponent(f))
            }
        }
        for d in folders {
            let p = (root as NSString).appendingPathComponent(d)
            if isDirectory(p) { try fm.moveItem(atPath: p, toPath: (keep as NSString).appendingPathComponent(d)) }
        }
        let full = WebAddress.fullPath(root) + "/"
        let zip = try ZipReader(path: path)
        defer { zip.close() }
        for e in zip.entries {
            if e.name.hasSuffix("/") || e.name == "backup.json" || e.name == "checksums.sha256" { continue }
            let target = WebAddress.fullPath((root as NSString).appendingPathComponent(e.name))
            // Nothing may land outside the newsroom folder.
            if !DotnetText.startsWithIgnoreCase(target, full) { continue }
            if e.name != "desk.sqlite3" && !folders.contains(where: { e.name.hasPrefix($0 + "/") }) { continue }
            try fm.createDirectory(atPath: (target as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
            try zip.extract(e, to: target)
        }
        return keep
    }

    /// `File.ReadAllText`: UTF-8 with BOM detection (UTF-8, UTF-16 LE/BE).
    static func readText(_ path: String) throws -> String {
        let data = try Data(contentsOf: URL(fileURLWithPath: path))
        return decodeText([UInt8](data))
    }

    /// Decodes bytes as .NET `StreamReader` with BOM detection does: UTF-8 (BOM stripped),
    /// UTF-16 LE/BE and UTF-32 LE by BOM, otherwise UTF-8 with U+FFFD for invalid bytes.
    public static func decodeText(_ b: [UInt8]) -> String {
        if b.count >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF {
            return String(decoding: b[3...], as: UTF8.self)
        }
        if b.count >= 4 && b[0] == 0xFF && b[1] == 0xFE && b[2] == 0 && b[3] == 0 {
            var scalars = String.UnicodeScalarView()
            var i = 4
            while i + 3 < b.count {
                let v = UInt32(b[i]) | UInt32(b[i + 1]) << 8 | UInt32(b[i + 2]) << 16 | UInt32(b[i + 3]) << 24
                scalars.append(UnicodeScalar(v) ?? "\u{FFFD}")
                i += 4
            }
            return String(scalars)
        }
        if b.count >= 2 && b[0] == 0xFF && b[1] == 0xFE {
            let units = stride(from: 2, to: b.count - 1, by: 2).map { UInt16(b[$0]) | UInt16(b[$0 + 1]) << 8 }
            return String(decoding: units, as: UTF16.self)
        }
        if b.count >= 2 && b[0] == 0xFE && b[1] == 0xFF {
            let units = stride(from: 2, to: b.count - 1, by: 2).map { UInt16(b[$0]) << 8 | UInt16(b[$0 + 1]) }
            return String(decoding: units, as: UTF16.self)
        }
        return String(decoding: b, as: UTF8.self)
    }
}

/// Copies of web sources as they stood when a story cited them, so a page that later changes
/// or disappears can still be shown. Copies stay on this computer and are never sent anywhere
/// (windows/Newsroom/Snapshots.cs, data.md 13).
public enum Snapshots {
    /// Fetches a page's raw bytes and media type (`Research.Raw` in the C#; the research code
    /// supplies it). The media type is lower case without parameters.
    public typealias Fetch = @Sendable (String) async throws -> (bytes: [UInt8], type: String)

    /// Keeps a copy of a source now. Returns the copy, or nil for sources that are not web pages.
    public static func keep(_ desk: Desk, _ source: Article, fetch: Fetch) async throws -> Snapshot? {
        if !DotnetText.startsWithIgnoreCase(source.url, "http") { return nil }
        let (bytes, type) = try await fetch(source.url)
        if bytes.isEmpty { return nil }
        let hash = DotnetText.hexLower(SHA256Hasher.hash(bytes))
        let last = try desk.snapshots(source.id).first
        // An unchanged page needs no second copy.
        if let last, last.sha256 == hash, desk.locate(last.file) != nil { return last }
        let folder = (desk.root as NSString).appendingPathComponent("snapshots")
        try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        let ext: String
        switch type {
        case "application/pdf": ext = ".pdf"
        case "application/json": ext = ".json"
        case "text/plain": ext = ".txt"
        case "text/xml", "application/xml": ext = ".xml"
        default: ext = ".html"
        }
        let taken = Date()
        let file = (folder as NSString).appendingPathComponent("\(source.id)-\(Clock.format(taken, "yyyyMMddHHmmss", zone: Clock.utc))\(ext)")
        try Data(bytes).write(to: URL(fileURLWithPath: file))
        try desk.addSnapshot(source.id, Clock.iso(taken), hash, file, "")
        return try desk.snapshots(source.id).first
    }

    /// Keeps copies of every web source a draft cites that has no copy yet. Returns how many were kept.
    @discardableResult
    public static func keepCited(_ desk: Desk, _ cited: [Int64], progress: (String) -> Void, fetch: Fetch) async throws -> Int {
        var kept = 0
        for id in Desk.distinct(cited) {
            guard let a = try desk.articleById(id), try desk.snapshots(id).isEmpty else { continue }
            do {
                if try await keep(desk, a, fetch: fetch) != nil {
                    kept += 1
                    progress("Kept a copy of \(a.domain)")
                }
            } catch let e as NewsroomError where !Task.isCancelled && (e.isHttpIoOrTimeout) {
                progress("Could not keep a copy of \(a.domain): \(e.message)")
            } catch let e as URLError where !Task.isCancelled {
                progress("Could not keep a copy of \(a.domain): \(e.localizedDescription)")
            } catch let e as CocoaError where !Task.isCancelled {
                progress("Could not keep a copy of \(a.domain): \(e.localizedDescription)")
            }
        }
        return kept
    }
}

extension NewsroomError {
    /// `HttpRequestException`, `TaskCanceledException` (a timeout) or `IOException`.
    var isHttpIoOrTimeout: Bool {
        switch self {
        case .http, .io, .timeout: return true
        default: return false
        }
    }
}
