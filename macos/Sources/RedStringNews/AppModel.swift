// Shell state: sections, redraw, the work model (one long operation at a time), toasts, dialogs
// and the lock (spec/ui.md §4).
import AppKit
import RedStringUI
import SwiftUI

enum Section: String, CaseIterable, Identifiable {
    /// `updates` is not in the rail's list: the rail tile, toasts and the Models page open it (updates.md 4.1).
    /// `guide` (Know your desk, guide.md 2.6) has its own tile under the rail's list.
    case desk, wire, memory, cases, archive, models, log, updates, guide
    var id: String { rawValue }
    var title: String { self == .updates ? "Updates" : self == .guide ? "Know your desk" : str("shell.section." + rawValue) }
    /// The sections the rail lists.
    static var rail: [Section] { allCases.filter { $0 != .updates && $0 != .guide } }
    var icon: Icon {
        switch self {
        case .desk: return .desk
        case .wire: return .megaphone
        case .memory: return .library
        case .cases: return .folder
        case .archive: return .package
        case .models: return .chip
        case .log: return .diagnostic
        case .updates: return .refresh
        case .guide: return .checklist
        }
    }
}

enum Severity { case informational, success, warning, error }

/// What moves while work runs: the status line, spinner, live activity, engine refreshes.
@MainActor
final class LiveModel: ObservableObject {
    @Published var status = str("shell.status.ready")
    @Published var running = false
    @Published var activity: [String] = []
    /// Bumped on every Report, when work ends and on engine changes: live parts redraw.
    @Published var tick = 0
}

struct Toast: Identifiable {
    let id = UUID()
    var title: String
    var message: String
    var severity: Severity
    var action: (title: String, run: () -> Void)?
}

@MainActor
final class ToastModel: ObservableObject {
    @Published var current: Toast?
    private var timer: Timer?

    func show(_ t: Toast) {
        timer?.invalidate()
        current = t
        if t.severity != .error && t.action == nil {
            timer = Timer.scheduledTimer(withTimeInterval: 7, repeats: false) { [weak self] _ in
                Task { @MainActor in self?.close() }
            }
        }
    }

    func close() {
        timer?.invalidate()
        timer = nil
        current = nil
    }
}

/// One modal dialog (ContentDialog).
@MainActor
final class DialogBox: ObservableObject, Identifiable {
    let id = UUID()
    var title: String
    var content: AnyView = AnyView(EmptyView())
    var primary: String?
    var close: String
    /// The highlighted default (Enter) button: primary, or the close button (confirmations).
    var defaultIsPrimary: Bool
    var maxWidth: CGFloat = 548
    var minWidth: CGFloat = 320
    /// Content in a scroller of at most this height.
    var scrollMaxHeight: CGFloat?
    var closeOnWorkCancel = false
    /// Runs when the primary button is pressed; return false to keep the dialog open.
    var onPrimary: (() -> Bool)?
    @Published var primaryEnabled = true
    @Published var primaryTitle: String?
    fileprivate var continuation: CheckedContinuation<Bool, Never>?

    init(title: String, primary: String?, close: String, defaultIsPrimary: Bool = true) {
        self.title = title; self.primary = primary; self.close = close; self.defaultIsPrimary = defaultIsPrimary
    }
}

@MainActor
final class DialogModel: ObservableObject {
    @Published var stack: [DialogBox] = []

    /// Shows the dialog; true only when the primary button closed it.
    func show(_ box: DialogBox) async -> Bool {
        await withCheckedContinuation { c in
            box.continuation = c
            stack.append(box)
        }
    }

    func finish(_ box: DialogBox, _ result: Bool) {
        guard let i = stack.firstIndex(where: { $0.id == box.id }) else { return }
        stack.remove(at: i)
        let c = box.continuation
        box.continuation = nil
        c?.resume(returning: result)
    }

    func cancelWorkDialogs() {
        for b in stack where b.closeOnWorkCancel { finish(b, false) }
    }
}

@MainActor
final class AppModel: ObservableObject {
    let core: Core
    let live = LiveModel()
    let toasts = ToastModel()
    let dialogs = DialogModel()
    /// The activity bar and drawer (§4.5): jobs in line, finished jobs, the work job's pieces.
    let drawer = DrawerModel()

    @Published var section: Section = .desk
    @Published var selectedCase: Int64 = 0
    /// Bumped by Draw(): every page rebuilds from the core.
    @Published var version = 0
    /// Bumped by navigation: the page scroll position is forgotten.
    @Published var navToken = 0
    @Published var locked = false
    @Published var railCompact = false
    /// Bumped when a thing was done for the first time (guide.md 2.3): the rail's count is drawn again.
    @Published var guideVersion = 0
    /// The board alone fills the screen (§9.2). Not kept between runs.
    @Published private(set) var boardFull = false
    /// Bumped when the window has finished entering or leaving full screen for the board: the board fits again.
    @Published var boardRefit = 0
    /// The app's window, for full screen.
    weak var mainWindow: NSWindow?
    /// Whether the window was full screen already when the board took the screen: leaving keeps it so.
    private var windowWasFull = false
    /// A full-screen change the board asked for is under way.
    private var boardFullMoving = false
    private var boardKeys: Any?

    let titleDate = Fmt.titleDate()
    var closing = false
    var benchRunning = false
    weak var tray: TrayController?
    var lockController = LockController()

    // Page state kept while the app runs.
    let wire = WireState()
    let memory = MemoryState()
    let casesState = CaseViewState()
    let modelsState = ModelsState()
    let updates = UpdatesState()
    var openRun: Int64 = 0
    /// Registered by a page for its moving parts; runs after Report, when work ends, on engine changes.
    var liveRefreshers: [String: () -> Void] = [:]

    private var active: Task<Void, Never>?
    private var activeCancelled = false
    private var timer: Timer?
    private var refreshQueued = false

    init(core: Core) {
        self.core = core
        core.onEngineChanged = { [weak self] in
            Task { @MainActor in self?.queueRefresh() }
        }
        // After the current update: a tick can come while a page is being drawn.
        core.onGuideChanged = { [weak self] in
            Task { @MainActor in self?.guideVersion &+= 1 }
        }
    }

    // MARK: navigation (§4.10)

    func draw() {
        guard !closing else { return }
        // Going to another page, another case tab or the Archive leaves full screen first (§9.2).
        if boardFull && (section != .cases || casesState.tab != 0) { setBoardFull(false, redraw: false) }
        version &+= 1
    }

    // MARK: full screen for the board (§9.2)

    /// The window takes the whole screen and shows only the board; everything comes back as it
    /// was on leaving.
    func setBoardFull(_ on: Bool, redraw: Bool = true) {
        guard on != boardFull else { return }
        boardFull = on
        if on { did("fullscreen") }
        if let w = mainWindow {
            let isFull = w.styleMask.contains(.fullScreen)
            if on {
                windowWasFull = isFull
                if !isFull {
                    boardFullMoving = true
                    w.toggleFullScreen(nil)
                }
            } else if isFull && !windowWasFull {
                boardFullMoving = true
                w.toggleFullScreen(nil)
            }
        }
        if redraw { draw() }
    }

    /// The window finished entering or leaving full screen (the window's delegate says so).
    func windowFullScreenChanged(entered: Bool) {
        // Left by the system's own control: the board gives the screen back too.
        if !entered && boardFull {
            windowWasFull = false
            setBoardFull(false)
        }
        if boardFullMoving {
            boardFullMoving = false
            boardRefit &+= 1
        }
    }

    /// Whether the Board tab of an open case is showing.
    private var boardShowing: Bool {
        section == .cases && casesState.tab == 0 && core.cases().contains { $0.status != "Published" }
    }

    /// F11 (and Control-Command-F, as F11 belongs to the system on many Macs) puts the open board
    /// on the whole screen and takes it back; Escape takes it back.
    func installBoardKeys() {
        guard boardKeys == nil else { return }
        boardKeys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] e in
            MainActor.assumeIsolated {
                guard let self, !self.closing, !self.locked, self.dialogs.stack.isEmpty,
                      let w = self.mainWindow, e.window === w else { return e }
                let flags = e.modifierFlags.intersection([.command, .control, .option, .shift])
                // 103 is F11, 3 is the F key, 53 is Escape.
                let toggle = (e.keyCode == 103 && flags.isEmpty) || (e.keyCode == 3 && flags == [.control, .command])
                if toggle {
                    guard self.boardFull || self.boardShowing else { return e }
                    self.setBoardFull(!self.boardFull)
                    return nil
                }
                if e.keyCode == 53 && flags.isEmpty && self.boardFull {
                    self.setBoardFull(false)
                    return nil
                }
                return e
            }
        }
    }

    func go(_ s: Section) {
        section = s
        if s == .archive { selectedCase = 0 }
        navToken &+= 1
        draw()
    }

    func openCase(_ id: Int64) {
        let c = core.caseFile(id)
        section = c?.status == "Published" ? .archive : .cases
        selectedCase = id
        navToken &+= 1
        draw()
    }

    func queueRefresh() {
        guard !refreshQueued else { return }
        refreshQueued = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.08) { [weak self] in
            guard let self else { return }
            self.refreshQueued = false
            if self.closing { return }
            self.refreshLive()
        }
    }

    func refreshLive() {
        guard !closing else { return }
        live.tick &+= 1
        for r in liveRefreshers.values { r() }
    }

    // MARK: work (§4.7)

    var working: Bool { active != nil }

    func available() -> Bool {
        if active != nil || benchRunning {
            notify(str("shell.work.busy.title"), str("shell.work.busy.body"), .informational)
            return false
        }
        return true
    }

    /// One long operation at a time. Pages stay usable while it runs. Asked for while another runs,
    /// it waits its turn in the activity drawer (§4.7); a job that opens a dialog passes `wait`
    /// false and is refused instead.
    func work(title: String = "", wait: Bool = true, _ run: @escaping @MainActor () async throws -> Void) {
        if active != nil || benchRunning || !drawer.line.isEmpty {
            guard wait else {
                _ = available()
                return
            }
            drawer.line.append(QueuedJob(id: drawer.nextId(), title: title, run: run))
            drawActivity()
            return
        }
        startWork(title, run)
    }

    /// Starts a job at once: its pieces become current for its flow of work (ui.md 4.5.3).
    func startWork(_ title: String, _ run: @escaping @MainActor () async throws -> Void) {
        activeCancelled = false
        live.activity = []
        live.running = true
        let pieces = Pieces()
        pieces.onChange = { [weak self] in
            Task { @MainActor in self?.activityChanged() }
        }
        drawer.workTitle = title
        drawer.workStart = Date()
        drawer.workPieces = pieces
        defer { drawActivity() }
        active = Task { @MainActor [weak self] in
            var outcome = Step.done
            do {
                try await Pieces.$current.withValue(pieces) {
                    try await run()
                }
            } catch {
                if let self, self.activeCancelled || error is CancellationError {
                    self.report(str("shell.work.stopped"))
                    outcome = .stopped
                } else {
                    self?.fail(error)
                    outcome = .failed
                }
            }
            pieces.close()
            pieces.onChange = nil
            guard let self else { return }
            self.drawer.workPieces = nil
            if self.tray?.hidden == true {
                self.tray?.systemNotify(str("shell.work.finishedBalloon.title"), self.live.status, .success)
                self.tray?.updateTooltip(nil)
            }
            self.active = nil
            self.live.running = false
            if self.closing { self.core.dispose(); return }
            let parts = pieces.all
            let failed = parts.filter { $0.state == .failed }.count
            if outcome == .done && failed > 0 { outcome = .failed }
            let title = self.drawer.workTitle.isEmpty ? "Job" : self.drawer.workTitle
            self.remember(title, failed > 0 && outcome != .stopped ? "\(self.live.status) · \(failed) of \(parts.count) need a look" : self.live.status,
                          outcome, parts)
            self.refreshLive()
            self.nextJob()
        }
    }

    func cancelWork() {
        activeCancelled = true
        active?.cancel()
        dialogs.cancelWorkDialogs()
    }

    var cancelled: Bool { activeCancelled || Task.isCancelled }

    func checkCancelled() throws {
        if cancelled { throw CancellationError() }
    }

    func report(_ text: String) {
        guard !closing else { return }
        live.status = text
        tray?.updateTooltip(live.running ? text : nil)
        if active != nil && drawer.workTitle.isEmpty {
            // A job with no title takes the first reported text as its title.
            var t = Substring(text)
            while let last = t.last, last == "." || last == "…" { t = t.dropLast() }
            drawer.workTitle = String(t)
        }
        live.activity.append(text)
        refreshLive()
        drawActivity()
    }

    lazy var reporter: Report = { [weak self] s in self?.report(s) }

    func fail(_ error: Error) {
        let message = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
        guard !closing else { return }
        live.status = message
        drawActivity()
        // Needing a model is a step, not an error (guide.md 2.4).
        if message == str("common.chooseModelFirst") || message == "Choose a model on the Models page first." {
            notify("Choose a model first",
                   "Investigations, connections and the sceptic run on a model on this computer. Models lists the ones that fit it.",
                   .informational, action: ("Open Models", { [weak self] in
                       self?.toasts.close()
                       self?.go(.models)
                   }))
            return
        }
        if core.isRuntimeTooOld(error) {
            // llama.cpp is too old for the model: find the update that can read it (updates.md 4.3).
            notify(str("shell.work.failed.title"), message, .error, action: ("Find an update", { [weak self] in
                guard let self else { return }
                self.toasts.close()
                self.judgeModel(self.modelPath, again: true)
                self.go(.models)
            }))
            return
        }
        notify(str("shell.work.failed.title"), message, .error)
    }

    /// Try(action): an immediate action whose errors go to Fail.
    func attempt(_ action: () throws -> Void) {
        do { try action() } catch { fail(error) }
    }

    /// Open(url): a URL or file: URL in the default handler.
    func open(_ url: String) {
        let u = URL(string: url) ?? URL(fileURLWithPath: url)
        if !NSWorkspace.shared.open(u) { fail(CoreError.message(url)) }
    }

    func reveal(_ path: String) {
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    }

    // MARK: toasts (§4.6)

    func notify(_ title: String, _ message: String, _ severity: Severity = .success,
                action: (title: String, run: () -> Void)? = nil) {
        guard !closing else { return }
        toasts.show(Toast(title: title, message: message, severity: severity, action: action))
        if tray?.hidden == true { tray?.systemNotify(title, message, severity) }
    }

    // MARK: dialogs (§4.8)

    func confirm(_ title: String, _ body: String, _ yes: String) async -> Bool {
        let box = DialogBox(title: title, primary: yes, close: str("shell.confirm.keep"), defaultIsPrimary: false)
        box.content = AnyView(Txt(body, 14, Th.soft))
        return await dialogs.show(box)
    }

    /// AskText(title, header, text): a text box; the trimmed text, or "" if cancelled.
    func askText(_ title: String, _ header: String, _ text: String = "") async -> String {
        let form = TextForm(text)
        let box = DialogBox(title: title, primary: str("factDialog.ask.save"), close: str("common.cancel"))
        box.content = AnyView(AskTextView(header: header, form: form))
        let ok = await dialogs.show(box)
        return ok ? form.text.trimmingCharacters(in: .whitespacesAndNewlines) : ""
    }

    // MARK: lock (§4.9, §4.12)

    var lockWanted: Bool { core.setting("lock") == "on" }

    func lock() { locked = true }

    func unlock() async {
        if !lockController.available {
            notify(str("lock.notSetUp.title"), str("lock.notSetUp.body"), .warning)
            core.set("lock", "off")
            locked = false
            return
        }
        do {
            if try await lockController.authenticate(reason: str("lock.prompt")) {
                locked = false
            }
        } catch {
            fail(error)
        }
    }

    // MARK: timer (§4.14)

    func startTimer() {
        timer = Timer.scheduledTimer(withTimeInterval: 30 * 60, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.tick() }
        }
    }

    func tick() {
        guard active == nil, core.setting("automatic") == "yes" else { return }
        work(title: str("desk.refreshWire")) { [self] in
            let n = try await core.refreshWire(reporter)
            report(str("shell.timer.newArticles", ["n": n]))
            wire.sources.loadFinds(core)
            try await harvestWire()
            if core.setting("commission") == "yes" { try await core.sweep(reporter) }
            if section == .desk || section == .log { draw() }
        }
    }

    // MARK: closing (§4.15)

    func shutDown() {
        closing = true
        timer?.invalidate()
        // Jobs in line never run once the window closes.
        drawer.line.removeAll()
        drawer.stopTimer()
        core.onEngineChanged = nil
        core.onGuideChanged = nil
        cancelWork()
        modelsState.cancelAll()
        updates.timer?.invalidate()
        for job in updates.jobs.values { job.task?.cancel() }
        core.stopEngine()
        if active == nil { core.dispose() }
    }

    // MARK: shared helpers

    /// The investigation model path, when the file exists.
    var modelPath: String { core.setting("model") }
    var modelExists: Bool { let m = modelPath; return !m.isEmpty && FileManager.default.fileExists(atPath: m) }

    func requireModel() throws -> String {
        guard modelExists else { throw CoreError.message(str("common.chooseModelFirst")) }
        return modelPath
    }
}

/// A text value a dialog edits.
@MainActor
final class TextForm: ObservableObject {
    @Published var text: String
    init(_ text: String = "") { self.text = text }
}

struct AskTextView: View {
    var header: String
    @ObservedObject var form: TextForm
    var body: some View {
        Field(header: header, text: $form.text, minWidth: 360, autofocus: true)
    }
}
