// Models (spec/ui.md §11): hero, memory meter, inference settings, hardware strip, Try it, runtime
// output, download queue, and the Recommended, Library and Discover tabs.
import AppKit
import RedStringUI
import SwiftUI

/// One download in the queue (§11.7).
@MainActor
final class Transfer: ObservableObject, Identifiable {
    let id = UUID()
    let repo: String
    let weight: Weight
    let projector: Weight?
    let useNow: Bool
    @Published var done: Int64 = 0
    @Published var total: Int64 = 0
    @Published var running = false
    @Published var note = str("transfer.starting")
    var meter = SpeedMeter()
    var resumedFrom: Int64 = 0
    var task: Task<Void, Never>?

    init(repo: String, weight: Weight, projector: Weight?, useNow: Bool) {
        self.repo = repo; self.weight = weight; self.projector = projector; self.useNow = useNow
        total = weight.bytes + (projector?.bytes ?? 0)
    }
}

/// Models page state kept for the session.
@MainActor
final class ModelsState: ObservableObject {
    var tab = 0
    @Published var library: [LocalModel] = []
    @Published var scanned = false
    @Published var scanning = false
    @Published var scanError = ""
    var filter = ""
    // Try it
    var tryOpen = false
    var consoleOpen = false
    var system = str("tryIt.system.default")
    var prompt = str("tryIt.prompt.default")
    var temperature = 0.3
    @Published var reply = ""
    @Published var stats = ""
    @Published var benchRunning = false
    var bench: Task<Void, Never>?
    // Downloads
    @Published var transfers: [Transfer] = []
    // Discover
    var hubQuery = ""
    @Published var hubHits: [HubRepo]?
    @Published var hubError = ""
    @Published var hubSearching = false
    var hubSearch: Task<Void, Never>?
    @Published var hubChosen = ""
    @Published var hubFiles: HubFiles?
    @Published var hubReading = false
    var includeProjector = true
    var hubVisited = false
    // Recommended
    @Published var tiers: [String: TierPick] = [:]
    var resolving: Set<String> = []
    @Published var advisorError = ""

    var runningCount: Int { transfers.filter(\.running).count }

    func cancelAll() {
        bench?.cancel()
        hubSearch?.cancel()
        for t in transfers { t.task?.cancel() }
    }

    /// The projector for a model: setting `projector:{model}`: empty = automatic (first sibling), `off`, or a path.
    static func projectorSetting(_ core: Core, _ model: String) -> String {
        guard !model.isEmpty else { return "" }
        let s = core.setting("projector:" + model)
        if s == "off" { return "" }
        if !s.isEmpty { return s }
        return core.projectorSiblings(model).first ?? ""
    }
}

extension AppModel {
    /// Library scan off the UI thread.
    func scanLibrary(_ rescan: Bool) {
        let m = modelsState
        guard !m.scanning else { return }
        m.scanning = true
        Task { @MainActor in
            do {
                m.library = try await core.library(rescan)
                m.scanError = ""
            } catch {
                m.scanError = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            }
            m.scanned = true
            m.scanning = false
            if section == .models { draw() }
        }
    }

    /// UseModel(path).
    func useModel(_ path: String) {
        guard available() else { return }
        core.stopEngine()
        core.set("model", path)
        core.projector = ModelsState.projectorSetting(core, path)
        draw()
        notify(str("models.used.title"), Fmt.cleanModelName(path))
    }

    func useEmbedding(_ path: String, _ title: String) {
        core.set("embedding", path)
        draw()
        notify(str("library.semanticOn.title"), title)
    }

    /// Retune(setting, value): stop the engine, save, apply. False when other work is running.
    @discardableResult
    func retune(_ name: String, _ value: String) -> Bool {
        guard available() else { return false }
        let wasLoaded = core.engineState == .ready
        core.stopEngine()
        core.set(name, value)
        core.context = Int(core.setting("context")) ?? 8192
        core.gpuLayers = Int(core.setting("gpu-layers"))
        core.projector = ModelsState.projectorSetting(core, modelPath)
        report(wasLoaded ? str("models.retune.savedUnloaded") : str("models.retune.saved"))
        draw()
        return true
    }

    /// A setting changed by hand on the Models page (a combo or "Use it"): Retune, then once it is
    /// saved the editor has chosen their own settings for that model (`tuned:{model}` = `own`, ui.md 11.3).
    func retuneOwn(_ model: String, _ name: String, _ value: String) {
        guard retune(name, value) else { return }
        if !model.isEmpty { core.set("tuned:" + model, "own") }
        draw()
    }

    // MARK: recommended settings (models.md 6.9, ui.md 11.3)

    /// Library.cs RecommendedProjector: the picture reader a recommendation turns on, the one beside the model, or none.
    func recommendedProjector(_ model: String, _ s: RecommendedSetup) -> String {
        s.pictures ? core.projectorSiblings(model).first ?? "" : ""
    }

    /// The settings that differ from the recommendation, named as the set-up note names them.
    func differences(_ m: LocalModel, _ s: RecommendedSetup) -> [String] {
        var differ: [String] = []
        if core.context != s.context { differ.append(str("setup.field.context")) }
        if core.backend != "cpu" && core.gpuLayers != s.gpuLayers { differ.append(str("setup.field.offload")) }
        if ModelsState.projectorSetting(core, m.path) != recommendedProjector(m.path, s) { differ.append(str("setup.field.projector")) }
        return differ
    }

    /// UseRecommended: applies every recommended setting at once. The running model is stopped so they take effect.
    /// The projector is stored the macOS way: "" (automatic) or "off".
    @discardableResult
    func useRecommended(_ m: LocalModel, _ s: RecommendedSetup) -> Bool {
        guard available() else { return false }
        core.stopEngine()
        core.set("context", String(s.context))
        core.context = s.context
        if core.backend != "cpu" {
            core.set("gpu-layers", s.gpuLayers.map(String.init) ?? "")
            core.gpuLayers = s.gpuLayers
        }
        core.set("projector:" + m.path, s.pictures || core.projectorSiblings(m.path).isEmpty ? "" : "off")
        core.projector = ModelsState.projectorSetting(core, m.path)
        core.set("tuned:" + m.path, "recommended")
        report(str("setup.done"))
        return true
    }

    /// Import a GGUF file (Add GGUF file… / Choose a GGUF file…).
    func importModel() async {
        guard let path = await Panels.open(extensions: ["gguf"]).first else { return }
        guard let info = core.modelInfo(path), info.readable else {
            fail(CoreError.message(str("library.import.notGguf")))
            return
        }
        var imports = core.setting("imports").split(separator: "\n").map(String.init)
        if !imports.contains(path) { imports.append(path) }
        core.set("imports", imports.joined(separator: "\n"))
        if info.embedding {
            useEmbedding(path, (path as NSString).lastPathComponent)
        } else {
            useModel(path)
        }
        scanLibrary(true)
    }

    /// Fetch(repo, weight, projector?, useNow).
    func fetch(_ repo: String, _ weight: Weight, _ projector: Weight?, useNow: Bool) {
        let m = modelsState
        if m.transfers.contains(where: { $0.repo == repo && $0.weight.name == weight.name && $0.running }) { return }
        let t = m.transfers.first(where: { $0.repo == repo && $0.weight.name == weight.name })
            ?? Transfer(repo: repo, weight: weight, projector: projector, useNow: useNow)
        if !m.transfers.contains(where: { $0 === t }) { m.transfers.append(t) }
        t.running = true
        t.meter = SpeedMeter()
        t.resumedFrom = -1
        t.note = str("transfer.starting")
        refreshLive()
        t.task = Task { @MainActor [self] in
            do {
                let path = try await core.install(repo: repo, weight: weight, projector: projector) { done, total in
                    if t.resumedFrom < 0 { t.resumedFrom = done }
                    t.done = done
                    t.total = total
                    t.meter.sample(done: done - t.resumedFrom, at: Date().timeIntervalSinceReferenceDate)
                    t.note = t.meter.note(done: done, total: total)
                }
                t.running = false
                m.transfers.removeAll { $0 === t }
                let info = core.modelInfo(path)
                if t.useNow, info?.embedding != true, !working, !m.benchRunning {
                    useModel(path)
                } else {
                    notify(str("transfer.verified.title"), Fmt.cleanModelName(path), .success,
                           action: (str("transfer.useNow"), { [weak self] in
                               guard let self else { return }
                               self.toasts.close()
                               if info?.embedding == true { self.useEmbedding(path, Fmt.cleanModelName(path)) } else { self.useModel(path) }
                           }))
                }
                scanLibrary(true)
            } catch {
                t.running = false
                if error is CancellationError || Task.isCancelled {
                    t.note = str("transfer.paused")
                } else {
                    t.note = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
                    fail(error)
                }
            }
            refreshLive()
        }
    }

    /// RunTrial(model) as Work.
    func runTrial(_ path: String) {
        work { [self] in
            let info = modelsState.library.first { $0.path == path } ?? core.modelInfo(path)
            if info?.embedding == true { throw CoreError.message(str("advisor.trial.error.embedding")) }
            let name = Fmt.cleanModelName(path)
            report(str("advisor.trial.loading", ["model": name]))
            let projector = core.projector
            core.projector = ""
            defer {
                core.projector = projector
                if path != modelPath { core.stopEngine() }
            }
            _ = try await core.ready(path, reporter)
            report(str("advisor.trial.reading"))
            let r = try await core.runTrial(path, reporter)
            report(str("advisor.trial.result", ["model": name, "found": r.found, "total": r.total, "invented": r.invented,
                                                "exact": r.exactPercent, "seconds": Fmt.fixed(r.seconds, 0)]))
            draw()
        }
    }
}

// MARK: page

struct ModelsPage: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: ModelsState

    var body: some View {
        let m = state
        Sheet {
            ModelHero(live: app.live, state: m)
            HardwareStrip()
            Col(8) {
                TryItPanel(live: app.live, state: m)
                RuntimeOutputPanel(live: app.live)
            }
            DownloadQueue(state: m)
            SelectorBar(items: [(str("models.tab.recommended"), .star), (str("models.tab.library"), .library),
                                (str("models.tab.discover"), .search)],
                        selected: m.tab) { i in m.tab = i; app.draw() }
            switch m.tab {
            case 1: LibraryTab(state: m)
            case 2: DiscoverTab(state: m)
            default: RecommendedTab(state: m)
            }
        }
        .onAppear { if !m.scanned { app.scanLibrary(false) } }
    }
}

// MARK: hero (§11.1)

struct ModelHero: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var live: LiveModel
    @ObservedObject var state: ModelsState

    var body: some View {
        let core = app.core
        let m = app.modelsState
        let path = app.modelPath
        let exists = app.modelExists
        let info = m.library.first { $0.path == path } ?? (exists ? core.modelInfo(path) : nil)
        let engine = core.engineState
        let st: (String, Color) = engine == .ready && exists ? (str("models.hero.state.ready"), Th.green)
            : engine == .loading ? (str("models.hero.state.loading"), Th.amber)
            : exists ? (str("models.hero.state.standby"), Th.amber) : (str("models.hero.state.none"), Th.red)
        let busy = app.working || m.benchRunning
        return Banner("processor.png", minHeight: exists ? 220 : 200) {
            Col(10) {
                Row(8) {
                    Dot(st.1)
                    Lbl(str("models.hero.label", ["state": st.0]), st.1)
                }
                Head(exists ? Fmt.cleanModelName(path) : str("models.hero.pick"), 34).clamp(2)
                if !exists {
                    Txt(str("models.hero.intro"), 14, Th.soft).frame(maxWidth: 400, alignment: .leading)
                    Row(8) {
                        Act(str("models.hero.seePicks"), primary: true) { m.tab = 0; app.draw() }
                        Act(str("models.hero.chooseFile")) { Task { await app.importModel() } }
                    }
                } else {
                    if let info {
                        let reader = core.fileBytes(ModelsState.projectorSetting(core, path))
                        let needed = core.needed(path, bytes: info.bytes, context: core.context, projector: reader)
                        Flow(gap: 6) {
                            ForEach([info.architecture, info.sizeLabel, info.quant, Fmt.bytes(info.bytes),
                                     info.maxContext > 0 ? str("models.hero.maxContext", ["n": Fmt.short(info.maxContext)]) : "",
                                     core.projector.isEmpty ? "" : str("models.hero.visionAudio")].filter { !$0.isEmpty }, id: \.self) { Chip($0, Th.soft) }
                        }
                        MemoryMeter(size: info.bytes, needed: needed, machine: core.machine, context: core.context, reader: reader)
                        if !info.chatTemplate { Txt(str("models.hero.noTemplate"), 13, Th.amber) }
                        if info.embedding { Txt(str("models.hero.embedding"), 13, Th.red) }
                    } else {
                        Txt(m.scanning ? str("models.hero.readingDetails") : path, 13, Th.muted)
                    }
                    if let listed = m.library.first(where: { $0.path == path }) { SetUpNote(model: listed) }
                    InferenceSettings(model: info)
                    if !core.gpuProblem.isEmpty { Txt(core.gpuProblem, 13, Th.amber) }
                    Group {
                        if engine == .ready {
                            Act(str("models.hero.unload"), icon: .stop) { core.stopEngine(); app.draw() }
                        } else {
                            Job(app, engine == .loading ? str("models.hero.loading") : str("models.hero.load"), icon: .play, primary: true) {
                                let s = try await core.ready(path, app.reporter)
                                app.report(str("models.hero.loaded", ["seconds": Fmt.fixed(s, 1)]))
                            }
                        }
                    }
                    .disabled(busy)
                }
            }
            .frame(maxWidth: 720, alignment: .leading)
        }
    }
}

// MARK: memory meter (§11.2)

struct MemoryMeter: View {
    var size: Int64
    var needed: Double
    var machine: MachineInfo
    var context: Int
    /// The size of the active picture reader (projector) file, or 0.
    var reader: Int64 = 0

    var body: some View {
        let total = Double(machine.gpuBackend ? machine.gpuMemory : machine.ram)
        let verdict = ModelFit.judge(needed: needed, machine: machine)
        let tone = verdictTone(verdict)
        let seg = ModelFit.segments(size: size, needed: needed, total: total, reader: reader)
        return Col(5) {
            GeometryReader { g in
                HStack(spacing: 0) {
                    Rectangle().fill(tone).frame(width: g.size.width * seg.weights)
                    Rectangle().fill(tone.opacity(0.45)).frame(width: g.size.width * seg.working)
                    Rectangle().fill(Th.blue).frame(width: g.size.width * seg.pictures)
                    Spacer(minLength: 0)
                }
            }
            .frame(minWidth: 460, minHeight: 8, maxHeight: 8)
            .background(Th.edge)
            .clipShape(RoundedRectangle(cornerRadius: 4))
            Split {
                Txt(str("models.meter.text", ["needed": Fmt.bytes(needed), "total": Fmt.bytes(total),
                                              "place": machine.gpuBackend ? str("models.meter.placeGpu") : str("models.meter.placeRam"),
                                              "context": Fmt.n0(context)]) + (reader > 0 ? str("models.meter.pictures") : ""), 12.5, Th.soft)
            } right: {
                Lbl(ModelFit.verdictText(verdict), tone)
            }
        }
        .frame(maxWidth: 560, alignment: .leading)
    }
}

func verdictTone(_ v: Verdict) -> Color {
    switch v {
    case .tooLarge: return Th.red
    case .cpu: return Th.blue
    case .gpu: return Th.green
    case .shared: return Th.amber
    }
}

/// Fit chip: filled chip with the verdict and its estimate tooltip.
struct FitChip: View {
    var needed: Double
    var machine: MachineInfo
    var context: Int
    var body: some View {
        let v = ModelFit.judge(needed: needed, machine: machine)
        Chip(ModelFit.verdictText(v), verdictTone(v), filled: true)
            .help(str("models.fit.tooltip", ["bytes": Fmt.bytes(needed), "context": Fmt.n0(context)]))
    }
}

// MARK: inference settings (§11.3)

struct InferenceSettings: View {
    @EnvironmentObject var app: AppModel
    var model: LocalModel?

    var body: some View {
        let core = app.core
        let path = app.modelPath
        let contexts = ModelFit.contexts
        let maxContext = model?.maxContext ?? 0
        let contextItems = contexts.map { n in
            str("inference.context.item", ["n": Fmt.n0(n)]) + (maxContext > 0 && Int64(n) > maxContext ? str("inference.context.overLimit") : "")
        }
        let offloads = ModelFit.offloads
        let layers = core.setting("gpu-layers")
        let offloadIndex = offloads.firstIndex { ($0.value.map(String.init) ?? "") == layers } ?? 0
        let siblings = core.projectorSiblings(path)
        let setting = core.setting("projector:" + path)
        var projectorItems = [siblings.first.map { str("inference.projector.auto", ["file": ($0 as NSString).lastPathComponent]) }
            ?? str("inference.projector.autoNone"), str("inference.projector.off")]
        projectorItems += siblings.map { ($0 as NSString).lastPathComponent }
        let custom = !setting.isEmpty && setting != "off" && !siblings.contains(setting)
        if custom { projectorItems.append((setting as NSString).lastPathComponent) }
        projectorItems.append(str("inference.projector.browse"))
        let projectorIndex = setting.isEmpty ? 0 : setting == "off" ? 1
            : siblings.firstIndex(of: setting).map { $0 + 2 } ?? (projectorItems.count - 2)
        let m = core.machine
        var runtime = m.gpuBackend && !m.gpus.isEmpty
            ? str("inference.runtime.gpu", ["gpus": m.gpus.map(\.name).joined(separator: ", "), "backend": Texts.backendLabel(m.backend)])
            : str("inference.runtime.cpu")
        if !m.runtimeBuild.isEmpty { runtime += str("inference.runtime.build", ["build": m.runtimeBuild]) }
        if !m.runtimeInstalled && m.runtimeDownloadMB > 0 { runtime += str("inference.runtime.download", ["mb": Fmt.n0(m.runtimeDownloadMB)]) }
        // Each setting says whether it is the recommended one, and offers it when it is not (ui.md 11.3):
        // for a chat model in the library only.
        let listed = app.modelsState.library.first { $0.path == path && !$0.embedding }
        let s = listed.map { core.recommended($0.path, bytes: $0.bytes) }
        let resolved = ModelsState.projectorSetting(core, path)
        let wanted = s.map { app.recommendedProjector(path, $0) } ?? ""
        let contextOk = s.map { core.context == $0.context } ?? true
        let offloadOk = s.map { !m.gpuBackend || core.gpuLayers == $0.gpuLayers } ?? true
        let noReader = siblings.isEmpty && resolved.isEmpty
        let projectorOk = s == nil || noReader || resolved == wanted
        /// "Use it": that one setting, and the editor has chosen their own.
        func use(_ name: String, _ value: String) { app.retuneOwn(path, name, value) }
        return Col(8) {
            Flow(gap: 12) {
                VStack(alignment: .leading, spacing: 6) {
                    Combo(header: str("inference.context.header"), items: contextItems, selected: contexts.firstIndex(of: core.context) ?? 1,
                          minWidth: 180, accessibleName: str("inference.context.header"), tooltip: str("inference.context.tooltip"),
                          border: contextOk ? nil : Th.amber) { i in
                        app.retuneOwn(path, "context", String(contexts[i]))
                    }
                    .fixedSize()
                    if let s {
                        RecommendationMark(recommended: contextOk, value: str("inference.context.item", ["n": Fmt.n0(s.context)])) {
                            use("context", String(s.context))
                        }
                    }
                }
                .fixedSize()
                VStack(alignment: .leading, spacing: 6) {
                    Combo(header: str("inference.offload.header"), items: offloads.map { str($0.key) }, selected: offloadIndex,
                          minWidth: 150, accessibleName: str("inference.offload.header"), border: offloadOk ? nil : Th.amber) { i in
                        app.retuneOwn(path, "gpu-layers", offloads[i].value.map(String.init) ?? "")
                    }
                    .fixedSize()
                    .disabled(!m.gpuBackend)
                    if let s, m.gpuBackend {
                        RecommendationMark(recommended: offloadOk,
                                           value: str(offloads.first(where: { $0.value == s.gpuLayers })?.key ?? "inference.offload.auto")) {
                            use("gpu-layers", s.gpuLayers.map(String.init) ?? "")
                        }
                    }
                }
                .fixedSize()
                VStack(alignment: .leading, spacing: 6) {
                    projectorCombo(path: path, items: projectorItems, selected: projectorIndex, siblings: siblings, border: projectorOk ? nil : Th.amber)
                    if let s {
                        if noReader {
                            Txt(str("inference.projector.none"), 12.5, Th.muted)
                        } else {
                            RecommendationMark(recommended: projectorOk,
                                               value: s.pictures ? str("inference.projector.auto", ["file": (wanted as NSString).lastPathComponent])
                                                   : str("inference.projector.off")) {
                                use("projector:" + path, s.pictures ? "" : "off")
                            }
                        }
                    }
                }
                .fixedSize()
            }
            Txt(runtime, 12.5, Th.muted)
        }
    }

    /// The Vision / audio combo: Automatic, Off, each sibling projector, a chosen file, Choose projector file….
    func projectorCombo(path: String, items projectorItems: [String], selected projectorIndex: Int, siblings: [String], border: Color?) -> some View {
        Combo(header: str("inference.projector.header"), items: projectorItems, selected: projectorIndex, minWidth: 180, maxWidth: 300,
              accessibleName: str("inference.projector.header"), tooltip: str("inference.projector.tooltip"), border: border) { i in
            if i == projectorItems.count - 1 {
                Task {
                    if let file = await Panels.open(extensions: ["gguf"]).first { app.retuneOwn(path, "projector:" + path, file) } else { app.draw() }
                }
            } else if i == 0 {
                app.retuneOwn(path, "projector:" + path, "")
            } else if i == 1 {
                app.retuneOwn(path, "projector:" + path, "off")
            } else if i - 2 < siblings.count {
                app.retuneOwn(path, "projector:" + path, siblings[i - 2])
            }
        }
        .fixedSize()
    }
}

/// The line under a setting (ui.md 11.3): recommended, or what is recommended and a way to use it.
struct RecommendationMark: View {
    var recommended: Bool
    var value: String
    var use: () -> Void

    var body: some View {
        if recommended {
            Row(6) {
                Glyph(.starFill, 12, Th.green)
                Txt(str("inference.recommended"), 12.5, Th.green)
            }
        } else {
            Row(4) {
                Txt(str("inference.recommended.other", ["value": value]), 12.5, Th.muted)
                Button(action: use) {
                    Text(verbatim: str("inference.recommended.use")).font(Fonts.ui(12.5)).foregroundColor(Th.red).winLine(12.5)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(str("inference.recommended.use"))
            }
        }
    }
}

// MARK: set-up note (§11.3.1)

/// Nothing when the settings are the recommended ones; a banner offering them until the editor
/// chooses their own; then a line saying which settings are their own, with a way back.
struct SetUpNote: View {
    @EnvironmentObject var app: AppModel
    var model: LocalModel

    var body: some View {
        let core = app.core
        let s = core.recommended(model.path, bytes: model.bytes)
        let differ = model.embedding ? [] : app.differences(model, s)
        if differ.isEmpty {
            EmptyView()
        } else if core.setting("tuned:" + model.path) == "own" {
            Split {
                Row(6) {
                    Txt(str("setup.custom"), 13.5, Th.amber)
                    Txt(str("setup.changed", ["fields": differ.joined(separator: ", ")]), 13, Th.muted)
                }
            } right: {
                Act(str("setup.back")) {
                    if app.useRecommended(model, s) { app.draw() }
                }
            }
        } else {
            banner(s)
        }
    }

    func banner(_ s: RecommendedSetup) -> some View {
        let core = app.core
        let machine = core.machine
        let gpu = machine.gpuBackend
        let reader = app.recommendedProjector(model.path, s)
        let need = core.needed(model.path, bytes: model.bytes, context: s.context, projector: core.fileBytes(reader))
        let total = Double(max(1, gpu ? machine.gpuMemory : machine.ram))
        let offload = !gpu ? str("setup.offload.cpu") : s.gpuLayers == 999 ? str("setup.offload.all") : str("setup.offload.auto")
        let path = model.path
        return Split(gap: 20) {
            Col(8) {
                Row(8) {
                    Glyph(.starFill, 15, Th.amber)
                    Head(str("setup.title"), 18)
                }
                Flow(gap: 6) {
                    Chip(str("setup.context", ["n": Fmt.n0(s.context)]), Th.soft)
                    Chip(offload, Th.soft)
                    if s.pictures { Chip(str("setup.pictures"), Th.blue) }
                }
                Txt(str("setup.need", ["needed": Fmt.bytes(need), "total": Fmt.bytes(total),
                                       "place": gpu ? str("models.meter.placeGpu") : str("models.meter.placeRam"),
                                       "pictures": s.pictures ? str("models.meter.pictures") : ""]), 12.5, Th.soft)
            }
        } right: {
            VStack(spacing: 8) {
                Act(str("setup.use"), icon: .play, primary: true, fill: true) {
                    guard app.useRecommended(model, s) else { return }
                    app.draw()
                    app.work {
                        let seconds = try await core.ready(path, app.reporter)
                        app.report(str("models.hero.loaded", ["seconds": Fmt.fixed(seconds, 1)]))
                    }
                }
                Act(str("setup.own"), fill: true) {
                    core.set("tuned:" + path, "own")
                    app.draw()
                }
            }
            .frame(width: 200)
        }
        .padding(EdgeInsets(top: 12, leading: 16, bottom: 12, trailing: 16))
        .background(RoundedRectangle(cornerRadius: 8).fill(Color(RGBA(hex: "#241C12") ?? .missing)))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color(RGBA(hex: "#6B4A1E") ?? .missing), lineWidth: 1))
        .frame(maxWidth: 720, alignment: .leading)
    }
}

// MARK: hardware strip (§11.4)

@MainActor
final class SensorSampler: ObservableObject {
    @Published var readings: [[MeterReading]] = []
    private var timer: Timer?
    func start(_ core: Core) {
        guard timer == nil else { return }
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            Task { @MainActor in
                guard let self, self.timer != nil else { return }
                self.readings = await core.readSensors()
            }
        }
    }
    func stop() {
        timer?.invalidate()
        timer = nil
    }
}

struct HardwareStrip: View {
    @EnvironmentObject var app: AppModel
    @StateObject private var sampler = SensorSampler()

    var body: some View {
        let tiles = app.core.hardwareTiles()
        return WidthReader { w in
            let columns = Layouts.hardwareColumns(width: Double(w), tiles: tiles.count)
            EqualGrid(columns: max(1, columns), gap: 10, rowGap: 10, equalHeights: true) {
                ForEach(Array(tiles.enumerated()), id: \.offset) { i, t in
                    HardwareTileView(tile: t, readings: i < sampler.readings.count ? sampler.readings[i] : nil)
                }
            }
        }
        .onAppear { sampler.start(app.core) }
        .onDisappear { sampler.stop() }
    }
}

struct HardwareTileView: View {
    var tile: HardwareTile
    var readings: [MeterReading]?
    var body: some View {
        let kind = str("hardware.kind." + tile.kind)
        let extra = readings.flatMap { $0.count > tile.meters.count ? $0.last?.text : nil }
        return Card(12) {
            Col(8) {
                VStack(alignment: .leading, spacing: 2) {
                    if tile.runsModels { Lbl(str("hardware.runsModels", ["kind": kind]), Th.green) } else { Lbl(kind, Th.muted) }
                    Txt(tile.name, 13.5).lineLimit(1)
                }
                ForEach(Array(tile.meters.enumerated()), id: \.offset) { i, name in
                    let r = readings.flatMap { i < $0.count ? $0[i] : nil }
                    VStack(alignment: .leading, spacing: 3) {
                        Split {
                            Lbl(str("hardware.meter." + name), Th.muted, 11)
                        } right: {
                            Lbl(r.map { $0.text.isEmpty ? str("hardware.meter.unknown") : $0.text } ?? str("hardware.meter.pending"), Th.soft, 11.5)
                        }
                        ProgressBar(value: r?.fraction ?? 0, track: Th.edge, accessibleName: str("hardware.meter." + name))
                    }
                }
                if let extra { Lbl(extra, Th.muted, 11) }
            }
        }
        .help(tile.name + "\n" + tile.details + (tile.runsModels ? "\n" + str("hardware.runsModels.tooltip") : ""))
    }
}

// MARK: Try it (§11.5)

struct TryItPanel: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var live: LiveModel
    @ObservedObject var state: ModelsState
    @State private var system = ""
    @State private var prompt = ""
    @State private var temperature = 0.3
    @State private var loaded = false

    var body: some View {
        let m = app.modelsState
        let engine = app.core.engineState
        Expander(expanded: m.tryOpen || m.benchRunning, accessibleName: str("tryIt.title"), onToggle: { m.tryOpen = $0; app.draw() }) {
            Row(10) {
                Txt(str("tryIt.title"), 14.5)
                Txt(str("tryIt.hint"), 12.5, Th.muted)
            }
        } content: {
            MainSide(360) {
                Card(20) {
                    Col(12) {
                        SectionTitle(str("tryIt.reply.title")) { Lbl(m.stats) }
                        if !m.reply.isEmpty {
                            Text(verbatim: m.reply).font(Fonts.ui(15)).foregroundColor(Th.ink).lineSpacing(5).selectable()
                                .fixedSize(horizontal: false, vertical: true)
                        } else {
                            Txt(m.benchRunning ? (engine == .ready ? str("tryIt.thinking") : str("tryIt.loading"))
                                : app.modelExists ? str("tryIt.idle") : str("tryIt.noModel"), 15, Th.muted)
                        }
                    }
                }
                .frame(minHeight: 220, alignment: .top)
            } side: {
                Col(14) {
                    Field(header: str("tryIt.system.header"), text: $system)
                        .onChange(of: system) { _, v in m.system = v }
                    Field(header: str("tryIt.prompt.header"), text: $prompt, multiline: 90, maxHeight: 220)
                        .onChange(of: prompt) { _, v in m.prompt = v }
                    Header(str("tryIt.temperature.header")) {
                        HStack {
                            Slider(value: $temperature, in: 0...1.5, step: 0.05).tint(Th.accent)
                                .accessibilityLabel(str("tryIt.temperature.header"))
                            Txt(Fmt.fixed(temperature, 2), 13, Th.soft).frame(width: 36)
                        }
                    }
                    .onChange(of: temperature) { _, v in m.temperature = v }
                    Row(8) {
                        Act(str("tryIt.run"), icon: .play, primary: true) { run() }
                            .disabled(m.benchRunning || app.working || !app.modelExists)
                        if m.benchRunning {
                            Act(str("tryIt.stop"), icon: .stop) { m.bench?.cancel() }
                        }
                    }
                }
            }
        }
        .onAppear {
            if !loaded { system = m.system; prompt = m.prompt; temperature = m.temperature; loaded = true }
        }
    }

    /// Not a Work, but blocks Work while it runs.
    func run() {
        let m = app.modelsState
        guard !m.benchRunning, !app.working, app.modelExists, !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        let core = app.core
        let model = app.modelPath
        m.benchRunning = true
        app.benchRunning = true
        m.reply = ""
        m.stats = ""
        app.refreshLive()
        m.bench = Task { @MainActor in
            do {
                let load = try await core.ready(model, app.reporter)
                let reply = try await core.stream(system: system, prompt: prompt, temperature: temperature) { piece in
                    m.reply += piece
                }
                m.stats = str("tryIt.stats", ["tps": Fmt.fixed(reply.tokensPerSecond, 1), "tokens": reply.tokens,
                                              "ms": Fmt.fixed(reply.firstTokenMs, 0)])
                    + (load > 1 ? str("tryIt.statsLoad", ["seconds": Fmt.fixed(load, 1)]) : "")
                app.report(str("tryIt.finished"))
            } catch {
                if error is CancellationError || Task.isCancelled { m.stats = str("tryIt.stopped") } else { app.fail(error) }
            }
            m.benchRunning = false
            app.benchRunning = false
            app.refreshLive()
        }
    }
}

// MARK: Runtime output (§11.6)

struct RuntimeOutputPanel: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var live: LiveModel

    var body: some View {
        let m = app.modelsState
        let lines = app.core.consoleLines().suffix(200)
        let text = lines.isEmpty ? str("runtimeOutput.empty") : lines.joined(separator: "\n")
        Expander(expanded: m.consoleOpen, accessibleName: str("runtimeOutput.title"), onToggle: { m.consoleOpen = $0; app.draw() }) {
            Row(10) {
                Txt(str("runtimeOutput.title"), 14.5)
                Txt(str("runtimeOutput.hint"), 12.5, Th.muted)
            }
        } content: {
            ScrollViewReader { proxy in
                ScrollView(.vertical) {
                    Text(verbatim: text).font(Fonts.mono(12)).foregroundColor(Th.soft).selectable()
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(12)
                    Color.clear.frame(height: 1).id("console-end")
                }
                .frame(height: 260)
                .background(RoundedRectangle(cornerRadius: 4).fill(Th.chrome))
                .onAppear { proxy.scrollTo("console-end", anchor: .bottom) }
                .onChange(of: text) { _, _ in proxy.scrollTo("console-end", anchor: .bottom) }
            }
        }
    }
}

// MARK: Download queue (§11.7)

struct DownloadQueue: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: ModelsState

    var body: some View {
        if !state.transfers.isEmpty {
            Col(10) {
                ForEach(state.transfers) { t in TransferCard(transfer: t) }
            }
        }
    }
}

struct TransferCard: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var transfer: Transfer
    var body: some View {
        let t = transfer
        Card(13) {
            Split(gap: 18) {
                Col(6) {
                    Head(Fmt.cleanModelName(t.weight.name), 15).lineLimit(1)
                    ProgressBar(value: t.total > 0 ? Double(t.done) / Double(t.total) : 0, paused: !t.running, accessibleName: t.weight.name)
                    Txt(t.note, 12.5, Th.muted)
                }
            } right: {
                Row(8) {
                    if t.running {
                        Act(str("transfer.pause")) { t.task?.cancel() }
                    } else {
                        Act(str("transfer.resume")) { app.fetch(t.repo, t.weight, t.projector, useNow: t.useNow) }
                        IconButton(.cancel, str("transfer.dismiss")) {
                            app.modelsState.transfers.removeAll { $0 === t }
                            app.refreshLive()
                        }
                    }
                }
            }
        }
    }
}

// MARK: Recommended (§11.8)

struct RecommendedTab: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: ModelsState

    var body: some View {
        let core = app.core
        let m = app.modelsState
        let pc = core.machine
        let gpu = core.advisorGpu
        let usable = Double(gpu ? pc.gpuMemory : pc.ram)
        let picks = core.tiers()
        let balanced = picks.first { $0.key == "balanced" }
        let balancedNeed = Double(balanced?.estimate ?? 0)
        let current = app.modelPath
        let inUse = m.library.first { $0.path == current }
        let currentNeed = inUse.map { ModelFit.needed(size: $0.bytes, kvBytesPerToken: $0.kvBytesPerToken, context: core.context) } ?? 0
        func share(_ need: Double) -> Double { usable > 0 ? min(1, max(0, need / usable)) : 0 }
        let marker = Color(RGBA(hex: "#8A7A68") ?? .missing)
        let sentence: String = {
            guard let inUse else { return "" }
            let name = Fmt.cleanModelName(inUse.path)
            let caution = core.caution(inUse.path)
            if !caution.isEmpty { return str("advisor.caution", ["model": name, "caution": caution]) }
            let pct = Int(100 * share(currentNeed))
            if balancedNeed > currentNeed * 1.6 && pct < 45 {
                return str("advisor.larger", ["model": name, "share": pct, "balanced": balanced?.family ?? ""])
            }
            return ""
        }()
        return Col(16) {
            Card {
                Split(alignment: .top) {
                    Col(4) {
                        Lbl(str("advisor.thisPc"))
                        Txt(gpu ? pc.gpus.map(\.name).joined(separator: ", ") : str("advisor.noGpu"), 16)
                        Txt(gpu ? str("advisor.gpuLine", ["gpu": Fmt.bytes(pc.gpuMemory), "ram": Fmt.bytes(pc.ram), "backend": Texts.backendLabel(pc.backend)])
                            : str("advisor.cpuLine", ["ram": Fmt.bytes(pc.ram)]), 13, Th.soft)
                    }
                } right: {
                    Col(6) {
                        Split {
                            Txt(str("advisor.usable", ["where": gpu ? str("advisor.capacity.graphics") : str("advisor.capacity.system")]), 12, Th.soft)
                        } right: {
                            Txt(str("advisor.usableAbout", ["bytes": Fmt.bytes(usable * 0.94)]), 12, Th.soft)
                        }
                        GeometryReader { g in
                            ZStack(alignment: .leading) {
                                Rectangle().fill(Th.yarn).frame(width: g.size.width * share(balancedNeed))
                                if currentNeed > 0 { Rectangle().fill(marker).frame(width: g.size.width * share(currentNeed)) }
                            }
                        }
                        .frame(height: 12)
                        .background(Th.edge)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                        .accessibilityElement()
                        .accessibilityLabel(str("advisor.bar.accessibleName", ["current": Fmt.bytes(currentNeed), "balanced": Fmt.bytes(balancedNeed),
                                                                               "usable": Fmt.bytes(usable)]))
                        Flow(gap: 16) {
                            Row(6) {
                                Dot(marker)
                                Txt(inUse.map { str("advisor.legend.inUse", ["model": Fmt.cleanModelName($0.path), "bytes": Fmt.bytes(currentNeed)]) }
                                    ?? str("advisor.legend.none"), 12, Th.muted)
                            }
                            Row(6) {
                                Dot(Th.yarn)
                                Txt(str("advisor.legend.balanced", ["bytes": Fmt.bytes(balancedNeed)]), 12, Th.muted)
                            }
                        }
                    }
                    .frame(width: 440)
                }
            }
            if let inUse, !sentence.isEmpty {
                Split {
                    Txt(sentence, 14)
                } right: {
                    Act(str("advisor.testIt"), icon: .diagnostic) { app.runTrial(inUse.path) }
                }
                .padding(EdgeInsets(top: 12, leading: 16, bottom: 12, trailing: 16))
                .background(RoundedRectangle(cornerRadius: 8).fill(Color(RGBA(hex: "#241C12") ?? .missing)))
                .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color(RGBA(hex: "#6B4A1E") ?? .missing), lineWidth: 1))
            }
            WidthReader { w in
                let stacked = Layouts.tiersStacked(width: Double(w))
                let order = ["quick", "balanced", "best"].compactMap { k in picks.first { $0.key == k } }
                if stacked {
                    VStack(spacing: 14) { ForEach(order, id: \.key) { TierCard(pick: $0, usable: usable) } }
                } else {
                    EqualGrid(columns: 3, gap: 14, rowGap: 14, equalHeights: true) {
                        ForEach(order, id: \.key) { TierCard(pick: $0, usable: usable) }
                    }
                }
            }
            if !m.advisorError.isEmpty { Txt(str("advisor.hubError", ["error": m.advisorError]), 12.5, Th.amber) }
            Txt(str("advisor.footnote"), 12, Th.muted)
            MainSide(360) { TrialTableCard() } side: { SearchModelCard() }
        }
    }
}

struct TierCard: View {
    @EnvironmentObject var app: AppModel
    var pick: TierPick
    var usable: Double

    var body: some View {
        let core = app.core
        let m = app.modelsState
        let recommended = pick.key == "balanced"
        let tone = pick.key == "quick" ? Th.blue : pick.key == "best" ? Th.amber : Th.red
        let label = recommended ? str("advisor.tier.balanced.recommended") : str("advisor.tier.\(pick.key).label")
        let need = pick.resolved && pick.bytes > 0 ? ModelFit.needed(size: pick.bytes, kvBytesPerToken: 0, context: 16384) : Double(pick.estimate)
        let file: String = pick.resolved
            ? (pick.file.isEmpty ? str("advisor.file.none")
                : str("advisor.file.found", ["publisher": pick.publisher, "quant": pick.quant, "bytes": Fmt.bytes(pick.bytes)]))
            : str("advisor.file.estimate", ["quant": pick.quant, "bytes": Fmt.bytes(Double(pick.estimate) - 900 * 1_048_576)])
        let verdict = ModelFit.judge(needed: need, machine: core.machine)
        let share = usable > 0 ? min(1, max(0, need / usable)) : 0
        let fit: String = {
            switch verdict {
            case .gpu: return share > 0.85 ? str("advisor.fit.gpuTight") : str("advisor.fit.gpu")
            case .shared: return str("advisor.fit.shared")
            case .cpu: return str("advisor.fit.cpu")
            case .tooLarge: return str("advisor.fit.tooLarge")
            }
        }()
        let trial = core.trialResults().first { !pick.installedPath.isEmpty && $0.model == pick.installedPath }
        let installed = pick.installedPath
        let inUse = !installed.isEmpty && installed == app.modelPath
        return Card(18, border: recommended ? Color(RGBA(hex: "#7A2A24") ?? .missing) : Th.edge) {
            Col(10) {
                Lbl(label, tone)
                Txt(str("advisor.tier.\(pick.key).why"), 12.5, Th.muted)
                Head(pick.family, 26)
                Txt(file, 13, Th.soft)
                GeometryReader { g in
                    RoundedRectangle(cornerRadius: 4).fill(tone).frame(width: g.size.width * share)
                }
                .frame(height: 8)
                .background(Th.edge)
                .clipShape(RoundedRectangle(cornerRadius: 4))
                Txt(fit, 12, Th.muted)
                Txt(str("advisor.family.\(pick.family)"), 14, Th.soft)
                if let r = trial {
                    Txt(str("advisor.testResult", ["found": r.found, "total": r.total, "invented": r.invented]), 12.5, r.invented == 0 ? Th.green : Th.amber)
                }
                Spacer().frame(height: 2)
                Group {
                    if !installed.isEmpty {
                        if inUse {
                            Act(str("advisor.inUse"), fill: true) {}
                        } else {
                            Act(str("advisor.useIt"), icon: .check, primary: recommended, fill: true) { app.useModel(installed) }
                        }
                    } else if pick.resolved && !pick.file.isEmpty {
                        Act(recommended ? str("advisor.downloadAndUse") : str("advisor.download"), icon: .download, primary: recommended, fill: true) {
                            app.fetch(pick.repo, Weight(name: pick.file, quant: pick.quant, bytes: pick.bytes, parts: 1), nil, useNow: recommended)
                        }
                    } else {
                        Act(str("advisor.findOnDiscover"), fill: true) {
                            m.hubQuery = pick.search.isEmpty ? pick.family : pick.search
                            m.hubHits = nil
                            m.hubError = ""
                            m.hubVisited = false
                            m.tab = 2
                            app.draw()
                        }
                    }
                }
                .disabled(inUse || verdict == .tooLarge)
            }
        }
        .onAppear { resolve() }
    }

    /// Resolving starts in the background with a 40 s timeout.
    func resolve() {
        let m = app.modelsState
        guard !pick.resolved, !m.resolving.contains(pick.key) else { return }
        m.resolving.insert(pick.key)
        let core = app.core
        let p = pick
        Task { @MainActor in
            do {
                let r = try await withThrowingTaskGroup(of: TierPick?.self) { group -> TierPick? in
                    group.addTask { @MainActor in try await core.resolveTier(p) }
                    group.addTask { try await Task.sleep(nanoseconds: 40_000_000_000); return nil }
                    let first = try await group.next() ?? nil
                    group.cancelAll()
                    return first
                }
                if let r { m.tiers[p.key] = r }
            } catch {
                m.advisorError = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
                m.resolving.remove(p.key)
            }
            if app.section == .models { app.draw() }
        }
    }
}

struct TrialTableCard: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let core = app.core
        let chat = app.modelsState.library.filter { !$0.embedding }
        let results = core.trialResults()
        func result(_ m: LocalModel) -> TrialResult? { results.first { $0.model == m.path } }
        let rows = chat.sorted { a, b in
            switch (result(a), result(b)) {
            case let (x?, y?): return x.found != y.found ? x.found > y.found : x.invented < y.invented
            case (.some, .none): return true
            case (.none, .some): return false
            default: return false
            }
        }.prefix(8)
        let weights: [CGFloat] = [2.2, 1, 1, 1, 0.8, 1]
        return Card(18) {
            Col(12) {
                SectionTitle(str("advisor.table.title"))
                Txt(str("advisor.table.body", ["n": core.trialFacts]), 13, Th.muted)
                if chat.isEmpty {
                    Txt(str("advisor.table.empty"), 13, Th.muted)
                } else {
                    WeightedRow(weights: weights) {
                        Lbl(str("advisor.table.model"))
                        Lbl(str("advisor.table.found"))
                        Lbl(str("advisor.table.invented"))
                        Lbl(str("advisor.table.exact"))
                        Lbl(str("advisor.table.time"))
                        Color.clear.frame(height: 1)
                    }
                    ForEach(Array(rows), id: \.path) { m in
                        let r = result(m)
                        VStack(spacing: 0) {
                            Rectangle().fill(Th.edge).frame(height: 1)
                            WeightedRow(weights: weights) {
                                Txt(Fmt.cleanModelName(m.path) + (m.path == app.modelPath ? str("advisor.table.inUseSuffix") : ""), 13.5).clamp(2)
                                if let r {
                                    let pct = r.total > 0 ? Double(r.found) / Double(r.total) : 0
                                    Txt(str("advisor.table.foundValue", ["found": r.found, "total": r.total]), 13.5,
                                        pct >= 0.75 ? Th.green : pct >= 0.5 ? Th.ink : Th.amber)
                                    Txt(String(r.invented), 13.5, r.invented == 0 ? Th.green : r.invented <= 2 ? Th.amber : Th.red)
                                    Txt(str("advisor.table.exactValue", ["n": r.exactPercent]), 13.5)
                                    Txt(str("advisor.table.timeValue", ["n": Fmt.fixed(r.seconds, 0)]), 13.5, Th.soft)
                                    IconButton(.refresh, str("advisor.table.testAgain")) { app.runTrial(m.path) }
                                } else {
                                    Txt(str("advisor.table.notTested"), 13, Th.muted)
                                    Color.clear.frame(height: 1)
                                    Color.clear.frame(height: 1)
                                    Color.clear.frame(height: 1)
                                    Act(str("advisor.table.test")) { app.runTrial(m.path) }
                                }
                            }
                            .padding(.vertical, 8)
                        }
                    }
                }
            }
        }
    }
}

/// A row of cells with star widths (gap 12).
struct WeightedRow: Layout {
    var weights: [CGFloat]
    var gap: CGFloat = 12

    func widths(_ total: CGFloat) -> [CGFloat] {
        let sum = weights.reduce(0, +)
        let free = max(0, total - gap * CGFloat(max(0, weights.count - 1)))
        return weights.map { free * $0 / max(sum, 0.001) }
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let w = proposal.width ?? 600
        let ws = widths(w)
        var h: CGFloat = 0
        for (i, s) in subviews.enumerated() where i < ws.count {
            h = max(h, s.sizeThatFits(ProposedViewSize(width: ws[i], height: nil)).height)
        }
        return CGSize(width: w, height: h)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let ws = widths(bounds.width)
        var x = bounds.minX
        for (i, s) in subviews.enumerated() where i < ws.count {
            s.place(at: CGPoint(x: x, y: bounds.minY), proposal: ProposedViewSize(width: ws[i], height: nil))
            x += ws[i] + gap
        }
    }
}

struct SearchModelCard: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let core = app.core
        let h = core.holdings()
        let path = core.setting("embedding")
        let info = path.isEmpty ? nil : (app.modelsState.library.first { $0.path == path } ?? core.modelInfo(path))
        let name = core.embeddingName.isEmpty ? str("advisor.search.defaultName") : core.embeddingName
        return Card(18) {
            Col(10) {
                Lbl(str("advisor.search.title"))
                Txt(info.map { str("advisor.search.installed", ["name": $0.title, "bytes": Fmt.bytes($0.bytes)]) }
                    ?? str("advisor.search.notInstalled", ["name": name]), 15)
                Txt(str("advisor.search.body", ["embedded": Fmt.n0(h.embedded), "passages": Fmt.n0(h.passages)]), 13, Th.soft)
                Act(str("advisor.search.see")) {
                    let m = app.modelsState
                    m.hubQuery = "bge-m3"
                    m.hubHits = nil
                    m.hubVisited = false
                    m.tab = 2
                    app.draw()
                }
            }
        }
    }
}

// MARK: Library (§11.9)

struct LibraryTab: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: ModelsState
    @State private var filter = ""

    var body: some View {
        let m = app.modelsState
        let current = app.modelPath
        let embeddingPath = app.core.setting("embedding")
        let f = filter.trimmingCharacters(in: .whitespaces).lowercased()
        func matches(_ x: LocalModel) -> Bool {
            f.isEmpty || x.title.lowercased().contains(f) || x.publisher.lowercased().contains(f) || x.architecture.lowercased().contains(f)
        }
        let chat = m.library.filter { !$0.embedding }
        let chatShown = chat.filter(matches).sorted { a, b in
            if (a.path == current) != (b.path == current) { return a.path == current }
            return a.title.localizedCaseInsensitiveCompare(b.title) == .orderedAscending
        }
        let embeds = m.library.filter { $0.embedding && matches($0) }
        return Col(16) {
            if !m.scanError.isEmpty { Txt(m.scanError, 13, Th.red) }
            if !m.scanned {
                Card {
                    Row(12) { Ring(size: 20); Txt(str("library.looking"), 14) }
                }
            } else {
                Split {
                    Field(text: $filter, placeholder: str("library.filter.placeholder"), accessibleName: str("library.filter.accessibleName"))
                        .onChange(of: filter) { _, v in m.filter = v }
                } right: {
                    Row(8) {
                        Act(str("library.addFile"), icon: .add) { Task { await app.importModel() } }
                        IconButton(.refresh, str("library.rescan")) { app.scanLibrary(true) }
                    }
                }
                SectionTitle(str("library.chat.title")) {
                    Lbl(str("library.chat.count", ["n": chatShown.count, "bytes": Fmt.bytes(chatShown.reduce(Int64(0)) { $0 + $1.bytes })]))
                }
                if chatShown.isEmpty {
                    if m.library.isEmpty {
                        EmptyState(.chip, str("library.empty.title"), str("library.empty.body")) {
                            Act(str("library.empty.action"), primary: true) { m.tab = 2; app.draw() }
                        }
                    } else {
                        Txt(str("library.noChatMatch"), 14, Th.muted)
                    }
                } else {
                    ForEach(chatShown) { x in ModelRow(model: x, current: x.path == current) }
                }
                SectionTitle(str("library.embedding.title")) { Lbl(String(embeds.count)) }
                if embeds.isEmpty {
                    Txt(str("library.noEmbeddings"), 13.5, Th.muted)
                } else {
                    ForEach(embeds) { x in ModelRow(model: x, current: x.path == embeddingPath) }
                }
            }
        }
        .onAppear { filter = m.filter }
    }
}

struct ModelRow: View {
    @EnvironmentObject var app: AppModel
    var model: LocalModel
    var current: Bool

    var body: some View {
        let core = app.core
        let x = model
        let needed = core.needed(x.path, bytes: x.bytes, context: core.context,
                                 projector: core.fileBytes(ModelsState.projectorSetting(core, x.path)))
        let action = x.embedding && current ? str("library.turnOff") : current ? str("library.selected") : str("library.use")
        let content = Split(gap: 16) {
            Col(6) {
                Head(x.title, 17).clamp(2).help(x.path)
                Flow(gap: 6) {
                    if current { Chip(str("library.chip.inUse"), Th.red, filled: true) }
                    ForEach([x.architecture, x.sizeLabel, x.quant].filter { !$0.isEmpty }, id: \.self) { Chip($0) }
                    if x.projector { Chip(str("library.chip.vision"), Th.blue) }
                    if !x.readable {
                        Chip(str("library.chip.unreadable"), Th.amber)
                    } else if !x.chatTemplate && !x.embedding {
                        Chip(str("library.chip.noTemplate"), Th.amber)
                    }
                }
                Txt(str("library.origin", ["publisher": x.publisher, "origin": x.origin.isEmpty ? str("library.origin.imported") : x.origin]), 12.5, Th.muted)
            }
        } right: {
            Row(14) {
                VStack(alignment: .trailing, spacing: 5) {
                    Head(Fmt.bytes(x.bytes), 16)
                    FitChip(needed: needed, machine: core.machine, context: core.context)
                }
                .frame(width: 118, alignment: .trailing)
                Act(action) {
                    if x.embedding {
                        if current { core.set("embedding", ""); app.draw() } else { app.useEmbedding(x.path, x.title) }
                    } else {
                        app.useModel(x.path)
                    }
                }
                .frame(minWidth: 88)
                .disabled(current && !x.embedding)
                .accessibilityLabel(str("library.use.accessibleName", ["action": action, "title": x.title]))
                DropDown(title: "", icon: .more, items: { menu(x) }, accessibleName: str("library.more.accessibleName", ["title": x.title]), iconOnly: true)
            }
        }
        return Group {
            if current {
                Spine(Th.yarn) { content }
            } else {
                Card { content }
            }
        }
    }

    func menu(_ x: LocalModel) -> [FlyoutItem] {
        var items = [
            FlyoutItem(title: str("library.menu.reveal"), icon: .folderOpen) { app.reveal(x.path) },
            FlyoutItem(title: str("library.menu.copyPath"), icon: .copy) {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(x.path, forType: .string)
                app.report(str("library.pathCopied"))
            },
        ]
        if x.managed {
            items.append(FlyoutItem(title: str("library.menu.delete"), icon: .delete) { Task { await delete(x) } })
        } else {
            items.append(FlyoutItem(title: str("library.menu.forget"), icon: .cancel) { forget(x) })
        }
        return items
    }

    func delete(_ x: LocalModel) async {
        let core = app.core
        guard await app.confirm(str("library.delete.confirm.title", ["title": x.title]),
                                str("library.delete.confirm.body", ["bytes": Fmt.bytes(x.bytes)]), str("library.delete.confirm.yes")) else { return }
        do {
            if x.path == app.modelPath { core.stopEngine() }
            try core.deleteModel(x.path)
            if core.setting("model") == x.path { core.set("model", "") }
            if core.setting("embedding") == x.path { core.set("embedding", "") }
            app.notify(str("library.deleted.title"), str("library.deleted.body", ["bytes": Fmt.bytes(x.bytes)]))
            app.scanLibrary(true)
            app.draw()
        } catch {
            app.fail(error)
        }
    }

    func forget(_ x: LocalModel) {
        let core = app.core
        if x.path == app.modelPath {
            guard app.available() else { return }
            core.stopEngine()
            core.set("model", "")
        }
        if core.setting("embedding") == x.path { core.set("embedding", "") }
        let imports = core.setting("imports").split(separator: "\n").map(String.init).filter { $0 != x.path }
        core.set("imports", imports.joined(separator: "\n"))
        app.scanLibrary(true)
        app.draw()
    }
}

// MARK: Discover (§11.10)

extension AppModel {
    /// A new search cancels the previous one.
    func hubSearch(_ query: String) {
        let m = modelsState
        m.hubQuery = query
        m.hubVisited = true
        m.hubSearch?.cancel()
        m.hubSearching = true
        m.hubError = ""
        m.hubSearch = Task { @MainActor in
            do {
                let hits = try await core.hubSearch(query)
                if Task.isCancelled { return }
                m.hubHits = hits
            } catch {
                if Task.isCancelled { return }
                m.hubError = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
                m.hubHits = nil
            }
            m.hubSearching = false
            if section == .models { draw() }
        }
    }

    func hubInspect(_ repo: String) {
        let m = modelsState
        m.hubChosen = repo
        m.hubFiles = nil
        m.hubReading = true
        draw()
        Task { @MainActor in
            let files = try? await core.hubFiles(repo)
            guard m.hubChosen == repo else { return }
            m.hubFiles = files ?? HubFiles()
            m.hubReading = false
            if section == .models { draw() }
        }
    }
}

struct DiscoverTab: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: ModelsState
    @State private var query = ""

    var body: some View {
        let m = app.modelsState
        let term = m.hubQuery.trimmingCharacters(in: .whitespaces)
        return Col(14) {
            SearchBox(text: $query, placeholder: str("discover.search.placeholder"), accessibleName: str("discover.search.accessibleName")) {
                app.hubSearch(query)
            }
            Flow(gap: 6) {
                Lbl(str("discover.try"))
                ForEach(0..<6, id: \.self) { i in
                    SmallAct(str("discover.quick.\(i)")) { query = str("discover.quick.\(i)"); app.hubSearch(query) }
                }
            }
            MainSide(540, sideFirst: true) {
                Col(10) {
                    Split {
                        Head(term.isEmpty ? str("discover.heading.popular")
                             : str("discover.heading.results", ["n": m.hubHits?.count ?? 0, "term": term]), 17)
                    } right: {
                        if m.hubSearching { Ring(size: 18) }
                    }
                    if !m.hubError.isEmpty {
                        Card {
                            Col(8) {
                                Txt(str("discover.error", ["error": m.hubError]), 13.5, Th.red)
                                Act(str("discover.tryAgain")) { app.hubSearch(m.hubQuery) }
                            }
                        }
                    } else if let hits = m.hubHits {
                        if hits.isEmpty {
                            Txt(str("discover.noResults"), 14, Th.muted)
                        } else {
                            ScrollView(.vertical) {
                                Col(8) {
                                    ForEach(hits) { h in HubHitTile(hit: h, chosen: h.id == m.hubChosen) }
                                }
                                .padding(.trailing, 14)
                            }
                            .frame(maxHeight: 620)
                        }
                    }
                }
            } side: {
                HubDetails(state: m)
            }
        }
        .onAppear {
            query = m.hubQuery
            if !m.hubVisited { app.hubSearch(m.hubQuery) }
        }
    }
}

struct HubHitTile: View {
    @EnvironmentObject var app: AppModel
    var hit: HubRepo
    var chosen: Bool
    var body: some View {
        let selected = Color(RGBA(hex: "#2B1B17") ?? .missing)
        return Tile(hit.id, colors: chosen ? TileColors(rest: selected, hover: selected, border: Th.yarn) : .plain,
                    action: { app.hubInspect(hit.id) }) {
            Col(3) {
                Txt(hit.owner, 12, Th.muted)
                Head(hit.name, 15).clamp(2)
                Txt(str("discover.hit.stats", ["downloads": Fmt.short(hit.downloads), "likes": Fmt.short(hit.likes)])
                    + (hit.updated.isEmpty ? "" : str("discover.hit.updated", ["ago": Fmt.ago(hit.updated)])), 12, Th.muted)
            }
        }
    }
}

struct HubDetails: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: ModelsState

    var body: some View {
        let m = state
        let core = app.core
        let repo = m.hubChosen
        Col(10) {
            if repo.isEmpty {
                EmptyState(.download, str("discover.details.empty.title"), str("discover.details.empty.body"))
            } else {
                let owner = repo.split(separator: "/").first.map(String.init) ?? ""
                let name = repo.split(separator: "/").dropFirst().joined(separator: "/")
                Split {
                    Col(2) {
                        Lbl(owner)
                        Head(name, 21)
                    }
                } right: {
                    IconButton(.openNew, str("discover.openOnHub")) { app.open("https://huggingface.co/" + repo) }
                }
                if m.hubReading {
                    Row(10) { Ring(size: 18); Txt(str("discover.readingWeights"), 14) }
                } else if let files = m.hubFiles {
                    if files.weights.isEmpty {
                        Txt(str("discover.noWeights"), 14, Th.muted)
                    } else {
                        let projector = files.projectors.first { $0.quant.uppercased() == "F16" }
                            ?? files.projectors.first { $0.quant.uppercased() == "Q8_0" }
                            ?? files.projectors.first { $0.quant.uppercased() == "BF16" }
                            ?? files.projectors.first
                        if let projector {
                            CheckBox(str("discover.projector", ["bytes": Fmt.bytes(projector.bytes)]), isOn: m.includeProjector) { v in
                                m.includeProjector = v
                                app.draw()
                            }
                        }
                        let machine = core.machine
                        let fits = files.weights.filter {
                            ModelFit.judge(needed: ModelFit.needed(size: $0.bytes, kvBytesPerToken: 0, context: core.context), machine: machine) == .gpu
                        }
                        let best = fits.max { $0.bytes < $1.bytes } ?? files.weights.first { $0.quant.uppercased() == "Q4_K_M" }
                        ForEach(files.weights, id: \.name) { w in
                            WeightCard(repo: repo, weight: w, best: w == best, projector: m.includeProjector ? projector : nil)
                        }
                    }
                }
            }
        }
    }
}

struct WeightCard: View {
    @EnvironmentObject var app: AppModel
    var repo: String
    var weight: Weight
    var best: Bool
    var projector: Weight?

    var body: some View {
        let core = app.core
        let m = app.modelsState
        let needed = ModelFit.needed(size: weight.bytes, kvBytesPerToken: 0, context: core.context)
        let verdict = ModelFit.judge(needed: needed, machine: core.machine)
        let onPc = m.library.contains { ($0.path as NSString).lastPathComponent == (weight.name as NSString).lastPathComponent }
        let downloading = m.transfers.contains { $0.repo == repo && $0.weight.name == weight.name && $0.running }
        return Card(12) {
            Split {
                Col(5) {
                    Row(8) {
                        Head(weight.quant.isEmpty ? Fmt.cleanModelName(weight.name) : weight.quant, 16)
                        if best { Chip(str("discover.bestFit"), Th.green, filled: true) }
                        if weight.parts > 1 { Chip(str("discover.parts", ["n": weight.parts])) }
                    }
                    Row(8) {
                        Txt(Fmt.bytes(weight.bytes), 13, Th.soft)
                        FitChip(needed: needed, machine: core.machine, context: core.context)
                    }
                }
            } right: {
                Group {
                    if onPc {
                        Act(str("discover.onThisPc"), icon: .check) {}.disabled(true)
                    } else if downloading {
                        Act(str("discover.downloading")) {}.disabled(true)
                    } else {
                        Act(str("discover.download"), icon: .download, primary: best) {
                            app.fetch(repo, weight, projector, useNow: false)
                        }
                        .disabled(verdict == .tooLarge)
                    }
                }
                .accessibilityLabel(str("discover.download.accessibleName", ["quant": weight.quant]))
            }
        }
    }
}
