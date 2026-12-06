// The fictional Northbrook case from the web edition, for a first look at the app
// (windows/Newsroom/Sample.cs, data.md 17, shared/fixtures/sample-case.json).
import Foundation

public enum Sample {
    public static let model = "Fictional sample"
    public static let suffix = "northbrook.example"

    static let articles: [(host: String, title: String, body: String)] = [
        (
            "sentinel",
            "Reservoir contamination report pulled from public archive",
            "The 2024 Q3 water-quality report for the Northbrook Reservoir has been quietly removed from the city's public records portal. Cached copies show detectable levels of trihalomethane and an unidentified solvent at Intake 4. The Authority's director, Marcus Hale, did not appear at a scheduled council briefing on Friday."
        ),
        (
            "records",
            "Outbound wire from Water Authority maintenance account",
            "A $4,212,000 wire was transferred from the Northbrook Water Authority maintenance account to Pelican Capital LLC on December 11, 2025. The transfer came eleven days after the no-bid contract was executed."
        ),
        (
            "registry",
            "Pelican Capital LLC filing history",
            "Pelican Capital LLC was incorporated in Delaware in August 2025. Its registered agent address corresponds to a mailbox shared with three other entities. The listed principal is Daniel Vance, a former director of state enforcement."
        ),
        (
            "transit",
            "Compliance analyst last seen at Central Station",
            "Janet Pyle, senior compliance analyst at the Water Authority, was last seen entering Northbrook Central Station on April 22. Pyle had filed two internal complaints regarding Intake 4 testing irregularities in March."
        ),
    ]

    /// What the official records in the sample say, so its connections can be shown (data.md 17).
    static let facts: [(host: String, fact: RecordFact)] = [
        ("sentinel", RecordFact(subject: "Northbrook Water Authority", subjectKind: "organization", relation: "removed_report", object: "the 2024 Q3 water-quality report", objectKind: "", date: "2026-01", line: "The 2024 Q3 water-quality report for the Northbrook Reservoir has been quietly removed from the city's public records portal.")),
        ("sentinel", RecordFact(subject: "Marcus Hale", subjectKind: "person", relation: "leads", object: "Northbrook Water Authority", objectKind: "organization", date: "", line: "The Authority's director, Marcus Hale, did not appear at a scheduled council briefing on Friday.")),
        ("records", RecordFact(subject: "Northbrook Water Authority", subjectKind: "organization", relation: "awarded_contract_to", object: "Pelican Capital LLC", objectKind: "organization", date: "2025-11-30", line: "The transfer came eleven days after the no-bid contract was executed.")),
        ("records", RecordFact(subject: "Northbrook Water Authority", subjectKind: "organization", relation: "paid", object: "Pelican Capital LLC", objectKind: "organization", date: "2025-12-11", line: "A $4,212,000 wire was transferred from the Northbrook Water Authority maintenance account to Pelican Capital LLC on December 11, 2025.")),
        ("registry", RecordFact(subject: "Pelican Capital LLC", subjectKind: "organization", relation: "registered_in", object: "Delaware", objectKind: "place", date: "2025-08", line: "Pelican Capital LLC was incorporated in Delaware in August 2025.")),
        ("registry", RecordFact(subject: "Daniel Vance", subjectKind: "person", relation: "leads", object: "Pelican Capital LLC", objectKind: "organization", date: "", line: "The listed principal is Daniel Vance, a former director of state enforcement.")),
        ("transit", RecordFact(subject: "Janet Pyle", subjectKind: "person", relation: "works_for", object: "Northbrook Water Authority", objectKind: "organization", date: "", line: "Janet Pyle, senior compliance analyst at the Water Authority, was last seen entering Northbrook Central Station on April 22.")),
        ("transit", RecordFact(subject: "Janet Pyle", subjectKind: "person", relation: "complained_about", object: "Northbrook Water Authority", objectKind: "organization", date: "2025-03", line: "Pyle had filed two internal complaints regarding Intake 4 testing irregularities in March.")),
    ]

    static func url(_ host: String) -> String { "https://\(host).\(suffix)/rsn-207" }

    /// Loads the sample case (once) and returns its id.
    @discardableResult
    public static func load(_ desk: Desk) throws -> Int64 {
        if let existing = try desk.cases().first(where: { $0.model == model }) { return existing.id }
        for a in articles { try desk.addArticle(a.title, url(a.host), a.body, Clock.isoNow()) }
        let rows = try desk.articles().filter { DotnetText.containsOrdinal($0.url, suffix) }
        func row(_ host: String) throws -> Article {
            let matches = rows.filter { DotnetText.ordinalEquals($0.url, url(host)) }
            guard matches.count == 1 else { throw NewsroomError.invalidOperation("Sequence contains no matching element") }
            return matches[0]
        }
        func id(_ host: String) throws -> Int64 { try row(host).id }
        let draft = Draft(
            title: "The Northbrook Files: who drained the reservoir reports?",
            summary: "A water-quality report vanished from Northbrook's public archive weeks after a no-bid contractor was paid in full. The analyst who raised the testing problems has not been seen since April. This case is fictional.",
            claims: [
                Claim(text: "The city removed the Q3 water-quality report from its public portal.", source: try id("sentinel"),
                      quote: "has been quietly removed from the city's public records portal"),
                Claim(text: "Cached copies show a solvent at Intake 4.", source: try id("sentinel"),
                      quote: "an unidentified solvent at Intake 4"),
                Claim(text: "Pelican Capital was paid $4.2M eleven days after a no-bid contract.", source: try id("records"),
                      quote: "eleven days after the no-bid contract was executed"),
                Claim(text: "Pelican's principal, Daniel Vance, is a former state enforcement director.", source: try id("registry"),
                      quote: "The listed principal is Daniel Vance, a former director of state enforcement"),
                Claim(text: "Janet Pyle had filed two complaints about Intake 4 testing.", source: try id("transit"),
                      quote: "Pyle had filed two internal complaints regarding Intake 4 testing irregularities"),
                Claim(text: "Director Marcus Hale missed the council briefing.", source: try id("sentinel"),
                      quote: "Marcus Hale, did not appear at a scheduled council briefing"),
            ],
            openQuestion: "Who ordered the report taken down?")
        let caseId = try desk.saveDraft(draft, model, rows)
        try desk.saveMeta(caseId, CaseMeta(
            states: ["verified", "verified", "verified", "unverified", "unverified", "disputed"],
            people: [
                Person(name: "Daniel Vance", role: "Principal, Pelican Capital", legal: "pending"),
                Person(name: "Janet Pyle", role: "Compliance analyst", legal: "cleared"),
                Person(name: "Marcus Hale", role: "Director, Water Authority", legal: "flagged"),
            ]))
        for (host, fact) in facts { _ = try Facts.store(desk, try row(host), [fact]) }
        try desk.addCaseSources(caseId, rows.map(\.id))
        _ = try desk.saveLinks(caseId, try Connections.find(desk, caseId))
        return caseId
    }

    /// Removes the sample case and its sources.
    public static func remove(_ desk: Desk) throws {
        try desk.removeSample(model, "%." + suffix + "/%")
    }
}
