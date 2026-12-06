import XCTest
@testable import RedStringUI

final class RedStringUITests: XCTestCase {
    func testSharedFilesLoad() {
        XCTAssertNotNil(SharedFiles.root, "shared/ not found")
        XCTAssertEqual(str("shell.section.wire"), "Source wire")
        XCTAssertEqual(str("tray.settings.minimize"), "Minimizing hides the newsroom in the menu bar")
        XCTAssertEqual(str("research.body"), Strings.shared.table["research.body.macos"])
        XCTAssertEqual(Palette().bg, RGBA(hex: "#14110D"))
        XCTAssertEqual(PaperPalette().yarnMain, RGBA(hex: "#C8302AD7"))
        XCTAssertEqual(Tokens.shared.number("components.toggle.trackSize.0", -1), -1)
        XCTAssertEqual(Tokens.shared.numbers("components.toggle.trackSize"), [40, 20])
        XCTAssertEqual(Tokens.shared.inset("spacing.defaults.sheetPadding"), Inset(28, 24, 28, 36))
    }

    func testFormatting() {
        XCTAssertEqual(Fmt.n0(1234567), "1,234,567")
        XCTAssertEqual(Fmt.n0(12), "12")
        XCTAssertEqual(Fmt.bytes(Int64(1) << 30), "1.0 GB")
        XCTAssertEqual(Fmt.bytes(Double(3 << 20) / 2 * 1.0), "2 MB") // 1.5 MiB rounds away from zero
        XCTAssertEqual(Fmt.bytes(Int64(512)), "1 KB") // 0.5 KB rounds away from zero
        XCTAssertEqual(Fmt.short(1_250_000), "1.3M")
        XCTAssertEqual(Fmt.short(2000), "2K")
        XCTAssertEqual(Fmt.short(999), "999")
        XCTAssertEqual(Fmt.rsn(7), "RSN-007")
        XCTAssertEqual(Fmt.two(3), "03")
        XCTAssertEqual(Fmt.clip("abcdef", 4), "abc…")
        XCTAssertEqual(Fmt.upper("straße"), "STRAßE")
        XCTAssertEqual(plural("desk.plural.lead", 1), "1 lead")
        XCTAssertEqual(plural("desk.plural.lead", 1200), "1,200 leads")
        XCTAssertEqual(Fmt.cleanModelName("/m/Qwen3-8B-Q4_K_M-00001-of-00003.gguf"), "Qwen3-8B-Q4_K_M")
        XCTAssertEqual(Fmt.feedHost("https://feeds.bbci.co.uk/news/rss.xml"), "bbci.co.uk")
        XCTAssertEqual(Fmt.safeName("a/b:c"), "a b c")
        XCTAssertEqual(Fmt.safeName("   "), "Red String News")
        XCTAssertEqual(Fmt.eta(3725), "1h 2m")
        XCTAssertEqual(Fmt.eta(65), "1m 5s")
    }

    func testAgo() {
        let now = Fmt.parseDate("2026-12-04T12:00:00Z")!
        XCTAssertEqual(Fmt.ago("2026-12-04T11:59:30Z", now: now), "just now")
        XCTAssertEqual(Fmt.ago("2026-12-04T11:00:01Z", now: now), "59m ago")
        XCTAssertEqual(Fmt.ago("2026-12-03T12:00:01Z", now: now), "23h ago")
        XCTAssertEqual(Fmt.ago("2026-11-20T12:00:00Z", now: now), "14d ago")
        XCTAssertEqual(Fmt.ago("not a date", now: now), "not a date")
    }

    func testFlow() {
        let r = Layouts.flow([LSize(50, 10), LSize(50, 20), LSize(50, 10)], width: 110, gap: 8)
        XCTAssertEqual(r.frames[0], LRect(0, 5, 50, 10))
        XCTAssertEqual(r.frames[1], LRect(58, 0, 50, 20))
        XCTAssertEqual(r.frames[2], LRect(0, 28, 50, 10))
        XCTAssertEqual(r.size, LSize(108, 38))
    }

    func testBoard() {
        XCTAssertEqual(fnv1a(""), 2166136261)
        let t = BoardPlan.tilt("c0")
        XCTAssertTrue(t >= -3.5 && t <= 3.4)
        let a = Article(id: 1, title: "Water report removed", url: "https://example.org/a", body: "Marcus Hale", date: "2026-12-01")
        let draft = Draft(title: "T", summary: "S", claims: [Claim(text: "One", source: 1, quote: "q"), Claim(text: "Two by Marcus Hale", source: 1, quote: "")], openQuestion: "Why?")
        let c = CaseFile(id: 1, draft: draft, status: "Review", notes: "", checks: 0, model: "m", date: "", meta: CaseMeta(people: [Person(name: "Marcus Hale", role: "", legal: "pending")]))
        let plan = BoardPlan(file: c, article: { _ in a }, exhibits: [], figures: [], leads: [], nameKey: { $0.lowercased() })
        XCTAssertEqual(plan.nodes.map(\.id), ["s1", "c0", "c1", "q", "pMarcus Hale"])
        XCTAssertEqual(plan.strings.count, 3) // c0→s1, c1→s1, person→c1
        XCTAssertEqual(plan.nodes[0].y, 70)
        XCTAssertGreaterThanOrEqual(plan.canvasHeight, 820)
        XCTAssertEqual(BoardPlan.fitZoom(viewerWidth: 605), 0.5)
    }

    func testTexts() {
        XCTAssertEqual(Texts.traceLine("web · water report"), .tool("web", "water report"))
        XCTAssertEqual(Texts.traceLine("Research step 1"), .step("Research step 1"))
        XCTAssertEqual(Texts.traceLine("{\"source\":3,\"Domain\":\"x.org\",\"Title\":\"T\",\"excerpt\":\"e\"}"),
                       .excerpt(header: "Source 3 · x.org", title: "T", excerpt: "e"))
        XCTAssertEqual(Texts.traceLine("{broken"), .note("{broken"))
        XCTAssertEqual(Texts.depthIndex(""), 1)
        XCTAssertEqual(Texts.depthIndex("20"), 2)
        XCTAssertEqual(Texts.depthIndex("7"), 0)
        XCTAssertEqual(Texts.investigationMatch(50), "50+ stories on the wire match, and the investigation also searches the web and public records.")
        XCTAssertEqual(YearChart.bars(counts: [2020: 2, 2022: 4], currentYear: 2026).map(\.height), [27, 2, 54])
    }

    func testRecommendedSettings() {
        let s = ModelFit.segments(size: 40, needed: 70, total: 100, reader: 10)
        XCTAssertEqual(s.weights, 0.4, accuracy: 1e-9)
        XCTAssertEqual(s.working, 0.2, accuracy: 1e-9)
        XCTAssertEqual(s.pictures, 0.1, accuracy: 1e-9)
        let full = ModelFit.segments(size: 90, needed: 130, total: 100, reader: 20)
        XCTAssertEqual(full.weights + full.working + full.pictures, 1, accuracy: 1e-9)
        XCTAssertEqual(ModelFit.segments(size: 40, needed: 70, total: 100).pictures, 0)
        XCTAssertEqual(str("inference.recommended"), "Recommended for this Mac")
        XCTAssertEqual(str("setup.title"), "Set up for this Mac")
        XCTAssertEqual(str("setup.done"), "Set up for this Mac.")
        XCTAssertEqual(str("setup.need", ["needed": "6.0 GB", "total": "16.0 GB", "place": "GPU memory", "pictures": str("models.meter.pictures")]),
                       "About 6.0 GB of 16.0 GB GPU memory, with pictures.")
    }
}
