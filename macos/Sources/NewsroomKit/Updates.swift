// Finding, downloading and installing updates for the app and its two runtimes
// (windows/Newsroom/Updates.cs, updates.md).
import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// One file of an update: where it comes from, its size and its SHA-256.
public struct Asset: Sendable, Equatable, Hashable {
    public let name: String
    public let url: String
    public let bytes: Int64
    public let sha: String

    public init(_ name: String, _ url: String, _ bytes: Int64, _ sha: String) {
        self.name = name
        self.url = url
        self.bytes = bytes
        self.sha = sha
    }
}

/// The newest release of the app (app), llama.cpp (llama) or audio.cpp (audio) (updates.md 3.7).
public struct Offer: Sendable, Equatable {
    public let kind: String
    public let version: String
    public let build: String
    public let notes: String
    public let page: String
    public let published: String
    public let packages: [Asset]

    public init(kind: String, version: String, build: String, notes: String, page: String, published: String, packages: [Asset]) {
        self.kind = kind
        self.version = version
        self.build = build
        self.notes = notes
        self.page = page
        self.published = published
        self.packages = packages
    }

    public var bytes: Int64 { packages.reduce(0) { $0 + $1.bytes } }

    /// False when the release has no build for this computer.
    public var fits: Bool { !packages.isEmpty }
}

/// What the last check found, kept in updates.json.
public struct Latest: Sendable, Equatable {
    public let checked: String
    public let offers: [Offer]
    public let failed: [String]

    public init(checked: String, offers: [Offer], failed: [String]) {
        self.checked = checked
        self.offers = offers
        self.failed = failed
    }

    public static let empty = Latest(checked: "", offers: [], failed: [])

    public func of(_ kind: String) -> Offer? { offers.first { $0.kind == kind } }
}

/// Whether the llama.cpp in use can read a model, and the update that can (updates.md 2.5).
public struct Verdict: Sendable, Equatable {
    public let need: Need?
    public let offer: Offer?
    public let unsupported: Bool
    public let offline: Bool

    public init(_ need: Need?, _ offer: Offer?, unsupported: Bool, offline: Bool) {
        self.need = need
        self.offer = offer
        self.unsupported = unsupported
        self.offline = offline
    }

    public static let fine = Verdict(nil, nil, unsupported: false, offline: false)
    public var ready: Bool { need == nil }
}

/// A model llama.cpp refused because it is too old for it (`RuntimeTooOldException`).
public struct RuntimeTooOld: Error, LocalizedError, CustomStringConvertible, Sendable {
    public let need: Need
    public let message: String

    public init(_ need: Need) {
        self.need = need
        message = "llama.cpp \(Runtimes.active) can't read this model: it uses the \(need.name) \(need.kind)."
    }

    public var errorDescription: String? { message }
    public var description: String { message }
}

/// How an app update was started.
public enum AppInstall: Sendable, Equatable {
    /// The swap script waits for this process to end: quit now.
    case quit
    /// The app's folder is not writable, so the disk image is open in Finder for the editor.
    case finder
}

/// Shared mutable state of the update code, behind a lock.
final class UpdatesMemory: @unchecked Sendable {
    private let lock = NSLock()
    private var verdicts: [String: Verdict] = [:]
    private var stableAt = Date.distantPast

    func verdict(_ key: String) -> Verdict? {
        lock.lock()
        defer { lock.unlock() }
        return verdicts[key]
    }

    func keep(_ key: String, _ v: Verdict) {
        lock.lock()
        verdicts[key] = v
        lock.unlock()
    }

    func forget() {
        lock.lock()
        verdicts = [:]
        lock.unlock()
    }

    /// True when the stable release was last asked for over an hour ago (and marks it asked now).
    func stableDue(_ known: Bool) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if known && Date().timeIntervalSince(stableAt) <= 3600 { return false }
        return true
    }

    func stableAsked() {
        lock.lock()
        stableAt = Date()
        lock.unlock()
    }
}

/// Finding, downloading and installing updates for the app and its runtimes (updates.md).
public enum Updates {
    public static let appRepo = "afj176/redstringnews"
    public static let llamaRepo = "ggml-org/llama.cpp"
    public static let audioRepo = "0xShug0/audio.cpp"

    // ---- Versions (updates.md 1) --------------------------------------------------------

    static let buildRx = Rx(#"^b(\d+)$"#)

    /// The number of a llama.cpp build tag (`b12977` → 12977), or -1.
    public static func buildNumber(_ tag: String) -> Int {
        guard let m = buildRx.firstMatch(tag), let n = Int32(m.group(1)) else { return -1 }
        return Int(n)
    }

    /// A release version as three integers, or nil (updates.md 1.2).
    public static func version(_ text: String) -> (major: Int, minor: Int, patch: Int)? {
        var t = DotnetText.trim(text)
        if t.hasPrefix("v") || t.hasPrefix("V") { t = String(t.dropFirst()) }
        if let cut = t.firstIndex(where: { $0 == "-" || $0 == "+" }) { t = String(t[..<cut]) }
        let parts = t.components(separatedBy: ".")
        if parts.count > 3 { return nil }
        var n = [0, 0, 0]
        for (i, p) in parts.enumerated() {
            if p.isEmpty || !p.unicodeScalars.allSatisfy({ $0.value >= 48 && $0.value <= 57 }) { return nil }
            guard let v = Int32(p) else { return nil }
            n[i] = Int(v)
        }
        return (n[0], n[1], n[2])
    }

    /// Both parse and `a` is the later release.
    public static func newer(_ a: String, _ b: String) -> Bool {
        guard let x = version(a), let y = version(b) else { return false }
        return (x.major, x.minor, x.patch) > (y.major, y.minor, y.patch)
    }

    /// Whether an offer is newer than what is in use and not skipped (updates.md 3.7).
    public static func offered(_ kind: String, _ current: String, _ version: String, _ build: String, _ skipped: String) -> Bool {
        (kind == "llama" ? buildNumber(build) > buildNumber(current) : newer(version, current)) && version != skipped
    }

    /// The app's own version: `CFBundleShortVersionString`, or 0.0.0 for a build that is not packaged.
    public static var appVersion: String {
        (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String).map { DotnetText.trim($0) } ?? "0.0.0"
    }

    /// A build that was not packaged by the release workflow: it never installs over itself.
    public static var development: Bool {
        guard let v = version(appVersion), v.major != 0 || v.minor != 0 || v.patch != 0 else { return true }
        return !Bundle.main.bundlePath.hasSuffix(".app")
    }

    /// The app's package for this computer (updates.md 3.5).
    public static let appAsset = "RedStringNews-macos-universal.dmg"

    // ---- Release data (updates.md 3) ----------------------------------------------------

    /// A JSON value's text: "" for a missing or null value.
    static func text(_ v: JSONValue?) -> String {
        guard let v, !v.isNull else { return "" }
        return v.text
    }

    /// The pinned packages renamed for a release, or nil when one is missing or has no digest.
    public static func packages(_ pinned: [String], _ pinnedTag: String, _ release: JSONValue) -> [Asset]? {
        let tag = text(release["tag_name"])
        let assets = release["assets"]?.array ?? []
        var found: [Asset] = []
        for name in pinned {
            let wanted = name.replacingOccurrences(of: pinnedTag, with: tag)
            guard let a = assets.first(where: { text($0["name"]) == wanted }) else { return nil }
            let digest = text(a["digest"])
            if !digest.hasPrefix("sha256:") { return nil }
            found.append(Asset(wanted, text(a["browser_download_url"]), a["size"]?.int ?? 0,
                               DotnetText.lowerInvariant(String(digest.dropFirst("sha256:".count)))))
        }
        return found
    }

    static let sumRx = Rx(#"^([0-9a-fA-F]{64})\s+\*?(.+)$"#)

    /// `SHA256SUMS.txt`: file name → lower-case hash; later lines win (updates.md 3.6).
    public static func sums(_ text: String) -> [String: String] {
        var scalars = Array(text.unicodeScalars)
        let bom: Unicode.Scalar = "\u{FEFF}"
        let feed: Unicode.Scalar = "\n"
        if scalars.first == bom { scalars.removeFirst() }
        var out: [String: String] = [:]
        for raw in scalars.split(separator: feed, omittingEmptySubsequences: false) {
            var line = String.UnicodeScalarView()
            line.append(contentsOf: raw)
            if let m = sumRx.firstMatch(DotnetText.trim(String(line))) {
                out[DotnetText.trim(m.group(2))] = DotnetText.lowerInvariant(m.group(1))
            }
        }
        return out
    }

    /// A GitHub API reply (30 s).
    static func api(_ path: String) async throws -> JSONValue {
        guard let url = URL(string: "https://api.github.com/repos/" + path) else { throw NewsroomError.argument("Bad GitHub address.") }
        return try await modelTimeout(30) {
            let (response, body) = try await ModelTransfer.fetch(ModelTransfer.web(url, headers: ["Accept": "application/vnd.github+json"]))
            if !response.success { throw response.failure }
            return try DotnetJSON.parse(bytes: body)
        }
    }

    /// A text file from the web (30 s).
    static func text(_ address: String) async throws -> String {
        guard let url = URL(string: address) else { throw NewsroomError.argument("Bad address.") }
        return try await modelTimeout(30) {
            let (response, body) = try await ModelTransfer.fetch(ModelTransfer.web(url))
            if !response.success { throw response.failure }
            return String(decoding: body, as: UTF8.self)
        }
    }

    static func notes(_ release: JSONValue) -> String {
        let body = DotnetText.trim(text(release["body"]).replacingOccurrences(of: "\r\n", with: "\n"))
        let units = Array(body.utf16)
        return units.count > 4000 ? String(decoding: units[0..<4000], as: UTF16.self) + "…" : body
    }

    static func make(_ kind: String, _ version: String, _ build: String, _ release: JSONValue, _ packages: [Asset]?) -> Offer {
        Offer(kind: kind, version: version, build: build, notes: notes(release), page: text(release["html_url"]),
              published: text(release["published_at"]), packages: packages ?? [])
    }

    static func asset(_ release: JSONValue, _ name: String) -> Asset? {
        guard let a = (release["assets"]?.array ?? []).first(where: { text($0["name"]) == name }) else { return nil }
        return Asset(name, text(a["browser_download_url"]), a["size"]?.int ?? 0,
                     DotnetText.lowerInvariant(text(a["digest"]).replacingOccurrences(of: "sha256:", with: "")))
    }

    static func llamaPackages(_ release: JSONValue) -> [Asset]? {
        guard let pinned = try? Runtimes.forMachine(Machine.current) else { return nil }
        return packages(pinned.map(\.name), Runtimes.build, release)
    }

    /// The latest stable llama.cpp release and the build it points to (updates.md 3.2).
    public static func llama() async throws -> Offer? {
        let stable = try await api(llamaRepo + "/releases/latest")
        guard let pointer = asset(stable, "nightly-tag.txt") else { return nil }
        let pointed = try await text(pointer.url)
        let build = DotnetText.trim(pointed)
        if buildNumber(build) < 0 { return nil }
        let release = try await api(llamaRepo + "/releases/tags/" + build)
        return make("llama", text(stable["tag_name"]), build, stable, llamaPackages(release))
    }

    /// The newest llama.cpp build, stable or not (updates.md 3.3). Only for blocked models.
    public static func newestLlama() async throws -> Offer? {
        let listing = try await api(llamaRepo + "/releases?per_page=20")
        let list = listing.array ?? []
        guard let release = list.first(where: { buildNumber(text($0["tag_name"])) >= 0 }) else { return nil }
        let build = text(release["tag_name"])
        return make("llama", build, build, release, llamaPackages(release))
    }

    public static func audio() async throws -> Offer? {
        let release = try await api(audioRepo + "/releases/latest")
        let tag = text(release["tag_name"])
        let found = AudioRuntimes.pinned.flatMap { Updates.packages([$0.asset], AudioRuntimes.version, release) }
        return make("audio", tag, tag, release, found)
    }

    public static func app() async throws -> Offer? {
        let release = try await api(appRepo + "/releases/latest")
        let tag = text(release["tag_name"])
        var found: [Asset]? = nil
        if let file = asset(release, appAsset), let sumsFile = asset(release, "SHA256SUMS.txt") {
            let listed = try await text(sumsFile.url)
            let table = Updates.sums(listed)
            if let sha = table[file.name], file.sha.isEmpty || file.sha == sha {
                found = [Asset(file.name, file.url, file.bytes, sha)]
            }
        }
        return make("app", tag, tag, release, found)
    }

    // ---- Checking (updates.md 3.8) -------------------------------------------------------

    static func json(_ o: Offer) -> JSONValue {
        JSONValue.obj(("kind", .string(o.kind)), ("version", .string(o.version)), ("build", .string(o.build)), ("notes", .string(o.notes)),
             ("page", .string(o.page)), ("published", .string(o.published)),
             ("packages", .array(o.packages.map {
                 JSONValue.obj(("name", .string($0.name)), ("url", .string($0.url)), ("bytes", .int($0.bytes)), ("sha", .string($0.sha)))
             })))
    }

    static func offer(_ v: JSONValue) -> Offer {
        Offer(kind: text(v["kind"]), version: text(v["version"]), build: text(v["build"]), notes: text(v["notes"]),
              page: text(v["page"]), published: text(v["published"]),
              packages: (v["packages"]?.array ?? []).map {
                  Asset(text($0["name"]), text($0["url"]), $0["bytes"]?.int ?? 0, text($0["sha"]))
              })
    }

    /// What the last check wrote to `{root}/updates.json`, or nothing.
    public static func load(_ root: String) -> Latest {
        guard let data = FileManager.default.contents(atPath: ModelPaths.join(root, "updates.json")),
              let v = try? DotnetJSON.parse(bytes: [UInt8](data)) else { return .empty }
        return Latest(checked: text(v["checked"]), offers: (v["offers"]?.array ?? []).map(offer),
                      failed: (v["failed"]?.array ?? []).map { text($0) })
    }

    /// Asks GitHub for all three. A part that fails keeps what the last check found.
    public static func check(_ root: String, _ previous: Latest) async throws -> Latest {
        let kinds = ["app", "llama", "audio"]
        let results = await withTaskGroup(of: (Int, Offer?, Bool).self,
                                          returning: [(kind: String, offer: Offer?, failed: Bool)].self) { group in
            for (i, kind) in kinds.enumerated() {
                group.addTask {
                    do {
                        let o: Offer?
                        switch kind {
                        case "app": o = try await Updates.app()
                        case "llama": o = try await Updates.llama()
                        default: o = try await Updates.audio()
                        }
                        return (i, o, false)
                    } catch {
                        return (i, previous.of(kind), true)
                    }
                }
            }
            var all: [(Int, Offer?, Bool)] = []
            for await r in group { all.append(r) }
            return all.sorted { $0.0 < $1.0 }.map { (kind: kinds[$0.0], offer: $0.1, failed: $0.2) }
        }
        try Task.checkCancellation()
        let found = Latest(checked: Clock.format(Date(), "yyyy-MM-ddTHH:mm:ssZ", zone: Clock.utc),
                           offers: results.compactMap { $0.offer }, failed: results.filter { $0.failed }.map { $0.kind })
        let path = ModelPaths.join(root, "updates.json")
        let file = JSONValue.obj(("checked", .string(found.checked)), ("offers", .array(found.offers.map(json))),
                                 ("failed", .strings(found.failed)))
        try Data(DotnetJSON.encodeIndented(file).utf8).write(to: URL(fileURLWithPath: path), options: .atomic)
        return found
    }

    /// True when the last check is missing, unreadable or at least 20 hours old.
    public static func due(_ checkedAt: String) -> Bool {
        guard let at = Clock.parse(checkedAt)?.date(assume: Clock.utc) else { return true }
        return Date().timeIntervalSince(at) >= 20 * 3600
    }

    // ---- Models llama.cpp can't read (updates.md 2.5) ------------------------------------

    static let memory = UpdatesMemory()

    /// The verdict cached for this header and build, if Judge has run.
    public static func known(_ header: Header) -> Verdict? { memory.verdict(header.description + "|" + Runtimes.active) }

    public static func forget() { memory.forget() }

    /// Whether the llama.cpp in use can read a model and, if not, the update that can.
    public static func judge(_ root: String, _ header: Header, _ latest: Latest) async throws -> Verdict {
        let key = header.description + "|" + Runtimes.active
        if let v = memory.verdict(key), !v.offline { return v }
        let verdict = try await decide(root, header, latest)
        memory.keep(key, verdict)
        return verdict
    }

    static func decide(_ root: String, _ header: Header, _ latest: Latest) async throws -> Verdict {
        let active = Runtimes.active
        let support = await Support.lookup(root, active)
        guard let need = Support.check(header, support) else { return .fine }
        func reads(_ o: Offer?) async -> Bool {
            guard let o, o.fits, buildNumber(o.build) > buildNumber(active) else { return false }
            guard let s = await Support.lookup(root, o.build) else { return false }
            return Support.check(header, s) == nil
        }
        do {
            var stable = latest.of("llama")
            if memory.stableDue(stable != nil) {
                stable = try await llama() ?? stable
                memory.stableAsked()
            }
            if await reads(stable) { return Verdict(need, stable, unsupported: false, offline: false) }
            let newest = try await newestLlama()
            if await reads(newest) { return Verdict(need, newest, unsupported: false, offline: false) }
            return Verdict(need, nil, unsupported: true, offline: false)
        } catch {
            if Task.isCancelled { throw CancellationError() }
            return Verdict(need, nil, unsupported: false, offline: true)
        }
    }

    // ---- Installing a runtime (updates.md 5) ---------------------------------------------

    /// Uses the builds the settings name, when their folders are there (updates.md 5.1).
    public static func activate(_ root: String, _ desk: Desk) {
        let fm = FileManager.default
        let llama = (try? desk.setting("llama-build")) ?? ""
        Runtimes.active = !llama.isEmpty
            && fm.fileExists(atPath: ModelPaths.join(root, "runtime", Runtimes.folder(Machine.current, llama), Runtimes.server))
            ? llama : Runtimes.build
        let audio = (try? desk.setting("audio-build")) ?? ""
        if !audio.isEmpty, let b = AudioRuntimes.pinned,
           fm.fileExists(atPath: ModelPaths.join(root, "runtime", b.with(tag: audio).folder, AudioRuntimes.server)) {
            AudioRuntimes.active = audio
        } else {
            AudioRuntimes.active = AudioRuntimes.version
        }
    }

    /// The build of a runtime in use.
    public static func active(_ kind: String) -> String { kind == "llama" ? Runtimes.active : AudioRuntimes.active }

    /// The pinned build of a runtime.
    public static func pinned(_ kind: String) -> String { kind == "llama" ? Runtimes.build : AudioRuntimes.version }

    /// Downloads, unpacks and tests a runtime build, then switches to it. Progress is (done,
    /// total), done -1 while unpacking; `phase` names the steps after the download. The caller
    /// stops the engine that uses the runtime.
    public static func installRuntime(_ root: String, _ desk: Desk, _ offer: Offer,
                                      progress: @escaping @Sendable (Int64, Int64) -> Void,
                                      phase: @escaping @Sendable (String) -> Void) async throws {
        if !offer.fits { throw NewsroomError.invalidOperation("\(offer.version) has no build for this computer.") }
        let llama = offer.kind == "llama"
        let exe: String
        if llama {
            exe = try await Runtimes.install(root, offer.build, offer.packages, progress)
        } else {
            guard let pinned = AudioRuntimes.pinned else {
                throw NewsroomError.notSupported("audio.cpp has no build for macOS \(Machine.arch).")
            }
            let p = offer.packages[0]
            exe = try await AudioRuntimes.install(root, pinned.with(tag: offer.build, asset: p.name, bytes: p.bytes, sha: p.sha), p.url, progress)
        }
        phase("Checking the new build…")
        if !(await starts(exe, llama ? "--version" : "--help")) {
            try? FileManager.default.removeItem(atPath: ModelPaths.directory(exe))
            let name = llama ? "llama.cpp" : "audio.cpp"
            throw NewsroomError.io("\(name) \(offer.build) did not start on this computer, so the app kept \(active(offer.kind)).")
        }
        phase("Switching to \(offer.build)…")
        switchTo(root, desk, offer.kind, offer.build)
    }

    /// Makes a build the active one and keeps the one before it (updates.md 5.2 steps 4-5, 5.3).
    public static func switchTo(_ root: String, _ desk: Desk, _ kind: String, _ build: String) {
        let current = active(kind)
        try? desk.set(kind + "-previous", current)
        try? desk.set(kind + "-build", build)
        if kind == "llama" { Runtimes.active = build } else { AudioRuntimes.active = build }
        forget()
        tidy(root, kind, [build, current])
    }

    /// The previous build, when its folder is still there; else "".
    public static func previous(_ root: String, _ desk: Desk, _ kind: String) -> String {
        let previous = (try? desk.setting(kind + "-previous")) ?? ""
        if previous.isEmpty || previous == active(kind) { return "" }
        let folder = kind == "llama" ? Runtimes.folder(Machine.current, previous) : AudioRuntimes.pinned?.with(tag: previous).folder ?? ""
        var directory: ObjCBool = false
        return !folder.isEmpty && FileManager.default.fileExists(atPath: ModelPaths.join(root, "runtime", folder), isDirectory: &directory)
            && directory.boolValue ? previous : ""
    }

    static func tidy(_ root: String, _ kind: String, _ keep: [String]) {
        let fm = FileManager.default
        let runtime = ModelPaths.join(root, "runtime")
        func folders() -> [String] {
            ((try? fm.contentsOfDirectory(atPath: runtime)) ?? []).filter {
                var directory: ObjCBool = false
                return fm.fileExists(atPath: ModelPaths.join(runtime, $0), isDirectory: &directory) && directory.boolValue
            }
        }
        if kind == "llama" {
            let m = Machine.current
            let kept = Set((keep + [Runtimes.build]).map { DotnetText.lowerInvariant(Runtimes.folder(m, $0)) })
            // Only this machine's flavour (b{n}-metal, b{n}-cpu) of other builds is removed.
            let mine = Rx("^b\\d+" + Rx.escape(Runtimes.folder(m, "")) + "$", ignoreCase: true)
            for name in folders() where mine.isMatch(name) && !kept.contains(DotnetText.lowerInvariant(name)) {
                try? fm.removeItem(atPath: ModelPaths.join(runtime, name))
            }
            let left = folders().filter { $0.hasPrefix("b") || $0.hasPrefix("B") }
            let support = ModelPaths.join(runtime, "support")
            for file in (try? fm.contentsOfDirectory(atPath: support)) ?? [] where DotnetText.lowerInvariant(file).hasSuffix(".json") {
                let tag = ModelPaths.nameWithoutExtension(file)
                if tag != Runtimes.build && !left.contains(where: { $0.hasPrefix(tag + "-") }) {
                    try? fm.removeItem(atPath: ModelPaths.join(support, file))
                }
            }
        } else if let b = AudioRuntimes.pinned {
            let kept = Set((keep + [AudioRuntimes.version]).map { DotnetText.lowerInvariant(b.with(tag: $0).folder) })
            for name in folders() where name.hasPrefix("audio-") && name.hasSuffix("-" + b.kind) && !kept.contains(DotnetText.lowerInvariant(name)) {
                try? fm.removeItem(atPath: ModelPaths.join(runtime, name))
            }
        }
    }

    /// Runs a runtime's server with one argument in its folder: true when it exits 0 within 60 s.
    static func starts(_ exe: String, _ argument: String) async -> Bool {
        guard let result = try? await runCaptured(exe, [argument], directory: ModelPaths.directory(exe), seconds: 60) else { return false }
        return result.code == 0
    }

    // ---- Installing the app (updates.md 6) -----------------------------------------------

    /// Downloads the app's package to {root}/updates and verifies it. Returns its path.
    public static func downloadApp(_ root: String, _ offer: Offer, progress: @escaping @Sendable (Int64, Int64) -> Void) async throws -> String {
        if !offer.fits { throw NewsroomError.invalidOperation("This release has no download for this computer.") }
        let fm = FileManager.default
        let file = offer.packages[0]
        let folder = ModelPaths.join(root, "updates")
        let target = ModelPaths.join(folder, file.name)
        try fm.createDirectory(atPath: folder, withIntermediateDirectories: true)
        for old in (try? fm.contentsOfDirectory(atPath: folder)) ?? []
            where !DotnetText.lowerInvariant(old).hasPrefix(DotnetText.lowerInvariant(file.name)) {
            try? fm.removeItem(atPath: ModelPaths.join(folder, old))
        }
        if Models.fileExists(target) && Models.length(target) == file.bytes,
           let hash = try? SHA256Hasher.hash(file: target), DotnetText.hexLower(hash) == file.sha {
            progress(file.bytes, file.bytes)
            return target
        }
        try? fm.removeItem(atPath: target)
        let bytes = file.bytes
        try await Models.download(file.url, target, file.sha, bytes) { done in progress(done, bytes) }
        return target
    }

    /// The downloaded package, when it is there at its full size.
    public static func downloaded(_ root: String, _ offer: Offer) -> String? {
        guard offer.fits else { return nil }
        let target = ModelPaths.join(root, "updates", offer.packages[0].name)
        return Models.fileExists(target) && Models.length(target) == offer.packages[0].bytes ? target : nil
    }

    /// `'…'` for the shell.
    static func quoted(_ s: String) -> String { "'" + s.replacingOccurrences(of: "'", with: "'\\''") + "'" }

    /// Runs a tool and waits for it; throws with its error output when it fails.
    static func tool(_ exe: String, _ arguments: [String], seconds: Double = 600) async throws {
        let errors = ModelLines()
        let child = try LlamaProcess(exe, arguments, directory: NSTemporaryDirectory(), line: { line, error in if error { errors.add(line) } })
        let finished: Bool = try await withThrowingTaskGroup(of: Bool.self) { group in
            group.addTask {
                await child.waitForExit()
                return true
            }
            group.addTask {
                try await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
                return false
            }
            defer { group.cancelAll() }
            return try await group.next() ?? false
        }
        if !finished {
            child.terminate(wait: 5)
            throw NewsroomError.timeout("\(ModelPaths.fileName(exe)) did not finish.")
        }
        if child.exitCode != 0 {
            let reason = DotnetText.trim(errors.text)
            throw NewsroomError.io(reason.isEmpty ? "\(ModelPaths.fileName(exe)) failed (\(child.exitCode))." : reason)
        }
    }

    /// Installs a downloaded disk image (updates.md 6.2, macOS): copies the app out of it beside
    /// this one and starts a script that swaps the bundles once this process has ended and opens
    /// the new one. The caller then quits. When the app's folder is not writable the disk image
    /// is opened in Finder instead.
    public static func startInstall(_ root: String, _ package: String) async throws -> AppInstall {
        let fm = FileManager.default
        let bundle = Bundle.main.bundlePath
        let parent = ModelPaths.directory(bundle)
        if !fm.isWritableFile(atPath: parent) || !fm.isWritableFile(atPath: bundle) {
            try await tool("/usr/bin/open", [package], seconds: 60)
            return .finder
        }
        let mount = ModelPaths.join(NSTemporaryDirectory(), "rsn-update-" + DotnetText.guidN())
        try fm.createDirectory(atPath: mount, withIntermediateDirectories: true)
        try await tool("/usr/bin/hdiutil", ["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint", mount, package])
        let fresh = ModelPaths.join(parent, ".Red String News.update.app")
        do {
            guard let app = ((try? fm.contentsOfDirectory(atPath: mount)) ?? []).first(where: { $0.hasSuffix(".app") }) else {
                throw NewsroomError.invalidData("The download has no app in it.")
            }
            try? fm.removeItem(atPath: fresh)
            try await tool("/usr/bin/ditto", [ModelPaths.join(mount, app), fresh])
        } catch {
            try? await tool("/usr/bin/hdiutil", ["detach", mount, "-force"], seconds: 60)
            throw error
        }
        try? await tool("/usr/bin/hdiutil", ["detach", mount, "-force"], seconds: 60)
        try? fm.removeItem(atPath: mount)
        let pid = ProcessInfo.processInfo.processIdentifier
        let old = bundle + ".old"
        let script = ModelPaths.join(root, "updates", "swap.sh")
        let lines = [
            "#!/bin/sh",
            "while kill -0 \(pid) 2>/dev/null; do sleep 1; done",
            "rm -rf \(quoted(old))",
            "mv \(quoted(bundle)) \(quoted(old)) && mv \(quoted(fresh)) \(quoted(bundle)) && rm -rf \(quoted(old))",
            "open \(quoted(bundle))",
            "",
        ]
        try Data(lines.joined(separator: "\n").utf8).write(to: URL(fileURLWithPath: script), options: .atomic)
        let swap = Process()
        swap.executableURL = URL(fileURLWithPath: "/bin/sh")
        swap.arguments = [script]
        swap.currentDirectoryURL = URL(fileURLWithPath: NSTemporaryDirectory())
        swap.standardInput = FileHandle.nullDevice
        swap.standardOutput = FileHandle.nullDevice
        swap.standardError = FileHandle.nullDevice
        try swap.run()
        return .quit
    }
}
