// The Memory page's Packs tab (spec/ui.md §8.14; windows/RedString/PacksTab.cs): what the connection
// finder knows (board.md §4): the packs that come with the app and those imported, the patterns
// learned from editors' rulings and the schemes harvested from the record.
import AppKit
import RedStringUI
import SwiftUI

struct PacksTab: View {
    @EnvironmentObject var app: AppModel

    var body: some View {
        let core = app.core
        let packs = core.packs()
        let shapes = core.learnedShapes()
        let schemes = core.harvestLibrary()
        let follows = core.followsEnforcement()
        let mine = shapes.named + shapes.learned
        return Col(18) {
            Split {
                Txt(str("packs.intro"), 13.5, Th.soft)
            } right: {
                Row(8) {
                    Act(str("packs.import"), icon: .importIcon, primary: true) { Task { await importPack() } }
                }
            }
            Col(10) {
                SectionTitle(str("packs.title")) { Count(packs.count) }
                ForEach(packs) { p in
                    Card(14) {
                        Split {
                            Col(3) {
                                Head(p.name, 16)
                                Lbl(str("packs.meta", ["id": p.id, "version": p.version, "author": p.author]), Th.muted, 11.5)
                                Txt(p.about, 13, Th.soft).clamp(3)
                                Lbl(str("packs.contents", ["patterns": plural("packs.patterns", p.patterns), "breakers": plural("packs.breakers", p.breakers),
                                                           "lenses": plural("packs.lenses", p.lenses), "domains": plural("packs.domains", p.domains)]),
                                    Th.blue, 11.5)
                            }
                        } right: {
                            if p.builtin {
                                Chip(str("packs.builtin"), Th.green)
                            } else {
                                IconButton(.delete, str("packs.remove", ["name": p.name])) {
                                    app.attempt { try core.removePack(p.id) }
                                    app.draw()
                                }
                            }
                        }
                    }
                }
            }
            Col(10) {
                SectionTitle(str("packs.learned.title")) { Count(mine.count) }
                Txt(str("packs.learned.body"), 13, Th.muted)
                ForEach(Array(mine.enumerated()), id: \.offset) { _, p in
                    Card(12) {
                        Col(2) {
                            Txt(p.why, 13.5).clamp(2)
                            Lbl(p.id, Th.muted, 11)
                        }
                    }
                }
                if mine.isEmpty { Txt(str("packs.learned.none"), 13, Th.muted) }
                Row(8) {
                    Act(str("packs.export"), icon: .export) { Task { await exportPack(harvest: false) } }
                        .disabled(shapes.named.isEmpty)
                }
            }
            Col(10) {
                SectionTitle(str("packs.harvest.title")) { Count(schemes.count) }
                Txt(str("packs.harvest.body"), 13, Th.muted)
                ForEach(schemes) { s in
                    Card(12) {
                        Col(3) {
                            Head(s.name, 15)
                            Txt(s.summary, 13, Th.soft).clamp(3)
                            Lbl(plural("packs.harvest.meta", s.count, ["flags": s.flags.prefix(4).joined(separator: ", ")]), Th.amber, 11.5)
                        }
                    }
                }
                if schemes.isEmpty { Txt(str(follows ? "packs.harvest.none.following" : "packs.harvest.none.follow"), 13, Th.muted) }
                Row(8) {
                    if !follows {
                        Act(str("packs.harvest.follow"), icon: .add, primary: schemes.isEmpty) { followEnforcement() }
                    }
                    Act(str("packs.export"), icon: .export) { Task { await exportPack(harvest: true) } }
                        .disabled(schemes.isEmpty)
                }
            }
        }
        // Packs are explained once, the first time the tab is shown (guide.md 3).
        .onAppear { app.tip("packs") }
    }

    /// Follow enforcement news (harvest.md 7.1): the feeds not on the wire yet are added, and named.
    func followEnforcement() {
        app.attempt {
            let n = try app.core.followEnforcement()
            app.did("enforcement")
            app.notify(str("packs.harvest.following.title"),
                       plural("packs.harvest.following.body", n, ["names": app.core.enforcementFeedNames.joined(separator: ", ")]))
        }
        app.draw()
    }

    /// Import a pack…: a folder → desk.ImportPack; a refused pack says why.
    func importPack() async {
        guard let folder = await Panels.open(extensions: [], folders: true).first else { return }
        do {
            let name = try app.core.importPack(folder)
            app.did("pack-import")
            app.notify(str("packs.imported.title"), str("packs.imported.body", ["name": name]))
        } catch {
            app.notify(str("packs.refused.title"), (error as? LocalizedError)?.errorDescription ?? error.localizedDescription, .error)
        }
        app.draw()
    }

    /// Export as a pack…: the pack's id and names, then a folder; the pack is written to `<folder>/<id>`.
    func exportPack(harvest: Bool) async {
        let form = PackForm(harvest: harvest)
        let box = app.dialogBox(str("packs.export.title"), primary: str("packs.export.primary"), content: AnyView(PackFormView(form: form)))
        guard await app.dialogs.show(box) else { return }
        guard let folder = await Panels.open(extensions: [], folders: true).first else { return }
        let id = form.id.trimmingCharacters(in: .whitespacesAndNewlines)
        let target = (folder as NSString).appendingPathComponent(id)
        do {
            let name = try app.core.exportPack(harvest: harvest, folder: target, id: id,
                                               name: form.name.trimmingCharacters(in: .whitespacesAndNewlines),
                                               author: form.author.trimmingCharacters(in: .whitespacesAndNewlines),
                                               about: form.about.trimmingCharacters(in: .whitespacesAndNewlines))
            app.notify(str("packs.written.title"), str("packs.written.body", ["name": name, "path": target]))
            app.did("pack-export")
        } catch {
            app.notify(str("packs.notWritten.title"), (error as? LocalizedError)?.errorDescription ?? error.localizedDescription, .error)
        }
    }
}

/// What the export dialog edits.
@MainActor
final class PackForm: ObservableObject {
    @Published var id: String
    @Published var name: String
    @Published var author = ""
    @Published var about = ""
    init(harvest: Bool) {
        id = str(harvest ? "packs.export.id.harvest" : "packs.export.id.named")
        name = str(harvest ? "packs.export.name.harvest" : "packs.export.name.named")
    }
}

struct PackFormView: View {
    @ObservedObject var form: PackForm
    var body: some View {
        Col(12) {
            Field(header: str("packs.export.id"), text: $form.id, minWidth: 360)
            Field(header: str("packs.export.name"), text: $form.name, minWidth: 360)
            Field(header: str("packs.export.author"), text: $form.author, minWidth: 360)
            Field(header: str("packs.export.about"), text: $form.about, minWidth: 360)
        }
    }
}
