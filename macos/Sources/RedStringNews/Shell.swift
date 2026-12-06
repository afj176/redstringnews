// Window and shell (spec/ui.md §4): title area, sidebar, workspace, activity bar, toasts, lock
// overlay and dialogs.
import AppKit
import RedStringUI
import SwiftUI

struct RootView: View {
    @EnvironmentObject var app: AppModel
    /// The activity bar's toggle: Escape in the drawer puts focus back on it.
    @FocusState private var activityToggle: Bool

    var body: some View {
        // Full screen for the board (§9.2): the title bar, the sidebar and the activity bar are hidden.
        let full = app.boardFull
        return GeometryReader { geo in
            VStack(spacing: 0) {
                if !full { TitleBar() }
                ZStack {
                    VStack(spacing: 0) {
                        GeometryReader { area in
                            ZStack(alignment: .bottom) {
                                HStack(spacing: 0) {
                                    if !full { Sidebar() }
                                    Workspace()
                                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                                        .opacity(app.locked ? 0 : 1)
                                        .accessibilityHidden(app.locked)
                                }
                                // The activity drawer lies over the body row (sidebar and workspace).
                                if !full {
                                    DrawerLayer(drawer: app.drawer, live: app.live, height: min(460, area.size.height * 0.62),
                                                toggleFocus: $activityToggle)
                                        .accessibilityHidden(app.locked)
                                }
                            }
                            .clipped()
                            // Toasts stay above the drawer, over the workspace's top-right corner.
                            .overlay(alignment: .topTrailing) {
                                ToastView(toasts: app.toasts)
                                    .opacity(app.locked ? 0 : 1)
                                    .accessibilityHidden(app.locked)
                            }
                        }
                        if !full { ActivityBar(drawer: app.drawer, live: app.live, toggleFocus: $activityToggle) }
                    }
                    if app.locked { LockOverlay() }
                }
            }
            .onAppear { updateCompact(geo.size.width) }
            .onChange(of: geo.size.width) { _, w in updateCompact(w) }
        }
        .background(Th.bg)
        .overlay { DialogLayer(dialogs: app.dialogs) }
        .ignoresSafeArea()
        .preferredColorScheme(.dark)
        .environment(\.colorScheme, .dark)
    }

    func updateCompact(_ w: CGFloat) {
        let c = Layouts.railCompact(windowWidth: Double(w))
        if c != app.railCompact { app.railCompact = c }
    }
}

// MARK: title bar (§4.2)

struct TitleBar: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        HStack(spacing: 0) {
            HStack(spacing: 12) {
                PulseDot()
                Display(str("app.title"), 19, tracking: 0.09).fixedSize().padding(.top, 7)
            }
            Spacer(minLength: 12)
            Lbl(app.titleDate).fixedSize()
        }
        .padding(.leading, 80)
        .padding(.trailing, 20)
        .frame(height: 44)
        .frame(maxWidth: .infinity)
        .background(Th.c("color.titleBar.background"))
        .overlay(alignment: .bottom) { Rectangle().fill(Th.c("color.titleBar.bottomBorder")).frame(height: 1) }
        .overlay { WindowDragArea() }
    }
}

struct PulseDot: View {
    @State private var dim = false
    var body: some View {
        Dot(Th.yarn, 10)
            .opacity(dim ? 0.35 : 1)
            .onAppear {
                guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return }
                withAnimation(.linear(duration: 1.2).repeatForever(autoreverses: true)) { dim = true }
            }
    }
}

/// The whole title strip drags the window; a double click zooms it.
struct WindowDragArea: NSViewRepresentable {
    final class DragView: NSView {
        override func mouseDown(with event: NSEvent) {
            if event.clickCount == 2 { window?.performZoom(nil); return }
            window?.performDrag(with: event)
        }
        override var mouseDownCanMoveWindow: Bool { true }
    }
    func makeNSView(context: Context) -> NSView { DragView() }
    func updateNSView(_ nsView: NSView, context: Context) {}
}

// MARK: sidebar (§4.3)

struct Sidebar: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let _ = app.version
        let cases = app.core.cases()
        VStack(spacing: 0) {
            ScrollView(.vertical, showsIndicators: false) {
                VStack(spacing: 2) {
                    ForEach(Section.rail) { s in
                        RailItem(section: s, chosen: app.section == s, compact: app.railCompact, count: count(s, cases)) { app.go(s) }
                    }
                    GuideTile(compact: app.railCompact)
                }
            }
            UpdatesTile(updates: app.updates, compact: app.railCompact)
            EngineCard(live: app.live)
        }
        .padding(EdgeInsets(top: 14, leading: 10, bottom: 12, trailing: 10))
        .frame(width: CGFloat(Layouts.railWidth(windowWidth: app.railCompact ? 0 : 2000)))
        .frame(maxHeight: .infinity)
        .background(Th.chrome)
        .overlay(alignment: .trailing) { Rectangle().fill(Th.edge).frame(width: 1) }
    }

    func count(_ s: Section, _ cases: [CaseFile]) -> Int {
        switch s {
        case .cases: return cases.filter { $0.status == "Review" }.count
        case .archive: return cases.filter { $0.status == "Published" }.count
        case .models: return app.modelsState.runningCount
        default: return 0
        }
    }
}

struct RailItem: View {
    var section: Section
    var chosen: Bool
    var compact: Bool
    var count: Int
    var action: () -> Void
    var body: some View {
        Tile(section.title,
             colors: chosen ? TileColors(rest: Th.selectedBg, hover: Th.selectedHover, border: Th.selectedBorder)
                 : TileColors(rest: Th.clear, hover: Th.surface, border: Th.clear),
             padding: EdgeInsets(top: 9, leading: 12, bottom: 9, trailing: 10),
             action: action) {
            Split(gap: 4) {
                HStack(spacing: 12) {
                    Glyph(section.icon, 17, chosen ? Th.red : Th.muted).frame(width: 20, height: 20)
                    if !compact {
                        Text(verbatim: section.title).font(Fonts.ui(14, chosen ? .semibold : .regular))
                            .foregroundColor(chosen ? Th.ink : Th.soft).lineLimit(1).winLine(14)
                    }
                }
            } right: {
                if count > 0 && !compact { Chip("\(count)", chosen ? Th.red : Th.muted, filled: chosen) }
            }
        }
        .help(compact ? section.title : "")
    }
}

struct EngineCard: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var live: LiveModel
    var body: some View {
        let _ = live.tick
        let model = app.modelPath
        let exists = app.modelExists
        let state = app.core.engineState
        let (dot, word): (Color, String) = state == .ready ? (Th.green, str("shell.engine.state.loaded"))
            : state == .loading ? (Th.amber, str("shell.engine.state.loading"))
            : !exists ? (Th.red, str("shell.engine.state.noModel"))
            : (Th.muted, str("shell.engine.state.standby"))
        let title = exists ? app.core.modelName(model) : str("shell.engine.chooseModel")
        let line = Fmt.upper(str("shell.engine.stateLine", ["state": word, "backend": Texts.backendLabel(app.core.backend)]))
        return Tile(str("shell.engine.accessibleName", ["title": title, "state": word]),
                    padding: EdgeInsets(top: 10, leading: 11, bottom: 10, trailing: 8),
                    action: { app.go(.models) }) {
            HStack(spacing: 10) {
                Dot(dot)
                if !app.railCompact {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: title).font(Fonts.ui(12.5)).foregroundColor(Th.ink).lineLimit(1).truncationMode(.tail)
                            .frame(maxWidth: 144, alignment: .leading)
                        Lbl(line).lineLimit(1).frame(maxWidth: 144, alignment: .leading)
                    }
                }
            }
        }
        .help(title)
    }
}

// MARK: workspace (§4.4)

struct Workspace: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let _ = app.version
        Group {
            switch app.section {
            case .desk: DeskPage()
            case .wire: WirePage()
            case .memory: MemoryPage()
            case .cases: CasesPage(archive: false)
            case .archive: CasesPage(archive: true)
            case .models: ModelsPage(state: app.modelsState)
            case .log: LogPage()
            case .updates: UpdatesPage(updates: app.updates)
            case .guide: GuidePage()
            }
        }
    }
}

// MARK: activity bar and drawer (§4.5): ActivityTray.swift

// MARK: toasts (§4.6)

struct ToastView: View {
    @ObservedObject var toasts: ToastModel
    var body: some View {
        if let t = toasts.current {
            let sev = severityKey(t.severity)
            HStack(alignment: .top, spacing: 12) {
                Image(systemName: icon(t.severity)).font(.system(size: 16))
                    .foregroundColor(Th.c("components.infoBar.severity.\(sev).icon"))
                    .padding(.top, 2)
                VStack(alignment: .leading, spacing: 8) {
                    VStack(alignment: .leading, spacing: 2) {
                        Txt(t.title, 14, Th.ink, weight: .semibold)
                        Txt(t.message, 14, Th.ink).selectable()
                    }
                    if let a = t.action {
                        Act(a.title) { a.run() }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Button { toasts.close() } label: {
                    Image(systemName: Icon.cancel.name).font(.system(size: 12)).foregroundColor(Th.ink).frame(width: 28, height: 28)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(str("common.close"))
            }
            .padding(EdgeInsets(top: 12, leading: 14, bottom: 12, trailing: 8))
            .background(RoundedRectangle(cornerRadius: 4).fill(Th.c("components.infoBar.severity.\(sev).bg")))
            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Color.black.opacity(0.1), lineWidth: 1))
            .frame(maxWidth: 480)
            .fixedSize(horizontal: false, vertical: true)
            .padding(20)
            .id(t.id)
        }
    }

    func severityKey(_ s: Severity) -> String {
        switch s {
        case .informational: return "informational"
        case .success: return "success"
        case .warning: return "warning"
        case .error: return "error"
        }
    }

    func icon(_ s: Severity) -> String {
        switch s {
        case .informational: return "info.circle.fill"
        case .success: return "checkmark.circle.fill"
        case .warning: return "exclamationmark.circle.fill"
        case .error: return "xmark.circle.fill"
        }
    }
}

// MARK: lock overlay (§4.9)

struct LockOverlay: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        VStack(spacing: 14) {
            Glyph(.lock, 40, Th.red)
            Display(str("lock.title"), 40).multilineTextAlignment(.center)
            Text(verbatim: str("lock.note")).font(Fonts.ui(14)).foregroundColor(Th.muted).multilineTextAlignment(.center)
            Act(str("lock.unlock"), icon: .unlock, primary: true) { Task { await app.unlock() } }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Th.bg)
    }
}

// MARK: dialogs (§4.8)

struct DialogLayer: View {
    @ObservedObject var dialogs: DialogModel
    var body: some View {
        ZStack {
            ForEach(dialogs.stack) { box in
                ZStack {
                    Th.c("components.dialog.smoke").ignoresSafeArea()
                    DialogView(box: box, dialogs: dialogs)
                }
            }
        }
    }
}

struct DialogView: View {
    @ObservedObject var box: DialogBox
    var dialogs: DialogModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 12) {
                Text(verbatim: box.title).font(Fonts.ui(20, .semibold)).foregroundColor(Th.c("components.dialog.title.color"))
                    .fixedSize(horizontal: false, vertical: true)
                if let h = box.scrollMaxHeight {
                    ScrollView(.vertical) { box.content.frame(maxWidth: .infinity, alignment: .leading) }
                        .frame(maxHeight: h)
                        .fixedSize(horizontal: false, vertical: true)
                } else {
                    box.content
                }
            }
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Th.c("components.dialog.contentBg"))
            Rectangle().fill(Th.c("components.dialog.separator")).frame(height: 1)
            HStack(spacing: 8) {
                if let p = box.primaryTitle ?? box.primary {
                    Button(p) { primary() }
                        .buttonStyle(RButtonStyle(kind: box.defaultIsPrimary ? .accent : .normal, fill: true))
                        .disabled(!box.primaryEnabled)
                        .modifier(DefaultKey(on: box.defaultIsPrimary))
                }
                if !box.close.isEmpty {
                    Button(box.close) { dialogs.finish(box, false) }
                        .buttonStyle(RButtonStyle(kind: box.defaultIsPrimary ? .normal : .accent, fill: true))
                        .keyboardShortcut(.cancelAction)
                        .background {
                            // Enter on a confirmation is the safe choice (Keep).
                            if !box.defaultIsPrimary {
                                Button("") { dialogs.finish(box, false) }.keyboardShortcut(.defaultAction).opacity(0).frame(width: 0, height: 0)
                            }
                        }
                }
            }
            .padding(24)
            .background(Th.c("components.dialog.bg"))
        }
        .frame(minWidth: box.minWidth, maxWidth: box.maxWidth)
        .fixedSize(horizontal: true, vertical: false)
        .background(RoundedRectangle(cornerRadius: 8).fill(Th.c("components.dialog.bg")))
        .clipShape(RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Th.c("components.dialog.border"), lineWidth: 1))
        .shadow(color: Th.c("shadow.dialog"), radius: 32, x: 0, y: 32)
        .padding(40)
    }

    func primary() {
        if let run = box.onPrimary, !run() { return }
        dialogs.finish(box, true)
    }
}

struct DefaultKey: ViewModifier {
    var on: Bool
    func body(content: Content) -> some View {
        if on { content.keyboardShortcut(.defaultAction) } else { content }
    }
}
