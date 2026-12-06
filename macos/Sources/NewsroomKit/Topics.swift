// An editor's own topics, and the ones the newsroom's cases suggest (shared/spec/sources.md 3.3a;
// windows/Newsroom/Topics.cs). The topics that come with the app are a short list; a beat is
// whatever its editor says it is.
import Foundation

public enum Topics {
    /// A label as it is kept: every run of whitespace one space, trimmed, at most 40 units.
    public static func label(_ text: String) -> String { Harvest.clean(text, 40) }

    /// A label's slug: lower case, every run of characters other than a–z and 0–9 one hyphen,
    /// trimmed of hyphens.
    public static func slug(_ label: String) -> String {
        var units: [UInt16] = []
        var inRun = false
        for u in DotnetText.lowerInvariant(label).utf16 {
            if (u >= 0x61 && u <= 0x7A) || (u >= 0x30 && u <= 0x39) {
                units.append(u)
                inRun = false
            } else if !inRun {
                units.append(0x2D)
                inRun = true
            }
        }
        return DotnetText.trim(DotnetText.string(units), "-")
    }

    /// The topic an editor's own label makes, or nil when it has no letters or digits or is one
    /// of the app's topics (by key or by label, ignoring case). Its key is `own-` and the slug; it
    /// is searched for as the label, watched for as the slug's words with any whitespace between
    /// them, and names no agency.
    public static func own(_ text: String) -> Topic? {
        let label = Topics.label(text)
        let slug = Topics.slug(label)
        if slug.isEmpty { return nil }
        if Atlas.topics.contains(where: { DotnetText.ordinalEquals($0.key, slug) || Harvest.sameIgnoringCase($0.label, label) }) {
            return nil
        }
        return Topic(key: "own-" + slug, label: label, terms: [label], watch: DotnetText.replace(slug, "-", #"\s+"#),
                     federal: [], courts: false, govuk: label)
    }

    /// Topics a newsroom's own facts suggest: the industries its sources name, most named first,
    /// then by label in ordinal order; those that are already a topic (by key) or make none are
    /// left out; at most 6.
    public static func suggest(_ industries: [String], _ have: [Topic]) -> [Topic] {
        let keys = Set(have.map { Units($0.key) })
        var groups: [(topic: Topic, count: Int)] = []
        var byKey: [Units: Int] = [:]
        for text in industries {
            guard let t = own(text), !keys.contains(Units(t.key)) else { continue }
            if let g = byKey[Units(t.key)] {
                groups[g].count += 1
            } else {
                byKey[Units(t.key)] = groups.count
                groups.append((topic: t, count: 1))
            }
        }
        // A stable sort, as OrderByDescending then ThenBy.
        let sorted = groups.enumerated().sorted { a, b in
            if a.element.count != b.element.count { return a.element.count > b.element.count }
            if !DotnetText.ordinalEquals(a.element.topic.label, b.element.topic.label) {
                return DotnetText.ordinalLess(a.element.topic.label, b.element.topic.label)
            }
            return a.offset < b.offset
        }
        return sorted.prefix(6).map { $0.element.topic }
    }
}

extension Desk {
    /// The editor's own topics, in the order they were added (setting `own-topics`, a JSON array
    /// of labels).
    public func ownTopics() throws -> [Topic] {
        var labels: [String] = []
        let stored = try setting("own-topics", "[]")
        if let items = (try? DotnetJSON.parse(stored))?.array {
            // Not an array of texts: none.
            if items.allSatisfy({ $0.string != nil || $0.isNull }) { labels = items.map { $0.string ?? "" } }
        }
        var seen = Set<Units>()
        var topics: [Topic] = []
        for l in labels {
            if let t = Topics.own(l), seen.insert(Units(t.key)).inserted { topics.append(t) }
        }
        return topics
    }

    /// The app's topics, then the editor's own.
    public func allTopics() throws -> [Topic] { Atlas.topics + (try ownTopics()) }

    /// Adds an own topic; returns it, the one already there with its key, or nil when the label
    /// makes none.
    @discardableResult
    public func addOwnTopic(_ text: String) throws -> Topic? {
        guard let topic = Topics.own(text) else { return nil }
        var own = try ownTopics()
        if let there = own.first(where: { DotnetText.ordinalEquals($0.key, topic.key) }) { return there }
        own.append(topic)
        try set("own-topics", DotnetJSON.encode(JSONValue.strings(own.map(\.label))))
        return topic
    }

    /// Removes an own topic, from the beat too.
    public func removeOwnTopic(_ key: String) throws {
        let left = try ownTopics().filter { !DotnetText.ordinalEquals($0.key, key) }
        try set("own-topics", DotnetJSON.encode(JSONValue.strings(left.map(\.label))))
        let beat = DotnetText.split(try setting("beat-topics"), ",").filter { !$0.isEmpty && !DotnetText.ordinalEquals($0, key) }
        try set("beat-topics", beat.joined(separator: ","))
    }

    /// Topics this newsroom's facts suggest and it does not have yet (sources.md 3.3a).
    public func suggestedTopics() throws -> [Topic] {
        let industries = try read(
            "SELECT CASE WHEN f.object<>0 THEN a.name ELSE f.value END FROM facts f LEFT JOIN actors a ON a.id=f.object "
                + "WHERE f.relation='in_industry' AND f.status<>'rejected' "
                + "AND f.source NOT IN (SELECT article FROM source_info WHERE confidential=1) ORDER BY f.id",
            map: { r in r.isNull(0) ? "" : r.string(0) }
        )
        return Topics.suggest(industries, try allTopics())
    }
}
