// Case files (spec/ui.md §9, §9.1), the Archive (§10), media controls (§9.10) and the Markdown export (§9.13).
import AppKit
import QuickLookThumbnailing
import RedStringUI
import SwiftUI

/// Case view state kept for the session.
@MainActor
final class CaseViewState: ObservableObject {
    /// Board, Dossier, Review, Connections, Hypotheses: remembered across cases.
    var tab = 0
    /// The Connections filter (board.md §2): kept for the session, reset when another case is shown.
    var linkFilter = LinkFilter()
    var linkFilterCase: Int64 = 0
    /// Why not? (board.md §3): the two parties chosen and the answer, kept until another case is shown.
    var whyCase: Int64 = 0
    var whyA: Int64 = 0
    var whyB: Int64 = 0
    var whyPaths: [WhyPath]?

    /// Resets the filter and the Why not? answer when another case is shown.
    func show(_ caseId: Int64) {
        guard linkFilterCase != caseId else { return }
        linkFilter = LinkFilter()
        linkFilterCase = caseId
        whyCase = caseId
        whyA = 0
        whyB = 0
        whyPaths = nil
    }
    var copilotCase: Int64 = 0
    var copilotQuestion = ""
    var copilotAnswer = ""
}

extension AppModel {
    /// Sources can leave the wire: a missing one shows as "Source no longer on the wire".
    func sourceArticle(_ id: Int64) -> Article {
        core.article(id) ?? Article(id: id, title: str("cases.missingSource.title"), url: Article.missingURL, body: "", date: "")
    }

    /// Attach (from a story): copy into media/ by SHA-256, add the exhibit if new.
    func attach(to article: Article) async throws {
        guard let file = await Panels.open(extensions: ["png", "jpg", "jpeg", "wav", "mp4", "mov"]).first else { return }
        let path = try core.attach(file)
        if !core.exhibits().contains(where: { $0.file == path && $0.source == article.id }) {
            core.addExhibit(source: article.id, file: path, description: "", model: "")
        }
        report(str("exhibit.attached", ["title": article.title]))
        draw()
    }

    /// Analyze an exhibit with the model's projector.
    func analyze(_ item: Exhibit) async throws {
        if core.projector.isEmpty { throw CoreError.message(str("exhibit.error.noProjector")) }
        let bytes: [UInt8]
        let mime: String
        if item.ext == "wav" {
            let size = (try? FileManager.default.attributesOfItem(atPath: item.file)[.size] as? NSNumber)?.int64Value ?? 0
            if size > 16 * 1024 * 1024 { throw CoreError.message(str("exhibit.error.wavTooBig")) }
            bytes = [UInt8](try Data(contentsOf: URL(fileURLWithPath: item.file)))
            mime = "audio/wav"
        } else {
            // A 1024px preview image from the system thumbnailer, sent as PNG.
            let request = QLThumbnailGenerator.Request(fileAt: URL(fileURLWithPath: item.file), size: CGSize(width: 1024, height: 1024),
                                                       scale: 1, representationTypes: .thumbnail)
            let thumb: QLThumbnailRepresentation
            do { thumb = try await QLThumbnailGenerator.shared.generateBestRepresentation(for: request) } catch {
                throw CoreError.message(str("exhibit.error.noPreview"))
            }
            guard let png = NSBitmapImageRep(cgImage: thumb.cgImage).representation(using: .png, properties: [:]) else {
                throw CoreError.message(str("exhibit.error.noPreview"))
            }
            bytes = [UInt8](png)
            mime = "image/png"
        }
        try await core.analyze(item, mediaType: mime, bytes: bytes, model: try requireModel(), reporter)
        draw()
        report(str("exhibit.saved"))
    }

    /// Export as Markdown (§9.13).
    func exportCase(_ c: CaseFile) async {
        guard let path = await Panels.save(name: str("common.rsnId", ["id000": Fmt.three(Int(c.id))]),
                                           typeName: str("caseExport.fileType"), ext: ".md") else { return }
        do {
            let md = Texts.caseMarkdown(c, article: sourceArticle, figures: core.figures(c.id))
            try md.write(toFile: path, atomically: true, encoding: .utf8)
            notify(str("caseExport.done.title"), (path as NSString).lastPathComponent)
        } catch {
            fail(error)
        }
    }
}

struct CasesPage: View {
    @EnvironmentObject var app: AppModel
    var archive: Bool

    var body: some View {
        if archive {
            if app.selectedCase != 0, let c = app.core.caseFile(app.selectedCase), c.status == "Published" {
                CaseView(file: c, archive: true)
            } else {
                ArchiveGrid()
            }
        } else {
            openCases
        }
    }

    @ViewBuilder var openCases: some View {
        let cases = app.core.cases().filter { $0.status != "Published" }
        if cases.isEmpty {
            Sheet {
                PageTitle(str("cases.title"), str("cases.subtitle"))
                EmptyState(.folderOpen, str("cases.empty.title"), str("cases.empty.body")) {
                    Act(str("cases.empty.openDesk"), primary: true) { app.go(.desk) }
                    Act(str("cases.empty.loadSample")) { app.loadSample() }
                }
            }
        } else {
            let c = cases.first(where: { $0.id == app.selectedCase }) ?? cases[0]
            if app.boardFull {
                // Full screen (§9.2): the Case files page is the board alone, with its frame and toolbar.
                BoardView(file: c, full: true, setFull: { app.setBoardFull($0) })
                    .onAppear { app.selectedCase = c.id }
            } else {
            GeometryReader { g in
                let compact = Layouts.caseListHidden(width: Double(g.size.width))
                HStack(spacing: 0) {
                    if !compact {
                        ScrollView(.vertical) {
                            Col(8) {
                                SectionTitle(str("cases.title")) { Count(cases.count) }
                                ForEach(cases) { item in CaseTile(file: item) }
                            }
                            .padding(EdgeInsets(top: 18, leading: 16, bottom: 18, trailing: 16))
                        }
                        .frame(width: 270)
                        .background(Color(RGBA(hex: "#110E0A") ?? .missing))
                        .overlay(alignment: .trailing) { Rectangle().fill(Th.edge).frame(width: 1) }
                    }
                    VStack(spacing: 0) {
                        if c.model == app.core.sampleModel { SampleBanner() }
                        if compact && cases.count > 1 {
                            Combo(items: cases.map { str("cases.picker.item", ["id000": Fmt.three(Int($0.id)), "title": $0.draft.title]) },
                                  selected: cases.firstIndex(of: c) ?? 0, fill: true, accessibleName: str("cases.picker.accessibleName")) { i in
                                if cases[i].id != c.id { app.openCase(cases[i].id) }
                            }
                            .padding(EdgeInsets(top: 12, leading: 24, bottom: 0, trailing: 24))
                        }
                        CaseView(file: c, archive: false)
                    }
                }
            }
            .onAppear { app.selectedCase = c.id }
            }
        }
    }
}

// MARK: Case view (§9.1)

struct CaseView: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    var archive: Bool

    var body: some View {
        let c = file
        let state = app.casesState
        let legal = Texts.legalChip(c)
        let sources = Set(c.draft.claims.map(\.source)).count
        return VStack(alignment: .leading, spacing: 12) {
            Split(alignment: .top) {
                Col(8) {
                    Flow(gap: 6) {
                        Chip(Fmt.rsn(c.id), Th.amber)
                        Chip(c.status, Th.tone(Texts.statusTone(c.status)), filled: true)
                        Chip(str("caseView.verified", ["percent": c.factCheck]), Th.tone(Texts.verifiedTone(c.factCheck)))
                        Chip(legal.0, Th.tone(legal.1))
                        Chip(str("caseView.claimsSources", ["claims": c.draft.claims.count, "sources": sources]))
                        Chip(c.model)
                    }
                    Display(c.draft.title, 32).clamp(2)
                }
            } right: {
                Row(8) {
                    if archive {
                        Act(str("archive.back"), icon: .back) { app.selectedCase = 0; app.navToken &+= 1; app.draw() }
                    }
                    IconButton(.export, str("caseView.export")) { Task { await app.exportCase(c) } }
                    if c.status != "Review" {
                        Act(str("caseView.reopen")) {
                            app.attempt {
                                try app.core.transition(c.id, "Review")
                                app.openCase(c.id)
                            }
                        }
                    }
                }
            }
            SelectorBar(items: [(str("caseView.tab.board"), .pin), (str("caseView.tab.dossier"), .document),
                                (str("caseView.tab.review"), .checklist), (str("caseView.tab.connections"), .link),
                                (str("caseView.tab.hypotheses"), .lightbulb)],
                        selected: state.tab) { i in state.tab = i; app.draw() }
                .padding(.leading, -10)
            Group {
                if state.tab == 0 {
                    BoardView(file: c, setFull: archive ? nil : { app.setBoardFull($0) })
                } else {
                    ScrollView(.vertical) {
                        Group {
                            switch state.tab {
                            case 1: DossierTab(file: c)
                            case 2: ReviewTab(file: c)
                            case 3: ConnectionsTab(file: c)
                            default: HypothesesTab(file: c)
                            }
                        }
                        .padding(EdgeInsets(top: 4, leading: 0, bottom: 20, trailing: 14))
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .padding(EdgeInsets(top: 18, leading: 24, bottom: 18, trailing: 24))
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

/// Quote block: Serif italic 15.5 soft; 3px yarn left border; padding [14, 2, 0, 2].
struct QuoteBlock: View {
    var quote: String
    var body: some View {
        Text(verbatim: "“" + quote + "”").font(Fonts.serif(15.5, italic: true)).foregroundColor(Th.soft).selectable()
            .fixedSize(horizontal: false, vertical: true)
            .padding(EdgeInsets(top: 2, leading: 14, bottom: 2, trailing: 0))
            .overlay(alignment: .leading) { Rectangle().fill(Th.yarn).frame(width: 3) }
    }
}

/// Ruling combo: saves the claim's state into the case meta.
struct RulingPicker: View {
    @EnvironmentObject var app: AppModel
    var caseId: Int64
    var index: Int
    var current: String
    var changed: (() -> Void)? = nil
    var body: some View {
        Combo(items: Texts.rulings.map(Texts.rulingWord), selected: max(0, Texts.rulings.firstIndex(of: current) ?? 0), minWidth: 130,
              accessibleName: str("ruling.accessibleName", ["n": index + 1])) { i in
            guard let c = app.core.caseFile(caseId) else { return }
            app.core.saveMeta(caseId, c.meta.withState(index, Texts.rulings[i], claims: c.draft.claims.count))
            changed?()
        }
        .fixedSize()
    }
}

// MARK: Media controls (§9.10)

struct MediaControls: View {
    @EnvironmentObject var app: AppModel
    var exhibits: [Exhibit]
    var body: some View {
        Col(8) {
            ForEach(exhibits) { item in
                Card(12) {
                    Col(8) {
                        Split {
                            Row(8) {
                                Chip(item.ext, Th.blue)
                                Txt(item.model, 12, Th.muted)
                            }
                        } right: {
                            Row(8) {
                                Job(app, str("exhibit.open")) { app.open(URL(fileURLWithPath: item.file).absoluteString) }
                                Job(app, str("exhibit.analyze")) { try await app.analyze(item) }
                            }
                        }
                        Txt(item.description.isEmpty ? str("exhibit.awaiting") : item.description, 13.5, Th.soft)
                    }
                }
            }
        }
    }
}

// MARK: Archive (§10)

struct ArchiveGrid: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let published = app.core.cases().filter { $0.status == "Published" }
        return Sheet {
            if published.isEmpty {
                PageTitle(str("archive.title"), str("archive.subtitleEmpty"))
                EmptyState(.package, str("archive.empty.title"), str("archive.empty.body")) {
                    Act(str("archive.empty.action"), primary: true) { app.go(.cases) }
                }
            } else {
                PageTitle(str("archive.title"), published.count == 1 ? str("archive.subtitle.one") : str("archive.subtitle.other", ["n": published.count]))
                WidthReader { w in
                    let columns = max(1, Int(w / 330))
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(0..<((published.count + columns - 1) / columns), id: \.self) { row in
                            HStack(alignment: .top, spacing: 0) {
                                ForEach(published[(row * columns)..<min(published.count, row * columns + columns)]) { c in
                                    ArchiveTile(file: c)
                                        .frame(width: 314, height: 252)
                                        .padding(EdgeInsets(top: 0, leading: 0, bottom: 16, trailing: 16))
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

struct ArchiveTile: View {
    @EnvironmentObject var app: AppModel
    var file: CaseFile
    @State private var hover = false
    var body: some View {
        let pp = Th.paper
        let c = file
        return Button { app.openCase(c.id) } label: {
            VStack(alignment: .leading, spacing: 0) {
                Col(8) {
                    Split {
                        Lbl(Fmt.rsn(c.id), Color(pp.idRed))
                    } right: {
                        Lbl(Fmt.ago(c.date), Color(pp.dateBrown))
                    }
                    Display(c.draft.title, 23, Color(pp.headline)).clamp(3)
                    Rectangle().fill(Color(pp.rule).opacity(90.0 / 255)).frame(height: 1)
                    Text(verbatim: c.draft.summary).font(Fonts.serif(13.5)).foregroundColor(Color(pp.body)).lineLimit(4)
                }
                Spacer(minLength: 0)
                Lbl(str("archive.tile.foot", ["claims": c.draft.claims.count, "sources": Set(c.draft.claims.map(\.source)).count]),
                    Color(pp.dateBrown))
            }
            .padding(18)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(RoundedRectangle(cornerRadius: 2).fill(Color(hover ? pp.archiveHover : pp.archiveBg)))
            .overlay(RoundedRectangle(cornerRadius: 2).strokeBorder(Color(pp.archiveBorder), lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(PressRestStyle())
        .onHover { hover = $0 }
        .accessibilityLabel(c.draft.title)
    }
}

/// Pressed shows the rest colour (the label draws its own background).
struct PressRestStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { configuration.label }
}
