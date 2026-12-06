// The Hypotheses tab (spec/ui.md §9.14; windows/RedString/Hypotheses.cs): the case's connections
// grouped into accounts (stories.md), each argued both ways: what the facts show, the innocent
// account, anyone else who gained, and what would settle it.
import AppKit
import RedStringUI
import SwiftUI

struct HypothesesTab: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile

    var body: some View {
        let core = app.core
        let c = file
        let hypotheses = core.hypotheses(c.id)
        let asked = Set(core.followUps(c.id).map { Texts.stepKey($0.tool, $0.question) })
        return Col(18) {
            Split {
                Txt(str("hypotheses.intro"), 13.5, Th.muted)
            } right: {
                Row(8) {
                    Job(app, str("hypotheses.sceptic"), icon: .unknown) {
                        let model = try app.requireModel()
                        _ = try await core.ready(model, app.reporter)
                        let added = try await core.doubt(c.id)
                        app.did("sceptic")
                        app.report(added == 0 ? str("hypotheses.sceptic.none") : plural("hypotheses.sceptic.some", added))
                        app.draw()
                    }
                    .disabled(!hypotheses.contains { !$0.doubted })
                }
            }
            if hypotheses.isEmpty {
                EmptyState(.lightbulb, str("hypotheses.empty.title"), str("hypotheses.empty.body")) {
                    Act(str("hypotheses.empty.open")) {
                        app.casesState.tab = 3
                        app.draw()
                    }
                }
            }
            ForEach(Array(hypotheses.enumerated()), id: \.offset) { i, h in
                HypothesisCard(file: c, h: h, n: i + 1, asked: asked)
            }
        }
    }
}

struct HypothesisCard: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    var h: Hypothesis
    /// Its number on the tab, from 1.
    var n: Int
    /// The case's follow-ups by tool and question.
    var asked: Set<String>
    @State private var briefOpen = false

    var body: some View {
        let core = app.core
        let settled = h.settle.allSatisfy { asked.contains(Texts.stepKey($0.tool, $0.question)) }
        let byId = Dictionary(h.timeline.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        return Spine(Th.amber) {
            Col(16) {
                Split {
                    Col(8) {
                        Flow(gap: 6) {
                            Chip(str("hypotheses.chip.number", ["nn": Fmt.two(n)]), Th.amber)
                            Chip(str("hypotheses.chip.score", ["score": h.scoreText]))
                            Chip(str("hypotheses.chip.links", ["n": h.links]))
                            if h.watched { Chip(str("hypotheses.chip.watched"), Th.green) }
                            if h.doubted { Chip(str("hypotheses.chip.doubted"), Th.blue) }
                        }
                        Head(h.account, 18).selectable()
                    }
                } right: {
                    Row(6) {
                        Act(h.watched ? str("hypotheses.watching") : str("hypotheses.watch"), icon: .eye, primary: h.watched) {
                            core.watchHypothesis(file.id, h.key, !h.watched)
                            app.draw()
                        }
                        Act(settled ? str("hypotheses.steps.added") : str("hypotheses.steps.add"), icon: settled ? .check : .add) {
                            app.attempt {
                                let added = try core.addSettle(file.id, h.key)
                                app.report(added == 0 ? str("hypotheses.steps.none") : plural("hypotheses.steps.some", added))
                                app.draw()
                            }
                        }
                        .disabled(settled || h.settle.isEmpty)
                    }
                }
                Col(6) {
                    Lbl(str("hypotheses.cast"), Th.muted, 11.5)
                    Flow(gap: 6) {
                        ForEach(Array(h.cast.enumerated()), id: \.offset) { i, m in
                            Chip(str("hypotheses.castMember", ["name": m.name, "kind": m.kind, "links": m.links]), i < 2 ? Th.red : Th.soft)
                        }
                    }
                }
                Col(6) {
                    Lbl(str("hypotheses.timeline"), Th.muted, 11.5)
                    Col(4) {
                        ForEach(Array(h.timeline.enumerated()), id: \.offset) { _, f in
                            Col(1) {
                                Txt(f.sentence, 13.5)
                                Lbl(str("hypotheses.timelineMeta", ["date": f.date.isEmpty ? str("hypotheses.undated") : f.date,
                                                                    "domain": app.sourceArticle(f.source).domain]), Th.muted, 11)
                            }
                        }
                    }
                }
                EqualGrid(columns: 4, gap: 8, rowGap: 0, equalHeights: true) {
                    means(str("hypotheses.money"), h.money, byId)
                    means(str("hypotheses.motive"), h.motive, byId)
                    means(str("hypotheses.means"), h.means, byId)
                    means(str("hypotheses.opportunity"), h.opportunity, byId)
                }
                lines(str("hypotheses.innocent"), h.innocent, Th.green, str("hypotheses.innocent.none"))
                lines(str("hypotheses.rival"), h.rival, Th.blue, str("hypotheses.rival.none"))
                Col(6) {
                    Lbl(str("hypotheses.matrix"), Th.muted, 11.5)
                    matrix(byId)
                }
                Col(6) {
                    Lbl(str("hypotheses.settle"), Th.amber, 11.5)
                    ForEach(Array(h.settle.enumerated()), id: \.offset) { _, s in
                        Col(2) {
                            Txt(s.question, 13.5)
                            Lbl(str("connections.link.stepMeta", ["tool": s.tool, "argument": s.argument]), Th.muted, 11)
                        }
                    }
                    if h.settle.isEmpty { Txt(str("hypotheses.settle.none"), 13, Th.muted) }
                }
                Expander(expanded: briefOpen, accessibleName: str("hypotheses.brief"), onToggle: { briefOpen = $0 }) {
                    Txt(str("hypotheses.brief"), 14)
                } content: {
                    Txt(h.brief, 12.5, Th.soft).selectable()
                }
            }
        }
    }

    /// Money, motive, means or opportunity: a card of the facts that show it, or that none do.
    func means(_ title: String, _ ids: [Int64], _ byId: [Int64: Fact]) -> some View {
        Card(10) {
            Col(3) {
                Lbl(title, ids.isEmpty ? Th.muted : Th.amber, 11)
                ForEach(Array(ids.enumerated()), id: \.offset) { _, id in Txt(byId[id]?.sentence ?? "", 12.5, Th.soft) }
                if ids.isEmpty { Txt(str("hypotheses.notShown"), 12.5, Th.muted) }
            }
            .frame(maxHeight: .infinity, alignment: .topLeading)
        }
    }

    /// The innocent account or someone else who gained: a label and each line, or what is said when there is none.
    func lines(_ title: String, _ items: [String], _ tone: Color, _ none: String) -> some View {
        Col(4) {
            Lbl(title, tone, 11.5)
            ForEach(Array(items.enumerated()), id: \.offset) { _, line in Txt("· " + line, 13, Th.soft) }
            if items.isEmpty { Txt(none, 13, Th.muted) }
        }
    }

    /// The competing-hypotheses matrix: facts down the side, accounts across (fact, then 92 each; gaps 12 and 6).
    func matrix(_ byId: [Int64: Fact]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .top, spacing: 12) {
                Lbl(str("hypotheses.matrix.fact"), Th.muted, 11).frame(maxWidth: .infinity, alignment: .leading)
                Lbl(str("hypotheses.matrix.guilty"), Th.muted, 11).frame(width: 92, alignment: .leading)
                Lbl(str("hypotheses.matrix.innocent"), Th.muted, 11).frame(width: 92, alignment: .leading)
                Lbl(str("hypotheses.matrix.rival"), Th.muted, 11).frame(width: 92, alignment: .leading)
            }
            ForEach(Array(h.matrix.enumerated()), id: \.offset) { _, row in
                HStack(alignment: .top, spacing: 12) {
                    Txt(byId[row.fact]?.sentence ?? "", 12.5, Th.soft).clamp(2).frame(maxWidth: .infinity, alignment: .leading)
                    Chip(row.guilty, Th.tone(Texts.cellTone(row.guilty))).frame(width: 92, alignment: .leading)
                    Chip(row.innocent, Th.tone(Texts.cellTone(row.innocent))).frame(width: 92, alignment: .leading)
                    Chip(row.rival, Th.tone(Texts.cellTone(row.rival))).frame(width: 92, alignment: .leading)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
