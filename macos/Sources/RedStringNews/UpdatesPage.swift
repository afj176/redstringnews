// Updates (updates.md 4): the rail tile, the Updates page, the blocked-model card of the Models
// hero and Discover, and the checks, downloads and installs behind them.
import AppKit
import RedStringUI
import SwiftUI

extension AppModel {
    // MARK: checking (updates.md 3.8)

    /// After the first frame: offers from updates.json at once, a check when one is due, and the
    /// same every 6 hours. Checks run in the background, never in the work slot.
    func startUpdates() {
        let u = updates
        u.load(core)
        u.changed()
        if u.due(core) { checkUpdates() }
        u.timer?.invalidate()
        u.timer = Timer.scheduledTimer(withTimeInterval: 6 * 3600, repeats: true) { [weak self] _ in
            Task { @MainActor in
                guard let self, !self.closing, self.updates.due(self.core) else { return }
                self.checkUpdates()
            }
        }
    }

    /// Check now, or an automatic check. Raises one toast for what is new (updates.md 4.4).
    func checkUpdates() {
        let u = updates
        guard !u.checking else { return }
        u.checking = true
        u.changed()
        Task { @MainActor [self] in
            let model = modelPath
            let waiting = modelExists ? u.support(model).block : nil
            let fresh = await u.check(core)
            u.checking = false
            refreshUpdates()
            if closing { return }
            if !fresh.isEmpty {
                let one = fresh[0]
                let message: String
                if fresh.count > 1 {
                    message = "\(fresh.count) updates are available."
                } else if one.kind == "app" {
                    message = "Red String News \(one.version) is available."
                } else if one.kind == "llama" {
                    message = "llama.cpp \(one.version) is available."
                } else {
                    message = "audio.cpp \(one.version) is available."
                }
                notify("Updates ready", message, .informational, action: ("Review", { [weak self] in
                    self?.toasts.close()
                    self?.go(.updates)
                }))
            }
            // A model no release could read yet: judged again now that there may be one.
            if let waiting, waiting.offer == nil {
                u.forgetVerdicts()
                await u.judge(core, path: model)
                refreshUpdates()
                if let offer = u.support(model).block?.offer, !closing {
                    notify("\(core.modelName(model)) can run now", "llama.cpp \(offer.version) can read it.", .informational,
                           action: ("Update llama.cpp", { [weak self] in
                               self?.toasts.close()
                               self?.updateRuntime("llama", build: offer.build)
                           }))
                }
            }
        }
    }

    /// Redraws whatever shows updates.
    func refreshUpdates() {
        guard !closing else { return }
        updates.changed()
        if section == .updates || section == .models { draw() }
    }

    // MARK: blocked models (updates.md 4.3)

    /// Updates.Judge for a model file in the background (`again` for Try again).
    func judgeModel(_ path: String, again: Bool = false) {
        guard !path.isEmpty else { return }
        Task { @MainActor [self] in
            await updates.judge(core, path: path, again: again)
            refreshUpdates()
        }
    }

    /// Discover: peek at a repository's first weight and judge it.
    func peekRepo(_ repo: String, _ weight: String) {
        Task { @MainActor [self] in
            await updates.peek(core, repo: repo, weight: weight)
            refreshUpdates()
        }
    }

    // MARK: runtimes (updates.md 5)

    /// Update llama.cpp or audio.cpp: download, unpack, test and switch, beside other work.
    func updateRuntime(_ kind: String, build: String? = nil) {
        let u = updates
        guard u.jobs[kind] == nil, let target = build ?? u.offer(kind)?.build, !target.isEmpty else { return }
        let job = UpdateJob(kind: kind, version: target)
        u.jobs[kind] = job
        u.errors[kind] = nil
        refreshUpdates()
        activityChanged()
        job.task = Task { @MainActor [self] in
            var outcome = Step.done
            do {
                let now = try await u.installRuntime(core, kind, build: target, progress: { done, total in
                    if done < 0 {
                        job.phase = "Unpacking the new build…"
                        return
                    }
                    if job.firstDone < 0 { job.firstDone = done }
                    job.done = done
                    job.total = total
                }, phase: { p in job.phase = p })
                if kind == "llama" { core.stopEngine() } else { core.stopHearing() }
                u.jobs[kind] = nil
                runtimeSwitched(kind, now)
            } catch {
                if !(error is CancellationError) && !Task.isCancelled {
                    u.errors[kind] = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
                    outcome = .failed
                } else {
                    outcome = .stopped
                }
            }
            u.jobs[kind] = nil
            if !closing {
                remember("Update " + ActivityText.product(kind),
                         outcome == .done ? "Now using \(target)" : outcome == .stopped ? "Paused. It picks up where it stopped" : u.errors[kind] ?? "",
                         outcome)
            }
            refreshUpdates()
        }
    }

    /// Now using {build} (updates.md 4.4), with Go back.
    func runtimeSwitched(_ kind: String, _ build: String) {
        let llama = kind == "llama"
        notify(llama ? "Now using llama.cpp \(build)" : "Now using audio.cpp \(build)",
               llama ? "Models load with it from now on." : "Recordings use it from now on.", .success,
               action: ("Go back", { [weak self] in
                   self?.toasts.close()
                   self?.goBack(kind)
               }))
        refreshUpdates()
    }

    /// Go back to {previous} (updates.md 5.3).
    func goBack(_ kind: String) {
        guard updates.jobs[kind] == nil else { return }
        let build = updates.goBack(core, kind)
        guard !build.isEmpty else { return }
        if kind == "llama" { core.stopEngine() } else { core.stopHearing() }
        runtimeSwitched(kind, build)
    }

    /// Pause: cancels the download; the `.part` file resumes next time.
    func pauseUpdate(_ kind: String) {
        updates.jobs[kind]?.task?.cancel()
    }

    func skipUpdate(_ kind: String, _ version: String) {
        core.set("updates-skip-" + kind, version)
        refreshUpdates()
    }

    // MARK: the app (updates.md 6)

    /// Download update: the app's package, verified against SHA256SUMS.txt.
    func downloadAppUpdate() {
        let u = updates
        guard u.jobs["app"] == nil, let offer = u.offer("app") else { return }
        let job = UpdateJob(kind: "app", version: offer.version)
        u.jobs["app"] = job
        u.errors["app"] = nil
        refreshUpdates()
        activityChanged()
        job.task = Task { @MainActor [self] in
            var outcome = Step.done
            do {
                _ = try await u.downloadApp(core) { done, total in
                    if job.firstDone < 0 { job.firstDone = done }
                    job.done = done
                    job.total = total
                }
                u.jobs["app"] = nil
                if section != .updates {
                    notify("Update ready to install", "Red String News \(offer.version) is downloaded and verified.", .success,
                           action: ("Restart and install", { [weak self] in
                               self?.toasts.close()
                               self?.installAppUpdate()
                           }))
                }
            } catch {
                if !(error is CancellationError) && !Task.isCancelled {
                    u.errors["app"] = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
                    outcome = .failed
                } else {
                    outcome = .stopped
                }
            }
            u.jobs["app"] = nil
            if !closing {
                remember("Update " + ActivityText.product("app"),
                         outcome == .done ? "Downloaded, ready to install" : outcome == .stopped ? "Paused. It picks up where it stopped" : u.errors["app"] ?? "",
                         outcome)
            }
            refreshUpdates()
        }
    }

    /// Restart and install: confirm, start the install and quit as the tray's Quit does.
    func installAppUpdate() {
        let u = updates
        guard let offer = u.offer("app"), !u.appPackage.isEmpty else { return }
        Task { @MainActor [self] in
            let running = working ? "\(live.status) is still running. " : ""
            let yes = await confirm("Install Red String News \(offer.version)?",
                                    running + "The app closes, installs the update and opens again. Anything running now stops; downloads resume later.",
                                    "Restart and install")
            guard yes else { return }
            do {
                if try await u.startAppInstall(core) {
                    NSApp.terminate(nil)
                } else {
                    notify("Red String News \(offer.version)", "Drag Red String News to Applications to finish.", .informational)
                }
            } catch {
                u.errors["app"] = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
                refreshUpdates()
            }
        }
    }
}

// MARK: rail tile (updates.md 4.1)

struct UpdatesTile: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var updates: UpdatesState
    var compact: Bool

    var body: some View {
        let _ = updates.tick
        let n = updates.shownCount(app.core)
        let job = UpdatesState.kinds.compactMap { updates.jobs[$0] }.first
        if n > 0 || job != nil {
            let rest = Color(RGBA(hex: "#2B1B17") ?? .missing)
            let border = Color(RGBA(hex: "#6A2A25") ?? .missing)
            let title = n == 1 ? "Update ready" : "Updates ready"
            Tile(title, colors: TileColors(rest: rest, hover: rest, border: border),
                 padding: EdgeInsets(top: 10, leading: 11, bottom: 10, trailing: 8),
                 action: { app.go(.updates) }) {
                HStack(spacing: 10) {
                    Glyph(UpdatesIcons.yarn, 15, Th.red)
                        .frame(width: 18, height: 18)
                        .overlay(alignment: .topTrailing) {
                            if compact { Dot(Th.red, 7).offset(x: 3, y: -3) }
                        }
                    if !compact {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: title).font(Fonts.ui(12.5)).foregroundColor(Th.ink).lineLimit(1)
                            if let job {
                                JobLabel(job: job)
                            } else {
                                Lbl("\(n) to review").lineLimit(1)
                            }
                        }
                    }
                }
            }
            .help("Updates ready")
            .padding(.bottom, 6)
        }
    }
}

enum UpdatesIcons {
    static let yarn = Icon(name: "arrow.down.circle")
    static let update = Icon(name: "arrow.down.to.line")
    static let install = Icon(name: "arrow.triangle.2.circlepath")
}

/// `DOWNLOADING · {pct}%` or `INSTALLING`.
struct JobLabel: View {
    @ObservedObject var job: UpdateJob
    var body: some View {
        Lbl(job.phase.isEmpty ? "Downloading · \(job.percent)%" : "Installing").lineLimit(1)
    }
}

/// The card chip while a job runs: Downloading or Installing (amber).
struct JobChip: View {
    @ObservedObject var job: UpdateJob
    var body: some View {
        Chip(job.phase.isEmpty ? "Downloading" : "Installing", Th.amber)
    }
}

/// Progress of a running update: bar and speed while downloading, the step while installing.
struct JobProgress: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var job: UpdateJob

    var body: some View {
        if job.phase.isEmpty {
            Col(6) {
                ProgressBar(value: job.total > 0 ? Double(job.done) / Double(job.total) : 0, height: 6)
                    .frame(maxWidth: 520)
                Row(8) {
                    Txt(job.note, 12.5, Th.soft)
                    Act("Pause") { app.pauseUpdate(job.kind) }
                }
            }
        } else {
            Row(8) {
                Ring(size: 14)
                Txt(job.phase, 13, Th.soft)
            }
        }
    }
}

// MARK: page (updates.md 4.2)

struct UpdatesPage: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var updates: UpdatesState

    var body: some View {
        let _ = updates.tick
        let u = updates
        let auto = app.core.setting("updates-check") != "off"
        return Sheet {
            PageTitle("Updates", "Red String News and the engines it runs on. Nothing installs until you say so.") {
                Act(u.checking ? "Checking…" : "Check now", icon: .refresh) { app.checkUpdates() }
                    .disabled(u.checking)
            }
            Txt(u.checkedLine, 13, Th.muted)
            ForEach(UpdatesState.kinds, id: \.self) { kind in
                UpdateCard(info: u.card(app.core, kind), updates: u)
            }
            Col(6) {
                RToggle("Look for updates automatically", isOn: auto) { on in
                    app.core.set("updates-check", on ? "" : "off")
                    app.refreshUpdates()
                }
                Txt("The app asks GitHub once a day. It sends nothing about you or your newsroom.", 12.5, Th.muted)
            }
        }
    }
}

/// Release notes as plain text: Markdown markers at line start stripped, blank lines kept.
func plainNotes(_ notes: String) -> [String] {
    notes.components(separatedBy: "\n").map { raw in
        var line = Substring(raw)
        while let c = line.first, c == " " || c == "\t" { line = line.dropFirst() }
        let marked = line.first == "#" || line.first == "*" || line.first == "`"
        while let c = line.first, c == "#" || c == "*" || c == "`" { line = line.dropFirst() }
        if marked { while line.first == " " { line = line.dropFirst() } }
        return String(line)
    }
}

struct UpdateCard: View {
    @EnvironmentObject var app: AppModel
    var info: UpdateCardInfo
    @ObservedObject var updates: UpdatesState

    var body: some View {
        let u = updates
        let kind = info.kind
        let job = u.jobs[kind]
        let fits = info.offer?.fits ?? false
        let ready = kind == "app" && !u.appPackage.isEmpty && info.newer
        let offered = info.newer && fits && !info.skipped
        let error = u.errors[kind] ?? ""
        return Card(22) {
            Col(10) {
                Split {
                    Head(info.title, 22)
                } right: {
                    if let job {
                        JobChip(job: job)
                    } else if ready {
                        Chip("Ready to install", Th.green, filled: true)
                    } else if info.skipped {
                        Chip("Skipped", Th.muted)
                    } else if offered {
                        Chip("Update available", Th.red, filled: true)
                    } else {
                        Chip("Up to date", Th.green)
                    }
                }
                Txt(info.subtitle, 13, Th.soft)
                Col(3) {
                    Lbl("In use  " + info.inUse)
                    if let o = info.offer, info.newer {
                        Lbl(available(o))
                    }
                }
                if let o = info.offer, info.newer {
                    notes(o)
                }
                actions(job: job, ready: ready, offered: offered, fits: fits)
                if kind != "app" {
                    if !info.previous.isEmpty {
                        LinkButton("Go back to \(info.previous)") { app.goBack(kind) }
                    }
                    if info.active != info.pinned {
                        Txt("The app was tested with \(info.pinned).", 12, Th.muted)
                    }
                }
                if !error.isEmpty {
                    Row(8) {
                        Txt(error, 13, Th.red)
                        LinkButton("Try again") { retry(ready: ready) }
                    }
                }
            }
        }
    }

    /// `AVAILABLE  {version} · build {build} · {size} download · {when}`.
    func available(_ o: UpdateOffer) -> String {
        var line: String = "Available  " + o.version
        if info.kind == "llama" { line += " · build " + o.build }
        if o.fits { line += " · " + Fmt.bytes(o.bytes) + " download" }
        if !o.published.isEmpty { line += " · " + Fmt.ago(o.published) }
        return line
    }

    func retry(ready: Bool) {
        let kind = info.kind
        updates.errors[kind] = nil
        if !info.newer || info.offer == nil {
            app.checkUpdates()
        } else if kind == "app" {
            if ready { app.installAppUpdate() } else { app.downloadAppUpdate() }
        } else {
            app.updateRuntime(kind)
        }
        app.refreshUpdates()
    }

    @ViewBuilder
    func notes(_ o: UpdateOffer) -> some View {
        let lines = plainNotes(o.notes)
        let open = updates.notesOpen.contains(info.kind)
        let long = lines.count > 8
        Col(6) {
            Head("What's new", 15)
            if !o.notes.isEmpty {
                Txt((open || !long ? lines : Array(lines.prefix(8))).joined(separator: "\n"), 13.5, Th.soft)
                    .frame(maxWidth: 760, alignment: .leading)
            }
            Row(8) {
                if long {
                    LinkButton(open ? "Show less" : "Show all") {
                        if open { updates.notesOpen.remove(info.kind) } else { updates.notesOpen.insert(info.kind) }
                        app.refreshUpdates()
                    }
                }
                if !o.page.isEmpty {
                    Button { app.open(o.page) } label: {
                        HStack(spacing: 6) {
                            Glyph(.openNew, 12, Th.red)
                            Text(verbatim: "Release page").font(Fonts.ui(13.5)).foregroundColor(Th.red)
                        }
                        .padding(EdgeInsets(top: 2, leading: 4, bottom: 2, trailing: 4))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Release page")
                }
            }
        }
    }

    @ViewBuilder
    func actions(job: UpdateJob?, ready: Bool, offered: Bool, fits: Bool) -> some View {
        let kind = info.kind
        if let job {
            JobProgress(job: job)
        } else if ready {
            Col(8) {
                Txt("Verified against the release's checksum.", 13, Th.green)
                if updates.development, let page = info.offer?.page {
                    Act("Open download page", icon: .openNew, primary: true) { app.open(page) }
                } else {
                    Act("Restart and install", icon: UpdatesIcons.install, primary: true) { app.installAppUpdate() }
                }
            }
        } else if info.skipped, let o = info.offer {
            Row(8) {
                Txt("You skipped \(o.version).", 13, Th.muted)
                LinkButton("Undo") { app.skipUpdate(kind, "") }
            }
        } else if offered, let o = info.offer {
            Row(8) {
                if kind == "app" && updates.development {
                    Act("Open download page", icon: .openNew, primary: true) { app.open(o.page) }
                } else if kind == "app" {
                    Act("Download update", icon: UpdatesIcons.update, primary: true) { app.downloadAppUpdate() }
                } else {
                    Act("Update", icon: UpdatesIcons.update, primary: true) { app.updateRuntime(kind) }
                }
                Act("Skip this version") { app.skipUpdate(kind, o.version) }
            }
        } else if info.newer, let o = info.offer, !fits {
            Txt("\(o.version) has no build for this computer yet.", 13, Th.muted)
        } else {
            Txt("You have the latest version.", 13, Th.muted)
        }
    }
}

// MARK: blocked models (updates.md 4.3)

/// The card that says llama.cpp can't read a model (Models hero) or weights (Discover).
struct BlockedModelCard: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var updates: UpdatesState
    var block: ModelBlock
    var name: String
    var weights: Bool
    var retry: () -> Void

    var body: some View {
        let active = app.core.llamaBuild
        let job = updates.jobs["llama"]
        if block.unsupported {
            Spine(Th.red) {
                Col(8) {
                    Head(weights ? "No llama.cpp release can read these weights yet" : "No llama.cpp release can read this model yet", 17)
                    Txt("\(name) uses the \(block.name) \(block.kind). Support usually arrives within days of a new model; the app will tell you when an update can read it.",
                        13.5, Th.soft)
                }
            }
        } else {
            let base = "\(name) uses the \(block.name) \(block.kind), which llama.cpp \(active) can't read."
            let more: String = {
                guard let o = block.offer else { return " Couldn't reach GitHub to find an update." }
                if o.version != o.build { return " llama.cpp \(o.version) (\(o.build)) can." }
                return " The newest llama.cpp build, \(o.build), can. It is newer than the latest stable release."
            }()
            Spine(Th.amber) {
                Col(8) {
                    Head(weights ? "These weights need a newer llama.cpp" : "This model needs a newer llama.cpp", 17)
                    Txt(base + more, 13.5, Th.soft)
                    if let o = block.offer {
                        if let job {
                            JobProgress(job: job)
                        } else {
                            Row(8) {
                                Act("Update llama.cpp", icon: UpdatesIcons.update, primary: true) { app.updateRuntime("llama", build: o.build) }
                                Act("See updates") { app.go(.updates) }
                            }
                        }
                    } else {
                        Act("Try again") { retry() }
                    }
                }
            }
        }
    }
}

/// The hero's part: judges the model in the background and shows the card when it is blocked.
struct HeroModelSupport: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var updates: UpdatesState
    var path: String
    var name: String

    var body: some View {
        let _ = updates.tick
        let support = updates.support(path)
        Group {
            if let block = support.block {
                BlockedModelCard(updates: updates, block: block, name: name, weights: false) {
                    app.judgeModel(path, again: true)
                }
            }
        }
        .onAppear { judge() }
        .onChange(of: path + "|" + app.core.llamaBuild) { _, _ in judge() }
    }

    func judge() {
        if case .unknown = updates.support(path) { app.judgeModel(path) }
    }
}

/// Discover's part above the weights: `Checking llama.cpp support…`, then the card when blocked.
struct DiscoverModelSupport: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var updates: UpdatesState
    var repo: String
    var weight: String

    var body: some View {
        let _ = updates.tick
        let support = updates.peekSupport(repo)
        Group {
            if support == nil || support == ModelSupport.unknown {
                Txt("Checking llama.cpp support…", 12.5, Th.muted)
            } else if let block = support?.block {
                BlockedModelCard(updates: updates, block: block, name: repo.split(separator: "/").last.map(String.init) ?? repo,
                                 weights: true) {
                    Task { @MainActor in
                        await updates.peekAgain(app.core, repo: repo)
                        app.refreshUpdates()
                    }
                }
            }
        }
        .onAppear { app.peekRepo(repo, weight) }
        .onChange(of: repo + "|" + app.core.llamaBuild) { _, _ in app.peekRepo(repo, weight) }
    }
}
