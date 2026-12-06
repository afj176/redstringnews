namespace Newsroom;

/// <summary>The fictional Northbrook case from the web edition, for a first look at the app.</summary>
public static class Sample
{
    public const string Model = "Fictional sample";
    public const string Suffix = "northbrook.example";

    static readonly (string Host, string Title, string Body)[] articles =
    [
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
    ];

    /// <summary>What the official records in the sample say, so its connections can be shown (data.md 17).</summary>
    static readonly (string Host, RecordFact Fact)[] facts =
    [
        ("sentinel", new("Northbrook Water Authority", "organization", "removed_report", "the 2024 Q3 water-quality report", "", "2026-01", "The 2024 Q3 water-quality report for the Northbrook Reservoir has been quietly removed from the city's public records portal.")),
        ("sentinel", new("Marcus Hale", "person", "leads", "Northbrook Water Authority", "organization", "", "The Authority's director, Marcus Hale, did not appear at a scheduled council briefing on Friday.")),
        ("records", new("Northbrook Water Authority", "organization", "awarded_contract_to", "Pelican Capital LLC", "organization", "2025-11-30", "The transfer came eleven days after the no-bid contract was executed.")),
        ("records", new("Northbrook Water Authority", "organization", "paid", "Pelican Capital LLC", "organization", "2025-12-11", "A $4,212,000 wire was transferred from the Northbrook Water Authority maintenance account to Pelican Capital LLC on December 11, 2025.")),
        ("registry", new("Pelican Capital LLC", "organization", "registered_in", "Delaware", "place", "2025-08", "Pelican Capital LLC was incorporated in Delaware in August 2025.")),
        ("registry", new("Daniel Vance", "person", "leads", "Pelican Capital LLC", "organization", "", "The listed principal is Daniel Vance, a former director of state enforcement.")),
        ("transit", new("Janet Pyle", "person", "works_for", "Northbrook Water Authority", "organization", "", "Janet Pyle, senior compliance analyst at the Water Authority, was last seen entering Northbrook Central Station on April 22.")),
        ("transit", new("Janet Pyle", "person", "complained_about", "Northbrook Water Authority", "organization", "2025-03", "Pyle had filed two internal complaints regarding Intake 4 testing irregularities in March.")),
    ];

    static string Url(string host) => $"https://{host}.{Suffix}/rsn-207";

    public static long Load(Desk desk)
    {
        var existing = desk.Cases().FirstOrDefault(c => c.Model == Model);
        if (existing != null)
            return existing.Id;
        foreach (var (host, title, body) in articles)
            desk.AddArticle(title, Url(host), body, DateTime.UtcNow.ToString("O"));
        var rows = desk.Articles().Where(a => a.Url.Contains(Suffix)).ToList();
        long Id(string host) => rows.Single(a => a.Url == Url(host)).Id;
        var draft = new Draft(
            "The Northbrook Files: who drained the reservoir reports?",
            "A water-quality report vanished from Northbrook's public archive weeks after a no-bid contractor was paid in full. The analyst who raised the testing problems has not been seen since April. This case is fictional.",
            [
                new(
                    "The city removed the Q3 water-quality report from its public portal.",
                    Id("sentinel"),
                    "has been quietly removed from the city's public records portal"
                ),
                new(
                    "Cached copies show a solvent at Intake 4.",
                    Id("sentinel"),
                    "an unidentified solvent at Intake 4"
                ),
                new(
                    "Pelican Capital was paid $4.2M eleven days after a no-bid contract.",
                    Id("records"),
                    "eleven days after the no-bid contract was executed"
                ),
                new(
                    "Pelican's principal, Daniel Vance, is a former state enforcement director.",
                    Id("registry"),
                    "The listed principal is Daniel Vance, a former director of state enforcement"
                ),
                new(
                    "Janet Pyle had filed two complaints about Intake 4 testing.",
                    Id("transit"),
                    "Pyle had filed two internal complaints regarding Intake 4 testing irregularities"
                ),
                new(
                    "Director Marcus Hale missed the council briefing.",
                    Id("sentinel"),
                    "Marcus Hale, did not appear at a scheduled council briefing"
                ),
            ],
            "Who ordered the report taken down?"
        );
        var id = desk.SaveDraft(draft, Model, rows);
        desk.SaveMeta(
            id,
            new CaseMeta
            {
                States =
                [
                    "verified",
                    "verified",
                    "verified",
                    "unverified",
                    "unverified",
                    "disputed",
                ],
                People =
                [
                    new("Daniel Vance", "Principal, Pelican Capital", "pending"),
                    new("Janet Pyle", "Compliance analyst", "cleared"),
                    new("Marcus Hale", "Director, Water Authority", "flagged"),
                ],
            }
        );
        foreach (var (host, fact) in facts)
            Facts.Store(desk, rows.Single(a => a.Url == Url(host)), [fact]);
        desk.AddCaseSources(id, rows.Select(a => a.Id));
        desk.SaveLinks(id, Connections.Find(desk, id));
        return id;
    }

    public static void Remove(Desk desk) => desk.RemoveSample(Model, "%." + Suffix + "/%");
}
