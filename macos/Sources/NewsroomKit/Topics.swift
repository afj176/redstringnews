// An editor's own topics, and the ones the newsroom's cases suggest (shared/spec/sources.md 3.3a;
// windows/Newsroom/Topics.cs). The topics that come with the app are a short list; a beat is
// whatever its editor says it is.
import Foundation

public enum Topics {
    /// A topic the model suggested, and its one sentence of why (sources.md 3.3b).
    public struct Idea: Sendable, Equatable {
        public let topic: Topic
        public let why: String
    }

    /// As `label`, with `most` in place of 40.
    static func clean(_ text: String, _ most: Int) -> String { Harvest.clean(text, most) }

    /// A label as it is kept: every run of whitespace one space, trimmed, at most 40 units.
    public static func label(_ text: String) -> String { clean(text, 40) }

    static func lines(_ items: [String]) -> String {
        let lines = items.map { clean($0, 160) }.filter { !$0.isEmpty }.map { "- " + $0 }
        return lines.isEmpty ? "- (none)" : lines.joined(separator: "\n")
    }

    /// What the model is asked: the topics followed, the cases and the wire's headlines, each a list.
    public static func question(_ have: [String], _ cases: [String], _ headlines: [String]) throws -> String {
        var prompt = try Prompts.text("topics-suggest.txt")
        prompt = DotnetText.replace(prompt, "{{have}}", lines(have))
        prompt = DotnetText.replace(prompt, "{{cases}}", lines(cases))
        prompt = DotnetText.replace(prompt, "{{headlines}}", lines(headlines))
        return prompt
    }

    /// The model's answer, read with care: each label that makes a topic not among `have`, once,
    /// with its why (at most 160 units); at most 6. An answer that is not the JSON asked for
    /// gives none.
    public static func read(_ answer: String, _ have: [Topic]) -> [Idea] {
        var ideas: [Idea] = []
        guard let root = try? DotnetJSON.parse(answer), root.members != nil, let list = root["topics"]?.array else { return ideas }
        var keys = Set(have.map { Units($0.key) })
        for item in list {
            if ideas.count == 6 { break }
            guard item.members != nil, let label = item["label"]?.string else { continue }
            guard let topic = own(label), keys.insert(Units(topic.key)).inserted else { continue }
            ideas.append(Idea(topic: topic, why: clean(item["why"]?.string ?? "", 160)))
        }
        return ideas
    }

    /// Asks the model which topics the newsroom's cases and wire point to (sources.md 3.3b), and
    /// keeps them. Returns the ideas that were not kept before.
    public static func ask(_ desk: Desk, _ models: any ChatModel, log: @escaping @Sendable (String) -> Void) async throws -> [Idea] {
        let material = try desk.topicMaterial()
        if material.cases.isEmpty && material.headlines.isEmpty { return [] }
        try await models.ready(try desk.setting("model"), progress: log)
        log("Looking for topics in your cases and wire…")
        let have = try desk.allTopics()
        let answer = try await models.chat(system: try Prompts.text("topics-system.txt"),
                                           prompt: try question(have.map(\.label), material.cases, material.headlines),
                                           schema: try Prompts.text("topics-schema.json"), maxTokens: 600)
        let ideas = read(answer, have)
        let before = try desk.topicIdeas()
        let known = Set(before.map { Units($0.topic.key) })
        let fresh = ideas.filter { !known.contains(Units($0.topic.key)) }
        try desk.keepTopicIdeas(fresh + before)
        return fresh
    }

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

    /// What the model reads to suggest topics (sources.md 3.3b): the titles of the first 20 cases,
    /// and of the first 40 articles that are not confidential. The sample is left out of both.
    public func topicMaterial() throws -> (cases: [String], headlines: [String]) {
        let secret = Set(try read("SELECT article FROM source_info WHERE confidential=1", map: { $0.int64(0) }))
        let sample = "." + Sample.suffix + "/"
        let titles = try cases().filter { !DotnetText.ordinalEquals($0.model, Sample.model) }.prefix(20).map { $0.draft.title }
        let headlines = try articles().filter { !secret.contains($0.id) && !DotnetText.containsOrdinal($0.url, sample) }
            .prefix(40).map { $0.title }
        return (cases: Array(titles), headlines: Array(headlines))
    }

    /// The model's ideas still on offer (setting `topic-ideas`): those that make a topic the desk
    /// does not have, each once.
    public func topicIdeas() throws -> [Topics.Idea] {
        var ideas: [Topics.Idea] = []
        let stored = try setting("topic-ideas", "[]")
        guard let list = (try? DotnetJSON.parse(stored))?.array else { return ideas }
        var keys = Set(try allTopics().map { Units($0.key) })
        for item in list {
            guard item.members != nil, let label = item["label"]?.string, let topic = Topics.own(label),
                  keys.insert(Units(topic.key)).inserted else { continue }
            ideas.append(Topics.Idea(topic: topic, why: item["why"]?.string ?? ""))
        }
        return ideas
    }

    /// Keeps the model's ideas, the first 12.
    public func keepTopicIdeas(_ ideas: [Topics.Idea]) throws {
        let kept = ideas.prefix(12).map { JSONValue.obj(("label", .string($0.topic.label)), ("why", .string($0.why))) }
        try set("topic-ideas", DotnetJSON.encode(.array(Array(kept))))
    }

    /// Why a suggested topic was suggested: the model's sentence, or empty.
    public func topicReason(_ key: String) throws -> String {
        try topicIdeas().first { DotnetText.ordinalEquals($0.topic.key, key) }?.why ?? ""
    }

    /// Topics suggested and not followed yet: the model's ideas (sources.md 3.3b), then those the
    /// facts suggest (3.3a), each once, at most 6.
    public func suggestedTopics() throws -> [Topic] {
        var seen = Set<Units>()
        var topics: [Topic] = []
        for t in try topicIdeas().map(\.topic) + (try factTopics()) where topics.count < 6 {
            if seen.insert(Units(t.key)).inserted { topics.append(t) }
        }
        return topics
    }

    func factTopics() throws -> [Topic] {
        let industries = try read(
            "SELECT CASE WHEN f.object<>0 THEN a.name ELSE f.value END FROM facts f LEFT JOIN actors a ON a.id=f.object "
                + "WHERE f.relation='in_industry' AND f.status<>'rejected' "
                + "AND f.source NOT IN (SELECT article FROM source_info WHERE confidential=1) "
                + "AND f.source NOT IN (SELECT id FROM articles WHERE url LIKE $p0) ORDER BY f.id",
            "%." + Sample.suffix + "/%",
            map: { r in r.isNull(0) ? "" : r.string(0) }
        )
        return Topics.suggest(industries, try allTopics())
    }
}
