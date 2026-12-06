// Memory (spec/ui.md §8): Search tab, reading pane, facts and the party file.
import AppKit
import RedStringUI
import SwiftUI

/// Page state kept while the app runs.
@MainActor
final class MemoryState: ObservableObject {
    var tab = 0 // 0 search, 1 collections, 2 safekeeping, 3 packs
    var query = ""
    var draftQuery = ""
    var mode = "everything"
    var order: Texts.Order = .best
    var narrow = Narrow()
    var limit = 40
    var picked: Hit?
    var party: Int64 = 0
    var partyFilter = "all"
    @Published var chosen: [Chosen] = []
    var collection: Int64 = 0
    var format: ExportFormat = .pack
    var options = ExportOptions()
    var lastVectorQuery = ""
    var vector: [Float]?
    var quietPending = false

    func isChosen(_ c: Chosen) -> Bool { chosen.contains(c) }
    func toggle(_ c: Chosen) {
        if let i = chosen.firstIndex(of: c) { chosen.remove(at: i) } else { chosen.append(c) }
    }
}

extension AppModel {
    /// RunMemorySearch(text).
    func runMemorySearch(_ text: String) async {
        let m = memory
        m.query = text.trimmingCharacters(in: .whitespacesAndNewlines)
        m.draftQuery = m.query
        m.picked = nil
        m.limit = 40
        if !m.query.isEmpty, m.query != m.lastVectorQuery, core.canSearchVectors, core.holdings().embedded > 0 {
            m.vector = await withTimeout(10) { [core] in try await core.vectorQuery(m.query) } ?? nil
            m.lastVectorQuery = m.query
        }
        if m.mode == "everything" && m.query.isEmpty { m.order = .best }
        draw()
    }

    /// Quiet indexing (§8.1): once at a time, after 1.5 s of idle, capped at 600.
    func quietIndex() {
        let h = core.holdings()
        guard h.passages > h.embedded, !working, core.setting("auto-index") != "off", !memory.quietPending else { return }
        memory.quietPending = true
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            if !self.working { _ = try? await self.core.catchUp({ _ in }, limit: 600) }
            self.memory.quietPending = false
        }
    }

    /// Opens a hit: party → party file; others → reading pane.
    func openHit(_ hit: Hit) {
        if hit.kind == "party" {
            memory.party = hit.id
            memory.partyFilter = "all"
            navToken &+= 1
        } else {
            memory.picked = hit
        }
        draw()
    }

    /// Open a fact in the reading pane (leaves the party file, Search tab).
    func openFact(_ f: Fact) {
        memory.party = 0
        memory.tab = 0
        memory.picked = Hit(kind: "fact", id: f.id, source: f.source, title: core.article(f.source)?.title ?? "",
                            text: f.quote, date: f.date, score: 0)
        section = .memory
        navToken &+= 1
        draw()
    }

    func addChosenToCollection(_ id: Int64, _ name: String) {
        let n = core.addToCollection(id, memory.chosen)
        memory.chosen = []
        notify(str("memory.added.title"), str("memory.added.body", ["n": n, "name": name]), .success,
               action: (str("memory.added.open"), { [weak self] in
                   guard let self else { return }
                   self.toasts.close()
                   self.memory.tab = 1
                   self.memory.collection = id
                   self.memory.party = 0
                   self.go(.memory)
               }))
        draw()
    }

    func addChosenToCase(_ c: CaseFile) {
        let sources = core.sourcesOf(memory.chosen)
        _ = core.addCaseSources(c.id, sources)
        notify(str("memory.tray.addedToCase.title"),
               str("memory.tray.addedToCase.body", ["n": sources.count, "id000": Fmt.three(Int(c.id))]), .success,
               action: (str("memory.tray.openCase"), { [weak self] in self?.toasts.close(); self?.openCase(c.id) }))
    }

    func newCollection(default text: String) async -> (Int64, String)? {
        let name = await askText(str("collections.new.dialogTitle"), str("collections.name.header"), text)
        if name.isEmpty { return nil }
        do { return (try core.createCollection(name), name) } catch { fail(error); return nil }
    }
}

/// Runs an operation with a time limit; nil when it times out or fails.
func withTimeout<T: Sendable>(_ seconds: Double, _ op: @escaping @Sendable () async throws -> T) async -> T? {
    await withTaskGroup(of: T?.self) { group in
        group.addTask { try? await op() }
        group.addTask { try? await Task.sleep(nanoseconds: UInt64(seconds * 1e9)); return nil }
        let first = await group.next() ?? nil
        group.cancelAll()
        return first
    }
}

struct MemoryPage: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let m = app.memory
        if m.party != 0, let party = app.core.party(m.party) {
            PartyFile(party: party)
        } else {
            Sheet {
                PageTitle(str("memory.title"), str("memory.subtitle")) {
                    Act(str("memory.bringIn"), icon: .importIcon, primary: true) { app.bringIn() }
                }
                SelectorBar(items: [(str("memory.tab.search"), nil), (str("memory.tab.collections"), nil), (str("memory.tab.safekeeping"), nil),
                                    (str("memory.tab.packs"), nil)],
                            selected: m.tab) { i in m.tab = i; app.draw() }
                switch m.tab {
                case 1: CollectionsTab()
                case 2: SafekeepingTab()
                case 3: PacksTab()
                default: SearchTab(state: m)
                }
            }
        }
    }
}

// MARK: Search tab (§8.1)

struct SearchTab: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: MemoryState
    @State private var draft = ""

    var body: some View {
        let core = app.core
        let m = state
        let h = core.holdings()
        let raw = core.search(m.query, vector: m.lastVectorQuery == m.query ? m.vector : nil, mode: m.mode, narrow: m.narrow, limit: 400)
        // Memory was searched (guide.md 2.3).
        if !m.query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { core.did("search") }
        let hits = Texts.sorted(raw, m.order)
        return VStack(alignment: .leading, spacing: 14) {
            Split(gap: 8) {
                SearchBox(text: $draft, placeholder: str("memory.search.placeholder"), accessibleName: str("memory.search.accessibleName")) {
                    Task { await app.runMemorySearch(draft) }
                }
            } right: {
                Act(str("memory.watch"), icon: .eye) {
                    if m.query.isEmpty {
                        app.notify(str("memory.watch.needQuery.title"), str("memory.watch.needQuery.body"), .informational)
                    } else {
                        core.addWatch(m.query)
                        app.notify(str("memory.watch.added.title"), str("memory.watch.added.body", ["query": m.query]))
                        app.draw()
                    }
                }
            }
            Flow(gap: 8) {
                modeTile("everything", "memory.mode.everything", h.sources + h.facts + h.actors)
                modeTile("sources", "memory.mode.sources", h.sources)
                modeTile("passages", "memory.mode.passages", h.passages)
                modeTile("facts", "memory.mode.facts", h.facts)
                modeTile("parties", "memory.mode.parties", h.actors)
            }
            if !m.chosen.isEmpty { ChosenTray(state: m) }
            MainSide(430, sideFirst: m.picked != nil) {
                Col(12) {
                    Filters()
                    YearChartCard()
                    results(hits, h)
                }
            } side: {
                if let hit = m.picked { ReadingPane(hit: hit) } else { MemorySide() }
            }
        }
        .onAppear { draft = m.draftQuery; app.quietIndex() }
        .onChange(of: app.version) { _, _ in app.quietIndex() }
    }

    func modeTile(_ key: String, _ label: String, _ n: Int) -> some View {
        let on = state.mode == key
        return Tile(str("memory.mode.accessibleName", ["label": str(label), "n": n]), colors: on ? .selectedSoft : .plain, action: {
            state.mode = key
            state.picked = nil
            state.limit = 40
            app.draw()
        }) {
            VStack(alignment: .leading, spacing: 0) {
                Txt(Fmt.n0(n), 20, on ? Th.ink : Th.soft).fixedSize()
                Lbl(str(label), on ? Th.red : Th.muted, 11.5).fixedSize()
            }
        }
        .frame(minWidth: 124)
        .fixedSize()
    }

    @ViewBuilder
    func results(_ hits: [Hit], _ h: Holdings) -> some View {
        let m = state
        Col(8) {
            if hits.isEmpty {
                if h.sources == 0 {
                    EmptyState(.library, str("memory.empty.nothing.title"), str("memory.empty.nothing.body")) {
                        Act(str("memory.bringIn"), primary: true) { app.bringIn() }
                    }
                } else {
                    EmptyState(.search, str("memory.empty.noMatch.title"),
                               m.narrow.isDefault && m.order == .best ? str("memory.empty.noMatch.plain") : str("memory.empty.noMatch.filtered")) {
                        Act(str("memory.clearFilters")) { m.narrow = Narrow(); m.order = .best; m.picked = nil; app.draw() }
                    }
                }
            } else {
                ForEach(Array(hits.prefix(m.limit).enumerated()), id: \.offset) { _, hit in HitRow(hit: hit, state: m) }
                if hits.count > m.limit {
                    Act(str("memory.showMore", ["n": hits.count - m.limit])) { m.limit += 40; app.draw() }
                }
                if !m.query.isEmpty && h.passages > h.embedded {
                    Txt(str("memory.notIndexed", ["n": Fmt.n0(h.passages - h.embedded)]), 12, Th.muted)
                }
            }
        }
    }
}

// MARK: filters (§8.2) and year chart (§8.3)

struct Filters: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let m = app.memory
        let core = app.core
        let kinds = Texts.sourceKindKeys
        var years = core.articleYears().keys.filter { $0 > 1800 }.sorted(by: >)
        if m.narrow.year != 0 && !years.contains(m.narrow.year) { years.insert(m.narrow.year, at: 0) }
        let cases = core.cases()
        let orders: [Texts.Order] = [.best, .newest, .oldest]
        return Flow(gap: 10) {
            Combo(items: [str("memory.filter.kind.all")] + kinds.map(Texts.sourceKindLabel),
                  selected: (kinds.firstIndex(of: m.narrow.kind).map { $0 + 1 }) ?? 0, minWidth: 130,
                  accessibleName: str("memory.filter.kind.accessibleName")) { i in
                m.narrow.kind = i == 0 ? "" : kinds[i - 1]; m.picked = nil; app.draw()
            }
            Combo(items: [str("memory.filter.year.any")] + years.map(String.init),
                  selected: (years.firstIndex(of: m.narrow.year).map { $0 + 1 }) ?? 0, minWidth: 130,
                  accessibleName: str("memory.filter.year.accessibleName")) { i in
                m.narrow.year = i == 0 ? 0 : years[i - 1]; m.picked = nil; app.draw()
            }
            Combo(items: [str("memory.filter.case.any")] + cases.map { str("memory.filter.case.item", ["id000": Fmt.three(Int($0.id)), "title34": Fmt.clip($0.draft.title, 34)]) },
                  selected: (cases.firstIndex { $0.id == m.narrow.caseId }.map { $0 + 1 }) ?? 0, minWidth: 130,
                  accessibleName: str("memory.filter.case.accessibleName")) { i in
                m.narrow.caseId = i == 0 ? 0 : cases[i - 1].id; m.picked = nil; app.draw()
            }
            Combo(items: [str("memory.filter.order.best"), str("memory.filter.order.newest"), str("memory.filter.order.oldest")],
                  selected: orders.firstIndex(of: m.order) ?? 0, minWidth: 130,
                  accessibleName: str("memory.filter.order.accessibleName")) { i in
                m.order = orders[i]; m.picked = nil; app.draw()
            }
            CheckBox(str("memory.filter.trusted"), isOn: m.narrow.trusted) { on in m.narrow.trusted = on; m.picked = nil; app.draw() }
            CheckBox(str("memory.filter.confidential"), isOn: m.narrow.confidential) { on in m.narrow.confidential = on; m.picked = nil; app.draw() }
            if !m.narrow.isDefault || m.order != .best {
                Act(str("memory.clearFilters")) { m.narrow = Narrow(); m.order = .best; m.picked = nil; app.draw() }
            }
        }
    }
}

struct YearChartCard: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let m = app.memory
        let facts = m.mode == "facts"
        let year = Calendar(identifier: .gregorian).component(.year, from: Date())
        let bars = YearChart.bars(counts: facts ? app.core.factYears() : app.core.articleYears(), currentYear: year)
        if !bars.isEmpty {
            Card(12) {
                Col(6) {
                    Split {
                        Lbl(str(facts ? "memory.years.captionFacts" : "memory.years.captionSources"))
                    } right: {
                        if m.narrow.year != 0 {
                            Lbl(str("memory.years.showing", ["year": String(m.narrow.year)]), Th.red)
                        } else {
                            Lbl(str("memory.years.hint"))
                        }
                    }
                    HStack(alignment: .bottom, spacing: 3) {
                        ForEach(bars, id: \.year) { b in YearBarButton(bar: b, chosen: m.narrow.year == b.year, facts: facts) }
                    }
                    .frame(height: 64)
                    Split { Lbl(String(bars.first!.year)) } right: { Lbl(String(bars.last!.year)) }
                }
            }
        }
    }
}

struct YearBarButton: View {
    @EnvironmentObject var app: AppModel
    var bar: YearBar
    var chosen: Bool
    var facts: Bool
    @State private var hover = false
    var body: some View {
        let name = str("memory.years.bar", ["year": String(bar.year), "n": bar.count, "what": str(facts ? "memory.years.facts" : "memory.years.sources")])
        return Button {
            let m = app.memory
            m.narrow.year = chosen ? 0 : bar.year
            m.picked = nil
            app.draw()
        } label: {
            VStack(spacing: 0) {
                Spacer(minLength: 0)
                UnevenRoundedRectangle(topLeadingRadius: 2, bottomLeadingRadius: 0, bottomTrailingRadius: 0, topTrailingRadius: 2)
                    .fill(chosen ? Th.red : bar.count == 0 ? Th.edge : Color(Th.p.yearBar))
                    .frame(height: CGFloat(bar.height))
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(hover && bar.count > 0 ? Color(Th.p.yearBarHover) : Color.clear)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(bar.count == 0)
        .onHover { hover = $0 }
        .help(name)
        .accessibilityLabel(name)
    }
}

// MARK: hit row (§8.4)

struct HitRow: View {
    @EnvironmentObject var app: AppModel
    var hit: Hit
    @ObservedObject var state: MemoryState
    var body: some View {
        let core = app.core
        let (label, tone) = Texts.hitKindLabel(hit.kind)
        let source = hit.source > 0 ? core.article(hit.source) : nil
        let confidential = hit.source > 0 && core.isConfidential(hit.source)
        let open = state.picked.map { $0.kind == hit.kind && $0.id == hit.id } ?? false
        let chosen = Chosen(kind: hit.kind, id: hit.id)
        var meta: [String] = []
        if let s = source { meta.append(s.domain) }
        let ago = Fmt.ago(hit.date)
        if !ago.isEmpty { meta.append(ago) }
        if hit.kind == "source" { meta.append(Texts.sourceKindSingular(core.sourceKind(hit.source))) }
        return HStack(alignment: .top, spacing: 8) {
            CheckBox(nil, isOn: state.isChosen(chosen), accessibleName: str("memory.hit.choose.accessibleName", ["title": hit.title])) { _ in
                state.toggle(chosen)
                app.draw()
            }
            .padding(.top, 12)
            Tile(str("memory.hit.accessibleName", ["label": label, "title": hit.title]), colors: open ? .openHit : .plain,
                 action: { app.openHit(hit) }) {
                VStack(alignment: .leading, spacing: 4) {
                    Row(6) {
                        Chip(label, Th.tone(tone))
                        if confidential { Chip(str("memory.hit.confidential"), Th.amber, filled: true) }
                    }
                    Txt(hit.title, 15).clamp(2)
                    if !hit.text.isEmpty {
                        Txt(hit.kind == "fact" ? "“\(hit.text)”" : hit.text, 13, Th.soft).clamp(3)
                    }
                    Text(verbatim: meta.joined(separator: " · ")).font(Fonts.ui(12)).foregroundColor(Th.muted).lineLimit(1)
                }
            }
        }
    }
}

// MARK: chosen tray (§8.5)

struct ChosenTray: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: MemoryState
    var party: PartyRow? = nil
    var body: some View {
        let core = app.core
        let open = core.cases().filter { $0.status != "Published" }
        return Card(12) {
            Split {
                Row(10) {
                    Glyph(.checkbox, 16, Th.red)
                    Txt(str("memory.tray.chosen", ["n": state.chosen.count]), 14)
                }
            } right: {
                Flow(gap: 8) {
                    DropDown(title: str("memory.tray.addToCollection")) {
                        var items = core.collections().map { c in
                            FlyoutItem(title: str("memory.tray.collectionItem", ["name": c.name, "count": c.count])) { app.addChosenToCollection(c.id, c.name) }
                        }
                        if !items.isEmpty { items.append(.divider) }
                        items.append(FlyoutItem(title: str("memory.tray.newCollection")) {
                            Task {
                                if let (id, name) = await app.newCollection(default: state.query) { app.addChosenToCollection(id, name) }
                            }
                        })
                        return items
                    }
                    DropDown(title: str("memory.tray.addToCase")) {
                        open.map { c in
                            FlyoutItem(title: str("memory.tray.caseItem", ["id000": Fmt.three(Int(c.id)), "title48": Fmt.clip(c.draft.title, 48)])) {
                                app.addChosenToCase(c)
                            }
                        }
                    }
                    .disabled(open.isEmpty)
                    Act(str("memory.tray.takeOut"), icon: .export, primary: true) {
                        let title = party?.name ?? (state.query.isEmpty ? str("memory.tray.takeOutDefaultTitle") : state.query)
                        app.exportDialog(title: title, items: state.chosen)
                    }
                    Act(str("memory.tray.clear")) { state.chosen = []; app.draw() }
                }
            }
        }
    }
}

// MARK: side column (§8.6)

struct MemorySide: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let core = app.core
        let back = core.resurfaced(5)
        let watches = core.watches()
        return Col(14) {
            Col(8) {
                SectionTitle(str("memory.side.backInPlay"))
                Txt(str("memory.side.backInPlay.body"), 12.5, Th.muted)
                if back.isEmpty {
                    Txt(str("memory.side.backInPlay.empty"), 13, Th.soft)
                } else {
                    ForEach(Array(back.enumerated()), id: \.offset) { _, pair in
                        let (c, f) = pair
                        Card(12) {
                            Col(6) {
                                Lbl(str("memory.side.backInPlay.case", ["id000": Fmt.three(Int(c.id)), "title40": Fmt.clip(c.draft.title, 40)]), Th.red)
                                Txt(f.sentence, 14)
                                Txt("“\(f.quote)”", 12.5, Th.soft).clamp(3)
                                Txt(core.article(f.source)?.domain ?? "", 12, Th.muted)
                                Flow(gap: 6) {
                                    Act(str("memory.side.addToCase")) {
                                        _ = core.addCaseSources(c.id, [f.source])
                                        app.notify(str("memory.tray.addedToCase.title"), str("memory.side.addedToCase.body", ["id000": Fmt.three(Int(c.id))]))
                                        app.draw()
                                    }
                                    Act(str("memory.side.readIt")) { app.openFact(f) }
                                }
                            }
                        }
                    }
                }
            }
            Col(8) {
                SectionTitle(str("memory.side.watches"))
                if watches.isEmpty {
                    Txt(str("memory.side.watches.empty"), 13, Th.soft)
                } else {
                    ForEach(watches) { w in
                        Split(gap: 6) {
                            Tile(str("memory.side.watch.accessibleName", ["query": w.query, "n": w.fresh]), action: {
                                core.seenWatch(w.id)
                                Task { await app.runMemorySearch(w.query) }
                            }) {
                                Split {
                                    Text(verbatim: w.query).font(Fonts.ui(14)).foregroundColor(Th.ink).lineLimit(1)
                                } right: {
                                    if w.fresh > 0 { Chip(str("memory.side.watch.new", ["n": w.fresh]), Th.red, filled: true) } else { Lbl(str("memory.side.watch.nothing")) }
                                }
                            }
                        } right: {
                            IconButton(.cancel, str("memory.side.watch.stop", ["query": w.query])) { core.dropWatch(w.id); app.draw() }
                        }
                    }
                }
            }
        }
    }
}

// MARK: reading pane (§8.7)

struct ReadingPane: View {
    @EnvironmentObject var app: AppModel
    var hit: Hit
    var body: some View {
        let core = app.core
        let close = { app.memory.picked = nil; app.draw() }
        if let a = core.article(hit.source) {
            let (label, tone) = Texts.hitKindLabel(hit.kind)
            let kind = core.sourceKind(a.id)
            let origin = core.originOf(a.id)
            let facts = core.factsFrom([a.id])
            let used = core.casesUsing(a.id)
            let copies = core.snapshots(a.id)
            let confidential = core.isConfidential(a.id)
            let isFact = hit.kind == "fact"
            let showMatch = (hit.text.utf16.count > hit.title.utf16.count + 20 || isFact)
                && (hit.kind == "passage" || isFact || (hit.kind == "source" && !app.memory.query.isEmpty))
            Card(18) {
                Col(12) {
                    Split {
                        Row(6) { Chip(label, Th.tone(tone)); Chip(Texts.sourceKindSingular(kind)) }
                    } right: {
                        IconButton(.cancel, str("reading.close"), action: close)
                    }
                    Head(a.title, 22).selectable()
                    Txt(str("reading.meta", ["domain": a.domain, "when": a.date.isEmpty ? str("reading.undated") : Fmt.ago(a.date),
                                             "origin": origin.isEmpty ? "" : " · " + origin]), 12.5, Th.muted)
                    if showMatch {
                        Spine(isFact ? Th.blue : Th.amber) { Txt(isFact ? "“\(hit.text)”" : hit.text, 14).selectable() }
                    } else {
                        Txt(a.body.utf16.count > 900 ? Fmt.prefix16(a.body, 900) + "…" : a.body, 13.5, Th.soft).selectable()
                    }
                    Col(6) {
                        Lbl(str("reading.factsFrom", ["n": facts.count]))
                        if facts.isEmpty {
                            Txt(str("reading.noFacts"), 13, Th.muted)
                        } else {
                            ForEach(facts.prefix(8)) { f in FactLine(fact: f, compact: true) }
                        }
                    }
                    if !used.isEmpty {
                        Flow(gap: 6) {
                            Lbl(str("reading.usedIn"))
                            ForEach(used) { c in Act(Fmt.rsn(c.id)) { app.openCase(c.id) } }
                        }
                    }
                    if !copies.isEmpty {
                        Col(4) {
                            Lbl(str("reading.keptCopies"))
                            ForEach(copies.prefix(3)) { s in
                                Split {
                                    Txt(str("reading.copy", ["ago": Fmt.ago(s.taken), "hash12": String(s.sha256.prefix(12)),
                                                             "archived": s.archive.isEmpty ? "" : str("reading.copyArchived")]), 12.5, Th.soft)
                                } right: {
                                    Row(4) {
                                        IconButton(.openNew, str("reading.openKept")) { app.open(URL(fileURLWithPath: s.file).absoluteString) }
                                        if !s.archive.isEmpty { IconButton(.globe, str("reading.openArchived")) { app.open(s.archive) } }
                                    }
                                }
                            }
                        }
                    }
                    Flow(gap: 8) {
                        DropDown(title: str("reading.addToCollection")) {
                            var items = core.collections().map { c in
                                FlyoutItem(title: c.name) {
                                    _ = core.addToCollection(c.id, [Chosen(kind: hit.kind, id: hit.id)])
                                    app.notify(str("memory.added.title"), str("memory.added.in", ["name": c.name]))
                                }
                            }
                            items.append(.divider)
                            items.append(FlyoutItem(title: str("memory.tray.newCollection")) {
                                Task {
                                    if let (id, name) = await app.newCollection(default: app.memory.query) {
                                        _ = core.addToCollection(id, [Chosen(kind: hit.kind, id: hit.id)])
                                        app.notify(str("memory.added.title"), str("memory.added.in", ["name": name]))
                                    }
                                }
                            })
                            return items
                        }
                        if a.url.lowercased().hasPrefix("file:") {
                            Act(str("reading.openFile"), icon: .openFile) { app.open(a.url) }
                        } else {
                            Act(str("reading.openOriginal"), icon: .openNew) { app.open(a.url) }
                        }
                        if a.url.lowercased().hasPrefix("http") {
                            Job(app, str("reading.keepCopy"), icon: .save) {
                                let s = try await core.keepSnapshot(a.id)
                                app.report(s == nil ? str("reading.keepCopy.nothing") : str("reading.keepCopy.done", ["hash12": String(s!.sha256.prefix(12))]))
                                app.draw()
                            }
                        }
                        Job(app, str("reading.readForFacts"), icon: .font) {
                            let model = try app.requireModel()
                            _ = try await core.ready(model, app.reporter)
                            let n = try await core.readFacts(a.id, model: model)
                            app.report(n == 0 ? str("reading.readForFacts.none") : str("reading.readForFacts.some", ["n": n]))
                            app.draw()
                        }
                        Act(str("reading.addFact"), icon: .add) { Task { await app.addFactDialog(a) } }
                    }
                    RToggle(str("reading.confidential.header"), isOn: confidential,
                            stateText: .custom(str("reading.confidential.on"), str("reading.confidential.off"))) { on in
                        core.setConfidential(a.id, on)
                        app.draw()
                    }
                    Act(str("reading.forget"), icon: .delete) {
                        Task {
                            if await app.confirm(str("reading.forget.confirm.title"),
                                                 str("reading.forget.confirm.body", ["title": a.title, "n": facts.count]),
                                                 str("reading.forget.confirm.yes")) {
                                core.forget(a.id)
                                app.memory.picked = nil
                                app.draw()
                            }
                        }
                    }
                }
            }
        } else {
            Card {
                Split { Txt(str("reading.gone"), 14, Th.soft) } right: { IconButton(.cancel, str("reading.close"), action: close) }
            }
        }
    }
}

// MARK: fact line and dialogs (§8.8)

struct FactLine: View {
    @EnvironmentObject var app: AppModel
    var fact: Fact
    var compact: Bool
    var body: some View {
        let (word, tone) = Texts.factStatus(fact.status)
        let main = VStack(alignment: .leading, spacing: 4) {
            Split { Txt(fact.sentence, 14).selectable() } right: { Chip(word, Th.tone(tone)) }
            Txt("“\(fact.quote)”", 12.5, Th.soft).selectable().clamp(compact ? 2 : 6)
        }
        if compact {
            main
        } else {
            Spine(Th.tone(tone)) {
                VStack(alignment: .leading, spacing: 4) {
                    main
                    Flow(gap: 6) {
                        if fact.status != "accepted" && fact.status != "record" {
                            Act(str("fact.checked"), icon: .check) { app.core.judgeFact(fact.id, true); app.draw() }
                        }
                        Act(str("fact.edit"), icon: .edit) { Task { await app.editFactDialog(fact) } }
                        Act(str("fact.wrong"), icon: .cancel) {
                            Task {
                                if await app.confirm(str("fact.wrong.confirm.title"), str("fact.wrong.confirm.body"), str("fact.wrong.confirm.yes")) {
                                    app.core.judgeFact(fact.id, false)
                                    app.draw()
                                }
                            }
                        }
                        Act(app.core.article(fact.source)?.domain ?? "", icon: .document) { app.openFact(fact) }
                        ChooseBox(item: Chosen(kind: "fact", id: fact.id), state: app.memory)
                    }
                }
            }
        }
    }
}

/// Checkbox "Choose": adds or removes from the chosen list (no redraw).
struct ChooseBox: View {
    var item: Chosen
    @ObservedObject var state: MemoryState
    var body: some View {
        CheckBox(str("fact.choose"), isOn: state.isChosen(item)) { _ in state.toggle(item) }
    }
}

@MainActor
final class FactForm: ObservableObject {
    @Published var subject = ""
    @Published var subjectKind = 0
    @Published var relation = 0
    @Published var target = ""
    @Published var objectKind = 0
    @Published var date = ""
    @Published var quote = ""
}

extension AppModel {
    func dialogBox(_ title: String, primary: String, content: AnyView, maxWidth: CGFloat = 548) -> DialogBox {
        let box = DialogBox(title: title, primary: primary, close: str("common.cancel"))
        box.content = content
        box.scrollMaxHeight = 560
        box.maxWidth = maxWidth
        return box
    }

    /// Correct this fact (Edit).
    func editFactDialog(_ f: Fact) async {
        let form = FactForm()
        let relations = core.factRelations(f.relation)
        form.relation = relations.firstIndex { $0.key == f.relation } ?? 0
        form.target = f.target
        form.objectKind = Fact.objectKinds.firstIndex(of: f.object > 0 ? f.objectKind : "text") ?? 6
        form.date = f.date
        let box = dialogBox(str("factDialog.edit.title"), primary: str("factDialog.edit.primary"),
                            content: AnyView(EditFactView(fact: f, form: form, relations: relations.map { $0.phrase })))
        guard await dialogs.show(box) else { return }
        attempt {
            try core.editFact(f.id, relation: relations[form.relation].key, target: form.target.trimmingCharacters(in: .whitespacesAndNewlines),
                              kind: Fact.objectKinds[form.objectKind], date: core.factDay(form.date))
            draw()
        }
    }

    /// Add a fact.
    func addFactDialog(_ a: Article) async {
        let form = FactForm()
        let relations = core.factRelations()
        form.objectKind = 1
        let box = dialogBox(str("factDialog.add.title"), primary: str("factDialog.add.primary"),
                            content: AnyView(AddFactView(article: a, form: form, relations: relations.map { $0.phrase })))
        guard await dialogs.show(box) else { return }
        do {
            try core.addEditorFact(source: a.id, subject: form.subject.trimmingCharacters(in: .whitespacesAndNewlines),
                                   subjectKind: Fact.subjectKinds[form.subjectKind], relation: relations[form.relation].key,
                                   object: form.target.trimmingCharacters(in: .whitespacesAndNewlines),
                                   objectKind: Fact.objectKinds[form.objectKind], date: core.factDay(form.date), quote: form.quote)
            notify(str("factDialog.added.title"), str("factDialog.added.body"))
            draw()
        } catch {
            fail(error)
        }
    }
}

struct EditFactView: View {
    var fact: Fact
    @ObservedObject var form: FactForm
    /// The relations' phrases, in the order of `Core.factRelations`.
    var relations: [String]
    var body: some View {
        Col(10) {
            Txt(str("factDialog.edit.subject", ["subject": fact.subjectName]), 15)
            Combo(header: str("factDialog.relation"), items: relations, selected: form.relation,
                  accessibleName: str("factDialog.relation")) { form.relation = $0 }
            Field(header: str("factDialog.whomOrWhat"), text: $form.target)
            Combo(header: str("factDialog.whichIsA"), items: Fact.objectKinds.map { str("objectKind." + $0) }, selected: form.objectKind,
                  accessibleName: str("factDialog.whichIsA")) { form.objectKind = $0 }
            Field(header: str("factDialog.edit.when"), text: $form.date, placeholder: str("factDialog.edit.when.placeholder"))
            Txt(str("factDialog.edit.note"), 12, Th.muted)
            Spine(Th.blue) { Txt("“\(fact.quote)”", 12.5, Th.soft) }
        }
    }
}

struct AddFactView: View {
    var article: Article
    @ObservedObject var form: FactForm
    /// The relations' phrases, in the order of `Core.factRelations`.
    var relations: [String]
    var body: some View {
        Col(10) {
            Txt(str("factDialog.add.from", ["title": article.title]), 13, Th.muted)
            Split(alignment: .bottom) {
                Field(header: str("factDialog.add.who"), text: $form.subject, placeholder: str("factDialog.add.who.placeholder"))
            } right: {
                Combo(header: str("factDialog.whichIsA"), items: Fact.subjectKinds.map { str("objectKind." + $0) }, selected: form.subjectKind,
                      accessibleName: str("factDialog.whichIsA")) { form.subjectKind = $0 }
            }
            Combo(header: str("factDialog.relation"), items: relations, selected: form.relation,
                  accessibleName: str("factDialog.relation")) { form.relation = $0 }
            Split(alignment: .bottom) {
                Field(header: str("factDialog.whomOrWhat"), text: $form.target)
            } right: {
                Combo(header: str("factDialog.whichIsA"), items: Fact.objectKinds.map { str("objectKind." + $0) }, selected: form.objectKind,
                      accessibleName: str("factDialog.whichIsA")) { form.objectKind = $0 }
            }
            Field(header: str("factDialog.add.when"), text: $form.date, placeholder: str("factDialog.add.when.placeholder"))
            Field(header: str("factDialog.add.quote"), text: $form.quote, multiline: 80)
            Txt(str("factDialog.add.note"), 12, Th.muted)
        }
    }
}

// MARK: party file (§8.9)

struct PartyFile: View {
    @EnvironmentObject var app: AppModel
    var party: PartyRow

    var body: some View {
        let core = app.core
        let m = app.memory
        let facts = core.partyFacts(party.id).filter { !($0.object == party.id) || $0.subject != party.id }
        let records = facts.filter { $0.status == "record" }.count
        let checked = facts.filter { $0.status == "accepted" || $0.status == "editor" }.count
        let model = facts.filter { $0.status != "record" && $0.status != "accepted" && $0.status != "editor" }.count
        let cases = core.partyCases(party.id)
        let aliases = core.aliases(party.id)
        let key = core.nameKey(party.name)
        let picture = core.partyPicture(party.name)
        let shown: [Fact] = facts.filter {
            switch m.partyFilter {
            case "record": return $0.status == "record"
            case "checked": return $0.status == "accepted" || $0.status == "editor"
            case "model": return $0.status != "record" && $0.status != "accepted" && $0.status != "editor"
            default: return true
            }
        }
        var groups: [(String, [Fact])] = []
        for f in shown {
            let fam = Texts.family(f.relation)
            if let i = groups.firstIndex(where: { $0.0 == fam }) { groups[i].1.append(f) } else { groups.append((fam, [f])) }
        }
        groups.sort { $0.1.count > $1.1.count }
        let sources = Set(facts.map(\.source)).count
        return Sheet {
            Split {
                Act(str("party.back"), icon: .back) { m.party = 0; app.navToken &+= 1; app.draw() }.fixedSize()
            } right: {
                Flow(gap: 8) {
                    Act(str("party.takeOut"), icon: .export, primary: true) {
                        app.exportDialog(title: party.name, items: [Chosen(kind: "party", id: party.id)])
                    }
                    Act(str("party.merge"), icon: .characters) { Task { await app.mergeDialog(party) } }
                }
            }
            HStack(alignment: .center, spacing: 18) {
                ZStack {
                    if let p = picture, let img = Art.file(p.file) {
                        Image(nsImage: img).resizable().aspectRatio(contentMode: .fill)
                            .accessibilityLabel(str("party.picture.accessibleName", ["name": party.name]))
                            .help(p.credit)
                    } else {
                        Th.raised
                        Display(Texts.initials(party.name), 30, Th.soft)
                    }
                }
                .frame(width: 88, height: 88)
                .clipShape(Circle())
                .overlay(Circle().strokeBorder(Th.edge, lineWidth: 1))
                VStack(alignment: .leading, spacing: 4) {
                    Lbl(party.kind, Th.red)
                    Display(party.name, 34).selectable()
                    Txt(Texts.partySummary(facts: facts.count, sources: sources, records: records, checked: checked, cases: cases.count), 13.5, Th.muted)
                }
            }
            Col(6) {
                SectionTitle(str("party.names.title"))
                Flow(gap: 6) {
                    Chip(key, Th.ink, filled: true)
                    ForEach(aliases.filter { $0 != key }, id: \.self) { alias in
                        Button {
                            Task {
                                if await app.confirm(str("party.split.confirm.title", ["alias": alias]),
                                                     str("party.split.confirm.body", ["alias": alias, "name": party.name]),
                                                     str("party.split.confirm.yes")) {
                                    do {
                                        let id = try core.split(party.id, alias: alias)
                                        app.notify(str("party.split.done.title"), str("party.split.done.body", ["alias": alias]), .success,
                                                   action: (str("party.split.done.open"), {
                                                       app.toasts.close(); m.party = id; m.partyFilter = "all"; app.navToken &+= 1; app.draw()
                                                   }))
                                        app.draw()
                                    } catch { app.fail(error) }
                                }
                            }
                        } label: {
                            HStack(spacing: 6) { Text(verbatim: alias).font(Fonts.ui(13)); Glyph(.cut, 11, Th.muted) }
                        }
                        .buttonStyle(RButtonStyle(padding: EdgeInsets(top: 3, leading: 8, bottom: 4, trailing: 8), fontSize: 13))
                        .help(str("party.split.tooltip"))
                        .accessibilityLabel(str("party.split.accessibleName", ["alias": alias]))
                    }
                }
                if aliases.count > 1 { Txt(str("party.names.mergedNote"), 12, Th.muted) }
            }
            MainSide(360) {
                Col(10) {
                    SectionTitle(str("party.facts.title")) {
                        Flow(gap: 6) {
                            filterButton("all", "party.filter.all", facts.count)
                            filterButton("record", "party.filter.record", records)
                            filterButton("checked", "party.filter.checked", checked)
                            filterButton("model", "party.filter.model", model)
                        }
                    }
                    if !m.chosen.isEmpty { ChosenTray(state: m, party: party) }
                    if groups.isEmpty {
                        Txt(str("party.facts.none"), 13, Th.muted)
                    } else {
                        ForEach(Array(groups.enumerated()), id: \.offset) { _, group in
                            let (fam, list) = group
                            Col(10) {
                                Lbl(str("party.family.header", ["family": str("party.family." + fam), "n": list.count]), Th.soft, 11.5)
                                ForEach(Texts.datedFirst(list)) { f in FactLine(fact: f, compact: false) }
                            }
                        }
                    }
                }
            } side: {
                Col(16) {
                    Col(6) {
                        SectionTitle(str("party.cases.title"))
                        if cases.isEmpty {
                            Txt(str("party.cases.none"), 13, Th.muted)
                        } else {
                            ForEach(cases) { c in
                                Tile(c.draft.title, action: { app.openCase(c.id) }) {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Lbl(str("party.cases.item", ["id000": Fmt.three(Int(c.id)), "status": Texts.statusWord(c.status)]))
                                        Txt(c.draft.title, 14).clamp(2)
                                    }
                                }
                            }
                        }
                    }
                    GapsPanel(party: party)
                }
            }
        }
    }

    func filterButton(_ key: String, _ label: String, _ n: Int) -> some View {
        ToggleButton(title: str("party.filter.item", ["label": str(label), "n": n]), on: app.memory.partyFilter == key) {
            app.memory.partyFilter = key
            app.draw()
        }
    }
}

struct GapsPanel: View {
    @EnvironmentObject var app: AppModel
    var party: PartyRow
    var body: some View {
        let core = app.core
        let hosts = core.partySourceHosts(party.id)
        let open = Texts.registers(kind: party.kind).filter { tool in
            if !core.setting("looked:\(tool):\(party.id)").isEmpty { return false }
            let host = registerHost(tool)
            return !hosts.contains { $0 == host || $0.hasSuffix("." + host) }
        }
        return Col(8) {
            SectionTitle(str("party.gaps.title"))
            Txt(str("party.gaps.body"), 12.5, Th.muted)
            if open.isEmpty {
                Txt(str("party.gaps.done"), 13, Th.soft)
            } else {
                ForEach(open, id: \.self) { tool in
                    Split {
                        Txt(str("register." + tool), 13.5, Th.soft)
                    } right: {
                        Job(app, str("party.gaps.lookUp")) {
                            let result = try await core.lookup(tool: tool, name: party.name, app.reporter)
                            core.set("looked:\(tool):\(party.id)", Fmt.day())
                            let first = result.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.first { !$0.isEmpty }
                            app.report(first ?? str("common.done"))
                            app.draw()
                        }
                    }
                }
            }
        }
    }

    /// The host each register's records come from (Investigator registers).
    func registerHost(_ tool: String) -> String {
        switch tool {
        case "spending": return "usaspending.gov"
        case "donations": return "fec.gov"
        case "lobbying": return "senate.gov"
        case "companies": return "opencorporates.com"
        case "nonprofits": return "propublica.org"
        case "filings": return "sec.gov"
        case "sanctions": return "opensanctions.org"
        case "offshore": return "icij.org"
        default: return tool
        }
    }
}

// MARK: merge (§8.9)

@MainActor
final class MergeForm: ObservableObject {
    @Published var text = ""
    @Published var chosen: PartyRow?
}

extension AppModel {
    func mergeDialog(_ party: PartyRow) async {
        let form = MergeForm()
        let box = DialogBox(title: str("merge.title"), primary: str("merge.primary"), close: str("common.cancel"))
        box.content = AnyView(MergeView(party: party, form: form, core: core))
        guard await dialogs.show(box) else { return }
        let other = form.chosen ?? core.parties(form.text, 8).first { $0.id != party.id }
        guard let other else {
            notify(str("merge.none.title"), str("merge.none.body"), .warning)
            return
        }
        attempt {
            try core.merge(party.id, other.id)
            notify(str("merge.done.title"), str("merge.done.body", ["other": other.name, "name": party.name]))
            draw()
        }
    }
}

struct MergeView: View {
    var party: PartyRow
    @ObservedObject var form: MergeForm
    var core: Core
    var body: some View {
        let suggestions = form.text.trimmingCharacters(in: .whitespaces).isEmpty || form.chosen != nil ? []
            : core.parties(form.text, 8).filter { $0.id != party.id }
        return Col(10) {
            Field(header: str("merge.header", ["name": party.name]),
                  text: Binding(get: { form.text }, set: { form.text = $0; form.chosen = nil }),
                  placeholder: str("merge.placeholder"), minWidth: 380, autofocus: true)
            if !suggestions.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(suggestions) { p in
                        FlyoutRow(item: FlyoutItem(title: str("merge.suggestion", ["name": p.name, "kind": p.kind, "facts": p.facts]))) {
                            form.text = p.name
                            form.chosen = p
                        }
                    }
                }
                .background(Th.c("components.menuFlyout.bg"))
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }
            Txt(str("merge.note"), 12.5, Th.muted)
        }
    }
}
