// Public records reporters search (windows/Newsroom/Records.cs, research.md 4): courts,
// government money, donations, lobbying, companies, filings, offshore leaks, sanctions,
// nonprofits, federal rules, government publications, documents, papers, historic newspapers
// and documented relationships. Everything works without signing up.
import Foundation

/// What a records search found. A finding with a body is a record in its own right: it is
/// stored as a citable source, and its facts are stored with it. A finding without one is a
/// pointer to a document to open.
public struct Finding: Sendable, Equatable {
    public let title: String
    public let url: String
    public let summary: String
    public let date: String
    public let origin: String
    public let body: String
    public let facts: [RecordFact]?

    public init(title: String, url: String, summary: String, date: String, origin: String, body: String = "", facts: [RecordFact]? = nil) {
        self.title = title
        self.url = url
        self.summary = summary
        self.date = date
        self.origin = origin
        self.body = body
        self.facts = facts
    }
}

extension Research {
    /// api.data.gov's public key: about 30 requests an hour per address, no signup.
    public static let demoKey = "DEMO_KEY"

    static func key(_ editor: String?) -> String { DotnetText.isBlank(editor) ? demoKey : DotnetText.trim(editor!) }

    /// POST of a JSON body (`JsonContent.Create`), the answer parsed.
    static func postJson(_ url: String, _ body: JSONValue) async throws -> JSONValue {
        let res = try await send {
            try HttpRequest("POST", url, headers: [("Content-Type", "application/json; charset=utf-8")], body: Array(DotnetJSON.encode(body).utf8))
        }
        guard let node = try JSON.parse(res.text) else {
            throw NewsroomError.invalidData("No usable answer from " + (WebAddress.parse(url)?.host ?? "") + ".")
        }
        return node
    }

    static let floatRx = Rx(#"^\s*[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?\s*$"#)

    /// `double.TryParse(…, Float, Invariant)` then `ToString("C0", en-US)`: `$1,234`, `-$5`.
    static func money(_ n: JSONValue?) -> String {
        let text = S(n)
        guard floatRx.isMatch(text), let v = Double(DotnetText.trim(text)), v.isFinite else { return "" }
        let whole = String(format: "%.0f", abs(v).rounded(.toNearestOrAwayFromZero))
        var grouped = ""
        for (i, c) in whole.enumerated() {
            if i > 0 && (whole.count - i) % 3 == 0 { grouped.append(",") }
            grouped.append(c)
        }
        return (v.sign == .minus ? "-$" : "$") + grouped
    }

    static func short(_ s: String, _ n: Int) -> String {
        DotnetText.length(s) <= n ? s : DotnetText.trimEnd(DotnetText.prefix(s, n)) + "…"
    }

    static let corporateSuffixRx = Rx(#"^(inc|llc|ltd|jr|sr|corp|co|lp)\.?$"#, ignoreCase: true)

    /// "SNYDER, RICHARD D." reads as "Richard D. Snyder".
    public static func natural(_ name: String) -> String {
        var name = DotnetText.trim(name)
        let parts = DotnetText.splitOnce(name, ",").map(DotnetText.trim)
        if parts.count == 2 && !parts[1].isEmpty && !corporateSuffixRx.isMatch(parts[1]) {
            name = parts[1] + " " + parts[0]
        }
        return title(name)
    }

    static let acronymRx = Rx(#"\b(Llc|Inc|Lp|Llp|Usa|Us|Pac|Na|Ii|Iii|Iv)\b"#)

    /// All-capitals records read in ordinary capitals, keeping short acronyms.
    public static func title(_ s: String) -> String {
        guard DotnetText.ordinalEquals(s, DotnetText.upperInvariant(s)) else { return s }
        return acronymRx.replace(DotnetText.titleCase(DotnetText.lowerInvariant(s))) { DotnetText.upperInvariant($0.value) }
    }

    /// `TextInfo.ToTitleCase` on text that was not lower-cased first: a word with no lower-case
    /// letter after its first is an acronym and stays as it is.
    static func titleCaseKeepingCapitals(_ s: String) -> String {
        let units = Array(s.utf16)
        var out: [UInt16] = []
        out.reserveCapacity(units.count)
        func joins(_ c: UInt16) -> Bool {
            let isLetter = Unicode.Scalar(UInt32(c)).map { $0.properties.isAlphabetic || $0.properties.numericType != nil } ?? false
            return isLetter || c == 0x27 || c == 0x2019
        }
        var i = 0
        while i < units.count {
            if !joins(units[i]) {
                out.append(units[i])
                i += 1
                continue
            }
            var j = i
            while j < units.count && joins(units[j]) { j += 1 }
            let word = DotnetText.string(units[i..<j])
            let first = DotnetText.string(units[i..<(i + 1)])
            let rest = DotnetText.string(units[(i + 1)..<j])
            let hasLower = rest.unicodeScalars.contains { $0.properties.isLowercase }
            _ = word
            out += Array(DotnetText.upperInvariant(first).utf16)
            out += Array((hasLower ? DotnetText.lowerInvariant(rest) : rest).utf16)
            i = j
        }
        return DotnetText.string(out)
    }

    /// A record page made of lines, each of which can be quoted by a fact.
    static func sheet(_ title: String, _ url: String, _ summary: String, _ origin: String, _ rows: [(line: String, facts: [RecordFact])], _ note: String = "") -> Finding {
        let body = ([note] + rows.map(\.line)).filter { !$0.isEmpty }.joined(separator: "\n")
        return Finding(title: title, url: url, summary: summary, date: Clock.format(Date(), "yyyy-MM-dd", zone: Clock.utc), origin: origin,
                       body: body, facts: rows.flatMap(\.facts))
    }

    static func distinctStrings(_ items: [String]) -> [String] {
        var seen = Set<Units>()
        return items.filter { seen.insert(Units($0)).inserted }
    }

    static func first10(_ s: String) -> String { DotnetText.length(s) >= 10 ? DotnetText.prefix(s, 10) : "" }

    // ---- Government money -----------------------------------------------------------

    /// Federal contracts and grants from USAspending.gov, largest first.
    public static func spending(_ query: String) async throws -> [Finding] {
        var rows: [(line: String, facts: [RecordFact])] = []
        for (codes, grant) in [(["A", "B", "C", "D"], false), (["02", "03", "04", "05"], true)] {
            let body = JSONValue.object([
                JSONMember("filters", .object([JSONMember("keywords", .array([.string(query)])), JSONMember("award_type_codes", .array(codes.map { .string($0) }))])),
                JSONMember("fields", .array(["Award ID", "Recipient Name", "Award Amount", "Awarding Agency", "Awarding Sub Agency", "Start Date", "Description", "generated_internal_id"].map { .string($0) })),
                JSONMember("limit", .int(8)),
                JSONMember("sort", .string("Award Amount")),
                JSONMember("order", .string("desc")),
            ])
            let json = try await postJson("https://api.usaspending.gov/api/v2/search/spending_by_award/", body)
            for r in try JSON.arr(JSON.get(json, "results")) {
                let agency = title(S(JSON.get(r, "Awarding Agency")))
                let recipient = title(S(JSON.get(r, "Recipient Name")))
                if agency.isEmpty || recipient.isEmpty { continue }
                let date = S(JSON.get(r, "Start Date"))
                let sub = S(JSON.get(r, "Awarding Sub Agency"))
                let subPart = !sub.isEmpty && !DotnetText.ordinalEquals(sub, S(JSON.get(r, "Awarding Agency"))) ? " (" + title(sub) + ")" : ""
                let line = "\(agency)\(subPart) \(grant ? "granted" : "awarded a contract to") \(recipient): \(money(JSON.get(r, "Award Amount"))) from \(date). "
                    + "\(short(title(S(JSON.get(r, "Description"))), 220)) Award \(S(JSON.get(r, "Award ID"))), usaspending.gov/award/\(S(JSON.get(r, "generated_internal_id")))"
                rows.append((line, [RecordFact(subject: agency, subjectKind: "organization", relation: grant ? "funded" : "contracted_with", object: recipient, objectKind: "organization", date: date, line: line)]))
            }
        }
        return rows.isEmpty ? [] : [sheet("Federal contracts and grants: \(query)", "https://www.usaspending.gov/search/?keywords=" + e(query), "\(rows.count) awards", "USAspending.gov", rows)]
    }

    static let companyRx = Rx(#"\b(inc|llc|ltd|corp|corporation|company|co|group|holdings|partners|lp|bank|associates)\b\.?"#, ignoreCase: true)

    /// Individual campaign contributions reported to the FEC, by donor or employer.
    public static func donations(_ name: String, _ key: String) async throws -> [Finding] {
        var rows: [(line: String, facts: [RecordFact])] = []
        // A company's name is searched as an employer first: as a donor name it finds people
        // who happen to share it.
        let company = !DotnetText.trim(name).contains(" ") || companyRx.isMatch(name)
        for field in company ? ["contributor_employer", "contributor_name"] : ["contributor_name", "contributor_employer"] {
            let json = try await self.json("https://api.open.fec.gov/v1/schedules/schedule_a/?\(field)=\(e(name))&per_page=20&sort=-contribution_receipt_date&api_key=\(self.key(key))")
            for r in try JSON.arr(JSON.get(json, "results")) {
                let donor = natural(S(JSON.get(r, "contributor_name")))
                let place = [title(S(JSON.get(r, "contributor_city"))), S(JSON.get(r, "contributor_state"))].filter { !$0.isEmpty }.joined(separator: ", ")
                let committee = title(S(JSON.path(r, "committee", "name")))
                let date = S(JSON.get(r, "contribution_receipt_date"))
                if donor.isEmpty || committee.isEmpty { continue }
                let work = [title(S(JSON.get(r, "contributor_employer"))), title(S(JSON.get(r, "contributor_occupation")))]
                    .filter { !$0.isEmpty && !DotnetText.containsIgnoreCase($0, "Not Employed") }.joined(separator: ", ")
                // Donors are named with their town: a common name is many different people.
                let who = place.isEmpty ? donor : "\(donor) of \(place)"
                let line = "\(who)\(work.isEmpty ? "" : " (\(work))") gave \(money(JSON.get(r, "contribution_receipt_amount"))) to \(committee) on \(DotnetText.prefix(date, 10))."
                rows.append((line, [RecordFact(subject: who, subjectKind: "person", relation: "donated_to", object: committee, objectKind: "organization", date: date, line: line)]))
            }
            if rows.count >= 5 { break }
        }
        return rows.isEmpty ? [] : [sheet("Campaign contributions (FEC): \(name)", "https://www.fec.gov/data/receipts/individual-contributions/?contributor_name=" + e(name),
                                          "\(rows.count) contributions", "Federal Election Commission", rows,
                                          "Donors who share a name may be different people; check the town and employer.")]
    }

    /// Federal lobbying disclosures (lda.gov), by client or lobbying firm.
    public static func lobbying(_ name: String) async throws -> [Finding] {
        var rows: [(line: String, facts: [RecordFact])] = []
        for field in ["client_name", "registrant_name"] {
            let json = try await self.json("https://lda.gov/api/v1/filings/?\(field)=\(e(name))&page_size=15&ordering=-dt_posted")
            for r in try JSON.arr(JSON.get(json, "results")) {
                let client = title(S(JSON.path(r, "client", "name")))
                let firm = title(S(JSON.path(r, "registrant", "name")))
                let year = S(JSON.get(r, "filing_year"))
                var issues: [String] = []
                var offices: [String] = []
                var people: [String] = []
                for a in try JSON.arr(JSON.get(r, "lobbying_activities")) {
                    issues.append(S(JSON.get(a, "general_issue_code_display")))
                    offices += try JSON.arr(JSON.get(a, "government_entities")).map { S(JSON.get($0, "name")) }
                    people += try JSON.arr(JSON.get(a, "lobbyists")).map { l in
                        title(DotnetText.trim("\(S(JSON.path(l, "lobbyist", "first_name"))) \(S(JSON.path(l, "lobbyist", "last_name")))"))
                    }
                }
                offices = Array(distinctStrings(offices.filter { !$0.isEmpty }).prefix(6))
                let income = money(JSON.get(r, "income"))
                let isSelf = DotnetText.ordinalEquals(Desk.nameKey(firm), Desk.nameKey(client))
                var line = "\(isSelf ? "\(client) lobbied on its own behalf" : "\(firm) lobbied for \(client)") in \(year) (\(S(JSON.get(r, "filing_period_display"))))\(income.isEmpty ? "" : ", paid \(income)")"
                if issues.contains(where: { !$0.isEmpty }) {
                    line += "; issues: " + distinctStrings(issues.filter { !$0.isEmpty }).prefix(4).joined(separator: ", ")
                }
                if !offices.isEmpty { line += "; contacted: " + offices.joined(separator: ", ") }
                if people.contains(where: { !$0.isEmpty }) {
                    line += "; lobbyists: " + distinctStrings(people.filter { !$0.isEmpty }).prefix(5).joined(separator: ", ")
                }
                line += "."
                var facts: [RecordFact] = []
                if !firm.isEmpty && !client.isEmpty {
                    facts.append(RecordFact(subject: client, subjectKind: "organization", relation: isSelf ? "lobbied" : "paid", object: isSelf ? "Congress" : firm,
                                            objectKind: "organization", date: year, line: line))
                }
                for o in offices {
                    facts.append(RecordFact(subject: client, subjectKind: "organization", relation: "lobbied", object: title(o), objectKind: "organization", date: year, line: line))
                }
                rows.append((line, facts))
            }
            if !rows.isEmpty { break }
        }
        return rows.isEmpty ? [] : [sheet("Lobbying disclosures: \(name)", "https://lda.gov/filings/public/filing/search/?client=" + e(name), "\(rows.count) filings",
                                          "Lobbying Disclosure Act filings (lda.gov)", rows)]
    }

    // ---- Companies ------------------------------------------------------------------

    /// Legal entities worldwide from GLEIF, with the parents they report, and SEC registrants.
    public static func companies(_ name: String) async throws -> [Finding] {
        var rows: [(line: String, facts: [RecordFact])] = []
        let wanted = Index.termSet(name)
        let json = try await self.json("https://api.gleif.org/api/v1/lei-records?page%5Bsize%5D=10&filter%5Bfulltext%5D=" + e(name))
        func legalName(_ d: JSONValue?) -> String { S(JSON.path(d, "attributes", "entity", "legalName", "name")) }
        let picked = try JSON.arr(JSON.get(json, "data"))
            .filter { Index.termSet(legalName($0)).isSuperset(of: wanted) }
            // The shortest name holding every word is usually the parent, not a subsidiary.
            .enumerated().sorted { a, b in
                let x = DotnetText.length(legalName(a.element)), y = DotnetText.length(legalName(b.element))
                return x != y ? x < y : a.offset < b.offset
            }.prefix(5).map(\.element)
        for d in picked {
            let entity = JSON.path(d, "attributes", "entity")
            let legal = title(S(JSON.path(entity, "legalName", "name")))
            let lei = S(JSON.get(d, "id"))
            let address = JSON.get(entity, "legalAddress")
            let category = S(JSON.get(entity, "category"))
            let kind = category == "GENERAL" || category.isEmpty ? "an entity" : "a " + DotnetText.replace(DotnetText.lowerInvariant(category), "_", " ")
            var line = "\(legal) (LEI \(lei)) is \(kind) registered in \(S(JSON.get(entity, "jurisdiction"))), \(DotnetText.lowerInvariant(S(JSON.get(entity, "status")))), with its legal address in \(title(S(JSON.get(address, "city")))), \(S(JSON.get(address, "country")))."
            var facts: [RecordFact] = []
            for (relation, label) in [("direct-parent", "direct parent"), ("ultimate-parent", "ultimate parent")] {
                let link = S(JSON.path(d, "relationships", relation, "links", "related"))
                if link.isEmpty { continue }
                do {
                    let parent = try await self.json(link)
                    let parentName = title(S(JSON.path(parent, "data", "attributes", "entity", "legalName", "name")))
                    if parentName.isEmpty || DotnetText.ordinalEquals(parentName, legal) { continue }
                    let sentence = "\(legal) reports \(parentName) (LEI \(S(JSON.path(parent, "data", "id")))) as its \(label)."
                    line += " " + sentence
                    facts.append(RecordFact(subject: parentName, subjectKind: "organization", relation: "owns", object: legal, objectKind: "organization", date: "", line: sentence))
                } catch NewsroomError.http(_) {}
            }
            rows.append((line, facts))
        }
        do {
            let sec = try await self.json("https://efts.sec.gov/LATEST/search-index?keysTyped=" + e(name))
            for h in try JSON.arr(JSON.path(sec, "hits", "hits")).prefix(5) {
                let company = title(S(JSON.path(h, "_source", "entity")))
                if !company.isEmpty {
                    rows.append(("\(company) files with the US Securities and Exchange Commission (CIK \(S(JSON.get(h, "_id")))).", []))
                }
            }
        } catch NewsroomError.http(_) {}
        return rows.isEmpty ? [] : [sheet("Company registers: \(name)", "https://search.gleif.org/#/search/simpleSearch=" + e(name), "\(rows.count) entities", "GLEIF and SEC EDGAR", rows)]
    }

    /// Full-text search of SEC filings since 2001, for documents to open.
    public static func filings(_ query: String) async throws -> [Finding] {
        let json = try await self.json("https://efts.sec.gov/LATEST/search-index?q=" + e(query.contains("\"") ? query : "\"\(query)\""))
        var found: [Finding] = []
        for h in try JSON.arr(JSON.path(json, "hits", "hits")).prefix(10) {
            let src = JSON.get(h, "_source")
            let id = DotnetText.split(S(JSON.get(h, "_id")), ":")
            let cik = DotnetText.trimStart(S(JSON.at(JSON.get(src, "ciks"), 0)), "0")
            if id.count != 2 || cik.isEmpty { continue }
            let url = "https://www.sec.gov/Archives/edgar/data/\(cik)/\(DotnetText.replace(id[0], "-", ""))/\(id[1])"
            found.append(Finding(title: "\(S(JSON.get(src, "form"))): \(S(JSON.at(JSON.get(src, "display_names"), 0)))", url: url,
                                 summary: S(JSON.get(src, "file_description")), date: S(JSON.get(src, "file_date")), origin: "SEC EDGAR"))
        }
        return found
    }

    /// Names in the ICIJ Offshore Leaks database (Panama, Paradise, Pandora Papers and more).
    public static func offshore(_ name: String) async throws -> [Finding] {
        let queries = "{\"q0\":{\"query\":" + DotnetJSON.quote(name) + ",\"limit\":8}}"
        let res = try await send {
            try HttpRequest("POST", "https://offshoreleaks.icij.org/api/v1/reconcile",
                            headers: [("Content-Type", "application/x-www-form-urlencoded")], body: HttpRequest.form([("queries", queries)]))
        }
        let json = try JSON.parse(res.text)
        var rows: [(line: String, facts: [RecordFact])] = []
        for r in try JSON.arr(JSON.path(json, "q0", "result")) {
            if (JSON.get(r, "score")?.double ?? 0) < 55 { continue }
            rows.append(("\(title(S(JSON.get(r, "name")))): \(S(JSON.get(r, "description"))) offshoreleaks.icij.org/nodes/\(S(JSON.get(r, "id")))", []))
        }
        return rows.isEmpty ? [] : [sheet("Offshore Leaks names: \(name)", "https://offshoreleaks.icij.org/search?q=" + e(name), "\(rows.count) similar names", "ICIJ Offshore Leaks", rows,
                                          "These are name matches only. A shared name is not proof that this is the same party; open the record to check addresses, dates and connections.")]
    }

    // ---- Sanctions ------------------------------------------------------------------

    static let sanctionsList = Locked<(loaded: Date, rows: [(name: String, line: String)])?>(nil)

    /// The US Treasury's Specially Designated Nationals list (OFAC), with alternative names,
    /// downloaded once a week and searched on this computer.
    public static func sanctions(_ name: String, _ root: String) async throws -> [Finding] {
        var list = sanctionsList.with { $0 }
        if list == nil || Date().timeIntervalSince(list!.loaded) > 86400 {
            let loaded = (loaded: Date(), rows: try await sanctionRows(root))
            sanctionsList.with { $0 = loaded }
            list = loaded
        }
        let wanted = Set(DotnetText.split(Desk.nameKey(name), " ").filter { !$0.isEmpty }.map(Units.init))
        let matched = list!.rows.filter { r in
            !wanted.isEmpty && wanted.isSubset(of: Set(DotnetText.split(Desk.nameKey(r.name), " ").filter { !$0.isEmpty }.map(Units.init)))
        }.map(\.line)
        let rows: [(line: String, facts: [RecordFact])] = distinctStrings(matched).prefix(12).map { ($0, []) }
        let stamp = Clock.format(Date(), "yyyy-MM-dd", zone: Clock.utc)
        let none = "No name matching \(name) is on the OFAC Specially Designated Nationals list as checked on \(stamp)."
        return [sheet("Sanctions check (OFAC): \(name)", "https://sanctionssearch.ofac.treas.gov/?name=" + e(name),
                      rows.isEmpty ? "no match" : "\(rows.count) possible matches", "US Treasury OFAC",
                      rows.isEmpty ? [(none, [])] : rows,
                      rows.isEmpty ? "" : "A listed name can belong to someone else; compare dates of birth, places and identifiers.")]
    }

    static func sanctionRows(_ root: String) async throws -> [(name: String, line: String)] {
        let folder = (root as NSString).appendingPathComponent("records")
        try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        func cached(_ file: String, _ url: String) async throws -> String {
            let path = (folder as NSString).appendingPathComponent(file)
            let fm = FileManager.default
            let modified = (try? fm.attributesOfItem(atPath: path))?[.modificationDate] as? Date
            if !fm.fileExists(atPath: path) || Date().timeIntervalSince(modified ?? .distantPast) > 7 * 86400 {
                do {
                    try Data(try await bytes(url)).write(to: URL(fileURLWithPath: path))
                } catch NewsroomError.http(_) where fm.fileExists(atPath: path) {}
            }
            let raw = try [UInt8](Data(contentsOf: URL(fileURLWithPath: path)))
            // Latin-1: every byte is the character with that code.
            return String(String.UnicodeScalarView(raw.map { Unicode.Scalar($0) }))
        }
        let service = "https://sanctionslistservice.ofac.treas.gov/api/PublicationPreview/exports/"
        let sdn = csv(try await cached("sdn.csv", service + "SDN.CSV"))
        let alt = csv(try await cached("alt.csv", service + "ALT.CSV"))
        func f(_ r: [String], _ i: Int) -> String {
            guard i < r.count else { return "" }
            let t = DotnetText.trim(r[i])
            return t == "-0-" ? "" : t
        }
        var lines: [Units: String] = [:]
        var rows: [(name: String, line: String)] = []
        for r in sdn {
            if r.count < 4 { continue }
            let listed = f(r, 1)
            let line = "\(listed) is on the OFAC Specially Designated Nationals list (\(f(r, 2).isEmpty ? "entity" : f(r, 2)); program \(f(r, 3))).\(f(r, 11).isEmpty ? "" : " " + short(f(r, 11), 300))"
            lines[Units(f(r, 0))] = line
            rows.append((listed, line))
        }
        for r in alt where r.count >= 4 {
            if let line = lines[Units(f(r, 0))] { rows.append((f(r, 3), line + " Also known as \(f(r, 3)).")) }
        }
        return rows
    }

    static func csv(_ text: String) -> [[String]] {
        var rows: [[String]] = []
        for raw in DotnetText.split(text, "\n") {
            var fields: [String] = []
            var cell: [UInt16] = []
            var quoted = false
            for ch in DotnetText.trimEnd(raw, "\r").utf16 {
                if ch == 0x22 {
                    quoted.toggle()
                } else if ch == 0x2C && !quoted {
                    fields.append(DotnetText.string(cell))
                    cell.removeAll()
                } else {
                    cell.append(ch)
                }
            }
            fields.append(DotnetText.string(cell))
            if fields.count > 1 { rows.append(fields) }
        }
        return rows
    }

    // ---- Nonprofits -----------------------------------------------------------------

    /// US nonprofits and their IRS Form 990 finances, from ProPublica's Nonprofit Explorer.
    public static func nonprofits(_ name: String) async throws -> [Finding] {
        let json: JSONValue
        do {
            json = try await self.json("https://projects.propublica.org/nonprofits/api/v2/search.json?q=" + e(name))
        } catch NewsroomError.http(let m) where DotnetText.containsOrdinal(m, "404") {
            return []
        }
        var rows: [(line: String, facts: [RecordFact])] = []
        for o in try JSON.arr(JSON.get(json, "organizations")).prefix(5) {
            let org = title(S(JSON.get(o, "name")))
            let ein = S(JSON.get(o, "ein"))
            var line = "\(org) (EIN \(S(JSON.get(o, "strein")))) is a nonprofit in \(title(S(JSON.get(o, "city")))), \(S(JSON.get(o, "state"))). projects.propublica.org/nonprofits/organizations/\(ein)"
            if rows.count < 2 {
                do {
                    let detail = try await self.json("https://projects.propublica.org/nonprofits/api/v2/organizations/\(ein).json")
                    for f in try JSON.arr(JSON.get(detail, "filings_with_data")).prefix(3) {
                        line += " Tax year \(S(JSON.get(f, "tax_prd_yr"))): revenue \(money(JSON.get(f, "totrevenue"))), expenses \(money(JSON.get(f, "totfuncexpns"))), assets \(money(JSON.get(f, "totassetsend")))."
                    }
                } catch NewsroomError.http(_) {}
            }
            rows.append((line, []))
        }
        return rows.isEmpty ? [] : [sheet("Nonprofit filings: \(name)", "https://projects.propublica.org/nonprofits/search?q=" + e(name), "\(rows.count) organizations",
                                          "ProPublica Nonprofit Explorer (IRS Form 990)", rows)]
    }

    // ---- Government -----------------------------------------------------------------

    /// Federal Register rules and notices, and regulations.gov dockets.
    public static func rules(_ query: String, _ key: String) async throws -> [Finding] {
        var found: [Finding] = []
        let fr = try await self.json("https://www.federalregister.gov/api/v1/documents.json?per_page=6&order=relevance&fields%5B%5D=title&fields%5B%5D=type&fields%5B%5D=abstract&fields%5B%5D=html_url&fields%5B%5D=publication_date&fields%5B%5D=agencies&conditions%5Bterm%5D=" + e(query))
        for d in try JSON.arr(JSON.get(fr, "results")) {
            let agencies = try JSON.arr(JSON.get(d, "agencies")).map { S(JSON.get($0, "name")) }.filter { !$0.isEmpty }.joined(separator: ", ")
            let body = "\(S(JSON.get(d, "type"))) published in the Federal Register on \(S(JSON.get(d, "publication_date"))) by \(agencies).\n\(S(JSON.get(d, "abstract")))"
            found.append(Finding(title: S(JSON.get(d, "title")), url: S(JSON.get(d, "html_url")), summary: short(S(JSON.get(d, "abstract")), 200),
                                 date: S(JSON.get(d, "publication_date")), origin: "Federal Register", body: body))
        }
        do {
            let regs = try await self.json("https://api.regulations.gov/v4/documents?filter%5BsearchTerm%5D=\(e(query))&page%5Bsize%5D=5&sort=-postedDate&api_key=\(self.key(key))")
            for d in try JSON.arr(JSON.get(regs, "data")) {
                let a = JSON.get(d, "attributes")
                found.append(Finding(title: S(JSON.get(a, "title")), url: "https://www.regulations.gov/document/" + S(JSON.get(d, "id")),
                                     summary: "\(S(JSON.get(a, "documentType"))) in docket \(S(JSON.get(a, "docketId"))) (\(S(JSON.get(a, "agencyId"))))",
                                     date: first10(S(JSON.get(a, "postedDate"))), origin: "regulations.gov"))
            }
        } catch NewsroomError.http(_) {}
        return found
    }

    /// GovInfo: court opinions (courts) or congressional and government publications.
    public static func govInfo(_ query: String, _ courts: Bool, _ key: String) async throws -> [Finding] {
        let q = courts ? "\(query) collection:USCOURTS" : query
        let body = JSONValue.object([
            JSONMember("query", .string(q)), JSONMember("pageSize", .int(10)), JSONMember("offsetMark", .string("*")),
            JSONMember("sorts", .array([.object([JSONMember("field", .string("score")), JSONMember("sortOrder", .string("DESC"))])])),
        ])
        let json = try await postJson("https://api.govinfo.gov/search?api_key=" + self.key(key), body)
        var found: [Finding] = []
        for r in try JSON.arr(JSON.get(json, "results")) {
            let code = S(JSON.get(r, "collectionCode"))
            if !courts && code == "USCOURTS" { continue }
            let package = S(JSON.get(r, "packageId"))
            let granule = S(JSON.get(r, "granuleId"))
            let url = "https://www.govinfo.gov/content/pkg/\(package)/pdf/\(granule.isEmpty ? package : granule).pdf"
            let author = try JSON.arr(JSON.get(r, "governmentAuthor")).map(S).joined(separator: ", ")
            found.append(Finding(title: S(JSON.get(r, "title")), url: url, summary: "\(collection(code))\(author.isEmpty ? "" : " · " + author)",
                                 date: S(JSON.get(r, "dateIssued")), origin: "GovInfo"))
        }
        return found
    }

    static func collection(_ code: String) -> String {
        switch code {
        case "USCOURTS": return "Federal court opinion"
        case "CHRG": return "Congressional hearing"
        case "CRPT": return "Congressional report"
        case "CREC": return "Congressional Record"
        case "BILLS": return "Bill"
        case "PLAW": return "Public law"
        case "GAOREPORTS": return "GAO report"
        case "FR": return "Federal Register"
        case "CFR": return "Code of Federal Regulations"
        case "CPRT": return "Committee print"
        default: return code
        }
    }

    // ---- Documents, papers and history ----------------------------------------------

    /// Public documents on DocumentCloud and texts in the Internet Archive.
    public static func documents(_ query: String) async throws -> [Finding] {
        var found: [Finding] = []
        do {
            let dc = try await self.json("https://api.www.documentcloud.org/api/documents/search/?per_page=8&q=" + e(query))
            for d in try JSON.arr(JSON.get(dc, "results")) {
                let source = S(JSON.get(d, "source"))
                found.append(Finding(title: S(JSON.get(d, "title")), url: S(JSON.get(d, "canonical_url")),
                                     summary: "\(S(JSON.get(d, "page_count"))) pages\(source.isEmpty ? "" : " · " + source). \(short(S(JSON.get(d, "description")), 220))",
                                     date: first10(S(JSON.get(d, "created_at"))), origin: "DocumentCloud"))
            }
        } catch NewsroomError.http(_) {}
        do {
            let ia = try await self.json("https://archive.org/advancedsearch.php?rows=6&output=json&fl%5B%5D=identifier&fl%5B%5D=title&fl%5B%5D=date&fl%5B%5D=description&q=" + e("(\(query)) AND mediatype:texts"))
            for d in try JSON.arr(JSON.path(ia, "response", "docs")) {
                let description = JSON.get(d, "description")
                let text = description?.array != nil ? JSON.at(description, 0) : description
                found.append(Finding(title: S(JSON.get(d, "title")), url: "https://archive.org/details/" + S(JSON.get(d, "identifier")),
                                     summary: short(Wire.plain(S(text)), 220), date: first10(S(JSON.get(d, "date"))), origin: "Internet Archive"))
            }
        } catch NewsroomError.http(_) {}
        return found
    }

    static let atom = "http://www.w3.org/2005/Atom"

    /// Research papers from OpenAlex (abstracts kept as sources), plus PubMed and arXiv titles.
    public static func papers(_ query: String) async throws -> [Finding] {
        var found: [Finding] = []
        do {
            let oa = try await self.json("https://api.openalex.org/works?per-page=6&select=id,doi,title,publication_date,authorships,primary_location,abstract_inverted_index&search=" + e(query))
            for w in try JSON.arr(JSON.get(oa, "results")) {
                let authors = try JSON.arr(JSON.get(w, "authorships")).prefix(4).map { S(JSON.path($0, "author", "display_name")) }.filter { !$0.isEmpty }
                let venue = S(JSON.path(w, "primary_location", "source", "display_name"))
                let doi = S(JSON.get(w, "doi"))
                let abstractText = try abstract(JSON.get(w, "abstract_inverted_index"))
                let body = "\(authors.joined(separator: ", "))\(authors.isEmpty ? "" : ". ")\(venue.isEmpty ? "" : venue + ", ")\(S(JSON.get(w, "publication_date"))).\n\(abstractText)"
                found.append(Finding(title: S(JSON.get(w, "title")), url: doi.hasPrefix("http") ? doi : S(JSON.get(w, "id")), summary: short(abstractText, 200),
                                     date: S(JSON.get(w, "publication_date")), origin: "OpenAlex", body: abstractText.isEmpty ? "" : body))
            }
        } catch NewsroomError.http(_) {}
        do {
            let ids = try await self.json("https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=pubmed&retmode=json&retmax=5&term=" + e(query))
            let list = try JSON.arr(JSON.path(ids, "esearchresult", "idlist")).map(S).filter { !$0.isEmpty }
            if !list.isEmpty {
                let sum = try await self.json("https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi?db=pubmed&retmode=json&id=" + list.joined(separator: ","))
                for id in list {
                    let d = JSON.path(sum, "result", id)
                    let p = S(JSON.get(d, "sortpubdate"))
                    found.append(Finding(title: S(JSON.get(d, "title")), url: "https://pubmed.ncbi.nlm.nih.gov/\(id)/",
                                         summary: "\(S(JSON.get(d, "fulljournalname"))) · \(S(JSON.get(d, "sortfirstauthor")))",
                                         date: DotnetText.replace(first10(p), "/", "-"), origin: "PubMed"))
                }
            }
        } catch NewsroomError.http(_) {}
        do {
            let text = try await get("https://export.arxiv.org/api/query?max_results=4&search_query=" + e("all:" + query))
            let xml = try XML.load(Array(text.utf8))
            func child(_ e: XElement, _ name: String) -> String {
                e.children.first { $0.namespace == atom && $0.localName == name }?.value ?? ""
            }
            for entry in ([xml] + xml.descendants).filter({ $0.namespace == atom && $0.localName == "entry" }) {
                found.append(Finding(title: DotnetText.trim(Patterns.whitespace.replace(child(entry, "title"), " ")), url: child(entry, "id"),
                                     summary: short(DotnetText.trim(Patterns.whitespace.replace(child(entry, "summary"), " ")), 200),
                                     date: first10(child(entry, "published")), origin: "arXiv"))
            }
        } catch let x as NewsroomError where x.isHttpOrInvalidData {}
        return found.filter { !$0.title.isEmpty && $0.url.hasPrefix("http") }
    }

    /// An OpenAlex inverted index as text: each word at each of its positions.
    static func abstract(_ index: JSONValue?) throws -> String {
        guard let words = index?.members else { return "" }
        var placed: [Int: String] = [:]
        for m in words {
            for p in try JSON.arr(m.value) {
                guard let at = p.int else { throw NewsroomError.invalidOperation("The node must be a number.") }
                placed[Int(at)] = m.key
            }
        }
        return placed.keys.sorted().map { placed[$0]! }.joined(separator: " ")
    }

    /// Historic American newspapers, 1756–1963, from the Library of Congress.
    public static func history(_ query: String) async throws -> [Finding] {
        let json = try await self.json("https://www.loc.gov/collections/chronicling-america/?fo=json&c=8&at=results&q=" + e(query))
        var found: [Finding] = []
        for r in try JSON.arr(JSON.get(json, "results")) {
            let text = DotnetText.trim(Patterns.whitespace.replace(S(JSON.at(JSON.get(r, "description"), 0)), " "))
            let part = S(JSON.at(JSON.get(r, "partof_title"), 0))
            let paper = part.isEmpty ? S(JSON.get(r, "title")) : part
            let url = S(JSON.get(r, "id"))
            if url.isEmpty { continue }
            let named = titleCaseKeepingCapitals(paper)
            let date = S(JSON.get(r, "date"))
            found.append(Finding(title: "\(named), \(date)", url: url, summary: short(text, 220), date: date, origin: "Library of Congress, Chronicling America",
                                 body: DotnetText.length(text) > 80 ? "\(named), \(date) (newspaper page text, read by machine):\n\(text)" : ""))
        }
        return found
    }

    // ---- Relationships --------------------------------------------------------------

    static let littleSis: [Int: String] = [
        1: "works_for", 2: "member_of", 3: "member_of", 4: "related_to", 5: "donated_to", 6: "paid",
        7: "lobbied", 8: "associate_of", 9: "associate_of", 10: "owns", 11: "part_of", 12: "other",
    ]

    /// Wikidata properties that tie parties together, and the fact each states.
    static let wikiTies: [(property: String, relation: String, reverse: Bool, from: String, to: String)] = [
        ("P108", "works_for", false, "person", "organization"),
        ("P39", "works_for", false, "person", "thing"),
        ("P463", "member_of", false, "thing", "organization"),
        ("P102", "member_of", false, "person", "organization"),
        ("P127", "owns", true, "thing", "thing"),
        ("P1830", "owns", false, "thing", "thing"),
        ("P749", "owns", true, "organization", "organization"),
        ("P355", "owns", false, "organization", "organization"),
        ("P112", "founded", true, "person", "organization"),
        ("P169", "leads", true, "person", "organization"),
        ("P488", "leads", true, "person", "organization"),
        ("P3320", "member_of", true, "person", "organization"),
        ("P26", "related_to", false, "person", "person"),
        ("P40", "related_to", false, "person", "person"),
        ("P22", "related_to", false, "person", "person"),
        ("P25", "related_to", false, "person", "person"),
        ("P3373", "related_to", false, "person", "person"),
        ("P1038", "related_to", false, "person", "person"),
        ("P69", "member_of", false, "person", "organization"),
    ]

    static let labelIdRx = Rx(#"^Q\d+|\bQ\d+$"#)
    static let partyRx = Rx(#"/(person|org)/\d+-([^/?#]+)"#)

    /// Documented relationships of a person or organization: LittleSis and Wikidata.
    public static func ties(_ name: String, _ context: String) async throws -> [Finding] {
        var found: [Finding] = []
        do {
            let search = try await self.json("https://littlesis.org/api/entities/search?q=" + e(name))
            let key = Desk.nameKey(name)
            if let entity = try JSON.arr(JSON.get(search, "data")).first(where: { DotnetText.ordinalEquals(Desk.nameKey(S(JSON.path($0, "attributes", "name"))), key) }) {
                let id = S(JSON.get(entity, "id"))
                let label = S(JSON.path(entity, "attributes", "name"))
                let rel = try await self.json("https://littlesis.org/api/entities/\(id)/relationships")
                var rows: [(line: String, facts: [RecordFact])] = []
                for r in try JSON.arr(JSON.get(rel, "data")).prefix(60) {
                    let a = JSON.get(r, "attributes")
                    let first = party(S(JSON.get(r, "entity")))
                    let second = party(S(JSON.get(r, "related")))
                    if first.name.isEmpty || second.name.isEmpty { continue }
                    let when = [S(JSON.get(a, "start_date")), S(JSON.get(a, "end_date"))].filter { !$0.isEmpty }.joined(separator: "–")
                    let amount = money(JSON.get(a, "amount"))
                    let line = DotnetText.trimEnd(DotnetText.trim(Patterns.whitespace.replace(S(JSON.get(a, "description")), " ")), ".")
                        + (amount.isEmpty ? "" : ", \(amount)") + (when.isEmpty ? "" : " (\(when))") + "."
                    let category = JSON.get(a, "category_id")
                    let relation = littleSis[category.flatMap { $0.int }.map { Int($0) } ?? 12] ?? "other"
                    rows.append((line, [RecordFact(subject: first.name, subjectKind: first.kind, relation: relation, object: second.name, objectKind: second.kind,
                                                   date: S(JSON.get(a, "start_date")), line: line)]))
                }
                if !rows.isEmpty {
                    found.append(sheet("Relationships on LittleSis: \(label)", "https://littlesis.org/entities/\(id)", "\(rows.count) relationships", "LittleSis (CC BY-SA 4.0)", rows,
                                       S(JSON.path(entity, "attributes", "blurb"))))
                }
            }
        } catch NewsroomError.http(_) {}
        do {
            if let who = try await match(name, context) {
                let values = distinctStrings(wikiTies.map { "wdt:" + $0.property }).joined(separator: " ")
                let sparql = "SELECT ?p ?s ?sLabel ?o ?oLabel WHERE { VALUES ?p { \(values) } { wd:\(who.id) ?p ?o . BIND(wd:\(who.id) AS ?s) } UNION { ?s ?p wd:\(who.id) . BIND(wd:\(who.id) AS ?o) } SERVICE wikibase:label { bd:serviceParam wikibase:language \"en\". } } LIMIT 80"
                let json = try await self.json("https://query.wikidata.org/sparql?format=json&query=" + e(sparql))
                var rows: [(line: String, facts: [RecordFact])] = []
                for b in try JSON.arr(JSON.path(json, "results", "bindings")) {
                    let property = DotnetText.split(S(JSON.path(b, "p", "value")), "/").last ?? ""
                    let s = S(JSON.path(b, "sLabel", "value")), o = S(JSON.path(b, "oLabel", "value"))
                    guard let tie = wikiTies.first(where: { $0.property == property }), !s.isEmpty, !o.isEmpty, !labelIdRx.isMatch(s + o) else { continue }
                    let (from, to) = tie.reverse ? (o, s) : (s, o)
                    let line = "\(from) \(Facts.phrase(tie.relation)) \(to) (Wikidata \(property))."
                    rows.append((line, [RecordFact(subject: from, subjectKind: tie.from, relation: tie.relation, object: to, objectKind: tie.to, date: "", line: line)]))
                }
                if !rows.isEmpty {
                    var seen = Set<Units>()
                    let unique = rows.filter { seen.insert(Units($0.line)).inserted }
                    // The summary counts the rows before duplicates are removed, as Windows does.
                    found.append(sheet("Relationships on Wikidata: \(who.label)", who.url, "\(rows.count) relationships", "Wikidata (CC0)", unique, who.description))
                }
            }
        } catch let x as NewsroomError where x.isHttpOrInvalidData {}
        return found
    }

    static func party(_ url: String) -> (name: String, kind: String) {
        guard let m = partyRx.firstMatch(url) else { return ("", "") }
        return (DotnetText.replace(Http.unescapeData(m.group(2)), "_", " "), m.group(1) == "person" ? "person" : "organization")
    }
}
