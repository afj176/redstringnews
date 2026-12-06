// The activity bar and the drawer it opens (spec/ui.md §4.5; windows/RedString/ActivityTray.cs):
// every job that is running, waiting or just finished, each with its own stop, and the pieces of
// a job (one per source in a wire refresh) with theirs. Jobs in line (§4.7) live here too.
import AppKit
import RedStringUI
import SwiftUI

/// One line in the drawer, gathered from the live jobs on every redraw.
struct ActivityEntry: Identifiable {
    let key: String
    let title: String
    let meta: String
    let state: Step
    let share: Double?
    let stop: (() -> Void)?
    let parts: [Piece]
    var id: String { key }
}

/// A job asked for while another runs; it starts when that one ends (§4.7).
struct QueuedJob {
    let id: Int
    let title: String
    let run: @MainActor () async throws -> Void
}

/// What the activity bar and drawer show besides the live jobs themselves.
@MainActor
final class DrawerModel: ObservableObject {
    @Published var open = false
    /// Bumped whenever a job or piece changes, and every 400 ms while anything runs or waits.
    @Published var tick = 0
    /// Jobs waiting their turn, first in line first.
    var line: [QueuedJob] = []
    /// Finished jobs, newest first, at most 8.
    var finished: [ActivityEntry] = []
    var workPieces: Pieces?
    var workTitle = ""
    var workStart = Date()
    /// A job finished Failed since the drawer was last opened.
    var trouble = false
    /// When the last job finished with nothing left running (the green moment, 60 s).
    var doneAt: Date?
    var timer: Timer?
    private var ids = 0

    func nextId() -> Int {
        ids += 1
        return ids
    }

    func stopTimer() {
        timer?.invalidate()
        timer = nil
    }

    var green: Bool {
        guard let doneAt else { return false }
        return Date().timeIntervalSince(doneAt) <= 60
    }
}

enum ActivityText {
    /// `just started`, `{m} min`, `{h} h {m} min`.
    static func since(_ start: Date) -> String {
        let t = Date().timeIntervalSince(start)
        if t < 60 { return "just started" }
        if t < 3600 { return "\(Int(t / 60)) min" }
        return "\(Int(t / 3600)) h \(Int(t / 60) % 60) min"
    }

    /// en-US short time (`t`), e.g. `3:05 PM`.
    static let timeFormat: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "h:mm a"
        return f
    }()

    static func shortTime(_ date: Date) -> String { timeFormat.string(from: date) }

    /// A download's title in the bar, without `Download `.
    static func brief(_ title: String) -> String {
        title.hasPrefix("Download ") ? String(title.dropFirst(9)) : title
    }

    static func product(_ kind: String) -> String {
        kind == "app" ? "Red String News" : kind == "llama" ? "llama.cpp" : "audio.cpp"
    }
}

enum ActivityInk {
    static let run = Color(RGBA(hex: "#E8594F") ?? .missing)
    static let wait = Color(RGBA(hex: "#5E5140") ?? .missing)
    static let cancelBorder = Color(RGBA(hex: "#6A2A25") ?? .missing)
    static let dim = Color(RGBA(hex: "#080604") ?? .missing).opacity(140.0 / 255.0)

    /// A piece's block in a strip.
    static func block(_ s: Step) -> Color {
        switch s {
        case .done: return Th.green
        case .running: return run
        case .failed: return Th.amber
        case .stopped: return Th.raised
        case .waiting: return Th.edge
        }
    }

    /// The state word (Label, upper) and its colour.
    static func word(_ s: Step) -> (String, Color) {
        switch s {
        case .running: return ("Running", Th.red)
        case .waiting: return ("Waiting", Th.muted)
        case .done: return ("Done", Th.green)
        case .failed: return ("Needs a look", Th.amber)
        case .stopped: return ("Stopped", Th.muted)
        }
    }
}

// MARK: what is going on

extension AppModel {
    /// The drawer's entries in order: work job, test run, downloads, updates, jobs in line, finished.
    func gatherActivity() -> [ActivityEntry] {
        var all: [ActivityEntry] = []
        if working {
            let parts = drawer.workPieces?.all ?? []
            let share: Double? = parts.isEmpty ? nil : Double(parts.filter { !$0.live }.count) / Double(parts.count)
            all.append(ActivityEntry(key: "work", title: drawer.workTitle.isEmpty ? "Working" : drawer.workTitle,
                                     meta: live.status + " · " + ActivityText.since(drawer.workStart), state: .running,
                                     share: share, stop: { [weak self] in self?.cancelWork() }, parts: parts))
        }
        let m = modelsState
        if benchRunning {
            all.append(ActivityEntry(key: "bench", title: "Test run", meta: "Writing a reply with the model in use", state: .running,
                                     share: nil, stop: { m.bench?.cancel() }, parts: []))
        }
        for t in m.transfers where t.running || t.waiting {
            // Running: pause it. In line: drop it.
            let stop: () -> Void
            if t.running {
                stop = { t.task?.cancel() }
            } else {
                stop = { [weak self] in self?.dropWaiting(t) }
            }
            all.append(ActivityEntry(key: "dl:\(t.repo)/\(t.weight.name)", title: "Download " + core.modelName(t.weight.name),
                                     meta: t.note, state: t.running ? .running : .waiting,
                                     share: t.running && t.total > 0 ? Double(t.done) / Double(t.total) : nil,
                                     stop: stop, parts: []))
        }
        for kind in UpdatesState.kinds {
            guard let job = updates.jobs[kind] else { continue }
            let bytes = job.phase.isEmpty && job.done >= 0 && job.total > 0
            all.append(ActivityEntry(key: "up:" + kind, title: "Update " + ActivityText.product(kind),
                                     meta: !job.phase.isEmpty ? job.phase : bytes ? "\(Fmt.bytes(job.done)) of \(Fmt.bytes(job.total))" : "Starting",
                                     state: .running, share: bytes ? Double(job.done) / Double(job.total) : nil,
                                     stop: { job.task?.cancel() }, parts: []))
        }
        for q in drawer.line {
            let id = q.id
            all.append(ActivityEntry(key: "q:\(id)", title: q.title.isEmpty ? "Next job" : q.title,
                                     meta: "Starts when the job before it ends", state: .waiting, share: nil,
                                     stop: { [weak self] in self?.unqueue(id) }, parts: []))
        }
        all.append(contentsOf: drawer.finished)
        return all
    }

    /// Something long started, ended or moved: redraw the bar (and the drawer when open).
    func activityChanged() { drawActivity() }

    /// Redraws the bar and drawer; keeps the 400 ms refresh going while anything runs or waits,
    /// or the drawer is open.
    func drawActivity() {
        guard !closing else { return }
        let all = gatherActivity()
        let live = all.contains { $0.state == .running || $0.state == .waiting }
        if live || drawer.open {
            if drawer.timer == nil {
                drawer.timer = Timer.scheduledTimer(withTimeInterval: 0.4, repeats: true) { [weak self] _ in
                    Task { @MainActor in self?.drawActivity() }
                }
            }
        } else {
            drawer.stopTimer()
        }
        if let d = drawer.doneAt, Date().timeIntervalSince(d) > 60 { drawer.doneAt = nil }
        drawer.tick &+= 1
    }

    /// Adds a finished job (newest first, at most 8).
    func remember(_ title: String, _ note: String, _ state: Step, _ parts: [Piece] = []) {
        guard !closing else { return }
        drawer.finished.insert(ActivityEntry(key: "f:\(drawer.nextId())", title: title,
                                             meta: "\(note) · \(ActivityText.shortTime(Date()))", state: state,
                                             share: nil, stop: nil, parts: parts), at: 0)
        if drawer.finished.count > 8 { drawer.finished.removeLast() }
        if state == .failed && !drawer.open { drawer.trouble = true }
        let live = working || benchRunning || !drawer.line.isEmpty || modelsState.transfers.contains { $0.running }
            || !updates.jobs.isEmpty
        if !live && !drawer.trouble {
            drawer.doneAt = Date()
            // The green moment ends after 60 s even with nothing else to redraw.
            DispatchQueue.main.asyncAfter(deadline: .now() + 60.5) { [weak self] in self?.drawActivity() }
        }
        drawActivity()
    }

    /// Starts the next job in line once nothing else holds the engine.
    func nextJob() {
        guard !closing, !working, !benchRunning, !drawer.line.isEmpty else { return }
        let q = drawer.line.removeFirst()
        startWork(q.title, q.run)
    }

    /// Takes a job out of line: it never runs.
    func unqueue(_ id: Int) {
        drawer.line.removeAll { $0.id == id }
        nextJob()
        drawActivity()
    }

    /// A download waiting behind another is dropped from the queue.
    func dropWaiting(_ t: Transfer) {
        t.dropped = true
        modelsState.transfers.removeAll { $0 === t }
        refreshLive()
        drawActivity()
    }

    /// Cancel all: takes everything out of line, cancels the work job, the test run, every
    /// download (in line too) and every running update.
    func cancelEverything() {
        drawer.line.removeAll()
        if working { cancelWork() }
        modelsState.bench?.cancel()
        for t in modelsState.transfers {
            if t.waiting { dropWaiting(t) } else { t.task?.cancel() }
        }
        for job in updates.jobs.values { job.task?.cancel() }
        drawActivity()
    }

    func clearFinished() {
        drawer.finished.removeAll()
        drawActivity()
    }

    /// Opens or closes the drawer: slides over 180 ms, or at once with Reduce Motion on.
    func setDrawer(_ open: Bool) {
        guard open != drawer.open else { return }
        if open {
            drawer.trouble = false
            drawer.doneAt = nil
        }
        let still = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        let curve: Animation? = still ? nil
            : open ? .timingCurve(0.33, 1, 0.68, 1, duration: 0.18) : .timingCurve(0.32, 0, 0.67, 0, duration: 0.18)
        withAnimation(curve) { drawer.open = open }
        drawActivity()
    }
}

// MARK: the bar (§4.5.1)

struct ActivityBar: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var drawer: DrawerModel
    @ObservedObject var live: LiveModel
    var toggleFocus: FocusState<Bool>.Binding

    var body: some View {
        let _ = drawer.tick
        let all = app.gatherActivity()
        let running = all.filter { $0.state == .running }
        let waiting = all.filter { $0.state == .waiting }.count
        let failed = running.reduce(0) { n, e in n + e.parts.filter { $0.state == .failed }.count }
        let anyLive = !running.isEmpty || waiting > 0
        let green = drawer.green
        let line: Color = drawer.trouble || failed > 0 ? Th.amber : green && !anyLive ? Th.green : Th.clear
        let more = running.count > 3 ? "+\(running.count - 3) more · " : ""
        let queued = waiting > 0 ? "+\(waiting) waiting · " : ""
        let text = running.isEmpty ? live.status : more + queued + live.status
        HStack(spacing: 8) {
            Button { app.setDrawer(!drawer.open) } label: {
                HStack(spacing: 12) {
                    HStack(spacing: 14) {
                        Glyph(drawer.open ? .chevronDown : .chevronUp, 11, Th.soft)
                        ForEach(running.prefix(3)) { e in
                            HStack(spacing: 7) {
                                Text(verbatim: ActivityText.brief(e.title)).font(Fonts.ui(12)).foregroundColor(Th.soft)
                                    .lineLimit(1).truncationMode(.tail).winLine(12)
                                    .frame(maxWidth: 160, alignment: .leading)
                                ActivityStrip(entry: e)
                            }
                        }
                        if running.isEmpty {
                            if green {
                                Glyph(.check, 12, Th.green)
                            } else if waiting > 0 {
                                Glyph(.clock, 12, Th.muted)
                            } else {
                                Dot(ActivityInk.wait, 7)
                            }
                        }
                        if failed > 0 || drawer.trouble {
                            HStack(spacing: 4) {
                                Glyph(.warning, 12, Th.amber)
                                Text(verbatim: failed > 0 ? "\(failed)" : "").font(Fonts.ui(12)).foregroundColor(Th.amber)
                            }
                        }
                    }
                    .layoutPriority(1)
                    Text(verbatim: text).font(Fonts.ui(12.5)).foregroundColor(running.isEmpty && !green ? Th.muted : Th.soft)
                        .lineLimit(1).truncationMode(.tail).winLine(12.5)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(EdgeInsets(top: 4, leading: 8, bottom: 4, trailing: 8))
                .frame(maxWidth: .infinity, minHeight: 30, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(FlatStyle())
            .focused(toggleFocus)
            .accessibilityLabel((drawer.open ? "Hide activity: " : "Show activity: ") + live.status)
            if anyLive {
                Button("Cancel all") { app.cancelEverything() }
                    .buttonStyle(CancelAllStyle())
                    .accessibilityLabel("Cancel all")
            }
        }
        .padding(EdgeInsets(top: 3, leading: 8, bottom: 3, trailing: 12))
        .frame(minHeight: 36)
        .background(Th.chrome)
        .overlay(alignment: .top) { Rectangle().fill(Th.edge).frame(height: 1) }
        .overlay(alignment: .top) { Rectangle().fill(line).frame(height: 2) }
    }
}

/// A small progress strip: one block per piece, or a done/left share, or a spinner (110 × 10).
struct ActivityStrip: View {
    var entry: ActivityEntry

    var body: some View {
        let blocks = ActivityStrip.blocks(entry)
        if blocks.isEmpty {
            Ring(size: 12)
        } else {
            let room = 110 - CGFloat(blocks.count - 1) * 2
            let sum = blocks.reduce(CGFloat(0)) { $0 + $1.weight }
            HStack(spacing: 2) {
                ForEach(Array(blocks.enumerated()), id: \.offset) { _, b in
                    RoundedRectangle(cornerRadius: 2).fill(b.color).frame(width: max(0, room * b.weight / sum), height: 10)
                }
            }
            .frame(width: 110, height: 10, alignment: .leading)
        }
    }

    static func blocks(_ e: ActivityEntry) -> [(weight: CGFloat, color: Color)] {
        var out: [(weight: CGFloat, color: Color)] = []
        func add(_ w: CGFloat, _ c: Color) { if w > 0 { out.append((w, c)) } }
        let states = e.parts.map(\.state)
        if !states.isEmpty && states.count <= 40 {
            for s in states { add(1, ActivityInk.block(s)) }
        } else if states.count > 40 {
            for s in [Step.done, .failed, .running, .stopped, .waiting] {
                add(CGFloat(states.filter { $0 == s }.count), ActivityInk.block(s))
            }
        } else if let share = e.share {
            add(CGFloat(share), Th.green)
            add(CGFloat(1 - share), Th.edge)
        }
        return out
    }
}

/// The toggle: flat, transparent at rest, `surface` on hover and press, no border.
struct FlatStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { FlatBody(configuration: configuration) }
}

struct FlatBody: View {
    let configuration: ButtonStyleConfiguration
    @State var hover = false
    var body: some View {
        configuration.label
            .background(RoundedRectangle(cornerRadius: 4).fill(configuration.isPressed || hover ? Th.surface : Th.clear))
            .onHover { hover = $0 }
    }
}

/// Cancel all: red text, `#6A2A25` border (hover `red`), padding [10, 2, 10, 3].
struct CancelAllStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { CancelAllBody(configuration: configuration) }
}

struct CancelAllBody: View {
    let configuration: ButtonStyleConfiguration
    @State var hover = false
    var body: some View {
        let pal = Palettes.normal
        let s = configuration.isPressed ? pal.pressed : hover ? pal.hover : pal.rest
        return configuration.label
            .font(Fonts.ui(14))
            .foregroundColor(Th.red)
            .lineLimit(1)
            .winLine(14)
            .padding(EdgeInsets(top: 2, leading: 10, bottom: 3, trailing: 10))
            .padding(1)
            .background(RoundedRectangle(cornerRadius: 4).fill(Color(s.bg)))
            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(hover ? Th.red : ActivityInk.cancelBorder, lineWidth: 1))
            .contentShape(Rectangle())
            .onHover { hover = $0 }
    }
}

// MARK: the drawer (§4.5.2)

/// The dim and the drawer over the body row, aligned to its bottom, directly above the bar.
struct DrawerLayer: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var drawer: DrawerModel
    @ObservedObject var live: LiveModel
    var height: CGFloat
    var toggleFocus: FocusState<Bool>.Binding

    var body: some View {
        ZStack(alignment: .bottom) {
            if drawer.open {
                ActivityInk.dim
                    .contentShape(Rectangle())
                    .onTapGesture { app.setDrawer(false) }
                    .transition(.opacity)
                    .zIndex(1)
                    .accessibilityHidden(true)
                ActivityDrawer(drawer: drawer, live: live, height: height, toggleFocus: toggleFocus)
                    .transition(.move(edge: .bottom))
                    .zIndex(2)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
    }
}

struct ActivityDrawer: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var drawer: DrawerModel
    @ObservedObject var live: LiveModel
    /// min(460, 62% of the body height).
    var height: CGFloat
    var toggleFocus: FocusState<Bool>.Binding

    var body: some View {
        let _ = drawer.tick
        let all = app.gatherActivity()
        let running = all.filter { $0.state == .running }
        let waiting = all.filter { $0.state == .waiting }.count
        let failed = running.reduce(0) { n, e in n + e.parts.filter { $0.state == .failed }.count }
        let parts = [running.isEmpty ? "" : "\(running.count) running", waiting > 0 ? "\(waiting) waiting" : "",
                     failed > 0 ? "\(failed) need a look" : ""].filter { !$0.isEmpty }
        let summary = running.isEmpty && waiting == 0 ? "Nothing running" : parts.joined(separator: " · ")
        VStack(spacing: 0) {
            Split(gap: 12) {
                Row(12) {
                    Lbl("Activity")
                    Text(verbatim: summary).font(Fonts.ui(13)).foregroundColor(Th.soft).lineLimit(1).winLine(13)
                }
            } right: {
                if !drawer.finished.isEmpty {
                    Act("Clear finished") { app.clearFinished() }
                }
            }
            .padding(EdgeInsets(top: 12, leading: 20, bottom: 10, trailing: 16))
            .overlay(alignment: .bottom) { Rectangle().fill(Th.edge).frame(height: 1) }
            ScrollView(.vertical) {
                VStack(alignment: .leading, spacing: 0) {
                    if all.isEmpty {
                        Txt("Nothing is running. Refreshes, downloads, updates and investigations show here while they work.", 13.5, Th.muted)
                            .padding(.vertical, 18)
                    } else {
                        ForEach(all) { e in JobRow(entry: e) }
                    }
                }
                .padding(EdgeInsets(top: 0, leading: 20, bottom: 12, trailing: 20))
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: .infinity)
        }
        // A fixed height (§4.5.2): a scroller sized to its content can loop as its bar comes and goes.
        .frame(maxWidth: .infinity)
        .frame(height: height)
        .background(Th.chrome)
        .overlay(alignment: .top) { Rectangle().fill(Th.edge).frame(height: 1) }
        .onExitCommand {
            app.setDrawer(false)
            toggleFocus.wrappedValue = true
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Activity")
    }
}

/// A state's icon: progress ring while running, else its glyph in its colour.
struct StepIcon: View {
    var state: Step
    var size: CGFloat
    var body: some View {
        switch state {
        case .running: Ring(size: size)
        case .waiting: Glyph(.clock, size - 1, Th.muted)
        case .done: Glyph(.check, size - 1, Th.green)
        case .failed: Glyph(.warning, size - 1, Th.amber)
        case .stopped: Glyph(.stop, size - 1, Th.muted)
        }
    }
}

/// Stop {what}: an X, transparent, `raised` with an `edge` border on hover.
struct StopButton: View {
    var what: String
    var size: CGFloat = 11
    var action: () -> Void
    @State var hover = false

    var body: some View {
        Button(action: action) {
            Image(systemName: Icon.cancel.name).font(.system(size: size)).foregroundColor(hover ? Th.ink : Th.muted)
                .padding(7)
                .frame(minWidth: 30, minHeight: 28)
                .background(RoundedRectangle(cornerRadius: 4).fill(hover ? Th.raised : Th.clear))
                .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(hover ? Th.edge : Th.clear, lineWidth: 1))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help("Stop " + what)
        .accessibilityLabel("Stop " + what)
    }
}

struct JobRow: View {
    var entry: ActivityEntry

    var body: some View {
        let e = entry
        let quiet = e.state == .done || e.state == .stopped
        let word = ActivityInk.word(e.state)
        let parts = e.state == .running ? e.parts : e.parts.filter { $0.state == .failed }
        let stoppable = e.state == .running || e.state == .waiting
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                StepIcon(state: e.state, size: 16).frame(width: 20)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: e.title).font(Fonts.ui(14, .semibold)).foregroundColor(quiet ? Th.muted : Th.ink)
                        .lineLimit(1).truncationMode(.tail).winLine(14)
                    Text(verbatim: e.meta).font(Fonts.ui(12.5)).foregroundColor(Th.muted)
                        .lineLimit(1).truncationMode(.tail).winLine(12.5)
                    if e.state == .running, let share = e.share {
                        ProgressBar(value: share, accessibleName: e.title)
                            .frame(maxWidth: 420)
                            .padding(.top, 6)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Lbl(word.0, word.1, 10.5).fixedSize()
                Group {
                    if stoppable, let stop = e.stop {
                        StopButton(what: e.title, action: stop)
                    } else {
                        Color.clear.frame(width: 1, height: 1)
                    }
                }
                .frame(width: 32)
            }
            if !parts.isEmpty {
                PiecesGrid(parts: parts)
            }
        }
        .padding(.vertical, 10)
        .overlay(alignment: .bottom) { Rectangle().fill(Th.raised).frame(height: 1) }
    }
}

/// The pieces below a job row: two equal columns, rows 32 high, filled left to right.
struct PiecesGrid: View {
    var parts: [Piece]

    var body: some View {
        let rows = stride(from: 0, to: parts.count, by: 2).map { Array(parts[$0 ..< min($0 + 2, parts.count)]) }
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(rows.enumerated()), id: \.offset) { _, pair in
                HStack(spacing: 28) {
                    PieceCell(piece: pair[0]).frame(maxWidth: .infinity, alignment: .leading)
                    if pair.count > 1 {
                        PieceCell(piece: pair[1]).frame(maxWidth: .infinity, alignment: .leading)
                    } else {
                        Color.clear.frame(maxWidth: .infinity, maxHeight: 1)
                    }
                }
                .frame(height: 32)
            }
        }
        .padding(.leading, 14)
        .overlay(alignment: .leading) { Rectangle().fill(Th.edge).frame(width: 1) }
        .padding(.leading, 32)
    }
}

struct PieceCell: View {
    @EnvironmentObject var app: AppModel
    var piece: Piece

    var body: some View {
        let p = piece
        let state = p.state
        let quiet = state == .done || state == .stopped
        HStack(spacing: 10) {
            StepIcon(state: state, size: 13).frame(width: 14)
            Text(verbatim: p.name).font(Fonts.ui(13)).foregroundColor(quiet ? Th.muted : Th.ink)
                .lineLimit(1).truncationMode(.tail).winLine(13)
                .frame(maxWidth: 220, alignment: .leading)
                .layoutPriority(1)
            Text(verbatim: p.note).font(Fonts.ui(12)).foregroundColor(Th.muted)
                .lineLimit(1).truncationMode(.tail).winLine(12)
                .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 4) {
                if p.canRetry {
                    Button {
                        p.retry()
                        app.drawActivity()
                    } label: {
                        Text(verbatim: "Retry").font(Fonts.ui(13)).foregroundColor(Th.red)
                            .padding(EdgeInsets(top: 2, leading: 6, bottom: 2, trailing: 6))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Retry " + p.name)
                }
                if p.live {
                    StopButton(what: p.name, size: 10) {
                        p.stop()
                        app.drawActivity()
                    }
                }
            }
            .fixedSize()
        }
    }
}
