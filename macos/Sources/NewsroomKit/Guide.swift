// Know your desk (shared/spec/guide.md; windows/Newsroom/Guide.cs): the things the app can do,
// each ticked the first time the editor does it, and the tips shown once, when they are useful.
// There is no tour and no score; the list is what was done and what was not.
import Foundation

public enum Guide {
    public struct Group: Sendable, Equatable {
        public let id: String
        public let name: String
        public let done: String
    }

    /// One thing the app can do: where it lives (`go`) and how to do it.
    public struct Item: Sendable, Equatable {
        public let id: String
        public let group: String
        public let go: String
        public let title: String
        public let how: String
    }

    public struct Tip: Sendable, Equatable {
        public let id: String
        public let title: String
        public let text: String
    }

    /// How far one group is: its items in order, with whether each was done.
    public struct Progress: Sendable {
        public let group: Group
        public let items: [(item: Item, done: Bool)]

        public var count: Int { items.filter { $0.done }.count }
        public var complete: Bool { count == items.count }
    }

    private struct Loaded: Sendable {
        var groups: [Group] = []
        var items: [Item] = []
        var tips: [Tip] = []
    }

    private static let loaded: Loaded = {
        do {
            let root = try Shared.json("guide/guide.json")
            func s(_ n: JSONValue, _ key: String) -> String { n[key]?.text ?? "" }
            var all = Loaded()
            all.groups = (root["groups"]?.array ?? []).map { Group(id: s($0, "id"), name: s($0, "name"), done: s($0, "done")) }
            all.items = (root["items"]?.array ?? []).map {
                Item(id: s($0, "id"), group: s($0, "group"), go: s($0, "go"), title: s($0, "title"), how: s($0, "how"))
            }
            all.tips = (root["tips"]?.array ?? []).map { Tip(id: s($0, "id"), title: s($0, "title"), text: s($0, "text")) }
            return all
        } catch {
            fatalError("The guide cannot be read: \(error)")
        }
    }()

    public static var groups: [Group] { loaded.groups }
    public static var items: [Item] { loaded.items }
    public static var tips: [Tip] { loaded.tips }

    static func has(_ id: String) -> Bool { items.contains { DotnetText.ordinalEquals($0.id, id) } }
}

extension Desk {
    /// A setting's ids: split on `,`, the empty parts dropped.
    func guideIds(_ name: String) throws -> [String] {
        DotnetText.split(try setting(name), ",").filter { !$0.isEmpty }
    }

    /// The ids of what the editor has done, in the order done (setting `guide-done`).
    public func done() throws -> [String] {
        var seen = Set<Units>()
        var ids: [String] = []
        for id in try guideIds("guide-done") where Guide.has(id) {
            if seen.insert(Units(id)).inserted { ids.append(id) }
        }
        return ids
    }

    /// Records that a thing was done. True the first time, for an id the guide has.
    @discardableResult
    public func did(_ id: String) throws -> Bool {
        if !Guide.has(id) { return false }
        var ids = try done()
        if ids.contains(where: { DotnetText.ordinalEquals($0, id) }) { return false }
        ids.append(id)
        try set("guide-done", ids.joined(separator: ","))
        return true
    }

    /// Every group in order, with its items and whether each was done.
    public func proficiency() throws -> [Guide.Progress] {
        let ticked = Set(try done().map { Units($0) })
        return Guide.groups.map { g -> Guide.Progress in
            let items = Guide.items.filter { DotnetText.ordinalEquals($0.group, g.id) }
            return Guide.Progress(group: g, items: items.map { (item: $0, done: ticked.contains(Units($0.id))) })
        }
    }

    /// The next step to offer: the first item of the first group that is not done, or nil when set up.
    public func nextStep() throws -> Guide.Item? {
        guard let first = Guide.groups.first?.id else { return nil }
        let ticked = Set(try done().map { Units($0) })
        return Guide.items.first { DotnetText.ordinalEquals($0.group, first) && !ticked.contains(Units($0.id)) }
    }

    /// Ticks what the newsroom has plainly done already, so an editor who was here before the
    /// guide does not start at nothing (guide.md 2.2). Returns how many were newly ticked.
    @discardableResult
    public func catchUp() throws -> Int {
        let sample = "%." + Sample.suffix + "/%"
        var found: [String] = []
        let model = try setting("model")
        var directory: ObjCBool = false
        if !model.isEmpty && FileManager.default.fileExists(atPath: model, isDirectory: &directory) && !directory.boolValue {
            found.append("model")
        }
        if try setting("sources-setup") == "done" { found.append("beat") }
        if try !read("SELECT 1 FROM articles WHERE url NOT LIKE $p0 LIMIT 1", sample, map: { _ in 1 }).isEmpty { found.append("refresh") }
        if try !read("SELECT 1 FROM cases WHERE model<>$p0 LIMIT 1", Sample.model, map: { _ in 1 }).isEmpty { found.append("investigate") }
        if try !read("SELECT 1 FROM links WHERE status<>'new' LIMIT 1", map: { _ in 1 }).isEmpty { found.append("judge") }
        if try !read("SELECT 1 FROM learned_patterns LIMIT 1", map: { _ in 1 }).isEmpty { found.append("learn") }
        if try followsEnforcement() { found.append("enforcement") }
        if try !ownTopics().isEmpty { found.append("topic") }
        if try !read("SELECT 1 FROM packs LIMIT 1", map: { _ in 1 }).isEmpty { found.append("pack-import") }
        if try !setting("last-backup").isEmpty { found.append("backup") }
        if try !read("SELECT 1 FROM cases WHERE status='Published' AND model<>$p0 LIMIT 1", Sample.model, map: { _ in 1 }).isEmpty {
            found.append("publish")
        }
        var fresh = 0
        for id in found {
            if try did(id) { fresh += 1 }
        }
        return fresh
    }

    /// Whether tips are shown (setting `guide-tips`, `off` when not).
    public func tips() throws -> Bool { try setting("guide-tips") != "off" }

    public func setTips(_ on: Bool) throws { try set("guide-tips", on ? "" : "off") }

    /// The tip to show now, or nil: nil when tips are off, when the guide has no such tip, or
    /// when it was shown before. Taking a tip records it as shown (setting `guide-seen`).
    public func takeTip(_ id: String) throws -> Guide.Tip? {
        guard try tips(), let tip = Guide.tips.first(where: { DotnetText.ordinalEquals($0.id, id) }) else { return nil }
        var seen = try guideIds("guide-seen")
        if seen.contains(where: { DotnetText.ordinalEquals($0, id) }) { return nil }
        seen.append(id)
        try set("guide-seen", seen.joined(separator: ","))
        return tip
    }

    /// The first start of a new newsroom. True once, when the desk was never welcomed and holds
    /// no case and no article: the app then opens the sample. Every call records the welcome
    /// (setting `welcomed`), so a newsroom that already has work is never given the sample.
    public func welcome() throws -> Bool {
        if try !setting("welcomed").isEmpty { return false }
        try set("welcomed", "yes")
        let noCase = try cases().isEmpty
        let noArticle = try articles().isEmpty
        return noCase && noArticle
    }

    /// How much the newsroom holds: its sources, passages, facts and parties.
    public func kept() throws -> (sources: Int, passages: Int, facts: Int, parties: Int) {
        func count(_ table: String) throws -> Int {
            try read("SELECT COUNT(*) FROM \(table)", map: { $0.int(0) }).first ?? 0
        }
        return (sources: try count("articles"), passages: try count("passages"), facts: try count("facts"), parties: try count("actors"))
    }

    /// Whether a case is the fictional sample: nothing done in it is learned or kept (guide.md 4).
    public func isSample(_ caseId: Int64) throws -> Bool {
        try !read("SELECT 1 FROM cases WHERE id=$p0 AND model=$p1", caseId, Sample.model, map: { _ in 1 }).isEmpty
    }
}
