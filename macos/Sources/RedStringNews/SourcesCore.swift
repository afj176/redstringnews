// The Sources tab's calls into the core (sources.md §4, §5; windows/RedString/SourcesTab.cs).
// Like Core.swift this file imports NewsroomKit and not SwiftUI; NewsroomKit's types stay
// private to it, and the pages see RedStringUI records and the SourceLookup handle.
import Foundation
import NewsroomKit
import RedStringUI

/// One running lookup the Sources tab shows (Sources.Lookup with its CancellationTokenSource):
/// the add box's results, the first-run proposal, or a pasted start. Rows stream in on the
/// main actor; `changed` runs on every change (the page throttles its repaints).
@MainActor
final class SourceLookup {
    let inner = NewsroomKit.Sources.Lookup()
    fileprivate var task: Task<Void, Never>?
    private var stopped = false

    init(header: String = "", changed: @escaping @MainActor () -> Void) {
        inner.header = header
        // The engine changes lookups on the main actor only.
        inner.changed = { MainActor.assumeIsolated { changed() } }
    }

    var header: String { inner.header }
    var progress: String { inner.progress }
    var done: Bool { inner.done }
    var rows: [SourceRow] { inner.rows.map(SourceLookup.row) }

    /// Checks or unchecks a row.
    func set(_ uid: Int, checked: Bool) {
        inner.rows.first { $0.uid == uid }?.checked = checked
    }

    /// The places the lookup found (Kind == "place").
    var places: [Place] { inner.rows.filter { $0.kind == "place" }.compactMap { $0.place.map(SourceLookup.place) } }

    /// Cancels the lookup (CancellationTokenSource.Cancel).
    func stop() {
        stopped = true
        task?.cancel()
    }

    fileprivate var isStopped: Bool { stopped || Task.isCancelled }

    fileprivate func fail(header: String?, say: String) {
        if let header { inner.header = header }
        inner.done = true
        inner.say(say)
    }

    fileprivate func candidates(_ uids: Set<Int>) -> [NewsroomKit.Candidate] { inner.rows.filter { uids.contains($0.uid) } }

    static func place(_ a: NewsroomKit.Area) -> Place {
        Place(name: a.name, country: a.country, lat: a.lat, lon: a.lon, outlets: a.outlets)
    }

    static func area(_ p: Place) -> NewsroomKit.Area {
        NewsroomKit.Area(p.name, p.country, p.lat, p.lon, p.outlets)
    }

    static func row(_ c: NewsroomKit.Candidate) -> SourceRow {
        var tip = c.url.isEmpty ? c.name : c.url
        if let copy = c.copy, copy.considered > 0, copy.share > 0 {
            // Math.Round(copy.Share * 100): half to even.
            let pct = Int((copy.share * 100).rounded(.toNearestOrEven))
            tip += "\n\(pct)% of its recent headlines repeat \(copy.of)"
        }
        let part = NewsroomKit.Sources.mix([c]).first { $0.count > 0 }?.part ?? ""
        return SourceRow(id: c.uid, url: c.url, kind: c.kind, name: c.name, detail: c.detail, metric: c.metric, tone: c.tone,
                         state: c.state, checked: c.checked, why: c.why, scope: c.meta["scope"] ?? "", tip: tip,
                         place: c.place.map(place), order: c.order, part: part)
    }
}

extension Core {
    // MARK: the atlas

    /// desk.AllTopics(): the app's topics, then the editor's own (sources.md 3.3a).
    func beatTopics() -> [BeatTopic] { allTopics().map { BeatTopic(key: $0.key, label: $0.label) } }

    /// desk.AllTopics(), or the app's topics when the desk could not be opened.
    private func allTopics() -> [NewsroomKit.Topic] {
        guard let desk, let all = try? desk.allTopics() else { return NewsroomKit.Atlas.topics }
        return all
    }

    /// desk.AddOwnTopic(text): the topic, the one already there with its key, or nil when the label makes none.
    func addOwnTopic(_ text: String) -> BeatTopic? {
        guard let desk else { return nil }
        do {
            guard let t = try desk.addOwnTopic(text) else { return nil }
            return BeatTopic(key: t.key, label: t.label)
        } catch {
            CrashLog.write(NewsroomKit.errorMessage(error))
            return nil
        }
    }

    /// desk.RemoveOwnTopic(key): the topic leaves the beat too.
    func removeOwnTopic(_ key: String) {
        guard let desk else { return }
        do { try desk.removeOwnTopic(key) } catch { CrashLog.write(NewsroomKit.errorMessage(error)) }
    }

    /// desk.SuggestedTopics(): what the newsroom's own cases are about, offered as topics.
    func suggestedTopics() -> [BeatTopic] {
        guard let desk, let found = try? desk.suggestedTopics() else { return [] }
        return found.map { BeatTopic(key: $0.key, label: $0.label) }
    }

    /// desk.TopicReason(key): the model's sentence of why it suggested the topic, or "".
    func topicReason(_ key: String) -> String {
        guard let desk, let why = try? desk.topicReason(key) else { return "" }
        return why
    }

    /// The line that says which topics were just suggested, or "" when none (sources.md 3.3b).
    private func topicsSuggested(_ fresh: [NewsroomKit.Topics.Idea]) -> String {
        if fresh.isEmpty { return "" }
        let labels = fresh.map { $0.topic.label }.joined(separator: ", ")
        return "\(fresh.count) topic\(fresh.count == 1 ? "" : "s") suggested for your beat: \(labels)."
    }

    /// Topics.Ask(desk, models, Report) → the line that says what was suggested, or "".
    func suggestTopics(_ report: @escaping Report) async throws -> String {
        let desk = try sourcesDesk()
        do {
            return topicsSuggested(try await NewsroomKit.Topics.ask(desk, engine, log: sourcesReport(report)))
        } catch {
            if error is CancellationError { throw error }
            throw CoreError.message(NewsroomKit.errorMessage(error))
        }
    }

    /// After an investigation's draft is up for review, while the model is still loaded: it says
    /// which topics the cases now point to. The log shows nothing, and a failure here never fails
    /// the investigation.
    func topicsAfterDraft() async throws -> String {
        guard let desk else { return "" }
        do {
            return topicsSuggested(try await NewsroomKit.Topics.ask(desk, engine, log: { _ in }))
        } catch {
            if Task.isCancelled { throw error }
            return ""
        }
    }

    /// Topics.Label(text).
    func topicLabel(_ text: String) -> String { NewsroomKit.Topics.label(text) }

    /// Atlas.FindPlaces(query).
    func findPlaces(_ query: String) -> [Place] { NewsroomKit.Atlas.findPlaces(query).map(SourceLookup.place) }

    /// Atlas.Show(place): "Evanston, United States".
    func showPlace(_ p: Place) -> String { NewsroomKit.Atlas.show(SourceLookup.area(p)) }

    /// Atlas.Home(region): the country for a two-letter region, if the atlas has it.
    func homePlace(_ region: String) -> Place? { NewsroomKit.Atlas.home(region).map(SourceLookup.place) }

    // MARK: words

    static let sourceParts = NewsroomKit.Sources.parts
    func sourceName(_ f: Feed) -> String { NewsroomKit.Desk.sourceName(kit(f)) }
    func sourcePart(_ f: Feed) -> String { NewsroomKit.Sources.part(kit(f)) }
    func sourceMix(_ feeds: [Feed]) -> [(part: String, count: Int)] { NewsroomKit.Sources.mix(feeds.map(kit)) }
    /// The mix of proposed rows: the checked ones by their part (Sources.Mix(rows)).
    func sourceMix(_ rows: [SourceRow]) -> [(part: String, count: Int)] {
        NewsroomKit.Sources.parts.map { p in (p, rows.filter { $0.part == p }.count) }
    }
    func sourceLegend(_ part: String, _ n: Int) -> String { NewsroomKit.Sources.legend(part, n) }
    func sourceThin(_ mix: [(part: String, count: Int)]) -> String { NewsroomKit.Sources.thin(mix) }
    func sourceJoin(_ parts: String...) -> String { NewsroomKit.Sources.join(parts) }
    /// Research.Resting(host).
    func resting(_ host: String) -> Bool { NewsroomKit.Research.resting(host) }

    func kit(_ f: Feed) -> NewsroomKit.Feed {
        NewsroomKit.Feed(id: f.id, url: f.url, enabled: f.enabled, status: f.status, kind: f.kind, name: f.name,
                         meta: f.meta, added: f.added, seen: f.seen, fails: f.fails, since: f.since, ok: f.ok, moved: f.moved)
    }

    // MARK: lookups

    /// Sources.Classify(text): the header the lookup starts with, or the reason it cannot.
    func lookupHeader(_ text: String) -> Result<String, CoreError> {
        do {
            let paste = try NewsroomKit.Sources.classify(text)
            return .success(paste.kind == .name ? "Looking up “\(paste.values[0])”…" : "Looking it up…")
        } catch {
            return .failure(.message(NewsroomKit.errorMessage(error)))
        }
    }

    /// Resolve(l, text): Sources.Resolve into the lookup. `plainErrors` is the add box's catch
    /// (InvalidDataException and ArgumentException shown as they are); the first-run paste always
    /// says "That lookup stopped".
    func resolve(_ l: SourceLookup, _ text: String, languages: [String], plainErrors: Bool, then: @escaping @MainActor () -> Void) {
        let languages = languages
        l.task = Task { @MainActor [weak self] in
            do {
                guard let desk = try self?.sourcesDesk() else { return }
                try await NewsroomKit.Sources.resolve(desk, text, l.inner, languages)
            } catch {
                if !l.isStopped {
                    let message = NewsroomKit.errorMessage(error)
                    var plain = false
                    if case NewsroomKit.NewsroomError.invalidData = error { plain = true }
                    if case NewsroomKit.NewsroomError.argument = error { plain = true }
                    if plainErrors {
                        l.fail(header: plain ? message : "That lookup stopped: " + message, say: "")
                    } else {
                        // Pasted(): the header and Done only (no Say).
                        l.inner.header = "That lookup stopped: " + message
                        l.inner.done = true
                    }
                }
            }
            then()
        }
    }

    /// Proposing(p, beat): Sources.Propose with the rows already checked (`known`).
    func propose(_ p: SourceLookup, places: [Place], topics: [String], languages: [String], known: SourceKnown,
                 then: @escaping @MainActor () -> Void) {
        let beat = NewsroomKit.Sources.Beat(places.map(SourceLookup.area),
                                            allTopics().filter { topics.contains($0.key) },
                                            languages)
        p.task = Task { @MainActor [weak self] in
            do {
                if beat.places.isEmpty {
                    p.inner.done = true
                    p.inner.say("Add a place to see what covers it.")
                    then()
                    return
                }
                guard let desk = try self?.sourcesDesk() else { return }
                try await NewsroomKit.Sources.propose(desk, beat, p.inner, known.inner)
            } catch {
                if !p.isStopped {
                    p.fail(header: nil, say: "The proposal stopped: " + NewsroomKit.errorMessage(error))
                }
            }
            then()
        }
    }

    /// FollowRows: Sources.Follow then Sources.Backfill, reporting as SourcesTab.cs does.
    /// `rows` are the uids shown, taken from the lookups that hold them.
    func followRows(_ lookups: [SourceLookup?], _ uids: Set<Int>, after: @MainActor () -> Void, draw: @escaping @MainActor () -> Void,
                    _ report: @escaping Report) async throws {
        let desk = try sourcesDesk()
        var rows: [NewsroomKit.Candidate] = []
        var seen = Set<Int>()
        for l in lookups.compactMap({ $0 }) {
            for c in l.candidates(uids) where seen.insert(c.uid).inserted { rows.append(c) }
        }
        let (ids, story): ([Int64], Bool)
        do { (ids, story) = try NewsroomKit.Sources.follow(desk, rows) } catch { throw CoreError.message(NewsroomKit.errorMessage(error)) }
        if !ids.isEmpty { did("source") }
        after()
        report((ids.count == 1 ? "Following 1 new source." : "Following \(ids.count) new sources.") + (story ? " Added the story." : ""))
        draw()
        if ids.isEmpty { return }
        let progress = sourcesReport(report)
        let n = try await NewsroomKit.Sources.backfill(desk, ids, progress)
        report(n == 1 ? "1 story from the last 30 days." : "\(n) stories from the last 30 days.")
        draw()
    }

    func sourcesDesk() throws -> NewsroomKit.Desk {
        guard let desk else { throw CoreError.message(openError.isEmpty ? CoreError.soon.errorDescription ?? "" : openError) }
        return desk
    }

    func sourcesReport(_ report: @escaping Report) -> @Sendable (String) -> Void {
        { s in DispatchQueue.main.async { MainActor.assumeIsolated { report(s) } } }
    }

    // MARK: the beat's settings

    /// beat-places: JSON with Name, Country, Lat, Lon (JsonSerializer); [] when unreadable.
    func beatPlaces() -> [Place] {
        guard let v = try? NewsroomKit.DotnetJSON.parse(setting("beat-places", "[]")), let items = v.array else { return [] }
        return items.compactMap { o -> Place? in
            guard o.members != nil else { return nil }
            return Place(name: o["Name"]?.string ?? "", country: o["Country"]?.string ?? "",
                         lat: o["Lat"]?.double, lon: o["Lon"]?.double, outlets: Int(o["Outlets"]?.int ?? 0))
        }
    }

    func setBeatPlaces(_ places: [Place]) {
        func number(_ d: Double?) -> NewsroomKit.JSONValue { d.map { .double($0) } ?? .null }
        let v = NewsroomKit.JSONValue.array(places.map {
            .object([NewsroomKit.JSONMember("Name", .string($0.name)), NewsroomKit.JSONMember("Country", .string($0.country)),
                     NewsroomKit.JSONMember("Lat", number($0.lat)), NewsroomKit.JSONMember("Lon", number($0.lon))])
        })
        set("beat-places", NewsroomKit.DotnetJSON.encode(v))
    }
}

/// Rows already checked for an earlier answer (Dictionary<string, Candidate> proposalKnown).
@MainActor
final class SourceKnown {
    fileprivate let inner = NewsroomKit.Sources.Known()
}
