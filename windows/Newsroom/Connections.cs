using System.Text;

namespace Newsroom;

/// <summary>
/// Finds what a reporter might not notice: chains of sourced facts that tie two subjects
/// together through others, telling orders of events, subjects that turn up in other cases
/// and older reporting, and similar findings elsewhere in the newsroom.
///
/// Everything it proposes is built only from stored facts, each with its quotation, and is
/// a lead for an editor to check, never a finding. Ties through parties that touch
/// everything (a national agency, a big city) count for little, so the common does not
/// pass for the conspiratorial.
/// </summary>
public static class Connections
{
    public sealed record Graph(List<Fact> Facts, Dictionary<long, int> Degree, Dictionary<long, List<Fact>> Edges, Dictionary<long, string> Names)
    {
        public static Graph Of(List<Fact> facts)
        {
            var degree = new Dictionary<long, int>();
            var edges = new Dictionary<long, List<Fact>>();
            var names = new Dictionary<long, string>();
            foreach (var f in facts)
            {
                names[f.Subject] = f.SubjectName;
                degree[f.Subject] = degree.GetValueOrDefault(f.Subject) + 1;
                if (f.Object == 0)
                    continue;
                names[f.Object] = f.ObjectName;
                degree[f.Object] = degree.GetValueOrDefault(f.Object) + 1;
                (edges.TryGetValue(f.Subject, out var a) ? a : edges[f.Subject] = []).Add(f);
                (edges.TryGetValue(f.Object, out var b) ? b : edges[f.Object] = []).Add(f);
            }
            return new(facts, degree, edges, names);
        }

        /// <summary>How much a tie through this party tells: little for parties tied to everything.</summary>
        public double Rarity(long actor) => 1 / Math.Log2(2 + Degree.GetValueOrDefault(actor));

        public IEnumerable<Fact> Around(long actor) => Edges.GetValueOrDefault(actor) ?? [];
    }

    /// <summary>The facts connections are made from: all but rejected ones, and those the source says did not happen.</summary>
    public static List<Fact> Usable(Desk desk) => desk.AllFacts().Where(f => f.Modality != "not").ToList();

    /// <summary>Everything worth showing for a case, best first in each kind.</summary>
    public static List<Link> Find(Desk desk, long caseId)
    {
        var all = Usable(desk);
        var board = desk.Figures(caseId).Select(f => desk.Known(f.Name)?.Id ?? 0).Where(id => id > 0).ToHashSet();
        var context = Context(all, desk.CaseSources(caseId).ToHashSet(), board, SourceTitles(desk, all), CaseOfSource(desk, caseId), desk);
        var stored = desk.AllFacts();
        var confidential = desk.Confidential();
        var sources = stored.Select(f => f.Source).Distinct().ToDictionary(
            id => id,
            id => desk.ArticleById(id) is { } a
                ? new Breakers.Source(id, a.Title, a.Url, a.Date.Length > 10 ? a.Date[..10] : a.Date, confidential.Contains(id))
                : new Breakers.Source(id, "source " + id, "", "", confidential.Contains(id))
        );
        var fine = new Dictionary<long, string>();
        context.Fine = id => fine.TryGetValue(id, out var k) ? k : fine[id] = desk.Fine(id);
        context.Evidence = new(stored, sources, context.Fine, desk.Rulings());
        // The newsroom's named patterns run first (generate.md 3), then the learned ones (learn.md 2),
        // the domain packs' (packs.md 4), the harvested schemes (harvest.md 6) and the library; last,
        // the brainstormed ideas the facts bear out (learn.md 4).
        var named = desk.NamedPatterns();
        var learned = desk.LearnedPatterns();
        var packs = desk.AllPacks();
        var harvested = desk.HarvestLibrary();
        context.BreakerSet = [.. Breakers.All, .. packs.SelectMany(p => p.Breakers)];
        var sets = (named.Count > 0 ? [Patterns.Named(named)] : Array.Empty<Patterns.Set>())
            .Concat(learned.Count > 0 ? [Patterns.Named(learned)] : Array.Empty<Patterns.Set>())
            .Concat(packs.SelectMany(p => p.Sets))
            .Concat(harvested.Count > 0 ? [Harvest.Set(harvested)] : Array.Empty<Patterns.Set>())
            .Concat(Patterns.Sets);
        var found = RunSets(sets, context);
        if (learned.Count > 0)
        {
            // A learned pattern finding a link editors already ruled on in this case is not news.
            var ruled = desk.RuledLinks(caseId).Select(l => l.Facts.Order().ToArray()).ToList();
            var at = named.Count > 0 ? 1 : 0;
            found[at] = found[at].Where(l => !ruled.Any(r => r.SequenceEqual(l.Facts.Order()))).ToList();
        }
        var ideas = desk.Ideas(caseId);
        if (ideas.Count > 0)
            found.Add(Brainstorm.Links(ideas, context));
        return Capped(found).Select(l => l with { Case = caseId }).ToList();
    }

    /// <summary>
    /// Every set's links, set by set; each set's links are known to the sets after it, so a shape a
    /// pattern already showed is not shown again (generate.md 1).
    /// </summary>
    public static List<List<Link>> RunSets(IEnumerable<Patterns.Set> sets, Patterns.Context context)
    {
        var all = new List<List<Link>>();
        foreach (var set in sets)
        {
            var links = Patterns.Run(set, context);
            context.Taken.AddRange(links.Select(l => l.Facts.ToHashSet()));
            all.Add(links);
        }
        return all;
    }

    /// <summary>At most this many links are shown for a case (patterns.md 1).</summary>
    public const int Cap = 60;

    /// <summary>
    /// Keeps at most <see cref="Cap"/> links: each set's first, then each set's second, and so on,
    /// sets in index order; the kept links stay in set order, each set in its own order.
    /// </summary>
    public static List<Link> Capped(List<List<Link>> sets)
    {
        var keep = new HashSet<(int, int)>();
        for (var round = 0; keep.Count < Cap && sets.Any(s => round < s.Count); round++)
            for (var i = 0; i < sets.Count && keep.Count < Cap; i++)
                if (round < sets[i].Count)
                    keep.Add((i, round));
        return sets.SelectMany((s, i) => s.Where((_, j) => keep.Contains((i, j)))).ToList();
    }

    /// <summary>What the pattern engine works from: the usable facts, the case's sources, and its board.</summary>
    public static Patterns.Context Context(
        List<Fact> usable,
        HashSet<long> caseSources,
        HashSet<long> board,
        Dictionary<long, string> titles,
        Dictionary<long, string> caseOf,
        Desk? desk
    )
    {
        var graph = Graph.Of(usable);
        var inCase = usable.Where(f => caseSources.Contains(f.Source)).ToList();
        var actors = inCase.SelectMany(f => f.Object > 0 ? new[] { f.Subject, f.Object } : [f.Subject]).ToHashSet();
        actors.UnionWith(board);
        return new(graph, actors, Ends(graph, inCase, board), caseSources, titles, caseOf, inCase, desk) { Board = board };
    }

    static Dictionary<long, string> SourceTitles(Desk desk, List<Fact> facts) =>
        facts.Select(f => f.Source).Distinct().ToDictionary(id => id, id => desk.ArticleById(id) is { } a ? $"{a.Title} ({a.Domain})" : $"source {id}");

    /// <summary>For each source used by another case, that case's file number.</summary>
    static Dictionary<long, string> CaseOfSource(Desk desk, long caseId)
    {
        var map = new Dictionary<long, string>();
        foreach (var c in desk.Cases().Where(c => c.Id != caseId))
            foreach (var s in desk.CaseSources(c.Id))
                map.TryAdd(s, $"case RSN-{c.Id:000} “{c.Draft.Title}”");
        return map;
    }

    /// <summary>The subjects chains should join: the board's, then the case's most-mentioned.</summary>
    public static List<long> Ends(Graph graph, List<Fact> inCase, HashSet<long> board) =>
        board.Concat(
                inCase.SelectMany(f => f.Object > 0 ? new[] { f.Subject, f.Object } : [f.Subject])
                    .GroupBy(a => a)
                    .OrderByDescending(g => g.Count())
                    .Select(g => g.Key)
            )
            .Distinct()
            .Where(graph.Edges.ContainsKey)
            .Take(14)
            .ToList();

    public static string Line(Fact f, Dictionary<long, string> titles) =>
        $"{f.Sentence}. “{f.Quote}” — {titles.GetValueOrDefault(f.Source, "source " + f.Source)} [fact {f.Id}]";

    // ---- Chains ------------------------------------------------------------------------

    /// <summary>
    /// Paths of two to four facts between subjects that no single fact connects. A chain
    /// scores higher when the parties in the middle are rare, when its facts come from
    /// several independent sources, and when part of it comes from outside the case.
    /// </summary>
    public static IEnumerable<Link> Chains(Graph graph, List<long> ends, HashSet<long> caseSources, Dictionary<long, string> titles, int depthLimit = 4, int hub = 60)
    {
        var results = new List<Link>();
        var endSet = ends.ToHashSet();
        foreach (var start in ends)
        {
            // Breadth-first, keeping the path of facts that reached each party.
            var reached = new Dictionary<long, List<Fact>> { [start] = [] };
            var frontier = new List<long> { start };
            for (int depth = 0; depth < depthLimit && frontier.Count > 0; depth++)
            {
                var next = new List<long>();
                foreach (var node in frontier)
                {
                    // Parties tied to everything are not followed past: they explain nothing.
                    if (node != start && graph.Degree.GetValueOrDefault(node) > hub)
                        continue;
                    foreach (var f in graph.Around(node).Take(200))
                    {
                        var other = f.Subject == node ? f.Object : f.Subject;
                        if (reached.ContainsKey(other))
                            continue;
                        reached[other] = [.. reached[node], f];
                        next.Add(other);
                    }
                }
                frontier = next;
            }
            foreach (var end in ends.Where(e => e > start && reached.ContainsKey(e)))
            {
                var path = reached[end];
                if (path.Count < 2)
                    continue;
                var middle = new List<long>();
                var at = start;
                foreach (var f in path)
                {
                    at = f.Subject == at ? f.Object : f.Subject;
                    if (at != end)
                        middle.Add(at);
                }
                var sources = path.Select(f => f.Source).Distinct().Count();
                // One article telling its own story is not a hidden link.
                if (sources == 1 && path.Count == 2)
                    continue;
                var outside = path.Any(f => !caseSources.Contains(f.Source));
                var score =
                    middle.Aggregate(1.0, (s, m) => s * graph.Rarity(m) * 1.6)
                    * (0.5 + 0.5 * sources / path.Count)
                    * (outside ? 1.3 : 1)
                    * path.Average(f => f.Status is "accepted" or "record" ? 1.2 : 1)
                    / Math.Sqrt(path.Count - 1);
                var names = middle.Select(m => graph.Names.GetValueOrDefault(m, "?")).ToList();
                results.Add(
                    new(
                        0,
                        0,
                        "chain",
                        $"chain:{Math.Min(start, end)}-{Math.Max(start, end)}:{string.Join(",", middle)}",
                        $"{graph.Names[start]} ↔ {graph.Names[end]} through {string.Join(", ", names)}",
                        $"{path.Count} sourced facts from {sources} source{(sources == 1 ? "" : "s")}{(outside ? ", some from outside this case" : "")}:\n" + string.Join("\n", path.Select(f => Line(f, titles))),
                        path.Select(f => f.Id).ToArray(),
                        Math.Round(score, 3),
                        "new",
                        ""
                    )
                );
            }
        }
        // A party tied to everything would otherwise link every pair it touches: keep its best few.
        return results
            .OrderByDescending(l => l.Score)
            .GroupBy(l => l.Signature.Split(':')[2])
            .SelectMany(g => g.Take(3))
            .OrderByDescending(l => l.Score);
    }

    // ---- Dates and circles (used by the timing patterns) -----------------------------

    /// <summary>A date as comparable parts; null when there is none.</summary>
    public static (int Year, int Month, int Day)? When(string date)
    {
        var p = date.Split('-');
        if (p.Length == 0 || !int.TryParse(p[0], out var y) || y < 1700)
            return null;
        int m = p.Length > 1 && int.TryParse(p[1], out var mm) ? mm : 0;
        int d = p.Length > 2 && int.TryParse(p[2], out var dd) ? dd : 0;
        return (y, m, d);
    }

    /// <summary>True only when the first date is clearly before the second.</summary>
    public static bool Before(string first, string second)
    {
        if (When(first) is not { } a || When(second) is not { } b)
            return false;
        if (a.Year != b.Year)
            return a.Year < b.Year;
        if (a.Month == 0 || b.Month == 0 || a.Month != b.Month)
            return a.Month > 0 && b.Month > 0 && a.Month < b.Month;
        return a.Day > 0 && b.Day > 0 && a.Day < b.Day;
    }

    public static double Years(string first, string second) =>
        When(first) is { } a && When(second) is { } b ? Math.Abs(b.Year - a.Year + (b.Month - a.Month) / 12.0) : 9;

    /// <summary>A party with the organizations it works for or leads, and the people working for it.</summary>
    public static HashSet<long> Circle(Graph graph, long actor)
    {
        static bool Tie(Fact f) => f.Relation is "works_for" or "leads" or "member_of" or "owns" or "part_of" or "founded";
        var circle = new HashSet<long> { actor };
        var near = graph.Around(actor).Where(Tie).Select(f => f.Subject == actor ? f.Object : f.Subject).ToList();
        circle.UnionWith(near);
        // One step further through the people around it: a campaign's candidate, and what
        // the candidate runs.
        foreach (var person in near.Where(p => graph.Degree.GetValueOrDefault(p) <= 60))
            foreach (var f in graph.Around(person).Where(f => f.Relation is "works_for" or "leads" && f.Subject == person))
                circle.Add(f.Object);
        return circle;
    }

    /// <summary>Branches of the relation tree that put parties in one another's circle (patterns.md 4.2).</summary>
    static readonly string[] circleBranches = ["identity", "kinship", "governance", "ownership", "employment", "membership"];

    /// <summary>True when a tie held at the date: it did not certainly begin after it or end before it.</summary>
    public static bool Held(Fact tie, string date) =>
        date == "" || !(tie.Date != "" && Before(date, tie.Date)) && !(tie.Until != "" && Before(tie.Until, date));

    /// <summary>
    /// The time-aware circle: the party, every party tied to it at the date through identity,
    /// kinship, governance, ownership, employment or membership (either direction), and from each
    /// of those one step further through identity and ownership. Parties with more than 60 facts
    /// are not followed.
    /// </summary>
    public static HashSet<long> WideCircle(Graph graph, long actor, string date)
    {
        var circle = new HashSet<long> { actor };
        var further = new List<long>();
        foreach (var f in graph.Around(actor))
        {
            var branch = circleBranches.FirstOrDefault(b => Ontology.Under(f.Relation, b));
            if (branch == null || !Held(f, date))
                continue;
            var other = f.Subject == actor ? f.Object : f.Subject;
            if (circle.Add(other))
                further.Add(other);
        }
        foreach (var near in further.Where(p => graph.Degree.GetValueOrDefault(p) <= 60))
            foreach (var f in graph.Around(near))
                if ((Ontology.Under(f.Relation, "identity") || Ontology.Under(f.Relation, "ownership")) && Held(f, date))
                    circle.Add(f.Subject == near ? f.Object : f.Subject);
        return circle;
    }

    // ---- Elsewhere ---------------------------------------------------------------------

    /// <summary>Subjects of this case that turn up in other cases or in reporting the case never used.</summary>
    public static IEnumerable<Link> Elsewhere(Graph graph, HashSet<long> actors, HashSet<long> caseSources, Dictionary<long, string> titles, Dictionary<long, string> caseOf)
    {
        foreach (var actor in actors)
        {
            var outside = graph.Facts.Where(f => (f.Subject == actor || f.Object == actor) && !caseSources.Contains(f.Source)).ToList();
            if (outside.Count == 0 || !graph.Names.ContainsKey(actor))
                continue;
            var cases = outside.Select(f => caseOf.GetValueOrDefault(f.Source)).OfType<string>().Distinct().ToList();
            var detail = new StringBuilder();
            if (cases.Count > 0)
                detail.AppendLine("Also in " + string.Join("; ", cases) + ".");
            foreach (var f in outside.OrderByDescending(f => caseOf.ContainsKey(f.Source)).ThenByDescending(f => f.Date).Take(8))
                detail.AppendLine(Line(f, titles));
            var score = Math.Min(outside.Count, 8) * graph.Rarity(actor) * (cases.Count > 0 ? 1.5 : 1) / 4;
            yield return new(
                0,
                0,
                "elsewhere",
                $"elsewhere:{actor}",
                $"{graph.Names[actor]} also appears in {outside.Select(f => f.Source).Distinct().Count()} other source{(outside.Select(f => f.Source).Distinct().Count() == 1 ? "" : "s")}{(cases.Count > 0 ? $", including {cases.Count} other case{(cases.Count == 1 ? "" : "s")}" : "")}",
                detail.ToString().TrimEnd(),
                outside.Take(8).Select(f => f.Id).ToArray(),
                Math.Round(score, 3),
                "new",
                ""
            );
        }
    }

    // ---- Similar -----------------------------------------------------------------------

    /// <summary>Facts elsewhere in the newsroom that say nearly the same thing as this case's facts.</summary>
    public static IEnumerable<Link> Similar(Desk desk, List<Fact> inCase, HashSet<long> caseSources, Dictionary<long, string> titles, Dictionary<long, string> caseOf, double distance = 0.2)
    {
        var seen = new HashSet<long>();
        foreach (var f in inCase)
        {
            var vector = desk.VectorOf(true, f.Id);
            if (vector == null)
                continue;
            var near = desk.Nearest(true, vector, 10).Where(n => n.Distance < distance && n.Id != f.Id).ToList();
            var others = desk.FactsByIds(near.Select(n => n.Id)).Where(o => o.Modality != "not" && !caseSources.Contains(o.Source) && seen.Add(o.Id)).ToList();
            if (others.Count == 0)
                continue;
            var where = others.Select(o => caseOf.GetValueOrDefault(o.Source)).OfType<string>().Distinct().ToList();
            yield return new(
                0,
                0,
                "similar",
                $"similar:{f.Id}",
                $"Similar finding elsewhere: {f.Sentence}",
                (where.Count > 0 ? "In " + string.Join("; ", where) + ".\n" : "") + "This case: " + Line(f, titles) + "\n" + string.Join("\n", others.Take(4).Select(o => "Elsewhere: " + Line(o, titles))),
                others.Take(4).Select(o => o.Id).Prepend(f.Id).ToArray(),
                Math.Round(0.4 + 0.2 * others.Count + (where.Count > 0 ? 0.5 : 0), 3),
                "new",
                ""
            );
        }
    }
}
