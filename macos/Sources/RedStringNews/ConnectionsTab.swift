// The Connections tab (spec/ui.md §9.12; windows/RedString/Connections.cs): what the connection
// finder proposes, filtered (board.md §2), each lead argued for and against with what would settle
// it, and why two parties are not connected (board.md §3). Every item is a lead for the editor to judge.
import AppKit
import RedStringUI
import SwiftUI

struct ConnectionsTab: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile

    var body: some View {
        let core = app.core
        let c = file
        let state = app.casesState
        state.show(c.id)
        let board = core.linkBoard(c.id, state.linkFilter)
        let all = board.all
        let links = board.shown
        let followUps = core.followUps(c.id)
        let sources = core.caseSources(c.id)
        let facts = core.factsFrom(sources)
        let open = followUps.filter { $0.status == "open" }.count
        let asked = Set(followUps.map { Texts.stepKey($0.tool, $0.question) })
        // Where each link's pattern came from (learn.md 2.1), for the chip on its card.
        let origins = core.linkOrigins(links.map(\.pattern))
        // The links' facts in the order the links name them, as the Windows dictionary holds them.
        var linkFacts: [Fact] = []
        var seen = Set<Int64>()
        for l in all {
            for id in l.facts where !seen.contains(id) {
                seen.insert(id)
                if let f = board.facts[id] { linkFacts.append(f) }
            }
        }
        let find = Job(app, all.isEmpty ? str("connections.find") : str("connections.lookAgain"), icon: .link, primary: all.isEmpty) {
            let found = try await core.connect(c.id, model: try app.requireModel(), app.reporter)
            app.did("connections")
            app.report(found == 0 ? str("connections.found.none") : str("connections.found.some", ["n": found]))
            app.draw()
        }
        return Col(18) {
            Split(alignment: .top) {
                Col(4) {
                    Txt(str("connections.intro"), 13.5, Th.muted)
                    Lbl(str("connections.stats", ["facts": facts.count, "sources": sources.count, "total": core.totalFacts()]), Th.soft, 12)
                }
            } right: {
                Row(8) {
                    find
                    Job(app, str(open == 1 ? "connections.run.one" : "connections.run.other", ["n": open]), icon: .play, primary: !all.isEmpty) {
                        let found = try await core.followUp(c.id, model: try app.requireModel(), app.reporter)
                        app.report(found == 0 ? str("connections.followUps.none") : str("connections.followUps.some", ["n": found]))
                        app.draw()
                    }
                    .disabled(open == 0)
                }
            }
            if all.isEmpty && facts.isEmpty {
                EmptyState(.link, str("connections.empty.title"), str("connections.empty.body")) { find }
            }
            if !all.isEmpty {
                LinkFilterBar(file: c, all: all, parties: Texts.parties(linkFacts), shown: links.count)
            }
            ForEach(Array(Texts.linkKinds.enumerated()), id: \.offset) { _, kind in
                let group = links.filter { Texts.linkGroup($0.kind) == kind.key }
                if !group.isEmpty {
                    Col(10) {
                        SectionTitle(str("connections.kind.\(kind.key).title")) { Count(group.count) }
                        Txt(str("connections.kind.\(kind.key).explain"), 13, Th.muted)
                        ForEach(group) { link in
                            LinkCard(file: c, link: link, facts: board.facts(of: link),
                                     layer: board.layers[link.id] ?? LinkLayer(id: "", name: "", string: "#8A8A8A", text: "muted"),
                                     steps: board.settle[link.id] ?? [], asked: asked, origin: origins[link.pattern] ?? "")
                        }
                    }
                }
            }
            if !all.isEmpty {
                WhyNotPanel(file: c, parties: Texts.parties(linkFacts + facts))
            }
            FollowUpPanel(file: c, followUps: followUps)
            if !facts.isEmpty { FactsPanel(facts: facts) }
        }
    }
}

// MARK: filter bar (board.md §2)

/// What the editor asks the list to show. Kept for the session, reset when another case is shown;
/// each change redraws.
struct LinkFilterBar: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    var all: [Link]
    var parties: [(name: String, id: Int64)]
    var shown: Int
    @State private var from = ""
    @State private var to = ""

    var body: some View {
        let f = app.casesState.linkFilter
        let layers = app.core.layers
        let patterns = Texts.patterns(all)
        let hidden = all.count - shown
        return Col(8) {
            Flow(gap: 8) {
                Combo(items: [str("connections.filter.layer.all")] + layers.map(\.name),
                      selected: layers.firstIndex { $0.id == f.layer }.map { $0 + 1 } ?? 0,
                      minWidth: 150, accessibleName: str("connections.filter.layer")) { i in
                    change { $0.layer = i == 0 ? "" : layers[i - 1].id }
                }
                .fixedSize()
                Combo(items: [str("connections.filter.pattern.all")] + patterns,
                      selected: patterns.firstIndex(of: f.pattern).map { $0 + 1 } ?? 0,
                      minWidth: 150, accessibleName: str("connections.filter.pattern")) { i in
                    change { $0.pattern = i == 0 ? "" : patterns[i - 1] }
                }
                .fixedSize()
                Combo(items: [str("connections.filter.party.any")] + parties.map(\.name),
                      selected: parties.firstIndex { $0.id == f.party }.map { $0 + 1 } ?? 0,
                      minWidth: 150, accessibleName: str("connections.filter.party")) { i in
                    change { $0.party = i == 0 ? 0 : parties[i - 1].id }
                }
                .fixedSize()
                Field(text: $from, placeholder: str("connections.filter.from"), minWidth: 92, accessibleName: str("connections.filter.from"),
                      onSubmit: { applyFrom() }, onFocusLost: { applyFrom() })
                    .frame(width: 92)
                Field(text: $to, placeholder: str("connections.filter.to"), minWidth: 92, accessibleName: str("connections.filter.to"),
                      onSubmit: { applyTo() }, onFocusLost: { applyTo() })
                    .frame(width: 92)
                Combo(items: Texts.confidenceSteps.indices.map { str("connections.filter.confidence.\($0)") },
                      selected: Texts.confidenceSteps.firstIndex(of: f.confidence) ?? 0,
                      minWidth: 140, accessibleName: str("connections.filter.confidence")) { i in
                    change { $0.confidence = Texts.confidenceSteps[i] }
                }
                .fixedSize()
                CheckBox(str("connections.filter.weak"), isOn: f.weak) { on in change { $0.weak = on } }
                CheckBox(str("connections.filter.dismissed"), isOn: f.dismissed) { on in change { $0.dismissed = on } }
            }
            Lbl(hidden == 0 ? str("connections.filter.showingAll", ["total": all.count])
                : str("connections.filter.showingSome", ["shown": shown, "total": all.count, "hidden": hidden]),
                Th.muted, 11.5)
        }
        .onAppear { load() }
        .onChange(of: file.id) { _, _ in load() }
    }

    /// The year boxes show the filter's years (empty for none).
    func load() {
        let f = app.casesState.linkFilter
        from = f.from == 0 ? "" : String(f.from)
        to = f.to == 0 ? "" : String(f.to)
    }

    /// Applies a change to the filter; an unchanged filter does not redraw.
    func change(_ edit: (inout LinkFilter) -> Void) {
        let state = app.casesState
        var f = state.linkFilter
        edit(&f)
        guard f != state.linkFilter else { return }
        state.linkFilter = f
        load()
        app.draw()
    }

    func applyFrom() { change { $0.from = Texts.filterYear(from) } }
    func applyTo() { change { $0.to = Texts.filterYear(to) } }
}

// MARK: link card

struct LinkCard: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    var link: Link
    /// The link's facts that were found, in its order.
    var facts: [Fact]
    var layer: LinkLayer
    /// Stories.Settle(link, facts).
    var steps: [SettleStep]
    /// The case's follow-ups by tool and question.
    var asked: Set<String>
    /// Learned.Origin(link pattern, AllPacks()): "" for the app's own library.
    var origin = ""
    @State private var expanded: Bool?

    var body: some View {
        let core = app.core
        let accepted = link.status == "accepted"
        let dismissed = link.status == "dismissed"
        let tone = Color(layer.color())
        let firstLine = link.detail.components(separatedBy: "\n").first ?? ""
        let reason = core.dismissReason(link.reason).map { str("connections.link.dismissedReason", ["reason": $0.lowercased()]) } ?? ""
        let status = dismissed
            ? plural("connections.link.headerDismissed", facts.count, ["reason": reason])
            : plural("connections.link.headerConfidence", facts.count, ["strength": Texts.strength(link.score),
                                                         "confidence": Texts.percent(link.confidence)])
        return Spine(dismissed ? Th.edge : tone) {
            Expander(expanded: expanded ?? accepted, accessibleName: link.title, onToggle: { expanded = $0 }) {
                Col(4) {
                    Txt(link.title, 15, dismissed ? Th.muted : Th.ink).clamp(2)
                    Flow(gap: 6) {
                        Chip(layer.name, tone)
                        if !origin.isEmpty { Chip(origin, Th.amber) }
                        Lbl(status, dismissed ? Th.muted : tone, 11.5)
                    }
                }
            } content: {
                Col(14) {
                    Col(6) {
                        if !firstLine.isEmpty && !firstLine.contains("[fact ") { Txt(firstLine, 13, Th.muted) }
                        ForEach(Array(facts.enumerated()), id: \.offset) { _, f in
                            let source = app.sourceArticle(f.source)
                            Split(alignment: .top) {
                                Col(2) {
                                    Txt(f.sentence, 14)
                                    Txt("“" + f.quote + "”", 13, Th.soft).selectable()
                                    Lbl(str("connections.link.factMeta", ["title": source.title, "domain": source.domain,
                                                                           "record": f.origin == "record" ? str("connections.link.officialRecord") : ""]),
                                        Th.muted, 11.5)
                                }
                            } right: {
                                IconButton(.openNew, str("common.openSource")) { app.open(source.url) }
                            }
                        }
                    }
                    EqualGrid(columns: 2, gap: 16, rowGap: 0) {
                        side(str("connections.link.for"), Texts.reasonLines(link.support), Th.green, str("connections.link.forNone"))
                        side(str("connections.link.against"), Texts.reasonLines(link.against), Th.red, str("connections.link.againstNone"))
                    }
                    Col(6) {
                        Lbl(str("connections.link.settle"), Th.amber, 11.5)
                        ForEach(Array(steps.enumerated()), id: \.offset) { _, step in
                            let added = asked.contains(Texts.stepKey(step.tool, step.question))
                            Split {
                                Col(2) {
                                    Txt(step.question, 13.5)
                                    Lbl(str("connections.link.stepMeta", ["tool": step.tool, "argument": step.argument]), Th.muted, 11)
                                }
                            } right: {
                                Act(added ? str("connections.link.added") : str("connections.link.addFollowUp"), icon: added ? .check : .add) {
                                    core.addFollowUp(file.id, link: link.id, question: step.question, tool: step.tool, argument: step.argument)
                                    app.draw()
                                }
                                .disabled(added)
                            }
                        }
                        if steps.isEmpty { Txt(str("connections.link.settleNone"), 13, Th.muted) }
                    }
                    Row(6) {
                        if dismissed {
                            Act(str("connections.link.restore"), icon: .undo) {
                                core.judgeLink(link.id, "new")
                                app.draw()
                            }
                        } else {
                            Act(accepted ? str("connections.link.pursued") : str("connections.link.pursue"), icon: .check, primary: accepted) {
                                let before = core.learnedCount()
                                core.judgeLink(link.id, accepted ? "new" : "accepted")
                                app.did("judge")
                                // The sample teaches nothing, and says so once (guide.md 4).
                                if !accepted && core.isSample(link.caseId) { app.tip("sample-judged") }
                                // Learning is said out loud (learn.md 2.1).
                                if core.learnedCount() > before {
                                    app.did("learn")
                                    app.notify(str("connections.learned.title"), str("connections.learned.body"))
                                }
                                app.draw()
                            }
                            DropDown(title: str("connections.link.dismiss"), icon: .cancel, items: {
                                core.dismissReasons.map { r in
                                    FlyoutItem(title: r.text) {
                                        core.judgeLink(link.id, "dismissed", reason: r.key)
                                        app.did("judge")
                                        app.draw()
                                    }
                                }
                            }, accessibleName: str("connections.link.dismissWithReason"))
                        }
                    }
                }
            }
        }
    }

    /// FOR or AGAINST: the label and each line, or what is said when there is none.
    func side(_ title: String, _ lines: [String], _ color: Color, _ none: String) -> some View {
        Col(4) {
            Lbl(title, color, 11.5)
            ForEach(Array(lines.enumerated()), id: \.offset) { _, line in Txt("· " + line, 13, Th.soft) }
            if lines.isEmpty { Txt(none, 13, Th.muted) }
        }
    }
}

// MARK: Why not? (board.md §3)

/// Pick two parties to see the nearest chains of facts between them, and what kept each one off
/// the list. The choice and the answer are kept until another case is shown.
struct WhyNotPanel: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    /// The parties of the links' facts and the case's facts, each id once, by name ordinal.
    var parties: [(name: String, id: Int64)]
    @State private var a = -1
    @State private var b = -1

    var body: some View {
        let state = app.casesState
        let core = app.core
        let paths = state.whyCase == file.id ? state.whyPaths : nil
        let ids = Array(Set((paths ?? []).flatMap(\.facts)))
        let known = Dictionary(core.facts(ids).map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        return Col(10) {
            SectionTitle(str("connections.whyNot.title"))
            Txt(str("connections.whyNot.body"), 13, Th.muted)
            Flow(gap: 8) {
                Combo(items: parties.map(\.name), selected: a, minWidth: 220, accessibleName: str("connections.whyNot.first"),
                      placeholder: str("connections.whyNot.first")) { a = $0 }
                    .fixedSize()
                Combo(items: parties.map(\.name), selected: b, minWidth: 220, accessibleName: str("connections.whyNot.second"),
                      placeholder: str("connections.whyNot.second")) { b = $0 }
                    .fixedSize()
                Act(str("connections.whyNot.ask"), icon: .help) { ask() }
            }
            if let paths {
                if paths.isEmpty { Txt(str("connections.whyNot.none"), 13.5, Th.soft) }
                ForEach(Array(paths.enumerated()), id: \.offset) { _, path in
                    Card(12) {
                        Col(6) {
                            Lbl(plural("connections.whyNot.path", path.facts.count, ["confidence": Texts.percent(path.confidence)]), Th.amber, 11.5)
                            ForEach(Array(path.facts.enumerated()), id: \.offset) { _, id in
                                if let f = known[id] { Txt(f.sentence, 14) }
                            }
                            ForEach(Array(path.lines.enumerated()), id: \.offset) { _, line in
                                Txt("· " + line, 13, line == path.lines.last ? Th.soft : Th.muted)
                            }
                        }
                    }
                }
            }
        }
        .onAppear { load() }
        .onChange(of: file.id) { _, _ in load() }
    }

    /// The combos show the parties last asked about.
    func load() {
        let state = app.casesState
        a = parties.firstIndex { $0.id == state.whyA } ?? -1
        b = parties.firstIndex { $0.id == state.whyB } ?? -1
    }

    func ask() {
        guard a >= 0, b >= 0, a < parties.count, b < parties.count else { return }
        let state = app.casesState
        state.whyA = parties[a].id
        state.whyB = parties[b].id
        app.attempt {
            state.whyPaths = try app.core.whyNot(file.id, state.whyA, state.whyB)
            app.did("whynot")
            state.whyCase = file.id
            app.draw()
        }
    }
}
