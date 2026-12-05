using System.Diagnostics;

namespace Newsroom;

/// <summary>
/// A short invented news story with known facts, used to compare models on this PC on the
/// work the newsroom actually asks of them. Nothing leaves the PC. Every name is made up.
/// </summary>
public static class Trial
{
    public const string Title = "Harlow County water contract went to firm tied to commissioner, records show";
    public const string Date = "2025-03-14";

    public const string Story =
        "The Harlow County Board of Commissioners approved a $4.2 million contract with Brightwell Engineering in June 2023 to redesign the county's water treatment plant, according to meeting minutes obtained by the Ridgeford Ledger. "
        + "Commissioner Dana Okafor voted for the contract. State filings show that Okafor's brother-in-law, Martin Vale, is the chief operating officer of Brightwell Engineering. "
        + "Okafor did not disclose the relationship before the vote. In a statement on Tuesday, Okafor denied any conflict of interest and said she had \"no financial stake\" in the firm. "
        + "Campaign finance reports show Brightwell Engineering donated $15,000 to the Harlow Forward political action committee in 2022. Harlow Forward funded mailers supporting Okafor's re-election that autumn. "
        + "In August 2023, the county's utilities director, Priya Raman, warned the board in a memo that Brightwell's design left the plant without a backup filtration line. "
        + "The board approved the design over her objection, and Raman resigned in October 2023. "
        + "In January 2025, the Harlow County Health Department reported elevated lead levels in 212 homes served by the plant. "
        + "The State Ethics Commission opened an investigation into Okafor in February 2025, a commission spokesperson confirmed. "
        + "Separately, residents of the Eastgate neighborhood sued Brightwell Engineering in March 2025, alleging negligence in the plant's design. "
        + "Brightwell Engineering is a subsidiary of Calder Group, a holding company based in Denver. "
        + "Vale said in an email that he \"played no role\" in the bid and that Brightwell won the work on merit.";

    /// <summary>One fact the story states. A model finds it when it names both parties with a fitting relation.</summary>
    public sealed record Key(string Subject, string Object, string[] Families, string What);

    public static readonly Key[] Keys =
    [
        new("Harlow County", "Brightwell", ["favor", "money"], "The county board approved the contract with Brightwell"),
        new("Okafor", "contract", ["favor", "statement", "other"], "Okafor voted for the contract"),
        new("Vale", "Brightwell", ["tie"], "Martin Vale is an officer of Brightwell"),
        new("Vale", "Okafor", ["tie"], "Vale is Okafor's brother-in-law"),
        new("Okafor", "conflict", ["denial", "statement"], "Okafor denied a conflict of interest"),
        new("Brightwell", "Harlow Forward", ["money"], "Brightwell donated to Harlow Forward"),
        new("Harlow Forward", "Okafor", ["money", "other"], "Harlow Forward funded mailers for Okafor"),
        new("Raman", "board", ["warning", "contact"], "Raman warned the board about the design"),
        new("Health Department", "lead", ["warning", "statement", "harm", "other"], "The health department reported lead in homes"),
        new("Ethics Commission", "Okafor", ["scrutiny"], "The ethics commission is investigating Okafor"),
        new("Eastgate", "Brightwell", ["scrutiny"], "Eastgate residents sued Brightwell"),
        new("Brightwell", "Calder", ["tie"], "Brightwell is part of Calder Group"),
    ];

    public sealed record Result(string Model, int Found, int Total, int Invented, int Facts, int ExactQuotes, double Seconds, string When)
    {
        public int ExactPercent => Facts == 0 ? 0 : (int)Math.Round(100.0 * ExactQuotes / Facts);

        public string Save() => string.Join("|", Found, Total, Invented, Facts, ExactQuotes, Seconds.ToString("0.0", System.Globalization.CultureInfo.InvariantCulture), When);

        public static Result? Load(string model, string saved)
        {
            var p = saved.Split('|');
            if (p.Length < 7 || !int.TryParse(p[0], out var found))
                return null;
            return new(model, found, int.Parse(p[1]), int.Parse(p[2]), int.Parse(p[3]), int.Parse(p[4]),
                double.Parse(p[5], System.Globalization.CultureInfo.InvariantCulture), p[6]);
        }
    }

    public static string SettingFor(string modelFile) => "trial:" + Path.GetFileName(modelFile);

    static bool Has(string text, string key) => text.Contains(key, StringComparison.OrdinalIgnoreCase);

    /// <summary>Scores what a model read from the story.</summary>
    public static Result Score(string model, List<Facts.Found> found, double seconds)
    {
        var story = new Article(0, Title, "https://example.invalid/trial", Story, Date);
        var whole = Title + " " + Story;
        var found_keys = Keys.Count(k =>
            found.Any(f =>
                k.Families.Contains(Facts.Family(f.Relation))
                && ((Has(f.Subject, k.Subject) && (Has(f.Object, k.Object) || Has(f.Quote, k.Object)))
                    || (Has(f.Object, k.Subject) && Has(f.Subject, k.Object)))
            )
        );
        int invented = 0, exact = 0;
        foreach (var f in found)
        {
            var quote = f.Quote.Trim().Trim('"', '“', '”');
            if (quote.Length >= 12 && whole.Contains(quote, StringComparison.OrdinalIgnoreCase))
                exact++;
            var named = Facts.Named(f.Subject, whole, f.SubjectKind == "person")
                && (f.ObjectKind is "amount" or "text" || Facts.Named(f.Object, whole, f.ObjectKind == "person"));
            if (!named || Facts.Snap(f.Quote, f.Subject + " " + f.Object, story) == null)
                invented++;
        }
        return new(model, found_keys, Keys.Length, invented, found.Count, exact, seconds, DateTime.Now.ToString("yyyy-MM-dd"));
    }

    /// <summary>Runs the loaded model on the story and scores it.</summary>
    public static async Task<Result> Run(Models models, string model, CancellationToken ct)
    {
        var clock = Stopwatch.StartNew();
        var found = await Facts.Extract(models, Title, Date, Story, ct);
        return Score(Path.GetFileName(model), found, clock.Elapsed.TotalSeconds);
    }
}
