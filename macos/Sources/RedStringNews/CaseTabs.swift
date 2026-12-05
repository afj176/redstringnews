// Case view tabs (spec/ui.md §9.10–9.12): Dossier with the editorial copilot, Review, Connections.
import AppKit
import RedStringUI
import SwiftUI

// MARK: Dossier (§9.10)

struct DossierTab: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile

    var body: some View {
        let c = file
        let exhibits = app.core.exhibits()
        var cited: [Int64] = []
        for claim in c.draft.claims where !cited.contains(claim.source) { cited.append(claim.source) }
        let withMedia = cited.filter { id in exhibits.contains { $0.source == id } }
        return MainSide(340) {
            Col(16) {
                Text(verbatim: c.draft.summary).font(Fonts.serif(18)).foregroundColor(Th.ink).lineSpacing(6).selectable()
                    .fixedSize(horizontal: false, vertical: true)
                SectionTitle(str("dossier.claims")) { Count(c.draft.claims.count) }
                ForEach(Array(c.draft.claims.enumerated()), id: \.offset) { i, claim in
                    let state = c.meta.state(i)
                    let tone = Th.tone(Texts.rulingTone(state))
                    let a = app.sourceArticle(claim.source)
                    Spine(tone) {
                        Col(10) {
                            Split {
                                Lbl(str("dossier.claim", ["nn": Fmt.two(i + 1)]), tone)
                            } right: {
                                if c.status == "Review" {
                                    RulingPicker(caseId: c.id, index: i, current: state) { app.draw() }
                                } else {
                                    Chip(Texts.rulingWord(state), tone, filled: true)
                                }
                            }
                            Head(claim.text, 18).selectable()
                            QuoteBlock(quote: claim.quote)
                            Act(a.domain, icon: .openNew) { app.open(a.url) }
                        }
                    }
                }
                if !c.draft.openQuestion.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    Card {
                        Col(6) {
                            Lbl(str("dossier.openQuestion"), Th.red)
                            Head(c.draft.openQuestion, 18)
                        }
                    }
                }
                if !withMedia.isEmpty {
                    SectionTitle(str("dossier.media"))
                    ForEach(withMedia, id: \.self) { id in MediaControls(exhibits: exhibits.filter { $0.source == id }) }
                }
            }
        } side: {
            CopilotCard(file: c)
        }
    }
}

struct CopilotCard: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    @State private var question = ""
    @State private var answer = ""

    var body: some View {
        let state = app.casesState
        Card {
            Col(12) {
                SectionTitle(str("copilot.title"))
                Flow(gap: 6) {
                    ForEach(["copilot.prompt.weakest", "copilot.prompt.skeptic", "copilot.prompt.reply"], id: \.self) { key in
                        SmallAct(str(key), padding: EdgeInsets(top: 3, leading: 9, bottom: 4, trailing: 9)) {
                            question = str(key)
                            state.copilotQuestion = question
                            app.work { try await ask() }
                        }
                    }
                }
                Field(text: $question, placeholder: str("copilot.placeholder"), multiline: 76, accessibleName: str("copilot.accessibleName"))
                    .onChange(of: question) { _, q in state.copilotQuestion = q }
                Job(app, str("copilot.ask"), primary: true) { try await ask() }
                if !answer.isEmpty {
                    Text(verbatim: answer).font(Fonts.ui(14)).foregroundColor(Th.soft).lineSpacing(4).selectable()
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .onAppear { load() }
        .onChange(of: file.id) { _, _ in load() }
        .onChange(of: app.live.tick) { _, _ in if state.copilotCase == file.id { answer = state.copilotAnswer } }
    }

    /// Question and answer are kept per case; another case resets them.
    func load() {
        let state = app.casesState
        if state.copilotCase != file.id {
            state.copilotCase = file.id
            state.copilotQuestion = ""
            state.copilotAnswer = ""
        }
        question = state.copilotQuestion
        answer = state.copilotAnswer
    }

    func ask() async throws {
        let q = question.trimmingCharacters(in: .whitespacesAndNewlines)
        if q.isEmpty { throw CoreError.message(str("copilot.error.empty")) }
        let state = app.casesState
        let id = file.id
        answer = str("copilot.reading")
        let model = try app.requireModel()
        _ = try await app.core.ready(model, app.reporter)
        let reply = try await app.core.copilot(id, question: q, model: model)
        if state.copilotCase == id {
            state.copilotAnswer = reply
            answer = reply
        }
        app.report(str("copilot.answered"))
    }
}

// MARK: Review (§9.11)

struct ReviewTab: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    @State private var notes = ""
    @State private var checks = 0
    @State private var loadedFor: Int64 = 0

    var body: some View {
        let c = file
        if c.status != "Review" {
            Col(12) {
                Txt(c.status == "Published" ? str("review.publishedNote") : str("review.shelvedNote"), 15, Th.soft)
                Card {
                    Col(8) {
                        SectionTitle(str("review.notes.title"))
                        Txt(c.notes.isEmpty ? str("review.notes.none") : c.notes, 14, Th.soft)
                    }
                }
            }
        } else {
            reviewing(c)
                .onAppear { load(c) }
                .onChange(of: c.id) { _, _ in load(c) }
        }
    }

    func load(_ c: CaseFile) {
        guard loadedFor != c.id else { return }
        loadedFor = c.id
        notes = c.notes
        checks = c.checks
    }

    func save(_ c: CaseFile) { app.core.review(c.id, notes: notes, checks: checks) }

    func reviewing(_ c: CaseFile) -> some View {
        var live = c
        live.checks = checks
        live.notes = notes
        let done = live.checksDone
        let blockers = Texts.blockers(live)
        return MainSide(330) {
            Col(16) {
                Card {
                    Col(4) {
                        SectionTitle(str("review.checklist.title")) { Lbl(str("review.checklist.tally", ["done": done, "total": 7])) }
                        ProgressBar(value: Double(done) / 7, track: Th.edge, accessibleName: str("review.checklist.accessibleName"))
                        ForEach(0..<7, id: \.self) { i in
                            CheckBox(str("review.checklist.\(i)"), isOn: checks & (1 << i) != 0) { on in
                                checks = on ? checks | (1 << i) : checks & ~(1 << i)
                                save(c)
                            }
                        }
                    }
                }
                PeopleCard(file: c)
                CopyEditor(file: c)
            }
        } side: {
            Col(16) {
                Card {
                    Col(12) {
                        SectionTitle(str("review.decision.title"))
                        if !blockers.isEmpty { Txt(blockers, 13, Th.amber) }
                        Row(8) {
                            Act(str("review.publish"), icon: .globe, primary: true) {
                                app.attempt {
                                    save(c)
                                    try app.core.transition(c.id, "Published")
                                    app.openCase(c.id)
                                    app.notify(str("review.published.title"), str("review.published.body", ["title": c.draft.title]))
                                }
                            }
                            .disabled(!blockers.isEmpty)
                            Act(str("review.shelve")) {
                                app.attempt {
                                    save(c)
                                    try app.core.transition(c.id, "Shelved")
                                    app.draw()
                                    app.notify(str("review.shelved.title"), str("review.shelved.body"))
                                }
                            }
                        }
                    }
                }
                Card {
                    Col(10) {
                        SectionTitle(str("review.notes.title"))
                        Field(text: $notes, placeholder: str("review.notes.placeholder"), multiline: 120,
                              accessibleName: str("review.notes.accessibleName"))
                            .onChange(of: notes) { _, _ in save(c) }
                    }
                }
            }
        }
    }
}

struct PeopleCard: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    @State private var name = ""
    @State private var role = ""

    func store(_ people: [Person]) {
        guard let fresh = app.core.caseFile(file.id) else { return }
        var meta = fresh.meta
        meta.people = people
        app.core.saveMeta(file.id, meta)
        app.draw()
    }

    func add(_ n: String, _ r: String) {
        let n = n.trimmingCharacters(in: .whitespacesAndNewlines)
        let people = file.meta.people
        guard !n.isEmpty, !people.contains(where: { $0.name.caseInsensitiveCompare(n) == .orderedSame }) else { return }
        store(people + [Person(name: n, role: r.trimmingCharacters(in: .whitespacesAndNewlines), legal: "pending")])
    }

    var body: some View {
        let people = file.meta.people
        let possible = Texts.possibleNames(file)
        return Card {
            Col(10) {
                SectionTitle(str("people.title")) { Count(people.count) }
                ForEach(Array(people.enumerated()), id: \.offset) { i, p in
                    Split {
                        VStack(alignment: .leading, spacing: 1) {
                            Head(p.name, 16)
                            Txt(p.role, 13, Th.muted)
                        }
                    } right: {
                        Row(8) {
                            Combo(items: Texts.legals.map { str("people.legal." + $0) }, selected: Texts.legals.firstIndex(of: p.legal) ?? 0,
                                  minWidth: 120, accessibleName: str("people.legal.accessibleName", ["name": p.name])) { k in
                                var list = people
                                list[i].legal = Texts.legals[k]
                                store(list)
                            }
                            .fixedSize()
                            IconButton(.cancel, str("people.remove.accessibleName", ["name": p.name])) {
                                app.core.removeFigure(file.id, name: p.name)
                                store(people.filter { $0.name != p.name })
                            }
                        }
                    }
                }
                Split(gap: 8) {
                    HStack(spacing: 8) {
                        Field(text: $name, placeholder: str("people.name.placeholder"), accessibleName: str("people.name.placeholder"))
                        Field(text: $role, placeholder: str("people.role.placeholder"), accessibleName: str("people.role.placeholder"))
                    }
                } right: {
                    Act(str("people.add")) { add(name, role); name = ""; role = "" }
                }
                if !possible.isEmpty {
                    Flow(gap: 6) {
                        Txt(str("people.possibleNames"), 13, Th.muted)
                        ForEach(possible, id: \.self) { n in
                            SmallAct(n, icon: .add, padding: EdgeInsets(top: 2, leading: 8, bottom: 3, trailing: 8)) { add(n, "") }
                        }
                    }
                }
            }
        }
    }
}

struct CopyEditor: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    @State private var expanded = false
    @State private var title = ""
    @State private var summary = ""
    @State private var question = ""
    @State private var claims: [String] = []
    @State private var loadedFor: Int64 = 0

    var body: some View {
        Expander(expanded: expanded, accessibleName: str("copyEditor.title"), onToggle: { expanded = $0 }) {
            Txt(str("copyEditor.title"), 14)
        } content: {
            Col(12) {
                Field(header: str("copyEditor.headline"), text: $title, multiline: 32)
                Field(header: str("copyEditor.summary"), text: $summary, multiline: 32)
                Field(header: str("copyEditor.openQuestion"), text: $question, multiline: 32)
                ForEach(claims.indices, id: \.self) { i in
                    Field(header: str("copyEditor.claim", ["n": i + 1]), text: Binding(get: { i < claims.count ? claims[i] : "" },
                                                                                     set: { if i < claims.count { claims[i] = $0 } }), multiline: 32)
                }
                Txt(str("copyEditor.warning"), 13, Th.amber)
                Act(str("copyEditor.save"), primary: true) {
                    app.attempt {
                        try app.core.revise(file.id, title: title, summary: summary, question: question, claims: claims)
                        app.draw()
                        app.notify(str("copyEditor.saved.title"), str("copyEditor.saved.body"))
                    }
                }
            }
        }
        .onAppear { load() }
        .onChange(of: file.id) { _, _ in load() }
    }

    func load() {
        guard loadedFor != file.id else { return }
        loadedFor = file.id
        title = file.draft.title
        summary = file.draft.summary
        question = file.draft.openQuestion
        claims = file.draft.claims.map(\.text)
    }
}

// MARK: Connections (§9.12)

struct ConnectionsTab: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile

    var body: some View {
        let core = app.core
        let c = file
        let links = core.caseLinks(c.id)
        let followUps = core.followUps(c.id)
        let sources = core.caseSources(c.id)
        let facts = core.factsFrom(sources)
        let open = followUps.filter { $0.status == "open" }.count
        let find = Job(app, links.isEmpty ? str("connections.find") : str("connections.lookAgain"), icon: .link, primary: links.isEmpty) {
            let found = try await core.connect(c.id, model: try app.requireModel(), app.reporter)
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
                    Job(app, str(open == 1 ? "connections.run.one" : "connections.run.other", ["n": open]), icon: .play, primary: !links.isEmpty) {
                        let found = try await core.followUp(c.id, model: try app.requireModel(), app.reporter)
                        app.report(found == 0 ? str("connections.followUps.none") : str("connections.followUps.some", ["n": found]))
                        app.draw()
                    }
                    .disabled(open == 0)
                }
            }
            if links.isEmpty && facts.isEmpty {
                EmptyState(.link, str("connections.empty.title"), str("connections.empty.body")) { find }
            }
            ForEach(Array(Texts.linkKinds.enumerated()), id: \.offset) { _, kind in
                let group = links.filter { $0.kind == kind.key }
                if !group.isEmpty {
                    Col(10) {
                        SectionTitle(str("connections.kind.\(kind.key).title")) { Count(group.count) }
                        Txt(str("connections.kind.\(kind.key).explain"), 13, Th.muted)
                        ForEach(group) { link in LinkCard(link: link, color: Th.tone(kind.tone)) }
                    }
                }
            }
            FollowUpPanel(file: c, followUps: followUps)
            if !facts.isEmpty { FactsPanel(facts: facts) }
        }
    }
}

struct LinkCard: View {
    @EnvironmentObject var app: AppModel
    var link: Link
    var color: Color
    @State private var expanded: Bool?

    var body: some View {
        let core = app.core
        let accepted = link.status == "accepted"
        let firstLine = link.detail.components(separatedBy: "\n").first ?? ""
        return Spine(color) {
            Expander(expanded: expanded ?? accepted, accessibleName: link.title, onToggle: { expanded = $0 }) {
                Col(4) {
                    Txt(link.title, 15).clamp(2)
                    Lbl(str("connections.link.header", ["n": link.facts.count, "strength": Texts.strength(link.score)]), color, 11.5)
                }
            } content: {
                Col(10) {
                    Col(6) {
                        if !firstLine.isEmpty && !firstLine.contains("[fact ") { Txt(firstLine, 13, Th.muted) }
                        ForEach(link.facts, id: \.self) { id in
                            if let f = core.fact(id) {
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
                    }
                    Row(6) {
                        Act(accepted ? str("connections.link.pursued") : str("connections.link.pursue"), icon: .check, primary: accepted) {
                            core.judgeLink(link.id, accepted ? "new" : "accepted")
                            app.draw()
                        }
                        Act(str("connections.link.dismiss"), icon: .cancel) {
                            core.judgeLink(link.id, "dismissed")
                            app.draw()
                        }
                    }
                }
            }
        }
    }
}

struct FollowUpPanel: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    var followUps: [FollowUp]
    @State private var question = ""
    @State private var tool = Texts.toolKeys.firstIndex(of: "donations") ?? 0
    @State private var argument = ""

    var body: some View {
        let open = followUps.filter(\.isOpen).count
        let tools = Texts.toolKeys
        return Col(10) {
            SectionTitle(str("connections.followUps.title")) { Count(open) }
            Txt(str("connections.followUps.body"), 13, Th.muted)
            ForEach(followUps) { f in
                Card(12) {
                    Split(alignment: .top) {
                        Col(3) {
                            Txt(f.question, 14, f.isOpen ? Th.ink : Th.muted)
                            Lbl(str("connections.followUps.meta", ["tool": f.tool, "argument": f.argument,
                                                                    "done": f.isOpen ? "" : str("connections.followUps.doneSuffix")]),
                                f.isOpen ? Th.amber : Th.muted, 11.5)
                            if !f.result.isEmpty {
                                Txt(f.result.utf16.count > 300 ? Fmt.prefix16(f.result, 300) + "…" : f.result, 12, Th.muted).clamp(4)
                            }
                        }
                    } right: {
                        IconButton(.delete, str("connections.followUps.remove")) { app.core.dropFollowUp(f.id); app.draw() }
                    }
                }
            }
            Flow(gap: 8) {
                Field(text: $question, placeholder: str("connections.followUps.question.placeholder"), minWidth: 260,
                      accessibleName: str("connections.followUps.question.accessibleName"))
                    .frame(width: 260)
                Combo(items: tools, selected: tool, minWidth: 140, accessibleName: str("connections.followUps.tool.accessibleName")) { tool = $0 }
                    .fixedSize()
                Field(text: $argument, placeholder: str("connections.followUps.argument.placeholder"), minWidth: 200,
                      accessibleName: str("connections.followUps.argument.accessibleName"))
                    .frame(width: 200)
                Act(str("connections.followUps.add"), icon: .add) {
                    let arg = argument.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !arg.isEmpty else { return }
                    let key = tools[tool]
                    let q = question.trimmingCharacters(in: .whitespacesAndNewlines)
                    app.core.addFollowUp(file.id, question: q.isEmpty ? str("connections.followUps.defaultQuestion", ["tool": key, "argument": arg]) : q,
                                         tool: key, argument: arg)
                    question = ""
                    argument = ""
                    app.draw()
                }
            }
        }
    }
}

struct FactsPanel: View {
    @EnvironmentObject var app: AppModel
    var facts: [Fact]
    @State private var expanded = false

    var body: some View {
        Expander(expanded: expanded, accessibleName: str("connections.facts.title"), onToggle: { expanded = $0 }) {
            Col(2) {
                Txt(str("connections.facts.title"), 15)
                Lbl(str("connections.facts.subtitle", ["n": facts.count]), Th.muted, 11.5)
            }
        } content: {
            Col(6) {
                ForEach(Texts.datedFirst(facts).prefix(80)) { f in
                    let source = app.sourceArticle(f.source)
                    let status: (String, Color) = f.status == "accepted" ? (str("connections.facts.status.checked"), Th.green)
                        : f.status == "record" ? (str("connections.facts.status.record"), Th.blue) : (str("connections.facts.status.model"), Th.muted)
                    Card(10) {
                        Split(alignment: .top) {
                            Col(2) {
                                Txt(f.sentence, 13.5)
                                Txt("“" + f.quote + "”", 12.5, Th.soft).clamp(3)
                                Lbl(str("connections.facts.meta", ["domain": source.domain, "status": status.0]), status.1)
                            }
                        } right: {
                            Row(4) {
                                IconButton(.check, str("connections.facts.says")) { app.core.judgeFact(f.id, true); app.draw() }
                                IconButton(.cancel, str("connections.facts.doesNotSay")) { app.core.judgeFact(f.id, false); app.draw() }
                                IconButton(.openNew, str("common.openSource")) { app.open(source.url) }
                            }
                        }
                    }
                }
            }
        }
    }
}
