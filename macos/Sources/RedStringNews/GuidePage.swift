// Know your desk (spec/guide.md; windows/RedString/GuidePage.cs): the list of what the app can do,
// ticked as the editor does each thing; the one next step; the tips shown once; and the banner on
// the fictional sample.
import AppKit
import RedStringUI
import SwiftUI

extension AppModel {
    /// Records that the editor did a thing; the rail's count follows.
    func did(_ id: String) {
        guard !closing else { return }
        core.did(id)
    }

    /// Shows a tip the first time its moment comes (guide.md 3).
    func tip(_ id: String) {
        guard !closing, let tip = core.takeTip(id) else { return }
        notify(tip.title, tip.text, .informational, action: ("No more tips", { [weak self] in
            self?.core.setTips(false)
            self?.toasts.close()
        }))
    }

    /// Takes the editor to where a thing is done (guide.md 2.5).
    func showGuide(_ item: GuideItem) {
        switch item.go {
        case "models":
            go(.models)
        case "wire":
            wire.sources.tab = "stories"
            go(.wire)
        case "sources":
            wire.sources.tab = "sources"
            go(.wire)
        case "beat":
            wire.sources.tab = "sources"
            section = .wire
            navToken &+= 1
            wire.sources.openBeat("", core)
            draw()
        case "memory", "collections", "safekeeping", "packs":
            memory.tab = item.go == "collections" ? 1 : item.go == "safekeeping" ? 2 : item.go == "packs" ? 3 : 0
            memory.party = 0
            go(.memory)
        default:
            go(.cases)
        }
    }

    /// Remove sample: the confirmation of the Desk page, then the sample and all done in it go.
    func removeSample() {
        Task { @MainActor in
            if await confirm(str("desk.removeSample.confirm.title"), str("desk.removeSample.confirm.body"),
                             str("desk.removeSample.confirm.yes")) {
                core.removeSample()
                draw()
            }
        }
    }
}

/// The one next step of setting up; nothing once set up (guide.md 2.4).
struct NextStepCard: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let _ = app.guideVersion
        if let step = app.core.nextStep() {
            Card {
                Split {
                    Col(3) {
                        Lbl("Next step", Th.amber)
                        Txt(step.title, 16)
                        Txt(step.how, 13, Th.muted)
                    }
                } right: {
                    Act(step.title, primary: true) { app.showGuide(step) }
                }
            }
        }
    }
}

/// What the sample is, on the sample case itself (guide.md 4).
struct SampleBanner: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let _ = app.guideVersion
        let step = app.core.nextStep()
        Split {
            Col(3) {
                Lbl("Fictional sample", Th.amber)
                Txt("Northbrook is made up, for looking around. Nothing you do in it is kept, and it teaches the app nothing.", 13.5, Th.soft)
            }
        } right: {
            Row(8) {
                if let step {
                    Act(step.title, primary: true) { app.showGuide(step) }
                }
                Act("Remove sample") { app.removeSample() }
            }
        }
        .padding(EdgeInsets(top: 12, leading: 24, bottom: 12, trailing: 24))
        .background(Color(RGBA(hex: "#221A10") ?? .missing))
        .overlay(alignment: .bottom) { Rectangle().fill(Color(RGBA(hex: "#4A3A1C") ?? .missing)).frame(height: 1) }
    }
}

/// The rail's entry: the name and how much has been done (guide.md 2.6).
struct GuideTile: View {
    @EnvironmentObject var app: AppModel
    var compact: Bool
    var body: some View {
        let _ = app.guideVersion
        let groups = app.core.guideGroups()
        let done = groups.reduce(0) { $0 + $1.count }
        let total = groups.reduce(0) { $0 + $1.marks.count }
        let chosen = app.section == .guide
        let title = "Know your desk"
        Tile("\(title), \(done) of \(total) done",
             colors: chosen ? TileColors(rest: Th.selectedBg, hover: Th.selectedHover, border: Th.selectedBorder)
                 : TileColors(rest: Th.clear, hover: Th.surface, border: Th.clear),
             padding: EdgeInsets(top: 9, leading: 12, bottom: 9, trailing: 10),
             action: { app.go(.guide) }) {
            HStack(spacing: 12) {
                Glyph(.checklist, 17, chosen ? Th.red : Th.muted).frame(width: 20, height: 20)
                if !compact {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(verbatim: title).font(Fonts.ui(14, chosen ? .semibold : .regular))
                            .foregroundColor(chosen ? Th.ink : Th.soft).lineLimit(1)
                        Lbl("\(done) of \(total) done").lineLimit(1)
                    }
                }
            }
        }
        .help(compact ? "\(title) · \(done)/\(total)" : "")
    }
}

struct GuidePage: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let core = app.core
        let _ = app.guideVersion
        // An editor who was here before the list does not start at nothing (guide.md 2.2).
        core.catchUp()
        let groups = core.guideGroups()
        let done = groups.reduce(0) { $0 + $1.count }
        let total = groups.reduce(0) { $0 + $1.marks.count }
        return Sheet {
            PageTitle("Know your desk",
                      "\(done) of \(total) done. This is not a test: it is what the desk can do, ticked the first time you do each thing.")
            Col(22) {
                NextStepCard()
                ForEach(groups) { g in
                    Col(8) {
                        SectionTitle(g.name) { Lbl("\(g.count) of \(g.marks.count)", g.complete ? Th.green : Th.muted) }
                        if g.complete { Txt(g.doneText, 13, Th.green) }
                        ForEach(g.marks) { mark in
                            GuideRow(mark: mark)
                        }
                    }
                }
                RToggle("Show a tip the first time something becomes useful", isOn: core.tipsOn()) { on in
                    core.setTips(on)
                    app.draw()
                }
            }
        }
    }
}

/// One thing the app can do: its mark, what it is and how, and Done or Show me.
struct GuideRow: View {
    @EnvironmentObject var app: AppModel
    var mark: GuideMark
    var body: some View {
        Card(12) {
            Split {
                HStack(alignment: .top, spacing: 12) {
                    Glyph(mark.done ? .guideDone : .guideOpen, 15, mark.done ? Th.green : Th.muted).padding(.top, 3)
                    Col(3) {
                        Txt(mark.item.title, 14.5, mark.done ? Th.soft : Th.ink)
                        Txt(mark.item.how, 13, Th.muted)
                    }
                }
            } right: {
                if mark.done {
                    Lbl("Done", Th.green)
                } else {
                    Act("Show me") { app.showGuide(mark.item) }
                        .accessibilityLabel("Show me: " + mark.item.title)
                }
            }
        }
    }
}
