// The Sources tab of the source wire (sources.md §5; windows/RedString/SourcesTab.cs): one box
// that takes anything, a wire proposed for the beat on first run, the sources followed and the
// research sources built in.
import AppKit
import RedStringUI
import SwiftUI

/// The research sources investigators use, with the host each one reads.
let researchSources: [(name: String, host: String)] = [
    ("Web search", "html.duckduckgo.com"),
    ("Worldwide news", "api.gdeltproject.org"),
    ("Federal spending", "api.usaspending.gov"),
    ("Campaign donations", "api.open.fec.gov"),
    ("Lobbying", "lda.gov"),
    ("Company registries", "search.gleif.org"),
    ("SEC filings", "efts.sec.gov"),
    ("Offshore leaks", "offshoreleaks.icij.org"),
    ("Sanctions lists", "sanctionslistservice.ofac.treas.gov"),
    ("Nonprofit filings", "projects.propublica.org"),
    ("Court opinions", "www.courtlistener.com"),
    ("Federal rules", "www.federalregister.gov"),
    ("DocumentCloud", "api.www.documentcloud.org"),
    ("Internet Archive", "archive.org"),
    ("Historic newspapers", "www.loc.gov"),
    ("Research papers", "eutils.ncbi.nlm.nih.gov"),
    ("LittleSis", "littlesis.org"),
    ("Wikidata", "www.wikidata.org"),
]

enum SourceLook {
    static let tan = Color(.sRGB, red: 0xC9 / 255.0, green: 0x8F / 255.0, blue: 0x5A / 255.0, opacity: 1)

    static func partColor(_ part: String) -> Color {
        switch part {
        case "local": return Th.red
        case "regional": return Th.amber
        case "national": return Th.soft
        case "wire": return Th.muted
        case "records": return Th.blue
        default: return tan
        }
    }

    static func kindTag(_ kind: String) -> (text: String, color: Color) {
        switch kind {
        case "records": return ("Records", Th.blue)
        case "search": return ("Search", Th.blue)
        case "watch": return ("Watch", Th.amber)
        case "doc": return ("Doc", Th.soft)
        case "story": return ("Story", Th.green)
        case "place": return ("Place", Th.amber)
        default: return ("Feed", Th.red)
        }
    }
}

/// One part of the mix and how many sources are in it.
struct MixPart: Identifiable {
    var part: String
    var count: Int
    var id: String { part }
}

// MARK: state

/// The Sources tab's state, kept across redraws so a refresh does not lose a lookup.
@MainActor
final class SourcesState: ObservableObject {
    /// Bumped when a lookup is repainted (at most every 150 ms while lookups report).
    @Published var painted = 0
    /// The add box (5.2).
    @Published var addText = ""
    /// "stories" or "sources"; "" until the page is first shown.
    var tab = ""

    // The add box's results (5.3).
    var lookup: SourceLookup?

    // The first-run proposal (5.4).
    var beatOpen = false
    var beatLoaded = false
    var beatPlaces: [Place] = []
    var beatTopics: [String] = []
    var beatLanguages: [String] = []
    var beatFocus = ""
    var proposal: SourceLookup?
    let known = SourceKnown()
    var beatPaste: SourceLookup?
    private var proposalDelay: Task<Void, Never>?

    // Lookups report from many checks at once; the screen is repainted at most every 150 ms.
    private var paintTimer: Timer?
    private var lookupDirty = false
    private var proposalDirty = false

    func repaint() { painted &+= 1 }

    func startPainting() {
        guard paintTimer == nil else { return }
        paintTimer = Timer.scheduledTimer(withTimeInterval: 0.15, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
    }

    private func tick() {
        var paint = false
        if lookupDirty { lookupDirty = false; paint = true }
        if proposalDirty { proposalDirty = false; paint = true }
        if paint { repaint() }
        let busy = lookup?.done == false || proposal?.done == false || beatPaste?.done == false
        if !busy && !lookupDirty && !proposalDirty {
            paintTimer?.invalidate()
            paintTimer = nil
        }
    }

    // MARK: the add box

    func look(_ app: AppModel) {
        let text = addText.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.isEmpty { return }
        let header: String
        switch app.core.lookupHeader(text) {
        case .failure(let e):
            app.report(e.errorDescription ?? "")
            return
        case .success(let h):
            header = h
        }
        lookup?.stop()
        let l = SourceLookup(header: header) { [weak self] in self?.lookupDirty = true }
        lookup = l
        repaint()
        startPainting()
        app.core.resolve(l, text, languages: beatLanguagesOrSystem(app.core), plainErrors: true) { [weak self] in
            self?.lookupDirty = true
        }
    }

    func closeLookup() {
        lookup?.stop()
        lookup = nil
        repaint()
    }

    /// Checks or unchecks a row wherever it is shown.
    func set(_ uid: Int, _ on: Bool) {
        for l in [lookup, beatPaste, proposal] { l?.set(uid, checked: on) }
        repaint()
    }

    /// FollowRows(rows, after): follows the checked rows, then fetches their last 30 days.
    func follow(_ app: AppModel, _ lookups: [SourceLookup?], _ uids: Set<Int>, before: @escaping @MainActor () -> Void = {},
                after: @escaping @MainActor () -> Void) {
        app.work { [weak app] in
            guard let app else { return }
            before()
            try await app.core.followRows(lookups, uids, after: after, draw: { app.draw() }, app.reporter)
        }
    }

    func chooseFile(_ app: AppModel) {
        Task { @MainActor in
            guard let path = await Panels.open(extensions: ["opml", "xml", "pdf"]).first else { return }
            let name = (path as NSString).lastPathComponent
            if (path as NSString).pathExtension.lowercased() == "pdf" {
                // A document of the reporter's own goes in through the usual import path.
                app.work { [weak app] in
                    guard let app else { return }
                    let results = try await app.core.bring([path], confidential: false, app.reporter)
                    app.report(results.contains { $0.added } ? "Kept \(name) as a primary document." : "\(name) was already kept.")
                }
                return
            }
            var text = (try? String(contentsOfFile: path, encoding: .utf8)) ?? ""
            if text.hasPrefix("\u{FEFF}") { text.removeFirst() }
            if !text.drop { $0.isWhitespace }.hasPrefix("<") { text = "" }
            addText = text
            app.draw()
            look(app)
        }
    }

    // MARK: first run: a wire built for the beat (5.4)

    func openBeat(_ focus: String, _ core: Core) {
        beatOpen = true
        beatFocus = focus
        if !beatLoaded {
            beatLoaded = true
            loadBeat(core)
        }
        propose(core, 0)
    }

    private func loadBeat(_ core: Core) {
        beatTopics = core.setting("beat-topics").split(separator: ",").map(String.init)
        if beatTopics.isEmpty { beatTopics = ["local-government", "contracts"] }
        beatLanguages = core.setting("beat-languages").split(separator: ",").map(String.init)
        if beatLanguages.isEmpty { beatLanguages = Array(SourcesState.systemLanguages().prefix(2)) }
        if beatPlaces.isEmpty { beatPlaces = core.beatPlaces() }
        if beatPlaces.isEmpty, let home = core.homePlace(SourcesState.systemRegion()) { beatPlaces.append(home) }
    }

    static func systemRegion() -> String { Locale.current.region?.identifier ?? "" }

    static func systemLanguages() -> [String] {
        var found: [String] = []
        for tag in Locale.preferredLanguages where tag.count >= 2 {
            let two = String(tag.prefix(2)).lowercased()
            if !found.contains(two) { found.append(two) }
        }
        if found.isEmpty { found.append(Locale.current.language.languageCode?.identifier ?? "en") }
        return found
    }

    func beatLanguagesOrSystem(_ core: Core) -> [String] {
        if !beatLoaded {
            let saved = core.setting("beat-languages").split(separator: ",").map(String.init)
            return saved.isEmpty ? Array(SourcesState.systemLanguages().prefix(2)) : saved
        }
        return beatLanguages
    }

    /// Re-runs the proposal after the answers have been still for a moment.
    func propose(_ core: Core, _ delayMs: Int = 600) {
        proposalDelay?.cancel()
        let ms = UInt64(max(1, delayMs))
        proposalDelay = Task { @MainActor [weak self, weak core] in
            try? await Task.sleep(nanoseconds: ms * 1_000_000)
            guard !Task.isCancelled, let self, let core else { return }
            self.runProposal(core)
        }
    }

    private func runProposal(_ core: Core) {
        proposal?.stop()
        let p = SourceLookup { [weak self] in self?.proposalDirty = true }
        proposal = p
        repaint()
        startPainting()
        core.propose(p, places: beatPlaces, topics: beatTopics, languages: beatLanguages, known: known) { [weak self] in
            self?.proposalDirty = true
        }
    }

    func startFrom(_ text: String, _ core: Core) {
        beatPaste?.stop()
        let l = SourceLookup { [weak self] in self?.proposalDirty = true }
        beatPaste = l
        startPainting()
        core.resolve(l, text, languages: beatLanguages, plainErrors: false) { [weak self, weak core] in
            guard let self else { return }
            // A place it found joins the beat.
            for p in l.places where !self.beatPlaces.contains(where: { $0.name == p.name }) {
                self.beatPlaces.append(p)
                if let core { self.propose(core) }
            }
            self.proposalDirty = true
        }
    }

    func addPlace(_ p: Place) {
        if !beatPlaces.contains(where: { $0.name == p.name && $0.country == p.country }) { beatPlaces.append(p) }
    }

    /// Every row the proposal and the pasted start have, without places, once each.
    func proposalRows() -> [SourceRow] {
        var rows: [SourceRow] = []
        var seen = Set<String>()
        for l in [beatPaste, proposal] {
            guard let l else { continue }
            for r in l.rows where r.kind != "place" && seen.insert(r.url.isEmpty ? r.name : r.url).inserted { rows.append(r) }
        }
        return rows
    }

    func closeBeat(_ core: Core) {
        beatOpen = false
        proposal?.stop()
        beatPaste?.stop()
        proposalDelay?.cancel()
        core.set("sources-setup", "done")
    }

    func startWire(_ app: AppModel, _ uids: Set<Int>) {
        let core = app.core
        follow(app, [beatPaste, proposal], uids, before: { [weak self] in
            guard let self else { return }
            core.set("beat-topics", core.beatTopics().filter { self.beatTopics.contains($0.key) }.map(\.key).joined(separator: ","))
            core.set("beat-languages", self.beatLanguages.joined(separator: ","))
            core.setBeatPlaces(self.beatPlaces)
            self.closeBeat(core)
        }, after: {})
    }
}

// MARK: the tab

struct SourcesTab: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var s: SourcesState
    var feeds: [Feed]

    var body: some View {
        Col(18) {
            AddCard(s: s, feeds: feeds)
            if s.beatOpen { BeatCard(s: s) }
            YourSources(feeds: feeds)
            ResearchShelf()
        }
    }
}

/// HyperlinkButton: red text, no frame.
struct LinkButton: View {
    var title: String
    var action: () -> Void
    init(_ title: String, action: @escaping () -> Void) { self.title = title; self.action = action }
    var body: some View {
        Button(action: action) {
            Text(verbatim: title).font(Fonts.ui(13.5)).foregroundColor(Th.red).lineLimit(1)
                .padding(EdgeInsets(top: 2, leading: 4, bottom: 2, trailing: 4))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
    }
}

/// A bar split by the parts of the mix, each in its colour (2.10). Nil width stretches.
struct MixBar: View {
    @EnvironmentObject var app: AppModel
    var mix: [MixPart]
    var width: CGFloat?
    var body: some View {
        let total = mix.reduce(0) { $0 + $1.count }
        let shown = mix.filter { $0.count > 0 }
        return GeometryReader { g in
            HStack(spacing: 0) {
                ForEach(shown) { m in
                    Rectangle().fill(SourceLook.partColor(m.part))
                        .frame(width: total == 0 ? 0 : g.size.width * CGFloat(m.count) / CGFloat(total))
                        .help(app.core.sourceLegend(m.part, m.count))
                }
            }
        }
        .frame(width: width, height: 8)
        .frame(maxWidth: width == nil ? .infinity : nil, alignment: .leading)
        .background(Th.edge)
        .clipShape(RoundedRectangle(cornerRadius: 4))
    }
}

struct MixLegend: View {
    @EnvironmentObject var app: AppModel
    var mix: [MixPart]
    var zeros = false
    var body: some View {
        Flow(gap: 12) {
            ForEach(mix.filter { $0.count > 0 || zeros }) { m in
                HStack(spacing: 5) {
                    RoundedRectangle(cornerRadius: 1).fill(SourceLook.partColor(m.part)).frame(width: 8, height: 8)
                    Txt(app.core.sourceLegend(m.part, m.count), 12.5, m.count == 0 ? Th.muted : Th.soft)
                }
            }
        }
    }
}

func mixParts(_ mix: [(part: String, count: Int)]) -> [MixPart] { mix.map { MixPart(part: $0.part, count: $0.count) } }

// MARK: the add box (5.2, 5.3)

struct AddCard: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var s: SourcesState
    var feeds: [Feed]

    var body: some View {
        let mix = app.core.sourceMix(feeds)
        let thin = app.core.sourceThin(mix)
        let fill = thin.isEmpty ? "Fill a gap" : "Fill a gap: " + String(app.core.sourceLegend(thin, 0).dropFirst(2))
        return Card(16) {
            Col(12) {
                HStack(alignment: .top, spacing: 8) {
                    AddBox(text: $s.addText, look: { s.look(app) }, escape: {
                        guard s.lookup != nil else { return false }
                        s.closeLookup()
                        return true
                    })
                    IconButton(.openFile, "Choose a feed list (.opml) or a PDF") { s.chooseFile(app) }
                        .padding(.top, 2)
                    Act("Look it up", primary: true) { s.look(app) }
                        .padding(.top, 2)
                }
                HStack(spacing: 14) {
                    MixBar(mix: mixParts(mix), width: 220)
                    MixLegend(mix: mixParts(mix)).frame(maxWidth: .infinity, alignment: .leading)
                    LinkButton(fill) {
                        s.openBeat(thin, app.core)
                        app.draw()
                    }
                    .help("Propose sources for your beat again, for the thinnest part of the mix")
                }
                if let l = s.lookup { LookupPanel(s: s, lookup: l) }
            }
        }
    }
}

/// The add box: Enter looks it up; a pasted feed list keeps its line breaks; Escape closes the results.
struct AddBox: View {
    @Binding var text: String
    var look: () -> Void
    var escape: () -> Bool
    @FocusState private var focused: Bool

    var body: some View {
        TextField("", text: $text,
                  prompt: Text(verbatim: "Paste a site, feed, article, PDF or a name").foregroundColor(Th.c("components.textBox.placeholder")),
                  axis: .vertical)
            .textFieldStyle(.plain)
            .font(Fonts.ui(15))
            .foregroundColor(Th.c("components.textBox.rest.fg"))
            .lineLimit(1...5)
            .focused($focused)
            .onSubmit(look)
            .onKeyPress(.escape) { escape() ? .handled : .ignored }
            .padding(EdgeInsets(top: 9, leading: 12, bottom: 9, trailing: 12))
            .frame(maxWidth: .infinity, maxHeight: 120, alignment: .topLeading)
            .background(RoundedRectangle(cornerRadius: 4).fill(focused ? Th.c("components.textBox.focused.bg") : Th.c("components.textBox.rest.bg")))
            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Th.c("components.textBox.rest.border"), lineWidth: 1))
            .overlay(alignment: .bottom) {
                if focused { Rectangle().fill(Th.accent).frame(height: 2).padding(.horizontal, 1) }
            }
            .clipShape(RoundedRectangle(cornerRadius: 4))
            .accessibilityLabel("Add a source")
    }
}

struct LookupHeader: View {
    var header: String
    var done: Bool
    var progress: String
    var body: some View {
        Split {
            Txt(header, 14, Th.ink, weight: .semibold)
        } right: {
            if done {
                Txt(progress, 12, Th.muted)
            } else {
                HStack(spacing: 8) { Ring(size: 18); Txt(progress, 12, Th.muted) }
            }
        }
        .padding(.bottom, 6)
    }
}

struct LookupPanel: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var s: SourcesState
    var lookup: SourceLookup

    var body: some View {
        let rows = lookup.rows
        let on = rows.filter { $0.checked && $0.state == "proposed" }.count
        let left = rows.filter { $0.state == "left" }.count
        let stories = rows.filter { $0.checked && $0.kind == "story" }.count
        let addsStory = stories > 0 && on == stories
        let help = rows.count > 6 ? "\(rows.count) found, \(left) left out." : "Track records start from the first refresh."
        return VStack(alignment: .leading, spacing: 0) {
            Rectangle().fill(Th.edge).frame(height: 1).padding(EdgeInsets(top: 2, leading: 0, bottom: 10, trailing: 0))
            LookupHeader(header: lookup.header, done: lookup.done, progress: lookup.progress)
            ForEach(rows) { r in CandidateRowView(s: s, row: r) }
            if rows.isEmpty && !lookup.done { Txt("Nothing found yet.", 13, Th.muted) }
            if rows.isEmpty && lookup.done { Txt("Nothing to follow here. Try the site's address, or a name.", 13, Th.muted) }
            Split {
                Txt(help, 12.5, Th.muted)
            } right: {
                Row(8) {
                    Act("Close") { s.closeLookup() }
                    Act(on == 1 ? "Follow with 1 source" : "Follow with \(on) sources", primary: true) {
                        let uids = Set(rows.map(\.id))
                        s.follow(app, [s.lookup], uids, after: { s.closeLookup() })
                    }
                    .disabled(on == 0)
                    .accessibilityLabel(addsStory ? "Add the story" : (on == 1 ? "Follow with 1 source" : "Follow with \(on) sources"))
                }
            }
            .padding(.top, 10)
        }
    }
}

/// One proposed row (5.5): checkbox, name · detail, metric, kind tag.
struct CandidateRowView: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var s: SourcesState
    var row: SourceRow

    var body: some View {
        let c = row
        let muted = c.state == "left" || c.state == "yours"
        var detail = c.detail
        if !c.why.isEmpty && !detail.contains(c.why) && c.metric != c.why && c.state == "proposed" {
            detail = app.core.sourceJoin(detail, c.why)
        }
        let tag = SourceLook.kindTag(c.kind)
        return HStack(spacing: 12) {
            lead.frame(width: 28, alignment: .leading)
            line(detail, muted).frame(maxWidth: .infinity, alignment: .leading).help(c.tip)
            metric
            Chip(tag.text, tag.color).frame(width: 70, alignment: .trailing)
        }
        .padding(.vertical, 7)
        .frame(minHeight: 38)
        .overlay(alignment: .bottom) { Rectangle().fill(Th.edge).frame(height: 1) }
        .opacity(muted ? 0.78 : 1)
    }

    @ViewBuilder var lead: some View {
        let c = row
        if c.state == "proposed" && c.kind != "place" {
            CheckBox(nil, isOn: c.checked, accessibleName: c.name) { on in s.set(c.id, on) }
        } else if c.state == "yours" {
            Glyph(.check, 13, Th.green)
        } else if c.state == "checking" {
            Ring(size: 18)
        } else if c.state == "needs" {
            Glyph(Icon(name: "exclamationmark.triangle"), 13, Th.amber)
        } else if c.kind == "place" {
            Glyph(.mapPin, 14, Th.amber)
        } else {
            Color.clear.frame(width: 1, height: 1)
        }
    }

    func line(_ detail: String, _ muted: Bool) -> some View {
        let c = row
        var t = Text(verbatim: "")
        if c.state == "left" { t = t + Text(verbatim: "Left out: ").font(Fonts.ui(13.5)).foregroundColor(Th.muted) }
        t = t + Text(verbatim: c.name.isEmpty ? c.url : c.name).font(Fonts.ui(14)).foregroundColor(muted ? Th.muted : Th.ink)
        if !detail.isEmpty { t = t + Text(verbatim: " · " + detail).font(Fonts.ui(12.5)).foregroundColor(Th.muted) }
        return t.lineLimit(1).truncationMode(.tail)
    }

    @ViewBuilder var metric: some View {
        let c = row
        if c.kind == "place", let place = c.place {
            LinkButton("Build a wire") {
                s.addPlace(place)
                s.openBeat("", app.core)
                s.closeLookup()
                app.draw()
            }
        } else if c.state == "needs" {
            LinkButton("Settings") { app.wireSettings() }
        } else {
            Txt(c.metric, 12.5, c.tone == "good" ? Th.green : c.tone == "warn" ? Th.amber : Th.soft).fixedSize()
        }
    }
}

// MARK: your sources (5.6)

struct YourSources: View {
    @EnvironmentObject var app: AppModel
    var feeds: [Feed]

    var body: some View {
        let parts = Core.sourceParts
        func order(_ f: Feed) -> Int { parts.firstIndex(of: app.core.sourcePart(f)) ?? -1 }
        let shown = feeds.enumerated().sorted { a, b in
            let x = (a.element.enabled ? 0 : 1, order(a.element), a.element.id)
            let y = (b.element.enabled ? 0 : 1, order(b.element), b.element.id)
            return x != y ? x < y : a.offset < b.offset
        }.map(\.element)
        return Col(12) {
            SectionTitle("Your sources · \(feeds.count)") { Txt("paused ones are dimmed", 12.5, Th.muted) }
            if shown.isEmpty {
                Txt("You don't follow any sources yet. Paste one above, or let the wire propose them.", 13.5, Th.muted)
            } else {
                Flow(gap: 10) {
                    ForEach(shown) { f in SourceTile(feed: f) }
                }
            }
        }
    }
}

struct SourceTile: View {
    @EnvironmentObject var app: AppModel
    var feed: Feed
    @State private var menu = false

    var body: some View {
        let f = feed
        let ok = f.status == "Ready" || f.status.hasPrefix("Watching") || f.status.contains(" new") || f.status.contains("changed")
            || f.status.contains("nothing new")
        let name = app.core.sourceName(f)
        let status = f.kind == "doc" ? "Kept as a document" : f.status == "Ready" ? "Waiting for the first refresh" : f.status
        let meta = f.meta
        let part = app.core.sourcePart(f)
        let scope = part == "national" ? ((meta["scope"] ?? "").isEmpty ? "" : "national") : part
        var detail = app.core.sourceJoin(scope, meta["place"] ?? "", meta["language"].map { app.core.sourceLanguage($0) } ?? "")
        if detail.isEmpty, let why = meta["why"] { detail = why }
        let tag = SourceLook.kindTag(f.kind)
        return Tile(name, padding: EdgeInsets(top: 10, leading: 12, bottom: 10, trailing: 12), action: { menu = true }) {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 7) {
                    Dot(!f.enabled ? Th.muted : ok ? Th.green : Th.red)
                    Txt(name, 14, Th.ink, weight: .semibold).clamp(1)
                }
                Txt(status, 12, ok || !f.enabled ? Th.muted : Th.red).clamp(1)
                Split(gap: 6) { Txt(detail, 12, Th.soft).clamp(1) } right: { Chip(tag.text, tag.color) }
            }
        }
        .frame(width: 236)
        .opacity(f.enabled ? 1 : 0.55)
        .help(f.url)
        .popover(isPresented: $menu, arrowEdge: .bottom) {
            FlyoutList(items: items(f, meta)) { menu = false }
        }
    }

    func items(_ f: Feed, _ meta: [String: String]) -> [FlyoutItem] {
        var list: [FlyoutItem] = []
        if f.kind != "doc" {
            list.append(FlyoutItem(title: f.enabled ? "Pause" : "Resume", icon: Icon(name: f.enabled ? "pause" : "play")) {
                app.core.feedEnabled(f.id, !f.enabled)
                app.draw()
            })
        }
        list.append(FlyoutItem(title: "Open site", icon: .globe) { app.open(meta["site"] ?? f.url) })
        list.append(.divider)
        list.append(FlyoutItem(title: "Remove", icon: .delete) {
            Task { @MainActor in
                if await app.confirm("Remove this source?", f.url + "\n\nStories already collected are kept.", "Remove") {
                    app.core.removeFeed(f.id)
                    app.draw()
                }
            }
        })
        return list
    }
}

// MARK: research sources

struct ResearchShelf: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let key = app.core.setting("brave-key").isEmpty ? " Web search is steadier with a free Brave key (Settings)." : ""
        return Col(12) {
            SectionTitle("Research sources · \(researchSources.count)") { Txt("built in, no account", 12.5, Th.muted) }
            Flow(gap: 8) {
                ForEach(researchSources, id: \.host) { r in
                    let resting = app.core.resting(r.host)
                    HStack(spacing: 6) {
                        Dot(resting ? Th.amber : Th.green, 6)
                        Txt(r.name, 13, Th.soft).fixedSize()
                    }
                    .padding(EdgeInsets(top: 5, leading: 10, bottom: 6, trailing: 10))
                    .background(RoundedRectangle(cornerRadius: 14).fill(Th.surface))
                    .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(Th.edge, lineWidth: 1))
                    .help(resting ? "\(r.host) asked to slow down; investigators try it again later."
                                  : "Investigators read \(r.host) when a case needs it.")
                }
            }
            Txt("Investigators use these on every case; the records your beat follows are in your sources above." + key, 12.5, Th.muted)
        }
    }
}

// MARK: the beat card (5.4)

struct BeatCard: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var s: SourcesState

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .top, spacing: 20) {
                Card(20) { BeatQuestions(s: s) }.frame(width: 380)
                Card(20) { ProposalPanel(s: s) }.frame(minWidth: 500)
            }
            VStack(alignment: .leading, spacing: 16) {
                Card(20) { BeatQuestions(s: s) }
                Card(20) { ProposalPanel(s: s) }
            }
        }
    }
}

/// A chip that turns on and off, red-ringed when on.
struct BeatChip: View {
    var title: String
    var on: Bool
    var accessibleName: String?
    var action: () -> Void
    @State private var hover = false
    var body: some View {
        Button(action: action) {
            Text(verbatim: title).font(Fonts.ui(13.5)).foregroundColor(on ? Th.ink : Th.soft).lineLimit(1)
                .padding(EdgeInsets(top: 5, leading: 12, bottom: 6, trailing: 12))
                .background(Capsule().fill(on ? Th.red.opacity(40 / 255) : hover ? Th.raised : Th.surface))
                .overlay(Capsule().strokeBorder(on ? Th.red : Th.edge, lineWidth: 1))
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .accessibilityLabel(accessibleName ?? title)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

struct BeatQuestions: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var s: SourcesState
    @State private var find = ""
    @State private var paste = ""

    var body: some View {
        let core = app.core
        let found = find.trimmingCharacters(in: .whitespaces).isEmpty ? [] : core.findPlaces(find)
        let region = core.homePlace(SourcesState.systemRegion())
        let languages = (SourcesState.systemLanguages() + ["en", "es", "fr", "de", "pt", "ar", "zh"]).reduce(into: [String]()) {
            if !$0.contains($1) { $0.append($1) }
        }
        return VStack(alignment: .leading, spacing: 10) {
            Head("What do you cover?", 21)

            Lbl("Topics", Th.muted, 11)
            Flow(gap: 8) {
                ForEach(core.beatTopics()) { t in
                    BeatChip(title: t.label, on: s.beatTopics.contains(t.key)) {
                        if let i = s.beatTopics.firstIndex(of: t.key) { s.beatTopics.remove(at: i) } else { s.beatTopics.append(t.key) }
                        s.repaint()
                        s.propose(core)
                    }
                }
            }

            Lbl("Places", Th.muted, 11).padding(.top, 8)
            Flow(gap: 8) {
                ForEach(s.beatPlaces, id: \.self) { p in
                    BeatChip(title: core.showPlace(p) + "  ✕", on: true, accessibleName: "Remove " + core.showPlace(p)) {
                        s.beatPlaces.removeAll { $0 == p }
                        s.repaint()
                        s.propose(core)
                    }
                }
            }
            VStack(alignment: .leading, spacing: 0) {
                Field(text: $find, placeholder: "Add a town, region or country", accessibleName: "Add a place", onSubmit: {
                    if let first = found.first { add(first) }
                })
                if !found.isEmpty {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(found.prefix(8).enumerated()), id: \.offset) { _, p in
                            FlyoutRow(item: FlyoutItem(title: p.isCountry ? "\(p.name) · whole country"
                                                       : "\(core.showPlace(p)) · \(p.outlets) outlet\(p.outlets == 1 ? "" : "s")")) { add(p) }
                        }
                    }
                    .padding(4)
                    .background(Th.c("components.menuFlyout.bg"))
                    .clipShape(RoundedRectangle(cornerRadius: 4))
                }
            }
            if let region, s.beatPlaces.count == 1, s.beatPlaces[0] == region {
                Txt("Guessed from this Mac's region. Add your town for local outlets and its own pages.", 12, Th.muted)
            }

            Lbl("Languages", Th.muted, 11).padding(.top, 8)
            Flow(gap: 8) {
                ForEach(languages, id: \.self) { c in
                    BeatChip(title: core.sourceLanguage(c), on: s.beatLanguages.contains(c)) {
                        if let i = s.beatLanguages.firstIndex(of: c) { s.beatLanguages.remove(at: i) } else { s.beatLanguages.append(c) }
                        s.repaint()
                        s.propose(core)
                    }
                }
            }

            Lbl("Or start from something you have", Th.muted, 11).padding(.top, 8)
            Field(text: $paste, placeholder: "Paste a site you trust, a story or a PDF", accessibleName: "Start from a site you trust", onSubmit: {
                let t = paste.trimmingCharacters(in: .whitespacesAndNewlines)
                if !t.isEmpty { s.startFrom(t, core) }
            })
            Txt("What it is, the site it comes from and its neighbours join the list on the right.", 12, Th.muted)
            Txt("Places, topics and languages stay on this Mac to choose outlets from the atlas. Checking a source asks that source directly; looking up your places asks Wikidata, and searches ask GDELT.", 12, Th.muted)
                .padding(.top, 8)
        }
    }

    func add(_ p: Place) {
        s.addPlace(p)
        find = ""
        s.repaint()
        s.propose(app.core)
    }
}

struct ProposalPanel: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var s: SourcesState

    var body: some View {
        let core = app.core
        let rows = s.proposalRows()
        let on = rows.filter { $0.checked && $0.state == "proposed" }
        let mix = mixParts(core.sourceMix(rows))
        let p = s.proposal
        let working = p?.done == false || s.beatPaste?.done == false
        let progress = p?.progress ?? ""
        let groups = ProposalPanel.groups(rows, focus: s.beatFocus)
        return VStack(alignment: .leading, spacing: 10) {
            Split {
                Head("Proposed: \(on.count) source\(on.count == 1 ? "" : "s")", 21)
            } right: {
                if working {
                    HStack(spacing: 8) { Ring(size: 18); Txt(progress, 12, Th.muted) }
                } else {
                    Txt(progress.isEmpty ? "" : "from the source atlas · \(progress)", 12, Th.muted)
                }
            }
            MixBar(mix: mix, width: nil)
            MixLegend(mix: mix)
            VStack(alignment: .leading, spacing: 0) {
                ForEach(groups, id: \.title) { g in
                    Lbl(g.title == "Left out" ? "LEFT OUT · \(g.members.count)"
                        : "\(g.title) · \(g.members.filter { $0.checked && $0.state == "proposed" }.count) of \(g.members.count)", Th.muted, 11)
                        .padding(EdgeInsets(top: 12, leading: 0, bottom: 4, trailing: 0))
                    ForEach(g.members) { r in CandidateRowView(s: s, row: r) }
                }
                if rows.isEmpty {
                    Txt(working ? "Finding outlets near your places and the records that fit your topics…" : progress, 13.5, Th.muted)
                }
            }
            Split(gap: 16) {
                Txt("Each one was checked live: it answers, it published this month, and it isn't a copy of another pick. History from the last 30 days comes in after Start.",
                    12.5, Th.muted)
            } right: {
                Row(8) {
                    Act("Not now") {
                        s.closeBeat(core)
                        app.draw()
                    }
                    Act(on.count == 1 ? "Start with this one" : "Start with these \(on.count)", primary: true) {
                        s.startWire(app, Set(on.map(\.id)))
                    }
                    .disabled(on.isEmpty)
                }
            }
            .padding(.top, 14)
        }
    }

    struct RowGroup {
        var title: String
        var members: [SourceRow]
    }

    static func groups(_ rows: [SourceRow], focus: String) -> [RowGroup] {
        let defs: [(String, (SourceRow) -> Bool)] = [
            ("Outlets", { $0.state != "left" && $0.kind == "feed" && ["local", "regional", "national", "wire", ""].contains($0.scope) }),
            ("Records and searches", { $0.state != "left" && ($0.kind == "records" || $0.kind == "search") }),
            ("Pages to watch", { $0.state != "left" && $0.kind == "watch" }),
            ("Also from what you pasted", { $0.state != "left" && ($0.kind == "story" || $0.kind == "doc") }),
            ("Left out", { $0.state == "left" }),
        ]
        func rank(_ r: SourceRow) -> Int { focus.isEmpty ? 0 : r.part == focus ? 0 : 1 }
        var placed = Set<Int>()
        var out: [RowGroup] = []
        for (title, holds) in defs {
            // OrderBy(FocusRank).ThenBy(Order): stable.
            let members = rows.enumerated().filter { !placed.contains($0.element.id) && holds($0.element) }
                .sorted { a, b in
                    let x = (rank(a.element), a.element.order), y = (rank(b.element), b.element.order)
                    return x != y ? x < y : a.offset < b.offset
                }
                .map(\.element)
            if members.isEmpty { continue }
            for m in members { placed.insert(m.id) }
            out.append(RowGroup(title: title, members: members))
        }
        return out
    }
}

// MARK: settings (the old side cards)

extension AppModel {
    /// WireSettings(): While the app is open, Research and Memory, in one dialog.
    func wireSettings() {
        Task { @MainActor in
            let box = DialogBox(title: "Wire settings", primary: "Done", close: "")
            box.maxWidth = 760
            box.minWidth = 520
            box.content = AnyView(WireSettingsView().environmentObject(self))
            _ = await dialogs.show(box)
            draw()
        }
    }
}

struct WireSettingsView: View {
    var body: some View {
        Col(20) {
            WhileOpenSection()
            ResearchSection()
            MemorySection()
        }
        .frame(minWidth: 520, alignment: .leading)
    }
}
