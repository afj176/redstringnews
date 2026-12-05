using System.Reflection;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// The pattern engine (shared/spec/patterns.md): connections written as data in shared/patterns,
/// matched exhaustively against sourced facts. Every platform runs the same patterns the same way.
/// </summary>
public static class Patterns
{
    public sealed record Slot(string As, string[] Relation, string Subject, string Object, bool Party);

    /// <summary>One test of a pattern's <c>where</c>: an operation with its arguments, or a group.</summary>
    public sealed record Test(string Op, string A, string B, double N, List<List<Test>> Groups);

    public sealed record Pattern(
        string Id,
        string Name,
        string Title,
        string Why,
        double Strength,
        bool Dated,
        List<Slot> Match,
        List<Test> Where,
        string Operator,
        JsonObject Params,
        string Fixture
    );

    public sealed record Set(string Kind, int Limit, string Order, List<Pattern> Patterns);

    /// <summary>What a case gives the engine: the facts, its parties, and how to describe sources.</summary>
    public sealed class Context(
        Connections.Graph graph,
        HashSet<long> actors,
        List<long> ends,
        HashSet<long> caseSources,
        Dictionary<long, string> titles,
        Dictionary<long, string> caseOf,
        List<Fact> inCase,
        Desk? desk
    )
    {
        public Connections.Graph Graph { get; } = graph;
        public HashSet<long> Actors { get; } = actors;
        public List<long> Ends { get; } = ends;
        public HashSet<long> CaseSources { get; } = caseSources;
        public Dictionary<long, string> Titles { get; } = titles;
        public Dictionary<long, string> CaseOf { get; } = caseOf;
        public List<Fact> InCase { get; } = inCase;
        public Desk? Desk { get; } = desk;

        /// <summary>What breakers weigh links by; without it links are not judged (pattern fixtures).</summary>
        public Breakers.Evidence? Evidence { get; set; }
        readonly Dictionary<long, HashSet<long>> circles = [];

        public HashSet<long> Circle(long actor) =>
            circles.TryGetValue(actor, out var c) ? c : circles[actor] = Connections.Circle(Graph, actor);
    }

    public static readonly IReadOnlyList<Set> Sets;

    static Patterns()
    {
        Sets = Load("index.json")["files"]!.AsArray().Select(f => ReadSet(Load(f!.ToString()))).ToList();
    }

    static JsonNode Load(string file)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("patterns." + file)
            ?? throw new InvalidOperationException("Missing pattern file " + file);
        return JsonNode.Parse(stream)!;
    }

    static string Str(JsonNode? n, string key) => n?[key]?.ToString() ?? "";

    static Set ReadSet(JsonNode file) =>
        new(Str(file, "kind"), (int)file["limit"]!, Str(file, "order"), file["patterns"]!.AsArray().Select(p => ReadPattern(p!.AsObject())).ToList());

    static Pattern ReadPattern(JsonObject p)
    {
        var known = new HashSet<string> { "id", "name", "title", "why", "strength", "dated", "match", "where", "operator", "fixture" };
        var extra = new JsonObject();
        foreach (var (k, v) in p)
            if (!known.Contains(k))
                extra[k] = v?.DeepClone();
        var match = (p["match"]?.AsArray() ?? [])
            .Select(s => new Slot(
                Str(s, "as"),
                s!["relation"]!.AsArray().Select(r => r!.ToString()).ToArray(),
                Str(s, "subject"),
                Str(s, "object"),
                s["party"]?.GetValue<bool>() ?? false
            ))
            .ToList();
        var where = (p["where"]?.AsArray() ?? []).Select(t => ReadTest(t!)).ToList();
        var slotNames = match.Select(m => m.As).ToHashSet();
        void Known(Test t)
        {
            foreach (var g in t.Groups)
                g.ForEach(Known);
            var slots = t.Op switch
            {
                "before" or "within" => new[] { t.A, t.B },
                "relation" or "party" => [t.A],
                "circle" when t.B.Contains('.') => [t.B[..t.B.IndexOf('.')]],
                _ => [],
            };
            foreach (var s in slots)
                if (!slotNames.Contains(s))
                    throw new InvalidDataException($"Test names no slot of {p["id"]}: {s}");
        }
        where.ForEach(Known);
        return new(
            Str(p, "id"),
            Str(p, "name"),
            Str(p, "title"),
            Str(p, "why"),
            p["strength"]?.GetValue<double>() ?? 1,
            p["dated"]?.GetValue<bool>() ?? false,
            match,
            where,
            Str(p, "operator"),
            extra,
            Str(p, "fixture")
        );
    }

    static readonly Regex before = new(@"^(\w+) before (\w+)$");
    static readonly Regex within = new(@"^within\((\w+), (\w+), ([0-9]+(?:\.[0-9]+)?)\)$");
    static readonly Regex circleHas = new(@"^circle\((\w+)\) has (\w+(?:\.(?:subject|object))?)$");
    static readonly Regex relationIs = new(@"^(\w+)\.relation is (\w+)$");
    static readonly Regex hasParty = new(@"^(\w+) has party$");

    static Test ReadTest(JsonNode node)
    {
        if (node is JsonObject group)
        {
            if (group["any"] is JsonArray any)
                return new("any", "", "", 0, any.Select(l => l!.AsArray().Select(t => ReadTest(t!)).ToList()).ToList());
            if (group["not"] is JsonArray not)
                return new("not", "", "", 0, [not.Select(t => ReadTest(t!)).ToList()]);
            throw new InvalidDataException("Unknown test group " + group.ToJsonString());
        }
        var s = node.ToString();
        Match m;
        if ((m = before.Match(s)).Success)
            return new("before", m.Groups[1].Value, m.Groups[2].Value, 0, []);
        if ((m = within.Match(s)).Success)
            return new("within", m.Groups[1].Value, m.Groups[2].Value, double.Parse(m.Groups[3].Value, System.Globalization.CultureInfo.InvariantCulture), []);
        if ((m = circleHas.Match(s)).Success)
            return new("circle", m.Groups[1].Value, m.Groups[2].Value, 0, []);
        if ((m = relationIs.Match(s)).Success)
            return new("relation", m.Groups[1].Value, m.Groups[2].Value, 0, []);
        if ((m = hasParty.Match(s)).Success)
            return new("party", m.Groups[1].Value, "", 0, []);
        throw new InvalidDataException("Unknown test " + s);
    }

    /// <summary>
    /// Every link a set makes for the context: in pattern order, each signature once, weighed by
    /// the breakers when there is evidence, then ordered and limited.
    /// </summary>
    public static List<Link> Run(Set set, Context c)
    {
        IEnumerable<Link> links = set.Patterns.SelectMany(p => Run(set, p, c).Select(l => l with { Pattern = p.Id })).DistinctBy(l => l.Signature).ToList();
        if (c.Evidence != null)
            links = Breakers.Judge(links, c, c.Evidence);
        if (set.Order == "score")
            links = links.OrderByDescending(l => l.Score).ThenBy(l => l.Signature, StringComparer.Ordinal);
        return links.Take(set.Limit).ToList();
    }

    /// <summary>Every link one pattern makes for the context, in the order it finds them.</summary>
    public static IEnumerable<Link> Run(Set set, Pattern p, Context c)
    {
        switch (p.Operator)
        {
            case "chain":
                return Connections.Chains(c.Graph, c.Ends, c.CaseSources, c.Titles, Param(p, "depth", 4), Param(p, "hub", 60));
            case "elsewhere":
                return Connections.Elsewhere(c.Graph, c.Actors, c.CaseSources, c.Titles, c.CaseOf);
            case "similar":
                return c.Desk == null ? [] : Connections.Similar(c.Desk, c.InCase, c.CaseSources, c.Titles, c.CaseOf, Param(p, "distance", 0.2));
            case "":
                return Matches(set, p, c);
            default:
                throw new InvalidDataException("Unknown operator " + p.Operator);
        }
    }

    static int Param(Pattern p, string key, int fallback) => p.Params[key]?.GetValue<int>() ?? fallback;

    static double Param(Pattern p, string key, double fallback) => p.Params[key]?.GetValue<double>() ?? fallback;

    static bool Fits(string relation, string[] entries)
    {
        foreach (var e in entries)
        {
            if (e == "any" || e == relation)
                return true;
            if (e.StartsWith("family:") && Facts.Family(relation) == e[7..])
                return true;
            if (e.StartsWith("under:") && Ontology.Under(relation, e[6..]))
                return true;
        }
        return false;
    }

    static List<Link> Matches(Set set, Pattern p, Context c)
    {
        var candidates = p.Match
            .Select((s, i) => c.Graph.Facts
                .Where(f => Fits(f.Relation, s.Relation)
                    && (!s.Party && s.Object == "" || f.Object > 0)
                    && (!p.Dated || f.Date.Length >= 4)
                    && (i > 0 || c.Actors.Contains(f.Subject) || c.Actors.Contains(f.Object)))
                .ToList())
            .ToList();
        var slots = new Fact[p.Match.Count];
        var roles = new Dictionary<string, long>();
        var names = p.Match.Select((s, i) => (s.As, i)).ToDictionary(x => x.As, x => x.i);
        var links = new List<Link>();

        void Bind(int i)
        {
            if (i == slots.Length)
            {
                if (p.Where.All(t => Passes(t, slots, names, roles, c)))
                    links.Add(Make(set, p, slots, names, roles, c));
                return;
            }
            var slot = p.Match[i];
            foreach (var f in candidates[i])
            {
                if (slots.Take(i).Any(x => x.Id == f.Id))
                    continue;
                var bound = new List<string>();
                bool Role(string role, long party)
                {
                    if (role == "")
                        return true;
                    if (roles.TryGetValue(role, out var had))
                        return had == party;
                    roles[role] = party;
                    bound.Add(role);
                    return true;
                }
                if (Role(slot.Subject, f.Subject) && Role(slot.Object, f.Object))
                {
                    slots[i] = f;
                    Bind(i + 1);
                }
                foreach (var r in bound)
                    roles.Remove(r);
            }
        }

        Bind(0);
        return links;
    }

    static long Party(string x, Fact[] slots, Dictionary<string, int> names, Dictionary<string, long> roles)
    {
        var dot = x.IndexOf('.');
        if (dot < 0)
            return roles.GetValueOrDefault(x);
        var f = slots[names[x[..dot]]];
        return x[(dot + 1)..] == "subject" ? f.Subject : f.Object;
    }

    static bool Passes(Test t, Fact[] slots, Dictionary<string, int> names, Dictionary<string, long> roles, Context c) =>
        t.Op switch
        {
            "before" => Connections.Before(slots[names[t.A]].Date, slots[names[t.B]].Date),
            "within" => Connections.Years(slots[names[t.A]].Date, slots[names[t.B]].Date) <= t.N,
            "circle" => roles.TryGetValue(t.A, out var r) && c.Circle(r).Contains(Party(t.B, slots, names, roles)),
            "relation" => slots[names[t.A]].Relation == t.B,
            "party" => slots[names[t.A]].Object > 0,
            "any" => t.Groups.Any(g => g.All(x => Passes(x, slots, names, roles, c))),
            "not" => !t.Groups[0].All(x => Passes(x, slots, names, roles, c)),
            _ => false,
        };

    static readonly Regex placeholder = new(@"\{(\w+)(?:\.(\w+))?\}");

    static string Fill(string template, Fact[] slots, Dictionary<string, int> names, Dictionary<string, long> roles, Context c) =>
        placeholder.Replace(template, m =>
        {
            var name = m.Groups[1].Value;
            if (!m.Groups[2].Success)
                return roles.TryGetValue(name, out var id) ? c.Graph.Names.GetValueOrDefault(id, "") : m.Value;
            if (!names.TryGetValue(name, out var i))
                return m.Value;
            var f = slots[i];
            return m.Groups[2].Value switch
            {
                "subject" => f.SubjectName,
                "object" => f.ObjectName,
                "target" => f.Target,
                "phrase" => Facts.Phrase(f.Relation),
                "date" => f.Date,
                _ => m.Value,
            };
        });

    static Link Make(Set set, Pattern p, Fact[] slots, Dictionary<string, int> names, Dictionary<string, long> roles, Context c)
    {
        var first = slots[0];
        var last = slots[^1];
        var sources = slots.Select(f => f.Source).Distinct().Count();
        var score = 1 / (1 + Connections.Years(first.Date, last.Date)) * (sources == slots.Length && slots.Length > 1 ? 1.3 : 1) * c.Graph.Rarity(first.Subject) * p.Strength;
        var ids = slots.Select(f => f.Id).OrderBy(id => id);
        return new(
            0,
            0,
            set.Kind,
            $"{set.Kind}:{p.Name}:{string.Join("-", ids)}",
            Fill(p.Title, slots, names, roles, c),
            Fill(p.Why, slots, names, roles, c) + "\n" + string.Join("\n", slots.Select(f => Connections.Line(f, c.Titles))),
            slots.Select(f => f.Id).ToArray(),
            Math.Round(score, 3),
            "new",
            ""
        );
    }
}
