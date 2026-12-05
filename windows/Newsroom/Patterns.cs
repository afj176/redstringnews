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
    public sealed record Slot(string As, string[] Relation, string Subject, string Object, bool Party, bool Absent, bool Either);

    /// <summary>One test of a pattern's <c>where</c>: an operation with its arguments, or a group.</summary>
    public sealed record Test(string Op, string[] Args, double N, List<List<Test>> Groups);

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
        string Fixture,
        string[] Key
    );

    public sealed record Set(string Kind, int Limit, string Order, List<Pattern> Patterns);

    /// <summary>A breaker written as data (breakers.md 6): a search run for each link, fact, pair or party.</summary>
    public sealed record Rule(Pattern Pattern, string Each, string[] Kinds, string[] Prefixes, bool None);

    static readonly string[] linkSlots = ["l1", "l2", "l3", "l4", "l5", "l6", "l7", "l8", "l9"];

    public static Rule ReadRule(JsonObject o)
    {
        var each = Str(o, "each");
        if (each is not ("link" or "fact" or "pair" or "party"))
            throw new InvalidDataException($"Unknown each {each} in {o["id"]}");
        var preset = linkSlots.ToHashSet();
        if (each is "fact" or "pair")
            preset.Add("f");
        if (each == "pair")
            preset.Add("f2");
        var pattern = ReadPattern(new JsonObject
        {
            ["id"] = Str(o, "id"),
            ["match"] = o["match"]?.DeepClone() ?? new JsonArray(),
            ["where"] = o["where"]?.DeepClone() ?? new JsonArray(),
        }, preset);
        if (pattern.Match.Any(m => preset.Contains(m.As)))
            throw new InvalidDataException("A rule slot takes a given name in " + o["id"]);
        string[] List(string key) => o[key]?.AsArray().Select(x => x!.ToString()).ToArray() ?? [];
        return new(pattern, each, List("kinds"), List("patterns"), o["none"]?.GetValue<bool>() ?? false);
    }

    /// <summary>The lines a rule writes for a link, in order: one per item it fires on.</summary>
    public static List<string> RuleLines(Rule r, string text, Link link, List<Fact> facts, List<long> parties, Context c)
    {
        var lines = new List<string>();
        if (r.Kinds.Length > 0 && !r.Kinds.Contains(link.Kind)
            || r.Prefixes.Length > 0 && !r.Prefixes.Any(x => link.Pattern.StartsWith(x, StringComparison.Ordinal)))
            return lines;
        var head = facts.Take(linkSlots.Length).Select((f, i) => new Slot(linkSlots[i], ["any"], "", "", false, false, false)).ToList();

        void Try(List<(string As, Fact F)> given, Dictionary<string, long> roles)
        {
            var match = head.Concat(given.Select(g => new Slot(g.As, ["any"], "", "", false, false, false))).Concat(r.Pattern.Match).ToList();
            var pinned = new Fact?[match.Count];
            for (var i = 0; i < head.Count; i++)
                pinned[i] = facts[i];
            for (var i = 0; i < given.Count; i++)
                pinned[head.Count + i] = given[i].F;
            var found = Search(r.Pattern with { Match = match }, c, pinned, roles, false, 1);
            if (found.Count > 0 == r.None)
                return;
            var names = match.Select((s, i) => (s.As, i)).ToDictionary(x => x.As, x => x.i);
            var (slots, bound) = found.Count > 0 ? found[0] : (pinned.Select(f => f!).ToArray(), roles);
            lines.Add(Fill(text, slots, names, bound, c));
        }

        Dictionary<string, long> Ends(Fact f, string suffix)
        {
            var roles = new Dictionary<string, long> { ["s" + suffix] = f.Subject };
            if (f.Object > 0)
                roles["o" + suffix] = f.Object;
            return roles;
        }

        switch (r.Each)
        {
            case "link":
                Try([], []);
                break;
            case "fact":
                foreach (var f in facts)
                    Try([("f", f)], Ends(f, ""));
                break;
            case "pair":
                for (var i = 0; i < facts.Count; i++)
                    for (var j = i + 1; j < facts.Count; j++)
                        Try([("f", facts[i]), ("f2", facts[j])], Ends(facts[i], "").Concat(Ends(facts[j], "2")).ToDictionary());
                break;
            case "party":
                foreach (var party in parties)
                    Try([], new() { ["p"] = party });
                break;
        }
        return lines;
    }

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

        /// <summary>The parties on the case's board.</summary>
        public HashSet<long> Board { get; init; } = [];

        /// <summary>What breakers weigh links by; without it links are not judged (pattern fixtures).</summary>
        public Breakers.Evidence? Evidence { get; set; }
        readonly Dictionary<long, HashSet<long>> circles = [];
        readonly Dictionary<(long, string), HashSet<long>> wide = [];
        Dictionary<long, string>? kinds;
        Dictionary<long, List<Fact>>? touching;

        /// <summary>A party's finer kind (<c>actors.fine</c>); "" when unknown.</summary>
        public Func<long, string> Fine { get; set; } = _ => "";

        public HashSet<long> Circle(long actor) =>
            circles.TryGetValue(actor, out var c) ? c : circles[actor] = Connections.Circle(Graph, actor);

        /// <summary>The time-aware circle of patterns.md 4.2, at a date.</summary>
        public HashSet<long> Circle(long actor, string date) =>
            wide.TryGetValue((actor, date), out var c) ? c : wide[(actor, date)] = Connections.WideCircle(Graph, actor, date);

        /// <summary>A party's kind, from the first usable fact that names it.</summary>
        public string Kind(long party)
        {
            if (kinds == null)
            {
                kinds = [];
                foreach (var f in Graph.Facts)
                {
                    kinds.TryAdd(f.Subject, f.SubjectKind);
                    if (f.Object > 0)
                        kinds.TryAdd(f.Object, f.ObjectKind);
                }
            }
            return kinds.GetValueOrDefault(party, "");
        }

        /// <summary>Usable facts naming the party as subject or object, in fact order.</summary>
        public List<Fact> Touching(long party)
        {
            if (touching == null)
            {
                touching = [];
                foreach (var f in Graph.Facts)
                {
                    (touching.TryGetValue(f.Subject, out var a) ? a : touching[f.Subject] = []).Add(f);
                    if (f.Object > 0 && f.Object != f.Subject)
                        (touching.TryGetValue(f.Object, out var b) ? b : touching[f.Object] = []).Add(f);
                }
            }
            return touching.GetValueOrDefault(party) ?? [];
        }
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

    static Pattern ReadPattern(JsonObject p) => ReadPattern(p, []);

    /// <summary>Reads a pattern; <paramref name="preset"/> names slots a breaker rule is given (breakers.md 6).</summary>
    static Pattern ReadPattern(JsonObject p, HashSet<string> preset)
    {
        var known = new HashSet<string> { "id", "name", "title", "why", "strength", "dated", "match", "where", "operator", "fixture", "key" };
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
                s["party"]?.GetValue<bool>() ?? false,
                s["absent"]?.GetValue<bool>() ?? false,
                s["either"]?.GetValue<bool>() ?? false
            ))
            .ToList();
        var where = (p["where"]?.AsArray() ?? []).Select(t => ReadTest(t!)).ToList();
        var slotNames = match.Select(m => m.As).Concat(preset).ToHashSet();
        var absent = match.Where(m => m.Absent).Select(m => m.As).ToHashSet();
        if (match.SkipWhile(m => !m.Absent).Any(m => !m.Absent) || (match.Count > 0 && match[0].Absent && preset.Count == 0))
            throw new InvalidDataException($"Absent slots come last, after at least one other, in {p["id"]}");
        void Known(Test t)
        {
            foreach (var g in t.Groups)
                g.ForEach(Known);
            var named = SlotsOf(t, slotNames, false);
            foreach (var x in SlotArgs(t))
                if (!slotNames.Contains(x))
                    throw new InvalidDataException($"Test names no slot of {p["id"]}: {x}");
            if (named.Count(absent.Contains) > 1)
                throw new InvalidDataException($"A test names two absent slots in {p["id"]}");
        }
        where.ForEach(Known);
        return new(
            Str(p, "id"),
            Str(p, "name") is "" ? Str(p, "id") : Str(p, "name"),
            Str(p, "title"),
            Str(p, "why"),
            p["strength"]?.GetValue<double>() ?? 1,
            p["dated"]?.GetValue<bool>() ?? false,
            match,
            where,
            Str(p, "operator"),
            extra,
            Str(p, "fixture"),
            p["key"]?.AsArray().Select(k => k!.ToString()).ToArray() ?? []
        );
    }

    const string X = @"(\w+(?:\.(?:subject|object))?)";
    const string Num = @"([0-9]+(?:\.[0-9]+)?)";

    /// <summary>Test forms: a pattern, the operation it reads as, which groups are arguments, and which is the number.</summary>
    static readonly (Regex Form, string Op, int[] Args, int Number)[] forms =
    [
        (new(@"^(\w+) before (\w+)$"), "before", [1, 2], 0),
        (new(@"^(\w+) after (\w+)$"), "after", [1, 2], 0),
        (new(@"^within\((\w+), (\w+), " + Num + @"\)$"), "within", [1, 2], 3),
        (new(@"^within-days\((\w+), (\w+), " + Num + @"\)$"), "within-days", [1, 2], 3),
        (new(@"^(\w+) same-day (\w+)$"), "same-day", [1, 2], 0),
        (new(@"^(\w+) during (\w+)$"), "during", [1, 2], 0),
        (new(@"^(\w+) ended-before (\w+)$"), "ended-before", [1, 2], 0),
        (new(@"^weekend\((\w+)\)$"), "weekend", [1], 0),
        (new(@"^friday\((\w+)\)$"), "friday", [1], 0),
        (new(@"^(\w+)\.relation is (\w+)$"), "relation", [1, 2], 0),
        (new(@"^(\w+)\.relation is (\w+)\.relation$"), "same-relation", [1, 2], 0),
        (new(@"^(\w+)\.relation in ([\w:]+(?: or [\w:]+)*)$"), "relation-in", [1, 2], 0),
        (new(@"^since-end\((\w+), (\w+)\) (>=|<=) " + Num + "$"), "since-end", [1, 2, 3], 4),
        (new(@"^currency\((\w+)\) is not currency\((\w+)\)$"), "currency-differs", [1, 2], 0),
        (new(@"^kind\(" + X + @"\) is kind\(" + X + @"\)$"), "same-kind", [1, 2], 0),
        (new(@"^(\w+)\.modality is (\w+)$"), "modality", [1, 2], 0),
        (new(@"^(\w+)\.(role|phrase|quote|value|place|amount) has ([a-z0-9 '$.-]+(?: or [a-z0-9 '$.-]+)*)$"), "has", [1, 2, 3], 0),
        (new(@"^(\w+)\.place is (\w+)\.place$"), "same-place", [1, 2], 0),
        (new(@"^(\w+) has party$"), "party", [1], 0),
        (new(@"^amount\((\w+)\) round$"), "round", [1], 0),
        (new(@"^amount\((\w+)\) >= " + Num + "$"), "amount>=", [1], 2),
        (new(@"^amount\((\w+)\) <= " + Num + "$"), "amount<=", [1], 2),
        (new(@"^amount\((\w+)\) under " + Num + "$"), "under", [1], 2),
        (new(@"^amount\((\w+)\) near amount\((\w+)\)$"), "near", [1, 2], 0),
        (new(@"^amount\((\w+)\) >= " + Num + @" x amount\((\w+)\)$"), "times", [1, 3], 2),
        (new(@"^(\w+)\.status is (\w+)$"), "status", [1, 2], 0),
        (new(@"^circle\((\w+)\) has " + X + "$"), "circle", [1, 2], 0),
        (new(@"^circle\((\w+) at (\w+)\) has " + X + "$"), "circle-at", [1, 2, 3], 0),
        (new("^" + X + " is not " + X + "$"), "is-not", [1, 2], 0),
        (new("^" + X + " is " + X + "$"), "is", [1, 2], 0),
        (new(@"^kind\(" + X + @"\) is (\w+)$"), "kind", [1, 2], 0),
        (new(@"^fine\(" + X + @"\) is ([a-z /-]+)$"), "fine", [1, 2], 0),
        (new("^" + X + " in case$"), "in-case", [1], 0),
        (new("^" + X + " on board$"), "on-board", [1], 0),
        (new(@"^degree\(" + X + @"\) >= " + Num + "$"), "degree>=", [1], 2),
        (new(@"^degree\(" + X + @"\) <= " + Num + "$"), "degree<=", [1], 2),
        (new(@"^(count|either)\(([\w:=]+), (any|\w+(?:\.(?:subject|object))?), (any|\w+(?:\.(?:subject|object))?), (facts|dates|families|relations|subjects|objects|sources)\) (>=|<=) " + Num + "$"), "count", [1, 2, 3, 4, 5, 6], 7),
    ];

    static Test ReadTest(JsonNode node)
    {
        if (node is JsonObject group)
        {
            if (group["any"] is JsonArray any)
                return new("any", [], 0, any.Select(l => l!.AsArray().Select(t => ReadTest(t!)).ToList()).ToList());
            if (group["not"] is JsonArray not)
                return new("not", [], 0, [not.Select(t => ReadTest(t!)).ToList()]);
            throw new InvalidDataException("Unknown test group " + group.ToJsonString());
        }
        var s = node.ToString();
        foreach (var (form, op, args, number) in forms)
        {
            var m = form.Match(s);
            if (m.Success)
                return new(
                    op,
                    args.Select(i => m.Groups[i].Value).ToArray(),
                    number > 0 ? double.Parse(m.Groups[number].Value, System.Globalization.CultureInfo.InvariantCulture) : 0,
                    []
                );
        }
        throw new InvalidDataException("Unknown test " + s);
    }

    /// <summary>The arguments of a test that must name slots of the pattern.</summary>
    static IEnumerable<string> SlotArgs(Test t)
    {
        string SlotOf(string x) => x.Contains('.') ? x[..x.IndexOf('.')] : "";
        switch (t.Op)
        {
            case "before" or "after" or "within" or "within-days" or "same-day" or "during" or "ended-before" or "same-place" or "near"
                or "same-relation" or "since-end" or "currency-differs":
                return [t.Args[0], t.Args[1]];
            case "times":
                return [t.Args[0], t.Args[1]];
            case "weekend" or "friday" or "relation" or "relation-in" or "modality" or "status" or "has" or "party" or "round" or "amount>=" or "amount<=" or "under":
                return [t.Args[0]];
            case "circle-at":
                return new[] { t.Args[1], SlotOf(t.Args[2]) }.Where(x => x != "");
            case "circle" or "is" or "is-not" or "same-kind" or "kind" or "fine" or "in-case" or "on-board" or "degree>=" or "degree<=":
                return t.Args.Take(t.Op is "circle" or "is" or "is-not" or "same-kind" ? 2 : 1).Select(SlotOf).Where(x => x != "");
            case "count":
                return new[] { SlotOf(t.Args[2]), SlotOf(t.Args[3]), t.Args[1].StartsWith('=') ? t.Args[1][1..] : "" }.Where(x => x != "");
            default:
                return [];
        }
    }

    /// <summary>Every slot a test (and its groups) names, directly or through a role bound only there.</summary>
    static HashSet<string> SlotsOf(Test t, HashSet<string> slotNames, bool _)
    {
        var set = SlotArgs(t).ToHashSet();
        foreach (var g in t.Groups)
            foreach (var x in g)
                set.UnionWith(SlotsOf(x, slotNames, _));
        return set;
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
        var names = p.Match.Select((s, i) => (s.As, i)).ToDictionary(x => x.As, x => x.i);
        var links = new List<Link>();
        foreach (var (slots, roles) in Search(p, c, new Fact?[p.Match.Count], [], true, int.MaxValue))
        {
            var link = Make(set, p, slots, names, roles, c);
            if (!links.Any(l => l.Signature == link.Signature))
                links.Add(link);
        }
        return links;
    }

    /// <summary>
    /// Every way the pattern's present slots fill, in search order: slot by slot, candidate facts in
    /// fact order, each fact as written before reversed. A pinned slot holds the one fact given; a
    /// fact fills one unpinned slot at most and never one a pinned slot holds. Roles in
    /// <paramref name="given"/> start bound. With <paramref name="anchor"/> the first slot's fact
    /// must touch the case's parties. Stops after <paramref name="max"/> results.
    /// </summary>
    static List<(Fact[] Slots, Dictionary<string, long> Roles)> Search(
        Pattern p, Context c, Fact?[] pinned, Dictionary<string, long> given, bool anchor, int max)
    {
        bool Fit(int i, Fact f)
        {
            var s = p.Match[i];
            return Fits(f.Relation, s.Relation)
                && (!s.Party && s.Object == "" || f.Object > 0)
                && (!p.Dated || f.Date.Length >= 4)
                && (!anchor || i > 0 || c.Actors.Contains(f.Subject) || c.Actors.Contains(f.Object));
        }
        var everything = new List<Fact>?[p.Match.Count];
        var present = p.Match.Count(s => !s.Absent);
        var slots = new Fact[p.Match.Count];
        var roles = new Dictionary<string, long>(given);

        // A slot's candidates, in fact order. When its subject or object role is already bound
        // only facts touching that party can fit, so only those are looked at: the search finds
        // the same things in the same order.
        IEnumerable<Fact> Candidates(int i)
        {
            if (pinned[i] is { } fixedFact)
                return [fixedFact];
            var s = p.Match[i];
            if (s.Subject != "" && roles.TryGetValue(s.Subject, out var a))
                return c.Touching(a).Where(f => Fit(i, f));
            if (s.Object != "" && roles.TryGetValue(s.Object, out var b))
                return c.Touching(b).Where(f => Fit(i, f));
            return everything[i] ??= c.Graph.Facts.Where(f => Fit(i, f)).ToList();
        }
        var names = p.Match.Select((s, i) => (s.As, i)).ToDictionary(x => x.As, x => x.i);
        var slotNames = names.Keys.ToHashSet();
        var absentNames = p.Match.Where(s => s.Absent).Select(s => s.As).ToHashSet();
        var plain = p.Where.Where(t => !SlotsOf(t, slotNames, false).Overlaps(absentNames)).ToList();
        var found = new List<(Fact[] Slots, Dictionary<string, long> Roles)>();

        bool TryBind(Slot slot, Fact f, bool flip, List<string> bound)
        {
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
            return flip
                ? Role(slot.Subject, f.Object) && Role(slot.Object, f.Subject)
                : Role(slot.Subject, f.Subject) && Role(slot.Object, f.Object);
        }

        // A slot that may match either way round binds its roles to the fact as written, then
        // reversed; the fact itself stays as written.
        IEnumerable<(Fact, bool)> Ways(Slot slot, Fact f) =>
            slot.Either && f.Object > 0 && f.Object != f.Subject ? [(f, false), (f, true)] : [(f, false)];

        bool Taken(int before, Fact f) => slots.Take(before).Any(x => x.Id == f.Id);

        bool Exists(int k)
        {
            var slot = p.Match[k];
            var tests = p.Where.Where(t => SlotsOf(t, slotNames, false).Contains(slot.As)).ToList();
            foreach (var (f, flip) in Candidates(k).SelectMany(f => Ways(slot, f)))
            {
                if (Taken(present, f))
                    continue;
                var bound = new List<string>();
                var ok = TryBind(slot, f, flip, bound);
                if (ok)
                {
                    slots[k] = f;
                    ok = tests.All(t => Passes(t, slots, names, roles, c));
                }
                foreach (var r in bound)
                    roles.Remove(r);
                if (ok)
                    return true;
            }
            return false;
        }

        void Bind(int i)
        {
            if (found.Count >= max)
                return;
            if (i == present)
            {
                if (plain.All(t => Passes(t, slots, names, roles, c)) && Enumerable.Range(present, slots.Length - present).All(k => !Exists(k)))
                    found.Add((slots[..present], new Dictionary<string, long>(roles)));
                return;
            }
            var slot = p.Match[i];
            foreach (var (f, flip) in Candidates(i).SelectMany(f => Ways(slot, f)).ToList())
            {
                if (pinned[i] == null && Taken(i, f))
                    continue;
                var bound = new List<string>();
                if (TryBind(slot, f, flip, bound))
                {
                    slots[i] = f;
                    Bind(i + 1);
                }
                foreach (var r in bound)
                    roles.Remove(r);
                if (found.Count >= max)
                    return;
            }
        }

        Bind(0);
        return found;
    }

    static long Party(string x, Fact[] slots, Dictionary<string, int> names, Dictionary<string, long> roles)
    {
        var dot = x.IndexOf('.');
        if (dot < 0)
            return roles.GetValueOrDefault(x);
        var f = slots[names[x[..dot]]];
        return x[(dot + 1)..] == "subject" ? f.Subject : f.Object;
    }

    /// <summary>
    /// A sum written in a fact's amount: the first number (commas dropped), times a thousand,
    /// million or billion when a word or letter for one follows; null when there is no number.
    /// </summary>
    public static double? Amount(string text)
    {
        var m = Regex.Match(text.ToLowerInvariant(), @"([0-9][0-9,]*(?:\.[0-9]+)?) ?(thousand|million|billion|bn|k|m|b)?\b");
        if (!m.Success)
            return null;
        var n = double.Parse(m.Groups[1].Value.Replace(",", ""), System.Globalization.CultureInfo.InvariantCulture);
        return m.Groups[2].Value switch
        {
            "thousand" or "k" => n * 1e3,
            "million" or "m" => n * 1e6,
            "billion" or "bn" or "b" => n * 1e9,
            _ => n,
        };
    }

    static readonly (string Mark, string Code)[] currencies =
    [
        ("$", "usd"), ("€", "eur"), ("£", "gbp"), ("¥", "jpy"), ("₹", "inr"), ("₽", "rub"),
        ("usd", "usd"), ("eur", "eur"), ("gbp", "gbp"), ("jpy", "jpy"), ("chf", "chf"), ("cny", "cny"), ("inr", "inr"), ("rub", "rub"),
        ("dollar", "usd"), ("euro", "eur"), ("pound", "gbp"), ("sterling", "gbp"), ("yen", "jpy"), ("franc", "chf"), ("yuan", "cny"),
        ("renminbi", "cny"), ("rupee", "inr"), ("rouble", "rub"), ("ruble", "rub"),
    ];

    /// <summary>The currency a sum is written in: the earliest mark or word in the text (lower case), as a code; "" when none.</summary>
    public static string Currency(string text)
    {
        var lower = text.ToLowerInvariant();
        var best = (At: int.MaxValue, Code: "");
        foreach (var (mark, code) in currencies)
        {
            var at = lower.IndexOf(mark, StringComparison.Ordinal);
            if (at >= 0 && at < best.At)
                best = (at, code);
        }
        return best.Code;
    }

    /// <summary>Days since 1970-01-01 of a full date (YYYY-MM-DD); null otherwise.</summary>
    public static long? Days(string date)
    {
        if (date.Length != 10 || Connections.When(date) is not { Month: > 0, Day: > 0 } w)
            return null;
        long y = w.Month <= 2 ? w.Year - 1 : w.Year;
        long era = (y >= 0 ? y : y - 399) / 400;
        long yoe = y - era * 400;
        long doy = (153 * (w.Month + (w.Month > 2 ? -3 : 9)) + 2) / 5 + w.Day - 1;
        long doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        return era * 146097 + doe - 719468;
    }

    /// <summary>Monday 0 … Sunday 6, for a full date.</summary>
    static int? Weekday(string date) => Days(date) is { } d ? (int)(((d + 3) % 7 + 7) % 7) : null;

    static string Field(Fact f, string field) =>
        field switch
        {
            "role" => f.Role,
            "phrase" => f.Phrase,
            "quote" => f.Quote,
            "value" => f.Value,
            "place" => f.Place,
            "amount" => f.Amount,
            _ => "",
        };

    static long Count(Test t, Fact[] slots, Dictionary<string, int> names, Dictionary<string, long> roles, Context c)
    {
        long? End(string x) => x == "any" ? null : Party(x, slots, names, roles);
        var (s, o) = (End(t.Args[2]), End(t.Args[3]));
        var either = t.Args[0] == "either";
        var pool = s is { } sp ? c.Touching(sp) : o is { } op ? c.Touching(op) : c.Graph.Facts;
        var relation = t.Args[1].StartsWith('=') ? [slots[names[t.Args[1][1..]]].Relation] : new[] { t.Args[1] };
        var hits = pool.Where(f =>
            Fits(f.Relation, relation)
            && ((s == null || f.Subject == s) && (o == null || f.Object == o)
                || either && (s == null || f.Object == s) && (o == null || f.Subject == o)));
        return t.Args[4] switch
        {
            "dates" => hits.Select(f => f.Date).Where(d => d != "").Distinct().Count(),
            "families" => hits.Select(f => Facts.Family(f.Relation)).Distinct().Count(),
            "relations" => hits.Select(f => f.Relation).Distinct().Count(),
            "subjects" => hits.Select(f => f.Subject).Distinct().Count(),
            "objects" => hits.Where(f => f.Object > 0).Select(f => f.Object).Distinct().Count(),
            "sources" => hits.Select(f => f.Source).Distinct().Count(),
            _ => hits.Count(),
        };
    }

    static bool Passes(Test t, Fact[] slots, Dictionary<string, int> names, Dictionary<string, long> roles, Context c)
    {
        if (t.Groups.Count == 0 && SlotArgs(t).Any(x => !names.TryGetValue(x, out var at) || slots[at] == null))
            return false;
        Fact S(int i) => slots[names[t.Args[i]]];
        long P(int i) => Party(t.Args[i], slots, names, roles);
        switch (t.Op)
        {
            case "same-relation":
                return S(0).Relation == S(1).Relation;
            case "relation-in":
                return Fits(S(0).Relation, t.Args[1].Split(" or "));
            case "since-end":
                var (ended, later) = (S(0), S(1));
                if (ended.Until == "" || later.Date == "" || !Connections.Before(ended.Until, later.Date))
                    return false;
                var gap = Connections.Years(ended.Until, later.Date);
                return t.Args[2] == ">=" ? gap >= t.N : gap <= t.N;
            case "currency-differs":
                var (c0, c1) = (Currency(S(0).Amount), Currency(S(1).Amount));
                return c0 != "" && c1 != "" && c0 != c1;
            case "same-kind":
                return c.Kind(P(0)) != "" && c.Kind(P(0)) == c.Kind(P(1));
            case "before":
                return Connections.Before(S(0).Date, S(1).Date);
            case "after":
                return Connections.Before(S(1).Date, S(0).Date);
            case "within":
                return Connections.Years(S(0).Date, S(1).Date) <= t.N;
            case "within-days":
                return Days(S(0).Date) is { } a && Days(S(1).Date) is { } b && Math.Abs(b - a) <= t.N;
            case "same-day":
                return S(0).Date.Length == 10 && S(0).Date == S(1).Date;
            case "during":
                var (x, term) = (S(0), S(1));
                return x.Date != "" && term.Date != "" && !Connections.Before(x.Date, term.Date) && !(term.Until != "" && Connections.Before(term.Until, x.Date));
            case "ended-before":
                return S(0).Until != "" && Connections.Before(S(0).Until, S(1).Date);
            case "weekend":
                return Weekday(S(0).Date) is 5 or 6;
            case "friday":
                return Weekday(S(0).Date) == 4;
            case "relation":
                return S(0).Relation == t.Args[1];
            case "modality":
                return S(0).Modality == t.Args[1];
            case "status":
                return S(0).Status == t.Args[1];
            case "times":
                return Amount(S(0).Amount) is { } big && Amount(S(1).Amount) is { } small && small > 0 && big >= t.N * small;
            case "has":
                var text = Field(S(0), t.Args[1]).ToLowerInvariant();
                return t.Args[2].Split(" or ").Any(w => text.Contains(w, StringComparison.Ordinal));
            case "same-place":
                return S(0).Place != "" && Ontology.Norm(S(0).Place) == Ontology.Norm(S(1).Place);
            case "party":
                return S(0).Object > 0;
            case "round":
                return Amount(S(0).Amount) is { } r && r >= 1000 && r % 1000 == 0;
            case "amount>=":
                return Amount(S(0).Amount) is { } ge && ge >= t.N;
            case "amount<=":
                return Amount(S(0).Amount) is { } le && le <= t.N;
            case "under":
                return Amount(S(0).Amount) is { } u && u < t.N && u >= t.N * 0.9;
            case "near":
                return Amount(S(0).Amount) is { } n1 && Amount(S(1).Amount) is { } n2 && n1 > 0 && n2 > 0 && Math.Abs(n1 - n2) <= 0.1 * Math.Max(n1, n2);
            case "circle":
                return roles.TryGetValue(t.Args[0], out var r0) && c.Circle(r0).Contains(P(1));
            case "circle-at":
                return roles.TryGetValue(t.Args[0], out var r1) && c.Circle(r1, S(1).Date).Contains(P(2));
            case "is":
                return P(0) > 0 && P(0) == P(1);
            case "is-not":
                return P(0) != P(1);
            case "kind":
                return c.Kind(P(0)) == t.Args[1];
            case "fine":
                var fine = c.Fine(P(0));
                return fine == t.Args[1] || fine.StartsWith(t.Args[1] + "/", StringComparison.Ordinal);
            case "in-case":
                return c.Actors.Contains(P(0));
            case "on-board":
                return c.Board.Contains(P(0));
            case "degree>=":
                return c.Graph.Degree.GetValueOrDefault(P(0)) >= t.N;
            case "degree<=":
                return c.Graph.Degree.GetValueOrDefault(P(0)) <= t.N;
            case "count":
                var n = Count(t, slots, names, roles, c);
                return t.Args[5] == ">=" ? n >= t.N : n <= t.N;
            case "any":
                return t.Groups.Any(g => g.All(x => Passes(x, slots, names, roles, c)));
            case "not":
                return !t.Groups[0].All(x => Passes(x, slots, names, roles, c));
            default:
                return false;
        }
    }

    static readonly Regex placeholder = new(@"\{(\w+)(?:\.(\w+))?\}");

    static string Fill(string template, Fact[] slots, Dictionary<string, int> names, Dictionary<string, long> roles, Context c) =>
        placeholder.Replace(template, m =>
        {
            var name = m.Groups[1].Value;
            if (!m.Groups[2].Success)
                return roles.TryGetValue(name, out var id) ? c.Graph.Names.GetValueOrDefault(id, "") : m.Value;
            if (!names.TryGetValue(name, out var i))
                return m.Value;
            var f = i < slots.Length ? slots[i] : null;
            if (f == null)
                return "";
            return m.Groups[2].Value switch
            {
                "subject" => f.SubjectName,
                "object" => f.ObjectName,
                "target" => f.Target,
                "phrase" => Facts.Phrase(f.Relation),
                "date" => f.Date,
                "until" => f.Until,
                "amount" => f.Amount,
                "place" => f.Place,
                "role" => f.Role,
                "value" => f.Value,
                _ => m.Value,
            };
        });

    static Link Make(Set set, Pattern p, Fact[] slots, Dictionary<string, int> names, Dictionary<string, long> roles, Context c)
    {
        var first = slots[0];
        var last = slots[^1];
        var sources = slots.Select(f => f.Source).Distinct().Count();
        var near = p.Dated ? 1 / (1 + Connections.Years(first.Date, last.Date)) : 1;
        var score = near * (sources == slots.Length && slots.Length > 1 ? 1.3 : 1) * c.Graph.Rarity(first.Subject) * p.Strength;
        var ids = p.Key.Length > 0 ? p.Key.Select(k => roles.GetValueOrDefault(k)).OrderBy(id => id) : slots.Select(f => f.Id).OrderBy(id => id);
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
