// Finds the models on this computer and remembers what it found in {root}/models-found.json, so
// the Library shows at once and a later look reads again only the places that changed
// (windows/Newsroom/Finder.cs, models.md 2.6).
import Foundation
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif

/// How reading one place went. State: ok, slow (stopped early) or missing (not connected).
public struct PlaceReport: Sendable, Equatable {
    public let place: Place
    public let state: String
    public let models: Int
    public let new: Int
    public let bytes: Int64
    public let reread: Bool

    public init(_ place: Place, _ state: String, _ models: Int, _ new: Int, _ bytes: Int64, _ reread: Bool) {
        self.place = place
        self.state = state
        self.models = models
        self.new = new
        self.bytes = bytes
        self.reread = reread
    }
}

/// Where a look has got to (ui.md 11.9).
public struct LookProgress: Sendable, Equatable {
    public let current: String
    public let done: Int
    public let total: Int
    public let folders: Int

    public init(_ current: String, _ done: Int, _ total: Int, _ folders: Int) {
        self.current = current
        self.done = done
        self.total = total
        self.folders = folders
    }
}

/// Values kept by path, compared ignoring case (models.md 2.6.6), in the order first added.
struct PathMap<V> {
    private(set) var keys: [String] = []
    private var index: [String: Int] = [:]
    private var items: [V] = []

    subscript(_ key: String) -> V? {
        get { index[PathOrder.key(key)].map { items[$0] } }
        set {
            let k = PathOrder.key(key)
            if let i = index[k] {
                if let newValue {
                    items[i] = newValue
                } else {
                    keys.remove(at: i)
                    items.remove(at: i)
                    index = [:]
                    for (j, kept) in keys.enumerated() { index[PathOrder.key(kept)] = j }
                }
            } else if let newValue {
                index[k] = keys.count
                keys.append(key)
                items.append(newValue)
            }
        }
    }

    var values: [V] { items }
    var count: Int { keys.count }

    mutating func removeAll() {
        keys = []
        index = [:]
        items = []
    }

    mutating func remove(where drop: (String) -> Bool) {
        var kept = PathMap<V>()
        for (i, k) in keys.enumerated() where !drop(k) { kept[k] = items[i] }
        self = kept
    }
}

/// Finds the models on this computer and remembers what it found (models.md 2.6).
public final class ModelFinder: @unchecked Sendable {
    public static let slowAfter: Double = 15
    public static let sweepAgain: Double = 24 * 3600

    final class Entry {
        var place: Place
        var state = "ok"
        var checked = ""
        var dirs: [String: Int64] = [:]
        var files: [StoreFile] = []

        init(_ place: Place) { self.place = place }
    }

    struct Header {
        let size: Int64
        let stamp: Int64
        let info: Gguf?
    }

    let file: String
    private let gate = NSRecursiveLock()
    private var places = PathMap<Entry>()
    private var headers = PathMap<Header>()
    private var sweeps = PathMap<Swept>()
    private var swept = PathMap<String>()

    private var placesReadValue = 0
    private var headersReadValue = 0
    private var newValue: [String] = []
    private var reportsValue: [PlaceReport] = []
    private var loadedValue = false

    public init(_ file: String) {
        self.file = file
    }

    private func locked<T>(_ work: () throws -> T) rethrows -> T {
        gate.lock()
        defer { gate.unlock() }
        return try work()
    }

    /// Places read again in the last look, and model headers opened (for checks 3f).
    public var placesRead: Int { locked { placesReadValue } }
    public var headersRead: Int { locked { headersReadValue } }

    /// Model paths seen for the first time in the last look.
    public var new: [String] { locked { newValue } }
    public var reports: [PlaceReport] { locked { reportsValue } }
    public var loaded: Bool { locked { loadedValue } }

    /// Whether a path was first seen in the last look.
    public func isNew(_ path: String) -> Bool { locked { newValue.contains { PathOrder.equal($0, path) } } }

    // ---- Remembering ---------------------------------------------------------------------

    static func save(_ g: Gguf) -> JSONValue {
        .obj(("architecture", .string(g.architecture)), ("name", .string(g.name)), ("sizeLabel", .string(g.sizeLabel)),
             ("contextLength", .int(g.contextLength)), ("layers", .int(g.layers)), ("embedding", .int(g.embedding)),
             ("heads", .int(g.heads)), ("kvHeads", .int(g.kvHeads)), ("hasPooling", .bool(g.hasPooling)),
             ("hasChatTemplate", .bool(g.hasChatTemplate)), ("family", .string(g.family)),
             ("tokenizer", .string(g.tokenizer)), ("pretokenizer", .string(g.pretokenizer)))
    }

    static func loadGguf(_ n: JSONValue?) -> Gguf? {
        guard let o = n, o.members != nil else { return nil }
        return Gguf(architecture: o["architecture"]?.string ?? "", name: o["name"]?.string ?? "", sizeLabel: o["sizeLabel"]?.string ?? "",
                    contextLength: o["contextLength"]?.int ?? 0, layers: o["layers"]?.int ?? 0, embedding: o["embedding"]?.int ?? 0,
                    heads: o["heads"]?.int ?? 0, kvHeads: o["kvHeads"]?.int ?? 0, hasPooling: o["hasPooling"]?.bool ?? false,
                    hasChatTemplate: o["hasChatTemplate"]?.bool ?? false, family: o["family"]?.string ?? "",
                    tokenizer: o["tokenizer"]?.string ?? "", pretokenizer: o["pretokenizer"]?.string ?? "")
    }

    static func save(_ p: Place) -> JSONValue {
        .obj(("kind", .string(p.kind.rawValue)), ("path", .string(p.path)), ("auto", .bool(p.auto)), ("why", .string(p.why)))
    }

    static func loadPlace(_ o: JSONValue) -> Place {
        Place(PlaceKind(rawValue: o["kind"]?.string ?? "") ?? .folder, o["path"]?.string ?? "", o["auto"]?.bool ?? false, o["why"]?.string ?? "")
    }

    /// The places earlier drive sweeps found, however old, to show before sweeping again.
    public func cachedPlaces() -> [Place] { locked { sweeps.values.flatMap(\.places) } }

    /// The suggestions earlier drive sweeps made.
    public func cachedSuggestions() -> [Suggestion] { locked { sweeps.values.flatMap(\.suggestions) } }

    /// Reads what earlier looks found. A missing or unreadable file means nothing is known yet.
    public func load() {
        locked {
            loadedValue = true
            places.removeAll()
            headers.removeAll()
            sweeps.removeAll()
            swept.removeAll()
            guard let data = FileManager.default.contents(atPath: file),
                  let root = try? DotnetJSON.parse(bytes: [UInt8](data)), root.members != nil,
                  root["version"]?.int == 2 else { return }
            for p in root["places"]?.array ?? [] {
                guard let po = p["place"], po.members != nil else { continue }
                let e = Entry(ModelFinder.loadPlace(po))
                e.state = p["state"]?.string ?? "ok"
                e.checked = p["checked"]?.string ?? ""
                for d in p["dirs"]?.members ?? [] { e.dirs[d.key] = d.value.int ?? 0 }
                for f in p["files"]?.array ?? [] where f.members != nil {
                    e.files.append(StoreFile(f["path"]?.string ?? "", f["title"]?.string ?? "", f["publisher"]?.string ?? "",
                                             (f["projectors"]?.array ?? []).map { $0.string ?? "" },
                                             PlaceKind(rawValue: f["kind"]?.string ?? "") ?? e.place.kind))
                }
                places[e.place.path] = e
            }
            for h in root["headers"]?.members ?? [] where h.value.members != nil {
                headers[h.key] = Header(size: h.value["size"]?.int ?? -1, stamp: h.value["stamp"]?.int ?? -1, info: ModelFinder.loadGguf(h.value["gguf"]))
            }
            for s in root["sweeps"]?.array ?? [] where s.members != nil {
                let r = s["root"]?.string ?? ""
                sweeps[r] = Swept(r, (s["places"]?.array ?? []).filter { $0.members != nil }.map(ModelFinder.loadPlace),
                                  (s["suggestions"]?.array ?? []).filter { $0.members != nil }.map {
                                      Suggestion($0["path"]?.string ?? "", Int($0["files"]?.int ?? 0), $0["bytes"]?.int ?? 0)
                                  },
                                  Int(s["folders"]?.int ?? 0), s["complete"]?.bool ?? false)
                swept[r] = s["checked"]?.string ?? ""
            }
        }
    }

    /// Writes `models-found.json` (to `.tmp`, then moved over). Call with the gate held.
    private func write() {
        let placesJson: [JSONValue] = places.values.map { e in
            .obj(("place", ModelFinder.save(e.place)), ("state", .string(e.state)), ("checked", .string(e.checked)),
                 ("dirs", .object(e.dirs.keys.sorted().map { JSONMember($0, .int(e.dirs[$0]!)) })),
                 ("files", .array(e.files.map { f in
                     .obj(("path", .string(f.path)), ("title", .string(f.title)), ("publisher", .string(f.publisher)),
                          ("projectors", .strings(f.projectors)), ("kind", .string(f.kind.rawValue)))
                 })))
        }
        let headersJson: [JSONMember] = zip(headers.keys, headers.values).map { k, h in
            JSONMember(k, .obj(("size", .int(h.size)), ("stamp", .int(h.stamp)), ("gguf", h.info.map(ModelFinder.save) ?? .null)))
        }
        let sweepsJson: [JSONValue] = sweeps.values.map { s in
            .obj(("root", .string(s.root)), ("checked", .string(swept[s.root] ?? "")), ("complete", .bool(s.complete)),
                 ("folders", .int(Int64(s.folders))), ("places", .array(s.places.map(ModelFinder.save))),
                 ("suggestions", .array(s.suggestions.map { .obj(("path", .string($0.path)), ("files", .int(Int64($0.files))), ("bytes", .int($0.bytes))) })))
        }
        let root = JSONValue.obj(("version", .int(2)), ("places", .array(placesJson)), ("headers", .object(headersJson)), ("sweeps", .array(sweepsJson)))
        let fm = FileManager.default
        do {
            try fm.createDirectory(atPath: ModelPaths.directory(file), withIntermediateDirectories: true)
            let temp = file + ".tmp"
            try Data(DotnetJSON.encode(root).utf8).write(to: URL(fileURLWithPath: temp))
            if rename(temp, file) != 0 { try? fm.removeItem(atPath: temp) }
        } catch {}
    }

    // ---- Sweeping drives -----------------------------------------------------------------

    /// Sweeps each root that has not been swept completely in the last 24 hours (or every root when
    /// forced). Roots in `patient` get no time limit.
    public func sweeps(_ roots: [String], force: Bool, patient: [String], progress: ((LookProgress) -> Void)?,
                       cancelled: (() -> Bool)? = nil) throws -> [Swept] {
        let patientKeys = Set(patient.map(PathOrder.key))
        var result: [Swept] = []
        for (i, r) in roots.enumerated() {
            let (known, when): (Swept?, String) = locked { (sweeps[r], swept[r] ?? "") }
            if !force, let known, known.complete, let at = Clock.parse(when)?.date(assume: Clock.utc),
               Date().timeIntervalSince(at) < ModelFinder.sweepAgain {
                result.append(known)
                continue
            }
            if !FileFacts.directoryExists(r) { continue }
            let s = try Stores.sweep(r, Stores.sweepDepth, budget: patientKeys.contains(PathOrder.key(r)) ? nil : Budget(seconds: ModelFinder.slowAfter),
                                     folders: { n in progress?(LookProgress(r, i, roots.count, n)) }, cancelled: cancelled)
            locked {
                sweeps[r] = s
                swept[r] = Clock.isoNow()
            }
            result.append(s)
        }
        locked { write() }
        return result
    }

    // ---- Looking -------------------------------------------------------------------------

    private func unchanged(_ e: Entry) -> Bool {
        if e.state != "ok" || e.dirs.isEmpty { return false }
        for (dir, stamp) in e.dirs where Stores.stamp(dir) != stamp { return false }
        for f in e.files {
            guard FileFacts.fileExists(f.path), let h = headers[f.path],
                  h.size == FileFacts.size(f.path), h.stamp == FileFacts.stamp(f.path) else { return false }
        }
        return true
    }

    private func info(_ path: String, _ size: Int64, _ stamp: Int64) -> Gguf? {
        let cached: Header? = locked { headers[path] }
        if let h = cached, h.size == size, h.stamp == stamp { return h.info }
        let read = Gguf.read(path)
        locked {
            headersReadValue += 1
            headers[path] = Header(size: size, stamp: stamp, info: read)
        }
        return read
    }

    static func imports(_ imports: [String]) -> [String] {
        PathOrder.distinct(imports.map { DotnetText.trim($0) }.filter { !$0.isEmpty }.map(Stores.norm))
    }

    static func add(_ models: inout [LocalModel], _ place: Place, _ f: StoreFile, _ size: Int64, _ info: Gguf?) {
        if let info, info.isAudio, !info.isSpeech { return }
        let shards = Models.shards(f.path)
        var bytes = size
        if shards.count > 1 {
            if !shards.allSatisfy(FileFacts.fileExists) { return }
            bytes = shards.reduce(0) { $0 + FileFacts.size($1) }
        }
        let origin = f.kind == place.kind ? place : place.with(kind: f.kind)
        models.append(LocalModel(path: f.path, title: f.title, publisher: f.publisher, origin: origin.origin, quant: Gguf.quant(f.title),
                                 bytes: bytes, managed: place.kind == .library, info: info, projectors: f.projectors, place: place.path))
    }

    /// The models in what was found before, without touching the disk beyond checking that the
    /// files are still there. Used to show the Library at once while a look runs.
    public func remembered(_ plan: [Place], _ imports: [String]) -> [LocalModel] {
        var models: [LocalModel] = []
        var seen = Set<String>()
        let chosen = Place(.imported, "", false, "chosen")
        locked {
            for place in plan {
                guard let e = places[place.path] else { continue }
                for f in e.files where seen.insert(PathOrder.key(f.path)).inserted {
                    if let h = headers[f.path], FileFacts.fileExists(f.path) { ModelFinder.add(&models, place, f, h.size, h.info) }
                }
            }
            for path in ModelFinder.imports(imports) where seen.insert(PathOrder.key(path)).inserted {
                if let h = headers[path], FileFacts.fileExists(path) {
                    ModelFinder.add(&models, chosen, StoreFile(path, LocalModel.clean(path), "", Models.projectorsFor(path), .imported), h.size, h.info)
                }
            }
        }
        Models.remember(models)
        return models
    }

    /// Reads every place in the plan (models.md 2.6.7): a place whose folders and files have not
    /// changed since the last look is not read again. Then the files the editor chose one by one.
    /// A file found in two places stays with the first. Added folders, and places in `patient`
    /// excepted, stop after 15 seconds and are reported slow.
    public func look(_ plan: [Place], _ imports: [String], patient: [String],
                     progress: ((LookProgress, PlaceReport?) -> Void)? = nil, cancelled: (() -> Bool)? = nil) throws -> [LocalModel] {
        let patientKeys = Set(patient.map(PathOrder.key))
        let before: Set<String> = locked {
            placesReadValue = 0
            headersReadValue = 0
            newValue = []
            return Set(places.values.flatMap { $0.files.map { PathOrder.key($0.path) } })
        }
        let first = locked { before.isEmpty && places.count == 0 }
        var models: [LocalModel] = []
        var seen = Set<String>()
        var reports: [PlaceReport] = []
        let imported = ModelFinder.imports(imports)
        let total = plan.count + (imported.isEmpty ? 0 : 1)
        for (i, place) in plan.enumerated() {
            if cancelled?() == true { throw CancellationError() }
            progress?(LookProgress(place.path, i, total, 0), nil)
            var e: Entry? = locked { places[place.path] }
            if !FileFacts.directoryExists(place.path) {
                let r0 = PlaceReport(place, "missing", 0, 0, 0, false)
                reports.append(r0)
                progress?(LookProgress(place.path, i + 1, total, 0), r0)
                continue
            }
            var reread = false
            let stale: Bool = locked { e == nil || e!.place.kind != place.kind || !unchanged(e!) }
            if stale {
                reread = true
                locked { placesReadValue += 1 }
                var dirs: [String: Int64] = [:]
                let budget = place.auto || patientKeys.contains(PathOrder.key(place.path)) ? nil : Budget(seconds: ModelFinder.slowAfter)
                let files = Stores.read(place, &dirs, budget: budget)
                let fresh = Entry(place)
                fresh.state = budget?.expired == true ? "slow" : "ok"
                fresh.checked = Clock.isoNow()
                fresh.dirs = dirs
                fresh.files = files
                e = fresh
                locked { places[place.path] = fresh }
            }
            guard let entry = e else { continue }
            var count = 0, newCount = 0
            var bytes: Int64 = 0
            for f in entry.files {
                if !seen.insert(PathOrder.key(f.path)).inserted { continue }
                if !FileFacts.fileExists(f.path) { continue }
                let size = FileFacts.size(f.path)
                let header = info(f.path, size, FileFacts.stamp(f.path))
                let n = models.count
                ModelFinder.add(&models, place, f, size, header)
                if models.count > n {
                    count += 1
                    bytes += models[models.count - 1].bytes
                    if !first && !before.contains(PathOrder.key(f.path)) {
                        newCount += 1
                        locked { newValue.append(f.path) }
                    }
                }
            }
            let report = PlaceReport(place, entry.state, count, newCount, bytes, reread)
            reports.append(report)
            progress?(LookProgress(place.path, i + 1, total, 0), report)
        }
        if !imported.isEmpty {
            let chosen = Place(.imported, "", false, "chosen")
            for path in imported {
                if !seen.insert(PathOrder.key(path)).inserted || !FileFacts.fileExists(path) { continue }
                let size = FileFacts.size(path)
                ModelFinder.add(&models, chosen, StoreFile(path, LocalModel.clean(path), "", Models.projectorsFor(path), .imported), size,
                                info(path, size, FileFacts.stamp(path)))
            }
        }
        locked {
            // Places no longer in the plan, and headers of files no longer listed anywhere, are forgotten.
            let planned = Set(plan.map { PathOrder.key($0.path) })
            places.remove { !planned.contains(PathOrder.key($0)) }
            let listed = Set(places.values.flatMap { $0.files.map { PathOrder.key($0.path) } } + imported.map(PathOrder.key))
            headers.remove { !listed.contains(PathOrder.key($0)) }
            reportsValue = reports
            write()
        }
        Models.remember(models)
        return models
    }
}
