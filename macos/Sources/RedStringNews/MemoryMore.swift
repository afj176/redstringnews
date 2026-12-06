// Memory (spec/ui.md §8.10–8.13): collections, taking things out, safekeeping and bringing in files.
import AppKit
import RedStringUI
import SwiftUI
import UniformTypeIdentifiers

// MARK: file panels

enum Panels {
    /// Save dialog with one file type; the chosen path or nil.
    @MainActor static func save(name: String, typeName: String, ext: String) async -> String? {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = name
        let bare = ext.hasPrefix(".") ? String(ext.dropFirst()) : ext
        if let t = UTType(filenameExtension: bare) { panel.allowedContentTypes = [t] }
        panel.allowsOtherFileTypes = false
        panel.isExtensionHidden = false
        panel.message = typeName
        return await run(panel).first
    }

    /// Open dialog for files of the given extensions (no dots), or folders.
    @MainActor static func open(extensions: [String], multiple: Bool = false, folders: Bool = false) async -> [String] {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = multiple
        panel.canChooseDirectories = folders
        panel.canChooseFiles = !folders
        if !folders && !extensions.isEmpty {
            panel.allowedContentTypes = extensions.compactMap { UTType(filenameExtension: $0.hasPrefix(".") ? String($0.dropFirst()) : $0) }
        }
        return await run(panel)
    }

    @MainActor private static func run(_ panel: NSSavePanel) async -> [String] {
        await withCheckedContinuation { (c: CheckedContinuation<[String], Never>) in
            let done: (NSApplication.ModalResponse) -> Void = { r in
                guard r == .OK else { c.resume(returning: []); return }
                if let open = panel as? NSOpenPanel {
                    c.resume(returning: open.urls.map(\.path))
                } else {
                    c.resume(returning: panel.url.map { [$0.path] } ?? [])
                }
            }
            if let w = NSApp.mainWindow ?? NSApp.windows.first(where: { $0.isVisible }) {
                panel.beginSheetModal(for: w, completionHandler: done)
            } else {
                panel.begin(completionHandler: done)
            }
        }
    }
}

// MARK: Collections tab (§8.10)

/// A collection item as shown on its card.
struct Shown {
    var kind: String
    var ref: Int64
    var title: String
    var text: String
    var cite: String
    var tone: Color
}

extension AppModel {
    func describe(_ kind: String, _ id: Int64) -> Shown? {
        switch kind {
        case "source":
            guard let a = core.article(id) else { return nil }
            return Shown(kind: kind, ref: id, title: a.title, text: Texts.sourceKindSingular(core.sourceKind(a.id)),
                         cite: str("collections.cite.source", ["domain": a.domain, "when": a.date.isEmpty ? str("reading.undated") : Fmt.ago(a.date)]),
                         tone: Th.green)
        case "passage":
            guard let p = core.passage(id), let pa = core.article(p.article) else { return nil }
            return Shown(kind: kind, ref: id, title: "“" + Fmt.clip(Fmt.collapse(p.text), 260) + "”", text: str("collections.kind.passage"),
                         cite: str("collections.cite.passage", ["title": pa.title, "domain": pa.domain, "n": p.number]), tone: Th.soft)
        case "fact":
            guard let f = core.fact(id) else { return nil }
            let text = f.status == "record" ? str("collections.kind.factRecord")
                : f.status == "accepted" ? str("collections.kind.factChecked") : str("collections.kind.fact")
            return Shown(kind: kind, ref: id, title: f.sentence, text: text,
                         cite: str("collections.cite.fact", ["quote160": Fmt.clip(f.quote, 160), "domain": core.article(f.source)?.domain ?? ""]),
                         tone: Th.blue)
        case "party":
            guard let p = core.party(id) else { return nil }
            return Shown(kind: kind, ref: id, title: p.name, text: str("collections.kind.party"),
                         cite: str("collections.cite.party", ["facts": p.facts, "sources": p.sources]), tone: Th.red)
        case "link":
            guard let l = core.link(id) else { return nil }
            return Shown(kind: kind, ref: id, title: l.title, text: str("collections.kind.link"), cite: l.detail, tone: Th.amber)
        default:
            return nil
        }
    }

    /// OpenThing(kind, id): Search tab; party → party file; others → reading pane; link → its case.
    func openThing(_ kind: String, _ id: Int64) {
        memory.tab = 0
        switch kind {
        case "party":
            memory.party = id
        case "source":
            if let a = core.article(id) { memory.picked = Hit(kind: "source", id: a.id, source: a.id, title: a.title, text: a.body, date: a.date, score: 0) }
        case "passage":
            if let p = core.passage(id), let pa = core.article(p.article) {
                memory.picked = Hit(kind: "passage", id: id, source: p.article, title: pa.title, text: p.text, date: pa.date, score: 0)
            }
        case "fact":
            if let f = core.fact(id) { memory.picked = Hit(kind: "fact", id: f.id, source: f.source, title: f.sentence, text: f.quote, date: f.date, score: 0) }
        case "link":
            if let l = core.link(id) { openCase(l.caseId); return }
        default: break
        }
        section = .memory
        navToken &+= 1
        draw()
    }
}

struct CollectionsTab: View {
    @EnvironmentObject var app: AppModel

    var body: some View {
        let core = app.core
        let m = app.memory
        let mine = core.collections()
        let cases = core.cases()
        // Keep the chosen one valid.
        if m.collection > 0 && !mine.contains(where: { $0.id == m.collection }) { m.collection = 0 }
        if m.collection < 0 && !cases.contains(where: { $0.id == -m.collection }) { m.collection = 0 }
        if m.collection == 0 { m.collection = mine.first?.id ?? (cases.first.map { -$0.id } ?? 0) }
        let choices: [(String, Int64)] = mine.map { ($0.name, $0.id) }
            + cases.map { (str("collections.caseItem", ["id000": Fmt.three(Int($0.id)), "title30": Fmt.clip($0.draft.title, 30)]), -$0.id) }

        return Group {
            if m.collection == 0 {
                EmptyState(.library, str("collections.empty.title"), str("collections.empty.body")) {
                    Act(str("collections.searchMemory"), primary: true) { m.tab = 0; app.draw() }
                }
            } else {
                content(mine: mine, cases: cases, choices: choices)
            }
        }
    }

    func content(mine: [Collection], cases: [CaseFile], choices: [(String, Int64)]) -> some View {
        let m = app.memory
        let core = app.core
        var exportable: [Chosen] = []
        var notes: [Chosen: String] = [:]
        let title: String
        let editable = m.collection > 0
        var cards: [AnyView] = []
        if editable, let c = mine.first(where: { $0.id == m.collection }) {
            title = c.name
            let kept = core.items(c.id)
            for (i, k) in kept.enumerated() {
                if let shown = app.describe(k.kind, k.ref) {
                    exportable.append(Chosen(kind: k.kind, id: k.ref))
                    if !k.note.isEmpty { notes[Chosen(kind: k.kind, id: k.ref)] = k.note }
                    cards.append(AnyView(ItemCard(shown: shown, kept: k, first: i == 0, last: i == kept.count - 1)))
                } else {
                    cards.append(AnyView(Card(12) {
                        Split { Txt(str("collections.itemGone"), 13, Th.muted) } right: {
                            Act(str("collections.remove")) { core.removeItem(k.id); app.draw() }
                        }
                    }))
                }
            }
            if kept.isEmpty {
                cards.append(AnyView(EmptyState(.library, str("collections.nothingHere.title"), str("collections.nothingHere.body")) {
                    Act(str("collections.searchMemory")) { m.tab = 0; app.draw() }
                }))
            }
        } else {
            let c = cases.first(where: { $0.id == -m.collection })
            title = c.map { str("collections.caseTitle", ["id000": Fmt.three(Int($0.id)), "title": $0.draft.title]) } ?? ""
            if let c {
                for id in core.caseSources(c.id) {
                    if let shown = app.describe("source", id) {
                        exportable.append(Chosen(kind: "source", id: id))
                        cards.append(AnyView(ItemCard(shown: shown, kept: nil, first: true, last: true)))
                    }
                }
                for l in core.caseLinks(c.id) where l.status == "accepted" {
                    if let shown = app.describe("link", l.id) {
                        exportable.append(Chosen(kind: "link", id: l.id))
                        cards.append(AnyView(ItemCard(shown: shown, kept: nil, first: true, last: true)))
                    }
                }
            }
            if exportable.isEmpty { cards.append(AnyView(Txt(str("collections.caseNoSources"), 13, Th.muted))) }
        }

        let main = Col(10) {
            SectionTitle(title) {
                if editable {
                    Row(6) {
                        IconButton(.rename, str("collections.rename")) {
                            Task {
                                let name = await app.askText(str("collections.rename.dialogTitle"), str("collections.name.header"), title)
                                if !name.isEmpty { core.renameCollection(m.collection, name); app.draw() }
                            }
                        }
                        IconButton(.delete, str("collections.delete")) {
                            Task {
                                if await app.confirm(str("collections.delete.confirm.title", ["title": title]),
                                                     str("collections.delete.confirm.body"), str("collections.delete.confirm.yes")) {
                                    core.deleteCollection(m.collection)
                                    m.collection = 0
                                    app.draw()
                                }
                            }
                        }
                    }
                }
            }
            Col(8) { ForEach(Array(cards.enumerated()), id: \.offset) { _, v in v } }
        }

        let nav = Col(6) {
            Lbl(str("collections.yours"))
            ForEach(mine) { c in CollectionTile(name: c.name, count: c.count, id: c.id) }
            Act(str("collections.new"), icon: .add) {
                Task {
                    if let (id, _) = await app.newCollection(default: "") { m.collection = id; app.draw() }
                }
            }
            if !cases.isEmpty {
                Spacer().frame(height: 8)
                Lbl(str("collections.perCase"))
                ForEach(cases) { c in
                    CollectionTile(name: str("collections.caseItem", ["id000": Fmt.three(Int(c.id)), "title30": Fmt.clip(c.draft.title, 30)]),
                                   count: core.caseSources(c.id).count, id: -c.id)
                }
            }
        }

        return WidthReader { w in
            let narrow = Layouts.collectionsNavHidden(width: Double(w))
            VStack(alignment: .leading, spacing: 12) {
                if narrow {
                    Combo(header: str("collections.picker.header"), items: choices.map(\.0),
                          selected: choices.firstIndex(where: { $0.1 == m.collection }) ?? -1, minWidth: 260,
                          accessibleName: str("collections.picker.header")) { i in m.collection = choices[i].1; app.draw() }
                        .fixedSize()
                }
                HStack(alignment: .top, spacing: 20) {
                    if !narrow { nav.frame(width: 250) }
                    MainSide(360) { main } side: { ExportPanel(title: title, items: exportable, notes: notes) }
                }
            }
        }
    }
}

/// Reads the offered width and lays out its content for it; the height follows the content.
struct WidthReader<Content: View>: View {
    @ViewBuilder var content: (CGFloat) -> Content
    @State private var width: CGFloat = 1000
    var body: some View {
        content(width)
            .frame(maxWidth: .infinity, alignment: .topLeading)
            .background(GeometryReader { g in
                Color.clear.onAppear { width = g.size.width }.onChange(of: g.size.width) { _, w in width = w }
            })
    }
}

struct CollectionTile: View {
    @EnvironmentObject var app: AppModel
    var name: String
    var count: Int
    var id: Int64
    var body: some View {
        let on = app.memory.collection == id
        Tile(str("collections.tile.accessibleName", ["name": name, "count": count]),
             colors: on ? TileColors(rest: Color(RGBA(hex: "#2B1B17") ?? .missing), hover: Color(RGBA(hex: "#2B1B17") ?? .missing),
                                     border: Color(RGBA(hex: "#6A2A25") ?? .missing)) : .plain,
             padding: EdgeInsets(top: 9, leading: 12, bottom: 9, trailing: 12),
             action: { app.memory.collection = id; app.draw() }) {
            Split {
                Txt(name, 14, on ? Th.ink : Th.soft).lineLimit(1)
            } right: {
                Lbl(String(count))
            }
        }
    }
}

struct ItemCard: View {
    @EnvironmentObject var app: AppModel
    var shown: Shown
    var kept: Kept?
    var first: Bool
    var last: Bool
    @State private var note = ""
    @State private var loaded = false

    var body: some View {
        Spine(shown.tone) {
            Split(alignment: .top) {
                Col(5) {
                    Lbl(shown.text, shown.tone)
                    Txt(shown.title, 15).selectable()
                    Txt(shown.cite, 12.5, Th.muted).clamp(2)
                    if let k = kept {
                        Field(text: $note, placeholder: str("collections.item.notePlaceholder"), multiline: 32,
                              accessibleName: str("collections.item.note.accessibleName", ["title": shown.title]),
                              foreground: Th.amber,
                              onFocusLost: {
                                  if note.trimmingCharacters(in: .whitespacesAndNewlines) != k.note { app.core.noteItem(k.id, note) }
                              })
                    }
                }
            } right: {
                if let k = kept {
                    Row(4) {
                        IconButton(.chevronUp, str("collections.item.moveUp")) { app.core.moveItem(k.id, by: -1); app.draw() }.disabled(first)
                        IconButton(.chevronDown, str("collections.item.moveDown")) { app.core.moveItem(k.id, by: 1); app.draw() }.disabled(last)
                        IconButton(.openNew, str("collections.item.open")) { app.openThing(shown.kind, shown.ref) }
                        IconButton(.cancel, str("collections.item.remove")) { app.core.removeItem(k.id); app.draw() }
                    }
                } else {
                    IconButton(.openNew, str("collections.item.open")) { app.openThing(shown.kind, shown.ref) }
                }
            }
        }
        .onAppear { if !loaded { note = kept?.note ?? ""; loaded = true } }
    }
}

// MARK: Export panel (§8.11)

struct ExportPanel: View {
    @EnvironmentObject var app: AppModel
    var title: String
    var items: [Chosen]
    var notes: [Chosen: String] = [:]
    var saved: (() -> Void)? = nil
    @State private var tick = 0

    var body: some View {
        let m = app.memory
        let core = app.core
        let format = m.format
        let options = m.options
        let counts = core.exportCounts(title: title, items: items, notes: notes, options: options)
        let hasContent = core.exportHasContent(title: title, items: items, notes: notes, options: options)
        let preview: String = {
            do { return Texts.preview(try core.exportPreview(title: title, items: items, notes: notes, options: options, format: format)) }
            catch { return (error as? LocalizedError)?.errorDescription ?? error.localizedDescription }
        }()
        let formats = ExportFormat.allCases
        return Card(18) {
            Col(12) {
                Head(str("export.heading"), 20)
                // WinUI lays the MaxColumns=2 group out as one column at this width (Windows screenshot).
                EqualGrid(columns: 1, gap: 8, rowGap: 8) {
                    ForEach(formats, id: \.self) { f in
                        Radio(label: str("export.format.item", ["name": f.name, "extension": f.ext]), isOn: f == format) {
                            m.format = f; tick += 1
                        }
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityLabel(str("export.format.accessibleName"))
                Txt(format.what, 12.5, Th.soft)
                Col(6) {
                    Lbl(str("export.include"))
                    CheckBox(str("export.include.sourceText"), isOn: options.sourceText) { v in m.options.sourceText = v; tick += 1 }
                        .disabled(format != .pack)
                    CheckBox(str("export.include.trusted"), isOn: options.trustedOnly) { v in m.options.trustedOnly = v; tick += 1 }
                    CheckBox(str("export.include.confidential"), isOn: options.confidential) { v in m.options.confidential = v; tick += 1 }
                }
                Txt(str("export.counts", ["facts": counts.facts, "sources": counts.sources, "parties": counts.parties])
                    + (counts.leftOut > 0 ? str("export.countsLeftOut", ["n": counts.leftOut]) : ""), 12.5, Th.muted)
                Text(verbatim: preview.trimmingCharacters(in: .whitespacesAndNewlines))
                    .font(Fonts.mono(12)).foregroundColor(Th.soft).selectable()
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12)
                    .background(RoundedRectangle(cornerRadius: 6).fill(Color(RGBA(hex: "#110F0D") ?? .missing)))
                    .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Th.edge, lineWidth: 1))
                Act(str("export.saveFormat", ["nameLower": format.name.lowercased(), "extension": format.ext]), icon: .save, primary: true) {
                    Task { await save(format: format, options: options) }
                }
                .disabled(!hasContent)
                Txt(str("export.footnote"), 12, Th.muted)
            }
        }
        .id(tick)
    }

    func save(format: ExportFormat, options: ExportOptions) async {
        let name = format == .pack ? str("export.suggestedNamePack", ["title": Fmt.safeName(title)])
            : str("export.suggestedName", ["title": Fmt.safeName(title)])
        guard let path = await Panels.save(name: name, typeName: format.name, ext: format.ext) else { return }
        do {
            try await app.core.exportWrite(title: title, items: items, notes: notes, options: options, format: format, path: path)
            app.did("export")
            app.notify(str("export.saved.title"), str("export.saved.body", ["name": format.name, "path": path]), .success,
                       action: (str("export.saved.show"), { [app] in app.toasts.close(); app.reveal(path) }))
            saved?()
        } catch {
            app.fail(error)
        }
    }
}

extension AppModel {
    /// Export dialog (from the tray and the party file).
    func exportDialog(title: String, items: [Chosen]) {
        let box = DialogBox(title: str("export.dialog.title", ["title60": Fmt.clip(title, 60)]), primary: nil, close: str("export.dialog.close"))
        box.maxWidth = 720
        box.scrollMaxHeight = 620
        box.content = AnyView(ExportPanel(title: title, items: items, saved: { [weak self, weak box] in
            if let self, let box { self.dialogs.finish(box, false) }
        }).environmentObject(self))
        Task { _ = await dialogs.show(box) }
    }
}

// MARK: Safekeeping tab (§8.12)

struct SafekeepingTab: View {
    @EnvironmentObject var app: AppModel

    var body: some View {
        WidthReader { w in
            if Layouts.safekeepingOneColumn(width: Double(w)) {
                VStack(alignment: .leading, spacing: 16) { left; right }
            } else {
                HStack(alignment: .top, spacing: 16) {
                    left.frame(maxWidth: .infinity)
                    right.frame(maxWidth: .infinity)
                }
            }
        }
    }

    var left: some View {
        Col(16) { lockCard; encryptionCard; confidentialCard }
    }

    var right: some View {
        Col(16) { backupCard; copiesCard }
    }

    var lockCard: some View {
        Card {
            Col(10) {
                SectionTitle(str("safe.lock.title")) {
                    Act(str("safe.lock.now"), icon: .lock) { app.lock() }
                }
                Txt(str("safe.lock.body"), 13, Th.muted)
                RToggle(str("safe.lock.toggle"), isOn: app.lockWanted) { on in
                    if on && !app.lockController.available {
                        app.notify(str("lock.notSetUp.title"), str("lock.notSetUp.bodyToggle"), .warning)
                        app.draw()
                        return
                    }
                    app.core.set("lock", on ? "on" : "off")
                    app.draw()
                }
                .id("lock-\(app.version)")
            }
        }
    }

    var encryptionCard: some View {
        let core = app.core
        let encrypted = core.encrypted
        let pending = core.encryptionPending
        let state: (String, Color) = pending == "encrypt" ? (str("safe.encryption.pendingOn"), Th.amber)
            : pending == "decrypt" ? (str("safe.encryption.pendingOff"), Th.amber)
            : encrypted ? (str("safe.encryption.on"), Th.green) : (str("safe.encryption.off"), Th.muted)
        return Card {
            Col(10) {
                SectionTitle(str("safe.encryption.title"))
                Txt(str("safe.encryption.body"), 13, Th.muted)
                Row(8) { Dot(state.1); Txt(state.0, 13.5) }
                Row(8) {
                    Act(encrypted ? str("safe.encryption.turnOff") : str("safe.encryption.turnOn"), icon: .lock,
                        primary: !encrypted && pending.isEmpty) {
                        app.attempt {
                            try core.requestEncryption(!encrypted)
                            app.notify(str("safe.encryption.set.title"), str("safe.encryption.set.body"))
                            app.draw()
                        }
                    }
                    if !pending.isEmpty {
                        Act(str("safe.encryption.undo")) { core.cancelEncryption(); app.draw() }
                    }
                }
                Txt(str("safe.encryption.overwrite"), 12, Th.muted)
            }
        }
    }

    var confidentialCard: some View {
        Card {
            Col(10) {
                SectionTitle(str("safe.confidential.title"))
                Txt(str("safe.confidential.body", ["n": Fmt.n0(app.core.confidentialCount())]), 13, Th.muted)
            }
        }
    }

    var backupCard: some View {
        let core = app.core
        let staged = core.backupStaged
        let last = core.setting("last-backup")
        return Card {
            Col(10) {
                SectionTitle(str("safe.backup.title"))
                Txt(str("safe.backup.body"), 13, Th.muted)
                Flow(gap: 8) {
                    Act(str("safe.backup.create"), icon: .sync, primary: true) { Task { await backUp() } }
                    Act(str("safe.backup.restore"), icon: .restore) { Task { await restore() } }
                }
                Txt(staged ? str("safe.backup.staged") : last.isEmpty ? str("safe.backup.none") : str("safe.backup.last", ["ago": Fmt.ago(last)]),
                    12.5, staged ? Th.amber : Th.muted)
                if staged {
                    Act(str("safe.backup.cancelRestore")) { core.backupUnstage(); app.draw() }
                }
            }
        }
    }

    var copiesCard: some View {
        Card {
            Col(10) {
                SectionTitle(str("safe.copies.title"))
                Txt(str("safe.copies.body"), 13, Th.muted)
                RToggle(str("safe.copies.toggle"), isOn: app.core.setting("keep-cited") != "off") { on in
                    app.core.set("keep-cited", on ? "on" : "off")
                    app.draw()
                }
            }
        }
    }

    func backUp() async {
        let day: String = {
            let f = DateFormatter()
            f.locale = Locale(identifier: "en_US_POSIX")
            f.dateFormat = "yyyy-MM-dd"
            return f.string(from: Date())
        }()
        guard let path = await Panels.save(name: str("safe.backup.suggestedName", ["yyyy-MM-dd": day]),
                                           typeName: str("safe.backup.fileType"), ext: ".zip") else { return }
        app.work { [app] in
            let about = try await app.core.backupCreate(path, app.reporter)
            app.core.set("last-backup", Fmt.isoNow())
            app.did("backup")
            app.report(str("safe.backup.done", ["sources": Fmt.n0(about.sources), "facts": Fmt.n0(about.facts),
                                                "cases": about.cases, "bytes": Fmt.bytes(about.bytes)]))
            app.draw()
        }
    }

    func restore() async {
        guard let path = await Panels.open(extensions: ["zip"]).first else { return }
        do {
            let about = try app.core.backupInspect(path)
            guard await app.confirm(str("safe.backup.restore.confirm.title"),
                                    str("safe.backup.restore.confirm.body", ["ago": Fmt.ago(about.created), "sources": Fmt.n0(about.sources),
                                                                             "facts": Fmt.n0(about.facts), "cases": about.cases]),
                                    str("safe.backup.restore.confirm.yes")) else { return }
            try app.core.backupStage(path)
            app.notify(str("safe.backup.restore.ready.title"), str("safe.backup.restore.ready.body"))
            app.draw()
        } catch {
            app.fail(error)
        }
    }
}

// MARK: Bringing in files (§8.13)

@MainActor
final class BringForm: ObservableObject {
    @Published var paths: [String] = []
    @Published var confidential = true
    func add(_ list: [String]) { for p in list where !paths.contains(p) { paths.append(p) } }
}

struct BringInView: View {
    @ObservedObject var form: BringForm
    var extensions: [String]
    var body: some View {
        Col(12) {
            Txt(str("bringIn.body"), 13.5, Th.soft)
            Row(8) {
                Act(str("bringIn.chooseFiles"), icon: .openFile) {
                    Task { form.add(await Panels.open(extensions: extensions, multiple: true)) }
                }
                Act(str("bringIn.chooseFolder"), icon: .folderOpen) {
                    Task { form.add(await Panels.open(extensions: [], folders: true)) }
                }
            }
            Txt(form.paths.isEmpty ? str("bringIn.nothing")
                : form.paths.prefix(8).map { ($0 as NSString).lastPathComponent }.joined(separator: "\n")
                    + (form.paths.count > 8 ? str("bringIn.more", ["n": form.paths.count - 8]) : ""), 13, Th.muted)
            CheckBox(str("bringIn.confidential"), isOn: form.confidential) { form.confidential = $0 }
            Txt(str("bringIn.formats"), 12, Th.muted)
        }
    }
}

struct BroughtView: View {
    var results: [Brought]
    var body: some View {
        let added = results.filter(\.added).count
        return Col(8) {
            Txt(str("brought.summary", ["added": added, "notAdded": results.count - added]), 14)
            ForEach(Array(results.prefix(60).enumerated()), id: \.offset) { _, r in
                VStack(alignment: .leading, spacing: 1) {
                    Row(6) {
                        Dot(r.added ? Th.green : r.source > 0 ? Th.muted : Th.amber)
                        Txt((r.path as NSString).lastPathComponent, 13.5).lineLimit(1)
                    }
                    if !r.note.isEmpty { Txt(r.note, 12, Th.muted) }
                }
            }
        }
    }
}

extension AppModel {
    func bringIn() {
        guard available() else { return }
        Task { @MainActor in
            let form = BringForm()
            let box = DialogBox(title: str("bringIn.title"), primary: str("bringIn.primary"), close: str("common.cancel"))
            box.content = AnyView(BringInView(form: form, extensions: core.importExtensions))
            guard await dialogs.show(box), !form.paths.isEmpty else { return }
            let paths = form.paths
            let confidential = form.confidential
            work { [self] in
                let results = try await core.bring(paths, confidential: confidential, reporter)
                did("files")
                let added = results.filter(\.added)
                report(str("bringIn.report", ["added": added.count, "total": results.count]))
                memory.tab = 0
                memory.query = ""
                memory.draftQuery = ""
                memory.mode = "sources"
                memory.picked = nil
                if section == .memory { draw() }
                await showBrought(results)
            }
        }
    }

    /// The Brought in dialog; Read them for facts runs after the current work ends.
    func showBrought(_ results: [Brought]) async {
        let added = results.filter(\.added)
        let canRead = !added.isEmpty && modelExists
        let box = DialogBox(title: str("brought.title"), primary: canRead ? str("brought.readFacts") : str("brought.done"),
                            close: canRead ? str("brought.later") : "")
        box.content = AnyView(BroughtView(results: results))
        guard await dialogs.show(box), canRead else { return }
        // The bring-in work is still the active one; queue the reading right after it.
        Task { @MainActor [self] in
            while working { try? await Task.sleep(nanoseconds: 50_000_000) }
            work { [self] in
                let model = try requireModel()
                _ = try await core.ready(model, reporter)
                var n = 0
                for (i, r) in added.enumerated() {
                    try checkCancelled()
                    report(str("brought.reading", ["i": i + 1, "n": added.count]))
                    if core.article(r.source) != nil { n += try await core.readFacts(r.source, model: model) }
                }
                report(str("brought.result", ["n": n]))
                draw()
            }
        }
    }
}
