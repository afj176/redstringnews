// The case board without drawing (spec/ui.md §9.3–9.6): which papers exist, in which order,
// where they hang, which strings join them and how the yarn sags.
import Foundation

public enum BoardPaper: Hashable, Sendable {
    case clipping(Article)
    case claim(index: Int, claim: Claim, state: String)
    case question(String)
    /// A person named in the case meta (legal set) or a figure of another kind (legal nil).
    case portrait(name: String, kind: String, role: String, figure: Figure?, legal: String?)
    case polaroid(Exhibit)
}

public struct BoardNode: Hashable, Sendable {
    public let id: String
    /// claim, source, question, person, subject, exhibit
    public let kind: String
    public let width: Double
    public let paper: BoardPaper
    public var x: Double = 0
    public var y: Double = 0
    public var pinX: Double { x + width / 2 }
    public var pinY: Double { y + 9 }
    public var tilt: Double { BoardPlan.tilt(id) }
}

public struct BoardString: Hashable, Sendable {
    public let from: Int, to: Int, lead: Bool
    /// For a lead (board.md §1): its layer's colour, its width by confidence, and solid once accepted.
    public var color: RGBA? = nil
    public var width: Double = 2
    public var accepted = false
}

public struct BoardPlan: Sendable {
    public static let wide: Double = 1210
    public static let minZoom = 0.35, maxZoom = 1.6, fitMaxZoom = 1.15
    /// Fit's upper clamp in full screen, so the cork fills a wide screen (ui.md 9.2).
    public static let fullFitMaxZoom = 1.6

    public var nodes: [BoardNode] = []
    public var strings: [BoardString] = []
    public var canvasHeight: Double = 820

    public static func tilt(_ id: String) -> Double { Double(fnv1a(id + "tilt") % 70) / 10 - 3.5 }

    public static func pinColor(kind: String, palette: PaperPalette) -> RGBA {
        switch kind {
        case "claim": return palette.pinClaim
        case "source": return palette.pinSource
        case "question": return palette.pinQuestion
        case "person": return palette.pinPerson
        case "exhibit": return palette.pinExhibit
        default: return palette.pinSubject
        }
    }

    /// Builds the nodes in creation order, ties them, adds lead strings, then lays them out.
    public init(file: CaseFile, article: (Int64) -> Article, exhibits: [Exhibit], figures: [Figure],
                leads: [BoardLead], nameKey: (String) -> String) {
        let claims = file.draft.claims
        var cited: [Int64] = []
        for c in claims where !cited.contains(c.source) { cited.append(c.source) }
        var sourceIndex: [Int64: Int] = [:]
        func add(_ id: String, _ kind: String, _ paper: BoardPaper, _ width: Double) -> Int {
            nodes.append(BoardNode(id: id, kind: kind, width: width, paper: paper))
            return nodes.count - 1
        }
        func tie(_ a: Int, _ b: Int) { strings.append(BoardString(from: a, to: b, lead: false)) }
        for id in cited { sourceIndex[id] = add("s\(id)", "source", .clipping(article(id)), 278) }
        var claimNodes: [Int] = []
        for (i, c) in claims.enumerated() {
            let n = add("c\(i)", "claim", .claim(index: i, claim: c, state: file.meta.state(i)), 248)
            claimNodes.append(n)
            if let s = sourceIndex[c.source] { tie(n, s) }
        }
        if !file.draft.openQuestion.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            _ = add("q", "question", .question(file.draft.openQuestion), 224)
        }
        func contains(_ hay: String, _ needle: String) -> Bool { hay.range(of: needle, options: .caseInsensitive) != nil }
        func connect(_ node: Int, _ name: String) {
            var tied = false
            for (j, c) in claims.enumerated() where contains(c.text + " " + c.quote, name) {
                tie(node, claimNodes[j])
                tied = true
            }
            if tied { return }
            for id in cited {
                let a = article(id)
                if contains(a.title + " " + a.body, name), let s = sourceIndex[id] {
                    tie(node, s)
                    break
                }
            }
        }
        var named = Set<String>()
        for p in file.meta.people {
            named.insert(p.name.lowercased())
            let figure = figures.first { $0.name.caseInsensitiveCompare(p.name) == .orderedSame }
            let n = add("p" + p.name, "person",
                        .portrait(name: p.name, kind: "person", role: p.role, figure: figure, legal: p.legal),
                        figure?.hasPicture == true ? 232 : 224)
            connect(n, p.name)
        }
        for f in figures where f.kind != "person" && !named.contains(f.name.lowercased()) {
            let n = add("f" + f.name, "subject", .portrait(name: f.name, kind: f.kind, role: f.role, figure: f, legal: nil),
                        f.hasPicture ? 232 : 224)
            connect(n, f.name)
        }
        for e in exhibits {
            if let s = sourceIndex[e.source] { tie(add("e\(e.id)", "exhibit", .polaroid(e), 206), s) }
        }
        let snapshot = nodes
        func subject(_ name: String) -> Int? {
            let key = nameKey(name)
            return snapshot.firstIndex { ($0.kind == "person" || $0.kind == "subject") && nameKey(String($0.id.dropFirst())) == key }
        }
        for lead in leads {
            guard let from = subject(lead.a), let to = subject(lead.b), from != to else { continue }
            if strings.contains(where: { $0.lead && (($0.from == from && $0.to == to) || ($0.from == to && $0.to == from)) }) { continue }
            strings.append(BoardString(from: from, to: to, lead: true, color: lead.color, width: lead.width, accepted: lead.accepted))
        }
        arrange(file.meta.layout)
    }

    /// Automatic layout (§9.5), then saved positions override.
    public mutating func arrange(_ layout: [String: Spot]) {
        let lanes: [Double] = [22, 306, 616, 928]
        var floor: [Double] = [44, 70, 44, 70]
        func put(_ i: Int, _ lane: Int, _ height: Double) {
            nodes[i].x = lanes[lane] + Double(fnv1a(nodes[i].id) % 13)
            nodes[i].y = floor[lane]
            floor[lane] += height + 26
        }
        var side: [Int: Int] = [:]
        let sources = nodes.indices.filter { nodes[$0].kind == "source" }
        for (i, s) in sources.enumerated() {
            side[s] = i % 2
            put(s, 1 + i % 2, 250)
        }
        for c in nodes.indices where nodes[c].kind == "claim" {
            let source = strings.first { $0.from == c && !$0.lead }?.to
            var lane = (source.flatMap { side[$0] } ?? 0) == 0 ? 0 : 3
            if floor[lane] > floor[3 - lane] + 300 { lane = 3 - lane }
            put(c, lane, 218)
        }
        for n in nodes.indices where nodes[n].kind != "claim" && nodes[n].kind != "source" {
            let low = floor.min() ?? 0
            let lane = floor.firstIndex(of: low) ?? 0
            let k = nodes[n].kind
            put(n, lane, k == "exhibit" ? 250 : k == "question" ? 220 : nodes[n].width == 232 ? 390 : 270)
        }
        for n in nodes.indices {
            if let spot = layout[nodes[n].id] {
                nodes[n].x = BoardPlan.clamp(spot.x, 4, BoardPlan.wide - nodes[n].width - 4)
                nodes[n].y = max(4, spot.y)
            }
        }
        let maxFloor = floor.max() ?? 0
        canvasHeight = max(max(820, maxFloor + 120), nodes.isEmpty ? 0 : (nodes.map(\.y).max() ?? 0) + 320)
    }

    public static func clamp(_ v: Double, _ lo: Double, _ hi: Double) -> Double { min(max(v, lo), max(lo, hi)) }

    /// Move a node by (dx, dy) with the drag clamps.
    public mutating func move(_ i: Int, dx: Double, dy: Double) {
        nodes[i].x = BoardPlan.clamp(nodes[i].x + dx, 4, BoardPlan.wide - nodes[i].width - 4)
        nodes[i].y = BoardPlan.clamp(nodes[i].y + dy, 4, canvasHeight - 80)
    }

    public var layout: [String: Spot] {
        var d: [String: Spot] = [:]
        for n in nodes { d[n.id] = Spot(x: n.x, y: n.y) }
        return d
    }

    /// Fit zoom: clamp(viewer width / 1210, 0.35, top); top is 1.15, or 1.6 in full screen.
    public static func fitZoom(viewerWidth: Double, full: Bool = false) -> Double {
        clamp(viewerWidth / wide, minZoom, full ? fullFitMaxZoom : fitMaxZoom)
    }

    /// Cover: the canvas reaches the bottom of the viewer.
    public mutating func cover(viewerWidth: Double, viewerHeight: Double, full: Bool = false) {
        canvasHeight = max(canvasHeight, viewerHeight / BoardPlan.fitZoom(viewerWidth: viewerWidth, full: full))
    }

    /// Quadratic curve with the control point at the midpoint shifted down by the sag.
    public static func curve(ax: Double, ay: Double, bx: Double, by: Double, dx: Double = 0, dy: Double = 0)
        -> (start: (Double, Double), control: (Double, Double), end: (Double, Double)) {
        let length = ((ax - bx) * (ax - bx) + (ay - by) * (ay - by)).squareRoot()
        let sag = clamp(length * 0.1, 10, 46)
        return ((ax + dx, ay + dy), ((ax + bx) / 2 + dx, (ay + by) / 2 + sag + dy), (bx + dx, by + dy))
    }

    /// Filter combo → kind kept at full opacity ("" = everything).
    public static let filterKinds = ["", "claim", "source", "exhibit", "person", "subject"]
}
