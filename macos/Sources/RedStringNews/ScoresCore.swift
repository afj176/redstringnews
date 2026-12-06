// The Source wire's scores in the app (scores.md; windows/RedString/SourcesTab.cs and Pages.cs):
// track records, alerts, research tiles, cited hosts and case pages, kept in memory and rebuilt
// after each refresh or when the Sources or Stories tab opens on a cache older than 10 minutes.
// Like Core.swift this file imports NewsroomKit and not SwiftUI; the pages see the records below.
import Foundation
import NewsroomKit
import RedStringUI

/// Something the wire noticed about a source (Scores.Alert).
struct SourceAlert: Identifiable, Hashable {
    var kind: String, key: String, feed: Int64, label: String, title: String, detail: String, action: String, term: String
    var id: String { key }
}

/// A feed's track record (Scores.Record) and its rank.
struct TrackRecord: Hashable {
    var feed: Int64, stories: Int, today: Int, own: Double, months: [Double], first: Int, held: Int, copiedFrom: Int64, rank: Double
    /// Own-reporting shares of the 90 days before the last 21, and of the last 21.
    var before: Double, recent: Double
}

/// One research source's tile (Scores.ResearchTile).
struct ResearchStatus: Identifiable, Hashable {
    var name: String, dot: String, line1: String, line2: String, key: String, week: Int, tools: [String]
    var id: String { name }
}

/// One research call, for a research source's history.
struct CallLine: Identifiable, Hashable {
    var id: Int64, tool: String, at: String, ok: Bool, note: String
}

/// The scores the app keeps in memory (scores.md 1.6).
@MainActor
final class ScoreCache {
    fileprivate var board: NewsroomKit.ScoreBoard?
    /// True when there is nothing yet or it is older than 10 minutes.
    var stale: Bool { board.map { Date().timeIntervalSince($0.built) > 600 } ?? true }
}

extension Core {
    // MARK: building

    /// Rebuilds the scores when forced or stale.
    func scores(force: Bool = false) {
        guard let desk, force || scoreCache.stale else { return }
        do { scoreCache.board = try NewsroomKit.Scores.build(desk) } catch { CrashLog.write(NewsroomKit.errorMessage(error)) }
    }

    /// After a refresh: the scores again, and once a local day the hosts your sources keep citing.
    func afterRefresh() async {
        scores(force: true)
        guard let desk, let board = scoreCache.board else { return }
        do { try await NewsroomKit.Scores.checkCited(desk, board.cited) } catch { CrashLog.write(NewsroomKit.errorMessage(error)) }
    }

    private var board: NewsroomKit.ScoreBoard { scoreCache.board ?? NewsroomKit.ScoreBoard() }

    // MARK: reading

    func trackRecords() -> [Int64: TrackRecord] {
        board.records.mapValues {
            TrackRecord(feed: $0.feed, stories: $0.stories, today: $0.today, own: $0.own, months: $0.months, first: $0.first,
                        held: $0.held, copiedFrom: $0.copiedFrom, rank: NewsroomKit.Scores.rank($0),
                        before: $0.before.share, recent: $0.recent.share)
        }
    }

    func sourceAlerts() -> [SourceAlert] {
        board.alerts.map {
            SourceAlert(kind: $0.kind, key: $0.key, feed: $0.feed, label: $0.label, title: $0.title, detail: $0.detail,
                        action: $0.action, term: $0.term)
        }
    }

    /// How many alerts are to look at (all but `right`), for the tab label.
    func toLookAt() -> Int { board.toLookAt.count }

    func researchTiles() -> [ResearchStatus] {
        board.research.map {
            ResearchStatus(name: $0.name, dot: $0.dot, line1: $0.line1, line2: $0.line2, key: $0.key, week: $0.week, tools: $0.tools)
        }
    }

    /// A research source's calls of the last 30 days, newest first.
    func researchCalls(_ tools: [String]) -> [CallLine] {
        board.calls.filter { tools.contains($0.tool) }.reversed().map { CallLine(id: $0.id, tool: $0.tool, at: $0.at, ok: $0.ok, note: $0.note) }
    }

    /// Scores.Bucket(share).
    func bucket(_ share: Double) -> String { NewsroomKit.Scores.bucket(share) }

    /// Scores.When for a stored UTC time, in local time.
    func when(_ utc: String) -> String {
        guard let d = NewsroomKit.Scores.date(utc) else { return utc }
        return NewsroomKit.Scores.when(d, Date(), TimeInterval(TimeZone.current.secondsFromGMT(for: Date())))
    }

    /// The Stories tab's subtitle (scores.md 7).
    func storiesSubtitle(_ feeds: [Feed], _ articles: [Article]) -> String {
        let now = Date()
        let today = articles.filter { a in NewsroomKit.Scores.date(a.seen).map { $0 <= now && now.timeIntervalSince($0) < 86400 } ?? false }.count
        let enabled = feeds.filter { $0.enabled && $0.kind != "doc" }.count
        let latest = feeds.compactMap { NewsroomKit.Scores.date($0.ok) }.max()
        guard let latest else {
            let followed = feeds.filter { $0.kind != "doc" }.count
            return "\(followed) source\(followed == 1 ? "" : "s") you follow · not checked yet"
        }
        return "\(today) stor\(today == 1 ? "y" : "ies") today from \(enabled) source\(enabled == 1 ? "" : "s") · checked \(NewsroomKit.Sources.ago(latest, now))"
    }

    // MARK: acting on alerts

    /// The key joins `dismissed-alerts`; the alert leaves the cache at once.
    func dismissAlert(_ key: String) {
        guard let desk else { return }
        do { try NewsroomKit.Scores.dismiss(desk, key) } catch { CrashLog.write(NewsroomKit.errorMessage(error)) }
        scoreCache.board?.alerts.removeAll { $0.key == key }
    }

    /// Follow the move: MoveFeed then a refresh of that feed only.
    func followMove(_ feed: Feed, _ report: @escaping Report) async throws {
        let desk = try sourcesDesk()
        do { try desk.moveFeed(feed.id, feed.moved) } catch { throw CoreError.message(NewsroomKit.errorMessage(error)) }
        let n = try await NewsroomKit.Wire.refresh(desk, progress: sourcesReport(report), only: [feed.id])
        report(n == 1 ? "Following the move. 1 new story." : "Following the move. \(n) new stories.")
        scores(force: true)
    }

    /// A feed's newest stories.
    func feedStories(_ feedId: Int64, _ n: Int) -> [Article] {
        Array(articles().filter { $0.feed == feedId }.prefix(n))
    }

    // MARK: sources that find sources (scores.md 5, 6)

    /// The `cited` setting's rows as a lookup, when it is not empty and none of them is followed yet.
    func citedLookup() -> SourceLookup? {
        guard let desk else { return nil }
        let rows = NewsroomKit.Scores.citedRows(desk)
        if rows.isEmpty || rows.contains(where: { (try? desk.isYours($0.url)) ?? false }) { return nil }
        return findsLookup(rows)
    }

    /// The `case-pages` setting: the case and its rows as a lookup, without those already followed.
    func casePagesLookup() -> (caseId: Int64, lookup: SourceLookup)? {
        guard let desk else { return nil }
        let saved = NewsroomKit.Scores.casePageRows(desk)
        let rows = saved.rows.filter { !((try? desk.isYours($0.url)) ?? false) }
        if saved.caseId == 0 || rows.isEmpty { return nil }
        return (saved.caseId, findsLookup(rows))
    }

    func clearCasePages() { set("case-pages", "") }

    private func findsLookup(_ rows: [NewsroomKit.Candidate]) -> SourceLookup {
        let l = SourceLookup {}
        for c in rows { l.inner.add(c) }
        l.inner.done = true
        return l
    }
}
