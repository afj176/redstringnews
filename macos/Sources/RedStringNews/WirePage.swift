// Source wire (spec/ui.md §7).
import AppKit
import RedStringUI
import SwiftUI

/// Kept while the app runs: query, publisher, shown limit, and the Sources tab.
@MainActor
final class WireState: ObservableObject {
    @Published var query = ""
    @Published var publisher = ""
    @Published var limit = 30
    let sources = SourcesState()
}

/// Source wire: Stories | Sources (sources.md §5.1; windows/RedString/SourcesTab.cs WirePage).
struct WirePage: View {
    @EnvironmentObject var app: AppModel

    var body: some View {
        let feeds = app.core.feeds()
        let s = app.wire.sources
        if s.tab.isEmpty { s.tab = app.core.setting("sources-setup") == "done" ? "stories" : "sources" }
        let following = feeds.filter { $0.kind != "doc" }.count
        return Sheet {
            PageTitle(str("wire.title"),
                      "\(following) source\(following == 1 ? "" : "s") you follow · \(researchSources.count) research sources built in") {
                Act("Settings") { app.wireSettings() }
                Job(app, str("desk.refreshWire"), icon: .refresh, primary: true) { try await app.refreshWire() }
            }
            SelectorBar(items: [("Stories", nil), ("Sources", nil)], selected: s.tab == "sources" ? 1 : 0) { i in
                let key = i == 1 ? "sources" : "stories"
                if key != s.tab {
                    s.tab = key
                    prepare()
                    app.draw()
                }
            }
            if s.tab == "sources" {
                SourcesTab(s: s, feeds: feeds)
            } else {
                StoriesTab()
            }
        }
        .onAppear { prepare() }
    }

    /// The first run opens the proposal on the Sources tab until the wire has been set up.
    func prepare() {
        let s = app.wire.sources
        if s.tab == "sources" && app.core.setting("sources-setup") != "done" && !s.beatOpen { s.openBeat("", app.core) }
    }
}

/// StoriesTab(): the count, the search and publisher filter, and the stories.
struct StoriesTab: View {
    @EnvironmentObject var app: AppModel

    var body: some View {
        let articles = app.core.articles()
        var counts: [String: Int] = [:]
        for a in articles { counts[a.domain, default: 0] += 1 }
        let publishers = counts.sorted { $0.value != $1.value ? $0.value > $1.value : $0.key < $1.key }
        return Col(12) {
            Txt(str("wire.subtitle", ["stories": Fmt.n0(articles.count), "publishers": publishers.count]), 13, Th.muted)
            WireList(state: app.wire, articles: articles, publishers: publishers)
        }
    }
}

struct WireList: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: WireState
    var articles: [Article]
    var publishers: [(key: String, value: Int)]

    var body: some View {
        let scope = state.publisher.isEmpty ? articles : articles.filter { $0.domain == state.publisher }
        let found = app.core.searchIndex(scope, state.query, state.limit + 1)
        let items = [str("wire.publisher.all")] + publishers.map { str("wire.publisher.item", ["domain": $0.key, "count": $0.value]) }
        let selected = state.publisher.isEmpty ? 0 : (publishers.firstIndex { $0.key == state.publisher }.map { $0 + 1 } ?? 0)
        return Col(12) {
            Split {
                SearchBox(text: Binding(get: { state.query }, set: { state.query = $0; state.limit = 30 }),
                          placeholder: str("wire.search.placeholder"), accessibleName: str("wire.search.accessibleName")) {}
            } right: {
                Combo(items: items, selected: selected, minWidth: 210, accessibleName: str("wire.publisher.accessibleName")) { i in
                    state.publisher = i == 0 ? "" : publishers[i - 1].key
                    state.limit = 30
                }
            }
            Col(8) {
                if found.isEmpty {
                    if articles.isEmpty {
                        EmptyState(.megaphone, str("wire.empty.title"), str("wire.empty.body")) {
                            Job(app, str("desk.refreshWire"), primary: true) { try await app.refreshWire() }
                        }
                    } else {
                        Txt(str("wire.noMatch"), 14, Th.muted)
                    }
                } else {
                    let exhibits = app.core.exhibits()
                    ForEach(found.prefix(state.limit)) { a in
                        StoryCard(article: a, exhibits: exhibits.filter { $0.source == a.id })
                    }
                    if found.count > state.limit {
                        Act(str("wire.showMore")) { state.limit += 30 }
                    }
                }
            }
        }
    }
}

struct StoryCard: View {
    @EnvironmentObject var app: AppModel
    var article: Article
    var exhibits: [Exhibit]
    var body: some View {
        Card(14) {
            Col(6) {
                Split { Lbl(article.domain, Th.amber) } right: { Lbl(Fmt.ago(article.date)) }
                Head(article.title, 18).clamp(3)
                if !article.body.isEmpty {
                    Text(verbatim: Fmt.prefix16(article.body, 420)).font(Fonts.ui(13.5)).foregroundColor(Th.muted).lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Row {
                    Job(app, str("common.investigate"), icon: .search) { try await app.investigate(article.title) }
                    Act(str("common.openSource"), icon: .openNew) { app.open(article.url) }
                    IconButton(.attach, str("wire.story.attach.tooltip")) { app.work { try await app.attach(to: article) } }
                }
                if !exhibits.isEmpty { MediaControls(exhibits: exhibits) }
            }
        }
    }
}

// MARK: settings (the old side cards, now in the Wire settings dialog)

struct WhileOpenSection: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let core = app.core
        return Group {
            Col(10) {
                SectionTitle(str("wire.whileOpen.title"))
                RToggle(str("wire.whileOpen.automatic"), isOn: core.setting("automatic") == "yes") { on in
                    core.set("automatic", on ? "yes" : "no")
                    if !on { core.set("commission", "no") }
                    app.draw()
                }
                RToggle(str("wire.whileOpen.commission"), isOn: core.setting("commission") == "yes") { on in
                    core.set("commission", on ? "yes" : "no")
                    if on { core.set("automatic", "yes") }
                    app.draw()
                }
                Col(6) {
                    RToggle(str("tray.settings.minimize"), isOn: core.setting("tray-minimize") != "off") { on in
                        core.set("tray-minimize", on ? "on" : "off"); app.draw()
                    }
                    RToggle(str("tray.settings.close"), isOn: core.setting("tray-close") == "on") { on in
                        core.set("tray-close", on ? "on" : "off"); app.draw()
                    }
                    Txt(str("tray.settings.help"), 12, Th.muted)
                }
            }
        }
    }
}

struct MemorySection: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let h = app.core.holdings()
        return Group {
            Col(10) {
                SectionTitle(str("memorySettings.title"))
                Txt(str("memorySettings.body"), 13, Th.muted)
                Flow(gap: 18) {
                    stat(h.sources, "memorySettings.stat.sources")
                    stat(h.passages, "memorySettings.stat.passages")
                    stat(h.embedded, "memorySettings.stat.embedded")
                    stat(h.facts, "memorySettings.stat.facts")
                    stat(h.actors, "memorySettings.stat.parties")
                }
                Flow(gap: 8) {
                    Act(str("memorySettings.openMemory"), icon: .library, primary: true) { app.go(.memory) }
                    Job(app, str("memorySettings.index"), icon: .search, primary: h.passages > h.embedded) {
                        let n = try await app.core.catchUp(app.reporter)
                        app.report(n == 0 ? str("memorySettings.index.upToDate") : str("memorySettings.index.done", ["n": n]))
                        app.draw()
                    }
                    Job(app, str("memorySettings.readWire"), icon: .library) {
                        let model = try app.requireModel()
                        let n = try await app.core.readWire(25, model: model, app.reporter)
                        app.report(str("memorySettings.readWire.done", ["n": n, "facts": Fmt.n0(app.core.holdings().facts)]))
                        app.draw()
                    }
                }
                Txt(str("memorySettings.footnote"), 12, Th.muted)
            }
        }
    }

    func stat(_ n: Int, _ key: String) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Txt(Fmt.n0(n), 20, Th.ink).fixedSize()
            Lbl(str(key), Th.muted, 11.5).fixedSize()
        }
    }
}

struct ResearchSection: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let core = app.core
        return Group {
            Col(10) {
                SectionTitle(str("research.title"))
                Txt(str("research.body"), 13, Th.muted)
                Combo(header: str("research.depth.header"), items: Texts.depths.map { str("research.depth.\($0)") },
                      selected: Texts.depthIndex(core.setting("research-steps")), fill: true,
                      accessibleName: str("research.depth.header")) { i in
                    core.set("research-steps", String(Texts.depths[i]))
                    app.draw()
                }
                Lbl(str("research.optional"), Th.soft, 12)
                KeyField(setting: "brave-key", header: str("research.brave.header"), placeholder: str("research.brave.placeholder"),
                         help: str("research.brave.help"), secret: true)
                KeyField(setting: "data-gov-key", header: str("research.dataGov.header"), placeholder: str("research.dataGov.placeholder"),
                         help: str("research.dataGov.help"), secret: true)
                KeyField(setting: "sec-contact", header: str("research.sec.header"), placeholder: str("research.sec.placeholder"),
                         help: str("research.sec.help"), secret: false)
            }
        }
    }
}

/// KeyField(setting, header, placeholder, help, secret).
struct KeyField: View {
    @EnvironmentObject var app: AppModel
    var setting: String
    var header: String
    var placeholder: String
    var help: String
    var secret: Bool
    @State private var text = ""

    var body: some View {
        let stored = app.core.setting(setting)
        let hint = secret ? (stored.isEmpty ? placeholder : str("keyField.savedPlaceholder")) : (stored.isEmpty ? placeholder : stored)
        return VStack(alignment: .leading, spacing: 4) {
            Split(gap: 8, alignment: .bottom) {
                Field(header: header, text: $text, placeholder: hint, secure: secret)
            } right: {
                if stored.isEmpty {
                    Act(str("keyField.save")) { save() }
                } else {
                    Row {
                        Act(str("keyField.replace")) { save() }
                        Act(str("keyField.remove")) {
                            app.core.set(setting, "")
                            apply()
                            app.draw()
                        }
                    }
                }
            }
            Txt(help, 12, Th.muted)
        }
    }

    func save() {
        let v = text.trimmingCharacters(in: .whitespacesAndNewlines)
        app.core.set(setting, v)
        text = ""
        apply()
        app.draw()
        app.report(str(v.isEmpty ? "keyField.report.cleared" : "keyField.report.saved", ["header": header]))
    }

    func apply() {
        if setting == "sec-contact" { app.core.applySecContact() }
    }
}
