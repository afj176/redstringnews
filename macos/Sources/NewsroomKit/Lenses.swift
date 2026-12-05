// The questions an investigator asks (shared/spec/packs.md 5; windows/Newsroom/Lenses.cs): lenses
// ("who really owns it?") crossed with domains (an industry, a kind of institution, a kind of
// ownership, a kind of place). For a case, the questions that touch its parties become research
// steps, each naming the tool to ask.
import Foundation

public enum Lenses {
    public struct Lens: Sendable {
        public let id: String
        public let ask: String
        public let kinds: [String]
        public let groups: [String]
        public let tool: String
        public let argument: String
    }

    public struct Domain: Sendable {
        public let id: String
        public let group: String
        public let name: String
        public let words: String
        public let when: [String]
    }

    public struct Question: Sendable {
        public let party: Int64
        public let lens: String
        public let domain: String
        public let text: String
        public let tool: String
        public let argument: String
    }

    /// The kinds of domain.
    public static let groups = ["industry", "institution", "ownership", "place"]

    /// The research tools a lens may send its question to (the investigator's own).
    public static let tools = [
        "web", "known", "timeline", "statements", "mentions", "courts", "spending", "donations", "lobbying", "companies", "filings",
        "offshore", "sanctions", "nonprofits", "rules", "government", "documents", "history", "ties", "wiki", "profile", "domain",
        "place", "papers", "figures", "quotes", "coverage", "leads",
    ]

    /// At most this many questions are asked for a case.
    public static let most = 8

    static let loaded: (lenses: [Lens], domains: [Domain]) = {
        do {
            let lenses = try readLenses(try Shared.json("lenses/lenses.json")["lenses"], "")
            let industries = Ontology.industries.map { i in
                Domain(id: "industry." + slug(i), group: "industry", name: i, words: i + " businesses", when: ["industry " + i])
            }
            return (lenses, industries + (try readDomains(try Shared.json("lenses/domains.json")["domains"], "")))
        } catch {
            fatalError("The lens files cannot be read: \(error)")
        }
    }()

    /// The lenses of `shared/lenses/lenses.json`, in order.
    public static var all: [Lens] { loaded.lenses }

    /// Every industry of the ontology, then the domains of `shared/lenses/domains.json`.
    public static var domains: [Domain] { loaded.domains }

    /// Lower case, every run of characters other than `a`–`z` and `0`–`9` one `-`, trimmed of `-`.
    static func slug(_ s: String) -> String {
        var out: [UInt16] = []
        var dash = false
        for u in DotnetText.lowerInvariant(s).utf16 {
            if (u >= 0x61 && u <= 0x7A) || (u >= 0x30 && u <= 0x39) {
                if dash && !out.isEmpty { out.append(0x2D) }
                dash = false
                out.append(u)
            } else {
                dash = true
            }
        }
        return DotnetText.string(out)
    }

    static let idRx = Rx(#"^[a-z0-9]+([.-][a-z0-9]+)*$"#)
    static let whenRx = Rx(#"^(industry|fine|kind) \S.*$|^name has \S.*$"#)

    static func string(_ n: JSONValue, _ key: String, _ what: String) throws -> String? {
        guard let v = n[key], !v.isNull else { return nil }
        guard let s = v.string else { throw NewsroomError.invalidData("\(what) has a \(key) that is not text") }
        return s
    }

    static func text(_ n: JSONValue, _ key: String, _ what: String) throws -> String {
        let s = DotnetText.trim(try string(n, key, what) ?? "")
        if s.isEmpty { throw NewsroomError.invalidData("\(what) has no \(key)") }
        return s
    }

    static func words(_ n: JSONValue, _ key: String, _ what: String) throws -> [String] {
        guard let v = n[key], !v.isNull else { return [] }
        guard let a = v.array else { throw NewsroomError.invalidData("\(what) has a \(key) that is not a list") }
        return try a.map { x in
            guard let s = x.string else { throw NewsroomError.invalidData("\(what) lists a \(key) that is not text") }
            return s
        }
    }

    static func id(_ n: JSONValue, _ prefix: String, _ what: String) throws -> String {
        let s = try text(n, "id", what)
        if !idRx.isMatch(s) || !DotnetText.startsWithOrdinal(s, prefix) {
            throw NewsroomError.invalidData("\(what) id \(s) must start with \(prefix)")
        }
        return s
    }

    static func items(_ list: JSONValue?, _ what: String) throws -> [JSONValue] {
        guard let list, !list.isNull else { return [] }
        guard let a = list.array else { throw NewsroomError.invalidData("The \(what) must be a list") }
        return a
    }

    static func has(_ list: [String], _ s: String) -> Bool { list.contains { DotnetText.ordinalEquals($0, s) } }

    /// Lenses from a JSON list; every id starts with `prefix`.
    public static func readLenses(_ list: JSONValue?, _ prefix: String) throws -> [Lens] {
        var lenses: [Lens] = []
        for n in try items(list, "lenses") {
            let lens = Lens(id: try id(n, prefix, "A lens"), ask: try text(n, "ask", "A lens"), kinds: try words(n, "kinds", "A lens"),
                            groups: try words(n, "groups", "A lens"), tool: try text(n, "tool", "A lens"), argument: try text(n, "argument", "A lens"))
            if !has(tools, lens.tool) || lens.groups.contains(where: { !has(groups, $0) })
                || !(DotnetText.containsOrdinal(lens.ask, "{party}") || DotnetText.containsOrdinal(lens.ask, "{domain}")) {
                throw NewsroomError.invalidData("Lens \(lens.id) names an unknown tool or group, or neither {party} nor {domain}")
            }
            if lenses.contains(where: { DotnetText.ordinalEquals($0.id, lens.id) }) {
                throw NewsroomError.invalidData("Lens listed twice: " + lens.id)
            }
            lenses.append(lens)
        }
        return lenses
    }

    /// Domains from a JSON list; every id starts with `prefix`.
    public static func readDomains(_ list: JSONValue?, _ prefix: String) throws -> [Domain] {
        var domains: [Domain] = []
        for n in try items(list, "domains") {
            let d = Domain(id: try id(n, prefix, "A domain"), group: try text(n, "group", "A domain"), name: try text(n, "name", "A domain"),
                           words: try text(n, "words", "A domain"), when: try words(n, "when", "A domain"))
            if !has(groups, d.group) || d.when.isEmpty || d.when.contains(where: { !whenRx.isMatch($0) }) {
                throw NewsroomError.invalidData("Domain \(d.id) has an unknown group or test")
            }
            if domains.contains(where: { DotnetText.ordinalEquals($0.id, d.id) }) {
                throw NewsroomError.invalidData("Domain listed twice: " + d.id)
            }
            domains.append(d)
        }
        return domains
    }

    static func fits(_ lens: Lens, _ d: Domain) -> Bool { lens.groups.isEmpty || has(lens.groups, d.group) }

    /// How many questions the lenses ask across all the domains: each lens in each domain it fits.
    public static func crossing(_ lenses: [Lens], _ domains: [Domain]) -> Int {
        lenses.reduce(0) { n, l in n + domains.filter { fits(l, $0) }.count }
    }

    /// `\p{L}` or `\p{N}` for one UTF-16 unit, as .NET's regex classes see it (a surrogate is neither).
    static func letterOrDigit(_ u: UInt16) -> Bool {
        if u < 0x80 {
            return (u >= 0x61 && u <= 0x7A) || (u >= 0x41 && u <= 0x5A) || (u >= 0x30 && u <= 0x39)
        }
        guard let scalar = Unicode.Scalar(u) else { return false }
        switch scalar.properties.generalCategory {
        case .uppercaseLetter, .lowercaseLetter, .titlecaseLetter, .modifierLetter, .otherLetter,
             .decimalNumber, .letterNumber, .otherNumber:
            return true
        default:
            return false
        }
    }

    /// Lower case, every run of characters other than letters and digits one space, with a space either side.
    static func spaced(_ s: String) -> [UInt16] {
        var out: [UInt16] = [0x20]
        var gap = false
        for u in DotnetText.lowerInvariant(s).utf16 {
            if letterOrDigit(u) {
                if gap && out.count > 1 { out.append(0x20) }
                gap = false
                out.append(u)
            } else {
                gap = true
            }
        }
        out.append(0x20)
        return out
    }

    static func equalsIgnoreCase(_ a: String, _ b: String) -> Bool {
        DotnetText.length(a) == DotnetText.length(b) && DotnetText.startsWithIgnoreCase(a, b)
    }

    /// Whether the party belongs to the domain: any one of its tests holds. `name` is the party's
    /// name spaced.
    static func belongs(_ d: Domain, _ party: Int64, _ name: [UInt16], _ c: Patterns.Context) -> Bool {
        for w in d.when {
            if DotnetText.startsWithOrdinal(w, "name has ") {
                if DotnetText.indexOfOrdinal(name, spaced(DotnetText.substring(w, from: 9))) >= 0 { return true }
                continue
            }
            let u = Array(w.utf16)
            guard let space = u.firstIndex(of: 0x20) else { continue }
            let test = DotnetText.string(u[..<space])
            let value = DotnetText.string(u[(space + 1)...])
            let ok: Bool
            switch test {
            case "industry":
                ok = c.touching(party).contains { f in
                    f.subject == party && f.relation == "in_industry" && (equalsIgnoreCase(f.objectName, value) || equalsIgnoreCase(f.value, value))
                }
            case "fine":
                let k = c.fine(party)
                ok = DotnetText.ordinalEquals(k, value) || DotnetText.startsWithOrdinal(k, value + "/")
            default:
                ok = DotnetText.ordinalEquals(c.kind(party), value)
            }
            if ok { return true }
        }
        return false
    }

    /// A name with `'s`, or only `'` when it ends in s.
    static func possessive(_ name: String) -> String {
        let last = name.utf16.last
        return last == 0x73 || last == 0x53 ? name + "'" : name + "'s"
    }

    /// The case's questions (packs.md 5.3): for each case party, in order of first appearance in
    /// the case's facts, the lenses of its domains, then the lenses for every party, each only when
    /// it fits the party's kind; then a round from party to party until `most` are asked, each tool
    /// and argument, and each question, once.
    public static func ask(_ c: Patterns.Context, _ lenses: [Lens], _ domains: [Domain]) -> [Question] {
        var parties: [Int64] = []
        var known = Set<Int64>()
        for f in c.inCase {
            for p in f.object > 0 ? [f.subject, f.object] : [f.subject] where known.insert(p).inserted {
                parties.append(p)
            }
        }
        let ordered = lenses.filter { !$0.groups.isEmpty } + lenses.filter { $0.groups.isEmpty }
        var lists: [[Question]] = []
        for p in parties {
            let name = c.graph.names[p] ?? ""
            let kind = c.kind(p)
            let spacedName = spaced(name)
            let mine = domains.filter { belongs($0, p, spacedName, c) }
            var list: [Question] = []
            func fill(_ s: String, _ d: Domain?) -> String {
                DotnetText.replace(DotnetText.replace(DotnetText.replace(s, "{party}'s", possessive(name)), "{party}", name), "{domain}", d?.words ?? "")
            }
            // The lenses of the party's own domains come first, then those for every party.
            for lens in ordered {
                if !lens.kinds.isEmpty && !has(lens.kinds, kind) { continue }
                if DotnetText.containsOrdinal(lens.ask, "{domain}") || DotnetText.containsOrdinal(lens.argument, "{domain}") {
                    for d in mine where fits(lens, d) {
                        list.append(Question(party: p, lens: lens.id, domain: d.id, text: fill(lens.ask, d), tool: lens.tool, argument: fill(lens.argument, d)))
                    }
                } else if lens.groups.isEmpty || mine.contains(where: { fits(lens, $0) }) {
                    list.append(Question(party: p, lens: lens.id, domain: "", text: fill(lens.ask, nil), tool: lens.tool, argument: fill(lens.argument, nil)))
                }
            }
            lists.append(list)
        }
        var asked: [Question] = []
        var seen = Set<Units>()
        var round = 0
        while asked.count < most && lists.contains(where: { round < $0.count }) {
            for list in lists {
                if asked.count >= most || round >= list.count { continue }
                let q = list[round]
                let argument = Desk.followUpArgument(q.tool, q.argument)
                let tool = Units(q.tool + "\n" + DotnetText.lowerInvariant(argument))
                let text = Units("\t" + q.text)
                if DotnetText.length(argument) < 2 || seen.contains(tool) || seen.contains(text) { continue }
                seen.insert(tool)
                seen.insert(text)
                asked.append(q)
            }
            round += 1
        }
        return asked
    }
}
