// The Source wire's scores on screen (scores.md 3, 4, 5, 6, 7; windows/RedString/SourcesTab.cs and
// Pages.cs): alert cards, a source's history, the groups of sources that find sources, and the
// Stories tab's side column.
import AppKit
import RedStringUI
import SwiftUI

// MARK: alerts (3.2)

enum AlertLook {
    static func color(_ kind: String) -> Color {
        switch kind {
        case "changed", "copies": return Th.amber
        case "right": return Th.green
        default: return Th.red
        }
    }
}

/// Runs an alert's action (scores.md 3.2).
@MainActor func runAlert(_ app: AppModel, _ alert: SourceAlert, _ feeds: [Feed]) {
    let feed = feeds.first { $0.id == alert.feed }
    switch alert.action {
    case "Pause it":
        app.core.feedEnabled(alert.feed, false)
        app.core.scores(force: true)
        app.draw()
    case "Follow the move":
        if let feed { app.work { try await followTheMove(app, feed) } }
    case "Open as a lead":
        app.wire.query = alert.term
        app.wire.publisher = ""
        app.wire.limit = 30
        app.wire.sources.tab = "stories"
        app.draw()
    default:
        if let feed { showHistory(app, feed) }
    }
}

/// One alert as a card: kind, title, detail, action and a dismiss (×).
struct AlertCard: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var s: SourcesState
    var alert: SourceAlert
    var feeds: [Feed]

    var body: some View {
        Card(14) {
            VStack(alignment: .leading, spacing: 4) {
                Split(gap: 6) {
                    Lbl(alert.label, AlertLook.color(alert.kind), 10.5)
                } right: {
                    IconButton(.cancel, "Dismiss") {
                        app.core.dismissAlert(alert.key)
                        app.draw()
                    }
                }
                Txt(alert.title, 13.5, Th.ink).fixedSize(horizontal: false, vertical: true)
                Txt(alert.detail, 12, Th.muted).fixedSize(horizontal: false, vertical: true)
                LinkButton(alert.action) { runAlert(app, alert, feeds) }
                    .padding(.leading, -4)
            }
        }
    }
}

// MARK: a source's history (4.3)

/// Opens a followed source's history.
@MainActor func showHistory(_ app: AppModel, _ f: Feed) {
    Task { @MainActor in
        let box = DialogBox(title: app.core.sourceName(f), primary: nil, close: "Close")
        box.maxWidth = 640
        box.scrollMaxHeight = 560
        box.content = AnyView(FeedHistory(feed: f, record: app.core.trackRecords()[f.id], stories: app.core.feedStories(f.id, 10))
            .environmentObject(app))
        _ = await app.dialogs.show(box)
    }
}

/// Opens a research source's history: its calls of the last 30 days.
@MainActor func researchHistory(_ app: AppModel, _ t: ResearchStatus) {
    Task { @MainActor in
        let box = DialogBox(title: t.name, primary: nil, close: "Close")
        box.maxWidth = 560
        box.scrollMaxHeight = 520
        box.content = AnyView(ResearchHistory(tile: t, calls: app.core.researchCalls(t.tools)).environmentObject(app))
        _ = await app.dialogs.show(box)
    }
}

/// The 12-month strip: a cell per month, coloured by its own-reporting bucket, empty months outlined.
struct MonthStrip: View {
    @EnvironmentObject var app: AppModel
    var months: [Double]

    static func color(_ bucket: String) -> Color {
        switch bucket {
        case "none": return Th.edge
        case "little": return Th.green.opacity(0.3)
        case "some": return Th.green.opacity(0.55)
        case "most": return Th.green.opacity(0.8)
        case "nearly all": return Th.green
        default: return Color.clear
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 4) {
                ForEach(Array(months.enumerated()), id: \.offset) { _, share in
                    let bucket = app.core.bucket(share)
                    RoundedRectangle(cornerRadius: 2)
                        .fill(MonthStrip.color(bucket))
                        .overlay(RoundedRectangle(cornerRadius: 2).strokeBorder(bucket == "empty" ? Th.edge : Color.clear, lineWidth: 1))
                        .frame(width: 22, height: 22)
                        .help(share < 0 ? "Nothing that month" : "\(Int((share * 100).rounded(.toNearestOrEven)))% own reporting")
                }
            }
            HStack(spacing: 8) {
                Txt("Share of its reports with own reporting:", 12, Th.muted)
                ForEach(["none", "little", "some", "most", "nearly all"], id: \.self) { b in
                    HStack(spacing: 4) {
                        RoundedRectangle(cornerRadius: 2).fill(MonthStrip.color(b)).frame(width: 10, height: 10)
                        Txt(b, 12, Th.soft).fixedSize()
                    }
                }
            }
        }
    }
}

struct HistoryStat: View {
    var value: String
    var label: String
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Txt(value, 20, Th.ink).fixedSize()
            Lbl(label, Th.muted, 11.5).fixedSize()
        }
    }
}

struct FeedHistory: View {
    @EnvironmentObject var app: AppModel
    var feed: Feed
    var record: TrackRecord?
    var stories: [Article]

    var body: some View {
        let f = feed
        let r = record
        let added = Fmt.parseDate(f.added).map { "added " + Fmt.day($0) } ?? ""
        return VStack(alignment: .leading, spacing: 14) {
            Txt(app.core.sourceJoin(SourceLook.kindTag(f.kind).text, f.meta["site"] ?? f.url, added, f.enabled ? f.status : "Paused"), 13, Th.soft)
                .fixedSize(horizontal: false, vertical: true)
            MonthStrip(months: r?.months ?? Array(repeating: -1, count: 12))
            Flow(gap: 18) {
                HistoryStat(value: "\(r?.stories ?? 0)", label: "Stories")
                HistoryStat(value: "\(r?.first ?? 0)", label: "First")
                HistoryStat(value: "\(r?.held ?? 0)", label: "Held up")
                HistoryStat(value: "\(Int(((r?.own ?? 0) * 100).rounded(.toNearestOrEven)))%", label: "Own reporting")
            }
            SectionTitle("Newest stories")
            if stories.isEmpty {
                Txt("Nothing from it yet.", 13, Th.muted)
            } else {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(stories) { a in
                        Split(gap: 10) {
                            Button { app.open(a.url) } label: {
                                Text(verbatim: a.title).font(Fonts.ui(13.5)).foregroundColor(Th.ink).lineLimit(1).truncationMode(.tail)
                            }
                            .buttonStyle(.plain)
                            .help(a.url)
                        } right: {
                            Lbl(Fmt.ago(a.date))
                        }
                    }
                }
            }
        }
        .frame(minWidth: 520, alignment: .leading)
    }
}

struct ResearchHistory: View {
    @EnvironmentObject var app: AppModel
    var tile: ResearchStatus
    var calls: [CallLine]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Txt(app.core.sourceJoin("Records", "built in, no account", tile.line1), 13, Th.soft)
            SectionTitle("Calls in the last 30 days")
            if calls.isEmpty {
                Txt("No calls in the last 30 days.", 13, Th.muted)
            } else {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(calls) { c in
                        Txt("\(app.core.when(c.at)) · \(c.ok ? "answered" : c.note)", 13, c.ok ? Th.soft : (c.note == "down" ? Th.red : Th.amber))
                    }
                }
            }
        }
        .frame(minWidth: 420, alignment: .leading)
    }
}

// MARK: sources that find sources (5, 6)

struct FindsGroups: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var s: SourcesState

    var body: some View {
        Group {
            if let l = s.cited {
                FindCard(s: s, title: "Your sources keep citing", verb: "Follow", lookup: l, notNow: nil)
            }
            if let l = s.casePages {
                FindCard(s: s, title: "RSN-\(Fmt.three(Int(s.casePagesCase))) leaned on these pages", verb: "Watch", lookup: l) {
                    app.core.clearCasePages()
                    s.loadFinds(app.core)
                    app.draw()
                }
            }
        }
    }
}

/// A group of proposal rows (sources.md 5.5) with its own follow button.
struct FindCard: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var s: SourcesState
    var title: String
    var verb: String
    var lookup: SourceLookup
    /// Not now: clears the saved rows (case pages only).
    var notNow: (() -> Void)?

    var body: some View {
        let rows = lookup.rows
        let on = rows.filter { $0.checked && $0.state == "proposed" }.count
        return Card(16) {
            VStack(alignment: .leading, spacing: 0) {
                Head(title, 19).padding(.bottom, 6)
                ForEach(rows) { r in CandidateRowView(s: s, row: r) }
                Split {
                    Txt("Found through what you already follow. Nothing is followed until you say so.", 12.5, Th.muted)
                } right: {
                    Row(8) {
                        if let notNow { Act("Not now", action: notNow) }
                        Act("\(verb) \(on)", primary: true) {
                        s.follow(app, [lookup], Set(rows.map(\.id)), after: {
                            s.loadFinds(app.core)
                            app.core.scores(force: true)
                        })
                    }
                    .disabled(on == 0)
                    }
                }
                .padding(.top, 10)
            }
        }
    }
}

// MARK: the Stories tab (7)

/// The side column: Add a source, Noticed about your sources, Your mix.
struct StoriesSide: View {
    @EnvironmentObject var app: AppModel
    var feeds: [Feed]
    @State private var text = ""

    var body: some View {
        let s = app.wire.sources
        let alerts = Array(app.core.sourceAlerts().prefix(3))
        let mix = app.core.sourceMix(feeds)
        let thin = app.core.sourceThin(mix)
        return VStack(alignment: .leading, spacing: 12) {
            Card(16) {
                VStack(alignment: .leading, spacing: 10) {
                    Head("Add a source", 18)
                    Field(text: $text, placeholder: "Paste a site, article, PDF or a name", accessibleName: "Add a source", onSubmit: {
                        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
                        if t.isEmpty { return }
                        text = ""
                        s.addText = t
                        s.tab = "sources"
                        s.look(app)
                        app.draw()
                    })
                    Txt("The same box as on Sources. Results open there.", 12, Th.muted)
                }
            }
            Card(16) {
                VStack(alignment: .leading, spacing: 10) {
                    Head("Noticed about your sources", 18)
                    if alerts.isEmpty {
                        Txt("Nothing to look at.", 13, Th.muted)
                    }
                    ForEach(alerts) { a in
                        VStack(alignment: .leading, spacing: 3) {
                            Lbl(a.label, AlertLook.color(a.kind), 10.5)
                            Txt(a.title, 13, Th.ink).fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    LinkButton("Open Sources") {
                        s.tab = "sources"
                        s.loadFinds(app.core)
                        app.draw()
                    }
                    .padding(.leading, -4)
                }
            }
            Card(16) {
                VStack(alignment: .leading, spacing: 8) {
                    Head("Your mix", 18)
                    MixBar(mix: mixParts(mix), width: nil)
                    Txt(thin.isEmpty ? "Balanced." : "Thin on " + String(app.core.sourceLegend(thin, 0).dropFirst(2)) + ".", 12.5, Th.muted)
                }
            }
        }
    }
}

/// A story's source line: its feed's name or its domain, how that feed's scoops hold up, a Watch tag.
struct StorySource: View {
    var article: Article
    var feed: Feed?
    var name: String
    var record: TrackRecord?

    var body: some View {
        HStack(spacing: 8) {
            Lbl(name, Th.amber)
            if let r = record, r.first >= 3 {
                Txt("· scoops hold up \(r.held) of \(r.first)", 12, Th.green).fixedSize()
            }
            if feed?.kind == "watch" { Chip("Watch", Th.amber) }
        }
    }
}
