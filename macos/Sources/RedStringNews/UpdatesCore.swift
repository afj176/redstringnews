// The Updates page's calls into the core (updates.md; windows/RedString/Updates.cs). Like
// Core.swift this file imports NewsroomKit and not SwiftUI: NewsroomKit's types stay in here,
// and the pages see the records below.
import Combine
import Foundation
import NewsroomKit
import RedStringUI

/// An update as the pages show it (Offer).
struct UpdateOffer: Equatable {
    var kind: String
    var version: String
    var build: String
    var notes: String
    var page: String
    var published: String
    var bytes: Int64
    var fits: Bool
}

/// Why the llama.cpp in use can't read a model, and the update that can (Verdict, not Ready).
struct ModelBlock: Equatable {
    var kind: String
    var name: String
    var offer: UpdateOffer?
    /// No llama.cpp release can read it yet.
    var unsupported: Bool
    /// GitHub could not be reached to find an update.
    var offline: Bool
}

/// What is known about whether llama.cpp can read a model.
enum ModelSupport: Equatable {
    case unknown
    case ready
    case blocked(ModelBlock)

    var block: ModelBlock? {
        if case .blocked(let b) = self { return b }
        return nil
    }
}

/// One card of the Updates page (updates.md 4.2).
struct UpdateCardInfo {
    var kind: String
    var title: String
    var subtitle: String
    /// The build or version in use, as the IN USE line shows it.
    var inUse: String
    var offer: UpdateOffer?
    /// The offer is newer than what is in use (whether skipped or not).
    var newer: Bool
    var skipped: Bool
    /// The previous runtime build when its folder is kept, else "".
    var previous: String
    var active: String
    var pinned: String
}

/// An update downloading or installing.
@MainActor
final class UpdateJob: ObservableObject {
    let kind: String
    let version: String
    @Published var done: Int64 = 0
    @Published var total: Int64 = 0
    /// "" while downloading; the install step after it (`Checking the new build…`).
    @Published var phase = ""
    let started = Date()
    var firstDone: Int64 = -1
    var task: Task<Void, Never>?

    init(kind: String, version: String) {
        self.kind = kind
        self.version = version
    }

    var percent: Int { total > 0 ? Int(min(100, max(0, done * 100 / total))) : 0 }

    /// `{done} of {total} · {MB/s} MB/s · about {time left}` (the speed part after the first 2 s).
    var note: String {
        var text = "\(Fmt.bytes(done)) of \(Fmt.bytes(total))"
        let seconds = Date().timeIntervalSince(started)
        let moved = Double(done - max(0, firstDone))
        if seconds >= 2 && moved > 0 {
            let speed = moved / seconds
            text += " · \(Fmt.fixed(speed / 1_000_000, 1)) MB/s"
            let left = Double(max(0, total - done)) / speed
            text += left >= 60 ? " · about \(Int((left / 60).rounded(.up))) min" : " · about \(Int(left.rounded(.up))) s"
        }
        return text
    }
}

/// What the last check found and what is running (updates.md 3-6), kept while the app runs.
@MainActor
final class UpdatesState: ObservableObject {
    fileprivate var latest = NewsroomKit.Latest.empty
    @Published var checking = false
    /// Bumped when anything shown changes.
    @Published var tick = 0
    var jobs: [String: UpdateJob] = [:]
    /// Each card's own error, by kind.
    var errors: [String: String] = [:]
    /// The app's package once it is downloaded and verified.
    var appPackage = ""
    /// Notes shown in full, by kind.
    var notesOpen: Set<String> = []
    /// Judge calls running, by header and build.
    fileprivate var judgingKeys: Set<String> = []
    /// Discover peeks by repository: done (with the header, nil when the peek failed) or running.
    fileprivate var peeks: [String: Peeked] = [:]
    var timer: Timer?

    fileprivate struct Peeked {
        var done: Bool
        var header: NewsroomKit.Header?
    }

    static let kinds = ["app", "llama", "audio"]

    func changed() { tick &+= 1 }

    // MARK: offers

    /// Every offer shown so far, by kind and build, so an offer a blocked model found installs too.
    private var seen: [String: NewsroomKit.Offer] = [:]

    private func ui(_ o: NewsroomKit.Offer) -> UpdateOffer {
        seen[o.kind + "|" + o.build] = o
        return UpdateOffer(kind: o.kind, version: o.version, build: o.build, notes: o.notes, page: o.page, published: o.published,
                    bytes: o.bytes, fits: o.fits)
    }

    /// The build or version of a kind in use.
    func current(_ kind: String) -> String {
        kind == "app" ? NewsroomKit.Updates.appVersion : NewsroomKit.Updates.active(kind)
    }

    func skipped(_ core: Core, _ kind: String) -> String { core.setting("updates-skip-" + kind) }

    private func newer(_ kind: String, _ o: NewsroomKit.Offer) -> Bool {
        NewsroomKit.Updates.offered(kind, current(kind), o.version, o.build, "")
    }

    /// Whether an offer is shown (offered, not skipped, with a build for this computer).
    func shown(_ core: Core, _ kind: String) -> Bool {
        guard let o = latest.of(kind) else { return false }
        return o.fits && NewsroomKit.Updates.offered(kind, current(kind), o.version, o.build, skipped(core, kind))
    }

    func shownCount(_ core: Core) -> Int { UpdatesState.kinds.filter { shown(core, $0) }.count }

    func offer(_ kind: String) -> UpdateOffer? { latest.of(kind).map { ui($0) } }

    var development: Bool { NewsroomKit.Updates.development }

    /// `Checked {ago}` or `Not checked yet`, with the parts that failed.
    var checkedLine: String {
        var line = latest.checked.isEmpty ? "Not checked yet" : "Checked \(Fmt.ago(latest.checked))"
        let names = latest.failed.map { $0 == "app" ? "Red String News" : $0 == "llama" ? "llama.cpp" : "audio.cpp" }
        if !names.isEmpty { line += " · couldn't reach GitHub for " + names.joined(separator: " and ") }
        return line
    }

    func card(_ core: Core, _ kind: String) -> UpdateCardInfo {
        let o = latest.of(kind)
        let active = current(kind)
        var inUse = active
        if kind == "llama", let stable = o, stable.build == active, stable.version != stable.build {
            inUse += " (" + (stable.version.hasPrefix("v") ? stable.version : "v" + stable.version) + ")"
        }
        let isNewer = o.map { newer(kind, $0) } ?? false
        let previous = kind == "app" || core.desk == nil ? "" : NewsroomKit.Updates.previous(core.root, core.desk!, kind)
        return UpdateCardInfo(
            kind: kind,
            title: kind == "app" ? "Red String News" : kind == "llama" ? "llama.cpp" : "audio.cpp",
            subtitle: kind == "app" ? "The newsroom app" : kind == "llama" ? "Runs the investigation and search models" : "Turns recordings into text",
            inUse: inUse, offer: o.map { ui($0) }, newer: isNewer, skipped: isNewer && o?.version == skipped(core, kind),
            previous: previous, active: active, pinned: kind == "app" ? "" : NewsroomKit.Updates.pinned(kind))
    }

    // MARK: checking (updates.md 3.8)

    /// Reads updates.json so offers show before a check runs, and a verified app download.
    func load(_ core: Core) {
        latest = NewsroomKit.Updates.load(core.root)
        if let o = latest.of("app"), newer("app", o), let path = NewsroomKit.Updates.downloaded(core.root, o) { appPackage = path }
    }

    /// Whether an automatic check is due (setting `updates-check` not off, last check 20 hours old).
    func due(_ core: Core) -> Bool {
        core.setting("updates-check") != "off" && NewsroomKit.Updates.due(core.setting("updates-checked"))
    }

    /// Asks GitHub. Returns the offers shown now that were not in the previous updates.json.
    func check(_ core: Core) async -> [UpdateOffer] {
        let before = latest
        do {
            let found = try await NewsroomKit.Updates.check(core.root, before)
            latest = found
            core.set("updates-checked", found.checked)
        } catch {
            return []
        }
        return UpdatesState.kinds.compactMap { kind -> UpdateOffer? in
            guard shown(core, kind), let o = latest.of(kind) else { return nil }
            if let old = before.of(kind), old.version == o.version, old.build == o.build { return nil }
            return ui(o)
        }
    }

    // MARK: models llama.cpp can't read (updates.md 2.5, 4.3)

    private func support(_ header: NewsroomKit.Header) -> ModelSupport {
        guard let v = NewsroomKit.Updates.known(header) else { return .unknown }
        guard let need = v.need else { return .ready }
        return .blocked(ModelBlock(kind: need.kind, name: need.name, offer: v.offer.map { ui($0) }, unsupported: v.unsupported, offline: v.offline))
    }

    private func header(_ path: String) -> NewsroomKit.Header? {
        guard !path.isEmpty, let g = NewsroomKit.Gguf.read(path), !g.isAudio else { return nil }
        return NewsroomKit.Header.of(g)
    }

    /// What is known about a model file (an unreadable file or a speech model is never blocked).
    func support(_ path: String) -> ModelSupport {
        guard let h = header(path) else { return .ready }
        return support(h)
    }

    /// Whether a Judge call for this model is running.
    func judging(_ path: String) -> Bool {
        guard let h = header(path) else { return false }
        return judgingKeys.contains(h.description + "|" + NewsroomKit.Runtimes.active)
    }

    private func judge(_ core: Core, _ h: NewsroomKit.Header, again: Bool) async {
        let key = h.description + "|" + NewsroomKit.Runtimes.active
        if judgingKeys.contains(key) { return }
        if !again {
            if case .unknown = support(h) {} else { return }
        }
        judgingKeys.insert(key)
        changed()
        _ = try? await NewsroomKit.Updates.judge(core.root, h, latest)
        judgingKeys.remove(key)
        changed()
    }

    /// Updates.Judge for a model file when nothing is known yet (or `again`, for Try again).
    func judge(_ core: Core, path: String, again: Bool = false) async {
        guard let h = header(path) else { return }
        await judge(core, h, again: again)
    }

    /// Forgets every verdict (after a check, so a model with no update yet is judged again).
    func forgetVerdicts() { NewsroomKit.Updates.forget() }

    /// The Discover peek of a repository: nil while it has not finished, else what is known.
    func peekSupport(_ repo: String) -> ModelSupport? {
        guard let p = peeks[repo], p.done else { return nil }
        guard let h = p.header else { return .ready }
        return support(h)
    }

    /// Peeks at the first part of a repository's first weight (updates.md 2.4) and judges it.
    func peek(_ core: Core, repo: String, weight: String) async {
        if let p = peeks[repo] {
            if p.done, let h = p.header, case .unknown = support(h) { await judge(core, h, again: false) }
            return
        }
        peeks[repo] = Peeked(done: false, header: nil)
        changed()
        var found: NewsroomKit.Header? = nil
        if let address = core.weightAddress(repo, weight) {
            found = try? await NewsroomKit.Gguf.peek(url: address)
        }
        if let h = found, h.architecture == "audiocpp" { found = nil }
        peeks[repo] = Peeked(done: true, header: found)
        changed()
        if let h = found { await judge(core, h, again: false) }
    }

    func peekAgain(_ core: Core, repo: String) async {
        guard let h = peeks[repo]?.header else { return }
        await judge(core, h, again: true)
    }

    // MARK: installing (updates.md 5, 6)

    /// Downloads, unpacks, tests and switches to a runtime update. Progress arrives on the main thread.
    func installRuntime(_ core: Core, _ kind: String, build: String, progress: @escaping @MainActor (Int64, Int64) -> Void,
                        phase: @escaping @MainActor (String) -> Void) async throws -> String {
        let known = latest.of(kind).flatMap { $0.build == build ? $0 : nil } ?? seen[kind + "|" + build]
        guard let offer = known, let desk = core.desk else { throw CoreError.message("There is no update to install.") }
        try await NewsroomKit.Updates.installRuntime(core.root, desk, offer, progress: { done, total in
            DispatchQueue.main.async { MainActor.assumeIsolated { progress(done, total) } }
        }, phase: { p in
            DispatchQueue.main.async { MainActor.assumeIsolated { phase(p) } }
        })
        return offer.build
    }

    /// Goes back to the previous build of a runtime → the build now in use, or "".
    func goBack(_ core: Core, _ kind: String) -> String {
        guard let desk = core.desk else { return "" }
        let previous = NewsroomKit.Updates.previous(core.root, desk, kind)
        if previous.isEmpty { return "" }
        NewsroomKit.Updates.switchTo(core.root, desk, kind, previous)
        return previous
    }

    /// Downloads and verifies the app's package → its path.
    func downloadApp(_ core: Core, progress: @escaping @MainActor (Int64, Int64) -> Void) async throws -> String {
        guard let offer = latest.of("app") else { throw CoreError.message("There is no update to install.") }
        let path = try await NewsroomKit.Updates.downloadApp(core.root, offer, progress: { done, total in
            DispatchQueue.main.async { MainActor.assumeIsolated { progress(done, total) } }
        })
        appPackage = path
        return path
    }

    /// Starts installing the downloaded app → true when the app should quit now, false when the
    /// disk image was opened in Finder instead.
    func startAppInstall(_ core: Core) async throws -> Bool {
        let result = try await NewsroomKit.Updates.startInstall(core.root, appPackage)
        return result == .quit
    }
}

extension Core {
    /// Updates.Activate: the runtime builds the settings name, when their folders are there (updates.md 5.1).
    func activateRuntimes() {
        guard let desk else { return }
        NewsroomKit.Updates.activate(root, desk)
    }

    /// The llama.cpp build in use.
    var llamaBuild: String { NewsroomKit.Runtimes.active }

    /// The Hugging Face address of a weight's first file, as the download uses it (models.md 2.4).
    func weightAddress(_ repo: String, _ weight: String) -> String? {
        guard let w = hubWeight(repo, weight), let first = w.parts.first else { return nil }
        var allowed = CharacterSet()
        allowed.insert(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")
        let escaped = first.name.split(separator: "/", omittingEmptySubsequences: false)
            .map { String($0).addingPercentEncoding(withAllowedCharacters: allowed) ?? String($0) }
        return "https://huggingface.co/\(repo)/resolve/\(w.revision)/" + escaped.joined(separator: "/")
    }

    /// Whether an error is llama.cpp refusing a model it is too old for (RuntimeTooOld).
    func isRuntimeTooOld(_ error: Error) -> Bool { error is NewsroomKit.RuntimeTooOld }
}
