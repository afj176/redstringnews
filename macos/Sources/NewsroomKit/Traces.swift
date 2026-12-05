// Two operators over what people leave behind besides facts (patterns.md 7.2; windows/Newsroom/Traces.cs):
// one picture pinned to two parties (`identity.same-photo`), and one misspelling in documents from
// separate sites (`share.typo`).

import Foundation

public enum Traces {
    /// A picture pinned to a party: its SHA-256 (lower-case hex) and the page it came from ("" when the editor added it).
    public struct Portrait: Sendable, Equatable {
        public let party: Int64
        public let sha: String
        public let page: String

        public init(party: Int64, sha: String, page: String) {
            self.party = party
            self.sha = sha
            self.page = page
        }
    }

    static func name(_ g: Connections.Graph, _ p: Int64) -> String { g.names[p] ?? "?" }

    static func lines(_ c: Patterns.Context, _ facts: [Int64]) -> String {
        var byId: [Int64: Fact] = [:]
        for f in c.graph.facts { byId[f.id] = f }
        return facts.map { Connections.line(byId[$0]!, c.titles) }.joined(separator: "\n")
    }

    /// The lowest fact id that names each party, as subject or object.
    static func lowestByParty(_ g: Connections.Graph) -> [Int64: Int64] {
        var lowest: [Int64: Int64] = [:]
        for f in g.facts {
            for p in f.object > 0 ? [f.subject, f.object] : [f.subject] {
                if let id = lowest[p], id <= f.id { continue }
                lowest[p] = f.id
            }
        }
        return lowest
    }

    static func ordinalLess(_ a: String, _ b: String) -> Bool {
        Array(a.utf16).lexicographicallyPrecedes(Array(b.utf16))
    }

    /// identity.same-photo: two parties with the same picture, at least one of them the case's, whose
    /// names are not one name written two ways.
    public static func samePhoto(_ kind: String, _ c: Patterns.Context) -> [Link] {
        let g = c.graph
        let lowest = lowestByParty(g)
        var groups: [String: [Portrait]] = [:]
        for p in c.portraits where lowest[p.party] != nil { groups[p.sha, default: []].append(p) }
        var links: [Link] = []
        for sha in groups.keys.sorted(by: ordinalLess) {
            var first: [Int64: Portrait] = [:]
            for p in groups[sha]! where first[p.party] == nil { first[p.party] = p }
            let parties = first.keys.sorted()
            for i in 0..<parties.count {
                for j in (i + 1)..<max(parties.count, i + 1) {
                    let a = parties[i], b = parties[j]
                    let na = name(g, a), nb = name(g, b)
                    if (!c.actors.contains(a) && !c.actors.contains(b)) || Ontology.norm(na) == Ontology.norm(nb) || Ontology.namesFit(na, nb) {
                        continue
                    }
                    func whereFrom(_ p: Portrait) -> String {
                        "picture \(String(p.sha.prefix(12)))" + (p.page != "" ? ", from \(p.page)" : ", added by the editor")
                    }
                    let facts: [Int64] = lowest[a]! == lowest[b]! ? [lowest[a]!] : [lowest[a]!, lowest[b]!]
                    links.append(Connections.make(
                        kind, "\(kind):same-photo:\(a)-\(b)",
                        "\(na) and \(nb) are shown with the same picture",
                        "One picture under two names: either it is pinned to the wrong subject, or one persona goes by both. Compare where each came from.\n\(na): \(whereFrom(first[a]!))\n\(nb): \(whereFrom(first[b]!))\n" + lines(c, facts),
                        facts, roundNet(1.2 * min(g.rarity(a), g.rarity(b)), 3)))
                }
            }
        }
        return links
    }

    static let siteRx = Rx("^[A-Za-z][A-Za-z0-9+.-]*://([^/:?#]+)")

    /// The site a source came from: the URL's host, lower-cased, without `www.`; `your files` for files; "" when unknown.
    public static func site(_ url: String) -> String {
        if DotnetText.lowerInvariant(String(url.prefix(5))) == "file:" { return "your files" }
        guard let m = siteRx.firstMatch(url) else { return "" }
        let host = DotnetText.lowerInvariant(m.group(1))
        return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    }

    /// share.typo: a case source and another source, from a different site, that contain the same
    /// known misspellings, each found in 2 to `rare` sources on file.
    public static func typo(_ kind: String, _ c: Patterns.Context, _ rare: Int) -> [Link] {
        let g = c.graph
        let misspelt = c.misspelt
        var count: [String: Int] = [:]
        for words in misspelt.values {
            for w in Set(words) { count[w, default: 0] += 1 }
        }
        var lowest: [Int64: Int64] = [:]
        for f in g.facts {
            if let id = lowest[f.source], id <= f.id { continue }
            lowest[f.source] = f.id
        }
        func title(_ id: Int64) -> String { c.titles[id] ?? "source \(id)" }
        func siteOf(_ id: Int64) -> String { c.articleOf(id).map { site($0.url) } ?? "" }
        let others = misspelt.keys.sorted()
        var links: [Link] = []
        for s in c.caseSources.sorted() {
            guard let mine = misspelt[s], lowest[s] != nil, siteOf(s) != "" else { continue }
            let telling = Set(mine.filter { count[$0]! >= 2 && count[$0]! <= rare })
            if telling.isEmpty { continue }
            for o in others {
                if o == s || (c.caseSources.contains(o) && o < s) || lowest[o] == nil { continue }
                let shared = Set(misspelt[o]!.filter(telling.contains)).sorted(by: ordinalLess)
                if shared.isEmpty || siteOf(o) == "" || siteOf(o) == siteOf(s) { continue }
                let quoted = shared.map { "“\($0)”" }.joined(separator: ", ")
                let facts: [Int64] = [lowest[s]!, lowest[o]!]
                var score = 0.0
                for w in shared { score += 1.0 / Double(count[w]! - 1) }
                links.append(Connections.make(
                    kind, "\(kind):typo:\(s)-\(o)",
                    "\(title(s)) and \(title(o)) share the misspelling\(shared.count == 1 ? "" : "s") \(quoted)",
                    "The same misspelling in documents from separate sites: one hand may have written both, or one copied the other.\n"
                        + shared.map { "“\($0)” for “\(Ontology.meantFor($0))”, in \(count[$0]!) sources on file" }.joined(separator: "\n") + "\n"
                        + lines(c, facts),
                    facts, roundNet(1.2 * min(1.0, score), 3)))
            }
        }
        return links
    }
}

extension Desk {
    /// Every picture pinned to a board subject, in any case, as the party it shows and its SHA-256.
    public func portraits() throws -> [Traces.Portrait] {
        let pinned = try read("SELECT name,file,page FROM figures WHERE file<>'' ORDER BY id") { r in
            (name: r.string(0), file: r.string(1), page: r.string(2))
        }
        var found: [Traces.Portrait] = []
        for (name, file, page) in pinned {
            var folder: ObjCBool = false
            guard FileManager.default.fileExists(atPath: file, isDirectory: &folder), !folder.boolValue, let party = try known(name) else { continue }
            found.append(Traces.Portrait(party: party.id, sha: DotnetText.hexLower(try SHA256Hasher.hash(file: file)), page: page))
        }
        return found
    }

    /// For each source on file, the known misspellings it contains (kept when the source is stored).
    public func misspelt() throws -> [Int64: [String]] {
        var map: [Int64: [String]] = [:]
        for (source, word) in try read("SELECT source,word FROM misspellings ORDER BY source,word", map: { r in (r.int64(0), r.string(1)) }) {
            map[source, default: []].append(word)
        }
        return map
    }
}
