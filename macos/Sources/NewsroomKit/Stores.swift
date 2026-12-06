// Where Ollama, LM Studio, Hugging Face and Unsloth keep their models, and how each lays them out
// (windows/Newsroom/Stores.cs, models.md 2.6). Files are read where they are; nothing here writes,
// copies or moves a model.
import Foundation
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif

/// Who keeps the models in a place. The order is the order places are shown and read in.
public enum PlaceKind: String, Sendable, Equatable, Hashable, CaseIterable {
    case ollama = "Ollama"
    case lmStudio = "LMStudio"
    case huggingFace = "HuggingFace"
    case unsloth = "Unsloth"
    case library = "Library"
    case folder = "Folder"
    case imported = "Imported"
}

/// A folder that holds models. Auto places are found; the others were added by hand.
public struct Place: Sendable, Equatable, Hashable {
    public let kind: PlaceKind
    public let path: String
    public let auto: Bool
    public let why: String

    public init(_ kind: PlaceKind, _ path: String, _ auto: Bool, _ why: String) {
        self.kind = kind
        self.path = path
        self.auto = auto
        self.why = why
    }

    public var name: String {
        switch kind {
        case .ollama: return "Ollama"
        case .lmStudio: return "LM Studio"
        case .huggingFace: return "Hugging Face"
        case .unsloth: return "Unsloth"
        case .library: return "Red String"
        case .imported: return "Files you chose"
        case .folder: return path
        }
    }

    /// The origin line under a model (ui.md 11.9).
    public var origin: String {
        switch kind {
        case .ollama: return "Ollama"
        case .lmStudio: return "LM Studio"
        case .huggingFace: return "Hugging Face cache"
        case .unsloth: return "Unsloth"
        case .library: return "Downloaded"
        case .imported: return "Imported"
        case .folder: return "Added folder"
        }
    }

    public func with(kind: PlaceKind) -> Place { Place(kind, path, auto, why) }
    public func with(path: String) -> Place { Place(kind, path, auto, why) }
}

/// A model file as a store lists it, before its header is read.
public struct StoreFile: Sendable, Equatable {
    public let path: String
    public let title: String
    public let publisher: String
    public let projectors: [String]
    public let kind: PlaceKind

    public init(_ path: String, _ title: String, _ publisher: String, _ projectors: [String], _ kind: PlaceKind) {
        self.path = path
        self.title = title
        self.publisher = publisher
        self.projectors = projectors
        self.kind = kind
    }
}

/// A folder with GGUF files that belongs to no app, seen while sweeping a drive.
public struct Suggestion: Sendable, Equatable {
    public let path: String
    public let files: Int
    public let bytes: Int64

    public init(_ path: String, _ files: Int, _ bytes: Int64) {
        self.path = path
        self.files = files
        self.bytes = bytes
    }
}

/// A time limit for reading one place. `expired` is set when reading stopped early.
public final class Budget: @unchecked Sendable {
    private let started = DispatchTime.now().uptimeNanoseconds
    private let limit: UInt64
    private let lock = NSLock()
    private var expiredValue = false

    public init(seconds: Double) {
        limit = UInt64(max(0, seconds) * 1_000_000_000)
    }

    public var expired: Bool { lock.withLock { expiredValue } }

    public func over() -> Bool {
        lock.withLock {
            if DispatchTime.now().uptimeNanoseconds - started > limit { expiredValue = true }
            return expiredValue
        }
    }
}

/// What one sweep of a drive or home folder turned up.
public struct Swept: Sendable, Equatable {
    public let root: String
    public let places: [Place]
    public let suggestions: [Suggestion]
    public let folders: Int
    public let complete: Bool

    public init(_ root: String, _ places: [Place], _ suggestions: [Suggestion], _ folders: Int, _ complete: Bool) {
        self.root = root
        self.places = places
        self.suggestions = suggestions
        self.folders = folders
        self.complete = complete
    }
}

/// Paths compared and sorted as .NET `StringComparer.OrdinalIgnoreCase` does (models.md 2.6.6):
/// UTF-16 code units after upper-casing each, so `_` sorts after letters.
public enum PathOrder {
    /// The folded form two paths share when they are the same ignoring case.
    public static func key(_ path: String) -> String { DotnetText.upperInvariant(path) }

    public static func equal(_ a: String, _ b: String) -> Bool { DotnetText.ordinalEquals(key(a), key(b)) }

    public static func less(_ a: String, _ b: String) -> Bool {
        key(a).utf16.lexicographicallyPrecedes(key(b).utf16)
    }

    /// A stable sort by a text, ordinal ignoring case (LINQ `OrderBy(…, OrdinalIgnoreCase)`).
    public static func sorted<T>(_ items: [T], by text: (T) -> String) -> [T] {
        let keyed = items.enumerated().map { (offset: $0.offset, key: key(text($0.element)), item: $0.element) }
        return keyed.sorted { a, b in
            if a.key.utf16.elementsEqual(b.key.utf16) { return a.offset < b.offset }
            return a.key.utf16.lexicographicallyPrecedes(b.key.utf16)
        }.map(\.item)
    }

    public static func sorted(_ items: [String]) -> [String] { sorted(items) { $0 } }

    /// The items without repeats (ignoring case), first kept.
    public static func distinct(_ items: [String]) -> [String] {
        var seen = Set<String>()
        return items.filter { seen.insert(key($0)).inserted }
    }
}

/// Files and folders as the finder sees them: folders and files follow links, stamps are Unix ms.
enum FileFacts {
    /// `stat` (following links), or nil.
    static func info(_ path: String) -> stat? {
        var s = stat()
        return stat(path, &s) == 0 ? s : nil
    }

    /// `lstat` (not following links), or nil.
    static func linkInfo(_ path: String) -> stat? {
        var s = stat()
        return lstat(path, &s) == 0 ? s : nil
    }

    static func isDirectory(_ s: stat) -> Bool { (s.st_mode & S_IFMT) == S_IFDIR }
    static func isLink(_ s: stat) -> Bool { (s.st_mode & S_IFMT) == S_IFLNK }

    static func directoryExists(_ path: String) -> Bool {
        guard !path.isEmpty, let s = info(path) else { return false }
        return isDirectory(s)
    }

    static func fileExists(_ path: String) -> Bool {
        guard !path.isEmpty, let s = info(path) else { return false }
        return !isDirectory(s)
    }

    static func milliseconds(_ s: stat) -> Int64 {
        #if canImport(Darwin)
        let t = s.st_mtimespec
        #else
        let t = s.st_mtim
        #endif
        let seconds = Int64(t.tv_sec), nanos = Int64(t.tv_nsec)
        return seconds * 1000 + (nanos >= 0 ? nanos / 1_000_000 : (nanos - 999_999) / 1_000_000)
    }

    /// Last-write time in Unix milliseconds, following links (0 when unreadable).
    static func stamp(_ path: String) -> Int64 {
        guard let s = info(path) else { return 0 }
        return milliseconds(s)
    }

    /// Size in bytes, following links (0 when unreadable).
    static func size(_ path: String) -> Int64 {
        guard let s = info(path) else { return 0 }
        return Int64(s.st_size)
    }

    /// The names in a folder, or none when it cannot be read.
    static func names(_ dir: String) -> [String] {
        (try? FileManager.default.contentsOfDirectory(atPath: dir)) ?? []
    }
}

/// Where Ollama, LM Studio, Hugging Face and Unsloth keep their models (models.md 2.6).
public enum Stores {
    public static let sweepDepth = 4
    public static let folderDepth = 6
    public static let storeDepth = 6

    /// Folder names a drive sweep never enters (compared ignoring case).
    public static let skipped: [String] = [
        "Windows", "Program Files", "Program Files (x86)", "ProgramData", "$Recycle.Bin",
        "$WinREAgent", "System Volume Information", "Recovery", "PerfLogs", "AppData",
        "node_modules", "__pycache__", "site-packages", "venv", "Library", "System",
        "Applications", "private", "proc", "sys", "dev", "run", "snap", "boot", "etc", "usr",
        "bin", "sbin", "lib", "lib32", "lib64", "var", "tmp", "lost+found",
    ]

    /// Hidden folders a sweep still enters, because apps keep models in them.
    public static let hiddenAllowed: [String] = [".ollama", ".lmstudio", ".cache", ".unsloth", "huggingface", "hub", "lm-studio"]

    static let skippedKeys = Set(skipped.map(PathOrder.key))
    static let hiddenKeys = Set(hiddenAllowed.map(PathOrder.key))

    static let blobRx = Rx(#"^sha256-[0-9a-f]{64}$"#)
    static let repoRx = Rx(#"^models--([^\\/]+?)--(.+)$"#)

    static func join(_ a: String, _ rest: String...) -> String {
        var out = a
        for p in rest { out = ModelPaths.join(out, p) }
        return out
    }

    static func env(_ env: (String) -> String?, _ name: String) -> String? {
        guard let raw = env(name) else { return nil }
        let v = DotnetText.trim(DotnetText.trim(raw), "\"'")
        return v.isEmpty ? nil : v
    }

    /// The places each app keeps models in by default, by environment variable, or by its own
    /// settings, that exist on this computer. Order: Ollama, LM Studio, Hugging Face, Unsloth.
    /// `system` is where Linux packages keep the Ollama service's models; none on a Mac.
    public static func known(env get: (String) -> String?, home: String, system: [String] = []) -> [Place] {
        var all: [Place] = []
        // Ollama
        if let om = env(get, "OLLAMA_MODELS") { all.append(Place(.ollama, om, true, "OLLAMA_MODELS")) }
        all.append(Place(.ollama, join(home, ".ollama", "models"), true, "default"))
        for s in system { all.append(Place(.ollama, s, true, "system")) }
        // LM Studio
        for lms in lmStudioHomes(home) {
            if let custom = lmStudioDownloads(lms) {
                all.append(Place(.lmStudio, custom, true, "LM Studio settings"))
            } else {
                all.append(Place(.lmStudio, join(lms, "models"), true, "default"))
            }
        }
        // Hugging Face (llama.cpp's -hf downloads use the same layout under LLAMA_CACHE)
        if let hc = env(get, "HF_HUB_CACHE") { all.append(Place(.huggingFace, hc, true, "HF_HUB_CACHE")) }
        if let hc2 = env(get, "HUGGINGFACE_HUB_CACHE") { all.append(Place(.huggingFace, hc2, true, "HUGGINGFACE_HUB_CACHE")) }
        if let hh = env(get, "HF_HOME") { all.append(Place(.huggingFace, join(hh, "hub"), true, "HF_HOME")) }
        if let xc = env(get, "XDG_CACHE_HOME") { all.append(Place(.huggingFace, join(xc, "huggingface", "hub"), true, "XDG_CACHE_HOME")) }
        all.append(Place(.huggingFace, join(home, ".cache", "huggingface", "hub"), true, "default"))
        if let lc = env(get, "LLAMA_CACHE") { all.append(Place(.huggingFace, lc, true, "LLAMA_CACHE")) }
        // Unsloth Studio
        let studio = env(get, "UNSLOTH_STUDIO_HOME")
            ?? env(get, "STUDIO_HOME")
            ?? env(get, "UNSLOTH_HOME").map { join($0, "studio") }
            ?? join(home, ".unsloth", "studio")
        all.append(Place(.unsloth, join(studio, "exports"), true, "Unsloth Studio"))
        all.append(Place(.unsloth, join(studio, "outputs"), true, "Unsloth Studio"))
        all.append(Place(.unsloth, join(studio, "cache", "huggingface", "hub"), true, "Unsloth Studio"))
        return distinct(all.filter { FileFacts.directoryExists($0.path) && ($0.kind != .ollama || isOllama($0.path)) })
    }

    /// Where Linux packages put Ollama's service user's models.
    public static let systemOllama = [
        "/usr/share/ollama/.ollama/models",
        "/var/lib/ollama/.ollama/models",
        "/var/lib/ollama/models",
        "/var/lib/ollama",
    ]

    /// The places without repeats (paths compared after `norm`, ignoring case); the first is kept.
    public static func distinct(_ places: [Place]) -> [Place] {
        var seen = Set<String>()
        return places.filter { seen.insert(PathOrder.key(norm($0.path))).inserted }
    }

    /// The full path, standardized, without a trailing separator.
    public static func norm(_ path: String) -> String {
        if path.isEmpty { return path }
        var full = ModelPaths.full(path)
        while full.count > 1 && full.hasSuffix("/") { full.removeLast() }
        return full
    }

    /// LM Studio's home folders: the one its pointer file names, then its old and new defaults.
    public static func lmStudioHomes(_ home: String) -> [String] {
        var homes: [String] = []
        let pointer = join(home, ".lmstudio-home-pointer")
        if FileFacts.fileExists(pointer), let data = FileManager.default.contents(atPath: pointer) {
            let named = DotnetText.trim(DotnetText.trimStart(DotnetText.trim(Backup.decodeText([UInt8](data))), "\u{FEFF}"))
            if !named.isEmpty { homes.append(named) }
        }
        homes.append(join(home, ".cache", "lm-studio"))
        homes.append(join(home, ".lmstudio"))
        return PathOrder.distinct(homes.filter(FileFacts.directoryExists))
    }

    /// The downloads folder LM Studio's settings name, if any.
    public static func lmStudioDownloads(_ lmHome: String) -> String? {
        let file = join(lmHome, "settings.json")
        guard FileFacts.fileExists(file), let data = FileManager.default.contents(atPath: file),
              let root = try? DotnetJSON.parse(bytes: [UInt8](data)),
              let folder = root["downloadsFolder"]?.string else { return nil }
        let trimmed = DotnetText.trim(folder)
        return trimmed.isEmpty ? nil : trimmed
    }

    public static func isOllama(_ dir: String) -> Bool {
        FileFacts.directoryExists(join(dir, "blobs"))
            && (FileFacts.directoryExists(join(dir, "manifests")) || FileFacts.directoryExists(join(dir, "manifests-v2")))
    }

    static func isHub(_ dir: String) -> Bool {
        FileFacts.names(dir).contains { $0.hasPrefix("models--") && FileFacts.directoryExists(join(dir, $0)) }
    }

    // ---- Reading a place ---------------------------------------------------------------

    /// The model files in a place, sorted by path (ordinal, ignoring case). Every folder walked is
    /// added to `dirs` with its last-write time, so a later look can tell whether anything changed.
    public static func read(_ place: Place, _ dirs: inout [String: Int64], budget: Budget? = nil) -> [StoreFile] {
        if !FileFacts.directoryExists(place.path) { return [] }
        switch place.kind {
        case .ollama: return ollama(place.path, &dirs)
        case .huggingFace: return hub(place.path, &dirs)
        case .unsloth where isHub(place.path): return hub(place.path, &dirs, unsloth: true)
        case .lmStudio, .library: return files(place, storeDepth, &dirs, budget, publisher: true)
        case .unsloth: return files(place, storeDepth, &dirs, budget, publisher: false)
        default: return files(place, folderDepth, &dirs, budget, publisher: false)
        }
    }

    /// A folder's last-write time in Unix milliseconds (0 when unreadable).
    public static func stamp(_ path: String) -> Int64 { FileFacts.stamp(path) }

    /// Subfolders (links to folders included).
    static func children(_ dir: String) -> [String] {
        FileFacts.names(dir).map { join(dir, $0) }.filter(FileFacts.directoryExists)
    }

    /// The `*.gguf` files directly in a folder.
    static func ggufs(_ dir: String) -> [String] {
        FileFacts.names(dir)
            .filter { DotnetText.lowerInvariant($0).hasSuffix(".gguf") }
            .map { join(dir, $0) }
            .filter(FileFacts.fileExists)
    }

    /// Every *.gguf at most `depth` folders below `root`.
    static func walk(_ root: String, _ depth: Int, _ dirs: inout [String: Int64], _ budget: Budget?) -> [String] {
        var files: [String] = []
        func visit(_ dir: String, _ level: Int) {
            if budget?.over() == true { return }
            dirs[dir] = stamp(dir)
            files += ggufs(dir)
            if level >= depth { return }
            for child in children(dir) {
                if DotnetText.startsWithIgnoreCase(ModelPaths.fileName(child), ".unsloth_gguf_convert_") { continue }
                visit(child, level + 1)
            }
        }
        visit(root, 0)
        return files
    }

    static func files(_ place: Place, _ depth: Int, _ dirs: inout [String: Int64], _ budget: Budget?, publisher: Bool) -> [StoreFile] {
        let found = walk(place.path, depth, &dirs, budget)
        let base = place.path.hasSuffix("/") ? place.path : place.path + "/"
        return PathOrder.sorted(found.filter(Models.isEntry)).map { f in
            let relative = f.hasPrefix(base) ? String(f.dropFirst(base.count)) : ModelPaths.fileName(f)
            let rel = relative.split(whereSeparator: { $0 == "/" || $0 == "\\" }).map(String.init)
            var who = publisher && rel.count > 1 ? rel[0] : ""
            if place.kind == .library { who = DotnetText.split(who, "_")[0] }
            return StoreFile(f, LocalModel.clean(f), who, Models.projectorsFor(f), place.kind)
        }
    }

    /// A Hugging Face hub cache: `models--{org}--{name}/snapshots/{rev}/…/*.gguf`.
    public static func hub(_ hub: String, _ dirs: inout [String: Int64], unsloth: Bool = false) -> [StoreFile] {
        var found: [StoreFile] = []
        dirs[hub] = stamp(hub)
        for repo in PathOrder.sorted(children(hub)) {
            guard let m = repoRx.firstMatch(ModelPaths.fileName(repo)) else { continue }
            let org = m.group(1)
            let snapshots = join(repo, "snapshots")
            dirs[repo] = stamp(repo)
            if !FileFacts.directoryExists(snapshots) { continue }
            for file in PathOrder.sorted(walk(snapshots, 5, &dirs, nil).filter(Models.isEntry)) {
                let kind: PlaceKind = unsloth || DotnetText.ordinalEquals(PathOrder.key(org), "UNSLOTH") ? .unsloth : .huggingFace
                found.append(StoreFile(file, LocalModel.clean(file), org, Models.projectorsFor(file), kind))
            }
        }
        return found
    }

    // ---- Ollama --------------------------------------------------------------------------

    static let modelLayer = "application/vnd.ollama.image.model"
    static let projectorLayer = "application/vnd.ollama.image.projector"
    static let tensorLayer = "application/vnd.ollama.image.tensor"
    static let listType = "application/vnd.ollama.manifest.list.v2+json"

    public static func blobPath(_ models: String, _ digest: String) -> String {
        join(models, "blobs", digest.replacingOccurrences(of: ":", with: "-"))
    }

    static func json(_ path: String) -> JSONValue? {
        guard FileFacts.fileExists(path), let data = FileManager.default.contents(atPath: path),
              let v = try? DotnetJSON.parse(bytes: [UInt8](data)), v.members != nil else { return nil }
        return v
    }

    static func str(_ v: JSONValue?) -> String { v?.string ?? "" }

    /// Models named by Ollama's manifests (both the manifests and manifests-v2 trees), each pointing
    /// at its GGUF weight blob. Safetensors models, cloud models and split weights are skipped.
    public static func ollama(_ models: String, _ dirs: inout [String: Int64]) -> [StoreFile] {
        var named: [(name: String, publisher: String, blob: String, projectors: [String])] = []
        for tree in ["manifests-v2", "manifests"] {
            let top = join(models, tree)
            if !FileFacts.directoryExists(top) { continue }
            dirs[top] = stamp(top)
            for host in PathOrder.sorted(children(top)) {
                dirs[host] = stamp(host)
                for ns in PathOrder.sorted(children(host)) {
                    dirs[ns] = stamp(ns)
                    for model in PathOrder.sorted(children(ns)) {
                        dirs[model] = stamp(model)
                        let tags = FileFacts.names(model).map { join(model, $0) }.filter(FileFacts.fileExists)
                        for tag in PathOrder.sorted(tags) {
                            let hostFolder = ModelPaths.fileName(host)
                            let hostName = hostFolder.removingPercentEncoding ?? hostFolder
                            let space = ModelPaths.fileName(ns)
                            let name = (hostName == "registry.ollama.ai" || hostName == "ollama.com" ? "" : hostName + "/")
                                + (space == "library" ? "" : space + "/")
                                + ModelPaths.fileName(model) + ":" + ModelPaths.fileName(tag)
                            if let m = manifest(models, tag) {
                                named.append((name, space == "library" ? "" : space, m.blob, m.projectors))
                            }
                        }
                    }
                }
            }
        }
        var byName = Set<String>()
        var byBlob = Set<String>()
        return PathOrder.sorted(named) { $0.name }
            .filter { byName.insert($0.name).inserted && byBlob.insert(PathOrder.key($0.blob)).inserted }
            .map { StoreFile($0.blob, $0.name, $0.publisher, $0.projectors, .ollama) }
    }

    /// The GGUF weight and projectors a manifest points at, or nil when it has no usable GGUF.
    public static func manifest(_ models: String, _ file: String) -> (blob: String, projectors: [String])? {
        guard var m = json(file) else { return nil }
        if str(m["mediaType"]) == listType {
            var chosen: JSONValue? = nil
            for c in m["manifests"]?.array ?? [] {
                guard c.members != nil else { continue }
                let format = str(c["format"])
                let runner = str(c["runner"])
                if format != "gguf" && runner != "llamacpp" && runner != "ggml" { continue }
                chosen = c["layers"]?.array != nil ? c : json(blobPath(models, str(c["digest"])))
                if chosen != nil { break }
            }
            guard let chosen else { return nil }
            m = chosen
        }
        if str(m["format"]) == "safetensors" { return nil }
        let layers = (m["layers"]?.array ?? []).filter { $0.members != nil }
        if layers.contains(where: { str($0["mediaType"]) == tensorLayer }) { return nil }
        let weights = layers.filter { str($0["mediaType"]) == modelLayer }
        if weights.count != 1 { return nil }
        if let config = m["config"], config.members != nil, let cfg = json(blobPath(models, str(config["digest"]))) {
            if !str(cfg["remote_host"]).isEmpty || !str(cfg["remote_model"]).isEmpty { return nil }
            if str(cfg["model_format"]) == "safetensors" { return nil }
        }
        let digest = str(weights[0]["digest"]).replacingOccurrences(of: ":", with: "-")
        if !blobRx.isMatch(digest) { return nil }
        let blob = blobPath(models, digest)
        if !isGguf(blob) { return nil }
        let projectors = layers
            .filter { str($0["mediaType"]) == projectorLayer }
            .map { blobPath(models, str($0["digest"])) }
            .filter(FileFacts.fileExists)
        return (blob, projectors)
    }

    /// Whether a file starts with the bytes `GGUF`.
    public static func isGguf(_ path: String) -> Bool {
        guard FileFacts.fileExists(path), let h = FileHandle(forReadingAtPath: path) else { return false }
        defer { try? h.close() }
        guard let magic = try? h.read(upToCount: 4) else { return false }
        return [UInt8](magic) == [0x47, 0x47, 0x55, 0x46]
    }

    // ---- Sweeping a drive ----------------------------------------------------------------

    /// Looks through `root`, at most `depth` folders deep, for the folders apps keep models in,
    /// and for folders of GGUF files that belong to no app. System, code and hidden folders are
    /// skipped, and links are not followed. Stops early, with `complete` false, when the budget
    /// runs out. Throws `CancellationError` when `cancelled` says so.
    public static func sweep(_ root: String, _ depth: Int, budget: Budget? = nil, folders: ((Int) -> Void)? = nil,
                             cancelled: (() -> Bool)? = nil) throws -> Swept {
        var places: [Place] = []
        var suggestions: [Suggestion] = []
        var count = 0
        var complete = true
        let why = "found in " + root
        func visit(_ dir: String, _ level: Int) throws {
            if cancelled?() == true { throw CancellationError() }
            if budget?.over() == true {
                complete = false
                return
            }
            count += 1
            if count % 200 == 0 { folders?(count) }
            var trimmed = dir
            while trimmed.count > 1 && trimmed.hasSuffix("/") { trimmed.removeLast() }
            let name = ModelPaths.fileName(trimmed)
            if isOllama(dir) {
                places.append(Place(.ollama, dir, true, why))
                return
            }
            if isHub(dir) {
                places.append(Place(.huggingFace, dir, true, why))
                return
            }
            if PathOrder.equal(name, ".unsloth") {
                for sub in ["exports", "outputs"] where FileFacts.directoryExists(join(dir, "studio", sub)) {
                    places.append(Place(.unsloth, join(dir, "studio", sub), true, why))
                }
                return
            }
            if [".lmstudio", "lm-studio", "lmstudio", "LM Studio"].contains(name) && FileFacts.directoryExists(join(dir, "models")) {
                places.append(Place(.lmStudio, lmStudioDownloads(dir) ?? join(dir, "models"), true, why))
                return
            }
            let entries = ggufs(dir).filter(Models.isEntry)
            if !entries.isEmpty && level > 0 {
                let bytes = entries.reduce(Int64(0)) { $0 + FileFacts.size($1) }
                suggestions.append(Suggestion(dir, entries.count, bytes))
                return
            }
            if level >= depth { return }
            let subfolders = FileFacts.names(dir).map { join(dir, $0) }.filter { path in
                guard let s = FileFacts.linkInfo(path) else { return false }
                return FileFacts.isDirectory(s) && !FileFacts.isLink(s)
            }
            for child in PathOrder.sorted(subfolders) {
                let n = ModelPaths.fileName(child)
                if skippedKeys.contains(PathOrder.key(n)) { continue }
                if n.hasPrefix(".") && !hiddenKeys.contains(PathOrder.key(n)) { continue }
                try visit(child, level + 1)
            }
        }
        try visit(root, 0)
        folders?(count)
        return Swept(root, places, suggestions, count, complete)
    }

    /// The signed-in user's home folder.
    public static var home: String { SystemInfo.home }

    /// The roots a sweep reads on a Mac (models.md 2.6.4): the home folder, then each folder in
    /// `/Volumes` that is not a link to `/`, then the drives the editor added.
    public static func sweepRoots(home: String, drives: [String]) -> [String] {
        var roots = [home]
        for name in PathOrder.sorted(FileFacts.names("/Volumes")) {
            let path = join("/Volumes", name)
            guard let s = FileFacts.linkInfo(path) else { continue }
            if FileFacts.isLink(s) {
                let target = URL(fileURLWithPath: path).resolvingSymlinksInPath().path
                if target == "/" { continue }
                if !FileFacts.directoryExists(path) { continue }
            } else if !FileFacts.isDirectory(s) {
                continue
            }
            roots.append(path)
        }
        roots += drives.map { DotnetText.trim($0) }.filter { !$0.isEmpty }.map(norm)
        return PathOrder.distinct(roots)
    }

    /// The places to read, in the order they are shown: Ollama, LM Studio, Hugging Face, Unsloth
    /// (known ones before swept ones), then Red String's downloads, then added folders in the order
    /// they were added. A path listed twice keeps its first entry; hidden automatic places are left out.
    public static func plan(_ library: String, _ known: [Place], _ swept: [Place], _ added: [String], _ hidden: [String]) -> [Place] {
        let hide = Set(hidden.map { PathOrder.key(norm($0)) })
        let auto = (known + swept).filter { !hide.contains(PathOrder.key(norm($0.path))) }
        var ordered: [Place] = []
        for kind in [PlaceKind.ollama, .lmStudio, .huggingFace, .unsloth] {
            ordered += auto.filter { $0.kind == kind }
        }
        ordered.append(Place(.library, library, true, "Red String downloads"))
        ordered += added.map { DotnetText.trim($0) }.filter { !$0.isEmpty }.map { Place(.folder, $0, false, "added") }
        return distinct(ordered.map { $0.with(path: norm($0.path)) })
    }
}
