// Source wire (spec/ui.md §7).
import AppKit
import RedStringUI
import SwiftUI

/// Kept while the app runs: query, publisher, shown limit.
@MainActor
final class WireState: ObservableObject {
    @Published var query = ""
    @Published var publisher = ""
    @Published var limit = 30
}

struct WirePage: View {
    @EnvironmentObject var app: AppModel

    var body: some View {
        let articles = app.core.articles()
        var counts: [String: Int] = [:]
        for a in articles { counts[a.domain, default: 0] += 1 }
        let publishers = counts.sorted { $0.value != $1.value ? $0.value > $1.value : $0.key < $1.key }
        return Sheet {
            PageTitle(str("wire.title"), str("wire.subtitle", ["stories": Fmt.n0(articles.count), "publishers": publishers.count])) {
                Job(app, str("desk.refreshWire"), icon: .refresh, primary: true) { try await app.refreshWire() }
            }
            MainSide(340) {
                WireList(state: app.wire, articles: articles, publishers: publishers)
            } side: {
                Col(16) {
                    FeedsCard()
                    WhileOpenCard()
                    MemorySettingsCard()
                    ResearchCard()
                    AddStoryCard()
                }
            }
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

// MARK: side cards

struct FeedsCard: View {
    @EnvironmentObject var app: AppModel
    @State private var address = ""
    var body: some View {
        let feeds = app.core.feeds()
        return Card {
            Col(10) {
                SectionTitle(str("wire.feeds.title")) { Count(feeds.filter(\.enabled).count) }
                ForEach(feeds) { f in
                    let host = Fmt.feedHost(f.url)
                    let ok = f.status == "Ready" || f.status.contains("new")
                    Split {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(verbatim: host).font(Fonts.ui(14)).foregroundColor(Th.ink).lineLimit(1).help(f.url)
                            Text(verbatim: ok ? f.status : str("wire.feeds.failed", ["status": f.status]))
                                .font(Fonts.ui(12)).foregroundColor(ok ? Th.muted : Th.red).lineLimit(2)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    } right: {
                        HStack(spacing: 2) {
                            RToggle(nil, isOn: f.enabled, stateText: .none, accessibleName: host) { on in
                                app.core.feedEnabled(f.id, on)
                                app.draw()
                            }
                            IconButton(.delete, str("wire.feeds.remove.accessibleName", ["host": host])) {
                                Task {
                                    if await app.confirm(str("wire.feeds.remove.confirm.title"), str("wire.feeds.remove.confirm.body", ["url": f.url]),
                                                         str("wire.feeds.remove.confirm.yes")) {
                                        app.core.removeFeed(f.id)
                                        app.draw()
                                    }
                                }
                            }
                        }
                    }
                }
                Split(gap: 8) {
                    Field(text: $address, placeholder: str("wire.feeds.address.placeholder"),
                          accessibleName: str("wire.feeds.address.accessibleName"), onSubmit: add)
                } right: {
                    Act(str("wire.feeds.add"), action: add)
                }
            }
        }
    }

    func add() {
        app.attempt {
            try app.core.addFeed(address)
            address = ""
            app.draw()
            app.report(str("wire.feeds.added"))
        }
    }
}

struct WhileOpenCard: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let core = app.core
        return Card {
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

struct MemorySettingsCard: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let h = app.core.holdings()
        return Card {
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

struct ResearchCard: View {
    @EnvironmentObject var app: AppModel
    var body: some View {
        let core = app.core
        return Card {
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

struct AddStoryCard: View {
    @EnvironmentObject var app: AppModel
    @State private var url = ""
    @State private var headline = ""
    var body: some View {
        Card {
            Col(10) {
                SectionTitle(str("wire.intake.title"))
                Field(header: str("wire.intake.url.header"), text: $url, placeholder: str("wire.intake.url.placeholder"))
                Field(header: str("wire.intake.headline.header"), text: $headline)
                Job(app, str("wire.intake.retrieve")) {
                    let title = headline.trimmingCharacters(in: .whitespacesAndNewlines)
                    if title.isEmpty { throw CoreError.message(str("wire.intake.error.noHeadline")) }
                    app.report(str("wire.intake.report.retrieving"))
                    let body = try await app.core.extract(url)
                    let added = try app.core.addArticle(title: title, url: url, body: body, date: Fmt.isoNow())
                    if app.section == .wire { app.draw() }
                    app.report(added ? str("wire.intake.report.added") : str("wire.intake.report.duplicate"))
                }
            }
        }
    }
}
