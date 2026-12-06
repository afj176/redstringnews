// Desk (spec/ui.md §5) and the New investigation dialog (§6).
import RedStringUI
import SwiftUI

/// Job(title, work, primary, icon, wait): an Act whose action runs through the work model under
/// the name `title`; asked for while another runs, it waits its turn in the activity drawer.
func Job(_ app: AppModel, _ title: String, icon: Icon? = nil, primary: Bool = false, fill: Bool = false, wait: Bool = true,
         _ run: @escaping @MainActor () async throws -> Void) -> Act {
    Act(title, icon: icon, primary: primary, fill: fill) { app.work(title: title, wait: wait, run) }
}

extension AppModel {
    /// Refresh(ct): Wire.Refresh → "1 new article." / "{n} new articles.".
    func refreshWire() async throws {
        let n = try await core.refreshWire(reporter)
        report(n == 1 ? str("wire.refresh.one") : str("wire.refresh.other", ["n": n]))
        did("refresh")
        wire.sources.loadFinds(core)
        if section == .desk || section == .wire { draw() }
        // One tip at most: the topics the cases suggest, else that the wire can teach (guide.md 3).
        if core.hasSuggestedTopics() {
            tip("suggested")
        } else if !core.followsEnforcement() {
            tip("refreshed")
        }
        try await harvestWire()
    }

    /// HarvestWire (harvest.md 7.2): after every refresh the enforcement records waiting on the wire
    /// are read for their schemes; what was kept is said in a toast.
    func harvestWire() async throws {
        let kept = try await core.harvestWire(reporter)
        if kept > 0 { notify(plural("harvest.wire.title", kept), str("harvest.wire.body")) }
    }

    /// Investigate(topic) (§6).
    func investigate(_ topic: String) async throws {
        let t = topic.trimmingCharacters(in: .whitespacesAndNewlines)
        if t.isEmpty { throw CoreError.message(str("investigation.error.noBrief")) }
        let model = try requireModel()
        report(str("investigation.report.opening", ["topic": t]))
        let id = try await core.investigate(t, model: model, reporter)
        report(str("investigation.report.draftReady"))
        did("investigate")
        draw()
        let title = core.caseFile(id)?.draft.title ?? ""
        notify(str("investigation.notify.title"), title, .success,
               action: (str("investigation.notify.action"), { [weak self] in self?.toasts.close(); self?.openCase(id) }))
        // While the model is still loaded, it says which topics the cases now point to (sources.md 3.3b).
        let said = try await core.topicsAfterDraft()
        if !said.isEmpty { report(str("investigation.report.draftReady") + " " + said) }
    }

    /// The job "Suggest topics": the model is asked which topics the cases and the wire point to.
    func suggestTopics() async throws {
        let said = try await core.suggestTopics(reporter)
        report(said.isEmpty ? "No new topics to suggest." : said)
        if section == .wire { draw() }
    }

    /// Job "New investigation": the dialog opens while the work model runs, so it never waits in
    /// line: asked for while something runs, it is refused (§4.7).
    func newInvestigation() {
        work(title: str("desk.newInvestigation"), wait: false) { [self] in
            let form = TextForm()
            let box = DialogBox(title: str("investigation.dialog.title"), primary: str("investigation.dialog.primary"),
                                close: str("investigation.dialog.close"))
            box.closeOnWorkCancel = true
            box.primaryEnabled = false
            let articles = core.articles()
            box.content = AnyView(InvestigationDialog(form: form, box: box, articles: articles, core: core))
            let ok = await dialogs.show(box)
            if !ok {
                report(str("shell.status.ready"))
                return
            }
            try await investigate(form.text)
        }
    }

    func loadSample() {
        attempt {
            let id = try core.loadSample()
            openCase(id)
            notify(str("desk.sampleLoaded.title"), str("desk.sampleLoaded.body"))
        }
    }
}

struct InvestigationDialog: View {
    @ObservedObject var form: TextForm
    var box: DialogBox
    var articles: [Article]
    var core: Core
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Field(header: str("investigation.dialog.header"), text: $form.text, placeholder: str("investigation.dialog.placeholder"),
                  multiline: 96, minWidth: 420, autofocus: true)
            let blank = form.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            Txt(blank ? "" : Texts.investigationMatch(core.searchIndex(articles, form.text, 50).count), 13, Th.muted)
        }
        .onChange(of: form.text) { _, t in box.primaryEnabled = !t.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    }
}

struct DeskPage: View {
    @EnvironmentObject var app: AppModel

    var body: some View {
        let core = app.core
        let articles = core.articles()
        let cases = core.cases()
        let leads = core.leads(articles)
        let review = cases.filter { $0.status == "Review" }
        let published = cases.filter { $0.status == "Published" }
        return Sheet {
            Banner("darkroom.png", minHeight: 220) {
                VStack(alignment: .leading, spacing: 10) {
                    Lbl(str("desk.banner.label"), Th.red)
                    Display(str("desk.banner.title"), 46)
                    Txt(Texts.deskIntro(articles: articles, leads: leads, cases: cases), 15, Th.soft)
                        .frame(maxWidth: 480, alignment: .leading)
                    Row {
                        Act(str("desk.newInvestigation"), icon: .add, primary: true) { app.newInvestigation() }
                        Job(app, str("desk.refreshWire"), icon: .refresh) { try await app.refreshWire() }
                    }
                }
            }
            NextStepCard()
            MainSide(350) {
                Col(12) {
                    SectionTitle(str("desk.leads.title")) { Count(leads.count) }
                    if leads.isEmpty && articles.isEmpty {
                        EmptyState(.link, str("desk.leads.emptyNoCoverage.title"), str("desk.leads.emptyNoCoverage.body")) {
                            Job(app, str("desk.refreshWire"), primary: true) { try await app.refreshWire() }
                            Act(str("desk.loadSample")) { app.loadSample() }
                        }
                    } else if leads.isEmpty {
                        EmptyState(.link, str("desk.leads.emptyNoLeads.title"), str("desk.leads.emptyNoLeads.body")) {
                            Job(app, str("desk.refreshWire"), primary: true) { try await app.refreshWire() }
                        }
                    } else {
                        let strongest = leads[0].score
                        ForEach(Array(leads.enumerated()), id: \.offset) { _, lead in
                            LeadCard(lead: lead, strongest: strongest)
                        }
                    }
                }
            } side: {
                Col(22) {
                    LiveRunCard(live: app.live)
                    Col(8) {
                        SectionTitle(str("desk.reviewQueue.title")) { Count(review.count) }
                        if review.isEmpty {
                            Txt(str("desk.reviewQueue.empty"), 14, Th.muted)
                        } else {
                            ForEach(review.prefix(6)) { c in CaseTile(file: c) }
                        }
                    }
                    if !published.isEmpty {
                        Col(8) {
                            SectionTitle(str("desk.recentlyPublished.title"))
                            ForEach(published.prefix(3)) { c in CaseTile(file: c) }
                        }
                    }
                    if cases.contains(where: { $0.model == core.sampleModel }) {
                        Act(str("desk.removeSample")) {
                            Task {
                                if await app.confirm(str("desk.removeSample.confirm.title"), str("desk.removeSample.confirm.body"),
                                                     str("desk.removeSample.confirm.yes")) {
                                    core.removeSample()
                                    app.draw()
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

struct LeadCard: View {
    @EnvironmentObject var app: AppModel
    var lead: Lead
    var strongest: Double
    var body: some View {
        var domains: [String] = []
        for s in lead.sources where !domains.contains(s.domain) { domains.append(s.domain) }
        return Card {
            Col(10) {
                Split {
                    Flow(gap: 6) { ForEach(domains.prefix(4), id: \.self) { Chip($0, Th.amber) } }
                } right: {
                    Row {
                        Lbl(str("lead.stories", ["n": lead.sources.count]))
                        ProgressBar(value: strongest > 0 ? lead.score / strongest : 0, track: nil, accessibleName: str("lead.strength.accessibleName"))
                            .frame(width: 90)
                    }
                }
                Head(lead.sources.first?.title ?? "", 20).clamp(3)
                VStack(alignment: .leading, spacing: 3) {
                    ForEach(Array(lead.sources.dropFirst().prefix(2).enumerated()), id: \.offset) { _, a in
                        Text(verbatim: str("lead.otherStory", ["title": a.title])).font(Fonts.ui(13)).foregroundColor(Th.muted).lineLimit(1)
                    }
                }
                Split {
                    Txt(str("lead.shared", ["words": lead.anchor.replacingOccurrences(of: " ", with: ", ")]), 13, Th.soft)
                } right: {
                    Job(app, str("common.investigate"), icon: .search) { try await app.investigate(lead.anchor) }
                }
            }
        }
    }
}

/// Live run (only while work runs): the last 8 activity lines.
struct LiveRunCard: View {
    @ObservedObject var live: LiveModel
    var body: some View {
        if live.running {
            Spine(Th.yarn) {
                Col(10) {
                    Row { Dot(Th.red); Lbl(str("desk.liveRun.title"), Th.red) }
                    VStack(alignment: .leading, spacing: 4) {
                        if live.activity.isEmpty {
                            Txt(str("desk.liveRun.warmingUp"), 13, Th.muted)
                        } else {
                            ForEach(Array(live.activity.suffix(8).enumerated()), id: \.offset) { _, line in
                                Text(verbatim: line).font(Fonts.mono(12.5)).foregroundColor(Th.soft).lineLimit(2)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Case tile (Desk and Case files list).
struct CaseTile: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    var body: some View {
        let selected = file.id == app.selectedCase && app.section == .cases
        return Tile(file.draft.title, colors: selected ? TileColors(rest: Th.selectedBg, hover: Th.selectedBg, border: Th.yarn) : .plain,
                    action: { app.openCase(file.id) }) {
            VStack(alignment: .leading, spacing: 5) {
                Split {
                    Lbl(Fmt.rsn(file.id), Th.amber)
                } right: {
                    Lbl(Fmt.ago(file.date))
                }
                Head(file.draft.title, 16).clamp(3)
                Txt(Texts.caseTileStatus(file), 12.5, Th.muted)
                ProgressBar(value: Double(file.factCheck) / 100, track: Th.edge, accessibleName: str("caseTile.progress.accessibleName"))
                    .padding(.top, 4)
            }
        }
    }
}
