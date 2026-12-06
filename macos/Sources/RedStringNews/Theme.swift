// Palette, type and building blocks shared by every page (Theme.cs). Every colour comes from
// tokens.json through RedStringUI; every size from spec/ui.md.
import AppKit
import CoreText
import RedStringUI
import SwiftUI

extension Color {
    init(_ c: RGBA) { self.init(.sRGB, red: c.r, green: c.g, blue: c.b, opacity: c.a) }
}

extension NSColor {
    convenience init(_ c: RGBA) { self.init(srgbRed: c.r, green: c.g, blue: c.b, alpha: c.a) }
}

/// Colours by name.
enum Th {
    static let tokens = Tokens.shared
    static let p = Palette()
    static let paper = PaperPalette()

    static let bg = Color(p.bg), chrome = Color(p.chrome), surface = Color(p.surface), raised = Color(p.raised)
    static let edge = Color(p.edge), ink = Color(p.ink), soft = Color(p.soft), muted = Color(p.muted)
    static let yarn = Color(p.yarn), red = Color(p.red), amber = Color(p.amber), green = Color(p.green)
    static let blue = Color(p.blue), paperInk = Color(p.paperInk), clear = Color(p.clear)
    static let selectedBg = Color(p.selectedBg), selectedHover = Color(p.selectedHoverBg)
    static let selectedBorder = Color(p.selectedBorder), tileHoverBorder = Color(p.tileHoverBorder)
    static let accent = Color(p.accentFill)
    static let white = Color(p.white)

    static func c(_ path: String) -> Color { Color(tokens.color(path)) }

    static func tone(_ t: Tone) -> Color {
        switch t {
        case .ink: return ink
        case .soft: return soft
        case .muted: return muted
        case .red: return red
        case .amber: return amber
        case .green: return green
        case .blue: return blue
        case .yarn: return yarn
        }
    }

    static func toneRGBA(_ t: Tone) -> RGBA {
        switch t {
        case .ink: return p.ink
        case .soft: return p.soft
        case .muted: return p.muted
        case .red: return p.red
        case .amber: return p.amber
        case .green: return p.green
        case .blue: return p.blue
        case .yarn: return p.yarn
        }
    }
}

// MARK: fonts

enum Fonts {
    static let files = ["BarlowSemiCondensed-SemiBold.ttf", "BarlowCondensed-Bold.ttf", "Caveat-wght.ttf", "CascadiaMono-Regular.ttf"]

    /// Registers the bundled OFL fonts for this process (Resources/fonts).
    static func register() {
        for f in files {
            guard let url = SharedFiles.resource("fonts/" + f) else { continue }
            CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
        }
    }

    static func first(_ names: [String], _ size: CGFloat) -> NSFont? {
        for n in names { if let f = NSFont(name: n, size: size) { return f } }
        return nil
    }

    /// Interface text is drawn at UIScale of the WinUI size, so lines set as wide as on Windows.
    static func ui(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        .system(size: size * UIScale.of(size, weight), weight: weight)
    }

    static func monoNS(_ size: CGFloat) -> NSFont {
        first(["CascadiaMono-Regular", "Cascadia Mono", "SFMono-Regular", "Menlo-Regular"], size)
            ?? .monospacedSystemFont(ofSize: size, weight: .regular)
    }

    static func mono(_ size: CGFloat) -> Font {
        if let f = first(["CascadiaMono-Regular", "Cascadia Mono", "SFMono-Regular", "Menlo-Regular"], size) { return Font(f as CTFont) }
        return .system(size: size, design: .monospaced)
    }

    /// Head: Barlow Semi Condensed SemiBold (Bahnschrift SemiCondensed SemiBold).
    static func head(_ size: CGFloat) -> Font {
        if let f = first(["BarlowSemiCondensed-SemiBold", "DINCondensed-Bold", "AvenirNextCondensed-DemiBold"], size) { return Font(f as CTFont) }
        return .system(size: size, weight: .semibold)
    }

    /// Display: Barlow Condensed Bold (Bahnschrift Condensed Bold).
    static func display(_ size: CGFloat) -> Font {
        if let f = first(["BarlowCondensed-Bold", "DINCondensed-Bold", "AvenirNextCondensed-Bold"], size) { return Font(f as CTFont) }
        return .system(size: size, weight: .bold)
    }

    static func displayNS(_ size: CGFloat) -> NSFont {
        first(["BarlowCondensed-Bold", "DINCondensed-Bold", "AvenirNextCondensed-Bold"], size) ?? .boldSystemFont(ofSize: size)
    }

    static func serif(_ size: CGFloat, italic: Bool = false) -> Font {
        if let f = first(italic ? ["Georgia-Italic"] : ["Georgia"], size) { return Font(f as CTFont) }
        return .system(size: size, design: .serif)
    }

    /// Typewriter bold (Courier New Bold).
    static func typewriterBold(_ size: CGFloat) -> Font {
        if let f = first(["CourierNewPS-BoldMT", "Courier-Bold"], size) { return Font(f as CTFont) }
        return .system(size: size, weight: .bold, design: .monospaced)
    }

    /// Hand bold: Caveat at weight 700 (Ink Free Bold).
    static func handBold(_ size: CGFloat) -> Font {
        if let base = first(["Caveat-Regular", "Caveat"], size) {
            let key = NSFontDescriptor.AttributeName(rawValue: kCTFontVariationAttribute as String)
            let desc = base.fontDescriptor.addingAttributes([key: [0x7767_6874: 700]])
            if let f = NSFont(descriptor: desc, size: size) { return Font(f as CTFont) }
            return Font(base as CTFont).bold()
        }
        if let f = first(["Noteworthy-Bold", "ChalkboardSE-Bold"], size) { return Font(f as CTFont) }
        return .system(size: size, weight: .bold, design: .rounded)
    }
}

// MARK: text styles (§1.2)

/// Windows sets interface text (Segoe UI Variable) on lines 1.33 em tall; the system font's own
/// lines are about 1.19 em. `winLine` adds the difference: between lines, and half above and half
/// below, so single lines, buttons and wrapped paragraphs are as tall as on Windows.
struct WinLine: ViewModifier {
    var size: CGFloat
    var factor: CGFloat = 1.33
    var font: NSFont? = nil
    func body(content: Content) -> some View {
        let f = font ?? NSFont.systemFont(ofSize: size * UIScale.of(size, .regular))
        let natural = f.ascender - f.descender + f.leading
        let extra = max(0, size * factor - natural)
        return content.lineSpacing(extra).padding(.vertical, extra / 2)
    }
}

extension View {
    func winLine(_ size: CGFloat, _ factor: CGFloat = 1.33) -> some View { modifier(WinLine(size: size, factor: factor)) }
    /// Cascadia Mono lines as DirectWrite sets them: 1.162 em.
    func monoLine(_ size: CGFloat) -> some View { modifier(WinLine(size: size, factor: 1.162, font: Fonts.monoNS(size))) }
}

/// The system font sets wider than Segoe UI Variable at the same size (DirectWrite sets Segoe's
/// optical size to 0.75 × the DIP size), so lines filled on Windows wrapped early here. Interface
/// text is drawn at this fraction of the WinUI size, as Linux does for Inter: the mean ratio of set
/// widths over interface strings (Segoe at opsz = 0.75 × size against the system font), times 0.973,
/// the further difference measured between those widths and the same strings on screen.
enum UIScale {
    static let regular: [(CGFloat, CGFloat)] = [(10, 0.936), (10.5, 0.942), (11, 0.933), (12, 0.929), (13, 0.941), (14, 0.936), (15, 0.938), (16, 0.946)]
    static let semibold: [(CGFloat, CGFloat)] = [(10, 0.921), (10.5, 0.926), (11, 0.919), (12, 0.917), (13, 0.928), (14, 0.923), (15, 0.927), (16, 0.934)]

    static func of(_ size: CGFloat, _ weight: Font.Weight) -> CGFloat {
        switch weight {
        case .semibold, .bold, .heavy, .black: return lookup(semibold, size)
        case .medium: return (lookup(regular, size) + lookup(semibold, size)) / 2
        default: return lookup(regular, size)
        }
    }

    static func lookup(_ t: [(CGFloat, CGFloat)], _ size: CGFloat) -> CGFloat {
        if size <= t[0].0 { return t[0].1 }
        for i in 1..<t.count where size <= t[i].0 {
            let (s0, r0) = t[i - 1], (s1, r1) = t[i]
            return r0 + (r1 - r0) * (size - s0) / (s1 - s0)
        }
        return t[t.count - 1].1
    }
}

/// Barlow is a little wider than Bahnschrift (Condensed Bold by 0.035 em a letter, SemiCondensed
/// SemiBold by 0.008 em): the tracking is tightened by the difference, as on Linux.
enum BarlowFix {
    static let display: CGFloat = -0.035
    static let head: CGFloat = -0.008
}

/// Text(s, size = 14, colour = ink): wraps.
func Txt(_ s: String, _ size: CGFloat = 14, _ color: Color = Th.ink, weight: Font.Weight = .regular) -> some View {
    Text(verbatim: s).font(Fonts.ui(size, weight)).foregroundColor(color)
        .winLine(size)
        .fixedSize(horizontal: false, vertical: true)
        .multilineTextAlignment(.leading)
}

/// Label: mono 11 muted, UPPER, letter-spacing 0.07em.
func Lbl(_ s: String, _ color: Color = Th.muted, _ size: CGFloat = 11) -> some View {
    Text(verbatim: Fmt.upper(s)).font(Fonts.mono(size)).tracking(size * 0.07).foregroundColor(color)
        .monoLine(size)
        .fixedSize(horizontal: false, vertical: true)
}

/// Head: condensed semibold 20.
func Head(_ s: String, _ size: CGFloat = 20, _ color: Color = Th.ink) -> some View {
    Text(verbatim: s).font(Fonts.head(size)).tracking(size * BarlowFix.head).foregroundColor(color)
        .fixedSize(horizontal: false, vertical: true)
        .multilineTextAlignment(.leading)
}

/// Display: condensed bold, UPPER, lines 1.08 em, with WinUI's tight line bounds: the box starts at
/// the cap top of the first line and every line is 1.08 em tall.
func Display(_ s: String, _ size: CGFloat, _ color: Color = Th.ink, tracking: CGFloat = 0) -> some View {
    let natural = Fonts.displayNS(size)
    let lineH = natural.ascender - natural.descender + natural.leading
    let above = max(0, natural.ascender - natural.capHeight)
    return Text(verbatim: Fmt.upper(s)).font(Fonts.display(size)).tracking(size * (tracking + BarlowFix.display)).foregroundColor(color)
        .lineSpacing(size * 1.08 - lineH)
        .fixedSize(horizontal: false, vertical: true)
        .multilineTextAlignment(.leading)
        .padding(.top, -above)
        .padding(.bottom, size * 1.08 - (lineH - above))
}

extension View {
    /// Clamp(n): at most n lines with a trailing ellipsis.
    func clamp(_ n: Int) -> some View { lineLimit(n).truncationMode(.tail) }
    func selectable() -> some View { textSelection(.enabled) }
}

// MARK: icons (§2)

struct Icon: Hashable {
    let name: String
    static let desk = Icon(name: "newspaper")
    static let megaphone = Icon(name: "megaphone")
    static let library = Icon(name: "books.vertical")
    static let folder = Icon(name: "folder")
    static let package = Icon(name: "archivebox")
    static let chip = Icon(name: "cpu")
    static let diagnostic = Icon(name: "waveform.path.ecg.rectangle")
    static let add = Icon(name: "plus")
    static let cancel = Icon(name: "xmark")
    static let more = Icon(name: "ellipsis")
    static let video = Icon(name: "video")
    static let pin = Icon(name: "pin")
    static let stop = Icon(name: "stop")
    static let link = Icon(name: "link")
    static let zoomOut = Icon(name: "minus.magnifyingglass")
    static let fullScreen = Icon(name: "arrow.up.left.and.arrow.down.right")
    static let leaveFullScreen = Icon(name: "arrow.down.right.and.arrow.up.left")
    static let search = Icon(name: "magnifyingglass")
    static let attach = Icon(name: "paperclip")
    static let back = Icon(name: "arrow.left")
    static let refresh = Icon(name: "arrow.clockwise")
    static let lock = Icon(name: "lock")
    static let star = Icon(name: "star")
    static let starFill = Icon(name: "star.fill")
    static let checkbox = Icon(name: "checkmark.square")
    static let check = Icon(name: "checkmark")
    static let delete = Icon(name: "trash")
    static let save = Icon(name: "square.and.arrow.down")
    static let play = Icon(name: "play")
    static let mapPin = Icon(name: "mappin.and.ellipse")
    static let globe = Icon(name: "globe")
    static let restore = Icon(name: "arrow.counterclockwise")
    static let contact = Icon(name: "person")
    static let unlock = Icon(name: "lock.open")
    static let calendar = Icon(name: "calendar")
    static let eye = Icon(name: "eye")
    static let bank = Icon(name: "building.columns")
    static let folderOpen = Icon(name: "folder")
    static let download = Icon(name: "arrow.down.to.line")
    static let zoomIn = Icon(name: "plus.magnifyingglass")
    static let document = Icon(name: "doc")
    static let openNew = Icon(name: "arrow.up.forward.square")
    static let rename = Icon(name: "character.cursor.ibeam")
    static let importIcon = Icon(name: "square.and.arrow.down.on.square")
    static let characters = Icon(name: "character")
    static let cut = Icon(name: "scissors")
    static let copy = Icon(name: "doc.on.doc")
    static let font = Icon(name: "textformat")
    static let audio = Icon(name: "music.note")
    static let openFile = Icon(name: "doc.badge.arrow.up")
    static let sync = Icon(name: "externaldrive.badge.timemachine")
    static let fit = Icon(name: "viewfinder")
    static let checklist = Icon(name: "checklist")
    static let chevronDown = Icon(name: "chevron.down")
    static let chevronUp = Icon(name: "chevron.up")
    static let edit = Icon(name: "pencil")
    static let export = Icon(name: "square.and.arrow.up")
    static let lightbulb = Icon(name: "lightbulb")
    static let unknown = Icon(name: "questionmark.circle")
    static let help = Icon(name: "questionmark")
    static let undo = Icon(name: "arrow.uturn.backward")
    // Activity drawer states (ui.md 4.5): Windows Clock U+E823 and Warning U+E7BA.
    static let clock = Icon(name: "clock")
    static let warning = Icon(name: "exclamationmark.triangle")
    // Know your desk (guide.md 2.6): done and not done.
    static let guideDone = Icon(name: "checkmark.circle.fill")
    static let guideOpen = Icon(name: "circle")
}

func Glyph(_ icon: Icon, _ size: CGFloat = 14, _ color: Color? = nil) -> some View {
    Image(systemName: icon.name).font(.system(size: size)).foregroundColor(color)
}

// MARK: layout helpers (§1.3)

/// Row(gap): horizontal, children vertically centred.
struct Row<Content: View>: View {
    var gap: CGFloat = 8
    @ViewBuilder var content: () -> Content
    init(_ gap: CGFloat = 8, @ViewBuilder _ content: @escaping () -> Content) { self.gap = gap; self.content = content }
    var body: some View { HStack(alignment: .center, spacing: gap, content: content) }
}

/// Column(gap): vertical, children stretch to the column width.
struct Col<Content: View>: View {
    var gap: CGFloat = 8
    @ViewBuilder var content: () -> Content
    init(_ gap: CGFloat = 8, @ViewBuilder _ content: @escaping () -> Content) { self.gap = gap; self.content = content }
    var body: some View {
        VStack(alignment: .leading, spacing: gap, content: content).frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Split(left, right, gap = 12): left fills, right hugs.
struct Split<L: View, R: View>: View {
    var gap: CGFloat = 12
    var alignment: VerticalAlignment = .center
    @ViewBuilder var left: () -> L
    @ViewBuilder var right: () -> R
    init(gap: CGFloat = 12, alignment: VerticalAlignment = .center, @ViewBuilder _ left: @escaping () -> L, @ViewBuilder right: @escaping () -> R) {
        self.gap = gap; self.alignment = alignment; self.left = left; self.right = right
    }
    var body: some View {
        HStack(alignment: alignment, spacing: gap) {
            left().frame(maxWidth: .infinity, alignment: .leading)
            right().fixedSize()
        }
    }
}

/// Flow(gap): wrapping row; each line as tall as its tallest child, children centred in it.
struct Flow: Layout {
    var gap: CGFloat = 8

    func sizes(_ subviews: Subviews, width: CGFloat) -> [LSize] {
        subviews.map {
            let s = $0.sizeThatFits(ProposedViewSize(width: width.isFinite ? width : nil, height: nil))
            return LSize(Double(min(s.width, width)), Double(s.height))
        }
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let r = Layouts.flow(sizes(subviews, width: width), width: Double(width), gap: Double(gap))
        return CGSize(width: proposal.width ?? CGFloat(r.size.width), height: CGFloat(r.size.height))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let r = Layouts.flow(sizes(subviews, width: bounds.width), width: Double(bounds.width), gap: Double(gap))
        for (i, s) in subviews.enumerated() {
            let f = r.frames[i]
            s.place(at: CGPoint(x: bounds.minX + CGFloat(f.x), y: bounds.minY + CGFloat(f.y)), anchor: .topLeading,
                    proposal: ProposedViewSize(width: CGFloat(f.width), height: CGFloat(f.height)))
        }
    }
}

/// MainSide(main, side, sideWidth, sideFirst): main `*` and side `sideWidth`, gap 20; one column
/// (row gap 18) when narrower than sideWidth + 440. Exactly two subviews: main, then side.
struct MainSideLayout: Layout {
    var sideWidth: CGFloat
    var sideFirst = false

    func compact(_ w: CGFloat) -> Bool { Layouts.mainSideCompact(width: Double(w), sideWidth: Double(sideWidth)) }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard subviews.count == 2 else { return .zero }
        let w = proposal.width ?? 1000
        if compact(w) {
            let a = subviews[0].sizeThatFits(ProposedViewSize(width: w, height: nil))
            let b = subviews[1].sizeThatFits(ProposedViewSize(width: w, height: nil))
            return CGSize(width: w, height: a.height + 18 + b.height)
        }
        let a = subviews[0].sizeThatFits(ProposedViewSize(width: max(0, w - sideWidth - 20), height: nil))
        let b = subviews[1].sizeThatFits(ProposedViewSize(width: sideWidth, height: nil))
        return CGSize(width: w, height: max(a.height, b.height))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard subviews.count == 2 else { return }
        let w = bounds.width
        if compact(w) {
            let first = sideFirst ? subviews[1] : subviews[0], second = sideFirst ? subviews[0] : subviews[1]
            let a = first.sizeThatFits(ProposedViewSize(width: w, height: nil))
            first.place(at: bounds.origin, anchor: .topLeading, proposal: ProposedViewSize(width: w, height: a.height))
            let b = second.sizeThatFits(ProposedViewSize(width: w, height: nil))
            second.place(at: CGPoint(x: bounds.minX, y: bounds.minY + a.height + 18), anchor: .topLeading,
                         proposal: ProposedViewSize(width: w, height: b.height))
        } else {
            let mw = max(0, w - sideWidth - 20)
            let a = subviews[0].sizeThatFits(ProposedViewSize(width: mw, height: nil))
            subviews[0].place(at: bounds.origin, anchor: .topLeading, proposal: ProposedViewSize(width: mw, height: a.height))
            let b = subviews[1].sizeThatFits(ProposedViewSize(width: sideWidth, height: nil))
            subviews[1].place(at: CGPoint(x: bounds.maxX - sideWidth, y: bounds.minY), anchor: .topLeading,
                              proposal: ProposedViewSize(width: sideWidth, height: b.height))
        }
    }
}

struct MainSide<M: View, S: View>: View {
    var sideWidth: CGFloat
    var sideFirst = false
    @ViewBuilder var main: () -> M
    @ViewBuilder var side: () -> S
    init(_ sideWidth: CGFloat, sideFirst: Bool = false, @ViewBuilder main: @escaping () -> M, @ViewBuilder side: @escaping () -> S) {
        self.sideWidth = sideWidth; self.sideFirst = sideFirst; self.main = main; self.side = side
    }
    var body: some View {
        MainSideLayout(sideWidth: sideWidth, sideFirst: sideFirst) {
            main().frame(maxWidth: .infinity, alignment: .topLeading)
            side().frame(maxWidth: .infinity, alignment: .topLeading)
        }
    }
}

/// Lays out children in N equal columns with a gap, as many rows as needed.
struct EqualGrid: Layout {
    var columns: Int
    var gap: CGFloat
    var rowGap: CGFloat
    var equalHeights = false

    func cellWidth(_ w: CGFloat) -> CGFloat { max(0, (w - gap * CGFloat(columns - 1)) / CGFloat(max(1, columns))) }

    func rows(_ subviews: Subviews, _ cw: CGFloat) -> [CGFloat] {
        var heights: [CGFloat] = []
        var i = 0
        while i < subviews.count {
            let slice = subviews[i..<min(subviews.count, i + columns)]
            heights.append(slice.map { $0.sizeThatFits(ProposedViewSize(width: cw, height: nil)).height }.max() ?? 0)
            i += columns
        }
        if equalHeights, let m = heights.max() { heights = heights.map { _ in m } }
        return heights
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let w = proposal.width ?? 600
        let hs = rows(subviews, cellWidth(w))
        return CGSize(width: w, height: hs.reduce(0, +) + rowGap * CGFloat(max(0, hs.count - 1)))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let cw = cellWidth(bounds.width)
        let hs = rows(subviews, cw)
        var y = bounds.minY
        for (r, h) in hs.enumerated() {
            for c in 0..<columns {
                let i = r * columns + c
                guard i < subviews.count else { break }
                subviews[i].place(at: CGPoint(x: bounds.minX + CGFloat(c) * (cw + gap), y: y), anchor: .topLeading,
                                  proposal: ProposedViewSize(width: cw, height: h))
            }
            y += h + rowGap
        }
    }
}

// MARK: surfaces (§1.4)

struct Card<Content: View>: View {
    var padding: CGFloat = 16
    var border: Color = Th.edge
    @ViewBuilder var content: () -> Content
    init(_ padding: CGFloat = 16, border: Color = Th.edge, @ViewBuilder _ content: @escaping () -> Content) {
        self.padding = padding; self.border = border; self.content = content
    }
    var body: some View {
        content()
            .frame(maxWidth: .infinity, alignment: .topLeading)
            .padding(padding + 1) // + the 1px border, which WinUI lays out outside the padding
            .background(RoundedRectangle(cornerRadius: 6).fill(Th.surface))
            .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(border, lineWidth: 1))
    }
}

/// A Card with a 3px bar of colour on its left edge, inset 6 top and bottom.
struct Spine<Content: View>: View {
    var color: Color
    var padding: CGFloat = 16
    @ViewBuilder var content: () -> Content
    init(_ color: Color, padding: CGFloat = 16, @ViewBuilder _ content: @escaping () -> Content) {
        self.color = color; self.padding = padding; self.content = content
    }
    var body: some View {
        Card(padding) { content() }
            .overlay(alignment: .leading) {
                RoundedRectangle(cornerRadius: 2).fill(color).frame(width: 3).padding(.vertical, 6)
            }
    }
}

/// Chip(text, colour = muted, filled = false).
struct Chip: View {
    var text: String
    var color: Color = Th.muted
    var filled = false
    init(_ text: String, _ color: Color = Th.muted, filled: Bool = false) { self.text = text; self.color = color; self.filled = filled }
    var body: some View {
        Text(verbatim: Fmt.upper(text)).font(Fonts.mono(10.5)).tracking(10.5 * 0.07).foregroundColor(color)
            .lineLimit(1).monoLine(10.5).fixedSize()
            .padding(EdgeInsets(top: 3, leading: 8, bottom: 4, trailing: 8)) // [7, 2, 7, 3] + the 1px border
            .background(RoundedRectangle(cornerRadius: 3).fill(color.opacity(filled ? 0.2 : 0.07)))
            .overlay(RoundedRectangle(cornerRadius: 3).strokeBorder(color.opacity(0.45), lineWidth: 1))
    }
}

struct Dot: View {
    var color: Color
    var size: CGFloat = 8
    init(_ color: Color, _ size: CGFloat = 8) { self.color = color; self.size = size }
    var body: some View { Circle().fill(color).frame(width: size, height: size) }
}

/// SectionTitle(title, trailing): Head 19 + trailing; padding bottom 8; 1px edge bottom border.
struct SectionTitle<T: View>: View {
    var title: String
    @ViewBuilder var trailing: () -> T
    init(_ title: String, @ViewBuilder trailing: @escaping () -> T) { self.title = title; self.trailing = trailing }
    var body: some View {
        Split { Head(title, 19) } right: { trailing() }
            .padding(.bottom, 8)
            .overlay(alignment: .bottom) { Rectangle().fill(Th.edge).frame(height: 1) }
    }
}

extension SectionTitle where T == EmptyView {
    init(_ title: String) { self.init(title) { EmptyView() } }
}

/// Count(n): Label "00", red, 13.
func Count(_ n: Int) -> some View { Lbl(Fmt.two(n), Th.red, 13).fixedSize() }

/// Empty(glyph, title, body, buttons…).
struct EmptyState<B: View>: View {
    var icon: Icon
    var title: String
    var text: String
    @ViewBuilder var buttons: () -> B
    init(_ icon: Icon, _ title: String, _ text: String, @ViewBuilder buttons: @escaping () -> B) {
        self.icon = icon; self.title = title; self.text = text; self.buttons = buttons
    }
    var body: some View {
        Card {
            VStack(spacing: 10) {
                Glyph(icon, 30, Th.red)
                Head(title, 21).multilineTextAlignment(.center)
                Text(verbatim: text).font(Fonts.ui(14)).foregroundColor(Th.muted).multilineTextAlignment(.center)
                    .frame(maxWidth: 440).fixedSize(horizontal: false, vertical: true)
                HStack(spacing: 8) { buttons() }
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 22)
        }
    }
}

extension EmptyState where B == EmptyView {
    init(_ icon: Icon, _ title: String, _ text: String) { self.init(icon, title, text) { EmptyView() } }
}

/// PageTitle(title, subtitle, actions…).
struct PageTitle<A: View>: View {
    var title: String
    var subtitle: String
    @ViewBuilder var actions: () -> A
    init(_ title: String, _ subtitle: String, @ViewBuilder actions: @escaping () -> A) {
        self.title = title; self.subtitle = subtitle; self.actions = actions
    }
    var body: some View {
        Split(alignment: .bottom) {
            VStack(alignment: .leading, spacing: 4) {
                Display(title, 38)
                Txt(subtitle, 14, Th.muted)
            }
        } right: {
            HStack(spacing: 8) { actions() }
        }
    }
}

extension PageTitle where A == EmptyView {
    init(_ title: String, _ subtitle: String) { self.init(title, subtitle) { EmptyView() } }
}

/// Banner(image, content, minHeight).
struct Banner<Content: View>: View {
    var image: String
    var minHeight: CGFloat
    @ViewBuilder var content: () -> Content
    init(_ image: String, minHeight: CGFloat, @ViewBuilder _ content: @escaping () -> Content) {
        self.image = image; self.minHeight = minHeight; self.content = content
    }
    var body: some View {
        content()
            .padding(EdgeInsets(top: 22, leading: 26, bottom: 22, trailing: 26))
            .frame(maxWidth: .infinity, minHeight: minHeight, alignment: .leading)
            .background {
                GeometryReader { geo in
                    ZStack(alignment: .trailing) {
                        if let img = Art.image(image) {
                            Image(nsImage: img).resizable().aspectRatio(contentMode: .fill)
                                .frame(width: geo.size.width, height: geo.size.height, alignment: .trailing)
                                .clipped()
                        }
                        LinearGradient(stops: Art.bannerStops, startPoint: .leading, endPoint: .trailing)
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Th.edge, lineWidth: 1))
    }
}

/// Sheet: vertical scroller with a column (gap 18, padding [28, 24, 28, 36], max width 1320, centred).
struct Sheet<Content: View>: View {
    @EnvironmentObject var app: AppModel
    @ViewBuilder var content: () -> Content
    init(@ViewBuilder _ content: @escaping () -> Content) { self.content = content }
    var body: some View {
        ScrollView(.vertical) {
            VStack(alignment: .leading, spacing: 18) { content() }
                .padding(EdgeInsets(top: 24, leading: 28, bottom: 36, trailing: 28))
                .frame(maxWidth: 1320)
                .frame(maxWidth: .infinity)
        }
        .scrollIndicators(.automatic)
        .id(app.navToken)
    }
}

/// Art in macos/Resources/assets and shared/design.
enum Art {
    static var cache: [String: NSImage] = [:]
    static func image(_ name: String) -> NSImage? {
        if let i = cache[name] { return i }
        let url = SharedFiles.resource("assets/" + name) ?? SharedFiles.url("design/" + name)
        guard let u = url, let img = NSImage(contentsOf: u) else { return nil }
        cache[name] = img
        return img
    }

    static var bannerStops: [Gradient.Stop] {
        let stops = (Th.tokens.value("color.misc.bannerFade.stops") as? [[String: Any]]) ?? []
        return stops.map {
            Gradient.Stop(color: Color(RGBA(hex: $0["color"] as? String ?? "") ?? .missing),
                          location: CGFloat(($0["offset"] as? NSNumber)?.doubleValue ?? 0))
        }
    }

    /// Files on disk, cached by path.
    static func file(_ path: String) -> NSImage? {
        if let i = cache["file:" + path] { return i }
        guard let img = NSImage(contentsOfFile: path) else { return nil }
        cache["file:" + path] = img
        return img
    }
}
