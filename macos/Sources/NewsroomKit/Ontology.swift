// The model of the world facts are stated in (shared/ontology, shared/spec/research.md 6.1;
// windows/Newsroom/Ontology.cs): a tree of relations, the wordings that name them, kinds of
// party and industries. Loaded once from the shared files bundled with NewsroomKit.
import Foundation

public enum Ontology {
    public struct Relation: Sendable, Equatable {
        public let key: String
        public let phrase: String
        public let parent: String
        public let family: String
    }

    public struct Kind: Sendable, Equatable {
        public let key: String
        public let base: String
        public let subkinds: [String]
    }

    private struct Loaded: Sendable {
        let relations: [Relation]
        let byKey: [String: Relation]
        let wordings: [String: [String]]
        let kinds: [Kind]
        let industries: [String]
        /// For each given name in nicknames.json, the groups that hold it, by index.
        let nickGroups: [String: Set<Int>]
        /// Each relation's key and the keys above it, nearest first, as `under` walks them.
        let lineage: [String: [String]]
    }

    private static let loaded: Loaded = load()

    private static func file(_ name: String) -> JSONValue {
        do {
            return try Shared.json("ontology/" + name)
        } catch {
            fatalError("Missing ontology file \(name): \(error)")
        }
    }

    private static func load() -> Loaded {
        let relations = (file("relations.json")["relations"]?.array ?? []).map { n in
            Relation(key: n["key"]?.text ?? "", phrase: n["phrase"]?.text ?? "", parent: n["parent"]?.text ?? "", family: n["family"]?.text ?? "")
        }
        var byKey: [String: Relation] = [:]
        for r in relations { byKey[r.key] = r }
        var wordings: [String: [String]] = [:]
        for m in file("synonyms.json").members ?? [] {
            if let a = m.value.array {
                wordings[m.key] = a.map(\.text)
            } else {
                wordings[m.key] = [m.value.text]
            }
        }
        let kinds = (file("kinds.json")["kinds"]?.array ?? []).map { n in
            Kind(key: n["key"]?.text ?? "", base: n["base"]?.text ?? "", subkinds: (n["subkinds"]?.array ?? []).map(\.text))
        }
        let industries = (file("industries.json")["industries"]?.array ?? []).map(\.text)
        var lineage: [String: [String]] = [:]
        for key in byKey.keys {
            var line: [String] = []
            var at = byKey[key]
            // A loop in the tree would never end the walk; it stops once every relation is listed.
            while let r = at, line.count <= relations.count {
                line.append(r.key)
                at = r.parent.isEmpty ? nil : byKey[r.parent]
            }
            lineage[key] = line
        }
        var nickGroups: [String: Set<Int>] = [:]
        for (g, group) in (file("nicknames.json")["nicknames"]?.array ?? []).enumerated() {
            for name in group.array ?? [] { nickGroups[name.text, default: []].insert(g) }
        }
        return Loaded(relations: relations, byKey: byKey, wordings: wordings, kinds: kinds, industries: industries, nickGroups: nickGroups, lineage: lineage)
    }

    /// Every relation, in file order.
    public static var relations: [Relation] { loaded.relations }
    public static var kinds: [Kind] { loaded.kinds }
    public static var industries: [String] { loaded.industries }

    /// Words that open a wording without changing the relation ("has allegedly paid").
    static let lead: Set<String> = [
        "has", "have", "had", "was", "were", "is", "are", "been", "be", "being", "the", "a", "an",
        "allegedly", "reportedly", "apparently", "also", "later", "then", "previously", "formerly",
        "once", "publicly", "secretly", "quietly", "repeatedly", "personally", "directly", "indirectly",
    ]

    public static func get(_ key: String) -> Relation? { loaded.byKey[key] }

    /// The top-level families: relations with no parent, in file order.
    public static var families: [String] { loaded.relations.filter { $0.parent.isEmpty }.map(\.key) }

    /// The family at the top of a relation's branch; unknown relations are `other`.
    public static func top(_ key: String) -> String {
        guard var at = get(key) else { return "other" }
        var guardCount = 0
        while !at.parent.isEmpty && guardCount < 16, let up = loaded.byKey[at.parent] {
            at = up
            guardCount += 1
        }
        return at.key
    }

    /// True when the relation is the ancestor itself or sits anywhere beneath it.
    public static func under(_ key: String, _ ancestor: String) -> Bool {
        guard let line = loaded.lineage[key] else { return false }
        for k in line where k == ancestor { return true }
        return false
    }

    static let notWordRx = Rx(#"[^\p{L}\p{N}]+"#)

    /// True when two person names could name one person (patterns.md 4.3): both have a given name
    /// and the same surname, they are not the same name, the first given names agree, and every
    /// further given name of the one with fewer agrees, in order, with one of the other's.
    public static func namesFit(_ a: String, _ b: String) -> Bool {
        let ta = norm(a).split(separator: " ").map(String.init), tb = norm(b).split(separator: " ").map(String.init)
        guard ta.count >= 2, tb.count >= 2, ta.last == tb.last, ta != tb else { return false }
        let (s, l) = tb.count < ta.count ? (Array(tb.dropLast()), Array(ta.dropLast())) : (Array(ta.dropLast()), Array(tb.dropLast()))
        guard givenAgree(s[0], l[0]) else { return false }
        var at = 0
        for name in s.dropFirst() {
            at += 1
            while at < l.count && !givenAgree(name, l[at]) { at += 1 }
            if at >= l.count { return false }
        }
        return true
    }

    /// Two given names agree: equal, one is the other's initial, or some nickname group holds both.
    static func givenAgree(_ x: String, _ y: String) -> Bool {
        if x == y || (x.unicodeScalars.count == 1 && y.unicodeScalars.starts(with: x.unicodeScalars))
            || (y.unicodeScalars.count == 1 && x.unicodeScalars.starts(with: y.unicodeScalars)) { return true }
        guard let gx = loaded.nickGroups[x], let gy = loaded.nickGroups[y] else { return false }
        return !gx.isDisjoint(with: gy)
    }

    /// Lower case, runs of anything but letters and digits as one space, trimmed.
    public static func norm(_ s: String) -> String {
        DotnetText.trim(notWordRx.replace(DotnetText.lowerInvariant(s), " "))
    }

    /// The relation a wording names. A relation key or a known wording wins; then the same with
    /// leading auxiliaries and adverbs removed; then the family given with it; then `other`.
    /// When a wording names more than one relation, the one in the given family is chosen, else
    /// the first.
    public static func map(_ wording: String, _ family: String) -> String {
        var w = norm(wording)
        var pass = 0
        while pass < 2 && !w.isEmpty {
            let asKey = w.replacingOccurrences(of: " ", with: "_")
            if loaded.byKey[asKey] != nil { return asKey }
            if let keys = loaded.wordings[w], let first = keys.first {
                return keys.first { top($0) == family } ?? first
            }
            var words = DotnetText.split(w, " ")
            while words.count > 1 && lead.contains(words[0]) { words.removeFirst() }
            w = words.joined(separator: " ")
            pass += 1
        }
        if let r = get(family), r.parent.isEmpty { return family }
        return "other"
    }

    /// The base party kind (person, organization, place, thing, event) of a kind.
    public static func baseOf(_ kind: String) -> String {
        kinds.first { $0.key == kind }?.base ?? "thing"
    }

    /// A finer kind as `kind` or `kind/sub-kind`, when it is in the kinds file and its base is the
    /// party's kind; an unknown sub-kind is dropped, anything else gives "".
    public static func fine(_ type: String, _ partyKind: String) -> String {
        let parts = DotnetText.splitOnce(DotnetText.lowerInvariant(DotnetText.trim(type)), "/")
        let head = DotnetText.trim(parts[0])
        guard let kind = kinds.first(where: { $0.key == head }), kind.base == partyKind else { return "" }
        let sub = parts.count > 1 ? DotnetText.trim(parts[1]) : ""
        return !sub.isEmpty && kind.subkinds.contains(sub) ? kind.key + "/" + sub : kind.key
    }
}
