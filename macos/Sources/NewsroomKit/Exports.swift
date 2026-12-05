// Exports: dossiers, spreadsheets, timelines, citations, JSON, GraphML and evidence packs
// (windows/Newsroom/Exports.cs, data.md 15).
import Foundation

/// How much to take out, and what to leave behind.
public struct ExportOptions: Sendable, Equatable {
    /// Include a copy of each source's text (evidence packs).
    public var sourceText: Bool
    /// Only facts an editor checked, or that come straight from a record.
    public var trustedOnly: Bool
    /// Include sources marked confidential. Off unless asked for.
    public var confidential: Bool

    public init(sourceText: Bool = true, trustedOnly: Bool = false, confidential: Bool = false) {
        self.sourceText = sourceText
        self.trustedOnly = trustedOnly
        self.confidential = confidential
    }
}

/// Everything an export draws on, with sources numbered for citation (`Bundle` in the C#;
/// renamed so it does not hide Foundation's `Bundle`).
public final class ExportBundle: @unchecked Sendable {
    public var title = ""
    public var sources: [Article] = []
    public var facts: [Fact] = []
    public var passages: [(passage: Passage, note: String)] = []
    public var parties: [PartyRow] = []
    public var links: [Link] = []
    /// Notes by thing (kind, ref).
    public var notes: [NoteKey: String] = [:]
    public var leftOut = 0

    public struct NoteKey: Hashable, Sendable {
        public let kind: String
        public let ref: Int64
        public init(_ kind: String, _ ref: Int64) {
            self.kind = kind
            self.ref = ref
        }
    }

    public init(title: String = "") { self.title = title }

    /// The 1-based number of a source, or 0 when it is not in the bundle.
    public func number(_ source: Int64) -> Int {
        (sources.firstIndex { $0.id == source } ?? -1) + 1
    }

    public func note(_ kind: String, _ ref: Int64) -> String? { notes[NoteKey(kind, ref)] }
}

public enum Exports {
    public static let formats: [(key: String, name: String, what: String, ext: String)] = [
        ("pack", "Evidence pack", "A readable dossier with numbered citations, the facts as a spreadsheet, a timeline, and a copy of every source, with checksums so anyone can confirm nothing changed.", ".zip"),
        ("dossier", "Dossier", "One readable document: parties, dated facts with their quotes, and numbered sources.", ".md"),
        ("facts", "Spreadsheet of facts", "One row per fact: who, what, whom, when, the exact quote, the source and how it was checked.", ".csv"),
        ("timeline", "Timeline", "Dated events in order, ready for a graphic or a calendar.", ".csv"),
        ("citations", "Citations", "A numbered list of sources with when they were kept and archive links.", ".md"),
        ("json", "Data", "Parties, facts, sources and links as JSON for other tools.", ".json"),
        ("graph", "Network", "Parties and their ties as GraphML for Gephi, yEd or similar.", ".graphml"),
    ]

    /// The checksum line of the evidence-pack README (decisions.md: all three commands).
    public static let checksumHelp = "checksums.sha256 — SHA-256 of every file here. Check with: certutil -hashfile <file> SHA256 (Windows), shasum -a 256 <file> (macOS) or sha256sum <file> (Linux)"

    /// Gathers what the chosen things stand for: a party brings its facts, a source its facts too.
    public static func gather(_ desk: Desk, _ title: String, _ things: [(kind: String, ref: Int64, note: String)], _ o: ExportOptions) throws -> ExportBundle {
        let b = ExportBundle(title: title)
        let secret = try desk.confidential()
        var factOrder: [Int64] = []
        var facts: [Int64: Fact] = [:]
        func addFacts(_ list: [Fact]) {
            for f in list where facts[f.id] == nil {
                facts[f.id] = f
                factOrder.append(f.id)
            }
        }
        var sources: [Int64] = []
        func source(_ id: Int64) {
            if !sources.contains(id) { sources.append(id) }
        }
        for (kind, id, note) in things {
            if !note.isEmpty { b.notes[ExportBundle.NoteKey(kind, id)] = note }
            switch kind {
            case "source":
                source(id)
                addFacts(try desk.factsFrom([id]))
            case "passage":
                if let p = try desk.passagesOf([id]).first {
                    b.passages.append((p, note))
                    source(p.article)
                }
            case "fact":
                addFacts(try desk.factsByIds([id]))
            case "party":
                if let party = try desk.party(id) { b.parties.append(party) }
                addFacts(try desk.factsAbout(id))
            case "link":
                if let link = try desk.linkById(id) {
                    b.links.append(link)
                    addFacts(try desk.factsByIds(link.facts))
                }
            default:
                break
            }
        }
        // Undated last, then by date (ordinal; data.md 15.2), stable.
        let ordered = factOrder.map { facts[$0]! }.enumerated().sorted { x, y in
            let ux = x.element.date.isEmpty, uy = y.element.date.isEmpty
            if ux != uy { return !ux }
            if x.element.date != y.element.date { return DotnetText.ordinalLess(x.element.date, y.element.date) }
            return x.offset < y.offset
        }.map(\.element)
        for f in ordered {
            if o.trustedOnly && f.status != "accepted" && f.status != "record" { continue }
            if !o.confidential && secret.contains(f.source) {
                b.leftOut += 1
                continue
            }
            b.facts.append(f)
            source(f.source)
        }
        for id in sources {
            if !o.confidential && secret.contains(id) {
                b.leftOut += 1
                continue
            }
            if let a = try desk.articleById(id) { b.sources.append(a) }
        }
        b.passages.removeAll { b.number($0.passage.article) == 0 }
        // Parties named by the facts, when the selection did not name them itself.
        var named = Set(b.parties.map(\.id))
        for id in Desk.distinct(b.facts.flatMap { [$0.subject, $0.object] }.filter { $0 > 0 }) {
            if named.insert(id).inserted, let p = try desk.party(id) { b.parties.append(p) }
        }
        return b
    }

    static func trust(_ f: Fact) -> String {
        switch f.status {
        case "accepted": return "checked by an editor"
        case "record": return "from an official record"
        default: return f.origin == "editor" ? "added by an editor" : "read by the model, not yet checked"
        }
    }

    // ---- Formats ------------------------------------------------------------------------

    public static func dossier(_ desk: Desk, _ b: ExportBundle) throws -> String {
        var md = TextBuilder()
        md.appendLine("# \(b.title)")
        md.appendLine()
        md.appendLine("Prepared \(Clock.format(Date(), "d MMMM yyyy")) from the Red String News memory. \(b.facts.count) facts from \(b.sources.count) sources. Every fact quotes its source; numbers in brackets refer to the sources at the end.")
        if b.leftOut > 0 { md.appendLine("\n\(b.leftOut) confidential items were left out.") }
        if !b.parties.isEmpty {
            md.appendLine("\n## Parties\n")
            for p in Desk.stableDescending(b.parties, { $0.facts }) {
                md.appendLine("- **\(p.name)** (\(p.kind))\(b.note("party", p.id).map { " — " + $0 } ?? "")")
            }
        }
        if !b.links.isEmpty {
            md.appendLine("\n## Possible links (leads, not findings)\n")
            for l in b.links { md.appendLine("- \(l.title)\(b.note("link", l.id).map { " — " + $0 } ?? "")") }
        }
        if !b.facts.isEmpty {
            md.appendLine("\n## What is on file, in order\n")
            for f in b.facts {
                md.appendLine("- **\(f.date.isEmpty ? "Undated" : f.date)** — \(f.sentence). “\(f.quote)” [\(b.number(f.source))] _(\(trust(f)))_")
                if let n = b.note("fact", f.id) { md.appendLine("  - Note: \(n)") }
            }
        }
        if !b.passages.isEmpty {
            md.appendLine("\n## Passages\n")
            for (p, note) in b.passages {
                md.appendLine("> \(DotnetText.trim(Patterns.whitespace.replace(p.text, " "))) [\(b.number(p.article))]\n")
                if !note.isEmpty { md.appendLine("Note: \(note)\n") }
            }
        }
        md.appendLine("\n## Sources\n")
        md.append(try citations(desk, b, false))
        return md.text
    }

    public static func citations(_ desk: Desk, _ b: ExportBundle, _ heading: Bool = true) throws -> String {
        var md = TextBuilder()
        if heading { md.appendLine("# Sources: \(b.title)\n") }
        for (i, a) in b.sources.enumerated() {
            let place = DotnetText.startsWithIgnoreCase(a.url, "file:") ? "Your file: " + WebAddress.localPath(a.url) : a.url
            md.append("[\(i + 1)] \(a.title). \(a.domain). \(Clock.day(a.date)). \(place)")
            if let copy = try desk.snapshots(a.id).first {
                md.append(" Copy kept \(Clock.day(copy.taken)), SHA-256 \(DotnetText.prefix(copy.sha256, 16))…")
            }
            if try desk.isConfidential(a.id) { md.append(" CONFIDENTIAL.") }
            md.appendLine()
            if let n = b.note("source", a.id) { md.appendLine("    Note: \(n)") }
        }
        return md.text
    }

    static func csv(_ cells: String...) -> String {
        cells.map { c in
            c.utf16.contains(where: { $0 == 0x2C || $0 == 0x22 || $0 == 0x0A || $0 == 0x0D })
                ? "\"" + c.replacingOccurrences(of: "\"", with: "\"\"") + "\""
                : c
        }.joined(separator: ",")
    }

    public static func factsCsv(_ b: ExportBundle) -> String {
        var out = TextBuilder()
        out.appendLine(csv("date", "subject", "relation", "object", "quote", "source_number", "source_title", "source_url", "status", "note"))
        for f in b.facts {
            let a = b.sources.first { $0.id == f.source }
            out.appendLine(csv(f.date, f.subjectName, Facts.phrase(f.relation), f.target, f.quote, String(b.number(f.source)), a?.title ?? "", a?.url ?? "", trust(f), b.note("fact", f.id) ?? ""))
        }
        return out.text
    }

    public static func timelineCsv(_ b: ExportBundle) -> String {
        var out = TextBuilder()
        out.appendLine(csv("date", "event", "quote", "source_number", "source_url", "status"))
        for f in b.facts where !f.date.isEmpty {
            out.appendLine(csv(f.date, f.sentence, f.quote, String(b.number(f.source)), b.sources.first { $0.id == f.source }?.url ?? "", trust(f)))
        }
        return out.text
    }

    public static func json(_ desk: Desk, _ b: ExportBundle) throws -> String {
        let parties: [JSONValue] = try b.parties.map { p in
            .obj(("id", .int(p.id)), ("name", .string(p.name)), ("kind", .string(p.kind)), ("names", .strings(try desk.aliases(p.id))))
        }
        let facts: [JSONValue] = b.facts.map { f in
            .obj(("id", .int(f.id)), ("subject", .string(f.subjectName)), ("subject_id", .int(f.subject)), ("relation", .string(f.relation)),
                 ("object", .string(f.target)), ("object_id", .int(f.object)), ("date", .string(f.date)), ("quote", .string(f.quote)),
                 ("source", .int(Int64(b.number(f.source)))), ("status", .string(f.status)), ("note", .string(b.note("fact", f.id) ?? "")))
        }
        let links: [JSONValue] = b.links.map { l in
            .obj(("kind", .string(l.kind)), ("title", .string(l.title)), ("facts", .ints(l.facts)), ("status", .string(l.status)))
        }
        let sources: [JSONValue] = b.sources.enumerated().map { i, a in
            .obj(("number", .int(Int64(i + 1))), ("title", .string(a.title)), ("url", .string(a.url)), ("date", .string(a.date)), ("kind", .string(SourceKinds.of(a))))
        }
        return DotnetJSON.encodeIndented(.obj(
            ("title", .string(b.title)), ("exported", .string(Clock.isoNow())), ("parties", .array(parties)),
            ("facts", .array(facts)), ("links", .array(links)), ("sources", .array(sources))))
    }

    // ---- GraphML (XDocument.ToString, data.md 15.8) ------------------------------------

    /// Element text as XmlWriter writes it: `& < >` escaped, every line break as CRLF.
    /// Characters XML cannot hold are refused, as .NET refuses them.
    static func xmlText(_ s: String) throws -> String {
        var out = ""
        var previousCR = false
        for scalar in s.unicodeScalars {
            let v = scalar.value
            if previousCR {
                previousCR = false
                if v == 0x0A { continue }
            }
            switch scalar {
            case "&": out += "&amp;"
            case "<": out += "&lt;"
            case ">": out += "&gt;"
            case "\r":
                out += "\r\n"
                previousCR = true
            case "\n": out += "\r\n"
            default:
                if (v < 0x20 && v != 0x09) || v == 0xFFFE || v == 0xFFFF {
                    let hex = String(v, radix: 16, uppercase: true)
                    throw NewsroomError.argument("'\(scalar)', hexadecimal value 0x\(hex.count < 2 ? "0" + hex : hex), is an invalid character.")
                }
                out.unicodeScalars.append(scalar)
            }
        }
        return out
    }

    static func xmlAttribute(_ s: String) -> String {
        s.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;").replacingOccurrences(of: "\"", with: "&quot;")
    }

    public static func graphMl(_ b: ExportBundle) throws -> String {
        let nl = "\r\n"
        var seen = Set<Int64>()
        var nodes: [(Int64, String, String)] = []
        for f in b.facts {
            for n in [(f.subject, f.subjectName, f.subjectKind), (f.object, f.objectName, f.objectKind)] where n.0 > 0 {
                if seen.insert(n.0).inserted { nodes.append(n) }
            }
        }
        func data(_ key: String, _ value: String, _ indent: String) throws -> String {
            "\(indent)<data key=\"\(xmlAttribute(key))\">\(try xmlText(value))</data>\(nl)"
        }
        var s = "<graphml xmlns=\"http://graphml.graphdrawing.org/xmlns\">" + nl
        for (id, forWhat, type) in [("label", "node", "string"), ("kind", "node", "string"), ("relation", "edge", "string"),
                                    ("date", "edge", "string"), ("quote", "edge", "string"), ("source", "edge", "int")] {
            s += "  <key id=\"\(id)\" for=\"\(forWhat)\" attr.name=\"\(id)\" attr.type=\"\(type)\" />" + nl
        }
        let edges = b.facts.filter { $0.object > 0 }
        if nodes.isEmpty && edges.isEmpty {
            s += "  <graph edgedefault=\"directed\" />" + nl
        } else {
            s += "  <graph edgedefault=\"directed\">" + nl
            for (id, name, kind) in nodes {
                s += "    <node id=\"p\(id)\">" + nl
                s += try data("label", name, "      ")
                s += try data("kind", kind, "      ")
                s += "    </node>" + nl
            }
            for f in edges {
                s += "    <edge source=\"p\(f.subject)\" target=\"p\(f.object)\">" + nl
                s += try data("relation", Facts.phrase(f.relation), "      ")
                s += try data("date", f.date, "      ")
                s += try data("quote", f.quote, "      ")
                s += try data("source", String(b.number(f.source)), "      ")
                s += "    </edge>" + nl
            }
            s += "  </graph>" + nl
        }
        return s + "</graphml>"
    }

    // ---- Writing ------------------------------------------------------------------------

    static let utf8BOM: [UInt8] = [0xEF, 0xBB, 0xBF]

    /// The suggested file name: invalid characters (Windows' set, on every OS) become spaces;
    /// empty gives `Red String News`; at most 60 UTF-16 units.
    public static func safeName(_ title: String) -> String {
        let bad: Set<UInt16> = Set("\"<>|:*?\\/".utf16)
        let units = title.utf16.map { ($0 < 32 || bad.contains($0)) ? UInt16(0x20) : $0 }
        var s = DotnetText.trim(DotnetText.string(units))
        if s.isEmpty { s = "Red String News" }
        if DotnetText.length(s) > 60 { s = DotnetText.trim(DotnetText.prefix(s, 60)) }
        return s
    }

    /// Writes one format to a file. An evidence pack is a zip of all of them plus the sources.
    public static func write(_ desk: Desk, _ b: ExportBundle, _ format: String, _ path: String, _ o: ExportOptions) throws {
        if format != "pack" {
            let text: String
            switch format {
            case "dossier": text = try dossier(desk, b)
            case "facts": text = factsCsv(b)
            case "timeline": text = timelineCsv(b)
            case "citations": text = try citations(desk, b)
            case "json": text = try json(desk, b)
            case "graph": text = try graphMl(b)
            default: throw NewsroomError.argument("Unknown format.")
            }
            try Data(utf8BOM + Array(text.utf8)).write(to: URL(fileURLWithPath: path))
            return
        }
        let temp = path + ".partial"
        let zip = try ZipWriter(path: temp)
        do {
            var sums = TextBuilder()
            func add(_ name: String, _ bytes: [UInt8]) throws {
                try zip.add(name, bytes, level: .optimal)
                sums.appendLine("\(DotnetText.hexLower(SHA256Hasher.hash(bytes)))  \(name)")
            }
            func u(_ text: String) -> [UInt8] { Array(text.utf8) }
            try add("dossier.md", u(try dossier(desk, b)))
            try add("facts.csv", u(factsCsv(b)))
            try add("timeline.csv", u(timelineCsv(b)))
            try add("citations.md", u(try citations(desk, b)))
            try add("data.json", u(try json(desk, b)))
            try add("network.graphml", u(try graphMl(b)))
            if o.sourceText {
                for (i, a) in b.sources.enumerated() {
                    let stem = "sources/\(DotnetText.pad(i + 1, 3))-\(slug(a.title))"
                    try add(stem + ".txt", u("\(a.title)\n\(a.url)\nDated: \(a.date)\n\n\(a.body)"))
                    if let copy = try desk.snapshots(a.id).first, let file = desk.locate(copy.file) {
                        let ext = (copy.file.replacingOccurrences(of: "\\", with: "/") as NSString).pathExtension
                        try add("\(stem)-as-cited\(ext.isEmpty ? "" : "." + ext)", [UInt8](try Data(contentsOf: URL(fileURLWithPath: file))))
                    }
                }
            }
            try add("README.txt", u("\(b.title)\nExported \(Clock.format(Date(), "d MMMM yyyy HH:mm")) by Red String News.\n\ndossier.md — the readable file, with numbered sources.\nfacts.csv, timeline.csv — the same facts as spreadsheets.\ndata.json, network.graphml — for other tools.\nsources/ — the text of each numbered source, and the copy kept when it was cited.\n\(checksumHelp)\n"))
            try zip.add("checksums.sha256", u(sums.text), level: .optimal)
            try zip.close()
        } catch {
            try? zip.close()
            try? FileManager.default.removeItem(atPath: temp)
            throw error
        }
        if FileManager.default.fileExists(atPath: path) { try FileManager.default.removeItem(atPath: path) }
        try FileManager.default.moveItem(atPath: temp, toPath: path)
    }

    static let slugRx = Rx(#"[^\p{L}\p{Nd}]+"#)

    static func slug(_ title: String) -> String {
        let s = DotnetText.trim(slugRx.replace(DotnetText.lowerInvariant(title), "-"), "-")
        if DotnetText.length(s) > 48 { return DotnetText.trimEnd(DotnetText.prefix(s, 48), "-") }
        return s.isEmpty ? "source" : s
    }

    // ---- One case as Markdown (Cases.cs, data.md 15.11) ---------------------------------

    /// The suggested file name of a case export: `RSN-{id:000}.md`.
    public static func caseFileName(_ id: Int64) -> String { "RSN-\(DotnetText.pad(Int(id), 3)).md" }

    /// A case as Markdown, written UTF-8 without BOM. `sourceUrl` gives the URL of a cited
    /// source id ("" when it is gone).
    public static func caseMarkdown(_ c: CaseFile, figures: [Figure], sourceUrl: (Int64) -> String) -> String {
        var md = TextBuilder()
        md.appendLine("# \(c.draft.title)")
        md.appendLine()
        md.appendLine("\(c.status) · \(c.date) · \(c.model)")
        md.appendLine()
        md.appendLine(c.draft.summary)
        for (i, claim) in c.draft.claims.enumerated() {
            md.appendLine()
            md.appendLine("## \(claim.text)")
            md.appendLine()
            md.appendLine("Ruling: \(c.meta.state(i))")
            md.appendLine()
            md.appendLine("> \(claim.quote)")
            md.appendLine()
            md.appendLine(sourceUrl(claim.source))
        }
        md.appendLine()
        md.appendLine("## Open question")
        md.appendLine(c.draft.openQuestion)
        let pictured = figures.filter(\.hasPicture)
        if !pictured.isEmpty {
            md.appendLine()
            md.appendLine("## Image credits")
            md.appendLine()
            for f in pictured {
                let parts = [f.credit, f.license, f.origin, f.page].filter { !$0.isEmpty }.joined(separator: ", ")
                md.appendLine("- \(f.name): \(parts)\(f.confirmed ? "" : " (identity not confirmed)")")
            }
        }
        return md.text
    }
}
