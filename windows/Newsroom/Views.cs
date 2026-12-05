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
    static List<(long[] Parties, long[] Facts)> Shortest(Patterns.Context c, long a, long b, bool hubs)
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
