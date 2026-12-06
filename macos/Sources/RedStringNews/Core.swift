// The one place the interface calls into the core (NewsroomKit). Everything the pages need is a
// method here, returning RedStringUI records, and each one calls what the Windows app calls
// (windows/RedString/*.cs) for the same action.
//
// Only this file imports NewsroomKit. Its record types share names with RedStringUI's, so the
// module-level aliases in Aliases.swift make the bare names mean RedStringUI's and NewsroomKit's
// are always spelled `NewsroomKit.X` here. This file must not import SwiftUI (NewsroomKit.Layout).
import Foundation
import NewsroomKit
import RedStringUI
#if os(macOS) && canImport(Vision) && canImport(PDFKit) && canImport(AVFoundation)
import Vision
#endif

enum CoreError: LocalizedError {
    case soon
    case message(String)
    var errorDescription: String? {
        switch self {
        case .soon: return "This part of the newsroom is available soon."
        case .message(let m): return m
        }
    }
}

/// Progress reports from long operations.
typealias Report = @MainActor (String) -> Void

/// The pieces of a long job (ui.md 4.5.3): the activity drawer shows them and stops them.
typealias Pieces = NewsroomKit.Pieces
typealias Piece = NewsroomKit.Piece
typealias Step = NewsroomKit.Step

/// Runs on the main thread, in the order calls were made (unlike separate Tasks).
private func onMain(_ body: @escaping @MainActor () -> Void) {
    DispatchQueue.main.async { MainActor.assumeIsolated { body() } }
}

/// A report callable from any thread: hops to the main actor, keeping the order of lines.
private func anyThread(_ report: @escaping Report) -> @Sendable (String) -> Void {
    { s in onMain { report(s) } }
}

/// Problems collected from any thread (Research.Pictures).
private final class Collected: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [String] = []
    func add(_ s: String) { lock.lock(); items.append(s); lock.unlock() }
    var all: [String] { lock.lock(); defer { lock.unlock() }; return items }
}

/// When the first piece of a streamed reply arrived, from when this was made.
private final class FirstPiece: @unchecked Sendable {
    private let lock = NSLock()
    private let started = DispatchTime.now().uptimeNanoseconds
    private var at: UInt64?
    func mark() { lock.lock(); if at == nil { at = DispatchTime.now().uptimeNanoseconds }; lock.unlock() }
    var milliseconds: Double { lock.lock(); defer { lock.unlock() }; return at.map { Double($0 - started) / 1e6 } ?? 0 }
}

// MARK: records of the model finder (models.md 2.6, ui.md 11.9)

/// A folder that holds models (Stores.cs Place). Kind is the enum name: Ollama, LMStudio,
/// HuggingFace, Unsloth, Library, Folder or Imported.
struct ModelPlace: Hashable {
    var kind: String, path: String, auto: Bool, why: String, name: String
}

/// How reading one place went (PlaceReport). State: ok, slow or missing.
struct PlaceRead: Hashable {
    var place: ModelPlace, state: String, models: Int, new: Int, bytes: Int64, reread: Bool
}

/// Where a look has got to (LookProgress).
struct LookStep: Hashable {
    var current: String, done: Int, total: Int, folders: Int
}

/// A folder of GGUF files that belongs to no app, seen while sweeping a drive.
struct FolderSuggestion: Hashable {
    var path: String, files: Int, bytes: Int64
}

/// A speech model the app offers to download (SpeechPick).
struct SpeechChoice: Hashable {
    var name: String, file: String, bytes: Int64, languages: String
}

/// What a look reports while it runs, on the main thread.
enum LookEvent {
    /// What earlier looks found, shown at once.
    case remembered([LocalModel], [ModelPlace])
    /// The places to read now that the drives are swept, what the sweeps suggested, and the roots that ran out of time.
    case planned([ModelPlace], [FolderSuggestion], [String])
    case progress(LookStep, PlaceRead?)
}

/// Stops a look from another thread.
final class LookCancel: @unchecked Sendable {
    private let lock = NSLock()
    private var stopped = false
    func cancel() { lock.lock(); stopped = true; lock.unlock() }
    var isCancelled: Bool { lock.lock(); defer { lock.unlock() }; return stopped }
}

private func modelPlace(_ p: NewsroomKit.Place) -> ModelPlace {
    ModelPlace(kind: p.kind.rawValue, path: p.path, auto: p.auto, why: p.why, name: p.name)
}

private func placeRead(_ r: NewsroomKit.PlaceReport) -> PlaceRead {
    PlaceRead(place: modelPlace(r.place), state: r.state, models: r.models, new: r.new, bytes: r.bytes, reread: r.reread)
}

private func lookStep(_ p: NewsroomKit.LookProgress) -> LookStep {
    LookStep(current: p.current, done: p.done, total: p.total, folders: p.folders)
}

private func speechChoice(_ p: NewsroomKit.SpeechPick) -> SpeechChoice {
    SpeechChoice(name: p.name, file: p.file, bytes: p.bytes, languages: p.languages)
}

@MainActor
final class Core {
    let root: String
    /// The desk database; nil when it could not be opened (`openError` says why).
    private(set) var desk: NewsroomKit.Desk?
    private(set) var openError = ""
    /// The Source wire's scores, kept in memory (scores.md 1.6; ScoresCore.swift).
    let scoreCache = ScoreCache()
    /// models.Changed: fired when the engine state changes.
    var onEngineChanged: (() -> Void)?
    /// Fired when a thing was done for the first time (guide.md 2.3): the rail's count follows.
    var onGuideChanged: (() -> Void)?
    /// Settings kept in memory when the desk could not be opened.
    private var fallbackSettings: [String: String] = [:]
    /// The chat engine (`models` in DeskWindow.cs): llama-server for the chosen model.
    let engine: NewsroomKit.Models
    /// The speech engine (`hearing` in DeskWindow.cs): audio.cpp for recordings (models.md 1.11).
    let hearing: NewsroomKit.Hearing
    /// Finds the models already on this Mac and remembers them in `models-found.json` (models.md 2.6).
    let finder: NewsroomKit.ModelFinder
    /// The search-by-meaning model (its own llama-server), given to the desk.
    private let embedder: NewsroomKit.LlamaEmbedder
    /// The last library scan, with full headers (for deleting, cautions and trial results).
    private var scanned: [NewsroomKit.LocalModel] = []
    /// Weights seen on Discover and in resolved picks, by "repo|name", for installing them.
    private var hubWeights: [String: NewsroomKit.Weight] = [:]
    /// Advisor.Resolve results by family search term (nil = no trusted download).
    private var resolvedPicks: [String: (repo: String, weight: NewsroomKit.Weight)?] = [:]
    private var sensors: NewsroomKit.Sensors?
    private lazy var processor = NewsroomKit.Devices.cpu()
    private lazy var adapters = NewsroomKit.Devices.adapters()

    init(root: String) {
        self.root = root
        engine = NewsroomKit.Models(root)
        hearing = NewsroomKit.Hearing(root)
        finder = NewsroomKit.ModelFinder((root as NSString).appendingPathComponent("models-found.json"))
        embedder = NewsroomKit.LlamaEmbedder(root: root)
        NewsroomKit.Models.register()
        do {
            desk = try NewsroomKit.Desk(root)
        } catch {
            openError = NewsroomKit.errorMessage(error)
            CrashLog.write("Desk could not open: " + openError)
        }
        desk?.embedder = embedder
        applySecContact()
        engine.changed = { [weak self] in
            onMain { self?.onEngineChanged?() }
        }
        hearing.changed = { [weak self] in
            onMain { self?.onEngineChanged?() }
        }
    }

    /// Research.SecContact = desk.Setting("sec-contact") (at start and when the field changes).
    func applySecContact() {
        NewsroomKit.Research.secContact = setting("sec-contact")
    }

    // MARK: plumbing

    /// The desk for long work; throws the reason it could not be opened.
    private func needDesk() throws -> NewsroomKit.Desk {
        guard let desk else { throw CoreError.message(openError.isEmpty ? CoreError.soon.errorDescription ?? "" : openError) }
        return desk
    }

    /// Reads from the desk; the fallback when there is no desk or the read fails.
    private func read<T>(_ fallback: T, _ body: (NewsroomKit.Desk) throws -> T) -> T {
        guard let desk else { return fallback }
        do { return try body(desk) } catch { return fallback }
    }

    /// Writes to the desk; errors are thrown with their message.
    private func write<T>(_ body: (NewsroomKit.Desk) throws -> T) throws -> T {
        guard let desk else { throw CoreError.message(openError.isEmpty ? CoreError.soon.errorDescription ?? "" : openError) }
        do { return try body(desk) } catch { throw CoreError.message(NewsroomKit.errorMessage(error)) }
    }

    /// A write whose failure only matters to the crash log (the Windows app ignores these too).
    private func quietly(_ body: (NewsroomKit.Desk) throws -> Void) {
        guard let desk else { return }
        do { try body(desk) } catch { CrashLog.write(NewsroomKit.errorMessage(error)) }
    }

    // MARK: conversions

    private func ui(_ a: NewsroomKit.Article) -> Article {
        Article(id: a.id, title: a.title, url: a.url, body: a.body, date: a.date, feed: a.feed, seen: a.seen, links: a.links)
    }
    private func kit(_ a: Article) -> NewsroomKit.Article {
        NewsroomKit.Article(id: a.id, title: a.title, url: a.url, body: a.body, date: a.date, feed: a.feed, seen: a.seen, links: a.links)
    }

    private func ui(_ m: NewsroomKit.CaseMeta) -> CaseMeta {
        var layout: [String: Spot] = [:]
        for k in m.layout.keys { if let s = m.layout[k] { layout[k] = Spot(x: s.x, y: s.y) } }
        return CaseMeta(states: m.states, people: m.people.map { Person(name: $0.name, role: $0.role, legal: $0.legal) }, layout: layout)
    }

    private func kit(_ m: CaseMeta) -> NewsroomKit.CaseMeta {
        var layout = NewsroomKit.Layout()
        for k in m.layout.keys.sorted() { if let s = m.layout[k] { layout[k] = NewsroomKit.Spot(x: s.x, y: s.y) } }
        return NewsroomKit.CaseMeta(states: m.states, people: m.people.map { NewsroomKit.Person(name: $0.name, role: $0.role, legal: $0.legal) },
                                    layout: layout)
    }

    private func ui(_ c: NewsroomKit.CaseFile) -> CaseFile {
        let d = c.draft
        let draft = Draft(title: d.title, summary: d.summary,
                          claims: d.claims.map { Claim(text: $0.text, source: $0.source, quote: $0.quote) },
                          openQuestion: d.openQuestion,
                          subjects: (d.subjects ?? []).map { Subject(name: $0.name, kind: $0.kind, role: $0.role) })
        return CaseFile(id: c.id, draft: draft, status: c.status, notes: c.notes, checks: c.checks, model: c.model, date: c.date, meta: ui(c.meta))
    }

    private func ui(_ f: NewsroomKit.Figure) -> Figure {
        Figure(id: f.id, caseId: f.caseId, name: f.name, kind: f.kind, role: f.role, file: f.file, credit: f.credit,
               license: f.license, page: f.page, origin: f.origin, confirmed: f.confirmed)
    }

    private func ui(_ f: NewsroomKit.Fact) -> Fact {
        Fact(id: f.id, subject: f.subject, subjectName: f.subjectName, subjectKind: f.subjectKind, relation: f.relation, object: f.object,
             objectName: f.objectName, objectKind: f.objectKind, value: f.value, date: f.date, source: f.source, quote: f.quote,
             status: f.status, origin: f.origin, modality: f.modality, said: NewsroomKit.Facts.phrase(f.relation))
    }

    private func ui(_ l: NewsroomKit.Link) -> Link {
        Link(id: l.id, caseId: l.caseId, kind: l.kind, signature: l.signature, title: l.title, detail: l.detail, facts: l.facts,
             score: l.score, status: l.status, created: l.created, pattern: l.pattern, strength: l.strength, confidence: l.confidence,
             support: l.support, against: l.against, reason: l.reason)
    }

    private func ui(_ l: NewsroomKit.Layers.Layer) -> LinkLayer { LinkLayer(id: l.id, name: l.name, string: l.string, text: l.text) }

    private func ui(_ s: NewsroomKit.Stories.Step) -> SettleStep { SettleStep(link: s.link, question: s.question, tool: s.tool, argument: s.argument) }

    private func kit(_ f: LinkFilter) -> NewsroomKit.LinkFilter {
        NewsroomKit.LinkFilter(layer: f.layer, pattern: f.pattern, party: f.party, from: f.from, to: f.to, confidence: f.confidence,
                               weak: f.weak, dismissed: f.dismissed)
    }

    private func ui(_ p: NewsroomKit.PartyRow) -> PartyRow { PartyRow(id: p.id, name: p.name, kind: p.kind, facts: p.facts, sources: p.sources) }

    private func ui(_ b: NewsroomKit.Backup.Contents) -> BackupContents {
        BackupContents(created: b.created, machine: b.machine, files: b.files, bytes: b.bytes, sources: b.sources, facts: b.facts, cases: b.cases)
    }

    private func kit(_ p: Picture) -> NewsroomKit.Picture {
        NewsroomKit.Picture(url: p.url, thumb: p.thumb, title: p.title, credit: p.credit, license: p.license, page: p.page, origin: p.origin)
    }

    private func kit(_ n: Narrow) -> NewsroomKit.Narrow {
        NewsroomKit.Narrow(kind: n.kind, year: n.year, caseId: n.caseId, trusted: n.trusted, confidential: n.confidential)
    }

    private func kit(_ o: ExportOptions) -> NewsroomKit.ExportOptions {
        NewsroomKit.ExportOptions(sourceText: o.sourceText, trustedOnly: o.trustedOnly, confidential: o.confidential)
    }

    // MARK: startup (§3)

    /// Backup.ApplyPending → path of the kept previous data, or "".
    static func applyPendingBackup(root: String) -> String {
        do { return try NewsroomKit.Backup.applyPending(root) } catch {
            CrashLog.write(NewsroomKit.errorMessage(error))
            return ""
        }
    }

    /// Protection.ApplyPending → a note, or "".
    static func applyPendingProtection(root: String) -> String { NewsroomKit.Protection.applyPending(root) }

    func dispose() {
        engine.changed = nil
        hearing.changed = nil
        stopEngine()
        engine.dispose()
        hearing.dispose()
        embedder.dispose()
        desk?.embedder = nil
        desk?.close()
        desk = nil
    }

    // MARK: settings

    func setting(_ name: String, _ fallback: String = "") -> String {
        guard let desk else { return fallbackSettings[name] ?? fallback }
        return (try? desk.setting(name, fallback)) ?? fallback
    }

    func set(_ name: String, _ value: String) {
        guard let desk else { fallbackSettings[name] = value; return }
        quietly { _ in try desk.set(name, value) }
    }

    // MARK: feeds and articles

    func feeds() -> [Feed] {
        read([]) {
            try $0.feeds().map {
                Feed(id: $0.id, url: $0.url, enabled: $0.enabled, status: $0.status, kind: $0.kind, name: $0.name,
                     meta: $0.meta, added: $0.added, seen: $0.seen, fails: $0.fails, since: $0.since, ok: $0.ok, moved: $0.moved)
            }
        }
    }
    func addFeed(_ url: String) throws { try write { try $0.addFeed(url) } }
    func feedEnabled(_ id: Int64, _ on: Bool) { quietly { try $0.feedEnabled(id, on) } }
    func removeFeed(_ id: Int64) { quietly { try $0.removeFeed(id) } }
    func articles() -> [Article] { read([]) { try $0.articles().map(ui) } }
    func article(_ id: Int64) -> Article? { read(nil) { try $0.articleById(id).map(ui) } }
    /// The article, or the "Source no longer on the wire" stand-in.
    func articleOrMissing(_ id: Int64) -> Article {
        article(id) ?? Article(id: id, title: str("cases.missingSource.title"), url: Article.missingURL, body: "", date: "")
    }
    func addArticle(title: String, url: String, body: String, date: String) throws -> Bool {
        try write { try $0.addArticle(title, url, body, date) }
    }
    /// Wire.Refresh → how many articles were added.
    func refreshWire(_ report: @escaping Report) async throws -> Int {
        let n = try await NewsroomKit.Wire.refresh(try needDesk(), progress: anyThread(report))
        await afterRefresh()
        return n
    }
    /// HarvestWire (harvest.md 7.2): after every refresh, when the chosen model's file exists, the
    /// enforcement records waiting on the wire are read for the schemes they describe. It comes
    /// after the refresh has said what it brought in, so what the reading says is what stays on
    /// the status line. Returns how many schemes were kept; the caller shows the toast.
    func harvestWire(_ report: @escaping Report) async throws -> Int {
        guard let desk else { return 0 }
        let model = setting("model")
        var directory: ObjCBool = false
        guard !model.isEmpty, FileManager.default.fileExists(atPath: model, isDirectory: &directory), !directory.boolValue else { return 0 }
        let read = ((try? NewsroomKit.Harvest.waiting(desk)) ?? []).count
        if read == 0 { return 0 }
        do {
            let kept = try await NewsroomKit.Harvest.wire(desk, engine, log: anyThread(report))
            if kept > 0 {
                report("\(kept) scheme\(kept == 1 ? "" : "s") harvested from the public record.")
            } else {
                report("\(read) enforcement record\(read == 1 ? "" : "s") read. None described a new scheme.")
            }
            return kept
        } catch {
            // HttpRequestException, InvalidDataException, JsonException, InvalidOperationException
            // or IOException, and not cancelled: said in the log, and the refresh goes on.
            var readable = error is NewsroomKit.JSONError
            if let e = error as? NewsroomKit.NewsroomError {
                switch e {
                case .http, .invalidData, .invalidOperation, .io: readable = true
                default: break
                }
            }
            guard readable && !Task.isCancelled else { throw error }
            report("Schemes could not be read: " + NewsroomKit.errorMessage(error))
            return 0
        }
    }
    /// Wire.Extract(url) → the page's readable text.
    func extract(_ url: String) async throws -> String { try await NewsroomKit.Wire.extract(url) }
    /// Index.Leads(articles).
    func leads(_ articles: [Article]) -> [Lead] {
        NewsroomKit.Index.leads(articles.map(kit)).map { Lead(anchor: $0.anchor, sources: $0.sources.map(ui), score: $0.score) }
    }
    func searchIndex(_ articles: [Article], _ query: String, _ limit: Int) -> [Article] {
        NewsroomKit.Index.search(articles.map(kit), query, limit).map(ui)
    }
    func nameKey(_ name: String) -> String { NewsroomKit.Desk.nameKey(name) }

    // MARK: cases

    func cases() -> [CaseFile] { read([]) { try $0.cases().map(ui) } }
    func caseFile(_ id: Int64) -> CaseFile? { cases().first { $0.id == id } }
    private func kitCase(_ id: Int64) throws -> NewsroomKit.CaseFile {
        guard let c = try write({ try $0.cases() }).first(where: { $0.id == id }) else { throw CoreError.message("Case \(id) is not on file.") }
        return c
    }
    func saveMeta(_ id: Int64, _ meta: CaseMeta) { quietly { try $0.saveMeta(id, kit(meta)) } }
    func transition(_ id: Int64, _ status: String) throws { try write { try $0.transition(id, status) } }
    func review(_ id: Int64, notes: String, checks: Int) { quietly { try $0.review(id, notes, checks) } }
    func revise(_ id: Int64, title: String, summary: String, question: String, claims: [String]) throws {
        let original = try kitCase(id)
        try write { try $0.revise(original, title, summary, question, claims) }
    }
    func figures(_ caseId: Int64) -> [Figure] { read([]) { try $0.figures(caseId).map(ui) } }
    func addFigure(_ caseId: Int64, name: String, kind: String, role: String) { quietly { try $0.addFigure(caseId, name, kind, role) } }
    func setPicture(_ caseId: Int64, name: String, file: String, picture: Picture?, confirmed: Bool) {
        let source = picture.map(kit)
        quietly { try $0.setPicture(caseId, name, file, source, confirmed) }
    }
    func confirmFigure(_ caseId: Int64, name: String) { quietly { try $0.confirmFigure(caseId, name) } }
    func removeFigure(_ caseId: Int64, name: String) { quietly { try $0.removeFigure(caseId, name) } }
    func exhibits() -> [Exhibit] {
        read([]) { try $0.exhibits().map { Exhibit(id: $0.id, source: $0.source, file: $0.file, description: $0.description, model: $0.model) } }
    }
    func addExhibit(source: Int64, file: String, description: String, model: String) {
        quietly { try $0.exhibit(source, file, description, model) }
    }
    func runs() -> [Run] {
        read([]) { try $0.runs().map { Run(id: $0.id, topic: $0.topic, model: $0.model, state: $0.state, trace: $0.trace, date: $0.date) } }
    }
    /// The sample case's model marker (Sample.Model).
    var sampleModel: String { NewsroomKit.Sample.model }
    func loadSample() throws -> Int64 { try write { try NewsroomKit.Sample.load($0) } }
    func removeSample() { quietly { try NewsroomKit.Sample.remove($0) } }

    /// Links the editor has not dismissed whose ends are both on the board, by card name, with the
    /// colour of their layer and the weight of their confidence (Windows Leads(caseId); board.md §1).
    func boardLeads(_ caseId: Int64) -> [BoardLead] {
        read([]) { desk in
            var onBoard: [Int64: String] = [:]
            let names = try desk.figures(caseId).map(\.name)
                + (try desk.cases().first { $0.id == caseId }?.meta.people.map(\.name) ?? [])
            for name in names {
                if let actor = try desk.known(name), onBoard[actor.id] == nil { onBoard[actor.id] = name }
            }
            let links = try desk.links(caseId)
            let facts = try factMap(desk, links)
            var leads: [BoardLead] = []
            for link in links {
                let mine = link.facts.compactMap { facts[$0] }
                var ends: [Int64] = []
                for f in mine {
                    for p in [f.subject, f.object] where onBoard[p] != nil && !ends.contains(p) { ends.append(p) }
                }
                guard ends.count >= 2, let a = onBoard[ends[0]], let b = onBoard[ends[ends.count - 1]] else { continue }
                let layer = ui(NewsroomKit.Layers.of(mine))
                leads.append(BoardLead(a: a, b: b, title: link.title, color: layer.color(), width: NewsroomKit.Layers.width(link.confidence),
                                       accepted: link.status == "accepted"))
            }
            return leads
        }
    }

    /// The facts of some links by id (desk.FactsByIds of their distinct ids).
    private func factMap(_ desk: NewsroomKit.Desk, _ links: [NewsroomKit.Link]) throws -> [Int64: NewsroomKit.Fact] {
        var ids: [Int64] = []
        var seen = Set<Int64>()
        for l in links {
            for id in l.facts where seen.insert(id).inserted { ids.append(id) }
        }
        var facts: [Int64: NewsroomKit.Fact] = [:]
        for f in try desk.factsByIds(ids) { facts[f.id] = f }
        return facts
    }

    // MARK: investigations

    private func investigator() throws -> NewsroomKit.Investigator { NewsroomKit.Investigator(try needDesk(), engine) }

    /// Investigator.Investigate → the new case.
    func investigate(_ topic: String, model: String, _ report: @escaping Report) async throws -> Int64 {
        try await investigator().investigate(topic, model, progress: anyThread(report))
    }
    /// Investigator.ReadWire(limit) → reports read.
    func readWire(_ limit: Int, model: String, _ report: @escaping Report) async throws -> Int {
        try await investigator().readWire(limit, model, log: anyThread(report))
    }
    /// Investigator.Lookup(tool, name) → the result text.
    func lookup(tool: String, name: String, _ report: @escaping Report) async throws -> String {
        try await investigator().lookup(tool, name, progress: anyThread(report))
    }
    /// Investigator.Connect → new possible connections.
    func connect(_ caseId: Int64, model: String, _ report: @escaping Report) async throws -> Int {
        try await investigator().connect(caseId, model, log: anyThread(report))
    }
    /// Investigator.FollowUp → new possible connections.
    func followUp(_ caseId: Int64, model: String, _ report: @escaping Report) async throws -> Int {
        try await investigator().followUp(caseId, model, log: anyThread(report))
    }
    /// Copilot.Ask on the case's draft. The caller has made the model ready (Cases.cs).
    func copilot(_ caseId: Int64, question: String, model: String) async throws -> String {
        let draft = try kitCase(caseId).draft
        return try await NewsroomKit.Copilot.ask(engine, draft: draft, question: question)
    }
    /// Discovery.Sweep: the daily automatic assignment.
    func sweep(_ report: @escaping Report) async throws {
        try await NewsroomKit.Discovery.sweep(try needDesk(), engine, progress: anyThread(report))
    }

    // MARK: memory

    func holdings() -> Holdings {
        read(Holdings()) { let h = try $0.holdings(); return Holdings(sources: h.sources, passages: h.passages, embedded: h.embedded, facts: h.facts, actors: h.actors) }
    }
    func confidentialCount() -> Int { read(0) { try $0.confidential().count } }
    var canSearchVectors: Bool { desk?.canSearchVectors ?? false }
    func vectorQuery(_ query: String) async throws -> [Float]? {
        guard let desk else { return nil }
        return try await desk.vectors.query(query, progress: { _ in })
    }
    func catchUp(_ report: @escaping Report, limit: Int? = nil) async throws -> Int {
        let desk = try needDesk()
        return try await desk.vectors.catchUp(progress: anyThread(report), limit: limit ?? Int(Int32.max))
    }
    func search(_ query: String, vector: [Float]?, mode: String, narrow: Narrow, limit: Int) -> [Hit] {
        let n = kit(narrow)
        return read([]) {
            try $0.search(query, vector, mode, n, limit).map {
                Hit(kind: $0.kind, id: $0.id, source: $0.source, title: $0.title, text: $0.text, date: $0.date, score: $0.score)
            }
        }
    }
    func articleYears() -> [Int: Int] {
        read([:]) { desk in
            var years: [Int: Int] = [:]
            for a in try desk.articles() { let y = NewsroomKit.SourceKinds.year(a.date); if y > 0 { years[y, default: 0] += 1 } }
            return years
        }
    }
    func factYears() -> [Int: Int] {
        read([:]) { desk in
            var years: [Int: Int] = [:]
            for f in try desk.allFacts() { let y = NewsroomKit.SourceKinds.year(f.date); if y > 0 { years[y, default: 0] += 1 } }
            return years
        }
    }
    func sourceKind(_ article: Int64) -> String {
        read("wire") { desk in try desk.articleById(article).map { NewsroomKit.SourceKinds.of($0) } ?? "wire" }
    }
    func isConfidential(_ article: Int64) -> Bool { read(false) { try $0.isConfidential(article) } }
    func setConfidential(_ article: Int64, _ on: Bool) { quietly { try $0.setConfidential(article, on) } }
    func originOf(_ article: Int64) -> String { read("") { try $0.originOf(article) } }
    func factsFrom(_ sources: [Int64]) -> [Fact] { read([]) { try $0.factsFrom(sources).map(ui) } }
    func fact(_ id: Int64) -> Fact? { read(nil) { try $0.factsByIds([id]).first.map(ui) } }
    func passage(_ id: Int64) -> (article: Int64, number: Int, text: String)? {
        read(nil) { try $0.passagesOf([id]).first.map { ($0.article, $0.number, $0.text) } }
    }
    func casesUsing(_ source: Int64) -> [CaseFile] {
        read([]) { desk in
            let ids = try desk.casesBySource()[source] ?? []
            return try desk.cases().filter { ids.contains($0.id) }.map(ui)
        }
    }
    func snapshots(_ article: Int64) -> [Snapshot] {
        read([]) { try $0.snapshots(article).map { Snapshot(id: $0.id, article: $0.article, taken: $0.taken, sha256: $0.sha256, file: $0.file, archive: $0.archive) } }
    }
    /// Snapshots.Keep(desk, source, Research.Raw) → the kept copy, or nil for a source that is not a web page.
    func keepSnapshot(_ article: Int64) async throws -> Snapshot? {
        let desk = try needDesk()
        guard let a = try desk.articleById(article) else { throw CoreError.message(str("cases.missingSource.title")) }
        return try await NewsroomKit.Snapshots.keep(desk, a, fetch: NewsroomKit.Research.fetch).map {
            Snapshot(id: $0.id, article: $0.article, taken: $0.taken, sha256: $0.sha256, file: $0.file, archive: $0.archive)
        }
    }
    /// Facts.Read with the loaded model → new facts. The caller has made the model ready.
    func readFacts(_ article: Int64, model: String) async throws -> Int {
        let desk = try needDesk()
        guard let a = try desk.articleById(article) else { throw CoreError.message(str("cases.missingSource.title")) }
        return try await NewsroomKit.Facts.read(desk, engine, a, model)
    }
    func forget(_ article: Int64) { quietly { try $0.forget(article) } }
    func judgeFact(_ id: Int64, _ accept: Bool) { quietly { try $0.judgeFact(id, accept) } }
    func editFact(_ id: Int64, relation: String, target: String, kind: String, date: String) throws {
        try write { try $0.editFact(id, relation, target, kind, date) }
    }
    func addEditorFact(source: Int64, subject: String, subjectKind: String, relation: String, object: String,
                       objectKind: String, date: String, quote: String) throws {
        try write { desk in
            guard let a = try desk.articleById(source) else { throw CoreError.message(str("cases.missingSource.title")) }
            _ = try desk.addEditorFact(subject, subjectKind, relation, object, objectKind, date, a, quote.isEmpty ? nil : quote)
        }
    }
    func factDay(_ date: String) -> String { NewsroomKit.Facts.day(date) }
    /// The relations an editor picks from (Facts.Picker): the 30 everyday ones, plus the fact's
    /// own when it is not among them, with how each reads.
    func factRelations(_ current: String = "") -> [(key: String, phrase: String)] {
        NewsroomKit.Facts.picker(current).map { (key: $0.key, phrase: $0.phrase) }
    }
    func resurfaced(_ limit: Int) -> [(CaseFile, Fact)] {
        read([]) { try $0.resurfaced(limit).map { (ui($0.caseFile), ui($0.fact)) } }
    }
    func addCaseSources(_ caseId: Int64, _ sources: [Int64]) -> Int {
        read(0) { desk in
            let before = Set(try desk.caseSources(caseId))
            try desk.addCaseSources(caseId, sources)
            return Set(sources).subtracting(before).count
        }
    }
    /// Sources behind chosen items (sources; passages → article; facts → source; parties → their facts' sources).
    func sourcesOf(_ items: [Chosen]) -> [Int64] {
        read([]) { desk in
            var out: [Int64] = []
            func add(_ id: Int64) { if !out.contains(id) { out.append(id) } }
            for c in items {
                switch c.kind {
                case "source": add(c.id)
                case "passage": for p in try desk.passagesOf([c.id]) { add(p.article) }
                case "fact": for f in try desk.factsByIds([c.id]) { add(f.source) }
                case "party": for f in try desk.factsAbout(c.id) { add(f.source) }
                default: break
                }
            }
            return out
        }
    }

    // MARK: parties

    func party(_ id: Int64) -> PartyRow? { read(nil) { try $0.party(id).map(ui) } }
    func parties(_ text: String, _ limit: Int) -> [PartyRow] { read([]) { try $0.parties(text, limit).map(ui) } }
    func aliases(_ id: Int64) -> [String] { read([]) { try $0.aliases(id) } }
    func partyFacts(_ id: Int64) -> [Fact] { read([]) { try $0.factsAbout(id).map(ui) } }
    func partyCases(_ id: Int64) -> [CaseFile] {
        read([]) { desk in
            let sources = Set(try desk.factsAbout(id).map(\.source))
            let bySource = try desk.casesBySource()
            let ids = Set(sources.flatMap { bySource[$0] ?? [] })
            return try desk.cases().filter { ids.contains($0.id) }.map(ui)
        }
    }
    func partySourceHosts(_ id: Int64) -> [String] {
        read([]) { desk in
            var hosts: [String] = []
            for s in Set(try desk.factsAbout(id).map(\.source)) {
                if let a = try desk.articleById(s), !hosts.contains(a.domain) { hosts.append(a.domain) }
            }
            return hosts
        }
    }
    /// A board picture with the same name key.
    func partyPicture(_ name: String) -> Figure? {
        read(nil) { desk in
            let key = NewsroomKit.Desk.nameKey(name)
            for c in try desk.cases() {
                if let f = try desk.figures(c.id).first(where: { NewsroomKit.Desk.nameKey($0.name) == key && $0.hasPicture }) { return ui(f) }
            }
            return nil
        }
    }
    func split(_ id: Int64, alias: String) throws -> Int64 { try write { try $0.split(id, alias) } }
    func merge(_ id: Int64, _ other: Int64) throws { try write { try $0.merge(id, other) } }

    // MARK: collections and watches

    func collections() -> [Collection] {
        read([]) { try $0.collections().map { Collection(id: $0.id, name: $0.name, count: $0.count, created: $0.created) } }
    }
    func createCollection(_ name: String) throws -> Int64 { try write { try $0.addCollection(name) } }
    func renameCollection(_ id: Int64, _ name: String) { quietly { try $0.renameCollection(id, name) } }
    func deleteCollection(_ id: Int64) { quietly { try $0.deleteCollection(id) } }
    func items(_ id: Int64) -> [Kept] {
        read([]) { try $0.items(id).map { Kept(id: $0.id, collection: $0.collection, kind: $0.kind, ref: $0.ref, note: $0.note, position: $0.position) } }
    }
    func addToCollection(_ id: Int64, _ items: [Chosen]) -> Int {
        read(0) { try $0.addToCollection(id, items.map { (kind: $0.kind, ref: $0.id) }) }
    }
    func noteItem(_ id: Int64, _ note: String) { quietly { try $0.noteItem(id, note) } }
    func moveItem(_ id: Int64, by: Int) { quietly { try $0.moveItem(id, by) } }
    func removeItem(_ id: Int64) { quietly { try $0.removeItem(id) } }
    func caseLinks(_ caseId: Int64) -> [Link] { read([]) { try $0.links(caseId).map(ui) } }
    func link(_ id: Int64) -> Link? { read(nil) { try $0.linkById(id).map(ui) } }
    func caseSources(_ caseId: Int64) -> [Int64] { read([]) { try $0.caseSources(caseId) } }
    func watches() -> [Watch] {
        read([]) { desk in
            try desk.watches().map { Watch(id: $0.id, query: $0.query, seen: $0.seen, created: $0.created, fresh: (try? desk.fresh($0)) ?? 0) }
        }
    }
    func addWatch(_ query: String) { quietly { try $0.addWatch(query) } }
    func seenWatch(_ id: Int64) { quietly { try $0.seenWatch(id) } }
    func dropWatch(_ id: Int64) { quietly { try $0.dropWatch(id) } }

    // MARK: exports

    private func things(_ items: [Chosen], _ notes: [Chosen: String]) -> [(kind: String, ref: Int64, note: String)] {
        items.map { (kind: $0.kind, ref: $0.id, note: notes[$0] ?? "") }
    }

    func exportCounts(title: String, items: [Chosen], notes: [Chosen: String] = [:], options: ExportOptions) -> ExportCounts {
        let t = things(items, notes), o = kit(options)
        return read(ExportCounts()) { desk in
            let b = try NewsroomKit.Exports.gather(desk, title, t, o)
            return ExportCounts(facts: b.facts.count, sources: b.sources.count, parties: b.parties.count, leftOut: b.leftOut)
        }
    }

    /// Whether anything at all would be exported (facts, sources, parties or links).
    func exportHasContent(title: String, items: [Chosen], notes: [Chosen: String] = [:], options: ExportOptions) -> Bool {
        let t = things(items, notes), o = kit(options)
        return read(false) { desk in
            let b = try NewsroomKit.Exports.gather(desk, title, t, o)
            return b.facts.count + b.sources.count + b.parties.count + b.links.count > 0
        }
    }

    func exportPreview(title: String, items: [Chosen], notes: [Chosen: String] = [:], options: ExportOptions, format: ExportFormat) throws -> String {
        let t = things(items, notes), o = kit(options)
        return try write { desk in
            let b = try NewsroomKit.Exports.gather(desk, title, t, o)
            switch format {
            case .facts: return NewsroomKit.Exports.factsCsv(b)
            case .timeline: return NewsroomKit.Exports.timelineCsv(b)
            case .citations: return try NewsroomKit.Exports.citations(desk, b)
            case .json: return try NewsroomKit.Exports.json(desk, b)
            case .graph: return try NewsroomKit.Exports.graphMl(b)
            case .pack, .dossier: return try NewsroomKit.Exports.dossier(desk, b)
            }
        }
    }

    func exportWrite(title: String, items: [Chosen], notes: [Chosen: String] = [:], options: ExportOptions, format: ExportFormat, path: String) async throws {
        let desk = try needDesk()
        let t = things(items, notes), o = kit(options), key = format.rawValue
        try await Task.detached {
            let b = try NewsroomKit.Exports.gather(desk, title, t, o)
            try NewsroomKit.Exports.write(desk, b, key, path, o)
        }.value
    }

    // MARK: safekeeping

    func backupCreate(_ path: String, _ report: @escaping Report) async throws -> BackupContents {
        let desk = try needDesk()
        let progress = anyThread(report)
        let about = try await Task.detached { try NewsroomKit.Backup.create(desk, path, progress: progress) }.value
        return ui(about)
    }
    func backupInspect(_ path: String) throws -> BackupContents {
        do { return ui(try NewsroomKit.Backup.inspect(path)) } catch { throw CoreError.message(NewsroomKit.errorMessage(error)) }
    }
    func backupStage(_ path: String) throws {
        do { try NewsroomKit.Backup.stage(root, path) } catch { throw CoreError.message(NewsroomKit.errorMessage(error)) }
    }
    func backupUnstage() { NewsroomKit.Backup.unstage(root) }
    var backupStaged: Bool { NewsroomKit.Backup.staged(root) }
    var encrypted: Bool { NewsroomKit.Protection.encrypted(root) }
    /// "encrypt", "decrypt" or "" when nothing is pending.
    var encryptionPending: String { NewsroomKit.Protection.pending(root) }
    func requestEncryption(_ on: Bool) throws {
        do { try NewsroomKit.Protection.request(root, on) } catch { throw CoreError.message(NewsroomKit.errorMessage(error)) }
    }
    func cancelEncryption() { NewsroomKit.Protection.cancel(root) }

    // MARK: imports

    /// Imports.Supported, without the dots (for the open panel).
    var importExtensions: [String] { NewsroomKit.Imports.supported.map { String($0.dropFirst()) } }
    func bring(_ paths: [String], confidential: Bool, _ report: @escaping Report) async throws -> [Brought] {
        let desk = try needDesk()
        let readers = macReaders(desk)
        let results = try await NewsroomKit.Imports.bring(desk, paths, confidential: confidential, readers: readers, progress: anyThread(report))
        return results.map { Brought(path: $0.path, source: $0.source, note: $0.note, added: $0.added) }
    }

    /// The readers WindowsReaders.For(models, hearing, model, speech) gives on Windows: the system's
    /// text recognition for pictures and scanned pages, and audio.cpp or the loaded model for
    /// recordings (data.md 14.5).
    private func macReaders(_ desk: NewsroomKit.Desk) -> NewsroomKit.Readers {
        #if os(macOS) && canImport(Vision) && canImport(PDFKit) && canImport(AVFoundation)
        var readers = NewsroomKit.ModelReaders.readers(engine, hearing: hearing, model: { (try? desk.setting("model")) ?? "" },
                                                       setting: { (try? desk.setting("speech")) ?? "" })
        let missing = str("readers.ocrMissing")
        // No recognition languages means macOS has no text recognition to offer (the Windows
        // app's "text recognition is not installed").
        @Sendable func recognition() throws {
            if (try? VNRecognizeTextRequest().supportedRecognitionLanguages())?.isEmpty ?? true { throw CoreError.message(missing) }
        }
        if let picture = readers.picture {
            readers.picture = { path in
                try recognition()
                return try await picture(path)
            }
        }
        if let page = readers.pdfPage {
            readers.pdfPage = { path, index in
                try recognition()
                return try await page(path, index)
            }
        }
        return readers
        #else
        return NewsroomKit.Readers.none
        #endif
    }

    // MARK: connections

    func totalFacts() -> Int { holdings().facts }
    func followUps(_ caseId: Int64) -> [FollowUp] {
        read([]) {
            try $0.followUps(caseId).map {
                FollowUp(id: $0.id, caseId: $0.caseId, link: $0.link, question: $0.question, tool: $0.tool, argument: $0.argument,
                         status: $0.status, result: $0.result)
            }
        }
    }
    func caseFacts(_ caseId: Int64) -> [Fact] { read([]) { try $0.factsFrom(try $0.caseSources(caseId)).map(ui) } }
    /// desk.JudgeLink(id, status, reason): a dismissal carries the editor's reason key.
    func judgeLink(_ id: Int64, _ status: String, reason: String = "") { quietly { try $0.judgeLink(id, status, reason) } }
    func dropFollowUp(_ id: Int64) { quietly { try $0.dropFollowUp(id) } }
    func addFollowUp(_ caseId: Int64, link: Int64 = 0, question: String, tool: String, argument: String) {
        quietly { try $0.addFollowUp(caseId, link, question, tool, argument) }
    }

    // MARK: the board's views (board.md; Views.swift)

    /// The layers strings are drawn in, in design/layers.json order.
    var layers: [LinkLayer] { NewsroomKit.Layers.all.map(ui) }

    /// The Connections tab's links (Connections.cs): desk.AllLinks with their facts, those
    /// `filter.Apply` keeps, and per link its layer (Layers.Of) and Stories.Settle steps.
    func linkBoard(_ caseId: Int64, _ filter: LinkFilter) -> LinkBoard {
        read(LinkBoard()) { desk in
            let all = try desk.allLinks(caseId)
            let facts = try factMap(desk, all)
            let shown = kit(filter).apply(all, facts)
            var layers: [Int64: LinkLayer] = [:]
            var settle: [Int64: [SettleStep]] = [:]
            for l in all {
                let mine = l.facts.compactMap { facts[$0] }
                layers[l.id] = ui(NewsroomKit.Layers.of(mine))
                settle[l.id] = NewsroomKit.Stories.settle(l, mine).map(ui)
            }
            var shownFacts: [Int64: Fact] = [:]
            for (id, f) in facts { shownFacts[id] = ui(f) }
            return LinkBoard(all: all.map(ui), shown: shown.map(ui), facts: shownFacts, layers: layers, settle: settle)
        }
    }

    /// desk.FactsByIds.
    func facts(_ ids: [Int64]) -> [Fact] { read([]) { try $0.factsByIds(ids).map(ui) } }

    /// desk.WhyNotConnected(case, a, b): the nearest chains between two parties and what stopped each.
    func whyNot(_ caseId: Int64, _ a: Int64, _ b: Int64) throws -> [WhyPath] {
        try write { try $0.whyNotConnected(caseId, a, b).map { WhyPath(facts: $0.facts, confidence: $0.confidence, lines: $0.lines) } }
    }

    /// Breakers.Reasons in order: the editor's reasons for dismissing a link.
    var dismissReasons: [(key: String, text: String)] { NewsroomKit.Breakers.reasonList }
    /// The text of a dismissal reason key, or nil when it is not a known one.
    func dismissReason(_ key: String) -> String? { NewsroomKit.Breakers.reason(key) }

    // MARK: hypotheses (stories.md)

    /// desk.Hypotheses(case), each with its brief (Stories.Brief with its sources' titles) and
    /// whether it is watched and doubted.
    func hypotheses(_ caseId: Int64) -> [Hypothesis] {
        read([]) { desk in
            try desk.hypotheses(caseId).map { h in
                var titles: [Int64: String] = [:]
                for f in h.timeline where titles[f.source] == nil {
                    titles[f.source] = try desk.articleById(f.source)?.title ?? str("cases.missingSource.title")
                }
                return Hypothesis(
                    key: h.key, account: h.account, score: h.score, scoreText: NewsroomKit.WhyNot.fixed3(h.score),
                    cast: h.cast.map { Hypothesis.Member(party: $0.party, name: $0.name, kind: $0.kind, links: $0.links) },
                    links: h.links.count, timeline: h.timeline.map(ui),
                    money: h.money, motive: h.motive, means: h.means, opportunity: h.opportunity, innocent: h.innocent, rival: h.rival,
                    matrix: h.matrix.map { Hypothesis.Row(fact: $0.fact, guilty: $0.guilty, innocent: $0.innocent, rival: $0.rival) },
                    settle: h.settle.map(ui), brief: NewsroomKit.Stories.brief(h, titles),
                    watched: try desk.watched(caseId, h.key), doubted: try desk.doubted(caseId, h.key))
            }
        }
    }
    /// WatchHypothesis / UnwatchHypothesis.
    func watchHypothesis(_ caseId: Int64, _ key: String, _ on: Bool) {
        quietly { desk in
            if on { try desk.watchHypothesis(caseId, key) } else { try desk.unwatchHypothesis(caseId, key) }
        }
    }
    /// desk.AddSettle(case, key) → follow-ups added.
    func addSettle(_ caseId: Int64, _ key: String) throws -> Int { try write { try $0.addSettle(caseId, key) } }
    /// desk.Doubt(case, models) → follow-ups added. The caller has made the model ready.
    func doubt(_ caseId: Int64) async throws -> Int {
        let desk = try needDesk()
        return try await desk.doubt(caseId, engine)
    }

    // MARK: packs (packs.md; board.md §4)

    /// desk.AllPacks: the packs that come with the app, then those imported.
    func packs() -> [PackInfo] {
        let builtin = Set(NewsroomKit.Packs.builtin.map(\.id))
        return read([]) {
            try $0.allPacks().map { p in
                PackInfo(id: p.id, name: p.name, version: p.version, author: p.author, about: p.about,
                         patterns: p.sets.reduce(0) { $0 + $1.patterns.count }, breakers: p.breakers.count, lenses: p.lenses.count,
                         domains: p.domains.count, builtin: builtin.contains(p.id))
            }
        }
    }
    /// desk.ImportPack(folder) → the pack's name.
    func importPack(_ folder: String) throws -> String { try write { try $0.importPack(folder).name } }
    func removePack(_ id: String) throws { try write { try $0.removePack(id) } }
    /// desk.ExportPack (the named patterns) or desk.ExportHarvest into `folder` → the pack's name.
    func exportPack(harvest: Bool, folder: String, id: String, name: String, author: String, about: String) throws -> String {
        try write { desk in
            if harvest { return try desk.exportHarvest(folder, id, name, author, about).name }
            return try desk.exportPack(folder, id, name, author, about).name
        }
    }
    /// desk.FollowsEnforcement: every feed of enforcement news is on the wire (harvest.md 7.1).
    func followsEnforcement() -> Bool { read(false) { try $0.followsEnforcement() } }
    /// desk.FollowEnforcement → how many feeds were added.
    func followEnforcement() throws -> Int { try write { try $0.followEnforcement() } }
    /// The names of Harvest.Feeds, in order.
    var enforcementFeedNames: [String] { NewsroomKit.Harvest.feeds.map(\.name) }
    /// Learned.Origin(pattern, desk.AllPacks()) for each pattern: where a link's pattern came from (learn.md 2.1).
    func linkOrigins(_ patterns: [String]) -> [String: String] {
        read([:]) { desk in
            let packs = try desk.allPacks()
            var origins: [String: String] = [:]
            for p in patterns where origins[p] == nil { origins[p] = NewsroomKit.Learned.origin(p, packs) }
            return origins
        }
    }
    /// desk.LearnedPatterns().Count.
    func learnedCount() -> Int { read(0) { try $0.learnedPatterns().count } }
    /// desk.NamedPatterns and desk.LearnedPatterns, each by id and why.
    func learnedShapes() -> (named: [LearnedShape], learned: [LearnedShape]) {
        func shape(_ p: NewsroomKit.JSONValue) -> LearnedShape { LearnedShape(id: p["id"]?.text ?? "", why: p["why"]?.text ?? "") }
        return (read([]) { try $0.namedPatterns().map(shape) }, read([]) { try $0.learnedPatterns().map(shape) })
    }
    /// desk.HarvestLibrary.
    func harvestLibrary() -> [SchemeInfo] {
        read([]) { try $0.harvestLibrary().map { SchemeInfo(id: $0.id, name: $0.first.name, summary: $0.first.summary, count: $0.count, flags: $0.flags) } }
    }

    // MARK: pictures and exhibits

    private func ui(_ p: NewsroomKit.Picture) -> Picture {
        Picture(title: p.title, url: p.url, thumb: p.thumb, page: p.page, credit: p.credit, license: p.license, origin: p.origin)
    }

    /// Research.Pictures(query, kind, context) with the problems it met along the way.
    func pictures(query: String, kind: String, context: String) async throws -> (found: [Picture], problems: [String]) {
        let problems = Collected()
        let found = try await NewsroomKit.Research.pictures(query, kind, context, problem: { problems.add($0) })
        return (found.map(ui), problems.all)
    }
    /// Research.LeadImage(source): the publisher's own picture for a page.
    func leadImage(_ article: Article) async throws -> Picture? {
        try await NewsroomKit.Research.leadImage(kit(article)).map(ui)
    }
    /// Research.Download(picture, root) → the saved file under media/.
    func downloadPicture(_ p: Picture) async throws -> String {
        try await NewsroomKit.Research.download(kit(p), root)
    }

    /// Copies a file into media/ named by its SHA-256 (upper-case hex) and extension, via a .part file.
    private func intoMedia(_ path: String, ext: String) throws -> String {
        let fm = FileManager.default
        let folder = (root as NSString).appendingPathComponent("media")
        try fm.createDirectory(atPath: folder, withIntermediateDirectories: true)
        let temp = (folder as NSString).appendingPathComponent(UUID().uuidString + ".part")
        defer { try? fm.removeItem(atPath: temp) }
        try fm.copyItem(atPath: path, toPath: temp)
        let hash = try NewsroomKit.SHA256Hasher.hash(file: temp).map { String(format: "%02X", $0) }.joined()
        let dest = (folder as NSString).appendingPathComponent(hash + ext)
        if !fm.fileExists(atPath: dest) { try fm.moveItem(atPath: temp, toPath: dest) }
        return dest
    }

    /// A picture file the editor chose: sniffed, then saved as media/{sha256}{ext}.
    func savePictureFile(_ path: String) throws -> String {
        let bytes = [UInt8]((try? Data(contentsOf: URL(fileURLWithPath: path))) ?? Data())
        guard let ext = NewsroomKit.Research.sniff(bytes) else { throw CoreError.message(str("subject.notAPicture")) }
        do { return try intoMedia(path, ext: ext) } catch { throw CoreError.message(NewsroomKit.errorMessage(error)) }
    }

    /// An exhibit file: copied to media/ by SHA-256.
    func attach(_ path: String) throws -> String {
        let ext = "." + (path as NSString).pathExtension.lowercased()
        do { return try intoMedia(path, ext: ext) } catch { throw CoreError.message(NewsroomKit.errorMessage(error)) }
    }
    /// Exhibits.cs Analyze: loads the model, asks it to describe the media and saves the
    /// observation with the model's file name. `bytes` is the WAV itself or a preview picture.
    func analyze(_ exhibit: Exhibit, mediaType: String, bytes: [UInt8], model: String, _ report: @escaping Report) async throws {
        let desk = try needDesk()
        try await engine.ready(model, progress: anyThread(report))
        let description = try await engine.describe(mediaType, bytes)
        try desk.exhibit(exhibit.source, exhibit.file, description, (model as NSString).lastPathComponent)
    }

    // MARK: models

    var engineState: EngineState {
        switch engine.state {
        case .idle: return .stopped
        case .loading: return .loading
        case .ready: return .ready
        }
    }
    /// models.Backend: `metal`, or `cpu` on an Intel Mac or when the runtime cannot use the graphics chip.
    var backend: String { engine.backend }
    /// Machine.Current with what the runtime needs (Library.cs inference line, Hardware.Judge).
    var machine: MachineInfo {
        let m = NewsroomKit.Machine.current
        let download = (try? NewsroomKit.Models.runtimeBytes) ?? 0
        return MachineInfo(backend: engine.backend, gpus: m.gpus.map { Gpu(name: $0.name, memory: $0.memory, integrated: $0.integrated) },
                           ram: m.ram, sharedMemory: m.sharedMemory, runtimeBuild: NewsroomKit.Models.runtimeBuild,
                           runtimeInstalled: engine.runtimeInstalled, runtimeDownloadMB: Int(download / 1_000_000))
    }
    /// Whether the Recommended tab sizes picks from graphics memory (Advisor.UsesGpu; on a Mac the
    /// Metal chip counts although its memory is shared, decisions.md "Model advice on Apple Silicon").
    var advisorGpu: Bool { NewsroomKit.Advisor.usesGpu(NewsroomKit.Machine.current, backend: engine.backend) }
    /// Models.GpuProblem: why the graphics chip is not in use, or "".
    var gpuProblem: String { NewsroomKit.Models.gpuProblem }
    var context: Int {
        get { engine.context }
        set { engine.context = newValue }
    }
    var gpuLayers: Int? {
        get { engine.gpuLayers }
        set { engine.gpuLayers = newValue }
    }
    var projector: String {
        get { engine.projector }
        set { engine.projector = newValue }
    }

    private func ui(_ m: NewsroomKit.LocalModel) -> LocalModel {
        let info = m.info
        return LocalModel(path: m.path, title: m.title, publisher: m.publisher, origin: m.origin, architecture: info?.architecture ?? "",
                          sizeLabel: info?.sizeLabel ?? "", quant: m.quant, bytes: m.bytes, maxContext: info?.contextLength ?? 0,
                          chatTemplate: info?.hasChatTemplate ?? false, embedding: m.isEmbedding, readable: info != nil,
                          projector: !m.projectors.isEmpty, managed: m.managed, kvBytesPerToken: Double(info?.kvBytes(1) ?? 0),
                          speech: m.isSpeech, family: info?.family ?? "", place: m.place)
    }

    // MARK: finding models (models.md 2.6, ui.md 11.9.1)

    /// A setting's lines, trimmed, without empty ones.
    func lines(_ key: String) -> [String] {
        setting(key).split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    /// Saves lines without repeats (ignoring case).
    func setLines(_ key: String, _ lines: [String]) {
        set(key, NewsroomKit.PathOrder.distinct(lines).joined(separator: "\n"))
    }

    /// The files the finder reads one by one: `imports` plus the chosen model, embedding and speech model.
    func modelImports() -> [String] {
        (lines("imports") + [setting("model"), setting("embedding"), setting("speech")])
            .filter { !$0.isEmpty && $0 != "off" && $0 != "model" }
    }

    /// The models of the last look, kept with full headers, as the interface lists them.
    func adopt(_ found: [NewsroomKit.LocalModel]) -> [LocalModel] {
        scanned = found
        return found.map(ui)
    }

    /// Models.Name(path): its store's name (Ollama's `qwen3:14b`), else the file name.
    func modelName(_ path: String) -> String { NewsroomKit.Models.name(path) }

    // MARK: recordings (Recordings.cs, models.md 1.11 and 2.7)

    /// Whether audio.cpp has a build for this Mac.
    var audioRuns: Bool { NewsroomKit.AudioRuntimes.current != nil }

    /// Speech models found in the last look, in the order Automatic tries them.
    func speechModels() -> [String] { NewsroomKit.Speech.rank(NewsroomKit.Models.speechModels()) }

    /// Speech.Name: the pick's name, else the store's.
    func speechName(_ path: String) -> String { NewsroomKit.Speech.name(path) }

    /// How recordings are read right now (Speech.Choose).
    func speechRoute() -> (route: String, path: String) {
        let model = setting("model")
        var directory: ObjCBool = false
        let exists = !model.isEmpty && FileManager.default.fileExists(atPath: model, isDirectory: &directory) && !directory.boolValue
        return NewsroomKit.Speech.choose(setting("speech"), NewsroomKit.Models.speechModels(), runtimeAvailable: audioRuns,
                                         hearing: exists && !engine.projector.isEmpty)
    }

    /// Memory the speech model takes while a recording is written out, or 0.
    func recordingsMemory() -> Int64 {
        let r = speechRoute()
        guard r.route == "audio.cpp" else { return 0 }
        let bytes = fileBytes(r.path)
        return bytes > 0 ? NewsroomKit.Speech.memory(bytes) : 0
    }

    /// A short name for chips: the first word of the speech model's name.
    func shortSpeech(_ path: String) -> String {
        String(speechName(path).split(whereSeparator: { $0 == " " || $0 == "-" }).first ?? "")
    }

    /// The runtime line's speech part: which audio.cpp build runs recordings.
    func recordingsRuntime() -> String {
        guard speechRoute().route == "audio.cpp", let build = NewsroomKit.AudioRuntimes.current else { return "" }
        return " · recordings on audio.cpp \(NewsroomKit.AudioRuntimes.active) with \(NewsroomKit.AudioRuntimes.label(build))"
            + (hearing.runtimeInstalled ? "" : " · \(Fmt.n0(Int(build.bytes / 1_000_000))) MB download on first recording")
    }

    /// Whether a file's header says it is a speech model audio.cpp can run.
    func isSpeechFile(_ path: String) -> Bool { NewsroomKit.Gguf.read(path)?.isSpeech == true }

    /// The audio.cpp console's recent output.
    func hearingConsole() -> [String] { hearing.console() }

    /// Stops the speech server.
    func stopHearing() { hearing.stop() }

    /// The repository speech models download from (Speech.Repo).
    var speechRepo: String { NewsroomKit.Speech.repo }

    /// The speech picks (Speech.Picks), in order.
    var speechPicks: [SpeechChoice] { NewsroomKit.Speech.picks.map(speechChoice) }

    /// The pick a file is, by its file name (Speech.PickFor).
    func speechPickFor(_ path: String) -> SpeechChoice? { NewsroomKit.Speech.pickFor(path).map(speechChoice) }

    /// A speech pick as a download (registered so `install` finds it).
    func speechWeight(_ pick: SpeechChoice) -> Weight {
        let w = (NewsroomKit.Speech.picks.first { $0.file == pick.file } ?? NewsroomKit.Speech.parakeet).weight
        hubWeights[NewsroomKit.Speech.repo + "|" + w.name] = w
        return Weight(name: w.name, quant: w.quant, bytes: w.bytes, parts: w.parts.count)
    }

    /// The speech pick a Recommended tier pairs with its chat model (Speech.Pair), and whether it is Qwen3-ASR.
    func speechPair(_ tier: String) -> (pick: SpeechChoice, multilingual: Bool) {
        let p = NewsroomKit.Speech.pair(tier, advisorGpu ? NewsroomKit.Machine.current.gpuMemory : 0)
        return (speechChoice(p), p == NewsroomKit.Speech.qwen3Asr)
    }

    /// Speech.Memory(bytes): what a speech model takes while transcribing.
    func speechMemory(_ bytes: Int64) -> Int64 { NewsroomKit.Speech.memory(bytes) }

    // MARK: finding models: the look (Places.cs ScanLibrary)

    /// Stores.Known for this Mac (no system Ollama folders).
    func knownPlaces() -> [ModelPlace] {
        let env = ProcessInfo.processInfo.environment
        return NewsroomKit.Stores.known(env: { env[$0] }, home: NewsroomKit.Stores.home, system: []).map(modelPlace)
    }

    /// The home folder, then each `/Volumes/*` that is not a link to `/`, then the drives the editor added.
    func sweepRoots() -> [String] { NewsroomKit.Stores.sweepRoots(home: NewsroomKit.Stores.home, drives: lines("places-drives")) }

    var homeFolder: String { NewsroomKit.Stores.home }

    /// Stores.Norm: the full path without a trailing separator.
    func normPath(_ path: String) -> String { NewsroomKit.Stores.norm(path) }

    /// The folded form two paths share when they are the same ignoring case.
    func pathKey(_ path: String) -> String { NewsroomKit.PathOrder.key(path) }

    /// Sorts texts ordinal ignoring case, as .NET does.
    func pathLess(_ a: String, _ b: String) -> Bool { NewsroomKit.PathOrder.less(a, b) }

    /// One look (ui.md 11.9.1): what earlier looks found at once, then the sweeps of `sweepRoots`
    /// (forced by `force`), then every planned place read again where it changed. Events arrive
    /// on the main thread; the result is the models found and the paths first seen in this look.
    func look(force: Bool, patient: [String], cancel: LookCancel, event: @escaping @MainActor (LookEvent) -> Void) async throws
        -> (models: [LocalModel], new: [String]) {
        let imports = modelImports()
        let finder = self.finder
        let library = engine.library
        let added = lines("places")
        let hidden = lines("places-hidden")
        let dismissed = Set(lines("places-dismissed").map(NewsroomKit.PathOrder.key))
        let roots = sweepRoots()
        let env = ProcessInfo.processInfo.environment
        let home = NewsroomKit.Stores.home
        @Sendable func plan(_ swept: [NewsroomKit.Place]) -> [NewsroomKit.Place] {
            NewsroomKit.Stores.plan(library, NewsroomKit.Stores.known(env: { env[$0] }, home: home, system: []), swept, added, hidden)
        }
        @Sendable func inside(_ path: String, _ folder: String) -> Bool {
            let p = NewsroomKit.PathOrder.key(NewsroomKit.Stores.norm(path)), f = NewsroomKit.PathOrder.key(NewsroomKit.Stores.norm(folder))
            return p == f || p.hasPrefix(f == "/" ? "/" : f + "/")
        }
        let found: [NewsroomKit.LocalModel] = try await Task.detached(priority: .userInitiated) {
            if !finder.loaded { finder.load() }
            let first = plan(finder.cachedPlaces())
            let remembered = finder.remembered(first, imports)
            await MainActor.run { event(.remembered(self.adopt(remembered), first.map(modelPlace))) }
            let sweeps = try finder.sweeps(roots, force: force, patient: patient, progress: { p in
                onMain { event(.progress(lookStep(p), nil)) }
            }, cancelled: { cancel.isCancelled })
            let planned = plan(sweeps.flatMap(\.places))
            let suggestions = sweeps.flatMap(\.suggestions)
                .filter { x in !planned.contains { inside(x.path, $0.path) } }
                .filter { !dismissed.contains(NewsroomKit.PathOrder.key($0.path)) }
                .map { FolderSuggestion(path: $0.path, files: $0.files, bytes: $0.bytes) }
            let slow = sweeps.filter { !$0.complete }.map(\.root)
            onMain { event(.planned(planned.map(modelPlace), suggestions, slow)) }
            return try finder.look(planned, imports, patient: patient, progress: { p, report in
                onMain { event(.progress(lookStep(p), report.map(placeRead))) }
            }, cancelled: { cancel.isCancelled })
        }.value
        return (adopt(found), finder.new)
    }

    /// The scanned entry for a path, else its GGUF header read now; nil when the file is gone.
    private func kitModel(_ path: String) -> NewsroomKit.LocalModel? {
        if let m = scanned.first(where: { $0.path == path }) { return m }
        var directory: ObjCBool = false
        guard !path.isEmpty, FileManager.default.fileExists(atPath: path, isDirectory: &directory), !directory.boolValue else { return nil }
        let target = URL(fileURLWithPath: path).resolvingSymlinksInPath().path
        let bytes = ((try? FileManager.default.attributesOfItem(atPath: target))?[.size] as? NSNumber)?.int64Value ?? 0
        let title = NewsroomKit.LocalModel.clean(path)
        return NewsroomKit.LocalModel(path: path, title: title, publisher: "", origin: "Imported", quant: NewsroomKit.Gguf.quant(title),
                                      bytes: bytes, managed: false, info: NewsroomKit.Gguf.read(path),
                                      projectors: NewsroomKit.Models.projectorsFor(path))
    }

    /// A model file's details (Gguf.Read); `readable` is false when the header cannot be read.
    func modelInfo(_ path: String) -> LocalModel? { kitModel(path).map(ui) }
    /// Models.ProjectorsFor(model): projector files beside a model.
    func projectorSiblings(_ model: String) -> [String] { model.isEmpty ? [] : NewsroomKit.Models.projectorsFor(model) }

    // MARK: recommended settings (models.md 6.9, ui.md 11.3)

    /// A file's size in bytes, or 0 when there is no such file (Library.cs FileBytes).
    func fileBytes(_ path: String) -> Int64 {
        var directory: ObjCBool = false
        guard !path.isEmpty, FileManager.default.fileExists(atPath: path, isDirectory: &directory), !directory.boolValue else { return 0 }
        let target = URL(fileURLWithPath: path).resolvingSymlinksInPath().path
        return ((try? FileManager.default.attributesOfItem(atPath: target))?[.size] as? NSNumber)?.int64Value ?? 0
    }

    /// Library.cs OnGraphicsCard: whether recommendations are sized from graphics memory. On a Mac
    /// the Metal chip counts although its memory is shared, and its memory is the chip's working
    /// set (`recommendedMaxWorkingSetSize`): the same rule the Recommended tab sizes picks by
    /// (Advisor.usesGpu, decisions.md "Model advice on Apple Silicon").
    var onGraphicsCard: Bool { advisorGpu }

    /// Advisor.Needed for a model file: weights, KV cache from its header, buffers and the picture reader.
    func needed(_ path: String, bytes: Int64, context: Int, projector: Int64 = 0) -> Double {
        Double(NewsroomKit.Advisor.needed(weights: bytes, info: kitModel(path)?.info, context: context, projector: projector))
    }

    /// Library.cs Recommended: Advisor.Tune for a model on this Mac, with the first sibling projector.
    func recommended(_ path: String, bytes: Int64) -> RecommendedSetup {
        let m = NewsroomKit.Machine.current
        let s = NewsroomKit.Advisor.tune(weights: bytes, info: kitModel(path)?.info, projector: fileBytes(projectorSiblings(path).first ?? ""),
                                         gpu: onGraphicsCard, gpuMemory: m.gpuMemory, ram: m.ram)
        return RecommendedSetup(context: s.context, gpuLayers: s.gpuLayers, pictures: s.pictures)
    }

    /// models.Ready(model) → seconds it took.
    func ready(_ model: String, _ report: @escaping Report) async throws -> Double {
        let started = Date()
        try await engine.ready(model, progress: anyThread(report))
        return Date().timeIntervalSince(started)
    }
    /// models.Stop.
    func stopEngine() { engine.stop() }

    /// models.Stream (Try it): pieces arrive on the main thread in order; the stats are the reply's.
    @discardableResult
    func stream(system: String, prompt: String, temperature: Double, onPiece: @escaping @MainActor (String) -> Void) async throws
        -> (tokensPerSecond: Double, tokens: Int, firstTokenMs: Double) {
        let first = FirstPiece()
        let reply = try await engine.stream(system, prompt, temperature: temperature) { piece in
            first.mark()
            onMain { onPiece(piece) }
        }
        return (reply.tokensPerSecond, reply.tokens, first.milliseconds)
    }
    /// The runtime's recent output.
    func consoleLines() -> [String] { engine.console() }
    /// models.Delete for a weight the app downloaded.
    func deleteModel(_ path: String) throws {
        guard let m = kitModel(path) else { throw CoreError.message("That model is no longer in the library.") }
        try engine.delete(m)
        scanned.removeAll { $0.path == path }
    }

    // MARK: hardware strip (Meters.cs)

    /// One tile per processor, memory, graphics chip and neural engine, in Meters.cs order.
    func hardwareTiles() -> [HardwareTile] {
        let cpu = processor
        let machine = NewsroomKit.Machine.current
        let cores = cpu.efficient > 0
            ? str("hardware.cpu.coresHybrid", ["cores": cpu.cores, "performance": cpu.performance, "efficient": cpu.efficient])
            : str("hardware.cpu.cores", ["cores": cpu.cores])
        var details = str("hardware.cpu.details", ["cores": cores, "threads": cpu.threads])
        if cpu.cache > 0 { details += "\n" + str("hardware.cpu.cache", ["bytes": Fmt.bytes(cpu.cache)]) }
        details += "\n" + str("hardware.cpu.arch", ["arch": NewsroomKit.Machine.arch, "features": cpu.features.joined(separator: ", ")])
        var tiles = [
            HardwareTile(kind: "cpu", name: cpu.name, details: details, runsModels: engine.backend == "cpu", meters: ["usage"]),
            HardwareTile(kind: "memory", name: str("hardware.memory.name", ["bytes": Fmt.bytes(NewsroomKit.Devices.installedRam)]),
                         details: str("hardware.memory.details"), runsModels: false, meters: ["inUse"]),
        ]
        for a in adapters {
            let npu = a.kind == .npu
            let runs = engine.backend != "cpu" && a.kind == .gpu && machine.gpus.contains { $0.name == a.name }
            let discrete = a.kind == .gpu && !a.integrated && a.dedicated > 0
            var meters = ["usage"]
            if a.dedicated > 0 { meters.append(discrete ? "vram" : "reserved") } else if a.shared > 0 { meters.append("shared") }
            var lines = [str(npu ? "hardware.adapter.npu" : a.integrated ? "hardware.adapter.integrated" : "hardware.adapter.card")]
            if a.dedicated > 0 {
                lines.append(str(discrete ? "hardware.adapter.dedicated" : "hardware.adapter.reservedMemory", ["bytes": Fmt.bytes(a.dedicated)]))
            }
            if a.shared > 0 { lines.append(str("hardware.adapter.shared", ["bytes": Fmt.bytes(a.shared)])) }
            if !a.driver.isEmpty { lines.append(str("hardware.adapter.driver", ["version": a.driver])) }
            if npu { lines.append(str("hardware.adapter.npuNote")) }
            tiles.append(HardwareTile(kind: npu ? "npu" : a.integrated ? "integratedGpu" : "gpu", name: a.name,
                                      details: lines.joined(separator: "\n"), runsModels: runs, meters: meters))
        }
        return tiles
    }

    /// One reading per tile of `hardwareTiles()`, each with one value per meter. The first call
    /// starts sampling, so its processor load is measured from then.
    func readSensors() async -> [[MeterReading]] {
        let sensors = self.sensors ?? NewsroomKit.Sensors()
        self.sensors = sensors
        let r = await Task.detached { sensors.read() }.value
        func load(_ percent: Double?) -> MeterReading {
            guard let p = percent else { return MeterReading(text: "", fraction: nil) }
            return MeterReading(text: str("hardware.meter.percent", ["p": Fmt.fixed(p, 0)]), fraction: p / 100)
        }
        func filled(_ used: Int64?, _ total: Int64) -> MeterReading {
            guard let u = used, total > 0 else { return MeterReading(text: "", fraction: nil) }
            return MeterReading(text: str("hardware.meter.filled", ["used": Fmt.bytes(u), "total": Fmt.bytes(total)]),
                                fraction: min(1, Double(u) / Double(total)))
        }
        var out: [[MeterReading]] = [[load(r.cpu)], [filled(r.ramUsed, r.ramTotal)]]
        for a in adapters {
            let reading = r.adapters[a.luid] ?? NewsroomKit.AdapterReading(load: nil, dedicated: nil, shared: nil)
            var row = [load(reading.load)]
            if a.dedicated > 0 { row.append(filled(reading.dedicated, a.dedicated)) } else if a.shared > 0 { row.append(filled(reading.shared, a.shared)) }
            out.append(row)
        }
        return out
    }

    // MARK: Hugging Face (Discover)

    private func ui(_ w: NewsroomKit.Weight) -> Weight { Weight(name: w.name, quant: w.quant, bytes: w.bytes, parts: w.parts.count) }

    /// Models.Search(query): the 40 most downloaded GGUF repositories.
    func hubSearch(_ query: String) async throws -> [HubRepo] {
        try await NewsroomKit.Models.search(query).map {
            HubRepo(id: $0.id, downloads: $0.downloads, likes: $0.likes, updated: $0.updated, task: $0.task)
        }
    }
    /// Models.Files(repo): its weights and projectors at the current revision.
    func hubFiles(_ repo: String) async throws -> HubFiles {
        let files = try await NewsroomKit.Models.files(repo)
        for w in files.weights + files.projectors { hubWeights[repo + "|" + w.name] = w }
        return HubFiles(weights: files.weights.map(ui), projectors: files.projectors.map(ui))
    }
    /// A weight seen on Discover, by repository and name.
    func hubWeight(_ repo: String, _ name: String) -> NewsroomKit.Weight? { hubWeights[repo + "|" + name] }
    /// Library.cs Fetch: models.Install with the projector's file added to the weight's, so both
    /// land in one folder. Progress is (bytes done, bytes in all) on the main thread.
    func install(repo: String, weight: Weight, projector: Weight?, progress: @escaping @MainActor (Int64, Int64) -> Void) async throws -> String {
        guard var bundle = hubWeights[repo + "|" + weight.name] else { throw NewsroomKit.NewsroomError.argument("Select a Hugging Face repository.") }
        if let projector, let p = hubWeights[repo + "|" + projector.name], let part = p.parts.first {
            bundle = NewsroomKit.Weight(name: bundle.name, revision: bundle.revision, parts: bundle.parts + [part])
        }
        return try await engine.install(repo, bundle) { p in onMain { progress(p.done, p.total) } }
    }

    // MARK: Recommended (AdvisorTab.cs)

    private func family(_ pick: TierPick) -> NewsroomKit.Advisor.Family? {
        NewsroomKit.Advisor.families.first { $0.search == pick.search } ?? NewsroomKit.Advisor.families.first { $0.name == pick.family }
    }

    /// AdvisorTab.Matches: a library file of this family (not a coder, vision or embedding variant).
    private static func matches(_ path: String, _ f: NewsroomKit.Advisor.Family) -> Bool {
        let name = (path as NSString).lastPathComponent.replacingOccurrences(of: "_", with: "-").lowercased()
        let want = f.search.lowercased()
        return name.contains(want) && name.replacingOccurrences(of: want, with: "").range(of: "coder|vl|embed", options: .regularExpression) == nil
    }

    /// Advisor.Pick for this Mac: Quick, Balanced and Best, with any resolved download and the
    /// installed file of each family.
    func tiers() -> [TierPick] {
        let m = NewsroomKit.Machine.current
        let picks = NewsroomKit.Advisor.pick(m.gpuMemory, m.ram, gpu: advisorGpu)
        return ["quick", "balanced", "best"].compactMap { key in
            guard let f = picks[key] else { return nil }
            let installed = scanned.first { !$0.isEmbedding && !$0.isSpeech && Core.matches($0.path, f) }?.path ?? ""
            var pick = TierPick(key: key, family: f.name, quant: NewsroomKit.Advisor.quantFor(f.billions),
                                estimate: NewsroomKit.Advisor.estimate(f), installedPath: installed, search: f.search)
            if let found = resolvedPicks[f.search] {
                pick = resolved(pick, found)
            }
            return pick
        }
    }

    private func resolved(_ pick: TierPick, _ found: (repo: String, weight: NewsroomKit.Weight)?) -> TierPick {
        var p = pick
        p.resolved = true
        if let found {
            hubWeights[found.repo + "|" + found.weight.name] = found.weight
            p.repo = found.repo
            p.file = found.weight.name
            p.publisher = found.repo.split(separator: "/").first.map(String.init) ?? ""
            p.bytes = found.weight.bytes
        }
        return p
    }

    /// Advisor.Resolve: a trusted repository and file for the pick's family (the caller times it out).
    func resolveTier(_ t: TierPick) async throws -> TierPick {
        guard let f = family(t) else { return t }
        if let found = resolvedPicks[f.search] { return resolved(t, found) }
        let found = try await NewsroomKit.Advisor.resolve(f)
        resolvedPicks[f.search] = .some(found)
        return resolved(t, found)
    }

    /// Advisor.Caution(path, header) for the model in use, or "".
    func caution(_ model: String) -> String {
        NewsroomKit.Advisor.caution(model, kitModel(model)?.info)
    }

    /// Saved test-story results for the models in the last scan; `model` is the full path.
    func trialResults() -> [TrialResult] {
        scanned.compactMap { m in
            let saved = setting(NewsroomKit.Trial.settingFor(m.path))
            guard !saved.isEmpty, let r = try? NewsroomKit.Trial.Result.load((m.path as NSString).lastPathComponent, saved) else { return nil }
            return TrialResult(model: m.path, found: r.found, total: r.total, invented: r.invented, facts: r.facts,
                               exactQuotes: r.exactQuotes, seconds: r.seconds, when: r.when)
        }
    }
    /// Trial.Run on the loaded model, saved under `trial:{file}`. Loading is the caller's job.
    func runTrial(_ model: String, _ report: @escaping Report) async throws -> TrialResult {
        let r = try await NewsroomKit.Trial.run(engine, model)
        set(NewsroomKit.Trial.settingFor(model), r.save())
        return TrialResult(model: model, found: r.found, total: r.total, invented: r.invented, facts: r.facts,
                           exactQuotes: r.exactQuotes, seconds: r.seconds, when: r.when)
    }
    /// Trial.Keys.Length: facts in the test story.
    var trialFacts: Int { NewsroomKit.Trial.keys.count }
    /// The search model's name when none is installed comes from strings (advisor.search.defaultName).
    var embeddingName: String { "" }
}
