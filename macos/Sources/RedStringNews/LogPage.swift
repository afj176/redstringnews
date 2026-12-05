// Research log (spec/ui.md §12).
import RedStringUI
import SwiftUI

struct LogPage: View {
    @EnvironmentObject var app: AppModel

    var body: some View {
        let runs = app.core.runs()
        return Sheet {
            PageTitle(str("log.title"), str("log.subtitle"))
            if runs.isEmpty {
                EmptyState(.diagnostic, str("log.empty.title"), str("log.empty.body")) {
                    Act(str("log.empty.action"), primary: true) { app.go(.desk) }
                }
            } else {
                let chosen = runs.first(where: { $0.id == app.openRun }) ?? runs[0]
                MainSide(330) {
                    TraceCard(runId: chosen.id)
                } side: {
                    Col(8) {
                        ForEach(runs) { r in RunTile(run: r, chosen: r.id == chosen.id) }
                    }
                }
            }
        }
    }
}

struct RunTile: View {
    @EnvironmentObject var app: AppModel
    var run: Run
    var chosen: Bool
    var body: some View {
        let tone = Th.tone(Texts.runTone(run.state))
        let selected = Color(RGBA(hex: "#2B1B17") ?? .missing)
        return Tile(str("log.run.accessibleName", ["topic": run.topic, "state": run.state]),
                    colors: chosen ? TileColors(rest: selected, hover: selected, border: Th.yarn) : .plain,
                    action: { app.openRun = run.id; app.draw() }) {
            Col(5) {
                Split {
                    Row(7) { Dot(tone); Lbl(run.state, tone) }
                } right: {
                    Lbl(run.date.isEmpty ? "" : Fmt.ago(run.date))
                }
                Head(run.topic, 15).clamp(2)
            }
        }
    }
}

/// The trace redraws live, only when its length changes.
struct TraceCard: View {
    @EnvironmentObject var app: AppModel
    var runId: Int64
    @State private var run: Run?

    var body: some View {
        Card(20) {
            if let r = run {
                Col(10) {
                    Col(6) {
                        Row(8) {
                            Chip(r.state, Th.tone(Texts.runTone(r.state)), filled: true)
                            Chip(r.model)
                        }
                        Head(r.topic, 24)
                    }
                    ForEach(Array(Texts.traceLines(r.trace).enumerated()), id: \.offset) { _, line in
                        TraceLineView(line: line)
                    }
                }
            }
        }
        .onAppear { reload(force: true) }
        .onChange(of: runId) { _, _ in reload(force: true) }
        .onChange(of: app.live.tick) { _, _ in reload(force: false) }
        .onChange(of: app.version) { _, _ in reload(force: true) }
    }

    func reload(force: Bool) {
        let fresh = app.core.runs().first { $0.id == runId }
        if force || fresh?.trace.utf16.count != run?.trace.utf16.count || fresh?.state != run?.state { run = fresh }
    }
}

struct TraceLineView: View {
    var line: Texts.TraceLine
    var body: some View {
        switch line {
        case let .excerpt(header, title, excerpt):
            Card(11) {
                Col(3) {
                    Lbl(header, Th.amber)
                    Txt(title, 14).selectable()
                    Txt(excerpt, 13, Th.muted).clamp(3).selectable()
                }
            }
            .padding(.leading, 20)
        case let .tool(tool, rest):
            Row(10) {
                Chip(tool, Th.blue, filled: true)
                Txt(rest, 14).selectable()
            }
        case let .step(text):
            Txt(text, 14, Th.ink, weight: .semibold).selectable()
        case let .note(text):
            Txt(text, 13, Th.muted).selectable().padding(.leading, 20)
        }
    }
}
