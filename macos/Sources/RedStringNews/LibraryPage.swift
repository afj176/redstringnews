// The Library tab grouped by place, the places strip, the look's progress, and the Places page
// (windows/RedString/Places.cs, ui.md 11.9), plus the Recordings setting (Recordings.cs, ui.md 11.3.2).
// Models are used where they are; nothing here copies, moves or writes a model file.
import AppKit
import RedStringUI
import SwiftUI

/// Small text helpers of the Library tab.
enum LibraryText {
    /// The form two paths share when they are the same ignoring case (Mac paths compare so).
    static func key(_ path: String) -> String { path.uppercased() }

    static func same(_ a: String, _ b: String) -> Bool { key(a) == key(b) }

    /// A folder directly in /Volumes: a whole drive.
    static func isVolume(_ path: String) -> Bool {
        let parts = path.split(separator: "/", omittingEmptySubsequences: true)
        return parts.count == 2 && parts[0].caseInsensitiveCompare("Volumes") == .orderedSame
    }

    /// `{n:N0} {word}` with an `s` unless n is 1 (Many).
    static func many(_ n: Int, _ word: String) -> String { "\(Fmt.n0(n)) \(word)\(n == 1 ? "" : "s")" }

    /// The drive a path is on: `/Volumes/{name}`, else `/`.
    static func drive(_ path: String) -> String {
        let parts = path.split(separator: "/", omittingEmptySubsequences: true)
        if parts.count >= 2 && parts[0].caseInsensitiveCompare("Volumes") == .orderedSame { return "/Volumes/" + parts[1] }
        return "/"
    }

    /// The last folder name of a path, or the path.
    static func leaf(_ path: String) -> String {
        let name = (path as NSString).lastPathComponent
        return name.isEmpty ? path : name
    }

    /// The end of a place's path that names it: `.ollama/models`, `huggingface/hub`.
    static func short(_ path: String) -> String {
        let parts = path.split(separator: "/").map(String.init)
        guard let last = parts.last else { return path }
        if parts.count >= 2 && ["models", "hub", "exports", "outputs"].contains(last) { return parts[parts.count - 2] + "/" + last }
        return last
    }

    /// The kind a model is listed under: chat, speech or search by meaning.
    static func kind(_ m: LocalModel) -> String { m.speech ? "speech" : m.embedding ? "embedding" : "chat" }

    static func total(_ ms: [LocalModel]) -> Int64 { ms.reduce(Int64(0)) { $0 + $1.bytes } }

    /// What a group says under the place's name.
    static func note(_ p: ModelPlace) -> String {
        switch p.kind {
        case "Library": return "only these can be deleted from here"
        case "Folder": return "a folder you added"
        case "Imported": return "files you chose one by one"
        case "LMStudio" where p.why == "LM Studio settings": return p.path + ", read from LM Studio's settings"
        default: return p.path
        }
    }
}

// MARK: actions

extension AppModel {
    /// The place a group stands for: chosen files for "", else the planned place, else an added folder.
    func placeOf(_ path: String) -> ModelPlace {
        if path.isEmpty { return ModelPlace(kind: "Imported", path: "", auto: false, why: "chosen", name: "Files you chose") }
        return modelsState.places.first { LibraryText.same($0.path, path) }
            ?? ModelPlace(kind: "Folder", path: path, auto: false, why: "added", name: path)
    }

    /// The models found in a place.
    func modelsIn(_ path: String) -> [LocalModel] {
        modelsState.library.filter { LibraryText.same($0.place, path) }
    }

    /// The drives Red String sweeps by itself: home, then each drive in /Volumes.
    func sweptByItself() -> [String] {
        let added = Set(core.lines("places-drives").map { LibraryText.key(core.normPath($0)) })
        return core.sweepRoots().filter { !added.contains(LibraryText.key($0)) }
    }

    func pickFolder() async -> String? { await Panels.open(extensions: [], folders: true).first }

    /// Removes a path from a setting's lines (ignoring case).
    func dropLine(_ key: String, _ path: String) {
        core.setLines(key, core.lines(key).filter { !LibraryText.same($0, path) })
    }
}

// MARK: Library tab (§11.9.2)

struct LibraryTab: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var live: LiveModel
    @ObservedObject var state: ModelsState
    @State private var filter = ""

    var body: some View {
        let m = app.modelsState
        if m.placesPage {
            PlacesPage(state: m)
        } else if !m.scanned && m.library.isEmpty {
            Card {
                Row(12) { Ring(size: 20); Txt(str("library.looking"), 14) }
            }
        } else {
            content(m)
                .onAppear { filter = m.filter }
        }
    }

    @ViewBuilder
    func content(_ m: ModelsState) -> some View {
        let models = m.library
        let drives = Set(models.map { LibraryText.key(LibraryText.drive($0.path)) }).count
        let places = Set(models.map(\.place).filter { !$0.isEmpty }.map(LibraryText.key)).count + (models.contains { $0.place.isEmpty } ? 1 : 0)
        let summary = models.isEmpty ? "No models on this Mac yet"
            : "\(LibraryText.many(models.count, "model")) on this Mac · \(Fmt.bytes(LibraryText.total(models))) · found in \(LibraryText.many(places, "place")) on \(LibraryText.many(drives, "drive"))"
        let looking = m.lookTask != nil
        Col(14) {
            Split {
                Txt(summary, 14, Th.soft)
            } right: {
                Row(8) {
                    Act("Add a folder or drive", icon: .add) { m.placesPage = true; app.draw() }
                    Act("Look again", icon: .refresh) { app.scanLibrary(true) }
                }
            }
            if !m.scanError.isEmpty { Txt(m.scanError, 13, Th.red) }
            if looking, let now = m.lookNow { LookCard(step: now, started: m.lookStarted) }
            ForEach(slowPlaces(m), id: \.self) { SlowBanner(path: $0) }
            if models.isEmpty && !looking {
                EmptyLibrary()
            } else {
                PlacesStrip(state: m)
                Split {
                    Flow(gap: 6) {
                        ForEach([("all", "All"), ("chat", "Chat"), ("speech", "Speech"), ("embedding", "Search by meaning")], id: \.0) { key, name in
                            let n = key == "all" ? models.count : models.filter { LibraryText.kind($0) == key }.count
                            if n > 0 || key == "all" {
                                Act("\(name) \(n)", primary: m.libraryKind == key) { m.libraryKind = key; app.draw() }
                            }
                        }
                    }
                } right: {
                    Field(text: $filter, placeholder: "Filter by name, publisher or architecture", minWidth: 280, accessibleName: "Filter models")
                        .onChange(of: filter) { _, v in m.filter = v }
                }
                groups(m)
            }
        }
    }

    /// Places or drives reported slow, not skipped and not already given more time.
    func slowPlaces(_ m: ModelsState) -> [String] {
        let patient = Set(m.patient.map(LibraryText.key))
        return m.placeReports.values
            .filter { $0.state == "slow" && !m.skippedSlow.contains(LibraryText.key($0.place.path)) && !patient.contains(LibraryText.key($0.place.path)) }
            .map(\.place.path)
            .sorted { app.core.pathLess($0, $1) }
    }

    @ViewBuilder
    func groups(_ m: ModelsState) -> some View {
        let core = app.core
        let current = [core.setting("model"), core.setting("embedding"), core.setting("speech")]
        let f = filter.trimmingCharacters(in: .whitespaces)
        let shown = m.library.filter { x in
            (m.libraryKind == "all" || LibraryText.kind(x) == m.libraryKind)
                && (f.isEmpty || "\(x.title) \(x.publisher) \(x.architecture) \(x.origin)".range(of: f, options: .caseInsensitive) != nil)
        }
        if shown.isEmpty {
            Txt("No models match.", 14, Th.muted)
        } else {
            let order = m.places.map { LibraryText.key($0.path) }
            let keys = shown.reduce(into: [String]()) { list, x in
                if !list.contains(where: { LibraryText.same($0, x.place) }) { list.append(x.place) }
            }
            let byPlace = keys.sorted { a, b in rank(a, order) < rank(b, order) }
            let first = byPlace.first { k in shown.contains { LibraryText.same($0.place, k) && current.contains($0.path) } } ?? byPlace[0]
            let open = m.openGroups.isEmpty ? Set([LibraryText.key(first)]) : m.openGroups
            Col(14) {
                ForEach(byPlace, id: \.self) { key in
                    PlaceGroup(path: key, rows: shown.filter { LibraryText.same($0.place, key) }, open: !f.isEmpty || open.contains(LibraryText.key(key)),
                               whole: !f.isEmpty || m.wholeGroups.contains(LibraryText.key(key)), current: current)
                }
            }
            .onAppear { if m.openGroups.isEmpty { m.openGroups = open } }
        }
    }

    func rank(_ place: String, _ order: [String]) -> Int {
        if place.isEmpty { return Int.max }
        return order.firstIndex(of: LibraryText.key(place)) ?? Int.max - 1
    }
}

/// One place's models: a closed card, or its rows (3 until Show all).
struct PlaceGroup: View {
    @EnvironmentObject var app: AppModel
    var path: String
    var rows: [LocalModel]
    var open: Bool
    var whole: Bool
    var current: [String]

    var body: some View {
        let m = app.modelsState
        let place = app.placeOf(path)
        let name = place.kind == "Library" ? "Red String downloads" : place.name
        let head = Split {
            Col(2) {
                Head(name, 17)
                Txt("\(LibraryText.many(rows.count, "model")) · \(Fmt.bytes(LibraryText.total(rows))) · \(LibraryText.note(place))", 12.5, Th.muted)
            }
        } right: {
            if place.kind != "Library" && place.kind != "Imported" { Lbl("Used where they are, never copied", Th.muted) }
        }
        if !open {
            Card(14) {
                Split {
                    head
                } right: {
                    Act("Show \(rows.count)") { m.openGroups.insert(LibraryText.key(path)); app.draw() }
                }
            }
        } else {
            let ordered = rows.sorted { a, b in
                let ca = current.contains(a.path), cb = current.contains(b.path)
                if ca != cb { return ca }
                return app.core.pathLess(a.title, b.title)
            }
            Col(8) {
                head
                ForEach(whole ? ordered : Array(ordered.prefix(3))) { x in ModelRow(model: x) }
                if !whole && ordered.count > 3 {
                    Row(8) {
                        Txt("+ \(ordered.count - 3) more", 13, Th.muted)
                        Act("Show all") { m.wholeGroups.insert(LibraryText.key(path)); app.draw() }
                    }
                }
            }
        }
    }
}

// MARK: places strip and look progress

struct PlacesStrip: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: ModelsState

    /// A tile's state line and its colour.
    func tileState(_ p: ModelPlace) -> (String, Color) {
        let m = app.modelsState
        let looking = m.lookTask != nil
        if looking, let now = m.lookNow, LibraryText.same(now.current, p.path) { return ("Reading", Th.amber) }
        guard let r = m.report(p.path) else { return (looking ? "Waiting" : "", Th.muted) }
        switch r.state {
        case "missing": return ("Not connected", Th.red)
        case "slow": return ("Slow", Th.amber)
        default: break
        }
        if r.new > 0 { return ("\(r.new) new", Th.green) }
        return (r.reread ? "" : "Unchanged", Th.muted)
    }

    var body: some View {
        let m = app.modelsState
        let checked: String = {
            if m.lookTask != nil { return "looking now" }
            guard let at = m.lookedAt else { return "" }
            return "checked \(Fmt.ago(Fmt.isoNow(at)).trimmingCharacters(in: .whitespaces))" + (m.lookNew > 0 ? ", \(m.lookNew) new" : ", nothing new")
        }()
        let tiles: [(ModelPlace, [LocalModel], (String, Color))] = m.places.compactMap { p in
            let ms = app.modelsIn(p.path)
            let s = tileState(p)
            // Empty automatic places stay on the Places page; the strip shows where models are.
            if ms.isEmpty && p.auto && !["Reading", "Slow", "Not connected"].contains(s.0) { return nil }
            return (p, ms, s)
        }
        return Col(10) {
            Split {
                Row(8) {
                    Head("Where your models are", 17)
                    Txt(checked.isEmpty ? "" : "· " + checked, 13, Th.muted)
                }
            } right: {
                Act("Manage places") { m.placesPage = true; app.draw() }
            }
            Flow(gap: 10) {
                ForEach(tiles, id: \.0.path) { p, ms, s in
                    let badge = p.kind == "Library" ? "App" : p.auto ? "Auto" : "Folder"
                    let place = p.kind == "Library" ? "Downloaded here" : !p.auto ? "You added it"
                        : "\(LibraryText.drive(p.path)) · \(p.why == "LM Studio settings" ? "from its settings" : LibraryText.short(p.path))"
                    Tile(p.name, action: {
                        m.openGroups = [LibraryText.key(p.path)]
                        app.draw()
                    }) {
                        Col(3) {
                            Split {
                                Txt(p.kind == "Folder" ? LibraryText.leaf(p.path) : p.name, 14, Th.ink).lineLimit(1)
                            } right: {
                                Lbl(badge, Th.muted)
                            }
                            Txt("\(LibraryText.many(ms.count, "model")) · \(Fmt.bytes(LibraryText.total(ms)))", 12.5, Th.soft)
                            Txt(place, 12, Th.muted).lineLimit(1)
                            if !s.0.isEmpty { Lbl(s.0, s.1) }
                        }
                    }
                    .frame(width: 190)
                    .help(p.path)
                }
                Tile("Add a place", action: { m.placesPage = true; app.draw() }) {
                    Col(4) {
                        Glyph(.add, 16, Th.red)
                        Txt("Add a place", 13.5, Th.soft)
                    }
                }
                .frame(width: 150)
            }
        }
    }
}

struct LookCard: View {
    @EnvironmentObject var app: AppModel
    var step: LookStep
    var started: Date

    var body: some View {
        let seconds = Int(Date().timeIntervalSince(started).rounded())
        let where_ = step.current.isEmpty ? "Starting" : step.current
        Card(14) {
            Col(8) {
                Split {
                    Col(4) {
                        Txt("Looking for models · \(step.done) of \(step.total) places done", 14, Th.ink)
                        Txt(where_ + (step.folders > 0 ? " · \(Fmt.n0(step.folders)) folders read" : "") + " · \(seconds) s", 12.5, Th.muted).lineLimit(1)
                    }
                } right: {
                    Act("Stop", icon: .cancel) { app.modelsState.lookCancel?.cancel() }
                }
                if step.total <= 1 && step.done == 0 {
                    ProgressView().progressViewStyle(.linear).tint(Th.red).frame(maxWidth: .infinity)
                } else {
                    ProgressBar(value: Double(step.done) / Double(max(1, step.total)), accessibleName: "Looking for models")
                }
                Txt("You can use the app meanwhile. Models already known show at once; new ones are marked.", 12.5, Th.muted)
            }
        }
    }
}

struct SlowBanner: View {
    @EnvironmentObject var app: AppModel
    var path: String

    var body: some View {
        let m = app.modelsState
        let found = app.modelsIn(path).count
        Col(8) {
            Row(8) {
                Glyph(.lightbulb, 15, Th.amber)
                Head("Slow drive", 17)
            }
            Txt("\(path) answers slowly, so it was paused after 15 seconds. \(LibraryText.many(found, "model")) found there so far \(found == 1 ? "is" : "are") listed.", 13.5, Th.soft)
            Txt("Pointing at the folder that holds the models, not the whole drive, makes it quick.", 12.5, Th.muted)
            Row(8) {
                Act("Keep looking", primary: true) {
                    m.patient.append(path)
                    app.scanLibrary(true)
                    app.draw()
                }
                Act("Choose a folder in it…") {
                    Task { @MainActor in
                        guard let folder = await app.pickFolder() else { return }
                        app.core.setLines("places", app.core.lines("places").filter { !LibraryText.same($0, path) } + [folder])
                        app.dropLine("places-drives", path)
                        m.placeReports[LibraryText.key(path)] = nil
                        app.scanLibrary(false)
                        app.draw()
                    }
                }
                Act("Skip it") { m.skippedSlow.insert(LibraryText.key(path)); app.draw() }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(EdgeInsets(top: 12, leading: 16, bottom: 12, trailing: 16))
        .background(RoundedRectangle(cornerRadius: 8).fill(Color(RGBA(hex: "#241C12") ?? .missing)))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color(RGBA(hex: "#6B4A1E") ?? .missing), lineWidth: 1))
    }
}

// MARK: empty state (§11.9.4)

struct EmptyLibrary: View {
    @EnvironmentObject var app: AppModel

    var body: some View {
        let core = app.core
        let m = app.modelsState
        let home = core.homeFolder
        let known = core.knownPlaces()
        let roots = app.sweptByItself()
        let stores: [(String, String, String)] = [
            ("Ollama", "Ollama", (home as NSString).appendingPathComponent(".ollama/models")),
            ("LMStudio", "LM Studio", (home as NSString).appendingPathComponent(".lmstudio/models")),
            ("HuggingFace", "Hugging Face", (home as NSString).appendingPathComponent(".cache/huggingface/hub")),
            ("Unsloth", "Unsloth", (home as NSString).appendingPathComponent(".unsloth/studio")),
        ]
        MainSide(340) {
            Card(20) {
                Col(12) {
                    Glyph(.chip, 30, Th.red)
                    Head("No models found in the usual places", 21)
                    Txt("Red String looked on \(roots.joined(separator: " and ")) for Ollama, LM Studio, Hugging Face and Unsloth, and in its own downloads. If you keep models somewhere else, add that folder; otherwise download one picked for this Mac.", 14, Th.muted)
                        .fixedSize(horizontal: false, vertical: true)
                    Row(8) {
                        Act("See picks for this Mac", primary: true) { m.tab = 0; app.draw() }
                        Act("Add a folder or drive") { m.placesPage = true; app.draw() }
                        Act("Choose a GGUF file…") { Task { await app.importModel() } }
                    }
                    Col(6) {
                        Lbl("Where it looked · \(Fmt.fixed(m.lookSeconds, 1)) s", Th.muted)
                        ForEach(stores, id: \.0) { kind, name, fallback in
                            let place = known.first { $0.kind == kind }
                            Split {
                                Col(2) {
                                    Txt(name, 13.5, Th.ink)
                                    Txt(place?.path ?? fallback, 12, Th.muted)
                                }
                            } right: {
                                Lbl(place == nil ? "Not installed" : "No GGUF files", Th.muted)
                            }
                        }
                        Split {
                            Col(2) {
                                Txt("Drives", 13.5, Th.ink)
                                Txt("\(roots.joined(separator: ", ")) · 4 levels", 12, Th.muted)
                            }
                        } right: {
                            Lbl("Nothing matching", Th.muted)
                        }
                    }
                }
            }
        } side: {
            Col(12) {
                Card {
                    Col(6) {
                        Head("Already use another app?", 16)
                        Txt("Ollama, LM Studio and Unsloth keep their models in their own folders. If you moved them, Red String reads the new place from the app's settings or OLLAMA_MODELS. If it still missed them, add the folder: the models are used where they are and nothing is copied.", 13, Th.soft)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                Card {
                    Col(6) {
                        Head("Kept on a USB or network drive?", 16)
                        Txt("Those are only searched once you add them, so a sleeping disk never slows Models down. When the drive is unplugged its models are hidden, not forgotten.", 13, Th.soft)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        }
    }
}

// MARK: Places page (§11.9.5)

struct PlacesPage: View {
    @EnvironmentObject var app: AppModel
    @ObservedObject var state: ModelsState
    @State private var draft = ""

    /// Drives in /Volumes the editor can add: removable or network ones, with their names.
    func otherDrives() -> [(path: String, label: String)] {
        let keys: [URLResourceKey] = [.volumeIsInternalKey, .volumeIsLocalKey, .volumeIsRemovableKey, .volumeIsEjectableKey, .volumeLocalizedNameKey]
        let urls = FileManager.default.mountedVolumeURLs(includingResourceValuesForKeys: keys, options: [.skipHiddenVolumes]) ?? []
        let added = Set(app.core.lines("places-drives").map(LibraryText.key))
        return urls.compactMap { url in
            let path = url.path
            guard LibraryText.isVolume(path), !added.contains(LibraryText.key(path)), let v = try? url.resourceValues(forKeys: Set(keys)) else { return nil }
            let network = v.volumeIsLocal == false
            let usb = v.volumeIsRemovable == true || v.volumeIsEjectable == true || v.volumeIsInternal == false
            guard network || usb else { return nil }
            let name = v.volumeLocalizedName ?? ""
            return (path, "\(path) · \(name.isEmpty ? "Drive" : name) (\(network ? "network" : "USB"))")
        }
    }

    var body: some View {
        let core = app.core
        let m = app.modelsState
        let covered = app.sweptByItself()
        let addedPaths = core.lines("places") + core.lines("places-drives")
        let dismissed = Set(core.lines("places-dismissed").map(LibraryText.key))
        let addedKeys = Set(core.lines("places").map(LibraryText.key))
        let suggestions = m.seenFolders.filter { !dismissed.contains(LibraryText.key($0.path)) && !addedKeys.contains(LibraryText.key($0.path)) }
        let hidden = core.lines("places-hidden")
        let back = { m.placesPage = false; app.draw() }
        return MainSide(320) {
            Col(16) {
                Col(6) {
                    Row(6) {
                        Button(action: back) { Txt("Models", 13, Th.red) }.buttonStyle(.plain)
                        Txt("›", 13, Th.muted)
                        Button(action: back) { Txt("Library", 13, Th.red) }.buttonStyle(.plain)
                        Txt("›", 13, Th.muted)
                        Txt("Places", 13, Th.soft)
                    }
                    Head("Where to look for models", 26)
                    Txt("Red String finds Ollama, LM Studio, Hugging Face and Unsloth on every fixed drive by itself. Add any other folder or drive here.", 14, Th.soft)
                }
                Card(18) {
                    Col(10) {
                        Head("Add a folder or a whole drive", 16)
                        Split {
                            Field(text: $draft, placeholder: "A folder, such as /Volumes/Models", minWidth: 320, accessibleName: "Folder to add",
                                  onSubmit: { app.addPlace(draft); draft = "" })
                                .onChange(of: draft) { _, v in m.placeDraft = v }
                        } right: {
                            Row(8) {
                                Act("Choose folder…") {
                                    Task { @MainActor in if let f = await app.pickFolder() { app.addPlace(f) } }
                                }
                                Act("Add", primary: true) { app.addPlace(draft); draft = "" }
                            }
                        }
                        Flow(gap: 8) {
                            Txt("Or a whole drive:", 13, Th.muted)
                            ForEach(otherDrives(), id: \.path) { d in
                                Act(d.label) { app.addPlace(d.path) }
                            }
                            Txt("\(covered.joined(separator: " and ")) \(covered.count == 1 ? "is" : "are") already covered", 12.5, Th.muted)
                        }
                    }
                }
                Col(10) {
                    SectionTitle("Folders you added") { Lbl("Looked through to 6 levels deep", Th.muted) }
                    if addedPaths.isEmpty { Txt("None yet.", 13.5, Th.muted) }
                    ForEach(addedPaths, id: \.self) { path in
                        let full = core.normPath(path)
                        let ms = app.modelsIn(full)
                        let missing = m.report(full)?.state == "missing"
                        let note = missing ? "Drive not connected · models from the last look are hidden until it's back"
                            : "\(LibraryText.many(ms.count, "model")) · \(Fmt.bytes(LibraryText.total(ms)))"
                                + (ms.isEmpty ? "" : " · " + ms.prefix(3).map(\.title).joined(separator: ", "))
                        Card(14) {
                            Split {
                                Col(3) {
                                    Txt(path, 14, Th.ink)
                                    Txt(note, 12.5, missing ? Th.amber : Th.muted).lineLimit(2)
                                }
                            } right: {
                                Act("Remove") {
                                    app.dropLine("places", path)
                                    app.dropLine("places-drives", path)
                                    m.placeReports[LibraryText.key(full)] = nil
                                    app.scanLibrary(false)
                                    app.draw()
                                }
                            }
                        }
                    }
                }
                Col(10) {
                    SectionTitle("Found by itself") {
                        Lbl("Fixed drives \(covered.joined(separator: " and ")) · 4 levels deep, system folders skipped", Th.muted)
                    }
                    ForEach(m.places.filter { $0.auto && $0.kind != "Library" }, id: \.path) { p in
                        FoundPlaceCard(place: p)
                    }
                }
                if !suggestions.isEmpty {
                    Col(10) {
                        SectionTitle("Also seen while looking")
                        ForEach(suggestions, id: \.path) { s in
                            Card(14) {
                                Split {
                                    Txt("\(s.path) has \(LibraryText.many(s.files, "GGUF file")) (\(Fmt.bytes(s.bytes))) that belong to no app", 13.5, Th.soft)
                                } right: {
                                    Row(8) {
                                        Act("Add " + s.path, primary: true) { app.addPlace(s.path) }
                                        Act("Not now") {
                                            core.setLines("places-dismissed", core.lines("places-dismissed") + [s.path])
                                            app.draw()
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !hidden.isEmpty {
                    Card(14) {
                        Col(8) {
                            Txt("Hidden: \(LibraryText.many(hidden.count, "place"))", 13.5, Th.soft)
                            Col(6) {
                                ForEach(hidden, id: \.self) { h in
                                    Split {
                                        Txt(h, 12.5, Th.muted)
                                    } right: {
                                        Act("Show again") {
                                            app.dropLine("places-hidden", h)
                                            app.scanLibrary(false)
                                            app.draw()
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } side: {
            Col(12) {
                Card {
                    Col(8) {
                        Lbl("How looking works", Th.muted)
                        Txt("Each app's own folders first: its default, its environment variable, and the folder its settings name.", 13, Th.soft)
                        Txt("Then a shallow pass over your home folder and every drive in /Volumes for those apps' folders, skipping Library, System, Applications and code folders.", 13, Th.soft)
                        Txt("What it found is remembered. Next time only folders that changed are read again, so opening Models is instant.", 13, Th.soft)
                        Txt("USB and network drives are only searched when you add them.", 13, Th.soft)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                }
                Card {
                    Col(8) {
                        Lbl("Hide vs remove", Th.muted)
                        Txt("Hide stops looking in a found place. Remove forgets a folder you added. Neither touches a file.", 13, Th.soft)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .onAppear { draft = m.placeDraft }
    }
}

/// A place found by itself, with what it found when opened.
struct FoundPlaceCard: View {
    @EnvironmentObject var app: AppModel
    var place: ModelPlace

    var body: some View {
        let m = app.modelsState
        let p = place
        let ms = app.modelsIn(p.path)
        let open = m.openPlaces.contains(LibraryText.key(p.path))
        let why = ["default", "Unsloth Studio", "LM Studio settings", "system"].contains(p.why) || p.why.hasPrefix("found in ") ? "" : " (\(p.why))"
        let how: String = {
            switch p.kind {
            case "Ollama": return "Read from Ollama's manifests; each name points at its weight file in blobs. Nothing is copied or moved."
            case "LMStudio" where p.why == "LM Studio settings": return "The folder named in LM Studio's own settings."
            case "HuggingFace": return "Hugging Face's download cache, read where it is."
            case "Unsloth": return "Unsloth Studio's exports, and unsloth repos in the Hugging Face cache."
            default: return ""
            }
        }()
        return Card(14) {
            Col(8) {
                Split {
                    Col(3) {
                        Txt(p.name, 14.5, Th.ink)
                        Txt(p.path + why, 12.5, Th.muted)
                    }
                } right: {
                    Row(10) {
                        Txt(ms.isEmpty ? "Nothing yet" : "\(LibraryText.many(ms.count, "model")) · \(Fmt.bytes(LibraryText.total(ms)))", 13, Th.soft)
                        IconButton(open ? .chevronUp : .chevronDown, open ? "Hide what it found" : "Show what it found") {
                            let k = LibraryText.key(p.path)
                            if m.openPlaces.contains(k) { m.openPlaces.remove(k) } else { m.openPlaces.insert(k) }
                            app.draw()
                        }
                        Act("Hide") {
                            app.core.setLines("places-hidden", app.core.lines("places-hidden") + [p.path])
                            app.scanLibrary(false)
                            app.draw()
                        }
                    }
                }
                if open {
                    if !ms.isEmpty { Txt(ms.map(\.title).joined(separator: " · "), 13, Th.soft) }
                    if !how.isEmpty { Txt(how, 12.5, Th.muted) }
                }
            }
        }
    }
}

// MARK: model row (§11.9.3)

struct ModelRow: View {
    @EnvironmentObject var app: AppModel
    var model: LocalModel

    var body: some View {
        let core = app.core
        let x = model
        let current = core.setting(x.speech ? "speech" : x.embedding ? "embedding" : "model") == x.path
        let needed = x.speech ? Double(core.speechMemory(x.bytes))
            : core.needed(x.path, bytes: x.bytes, context: core.context, projector: core.fileBytes(ModelsState.projectorSetting(core, x.path)))
        let action = x.speech ? (current ? str("library.turnOff") : "Use for recordings")
            : x.embedding && current ? str("library.turnOff") : current ? str("library.selected") : str("library.use")
        let isNew = app.modelsState.newPaths.contains(LibraryText.key(x.path))
        let content = Split(gap: 16) {
            Col(6) {
                Head(x.title, 17).clamp(2).help(x.path)
                Flow(gap: 6) {
                    if current { Chip(x.speech ? "For recordings" : str("library.chip.inUse"), Th.red, filled: true) }
                    if isNew { Chip("New", Th.green, filled: true) }
                    if x.speech {
                        Chip("Speech · audio.cpp", Th.amber)
                    } else if x.embedding {
                        Chip("Search by meaning", Th.blue)
                    }
                    ForEach([x.speech ? x.family : x.architecture, x.sizeLabel, x.quant].filter { !$0.isEmpty }, id: \.self) { Chip($0) }
                    if x.projector { Chip(str("library.chip.vision"), Th.blue) }
                    if !x.speech, let block = app.updates.support(x.path).block {
                        Chip(block.unsupported ? "Not supported yet" : "Needs newer llama.cpp", block.unsupported ? Th.red : Th.amber)
                    }
                    if !x.readable {
                        Chip(str("library.chip.unreadable"), Th.amber)
                    } else if !x.chatTemplate && !x.embedding && !x.speech {
                        Chip(str("library.chip.noTemplate"), Th.amber)
                    }
                }
                Txt(str("library.origin", ["publisher": x.publisher, "origin": x.origin.isEmpty ? str("library.origin.imported") : x.origin]), 12.5, Th.muted)
            }
        } right: {
            Row(14) {
                VStack(alignment: .trailing, spacing: 5) {
                    Head(Fmt.bytes(x.bytes), 16)
                    FitChip(needed: needed, machine: core.machine, context: core.context)
                }
                .frame(width: 118, alignment: .trailing)
                Act(action) {
                    if x.speech {
                        if current { core.set("speech", "off"); app.draw() } else { app.useForRecordings(x.path) }
                    } else if x.embedding {
                        if current { core.set("embedding", ""); app.draw() } else { app.useEmbedding(x.path, x.title) }
                    } else {
                        app.useModel(x.path)
                    }
                }
                .frame(minWidth: 88)
                .disabled(current && !x.embedding && !x.speech)
                .accessibilityLabel(str("library.use.accessibleName", ["action": action, "title": x.title]))
                DropDown(title: "", icon: .more, items: { menu(x) }, accessibleName: str("library.more.accessibleName", ["title": x.title]), iconOnly: true)
            }
        }
        return Group {
            if current {
                Spine(Th.yarn) { content }
            } else {
                Card { content }
            }
        }
        .onAppear { judge() }
        .onChange(of: x.path + "|" + core.llamaBuild) { _, _ in judge() }
    }

    /// Judges the model in the background, once per build (updates.md 4.3, the Library chip).
    func judge() {
        guard !model.speech, case .unknown = app.updates.support(model.path) else { return }
        app.judgeModel(model.path)
    }

    func menu(_ x: LocalModel) -> [FlyoutItem] {
        var items = [
            FlyoutItem(title: str("library.menu.reveal"), icon: .folderOpen) { app.reveal(x.path) },
            FlyoutItem(title: str("library.menu.copyPath"), icon: .copy) {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(x.path, forType: .string)
                app.report(str("library.pathCopied"))
            },
        ]
        if x.managed {
            items.append(FlyoutItem(title: str("library.menu.delete"), icon: .delete) { Task { await delete(x) } })
        } else if x.place.isEmpty {
            items.append(FlyoutItem(title: str("library.menu.forget"), icon: .cancel) { forget(x) })
        }
        return items
    }

    func delete(_ x: LocalModel) async {
        let core = app.core
        guard await app.confirm(str("library.delete.confirm.title", ["title": x.title]),
                                str("library.delete.confirm.body", ["bytes": Fmt.bytes(x.bytes)]), str("library.delete.confirm.yes")) else { return }
        do {
            if x.path == app.modelPath { core.stopEngine() }
            if core.setting("speech") == x.path { core.stopHearing() }
            try core.deleteModel(x.path)
            if core.setting("model") == x.path { core.set("model", "") }
            if core.setting("embedding") == x.path { core.set("embedding", "") }
            if core.setting("speech") == x.path { core.set("speech", "") }
            app.notify(str("library.deleted.title"), str("library.deleted.body", ["bytes": Fmt.bytes(x.bytes)]))
            app.scanLibrary(false)
            app.draw()
        } catch {
            app.fail(error)
        }
    }

    func forget(_ x: LocalModel) {
        let core = app.core
        if x.path == app.modelPath {
            guard app.available() else { return }
            core.stopEngine()
            core.set("model", "")
        }
        if core.setting("embedding") == x.path { core.set("embedding", "") }
        if core.setting("speech") == x.path { core.stopHearing(); core.set("speech", "") }
        core.setLines("imports", core.lines("imports").filter { $0 != x.path })
        app.scanLibrary(false)
        app.draw()
    }
}

// MARK: Recordings setting (§11.3.2)

struct RecordingsSetting: View {
    @EnvironmentObject var app: AppModel

    var body: some View {
        let core = app.core
        let setting = core.setting("speech")
        let found = core.speechModels()
        let runs = core.audioRuns
        let library = app.modelsState.library
        func whereFrom(_ path: String) -> String {
            guard let m = library.first(where: { LibraryText.same($0.path, path) }) else { return "" }
            return "\(m.origin == "Downloaded" ? "Red String" : m.origin) · \(Fmt.bytes(m.bytes))"
        }
        var options: [(key: String, text: String)] = []
        if runs {
            options.append(("", found.first.map { "Automatic · " + core.speechName($0) } ?? "Automatic · none found"))
            for path in found { options.append((path, "\(core.speechName(path)) · \(whereFrom(path))")) }
            for pick in core.speechPicks where !found.contains(where: { core.speechPickFor($0) == pick }) {
                options.append(("download:" + pick.file, "Download \(pick.name) · \(pick.languages) · \(Fmt.bytes(pick.bytes))"))
            }
        } else {
            options.append(("", "Automatic"))
        }
        options.append(("model", "With the model itself"))
        options.append(("off", "Off"))
        if !setting.isEmpty && !options.contains(where: { $0.key == setting }) {
            options.append((setting, (setting as NSString).lastPathComponent))
        }
        if runs { options.append(("browse", "Choose a speech model file…")) }
        let selected = max(0, options.firstIndex { $0.key == setting } ?? 0)
        let route = core.speechRoute()
        let note: (String, Color) = route.route == "audio.cpp" ? ("Written out by \(core.speechName(route.path)) on audio.cpp", Th.muted)
            : route.route == "model" ? ("The investigation model hears recordings itself", Th.muted)
            : !runs ? ("audio.cpp has no build for this Mac; the model's audio projector is the way", Th.muted)
            : ("Recordings are not written out", Th.amber)
        return VStack(alignment: .leading, spacing: 6) {
            Combo(header: "Recordings", items: options.map(\.text), selected: selected, minWidth: 220, maxWidth: 340,
                  accessibleName: "Recordings",
                  tooltip: "The speech model writes out recordings you bring in, with times marked. It runs beside the investigation model on audio.cpp.") { i in
                guard i >= 0, i < options.count, options[i].key != setting else { return }
                let key = options[i].key
                if key.hasPrefix("download:") {
                    if let pick = core.speechPicks.first(where: { "download:" + $0.file == key }) {
                        app.fetch(core.speechRepo, core.speechWeight(pick), nil, useNow: true)
                    }
                    app.draw()
                    return
                }
                if key == "browse" {
                    Task { @MainActor in
                        guard let file = await Panels.open(extensions: ["gguf"]).first else { app.draw(); return }
                        guard core.isSpeechFile(file) else {
                            app.fail(CoreError.message("That file is not a speech model audio.cpp can run."))
                            app.draw()
                            return
                        }
                        core.setLines("imports", core.lines("imports") + [file])
                        app.scanLibrary(false)
                        choose(file)
                    }
                    return
                }
                choose(key)
            }
            .fixedSize()
            Txt(note.0, 12.5, note.1)
                .frame(maxWidth: 340, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
        }
        .fixedSize()
    }

    /// Choosing (ui.md 11.3.2): busy check; stop the speech server; save; report; redraw.
    func choose(_ key: String) {
        guard app.available() else { app.draw(); return }
        app.core.stopHearing()
        app.core.set("speech", key)
        app.report("Saved.")
        app.draw()
    }
}
