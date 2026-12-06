// The case board (spec/ui.md §9.2–9.7): cork, papers, sagging red yarn, pins, drag, zoom and keyboard.
import AppKit
import RedStringUI
import SwiftUI

@MainActor
final class BoardModel: ObservableObject {
    @Published var plan: BoardPlan?
    @Published var zoom: Double = 1
    @Published var hot: Int?
    @Published var dragging: Int?
    @Published var filter = 0
    var z: [Int: Double] = [:]
    var nextZ: Double = 10
    var dragStart: (x: Double, y: Double) = (0, 0)
    var caseId: Int64 = 0
    var fitted = false
    /// The board alone fills the screen (§9.2): Fit and Cover reach 1.6.
    var full = false
    var viewer: CGSize = .zero
    var viewerFrame: CGRect = .zero
    private var monitor: Any?

    func build(_ app: AppModel, _ file: CaseFile) {
        let core = app.core
        if caseId != file.id {
            caseId = file.id
            fitted = false
            z = [:]
            nextZ = 10
            filter = 0
        }
        var p = BoardPlan(file: file, article: app.sourceArticle, exhibits: core.exhibits(), figures: core.figures(file.id),
                          leads: core.boardLeads(file.id), nameKey: core.nameKey)
        if viewer.width > 0 { p.cover(viewerWidth: Double(viewer.width), viewerHeight: Double(viewer.height), full: full) }
        plan = p
    }

    func setZoom(_ v: Double) { zoom = BoardPlan.clamp(v, BoardPlan.minZoom, BoardPlan.maxZoom) }

    func fit() { zoom = BoardPlan.fitZoom(viewerWidth: Double(viewer.width), full: full) }

    func cover() {
        guard var p = plan, viewer.width > 0 else { return }
        p.cover(viewerWidth: Double(viewer.width), viewerHeight: Double(viewer.height), full: full)
        plan = p
    }

    /// Strings touching the hot node glow; others dim.
    func touches(_ s: BoardString) -> Bool { hot.map { s.from == $0 || s.to == $0 } ?? false }

    /// Ctrl+wheel (or ⌘+wheel) over the board zooms.
    func installWheel() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak self] e in
            MainActor.assumeIsolated {
                guard let self, e.modifierFlags.contains(.control) || e.modifierFlags.contains(.command),
                      let content = e.window?.contentView else { return e }
                let p = CGPoint(x: e.locationInWindow.x, y: content.bounds.height - e.locationInWindow.y)
                guard self.viewerFrame.contains(p) else { return e }
                let d = e.scrollingDeltaY
                if d == 0 { return nil }
                self.setZoom(self.zoom + (e.hasPreciseScrollingDeltas ? Double(d) * 0.005 : (d > 0 ? 0.1 : -0.1)))
                return nil
            }
        }
    }

    func removeWheel() {
        if let m = monitor { NSEvent.removeMonitor(m) }
        monitor = nil
    }
}

struct BoardView: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    /// The board alone fills the screen (§9.2).
    var full = false
    /// Enters and leaves full screen; nil on the Archive, where there is no such button.
    var setFull: ((Bool) -> Void)? = nil
    @StateObject private var board = BoardModel()
    @FocusState private var focus: Int?
    @State private var pinchBase: Double?

    var body: some View {
        let pp = Th.paper
        return GeometryReader { g in
            ScrollViewReader { proxy in
                ScrollView([.horizontal, .vertical]) {
                    if let plan = board.plan {
                        canvas(plan)
                            .frame(width: BoardPlan.wide, height: plan.canvasHeight, alignment: .topLeading)
                            .scaleEffect(board.zoom, anchor: .topLeading)
                            .frame(width: BoardPlan.wide * board.zoom, height: plan.canvasHeight * board.zoom, alignment: .topLeading)
                            .id("board-origin")
                    }
                }
                .background(Color(pp.viewerBg))
                .simultaneousGesture(
                    MagnifyGesture()
                        .onChanged { v in
                            if pinchBase == nil { pinchBase = board.zoom }
                            board.setZoom((pinchBase ?? 1) * v.magnification)
                        }
                        .onEnded { _ in pinchBase = nil }
                )
                .onAppear {
                    board.full = full
                    board.viewer = g.size
                    board.viewerFrame = g.frame(in: .global)
                    board.build(app, file)
                    board.installWheel()
                    if !board.fitted && g.size.width > 0 {
                        board.fitted = true
                        board.fit()
                        DispatchQueue.main.async { proxy.scrollTo("board-origin", anchor: .topLeading) }
                    }
                }
                .onDisappear { board.removeWheel() }
                .onChange(of: g.size) { _, s in
                    board.viewer = s
                    board.viewerFrame = g.frame(in: .global)
                    if !board.fitted && s.width > 0 {
                        board.fitted = true
                        board.fit()
                        proxy.scrollTo("board-origin", anchor: .topLeading)
                    }
                    board.cover()
                }
                .onChange(of: app.version) { _, _ in
                    if let fresh = app.core.caseFile(file.id) { board.build(app, fresh) }
                }
                .onChange(of: file.id) { _, _ in board.build(app, file) }
                // The window has finished entering or leaving full screen: Fit again at its new size.
                .onChange(of: app.boardRefit) { _, _ in
                    DispatchQueue.main.async {
                        guard board.viewer.width > 0 else { return }
                        board.fit()
                        board.cover()
                        proxy.scrollTo("board-origin", anchor: .topLeading)
                    }
                }
                .overlay(alignment: .bottomTrailing) { toolbar(proxy).padding(14) }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 3))
        .padding(6)
        .background(RoundedRectangle(cornerRadius: 8).fill(Color(pp.frame)))
    }

    // MARK: toolbar (§9.2)

    func toolbar(_ proxy: ScrollViewProxy) -> some View {
        let filters = [str("board.filter.everything"), str("board.filter.claims"), str("board.filter.clippings"),
                       str("board.filter.exhibits"), str("board.filter.people"), str("board.filter.placesThings")]
        return Row(6) {
            Act(str("board.addSubject"), icon: .add) { Task { await app.addSubject(file.id) } }
                .accessibilityLabel(str("board.addSubject.accessibleName"))
            Combo(items: filters, selected: board.filter, minWidth: 120, accessibleName: str("board.filter.accessibleName")) { i in
                board.filter = i
            }
            .fixedSize()
            IconButton(.zoomOut, str("board.zoomOut")) { board.setZoom(board.zoom - 0.1) }
            Lbl(str("board.zoom", ["percent": Int(Fmt.round(board.zoom * 100, 0))]), Th.soft)
                .frame(minWidth: 42, alignment: .center)
            IconButton(.zoomIn, str("board.zoomIn")) { board.setZoom(board.zoom + 0.1) }
            IconButton(.fit, str("board.fit")) {
                board.fit()
                proxy.scrollTo("board-origin", anchor: .topLeading)
            }
            IconButton(.restore, str("board.reset")) { resetLayout() }
            // Full screen (§9.2): the board alone fills the screen; F11 and Esc do the same.
            if let setFull {
                IconButton(full ? .leaveFullScreen : .fullScreen, str(full ? "board.leaveFullScreen" : "board.fullScreen")) { setFull(!full) }
            }
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill(Color(Th.paper.toolbarBg)))
        .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Th.edge, lineWidth: 1))
    }

    func resetLayout() {
        guard var p = board.plan else { return }
        p.arrange([:])
        board.plan = p
        board.cover()
        save(layout: [:])
    }

    func save(layout: [String: Spot]? = nil) {
        guard let fresh = app.core.caseFile(file.id), let p = board.plan else { return }
        var meta = fresh.meta
        meta.layout = layout ?? p.layout
        app.core.saveMeta(file.id, meta)
        // A card was moved (guide.md 2.3, 3).
        if !meta.layout.isEmpty {
            app.did("board")
            app.tip("board")
        }
    }

    // MARK: canvas

    func canvas(_ plan: BoardPlan) -> some View {
        let keep = BoardPlan.filterKinds[max(0, min(board.filter, BoardPlan.filterKinds.count - 1))]
        func faded(_ n: BoardNode) -> Double { keep.isEmpty || n.kind == keep ? 1 : 0.25 }
        return ZStack(alignment: .topLeading) {
            CorkView(width: BoardPlan.wide, height: plan.canvasHeight)
            // Papers.
            ZStack(alignment: .topLeading) {
                ForEach(Array(plan.nodes.enumerated()), id: \.element.id) { i, n in
                    node(i, n)
                        .opacity(board.dragging == i ? 0.94 : faded(n))
                        .zIndex(board.z[i] ?? 0)
                }
            }
            // Strings above every paper.
            YarnLayer(plan: plan, hot: board.hot)
                .frame(width: BoardPlan.wide, height: plan.canvasHeight)
                .allowsHitTesting(false)
            // Pin heads above every string.
            ZStack(alignment: .topLeading) {
                ForEach(Array(plan.nodes.enumerated()), id: \.element.id) { _, n in
                    PinHead(color: BoardPlan.pinColor(kind: n.kind, palette: Th.paper))
                        .offset(x: n.pinX - 9, y: n.pinY - 9)
                        .opacity(faded(n))
                }
            }
            .allowsHitTesting(false)
        }
        .coordinateSpace(name: "board")
    }

    func node(_ i: Int, _ n: BoardNode) -> some View {
        let name = BoardPaperView.spokenName(n.paper)
        return BoardPaperView(paper: n.paper, caseId: file.id)
            .frame(width: n.width)
            .rotationEffect(.degrees(n.tilt), anchor: .top)
            .shadow(color: Th.c("shadow.boardPaper"), radius: 11, x: 0, y: 8)
            .padding(.top, 9)
            .frame(width: n.width, alignment: .top)
            .overlay {
                if focus == i {
                    RoundedRectangle(cornerRadius: 3).strokeBorder(Th.white, lineWidth: 2).padding(.top, 9)
                }
            }
            .contentShape(Rectangle())
            .offset(x: n.x, y: n.y)
            .onHover { inside in
                if inside { board.hot = i } else if board.hot == i { board.hot = focus }
            }
            .onTapGesture { Task { await app.openEvidence(file.id, n.id) } }
            .gesture(
                DragGesture(minimumDistance: 4, coordinateSpace: .named("board"))
                    .onChanged { v in
                        guard var p = board.plan, i < p.nodes.count else { return }
                        if board.dragging != i {
                            board.dragging = i
                            board.nextZ += 1
                            board.z[i] = board.nextZ
                            board.dragStart = (p.nodes[i].x, p.nodes[i].y)
                        }
                        let tx = board.dragStart.x + Double(v.translation.width)
                        let ty = board.dragStart.y + Double(v.translation.height)
                        p.move(i, dx: tx - p.nodes[i].x, dy: ty - p.nodes[i].y)
                        board.plan = p
                    }
                    .onEnded { _ in
                        board.dragging = nil
                        save()
                    }
            )
            .focusable()
            .focusEffectDisabled()
            .focused($focus, equals: i)
            .onChange(of: focus) { _, f in board.hot = f }
            .onKeyPress(keys: [.upArrow, .downArrow, .leftArrow, .rightArrow, .return, .space]) { press in
                switch press.key {
                case .return, .space:
                    Task { await app.openEvidence(file.id, n.id) }
                default:
                    guard var p = board.plan, i < p.nodes.count else { return .ignored }
                    let dx: Double = press.key == .leftArrow ? -16 : press.key == .rightArrow ? 16 : 0
                    let dy: Double = press.key == .upArrow ? -16 : press.key == .downArrow ? 16 : 0
                    p.move(i, dx: dx, dy: dy)
                    board.plan = p
                    save()
                }
                return .handled
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(name)
            .accessibilityAddTraits(.isButton)
    }
}

// MARK: cork (§9.7)

struct CorkView: View {
    var width: Double
    var height: Double
    var body: some View {
        if let img = Art.image("cork.png") {
            Image(nsImage: img).resizable().interpolation(.high).scaledToFill()
                .frame(width: width, height: height).clipped()
        } else {
            Color(Th.paper.corkBase).frame(width: width, height: height)
        }
    }
}

// MARK: strings (§9.6)

struct YarnLayer: View {
    var plan: BoardPlan
    var hot: Int?

    var body: some View {
        let pp = Th.paper
        return Canvas { ctx, _ in
            for s in plan.strings where s.from < plan.nodes.count && s.to < plan.nodes.count {
                let a = plan.nodes[s.from], b = plan.nodes[s.to]
                let touching = hot.map { s.from == $0 || s.to == $0 } ?? false
                let dim = hot != nil && !touching
                var layer = ctx
                if dim { layer.opacity = pp.dimOpacity }
                func path(_ off: [Double]) -> Path {
                    let dx = off.count > 0 ? off[0] : 0, dy = off.count > 1 ? off[1] : 0
                    let c = BoardPlan.curve(ax: a.pinX, ay: a.pinY, bx: b.pinX, by: b.pinY, dx: dx, dy: dy)
                    var p = Path()
                    p.move(to: CGPoint(x: c.start.0, y: c.start.1))
                    p.addQuadCurve(to: CGPoint(x: c.end.0, y: c.end.1), control: CGPoint(x: c.control.0, y: c.control.1))
                    return p
                }
                let shadowOffset = pp.yarnShadowOffset.isEmpty ? [2, 5] : pp.yarnShadowOffset
                if s.lead {
                    // A connection (board.md §1): its layer's colour at alpha 230, fully opaque and 1 wider when hot;
                    // its width by confidence and the shadow 1 wider; until an editor accepts it, dashed 4 on / 3 off
                    // in units of the stroke width, as XAML dashes are.
                    let base = s.color ?? pp.leadMain
                    let color = RGBA(r: base.r, g: base.g, b: base.b, a: touching ? 1 : 230.0 / 255)
                    let main = CGFloat(s.width + (touching ? 1 : 0)), shadow = CGFloat(s.width + 1)
                    let mainDash: [CGFloat] = s.accepted ? [] : [4 * main, 3 * main]
                    let shadowDash: [CGFloat] = s.accepted ? [] : [4 * shadow, 3 * shadow]
                    layer.stroke(path(shadowOffset), with: .color(Color(pp.leadShadow)),
                                 style: StrokeStyle(lineWidth: shadow, lineCap: .round, dash: shadowDash))
                    layer.stroke(path([0, 0]), with: .color(Color(color)),
                                 style: StrokeStyle(lineWidth: main, lineCap: .round, dash: mainDash))
                } else {
                    layer.stroke(path(shadowOffset), with: .color(Color(pp.yarnShadow)),
                                 style: StrokeStyle(lineWidth: pp.yarnShadowWidth, lineCap: .round))
                    layer.stroke(path([0, 0]), with: .color(Color(touching ? pp.yarnHot : pp.yarnMain)),
                                 style: StrokeStyle(lineWidth: pp.yarnMainWidth, lineCap: .round))
                    layer.stroke(path(pp.yarnFiberOffset.isEmpty ? [-0.4, -0.9] : pp.yarnFiberOffset), with: .color(Color(pp.yarnFiber)),
                                 style: StrokeStyle(lineWidth: pp.yarnFiberWidth, lineCap: .round))
                }
            }
        }
    }
}

/// Pin head: 18×18 circle, radial gradient centred at (36%, 30%), radius 75%: white, colour at 0.38, colour × 2/5.
struct PinHead: View {
    var color: RGBA
    var body: some View {
        Circle()
            .fill(RadialGradient(stops: [.init(color: .white, location: 0), .init(color: Color(color), location: 0.38),
                                         .init(color: Color(color.pinDark), location: 1)],
                                 center: UnitPoint(x: 0.36, y: 0.30), startRadius: 0, endRadius: 18 * 0.75))
            .frame(width: 18, height: 18)
    }
}

// MARK: papers (§9.3)

struct BoardPaperView: View {
    @EnvironmentObject var app: AppModel
    var paper: BoardPaper
    var caseId: Int64

    static func spokenName(_ paper: BoardPaper) -> String {
        switch paper {
        case let .claim(index, claim, state):
            return str("board.claim.accessibleName", ["n": index + 1, "state": state, "text": claim.text])
        case let .clipping(a):
            return str("board.clipping.accessibleName", ["domain": a.domain, "title": a.title])
        case let .question(q):
            return str("board.sticky.accessibleName", ["question": q])
        case let .portrait(name, kind, role, figure, legal):
            var s = str("board.portrait.spoken", ["kind": Texts.kindName(kind), "name": name])
            if !role.isEmpty { s += str("board.portrait.spokenRole", ["role": role]) }
            if let legal { s += str("board.portrait.spokenLegal", ["legal": legal]) }
            if let f = figure, f.hasPicture {
                s += f.confirmed ? str("board.portrait.spokenWithPhoto") : str("board.portrait.spokenUnconfirmedPhoto")
            } else {
                s += str("board.portrait.spokenNoPicture")
            }
            return s
        case let .polaroid(e):
            return str("board.polaroid.accessibleName", ["caption": e.description.isEmpty ? str("board.polaroid.awaiting") : e.description])
        }
    }

    var body: some View {
        switch paper {
        case let .claim(index, claim, state): ClaimPaper(index: index, claim: claim, state: state)
        case let .clipping(a): ClippingPaper(article: a)
        case let .question(q): StickyPaper(question: q)
        case let .portrait(name, kind, role, figure, legal):
            if let f = figure, f.hasPicture {
                PortraitPaper(name: name, kind: kind, role: role, figure: f, legal: legal)
            } else {
                BlankPortraitPaper(name: name, kind: kind, role: role, legal: legal)
            }
        case let .polaroid(e): PolaroidPaper(exhibit: e)
        }
    }
}

private func paperColor(_ c: RGBA) -> Color { Color(c) }

struct ClaimPaper: View {
    var index: Int
    var claim: Claim
    var state: String
    var body: some View {
        let pp = Th.paper
        let stamp: (String, RGBA) = state == "verified" ? (str("board.stamp.verified"), pp.stampVerified)
            : state == "disputed" ? (str("board.stamp.disputed"), pp.stampDisputed) : (str("board.stamp.unverified"), pp.stampUnverified)
        return VStack(alignment: .leading, spacing: 9) {
            Lbl(str("board.claim.label", ["nn": Fmt.two(index + 1)]), paperColor(pp.idRed))
            Text(verbatim: claim.text).font(Fonts.typewriterBold(15)).foregroundColor(Th.paperInk)
                .lineSpacing(3).lineLimit(6).fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer(minLength: 0)
                Display(stamp.0, 13, paperColor(stamp.1), tracking: 0.06)
                    .padding(EdgeInsets(top: 2, leading: 7, bottom: 2, trailing: 7))
                    .overlay(Rectangle().strokeBorder(paperColor(stamp.1), lineWidth: 2))
                    .rotationEffect(.degrees(-5))
                    .opacity(0.85)
            }
        }
        .padding(EdgeInsets(top: 18, leading: 18, bottom: 14, trailing: 16))
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(paperColor(pp.claimBg))
    }
}

struct ClippingPaper: View {
    var article: Article
    var body: some View {
        let pp = Th.paper
        return VStack(alignment: .leading, spacing: 7) {
            Lbl(str("board.clipping.meta", ["domain": article.domain, "date10": Fmt.prefix16(article.date, 10)]), paperColor(pp.dateBrown), 10)
            Display(article.title, 21, paperColor(pp.headline)).clamp(4)
            Rectangle().fill(paperColor(pp.headline).opacity(90.0 / 255)).frame(height: 1)
            if !article.body.isEmpty {
                Text(verbatim: article.body).font(Fonts.serif(12.5)).foregroundColor(paperColor(pp.body))
                    .lineSpacing(2).lineLimit(5).fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(paperColor(pp.clippingBg))
    }
}

struct StickyPaper: View {
    var question: String
    var body: some View {
        let pp = Th.paper
        return VStack(alignment: .leading, spacing: 8) {
            Lbl(str("board.sticky.label"), paperColor(pp.stickyLabel))
            Text(verbatim: question).font(Fonts.handBold(20)).foregroundColor(Th.paperInk)
                .lineLimit(6).fixedSize(horizontal: false, vertical: true)
        }
        .padding(18)
        .frame(maxWidth: .infinity, minHeight: 160, alignment: .topLeading)
        .background(paperColor(pp.stickyBg))
    }
}

func legalPaperColor(_ legal: String) -> Color {
    let pp = Th.paper
    return Color(legal == "cleared" ? pp.legalCleared : legal == "flagged" ? pp.legalFlagged : pp.legalPending)
}

struct PortraitPaper: View {
    var name: String
    var kind: String
    var role: String
    var figure: Figure
    var legal: String?
    var body: some View {
        let pp = Th.paper
        let credit = [figure.credit, figure.license].filter { !$0.isEmpty }.joined(separator: " · ")
        return VStack(alignment: .leading, spacing: 4) {
            ZStack(alignment: .bottomLeading) {
                paperColor(pp.photoWell)
                if let img = Art.file(figure.file) {
                    Image(nsImage: img).resizable().scaledToFill()
                }
                if !figure.confirmed {
                    Lbl(str("board.portrait.unconfirmed"), paperColor(pp.headline), 10)
                        .padding(EdgeInsets(top: 2, leading: 6, bottom: 2, trailing: 6))
                        .background(paperColor(pp.unconfirmedBg))
                        .padding(6)
                }
            }
            .frame(height: 196)
            .frame(maxWidth: .infinity)
            .clipped()
            HStack(spacing: 6) {
                Lbl(Texts.kindName(kind), paperColor(pp.idRed), 10)
                if let legal { Lbl(str("board.portrait.legal", ["legal": legal]), legalPaperColor(legal), 10) }
            }
            .padding(.top, 6)
            Display(name, 20, Th.paperInk).clamp(2)
            if !role.isEmpty {
                Text(verbatim: role).font(Fonts.serif(13)).foregroundColor(paperColor(pp.body)).lineLimit(2)
            }
            if !credit.isEmpty {
                Lbl(str("board.portrait.credit", ["credit": credit]), paperColor(pp.photoCredit), 9).lineLimit(1)
            }
        }
        .padding(EdgeInsets(top: 10, leading: 10, bottom: 12, trailing: 10))
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(paperColor(pp.photoMount))
    }
}

func kindIcon(_ kind: String) -> Icon {
    switch kind {
    case "person": return .contact
    case "organization": return .bank
    case "place": return .mapPin
    case "event": return .calendar
    default: return .package
    }
}

struct BlankPortraitPaper: View {
    var name: String
    var kind: String
    var role: String
    var legal: String?
    var body: some View {
        let pp = Th.paper
        return VStack(alignment: .leading, spacing: 5) {
            ZStack {
                RoundedRectangle(cornerRadius: 3).fill(paperColor(pp.noPicWell))
                Glyph(kindIcon(kind), 30, paperColor(pp.noPicGlyph))
            }
            .frame(height: 74)
            HStack(spacing: 6) {
                Lbl(Texts.kindName(kind), Th.red)
                if let legal { Lbl(str("board.portrait.legal", ["legal": legal]), Th.tone(Texts.legalTone(legal))) }
            }
            Display(name, 21, Th.ink).clamp(2)
            if !role.isEmpty { Txt(role, 13, Th.soft).clamp(3) }
            Lbl(str("board.portrait.noPicture"), Th.muted, 10)
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(paperColor(pp.noPicBg))
        .overlay(Rectangle().strokeBorder(paperColor(pp.noPicBorder), lineWidth: 1))
    }
}

struct PolaroidPaper: View {
    var exhibit: Exhibit
    var body: some View {
        let pp = Th.paper
        let image = ["png", "jpg", "jpeg"].contains(exhibit.ext) ? Art.file(exhibit.file) : nil
        return VStack(spacing: 8) {
            ZStack {
                if let image {
                    Image(nsImage: image).resizable().scaledToFill()
                } else {
                    paperColor(pp.polaroidNoImage)
                    Glyph(exhibit.ext == "wav" ? .audio : .video, 34, Th.soft)
                }
            }
            .frame(height: 160)
            .frame(maxWidth: .infinity)
            .clipped()
            Text(verbatim: exhibit.description.isEmpty ? str("board.polaroid.awaiting") : exhibit.description)
                .font(Fonts.handBold(15)).foregroundColor(Th.paperInk)
                .multilineTextAlignment(.center).lineLimit(2)
                .frame(maxWidth: .infinity)
        }
        .padding(EdgeInsets(top: 14, leading: 12, bottom: 12, trailing: 12))
        .background(paperColor(pp.polaroidBg))
    }
}

// MARK: Evidence dialog (§9.8)

/// Set by a subject panel when it changes something.
@MainActor
final class ChangeFlag {
    var changed = false
}

extension AppModel {
    func openEvidence(_ caseId: Int64, _ node: String) async {
        guard let c = core.caseFile(caseId), let first = node.first else { return }
        let exhibits = core.exhibits()
        let rest = String(node.dropFirst())
        let flag = ChangeFlag()
        var title = ""
        var link: String?
        let box = DialogBox(title: "", primary: nil, close: str("evidence.close"))
        var content: AnyView
        switch first {
        case "c":
            guard let i = Int(rest), i < c.draft.claims.count else { return }
            let claim = c.draft.claims[i]
            let a = sourceArticle(claim.source)
            title = str("evidence.claim.title", ["nn": Fmt.two(i + 1)])
            content = AnyView(Col(14) {
                Head(claim.text, 19)
                QuoteBlock(quote: claim.quote)
                Txt(a.title, 13.5, Th.muted)
                if c.status == "Review" { RulingPicker(caseId: c.id, index: i, current: c.meta.state(i)) }
            })
            link = a.url
        case "s":
            let a = sourceArticle(Int64(rest) ?? 0)
            title = a.domain
            content = AnyView(Col(14) {
                Head(a.title, 19)
                Txt(Fmt.prefix16(a.body, 1400), 14, Th.soft).selectable()
                MediaControls(exhibits: exhibits.filter { $0.source == a.id })
            })
            link = a.url
        case "e":
            guard let e = exhibits.first(where: { $0.id == Int64(rest) }) else { return }
            title = str("evidence.exhibit.title")
            content = AnyView(Col(14) {
                MediaControls(exhibits: [e])
                Txt(str("evidence.exhibit.warning"), 13, Th.amber)
            })
        case "p":
            guard let person = c.meta.people.first(where: { $0.name == rest }) else { return }
            title = person.name
            content = AnyView(Col(14) {
                Chip(str("evidence.person.legal", ["state": person.legal]), Th.tone(Texts.legalTone(person.legal)))
                SubjectPanel(file: c, name: person.name, kind: "person", role: person.role,
                             changed: { flag.changed = true }, close: { [weak self, weak box] in
                                 if let self, let box { self.dialogs.finish(box, false) } })
            })
            box.maxWidth = 820
        case "f":
            guard let figure = core.figures(c.id).first(where: { $0.name == rest }) else { return }
            title = figure.name
            content = AnyView(Col(14) {
                Chip(Texts.kindName(figure.kind), Th.blue)
                SubjectPanel(file: c, name: figure.name, kind: figure.kind, role: figure.role,
                             changed: { flag.changed = true }, close: { [weak self, weak box] in
                                 if let self, let box { self.dialogs.finish(box, false) } })
            })
            box.maxWidth = 820
        default:
            title = str("evidence.question.title")
            content = AnyView(Head(c.draft.openQuestion, 19))
        }
        box.title = title
        box.primary = link == nil ? nil : str("evidence.openSource")
        box.scrollMaxHeight = 640
        box.content = AnyView(content.frame(minWidth: 420, alignment: .leading).padding(.trailing, 14))
        let before = first == "c" ? c.meta.state(Int(rest) ?? 0) : ""
        let ok = await dialogs.show(box)
        if ok, let link { open(link) }
        if closing { return }
        if flag.changed && selectedCase == caseId { draw() }
        if first == "c", let after = core.caseFile(caseId)?.meta.state(Int(rest) ?? 0), after != before, selectedCase == caseId { draw() }
    }
}

// MARK: Subject panel (§9.9)

@MainActor
final class PictureFinder: ObservableObject {
    @Published var query = ""
    @Published var note = ""
    @Published var results: [Picture] = []
    @Published var version = 0
    var searched = false
    var task: Task<Void, Never>?
}

struct SubjectPanel: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    var name: String
    var kind: String
    var role: String
    var changed: () -> Void
    var close: () -> Void
    @StateObject private var finder = PictureFinder()

    var noun: String { Texts.kindName(kind).lowercased() }

    var body: some View {
        let figure = app.core.figures(file.id).first { $0.name.caseInsensitiveCompare(name) == .orderedSame }
        return Col(14) {
            if !role.isEmpty { Txt(role, 15, Th.soft) }
            current(figure)
            Col(10) {
                SectionTitle(str("subject.finder.title"))
                Split(gap: 8) {
                    Field(text: $finder.query, minWidth: 260, accessibleName: str("subject.search.accessibleName"), onSubmit: { search() })
                } right: {
                    Row(8) {
                        Act(str("subject.search"), icon: .search, primary: true) { search() }
                        Act(str("subject.chooseFile"), icon: .openFile) { Task { await chooseFile() } }
                    }
                }
                if !finder.note.isEmpty { Txt(finder.note, 13, Th.muted) }
                Flow(gap: 8) {
                    ForEach(Array(finder.results.enumerated()), id: \.offset) { _, p in Thumb(picture: p) { pin(p) } }
                }
            }
            if kind != "person" {
                Act(str("subject.removeFromBoard"), icon: .delete) {
                    app.core.removeFigure(file.id, name: name)
                    changed()
                    close()
                }
            }
        }
        .id(finder.version)
        .onAppear {
            if finder.query.isEmpty { finder.query = name }
            if !finder.searched && figure?.hasPicture != true { search() }
        }
        .onDisappear { finder.task?.cancel() }
    }

    @ViewBuilder
    func current(_ figure: Figure?) -> some View {
        if let f = figure, f.hasPicture {
            if let img = Art.file(f.file) {
                Image(nsImage: img).resizable().scaledToFit().frame(maxHeight: 320, alignment: .leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityLabel(str("subject.picture.accessibleName", ["name": name]))
            }
            let credit = [f.credit, f.license, f.origin].filter { !$0.isEmpty }.joined(separator: " · ")
            Txt(credit, 12.5, Th.soft).selectable()
            if f.page.hasPrefix("http://") || f.page.hasPrefix("https://") {
                Act(str("subject.imageSource"), icon: .openNew) { app.open(f.page) }
            }
            if !f.confirmed {
                Txt(str("subject.unconfirmed", ["noun": noun]), 13, Th.amber)
                Act(str("subject.confirm", ["noun": noun]), icon: .check, primary: true) {
                    app.core.confirmFigure(file.id, name: name)
                    changed()
                    finder.version += 1
                }
            }
            Act(str("subject.removePicture"), icon: .delete) {
                app.core.setPicture(file.id, name: name, file: "", picture: nil, confirmed: false)
                changed()
                finder.version += 1
            }
        } else {
            Txt(str("subject.noPicture"), 14, Th.muted)
        }
    }

    /// One search at a time.
    func search() {
        finder.task?.cancel()
        finder.searched = true
        finder.results = []
        finder.note = str("subject.search.searching", ["openverse": kind == "person" ? "" : str("subject.search.openversePart")])
        let query = finder.query
        let context = file.draft.title + " " + file.draft.summary + " " + role
        let core = app.core
        let cited = Array(Set(file.draft.claims.map(\.source)))
        finder.task = Task { @MainActor in
            do {
                let found = try await core.pictures(query: query, kind: kind, context: context)
                var pictures = found.found
                var lead = 0
                for id in cited where lead < 3 {
                    guard let a = core.article(id), (a.title + " " + a.body).range(of: name, options: .caseInsensitive) != nil else { continue }
                    lead += 1
                    if let p = try? await core.leadImage(a) { pictures.append(p) }
                }
                if Task.isCancelled { return }
                finder.results = pictures
                finder.note = pictures.isEmpty
                    ? (found.problems.first.map { str("subject.search.busy", ["problem": $0]) } ?? str("subject.search.nothing"))
                    : str("subject.search.found")
            } catch {
                if Task.isCancelled { return }
                finder.note = str("subject.search.failed", ["error": (error as? LocalizedError)?.errorDescription ?? error.localizedDescription])
            }
        }
    }

    func pin(_ p: Picture) {
        finder.note = str("subject.saving")
        Task { @MainActor in
            do {
                let path = try await app.core.downloadPicture(p)
                store(path, p)
            } catch {
                finder.note = str("subject.saveFailed", ["error": (error as? LocalizedError)?.errorDescription ?? error.localizedDescription])
            }
        }
    }

    func chooseFile() async {
        guard let path = await Panels.open(extensions: ["png", "jpg", "jpeg", "gif", "webp"]).first else { return }
        guard NSImage(contentsOfFile: path) != nil else { finder.note = str("subject.notAPicture"); return }
        do {
            let saved = try app.core.savePictureFile(path)
            store(saved, Picture(title: name, url: "", thumb: "", page: "", credit: str("subject.addedByEditor"), license: "", origin: ""))
        } catch {
            finder.note = str("subject.saveFailed", ["error": (error as? LocalizedError)?.errorDescription ?? error.localizedDescription])
        }
    }

    func store(_ path: String, _ p: Picture) {
        let core = app.core
        if !core.figures(file.id).contains(where: { $0.name.caseInsensitiveCompare(name) == .orderedSame }) {
            core.addFigure(file.id, name: name, kind: kind, role: role)
        }
        core.setPicture(file.id, name: name, file: path, picture: p, confirmed: true)
        finder.note = str("subject.pinned")
        changed()
        finder.version += 1
    }
}

struct Thumb: View {
    var picture: Picture
    var action: () -> Void
    var body: some View {
        let reference = picture.license.lowercased().contains("rights reserved")
        let tip = str("subject.thumb.tooltip", ["title": picture.title, "license": picture.license,
                                                "creditPart": picture.credit.isEmpty ? "" : str("subject.thumb.tooltipCredit", ["credit": picture.credit]),
                                                "origin": picture.origin])
        return Button(action: action) {
            VStack(alignment: .leading, spacing: 4) {
                AsyncImage(url: URL(string: picture.thumb)) { phase in
                    if let image = phase.image { image.resizable().scaledToFill() } else { Color.clear }
                }
                .frame(width: 132, height: 98)
                .clipped()
                Lbl(reference ? str("subject.referenceOnly") : picture.license, reference ? Th.amber : Th.soft, 9.5)
                    .lineLimit(1).frame(maxWidth: 132, alignment: .leading)
            }
            .padding(3)
            .background(Color(RGBA(hex: "#17130F") ?? .missing))
        }
        .buttonStyle(.plain)
        .help(tip)
        .accessibilityLabel(str("subject.usePicture.accessibleName", ["title": picture.title]))
    }
}

// MARK: Add to the board (§9.9)

@MainActor
final class SubjectForm: ObservableObject {
    @Published var name = ""
    @Published var kind = 0
    @Published var role = ""
}

struct AddSubjectView: View {
    @ObservedObject var form: SubjectForm
    static let kinds = ["person", "organization", "place", "thing", "event"]
    var body: some View {
        Col(12) {
            Field(header: str("addSubject.name.header"), text: $form.name, placeholder: str("addSubject.name.placeholder"), autofocus: true)
            Combo(header: str("addSubject.kind.header"), items: AddSubjectView.kinds.map(Texts.kindName), selected: form.kind, minWidth: 200,
                  accessibleName: str("addSubject.kind.header")) { form.kind = $0 }
                .fixedSize()
            Field(header: str("addSubject.role.header"), text: $form.role, placeholder: str("addSubject.role.placeholder"))
        }
        .frame(minWidth: 360)
    }
}

extension AppModel {
    func addSubject(_ caseId: Int64) async {
        let form = SubjectForm()
        let box = DialogBox(title: str("addSubject.title"), primary: str("addSubject.primary"), close: str("addSubject.close"))
        box.content = AnyView(AddSubjectView(form: form))
        guard await dialogs.show(box) else { return }
        let name = form.name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        let kind = AddSubjectView.kinds[form.kind]
        let role = form.role.trimmingCharacters(in: .whitespacesAndNewlines)
        core.addFigure(caseId, name: name, kind: kind, role: role)
        if kind == "person", let c = core.caseFile(caseId),
           !c.meta.people.contains(where: { $0.name.caseInsensitiveCompare(name) == .orderedSame }) {
            var meta = c.meta
            meta.people.append(Person(name: name, role: role, legal: "pending"))
            core.saveMeta(caseId, meta)
        }
        draw()
        await openEvidence(caseId, (kind == "person" ? "p" : "f") + name)
    }
}
