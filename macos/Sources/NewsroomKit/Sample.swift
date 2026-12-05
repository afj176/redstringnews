// The fictional Northbrook case from the web edition, for a first look at the app
// (windows/Newsroom/Sample.cs, data.md 17, shared/fixtures/sample-case.json).
import Foundation

public enum Sample {
    public static let model = "Fictional sample"
    static let suffix = "northbrook.example"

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

    static func url(_ host: String) -> String { "https://\(host).\(suffix)/rsn-207" }

    /// Loads the sample case (once) and returns its id.
    @discardableResult
    public static func load(_ desk: Desk) throws -> Int64 {
        if let existing = try desk.cases().first(where: { $0.model == model }) { return existing.id }
        for a in articles { try desk.addArticle(a.title, url(a.host), a.body, Clock.isoNow()) }
        let rows = try desk.articles().filter { DotnetText.containsOrdinal($0.url, suffix) }
        func id(_ host: String) throws -> Int64 {
            let matches = rows.filter { $0.url == url(host) }
            guard matches.count == 1 else { throw NewsroomError.invalidOperation("Sequence contains no matching element") }
            return matches[0].id
        }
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
        return caseId
    }

    /// Removes the sample case and its sources.
    public static func remove(_ desk: Desk) throws {
        try desk.removeSample(model, "%." + suffix + "/%")
    }
}
