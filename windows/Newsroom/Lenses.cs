using System.Reflection;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// The questions an investigator asks (packs.md 5): lenses ("who really owns it?") crossed with
/// domains (an industry, a kind of institution, a kind of ownership, a kind of place). For a case,
/// the questions that touch its parties become research steps, each naming the tool to ask.
/// </summary>
public static class Lenses
{
    public sealed record Lens(string Id, string Ask, string[] Kinds, string[] Groups, string Tool, string Argument);

    public sealed record Domain(string Id, string Group, string Name, string Words, string[] When);

    public sealed record Question(long Party, string Lens, string Domain, string Text, string Tool, string Argument);

    /// <summary>The kinds of domain.</summary>
    public static readonly string[] Groups = ["industry", "institution", "ownership", "place"];

    /// <summary>The research tools a lens may send its question to (the investigator's own).</summary>
    public static readonly string[] Tools =
    [
        "web", "known", "timeline", "statements", "mentions", "courts", "spending", "donations", "lobbying", "companies", "filings",
        "offshore", "sanctions", "nonprofits", "rules", "government", "documents", "history", "ties", "wiki", "profile", "domain",
        "place", "papers", "figures", "quotes", "coverage", "leads",
    ];

    /// <summary>At most this many questions are asked for a case.</summary>
    public const int Most = 8;

    public static readonly IReadOnlyList<Lens> All;

    /// <summary>Every industry of the ontology, then the domains of <c>shared/lenses/domains.json</c>.</summary>
    public static readonly IReadOnlyList<Domain> Domains;

    static Lenses()
    {
        All = ReadLenses(Load("lenses.json")["lenses"], "");
        var industries = Ontology.Industries.Select(i => new Domain(
            "industry." + Regex.Replace(i.ToLowerInvariant(), "[^a-z0-9]+", "-").Trim('-'), "industry", i, i + " businesses", ["industry " + i]));
        Domains = industries.Concat(ReadDomains(Load("domains.json")["domains"], "")).ToList();
    }

    static JsonNode Load(string file)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("lenses." + file)
            ?? throw new InvalidOperationException("Missing lens file " + file);
        return JsonNode.Parse(stream)!;
    }

    static readonly Regex id = new(@"^[a-z0-9]+([.-][a-z0-9]+)*$");
    static readonly Regex when = new(@"^(industry|fine|kind) \S.*$|^name has \S.*$");

    static string Text(JsonNode n, string key, string what)
    {
        var s = n[key]?.GetValue<string>().Trim() ?? "";
        return s != "" ? s : throw new InvalidDataException($"{what} has no {key}");
    }

    static string[] Words(JsonNode n, string key) => n[key]?.AsArray().Select(x => x!.GetValue<string>()).ToArray() ?? [];

    static string Id(JsonNode n, string prefix, string what)
    {
        var s = Text(n, "id", what);
        if (!id.IsMatch(s) || !s.StartsWith(prefix, StringComparison.Ordinal))
            throw new InvalidDataException($"{what} id {s} must start with {prefix}");
        return s;
    }

    /// <summary>Lenses from a JSON list; every id starts with <paramref name="prefix"/>.</summary>
    public static List<Lens> ReadLenses(JsonNode? list, string prefix)
    {
        var lenses = new List<Lens>();
        foreach (var n in list?.AsArray() ?? [])
        {
            var lens = new Lens(Id(n!, prefix, "A lens"), Text(n!, "ask", "A lens"), Words(n!, "kinds"), Words(n!, "groups"), Text(n!, "tool", "A lens"), Text(n!, "argument", "A lens"));
            if (!Tools.Contains(lens.Tool) || lens.Groups.Any(g => !Groups.Contains(g)) || !(lens.Ask.Contains("{party}") || lens.Ask.Contains("{domain}")))
                throw new InvalidDataException("Lens " + lens.Id + " names an unknown tool or group, or neither {party} nor {domain}");
            if (lenses.Any(l => l.Id == lens.Id))
                throw new InvalidDataException("Lens listed twice: " + lens.Id);
            lenses.Add(lens);
        }
        return lenses;
    }

    /// <summary>Domains from a JSON list; every id starts with <paramref name="prefix"/>.</summary>
    public static List<Domain> ReadDomains(JsonNode? list, string prefix)
    {
        var domains = new List<Domain>();
        foreach (var n in list?.AsArray() ?? [])
        {
            var d = new Domain(Id(n!, prefix, "A domain"), Text(n!, "group", "A domain"), Text(n!, "name", "A domain"), Text(n!, "words", "A domain"), Words(n!, "when"));
            if (!Groups.Contains(d.Group) || d.When.Length == 0 || d.When.Any(w => !when.IsMatch(w)))
                throw new InvalidDataException("Domain " + d.Id + " has an unknown group or test");
            if (domains.Any(x => x.Id == d.Id))
                throw new InvalidDataException("Domain listed twice: " + d.Id);
            domains.Add(d);
        }
        return domains;
    }

    static bool Fits(Lens lens, Domain d) => lens.Groups.Length == 0 || lens.Groups.Contains(d.Group);

    /// <summary>How many questions the lenses ask across all the domains: each lens in each domain it fits.</summary>
    public static long Crossing(IEnumerable<Lens> lenses, IReadOnlyList<Domain> domains) =>
        lenses.Sum(l => (long)domains.Count(d => Fits(l, d)));

    /// <summary>Lower case, every run of characters other than letters and digits one space, with a space either side.</summary>
    static string Spaced(string s) => " " + Regex.Replace(s.ToLowerInvariant(), @"[^\p{L}\p{N}]+", " ").Trim() + " ";

    /// <summary>Whether the party belongs to the domain: any one of its tests holds.</summary>
    public static bool Belongs(Domain d, long party, Patterns.Context c)
    {
        foreach (var w in d.When)
        {
            if (w.StartsWith("name has ", StringComparison.Ordinal))
            {
                if (Spaced(c.Graph.Names.GetValueOrDefault(party, "")).Contains(Spaced(w[9..]), StringComparison.Ordinal))
                    return true;
                continue;
            }
            var space = w.IndexOf(' ');
            var (test, value) = (w[..space], w[(space + 1)..]);
            var ok = test switch
            {
                "industry" => c.Touching(party).Any(f => f.Subject == party && f.Relation == "in_industry"
                    && (string.Equals(f.ObjectName, value, StringComparison.OrdinalIgnoreCase) || string.Equals(f.Value, value, StringComparison.OrdinalIgnoreCase))),
                "fine" => c.Fine(party) is var k && (k == value || k.StartsWith(value + "/", StringComparison.Ordinal)),
                _ => c.Kind(party) == value,
            };
            if (ok)
                return true;
        }
        return false;
    }

    /// <summary>A name with <c>'s</c>, or only <c>'</c> when it ends in s.</summary>
    static string Possessive(string name) => name.EndsWith('s') || name.EndsWith('S') ? name + "'" : name + "'s";

    /// <summary>
    /// The case's questions (packs.md 5.3): for each case party, in order of first appearance in the
    /// case's facts, the lenses of its domains, then the lenses for every party, each only when it
    /// fits the party's kind; then a round from party to party until <see cref="Most"/> are asked,
    /// each tool and argument, and each question, once.
    /// </summary>
    public static List<Question> Ask(Patterns.Context c, IReadOnlyList<Lens> lenses, IReadOnlyList<Domain> domains)
    {
        var parties = new List<long>();
        foreach (var f in c.InCase)
            foreach (var p in f.Object > 0 ? new[] { f.Subject, f.Object } : [f.Subject])
                if (!parties.Contains(p))
                    parties.Add(p);
        var lists = new List<List<Question>>();
        foreach (var p in parties)
        {
            var name = c.Graph.Names.GetValueOrDefault(p, "");
            var kind = c.Kind(p);
            var mine = domains.Where(d => Belongs(d, p, c)).ToList();
            var list = new List<Question>();
            // The lenses of the party's own domains come first, then those for every party.
            foreach (var lens in lenses.Where(l => l.Groups.Length > 0).Concat(lenses.Where(l => l.Groups.Length == 0)))
            {
                if (lens.Kinds.Length > 0 && !lens.Kinds.Contains(kind))
                    continue;
                string Fill(string s, Domain? d) =>
                    s.Replace("{party}'s", Possessive(name)).Replace("{party}", name).Replace("{domain}", d?.Words ?? "");
                if (lens.Ask.Contains("{domain}") || lens.Argument.Contains("{domain}"))
                    list.AddRange(mine.Where(d => Fits(lens, d)).Select(d => new Question(p, lens.Id, d.Id, Fill(lens.Ask, d), lens.Tool, Fill(lens.Argument, d))));
                else if (lens.Groups.Length == 0 || mine.Any(d => Fits(lens, d)))
                    list.Add(new Question(p, lens.Id, "", Fill(lens.Ask, null), lens.Tool, Fill(lens.Argument, null)));
            }
            lists.Add(list);
        }
        var asked = new List<Question>();
        var seen = new HashSet<string>();
        for (var round = 0; asked.Count < Most && lists.Any(l => round < l.Count); round++)
            foreach (var list in lists)
            {
                if (asked.Count >= Most || round >= list.Count)
                    continue;
                var q = list[round];
                var argument = Desk.FollowUpArgument(q.Tool, q.Argument);
                var (tool, text) = (q.Tool + "\n" + argument.ToLowerInvariant(), "\t" + q.Text);
                if (argument.Length < 2 || seen.Contains(tool) || seen.Contains(text))
                    continue;
                seen.Add(tool);
                seen.Add(text);
                asked.Add(q);
            }
        return asked;
    }
}
