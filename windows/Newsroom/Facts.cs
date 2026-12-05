using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>A fact read straight from a structured record, with the record line that states it.</summary>
public sealed record RecordFact(
    string Subject,
    string SubjectKind,
    string Relation,
    string Object,
    string ObjectKind,
    string Date,
    string Line
);

/// <summary>
/// Reads sources for facts: who did what to whom, and when. Every fact keeps the exact words
/// of its source, held to the same word-for-word standard as a draft's claims.
/// </summary>
public static class Facts
{
    /// <summary>
    /// The relations a fact can state, with how each reads in a sentence and the family today's
    /// connection finder groups it in: the whole relation tree of shared/ontology/relations.json.
    /// </summary>
    public static readonly (string Key, string Phrase, string Family)[] Relations =
        Ontology.Relations.Select(r => (r.Key, r.Phrase, r.Family)).ToArray();

    /// <summary>
    /// The relations an editor picks from when adding or correcting a fact: the 30 everyday ones,
    /// in this order. A fact's own relation is added when it is not among them.
    /// </summary>
    public static readonly string[] Common =
    [
        "works_for", "leads", "member_of", "appointed", "owns", "founded", "related_to", "associate_of",
        "paid", "funded", "donated_to", "lobbied", "contracted_with", "approved", "decided", "regulates",
        "investigated", "sued", "charged", "warned", "knew_of", "denied", "said", "met_with",
        "communicated_with", "located_in", "part_of", "affected", "caused", "other",
    ];

    /// <summary>The picker's relations for a fact: Common, plus the fact's own when it is not among them.</summary>
    public static (string Key, string Phrase, string Family)[] Picker(string current = "") =>
        Common.Concat(current != "" && !Common.Contains(current) && Ontology.Get(current) != null ? [current] : Array.Empty<string>())
            .Select(k => (k, Phrase(k), Family(k)))
            .ToArray();

    public static string Phrase(string relation) => Ontology.Get(relation)?.Phrase ?? relation.Replace('_', ' ');

    public static string Family(string relation) => Ontology.Get(relation)?.Family ?? "other";

    /// <summary>How sure the source is that a fact happened.</summary>
    public static readonly string[] Modalities = ["stated", "alleged", "disputed", "planned", "reported", "not"];

    static readonly string[] kinds = ["person", "organization", "place", "thing", "event"];

    static string Prompt(string file)
    {
        using var stream = typeof(Facts).Assembly.GetManifestResourceStream("prompts." + file)
            ?? throw new InvalidOperationException("Missing prompt " + file);
        return new StreamReader(stream).ReadToEnd();
    }

    static readonly JsonNode schema = JsonNode.Parse(Prompt("facts-schema.json"))!;

    /// <summary>
    /// Reads one source for facts, unless this version of it was read before. Returns how many
    /// new facts were stored.
    /// </summary>
    public static async Task<int> Read(Desk desk, Models models, Article source, string model, CancellationToken ct)
    {
        var text = source.Body;
        var digest = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(source.Title + "\n" + text)))[..24];
        if (desk.FactsRead(source.Id, digest) || text.Length < 120)
            return 0;
        // Three characters a token, leaving room for the instructions and the answer.
        var window = Math.Clamp((models.Context - 2200) * 3, 3000, 24000);
        int added = 0;
        for (int start = 0, pass = 0; start < text.Length && pass < 3; start += window, pass++)
        {
            var part = text.Substring(start, Math.Min(window, text.Length - start));
            added += Store(desk, source, await Extract(models, source.Title, source.Date, part, ct));
        }
        desk.MarkFactsRead(source.Id, digest, Path.GetFileName(model));
        return added;
    }

    /// <summary>Asks the model for the facts in one piece of text. Nothing is checked or stored.</summary>
    public static async Task<List<Found>> Extract(Models models, string title, string date, string text, CancellationToken ct) =>
        Parse(
            await models.Chat(
                Prompt("facts-system.txt"),
                Prompt("facts-extract.txt").Replace("{{title}}", title).Replace("{{date}}", date).Replace("{{text}}", text),
                ct,
                schema,
                2800
            )
        );

    public sealed record Found(
        string Subject,
        string SubjectKind,
        string Relation,
        string Object,
        string ObjectKind,
        string Date,
        string Quote,
        string SubjectType = "",
        string Family = "",
        string ObjectType = "",
        string Until = "",
        string Amount = "",
        string Role = "",
        string Place = "",
        string Modality = "stated"
    );

    public static List<Found> Parse(string json)
    {
        try
        {
            return JsonNode.Parse(json)?["Facts"]?.AsArray()
                    .Select(n => new Found(
                        n?["Subject"]?.ToString().Trim() ?? "",
                        n?["SubjectKind"]?.ToString() ?? "thing",
                        n?["Relation"]?.ToString() ?? "other",
                        n?["Object"]?.ToString().Trim() ?? "",
                        n?["ObjectKind"]?.ToString() ?? "text",
                        n?["Date"]?.ToString().Trim() ?? "",
                        n?["Quote"]?.ToString().Trim() ?? "",
                        n?["SubjectType"]?.ToString().Trim() ?? "",
                        n?["Family"]?.ToString().Trim() ?? "",
                        n?["ObjectType"]?.ToString().Trim() ?? "",
                        n?["Until"]?.ToString().Trim() ?? "",
                        n?["Amount"]?.ToString().Trim() ?? "",
                        n?["Role"]?.ToString().Trim() ?? "",
                        n?["Place"]?.ToString().Trim() ?? "",
                        n?["Modality"]?.ToString().Trim() ?? "stated"
                    ))
                    .ToList()
                ?? [];
        }
        catch (JsonException)
        {
            return [];
        }
    }

    /// <summary>
    /// Keeps the facts the source supports: both parties named in it, and a quotation that is
    /// in it word for word, or that closely matches one of its sentences (which then replaces it).
    /// </summary>
    public static int Store(Desk desk, Article source, IEnumerable<Found> found)
    {
        var whole = source.Title + "\n" + source.Body;
        int added = 0;
        desk.Batch(() =>
        {
            foreach (var f in found)
            {
                bool person = f.SubjectKind == "person";
                if (!Present(f.Subject, whole, person) || f.Subject.Length < 2)
                    continue;
                bool party = kinds.Contains(f.ObjectKind);
                if (party && !Present(f.Object, whole, f.ObjectKind == "person"))
                    continue;
                if (!party && f.Object.Length == 0)
                    continue;
                var quote = Snap(f.Quote, f.Subject + " " + f.Object, source);
                if (quote == null)
                    continue;
                // The passage the quotation comes from must name both parties: a sentence about
                // something else, however many words it shares, does not support the fact.
                var near = Near(whole, quote);
                if (!Present(f.Subject, near, person) || party && !Present(f.Object, near, f.ObjectKind == "person"))
                    continue;
                var subject = desk.Resolve(f.Subject, kinds.Contains(f.SubjectKind) ? f.SubjectKind : "thing", source.Id);
                var obj = party ? desk.Resolve(f.Object, f.ObjectKind, source.Id) : 0;
                // A party does not pay, fund or lead itself; that is a misreading.
                if (subject == 0 || obj == subject)
                    continue;
                var relation = Ontology.Map(f.Relation, f.Family);
                var detail = new FactDetail(
                    Cut(f.Relation.Trim(), 80),
                    Modalities.Contains(f.Modality) ? f.Modality : "stated",
                    Cut(f.Amount, 60),
                    Cut(f.Role, 80),
                    Cut(f.Place, 90),
                    Day(f.Until)
                );
                if (desk.AddFact(subject, relation, obj, party ? "" : f.Object, Day(f.Date), source.Id, quote, "model", detail) > 0)
                    added++;
                desk.SetFine(subject, Ontology.Fine(Veiled(f.Subject, person) ? "person/unnamed" : f.SubjectType, kinds.Contains(f.SubjectKind) ? f.SubjectKind : "thing"));
                if (party)
                    desk.SetFine(obj, Ontology.Fine(Veiled(f.Object, f.ObjectKind == "person") ? "person/unnamed" : f.ObjectType, f.ObjectKind));
            }
        });
        return added;
    }

    /// <summary>Stores facts read from a structured record. The record's own line is the quotation.</summary>
    public static int Store(Desk desk, Article source, IEnumerable<RecordFact> found)
    {
        int added = 0;
        desk.Batch(() =>
        {
            foreach (var f in found)
            {
                if (f.Subject.Trim().Length < 2 || f.Object.Trim().Length == 0 || !source.Body.Contains(f.Line))
                    continue;
                var subject = desk.Resolve(f.Subject, f.SubjectKind, source.Id);
                bool party = kinds.Contains(f.ObjectKind);
                var obj = party ? desk.Resolve(f.Object, f.ObjectKind, source.Id) : 0;
                if (desk.AddFact(subject, f.Relation, obj, party ? "" : f.Object, Day(f.Date), source.Id, f.Line, "record") > 0)
                    added++;
            }
        });
        return added;
    }

    /// <summary>Trimmed and cut to at most n characters.</summary>
    static string Cut(string s, int n) => (s = (s ?? "").Trim()).Length > n ? s[..n].TrimEnd() : s;

    /// <summary>A date as YYYY, YYYY-MM or YYYY-MM-DD, or empty.</summary>
    public static string Day(string date)
    {
        var m = Regex.Match(date ?? "", @"^(\d{4})(?:-(\d{2}))?(?:-(\d{2}))?");
        if (!m.Success || int.Parse(m.Groups[1].Value) is < 1700 or > 2100)
            return "";
        return m.Value.TrimEnd('-');
    }

    /// <summary>True when the source names the party, in full, by surname, or by acronym.</summary>
    /// <summary>The quotation with the sentence or two before it, where a pronoun's subject is named.</summary>
    static string Near(string whole, string quote)
    {
        var at = whole.IndexOf(quote, StringComparison.OrdinalIgnoreCase);
        if (at < 0)
            return quote;
        var start = Math.Max(0, at - 240);
        return whole[start..Math.Min(whole.Length, at + quote.Length)];
    }

    /// <summary>A person the source describes but does not name (Ontology.Unnamed).</summary>
    static bool Veiled(string name, bool person) => person && Ontology.Unnamed(name);

    /// <summary>Named, or, for an unnamed person, <see cref="Described"/>.</summary>
    static bool Present(string name, string text, bool person) =>
        Veiled(name, person) ? Described(name, text) : Named(name, text, person);

    /// <summary>What says a source keeps someone's name back (research.md 6.3).</summary>
    static readonly string[] withheld =
    [
        "unnamed", "anonymous", "anonymity", "not named", "not be named", "not to be named", "not authorized",
        "not authorised", "declined to be identified", "declined to be named", "not identified", "familiar with",
    ];

    static readonly HashSet<string> describing =
    [
        "a", "an", "one", "the", "two", "three", "several", "some", "unnamed", "anonymous", "unidentified",
        "at", "of", "for", "and", "in", "on", "with", "from", "who",
    ];

    /// <summary>
    /// True when the text describes an unnamed person (research.md 6.3): it says a name is kept back
    /// (<see cref="withheld"/>, lower case), and it holds, as a whole word, one word of the
    /// description longer than two letters that is not an article, count or filler.
    /// </summary>
    public static bool Described(string name, string text)
    {
        var low = text.ToLowerInvariant();
        if (!withheld.Any(w => low.Contains(w, StringComparison.Ordinal)))
            return false;
        return Ontology.Norm(name).Split(' ', StringSplitOptions.RemoveEmptyEntries)
            .Where(w => w.Length > 2 && !describing.Contains(w))
            .Any(w => Regex.IsMatch(low, $@"\b{Regex.Escape(w)}\b"));
    }

    public static bool Named(string name, string text, bool person = true)
    {
        name = name.Trim();
        if (name.Length < 2)
            return false;
        if (text.Contains(Research.Bare(name), StringComparison.OrdinalIgnoreCase))
            return true;
        var acronym = Regex.Match(name, @"\(([^)]+)\)");
        if (acronym.Success && text.Contains(acronym.Groups[1].Value, StringComparison.Ordinal))
            return true;
        var key = Desk.NameKey(name);
        if (key.Length > 1 && text.Contains(key, StringComparison.OrdinalIgnoreCase))
            return true;
        var initials = Desk.Initials(key);
        if (initials.Length >= 3 && Regex.IsMatch(text, $@"\b{Regex.Escape(initials.ToUpperInvariant())}\b"))
            return true;
        if (!person)
            return false;
        var parts = key.Split(' ');
        return parts.Length > 1 && parts[^1].Length > 3 && Regex.IsMatch(text, $@"\b{Regex.Escape(parts[^1])}\b", RegexOptions.IgnoreCase);
    }

    static IEnumerable<string> Sentences(string text) =>
        text.Split('\n')
            .SelectMany(line => Regex.Split(line, @"(?<=[.!?”""])\s+(?=[\p{Lu}“""])"))
            .Select(s => s.Trim())
            .Where(s => s.Length > 20);

    /// <summary>
    /// The quotation if the source contains it; otherwise the source sentence that shares at
    /// least 60 percent of its words; otherwise null.
    /// </summary>
    public static string? Snap(string quote, string hint, Article source)
    {
        quote = (quote ?? "").Trim().Trim('"', '“', '”');
        var whole = source.Title + " " + source.Body;
        if (quote.Length >= 12 && whole.Contains(quote, StringComparison.OrdinalIgnoreCase))
        {
            var at = whole.IndexOf(quote, StringComparison.OrdinalIgnoreCase);
            return whole.Substring(at, quote.Length);
        }
        var wanted = Index.Terms(quote.Length > 0 ? quote : hint);
        if (wanted.Count == 0)
            return null;
        var best = Sentences(source.Body)
            .Append(source.Title)
            .Select(s => (Sentence: s, Score: Index.Terms(s).Count(wanted.Contains) / (double)wanted.Count))
            .MaxBy(x => x.Score);
        if (best.Score < .6 || best.Sentence.Length < 12)
            return null;
        return best.Sentence.Length > 400 ? best.Sentence[..400] : best.Sentence;
    }
}
