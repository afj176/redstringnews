// Composite texts and small rules the pages share (spec/ui.md §5–§12). Plain Swift.
import Foundation

/// Palette names the views map to colours.
public enum Tone: String, Sendable {
    case ink, soft, muted, red, amber, green, blue, yarn
}

public enum Texts {
    // MARK: desk

    public static func deskIntro(articles: [Article], leads: [Lead], cases: [CaseFile]) -> String {
        if articles.isEmpty { return str("desk.banner.introEmpty") }
        let publishers = Set(leads.flatMap { $0.sources.map(\.domain) }).count
        let drafts = cases.filter { $0.status == "Review" }.count
        return str("desk.banner.intro", [
            "leads": plural("desk.plural.lead", leads.count),
            "publishers": plural("desk.plural.publisher", publishers),
            "drafts": plural("desk.plural.draft", drafts),
        ])
    }

    public static func statusWord(_ status: String) -> String {
        switch status {
        case "Review": return str("caseStatus.review")
        case "Published": return str("caseStatus.published")
        case "Shelved": return str("caseStatus.shelved")
        default: return status
        }
    }

    public static func caseTileStatus(_ c: CaseFile) -> String {
        if c.status == "Review" {
            return str("caseTile.statusReview", ["percent": c.factCheck, "done": c.checksDone, "total": 7])
        }
        return statusWord(c.status)
    }

    // MARK: case view chips

    public static func statusTone(_ status: String) -> Tone {
        status == "Published" ? .green : status == "Review" ? .red : .muted
    }

    public static func verifiedTone(_ percent: Int) -> Tone { percent >= 80 ? .green : percent >= 50 ? .amber : .muted }

    public static func legalChip(_ c: CaseFile) -> (String, Tone) {
        if c.meta.people.contains(where: { $0.legal == "flagged" }) { return (str("caseView.legal.flagged"), .red) }
        if c.legalClear {
            return c.meta.people.isEmpty ? (str("caseView.legal.noOne"), .muted) : (str("caseView.legal.cleared"), .green)
        }
        return (str("caseView.legal.pending"), .amber)
    }

    public static func rulingTone(_ state: String) -> Tone { state == "verified" ? .green : state == "disputed" ? .red : .amber }

    public static func rulingWord(_ state: String) -> String {
        state == "verified" ? str("ruling.verified") : state == "disputed" ? str("ruling.disputed") : str("ruling.unverified")
    }

    public static let rulings = ["unverified", "verified", "disputed"]
    public static let legals = ["pending", "cleared", "flagged"]

    public static func legalTone(_ legal: String) -> Tone { legal == "cleared" ? .green : legal == "flagged" ? .red : .amber }

    public static func kindName(_ kind: String) -> String {
        switch kind {
        case "person", "organization", "place", "event", "thing": return str("board.kind." + kind)
        default: return str("board.kind.thing")
        }
    }

    // MARK: review

    public static func blockers(_ c: CaseFile) -> String {
        var parts: [String] = []
        let left = 7 - c.checksDone
        if left > 0 { parts.append(str("review.blocker.checksLeft", ["n": left])) }
        let notCleared = c.meta.people.filter { $0.legal != "cleared" }.count
        if notCleared > 0 { parts.append(str("review.blocker.peopleNotCleared", ["n": notCleared])) }
        return parts.joined(separator: " · ")
    }

    /// Names found in claims + quotes + summary: `\b\p{Lu}\p{Ll}+(?: \p{Lu}\p{Ll}+){1,2}\b`, excluding
    /// names containing a known person and names that contain another found name; at most 6.
    public static func possibleNames(_ c: CaseFile) -> [String] {
        let text = c.draft.claims.map { $0.text + " " + $0.quote }.joined(separator: " ") + " " + c.draft.summary
        guard let re = try? NSRegularExpression(pattern: #"\b\p{Lu}\p{Ll}+(?: \p{Lu}\p{Ll}+){1,2}\b"#) else { return [] }
        let ns = text as NSString
        var found: [String] = []
        for m in re.matches(in: text, range: NSRange(location: 0, length: ns.length)) {
            let s = ns.substring(with: m.range)
            if !found.contains(s) { found.append(s) }
        }
        let known = c.meta.people.map(\.name)
        let kept = found.filter { name in
            !known.contains { name.range(of: $0, options: .caseInsensitive) != nil }
                && !found.contains { $0 != name && name.contains($0) }
        }
        return Array(kept.prefix(6))
    }

    // MARK: markdown export (§9.13); AppendLine writes CRLF.

    public static func caseMarkdown(_ c: CaseFile, article: (Int64) -> Article, figures: [Figure]) -> String {
        var md = ""
        func line(_ s: String = "") { md += s + "\r\n" }
        line("# " + c.draft.title)
        line()
        line(c.status + " · " + c.date + " · " + c.model)
        line()
        line(c.draft.summary)
        for (i, claim) in c.draft.claims.enumerated() {
            line()
            line("## " + claim.text)
            line()
            line("Ruling: " + c.meta.state(i))
            line()
            line("> " + claim.quote)
            line()
            line(article(claim.source).url)
        }
        line()
        line("## Open question")
        line(c.draft.openQuestion)
        let pictured = figures.filter(\.hasPicture)
        if !pictured.isEmpty {
            line()
            line("## Image credits")
            line()
            for f in pictured {
                let parts = [f.credit, f.license, f.origin, f.page].filter { !$0.isEmpty }.joined(separator: ", ")
                line("- \(f.name): " + parts + (f.confirmed ? "" : " (identity not confirmed)"))
            }
        }
        return md
    }

    // MARK: research log (§12)

    public static func runTone(_ state: String) -> Tone {
        switch state {
        case "Completed", "Graded": return .green
        case "Failed": return .red
        case "Working": return .amber
        default: return .muted
        }
    }

    public enum TraceLine: Equatable, Sendable {
        case excerpt(header: String, title: String, excerpt: String)
        case tool(String, String)
        case step(String)
        case note(String)
    }

    public static let toolKeys = [
        "web", "news", "open", "fetch", "archive", "search", "known", "read", "related", "timeline", "quotes",
        "statements", "mentions", "figures", "compare", "leads", "coverage", "media", "courts", "spending",
        "donations", "lobbying", "companies", "filings", "offshore", "sanctions", "nonprofits", "rules",
        "government", "documents", "history", "ties", "wiki", "profile", "domain", "place", "papers",
    ]
    /// Every research tool key (the investigator's tool table), including `images`.
    public static let allToolKeys = toolKeys + ["images"]

    public static func traceLine(_ line: String) -> TraceLine {
        if line.hasPrefix("{"), let data = line.data(using: .utf8),
           let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            func s(_ k: String) -> String {
                guard let v = obj[k], !(v is NSNull) else { return "" }
                if let n = v as? NSNumber, !(v is String) { return n.stringValue }
                return "\(v)"
            }
            return .excerpt(header: str("log.trace.excerptHeader", ["source": s("source"), "domain": s("Domain")]),
                            title: s("Title"), excerpt: s("excerpt"))
        }
        if let r = line.range(of: " · "), r.lowerBound > line.startIndex {
            let tool = String(line[..<r.lowerBound])
            if allToolKeys.contains(tool) { return .tool(tool, String(line[r.upperBound...])) }
        }
        if line.hasPrefix("Research ") || line.hasPrefix("Drafting") || line.hasPrefix("Correcting") { return .step(line) }
        return .note(line)
    }

    public static func traceLines(_ trace: String) -> [TraceLine] {
        trace.split(separator: "\n", omittingEmptySubsequences: true).map { traceLine(String($0)) }
    }

    // MARK: memory

    public static func hitKindLabel(_ kind: String) -> (String, Tone) {
        switch kind {
        case "party": return (str("memory.hit.party"), .red)
        case "fact": return (str("memory.hit.fact"), .blue)
        case "passage": return (str("memory.hit.passage"), .soft)
        default: return (str("memory.hit.source"), .green)
        }
    }

    public static let sourceKindKeys = ["wire", "web", "reference", "record", "document", "paper", "file"]

    public static func sourceKindLabel(_ key: String) -> String {
        sourceKindKeys.contains(key) ? str("sourceKind." + key) : str("sourceKind.fallback")
    }

    /// Singular kind label: the plural label with a trailing "s" removed ("Web page").
    public static func sourceKindSingular(_ key: String) -> String {
        let l = sourceKindLabel(key)
        return l.hasSuffix("s") ? String(l.dropLast()) : l
    }

    public enum Order: String, Sendable { case best, newest, oldest }

    public static func sorted(_ hits: [Hit], _ order: Order) -> [Hit] {
        switch order {
        case .best: return hits
        case .newest:
            return hits.enumerated().sorted { a, b in
                let da = Fmt.sortDate(a.element.date) ?? .distantPast, db = Fmt.sortDate(b.element.date) ?? .distantPast
                return da != db ? da > db : a.offset < b.offset
            }.map(\.element)
        case .oldest:
            let dated = hits.enumerated().filter { Fmt.sortDate($0.element.date) != nil }
                .sorted { a, b in
                    let da = Fmt.sortDate(a.element.date)!, db = Fmt.sortDate(b.element.date)!
                    return da != db ? da < db : a.offset < b.offset
                }.map(\.element)
            return dated + hits.filter { Fmt.sortDate($0.date) == nil }
        }
    }

    public static func factStatus(_ status: String) -> (String, Tone) {
        switch status {
        case "accepted": return (str("fact.status.checked"), .green)
        case "record": return (str("fact.status.record"), .blue)
        case "editor": return (str("fact.status.yours"), .green)
        default: return (str("fact.status.model"), .amber)
        }
    }

    /// Facts dated first by date ascending, undated last.
    public static func datedFirst(_ facts: [Fact]) -> [Fact] {
        facts.filter { !$0.date.isEmpty }.sorted { $0.date < $1.date } + facts.filter { $0.date.isEmpty }
    }

    /// Relation families for the party file (en.json party.family.*).
    public static func family(_ relation: String) -> String {
        switch relation {
        case "works_for", "owns", "founded", "related_to", "associate_of", "member_of", "leads", "part_of": return "tie"
        case "paid", "funded", "donated_to", "lobbied": return "money"
        case "contracted_with", "approved", "decided": return "favor"
        case "appointed", "regulates": return "power"
        case "investigated", "sued", "charged": return "scrutiny"
        case "warned", "knew_of": return "warning"
        case "denied": return "denial"
        case "said": return "statement"
        case "met_with", "communicated_with": return "contact"
        case "affected", "caused": return "harm"
        case "located_in": return "place"
        default: return "other"
        }
    }

    /// Registers that suit a party: people get four, organizations all eight.
    public static func registers(kind: String) -> [String] {
        kind == "person" ? ["donations", "filings", "sanctions", "offshore"]
            : ["spending", "donations", "lobbying", "companies", "nonprofits", "filings", "sanctions", "offshore"]
    }

    public static func partySummary(facts: Int, sources: Int, records: Int, checked: Int, cases: Int) -> String {
        str("party.summary", [
            "facts": facts, "sources": sources, "sourceWord": str(sources == 1 ? "party.word.source.one" : "party.word.source.other"),
            "records": records, "checked": checked, "cases": cases,
            "caseWord": str(cases == 1 ? "party.word.case.one" : "party.word.case.other"),
        ])
    }

    /// Initials for a face without a picture.
    public static func initials(_ name: String) -> String {
        Fmt.upper(String(name.split(separator: " ").prefix(2).compactMap(\.first)))
    }

    /// Export preview: the first 10 lines, each cut to 110 characters + "…".
    public static func preview(_ output: String) -> String {
        output.replacingOccurrences(of: "\r\n", with: "\n").split(separator: "\n", omittingEmptySubsequences: false)
            .prefix(10).map { l in l.utf16.count > 110 ? Fmt.prefix16(String(l), 110) + "…" : String(l) }
            .joined(separator: "\n")
    }

    // MARK: connections

    /// The link kinds in the order the Connections tab groups them; `other` takes every kind not listed.
    public static let linkKinds: [(key: String, tone: Tone)] = [("chain", .red), ("timing", .amber), ("elsewhere", .blue), ("similar", .green),
                                                                ("brainstorm", .green), ("other", .soft)]

    /// The group a link kind is shown in.
    public static func linkGroup(_ kind: String) -> String {
        linkKinds.contains { $0.key == kind && $0.key != "other" } ? kind : "other"
    }

    /// `Math.Round(x × 100)` as .NET rounds it (half to even): a confidence as a whole percentage.
    public static func percent(_ x: Double) -> Int { Int((x * 100).rounded(.toNearestOrEven)) }

    /// The lines for or against a link: the text after each line's tab.
    public static func reasonLines(_ lines: String) -> [String] {
        lines.split(separator: "\n", omittingEmptySubsequences: true).map { line in
            if let tab = line.firstIndex(of: "\t") { return String(line[line.index(after: tab)...]) }
            return String(line)
        }
    }

    /// The parties of some facts (subjects and non-zero objects), each id once, by name ordinal.
    public static func parties(_ facts: [Fact]) -> [(name: String, id: Int64)] {
        var seen = Set<Int64>()
        var out: [(name: String, id: Int64)] = []
        for f in facts {
            for (name, id) in f.object == 0 ? [(f.subjectName, f.subject)] : [(f.subjectName, f.subject), (f.objectName, f.object)]
            where !seen.contains(id) {
                seen.insert(id)
                out.append((name, id))
            }
        }
        // A stable ordinal sort, as LINQ's OrderBy with StringComparer.Ordinal is.
        return out.enumerated().sorted { x, y in
            let a = Array(x.element.name.utf16), b = Array(y.element.name.utf16)
            return a.lexicographicallyPrecedes(b) || (a == b && x.offset < y.offset)
        }.map(\.element)
    }

    /// The distinct non-empty patterns of some links, in ordinal order.
    public static func patterns(_ links: [Link]) -> [String] {
        Array(Set(links.map(\.pattern).filter { !$0.isEmpty })).sorted { Array($0.utf16).lexicographicallyPrecedes(Array($1.utf16)) }
    }

    /// A year typed in the filter bar: a whole number 1700–2100, else 0 (no bound).
    public static func filterYear(_ text: String) -> Int {
        guard let y = Int(text.trimmingCharacters(in: .whitespaces)), y >= 1700, y <= 2100 else { return 0 }
        return y
    }

    /// A follow-up or settle step by tool and question, to tell whether a step is already a follow-up.
    public static func stepKey(_ tool: String, _ question: String) -> String { tool + "\u{1F}" + question }

    /// The confidence steps of the filter bar, with `connections.filter.confidence.{i}` labels.
    public static let confidenceSteps: [Double] = [0, 0.5, 0.65, 0.8]

    /// The colour of a matrix cell's word (stories.md): for green, against red, else muted.
    public static func cellTone(_ value: String) -> Tone { value == "for" ? .green : value == "against" ? .red : .muted }

    public static func strength(_ score: Double) -> String {
        str(score >= 1 ? "connections.strength.strong" : score >= 0.5 ? "connections.strength.moderate" : "connections.strength.weak")
    }

    // MARK: research settings

    public static let depths = [6, 12, 20, 30]

    public static func depthIndex(_ setting: String) -> Int {
        Int(setting).flatMap { depths.firstIndex(of: $0) } ?? (setting.isEmpty ? 1 : 0)
    }

    // MARK: shell

    public static func backendLabel(_ backend: String) -> String {
        switch backend.lowercased() {
        case "cuda": return str("backend.cuda")
        case "vulkan": return str("backend.vulkan")
        case "metal": return str("backend.metal")
        default: return str("backend.cpu")
        }
    }

    public static func trayTooltip(status: String?) -> String {
        let s = status.map { str("tray.tooltipRunning", ["status": $0]) } ?? str("tray.tooltip")
        return Fmt.cut(s, 127)
    }

    public static func investigationMatch(_ n: Int) -> String {
        n == 0 ? str("investigation.dialog.matchNone")
            : str("investigation.dialog.matchSome", ["n": n, "plus": n == 50 ? str("investigation.dialog.matchPlus") : ""])
    }
}
