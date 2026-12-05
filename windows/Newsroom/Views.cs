using System.Reflection;
using System.Text.Json.Nodes;

namespace Newsroom;

/// <summary>
/// The layers strings are drawn in (board.md 1): each relation family belongs to one, and a link's
/// layer is that of most of its facts.
/// </summary>
public static class Layers
{
    public sealed record Layer(string Id, string Name, string String, string Text, string[] Families);

    public static readonly IReadOnlyList<Layer> All;

    static Layers()
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("design.layers.json")
            ?? throw new InvalidOperationException("Missing design.layers.json");
        All = JsonNode.Parse(stream)!["layers"]!.AsArray().Select(n => new Layer(
            n!["id"]!.ToString(), n["name"]!.ToString(), n["string"]!.ToString(), n["text"]!.ToString(),
            n["families"]!.AsArray().Select(f => f!.ToString()).ToArray())).ToList();
    }

    /// <summary>The layer of a relation, by its family.</summary>
    public static Layer Of(string relation)
    {
        var family = Ontology.Top(relation);
        return All.FirstOrDefault(l => l.Families.Contains(family)) ?? All[^1];
    }

    /// <summary>A link's layer: the one most of its facts are in, the earliest of those on a tie.</summary>
    public static Layer Of(IReadOnlyList<Fact> facts)
    {
        if (facts.Count == 0)
            return All[^1];
        var layers = facts.Select(f => Of(f.Relation)).ToList();
        return layers.OrderByDescending(l => layers.Count(x => x.Id == l.Id)).ThenBy(l => layers.IndexOf(l)).First();
    }

    /// <summary>A string's width on the board: confidence makes it heavier.</summary>
    public static double Width(double confidence) => Math.Round(1.2 + 2.4 * Math.Clamp(confidence, 0, 1), 1);
}

/// <summary>What an editor asks the connections list to show (board.md 2).</summary>
public sealed record LinkFilter(
    string Layer = "",
    string Pattern = "",
    long Party = 0,
    int From = 0,
    int To = 0,
    double Confidence = 0,
    bool Weak = false,
    bool Dismissed = false
)
{
    /// <summary>Below this score a link is a weak lead, shown only when asked for.</summary>
    public const double WeakScore = 0.5;

    public bool Keeps(Link link, IReadOnlyList<Fact> facts)
    {
        if (link.Status == "dismissed" && !Dismissed)
            return false;
        if (link.Score < WeakScore && !Weak)
            return false;
        if (link.Confidence < Confidence)
            return false;
        if (Pattern != "" && link.Pattern != Pattern)
            return false;
        if (Layer != "" && Layers.Of(facts).Id != Layer)
            return false;
        if (Party != 0 && !facts.Any(f => f.Subject == Party || f.Object == Party))
            return false;
        if (From != 0 || To != 0)
        {
            var years = facts.Select(f => Connections.When(f.Date)?.Year).OfType<int>().ToList();
            if (!years.Any(y => (From == 0 || y >= From) && (To == 0 || y <= To)))
                return false;
        }
        return true;
    }

    /// <summary>The links the filter keeps, in their order.</summary>
    public List<Link> Apply(IEnumerable<Link> links, IReadOnlyDictionary<long, Fact> facts) =>
        links.Where(l => Keeps(l, l.Facts.Where(facts.ContainsKey).Select(id => facts[id]).ToList())).ToList();
}

/// <summary>
/// Why are two parties not connected? (board.md 3): the nearest paths of facts between them, and
/// for each what stopped it being shown.
/// </summary>
public static class WhyNot
{
    public sealed record Path(long[] Facts, double Confidence, List<string> Lines);

    /// <summary>Paths are at most this many facts long, and at most this many are shown.</summary>
    public const int Depth = 4;

    public const int Most = 3;

    /// <summary>A party tied by more facts than this is not followed through, as the chain finder does not.</summary>
    public const int Hub = 60;

    /// <summary>The nearest paths, or none when no chain of at most <see cref="Depth"/> facts joins them.</summary>
    public static List<Path> Ask(Patterns.Context c, long a, long b)
    {
        var g = c.Graph;
        if (a == b || !g.Names.ContainsKey(a) || !g.Names.ContainsKey(b))
            return [];
        var paths = Shortest(c, a, b, false);
        var throughHub = false;
        if (paths.Count == 0)
        {
            paths = Shortest(c, a, b, true);
            throughHub = paths.Count > 0;
        }
        var result = new List<Path>();
        foreach (var (parties, facts) in paths.Take(Most))
        {
            var lines = new List<string>();
            if (throughHub)
                foreach (var p in parties.Skip(1).SkipLast(1).Where(p => g.Degree.GetValueOrDefault(p) > Hub))
                    lines.Add($"{g.Names[p]} is in {g.Degree[p]} facts, too many for a tie through it to say anything.");
            var link = new Link(0, 0, "chain", "why:" + string.Join("-", facts), "", "", facts, 1, "new", "");
            var (confidence, veto) = (1.0, false);
            if (c.Evidence != null && Breakers.Weigh(link, c, c.Evidence) is { } w)
            {
                (confidence, veto) = (w.Link.Confidence, w.Veto);
                foreach (var line in w.Link.Against.Split('\n', StringSplitOptions.RemoveEmptyEntries))
                    lines.Add(line[(line.IndexOf('\t') + 1)..]);
            }
            lines.Add(
                veto ? "A breaker rules it out."
                : confidence < 0.25 ? $"Too weak to show: confidence {confidence.ToString("0.000", System.Globalization.CultureInfo.InvariantCulture)}."
                : throughHub ? "Only a party tied to everything joins them."
                : "Nothing stops it: no pattern asks for this shape."
            );
            result.Add(new(facts, confidence, lines));
        }
        return result;
    }

    /// <summary>Every shortest path from a to b of at most <see cref="Depth"/> facts, each hop by its lowest fact id; ordered by fact ids.</summary>
    internal static List<(long[] Parties, long[] Facts)> Shortest(Patterns.Context c, long a, long b, bool hubs)
    {
        var g = c.Graph;
        var near = new Dictionary<long, SortedDictionary<long, long>>();
        SortedDictionary<long, long> Near(long p)
        {
            if (near.TryGetValue(p, out var s))
                return s;
            s = [];
            foreach (var f in g.Around(p))
            {
                var other = f.Subject == p ? f.Object : f.Subject;
                if (other != p && (!s.TryGetValue(other, out var id) || f.Id < id))
                    s[other] = f.Id;
            }
            return near[p] = s;
        }
        var depth = new Dictionary<long, int> { [a] = 0 };
        var before = new Dictionary<long, List<long>>();
        var frontier = new List<long> { a };
        for (var d = 1; d <= Depth && frontier.Count > 0 && !depth.ContainsKey(b); d++)
        {
            var next = new List<long>();
            foreach (var p in frontier)
            {
                if (p != a && !hubs && g.Degree.GetValueOrDefault(p) > Hub)
                    continue;
                foreach (var q in Near(p).Keys)
                {
                    if (depth.TryGetValue(q, out var dq) && dq < d)
                        continue;
                    if (!depth.ContainsKey(q))
                    {
                        depth[q] = d;
                        next.Add(q);
                    }
                    (before.TryGetValue(q, out var l) ? l : before[q] = []).Add(p);
                }
            }
            frontier = next;
        }
        if (!depth.ContainsKey(b))
            return [];
        var paths = new List<(long[], long[])>();
        void Walk(long p, List<long> back)
        {
            if (p == a)
            {
                var parties = back.Append(a).Reverse().ToArray();
                var facts = parties.Zip(parties.Skip(1), (x, y) => Near(x)[y]).ToArray();
                paths.Add((parties, facts));
                return;
            }
            foreach (var q in before[p].Distinct().Order())
                Walk(q, [.. back, p]);
        }
        Walk(b, []);
        return paths
            .OrderBy(x => x.Item2, Comparer<long[]>.Create((x, y) =>
            {
                for (var i = 0; i < Math.Min(x.Length, y.Length); i++)
                    if (x[i] != y[i])
                        return x[i].CompareTo(y[i]);
                return x.Length.CompareTo(y.Length);
            }))
            .ToList();
    }
}

/// <summary>
/// The path operators of patterns.md 7.1: every shortest route between two ends, a case party's
/// routes into parties only other cases know, and, for board parties nothing joins, the one source
/// that names a party on each side.
/// </summary>
public static class Reach
{
    static string Name(Connections.Graph g, long p) => g.Names.GetValueOrDefault(p, "?");

    static string Lines(Patterns.Context c, IEnumerable<long> facts)
    {
        var byId = c.Graph.Facts.ToDictionary(f => f.Id);
        return string.Join("\n", facts.Select(id => Connections.Line(byId[id], c.Titles)));
    }

    /// <summary>How many facts each party is from a, up to max, never passing through a party with more than <see cref="WhyNot.Hub"/> facts other than a.</summary>
    public static Dictionary<long, int> Distances(Patterns.Context c, long a, int max)
    {
        var g = c.Graph;
        var depth = new Dictionary<long, int> { [a] = 0 };
        var frontier = new List<long> { a };
        for (var d = 1; d <= max && frontier.Count > 0; d++)
        {
            var next = new List<long>();
            foreach (var p in frontier)
            {
                if (p != a && g.Degree.GetValueOrDefault(p) > WhyNot.Hub)
                    continue;
                foreach (var q in g.Around(p).Select(f => f.Subject == p ? f.Object : f.Subject).Where(q => q != p).Distinct().Order())
                    if (depth.TryAdd(q, d))
                        next.Add(q);
            }
            frontier = next;
        }
        return depth;
    }

    /// <summary>chain.all-short: for each pair of ends with two or more shortest routes of 2 to 4 facts, one link naming them.</summary>
    public static IEnumerable<Link> Routes(string kind, Patterns.Context c, int most)
    {
        var g = c.Graph;
        var links = new List<Link>();
        for (var i = 0; i < c.Ends.Count; i++)
            for (var j = i + 1; j < c.Ends.Count; j++)
            {
                var (a, b) = (c.Ends[i], c.Ends[j]);
                var paths = WhyNot.Shortest(c, a, b, false).Where(p => p.Facts.Length >= 2).ToList();
                if (paths.Count < 2)
                    continue;
                var shown = paths.Take(most).ToList();
                var through = string.Join("; ", shown.Select(p => string.Join(" and ", p.Parties[1..^1].Select(m => Name(g, m)))));
                var more = paths.Count > most ? $"; and {paths.Count - most} more" : "";
                var facts = shown.SelectMany(p => p.Facts).Distinct().ToArray();
                links.Add(new(0, 0, kind, $"{kind}:routes:{Math.Min(a, b)}-{Math.Max(a, b)}",
                    $"{Name(g, a)} ↔ {Name(g, b)}: {paths.Count} routes of {paths[0].Facts.Length} facts, through {through}{more}",
                    "Every shortest route between them:\n" + Lines(c, facts),
                    facts, Math.Round(Math.Min(paths.Count, most) / (2.0 * paths[0].Facts.Length), 3), "new", ""));
            }
        return links;
    }

    /// <summary>chain.cross-case: for each end, the nearest parties that only other cases' sources name: no fact from the case or from a source of no case.</summary>
    public static IEnumerable<Link> CrossCase(string kind, Patterns.Context c, int most)
    {
        var g = c.Graph;
        var elsewhere = new HashSet<long>();
        var label = new Dictionary<long, string>();
        foreach (var f in g.Facts)
            foreach (var p in f.Object > 0 ? new[] { f.Subject, f.Object } : [f.Subject])
                if (!c.CaseSources.Contains(f.Source) && c.CaseOf.TryGetValue(f.Source, out var l))
                    label.TryAdd(p, l);
                else
                    elsewhere.Add(p);
        var links = new List<Link>();
        foreach (var a in c.Ends)
        {
            var found = Distances(c, a, WhyNot.Depth)
                .Where(e => e.Value > 0 && !elsewhere.Contains(e.Key) && label.ContainsKey(e.Key))
                .OrderBy(e => e.Value).ThenBy(e => e.Key).Take(most).Select(e => e.Key).ToList();
            foreach (var b in found)
            {
                var (parties, facts) = WhyNot.Shortest(c, a, b, false)[0];
                var middle = string.Join(", ", parties[1..^1].Select(m => Name(g, m)));
                links.Add(new(0, 0, kind, $"{kind}:cross-case:{a}-{b}",
                    facts.Length == 1 ? $"{Name(g, a)} is tied directly to {Name(g, b)}, of {label[b]}" : $"{Name(g, a)} reaches {Name(g, b)}, of {label[b]}, through {middle}",
                    $"Only other cases' sources name {Name(g, b)}, first {label[b]}:\n" + Lines(c, facts),
                    facts, Math.Round(1.5 * g.Rarity(b) / facts.Length, 3), "new", ""));
            }
        }
        return links;
    }

    /// <summary>chain.board-closure: for board parties no path joins, a party near each that one source names, with no fact between them.</summary>
    public static IEnumerable<Link> Closure(string kind, Patterns.Context c, int most)
    {
        var g = c.Graph;
        var named = new Dictionary<long, SortedDictionary<long, long>>();
        var sourcesOf = new Dictionary<long, SortedSet<long>>();
        foreach (var f in g.Facts)
            foreach (var p in f.Object > 0 ? new[] { f.Subject, f.Object } : [f.Subject])
            {
                var at = named.TryGetValue(f.Source, out var n) ? n : named[f.Source] = [];
                if (!at.TryGetValue(p, out var id) || f.Id < id)
                    at[p] = f.Id;
                (sourcesOf.TryGetValue(p, out var s) ? s : sourcesOf[p] = []).Add(f.Source);
            }
        var board = c.Board.Where(g.Names.ContainsKey).Order().ToList();
        var links = new List<Link>();
        for (var i = 0; i < board.Count && links.Count < most; i++)
            for (var j = i + 1; j < board.Count && links.Count < most; j++)
            {
                var (a, b) = (board[i], board[j]);
                if (WhyNot.Shortest(c, a, b, false).Count > 0)
                    continue;
                var (da, db) = (Distances(c, a, 2), Distances(c, b, 2));
                (int Gap, long S, long X, long Y)? best = null;
                foreach (var (x, dx) in da.OrderBy(e => e.Key))
                    foreach (var s in sourcesOf.GetValueOrDefault(x) ?? [])
                        foreach (var y in named[s].Keys)
                        {
                            if (y == x || !db.TryGetValue(y, out var dy) || dx + dy + 1 > WhyNot.Depth || g.Around(x).Any(f => f.Subject == y || f.Object == y))
                                continue;
                            var here = (dx + dy, s, x, y);
                            if (best is not { } w || here.CompareTo(w) < 0)
                                best = here;
                        }
                if (best is not { } k)
                    continue;
                var facts = (k.X == a ? [] : WhyNot.Shortest(c, a, k.X, false)[0].Facts)
                    .Append(named[k.S][k.X]).Append(named[k.S][k.Y])
                    .Concat(k.Y == b ? [] : WhyNot.Shortest(c, k.Y, b, false)[0].Facts)
                    .Distinct().ToArray();
                var title = c.Titles.GetValueOrDefault(k.S, "source " + k.S);
                links.Add(new(0, 0, kind, $"{kind}:closure:{a}-{b}",
                    $"No sourced path joins {Name(g, a)} and {Name(g, b)}; {Name(g, k.X)} and {Name(g, k.Y)} are both named in {title}, and a tie between them would close the gap",
                    $"Read {title} for a tie between {Name(g, k.X)} and {Name(g, k.Y)}; nothing on file joins them yet.\n" + Lines(c, facts),
                    facts, Math.Round(0.6 / (1 + k.Gap), 3), "new", ""));
            }
        return links;
    }
}

public sealed partial class Desk
{
    /// <summary>Every link of a case, dismissed ones too, in the order <see cref="Links"/> uses.</summary>
    public List<Link> AllLinks(long caseId) =>
        Read(
            $"SELECT {LinkColumns} FROM links WHERE case_id=$p0 ORDER BY status='accepted' DESC, status='dismissed', score DESC",
            ReadLink,
            caseId
        );

    /// <summary>Why two parties of the case are not connected (board.md 3), on everything on file.</summary>
    public List<WhyNot.Path> WhyNotConnected(long caseId, long a, long b)
    {
        var all = Connections.Usable(this);
        var context = Connections.Context(all, CaseSources(caseId).ToHashSet(), [], [], [], this);
        var confidential = Confidential();
        var sources = AllFacts().Select(f => f.Source).Distinct().ToDictionary(
            id => id,
            id => ArticleById(id) is { } art
                ? new Breakers.Source(id, art.Title, art.Url, art.Date.Length > 10 ? art.Date[..10] : art.Date, confidential.Contains(id))
                : new Breakers.Source(id, "source " + id, "", "", confidential.Contains(id)));
        var fine = new Dictionary<long, string>();
        context.Fine = id => fine.TryGetValue(id, out var k) ? k : fine[id] = Fine(id);
        context.Evidence = new(AllFacts(), sources, context.Fine, Rulings());
        context.BreakerSet = [.. Breakers.All, .. AllPacks().SelectMany(p => p.Breakers)];
        return WhyNot.Ask(context, a, b);
    }
}
