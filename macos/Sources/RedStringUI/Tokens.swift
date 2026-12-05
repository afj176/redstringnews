// Design tokens from shared/design/tokens.json, loaded once at start-up. Nothing in the
// interface hard-codes a colour: every colour is read here by its token path.
import Foundation

/// A colour as 0...1 components (sRGB).
public struct RGBA: Equatable, Hashable, Sendable {
    public var r: Double, g: Double, b: Double, a: Double
    public init(r: Double, g: Double, b: Double, a: Double = 1) { self.r = r; self.g = g; self.b = b; self.a = a }

    /// '#RRGGBB' or '#RRGGBBAA' (alpha last).
    public init?(hex: String) {
        var s = hex.trimmingCharacters(in: .whitespaces)
        if s.hasPrefix("#") { s.removeFirst() }
        guard s.count == 6 || s.count == 8, let v = UInt64(s, radix: 16) else { return nil }
        if s.count == 6 {
            r = Double((v >> 16) & 0xFF) / 255; g = Double((v >> 8) & 0xFF) / 255; b = Double(v & 0xFF) / 255; a = 1
        } else {
            r = Double((v >> 24) & 0xFF) / 255; g = Double((v >> 16) & 0xFF) / 255; b = Double((v >> 8) & 0xFF) / 255
            a = Double(v & 0xFF) / 255
        }
    }

    public func opacity(_ o: Double) -> RGBA { RGBA(r: r, g: g, b: b, a: a * o) }

    /// The pin gradient's dark stop: each 8-bit channel × 2 / 5 with integer division (ui.md §9.6).
    public var pinDark: RGBA {
        func ch(_ x: Double) -> Double { Double(Int((x * 255).rounded()) * 2 / 5) / 255 }
        return RGBA(r: ch(r), g: ch(g), b: ch(b), a: a)
    }

    /// Visible fallback for a token that failed to load, so a missing token is obvious.
    public static let missing = RGBA(r: 1, g: 0, b: 1)
}

public final class Tokens: @unchecked Sendable {
    public static let shared = Tokens()
    public let json: [String: Any]

    public init(data: Data? = nil) {
        let d = data ?? SharedFiles.data("design/tokens.json") ?? Data()
        json = (try? JSONSerialization.jsonObject(with: d) as? [String: Any]) ?? [:]
    }

    /// The value at a dotted path, e.g. "color.palette.bg". A path segment may itself contain
    /// dots only when it matches a key exactly (font size keys like "10.5").
    public func value(_ path: String) -> Any? {
        var node: Any? = json
        var parts = path.split(separator: ".").map(String.init)
        while !parts.isEmpty {
            guard let dict = node as? [String: Any] else { return nil }
            // Longest key match first (handles keys with dots).
            var matched = false
            for n in stride(from: parts.count, through: 1, by: -1) {
                let key = parts[0..<n].joined(separator: ".")
                if let next = dict[key] {
                    node = next
                    parts.removeFirst(n)
                    matched = true
                    break
                }
            }
            if !matched { return nil }
        }
        return node
    }

    public func color(_ path: String) -> RGBA {
        let v = value(path)
        if let s = v as? String, let c = RGBA(hex: s) { return c }
        if let d = v as? [String: Any] {
            if let s = d["hex"] as? String, let c = RGBA(hex: s) { return c }
            if let s = d["color"] as? String, let c = RGBA(hex: s) { return c }
        }
        return .missing
    }

    public func number(_ path: String, _ fallback: Double = 0) -> Double {
        if let n = value(path) as? NSNumber { return n.doubleValue }
        if let n = value(path) as? Double { return n }
        if let n = value(path) as? Int { return Double(n) }
        return fallback
    }

    public func numbers(_ path: String) -> [Double] {
        if let a = value(path) as? [Any] {
            return a.compactMap { ($0 as? NSNumber)?.doubleValue ?? ($0 as? Double) ?? ($0 as? Int).map(Double.init) }
        }
        return []
    }

    /// A 4-value WinUI thickness [left, top, right, bottom], or one number for all four.
    public func inset(_ path: String) -> Inset {
        let a = numbers(path)
        if a.count == 4 { return Inset(a[0], a[1], a[2], a[3]) }
        let n = number(path)
        return Inset(n, n, n, n)
    }
}

/// WinUI Thickness order: left, top, right, bottom.
public struct Inset: Equatable, Sendable {
    public var left: Double, top: Double, right: Double, bottom: Double
    public init(_ l: Double, _ t: Double, _ r: Double, _ b: Double) { left = l; top = t; right = r; bottom = b }
    public init(_ all: Double) { self.init(all, all, all, all) }
}

/// Named colours read from the tokens. The names follow spec/ui.md and tokens.json.
public struct Palette: Sendable {
    public let bg, chrome, surface, raised, edge, ink, soft, muted, yarn, red, amber, green, blue, paperInk, clear: RGBA
    public let selectedBg, selectedHoverBg, selectedBorder, tileHoverBorder: RGBA
    public let accentFill, caseListBg, exportPreviewBg, thumbButtonBg, yearBar, yearBarHover, trackDot: RGBA
    public let cautionBg, cautionBorder, recommendedBorder: RGBA
    public let white: RGBA

    public init(_ t: Tokens = .shared) {
        func p(_ n: String) -> RGBA { t.color("color.palette." + n) }
        bg = p("bg"); chrome = p("chrome"); surface = p("surface"); raised = p("raised"); edge = p("edge")
        ink = p("ink"); soft = p("soft"); muted = p("muted"); yarn = p("yarn"); red = p("red"); amber = p("amber")
        green = p("green"); blue = p("blue"); paperInk = p("paperInk"); clear = p("clear")
        selectedBg = t.color("color.selection.selectedBg"); selectedHoverBg = t.color("color.selection.selectedHoverBg")
        selectedBorder = t.color("color.selection.selectedBorder"); tileHoverBorder = t.color("color.selection.tileHoverBorder")
        accentFill = t.color("color.accentRamp.accentFillDefault")
        caseListBg = t.color("color.misc.caseListBg"); exportPreviewBg = t.color("color.misc.exportPreviewBg")
        thumbButtonBg = t.color("color.misc.thumbButtonBg"); yearBar = t.color("color.misc.yearBar")
        yearBarHover = t.color("color.misc.yearBarHover"); trackDot = t.color("color.misc.trackPeopleDot")
        cautionBg = t.color("color.misc.cautionBannerBg"); cautionBorder = t.color("color.misc.cautionBannerBorder")
        recommendedBorder = t.color("color.misc.recommendedCardBorder")
        white = t.color("color.titleBar.captionButtonHoverForeground")
    }
}

/// Paper colours on the board and archive tiles (`color.paper`, `color.board`).
public struct PaperPalette: Sendable {
    public let archiveBg, archiveHover, archiveBorder, headline, body, idRed, dateBrown, rule: RGBA
    public let claimBg, clippingBg, stickyBg, stickyLabel, photoMount, photoWell, unconfirmedBg, photoCredit: RGBA
    public let noPicBg, noPicBorder, noPicWell, noPicGlyph, polaroidBg, polaroidNoImage: RGBA
    public let stampVerified, stampDisputed, stampUnverified, legalCleared, legalFlagged, legalPending: RGBA
    public let frame, viewerBg, toolbarBg, corkBase: RGBA
    public let pinClaim, pinSource, pinQuestion, pinPerson, pinSubject, pinExhibit: RGBA
    public let yarnShadow, yarnMain, yarnFiber, yarnHot, leadMain, leadShadow, leadHot: RGBA
    public let yarnShadowWidth, yarnMainWidth, yarnFiberWidth, leadMainWidth, leadShadowWidth, dimOpacity: Double
    public let yarnShadowOffset, yarnFiberOffset: [Double]
    public let leadDash, leadShadowDash: [Double]

    public init(_ t: Tokens = .shared) {
        func p(_ n: String) -> RGBA { t.color("color.paper." + n) }
        archiveBg = p("archiveTileBg"); archiveHover = p("archiveTileHover"); archiveBorder = p("archiveTileBorder")
        headline = p("headlineInk"); body = p("bodyInk"); idRed = p("idRed"); dateBrown = p("dateBrown"); rule = p("ruleColor")
        claimBg = p("claimNoteBg"); clippingBg = p("clippingBg"); stickyBg = p("stickyBg"); stickyLabel = p("stickyLabel")
        photoMount = p("photoMountBg"); photoWell = p("photoWellBg"); unconfirmedBg = p("unconfirmedBadgeBg"); photoCredit = p("photoCredit")
        noPicBg = p("noPictureCardBg"); noPicBorder = p("noPictureCardBorder"); noPicWell = p("noPictureWellBg"); noPicGlyph = p("noPictureGlyph")
        polaroidBg = p("polaroidBg"); polaroidNoImage = p("polaroidNoImageBg")
        stampVerified = p("stampVerified"); stampDisputed = p("stampDisputed"); stampUnverified = p("stampUnverified")
        legalCleared = p("legalCleared"); legalFlagged = p("legalFlagged"); legalPending = p("legalPending")
        frame = t.color("color.board.frameBorder"); viewerBg = t.color("color.board.viewerBg")
        toolbarBg = t.color("color.board.toolbarBg"); corkBase = t.color("color.board.corkBase")
        pinClaim = t.color("color.board.pins.claim"); pinSource = t.color("color.board.pins.source")
        pinQuestion = t.color("color.board.pins.question"); pinPerson = t.color("color.board.pins.person")
        pinSubject = t.color("color.board.pins.subject"); pinExhibit = t.color("color.board.pins.exhibit")
        yarnShadow = t.color("color.board.yarn.shadow"); yarnMain = t.color("color.board.yarn.main")
        yarnFiber = t.color("color.board.yarn.fiber"); yarnHot = t.color("color.board.yarn.mainHot")
        leadMain = t.color("color.board.leadYarn.main"); leadShadow = t.color("color.board.leadYarn.shadow")
        leadHot = t.color("color.board.leadYarn.mainHot")
        yarnShadowWidth = t.number("color.board.yarn.shadow.width", 4.2)
        yarnMainWidth = t.number("color.board.yarn.main.width", 2.6)
        yarnFiberWidth = t.number("color.board.yarn.fiber.width", 1.1)
        leadMainWidth = t.number("color.board.leadYarn.main.width", 2)
        leadShadowWidth = t.number("color.board.leadYarn.shadow.width", 3)
        dimOpacity = t.number("color.board.yarn.dimOpacity", 0.16)
        yarnShadowOffset = t.numbers("color.board.yarn.shadow.offset")
        yarnFiberOffset = t.numbers("color.board.yarn.fiber.offset")
        leadDash = t.numbers("color.board.leadYarn.main.dash")
        leadShadowDash = t.numbers("color.board.leadYarn.shadow.dash")
    }
}

/// Button / control state colours from `components`.
public struct StateColors: Sendable {
    public let bg, fg, border: RGBA
    public init(_ t: Tokens, _ path: String) {
        bg = t.color(path + ".bg"); fg = t.color(path + ".fg"); border = t.color(path + ".border")
    }
    public init(bg: RGBA, fg: RGBA, border: RGBA) { self.bg = bg; self.fg = fg; self.border = border }
}

public struct ButtonPalette: Sendable {
    public let rest, hover, pressed, disabled: StateColors
    public init(_ t: Tokens, _ kind: String) {
        let base = "components.button." + kind
        rest = StateColors(t, base + ".rest"); hover = StateColors(t, base + ".hover")
        pressed = StateColors(t, base + ".pressed"); disabled = StateColors(t, base + ".disabled")
    }
}
