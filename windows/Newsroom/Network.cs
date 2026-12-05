namespace Newsroom;

/// <summary>
/// The structure of a case's network (shared/spec/generate.md 2): brokers, linchpins, inner circles,
/// shell stars, rising players, repeated playbooks, deliberate distance, factions and their
/// go-betweens, unusual pairings, introductions, networks that change after an event, and the gaps
/// between what the records show and what the reporting says. Every link rests on sourced facts.
/// </summary>
public static class Network
{
    /// <summary>
    /// The case network: the case's parties, every party one fact away from them with at most
    /// <c>hub</c> facts, and every party fact between two of those parties.
    /// </summary>
    public sealed class Net
    {
        public required List<long> Nodes { get; init; }
        public required Dictionary<long, List<long>> Adj { get; init; }
        public required Dictionary<(long, long), List<Fact>> Ties { get; init; }

        public List<long> Near(long p) => Adj.GetValueOrDefault(p) ?? [];

        public List<Fact> Between(long a, long b) => Ties.GetValueOrDefault((Math.Min(a, b), Math.Max(a, b))) ?? [];
    }

    static bool PartyFact(Fact f) => f.Object > 0 && f.Object != f.Subject;

    public static Net Of(Patterns.Context c, int hub)
    {
        var key = "net:" + hub;
        if (c.Cache.TryGetValue(key, out var had))
            return (Net)had;
        var nodes = new HashSet<long>(c.Actors);
        foreach (var a in c.Actors)
            foreach (var f in c.Touching(a).Where(PartyFact))
            {
                var other = f.Subject == a ? f.Object : f.Subject;
                if (c.Actors.Contains(other) || c.Graph.Degree.GetValueOrDefault(other) <= hub)
                    nodes.Add(other);
            }
        var ties = new Dictionary<(long, long), List<Fact>>();
        var adj = new Dictionary<long, SortedSet<long>>();
        foreach (var f in c.Graph.Facts.Where(PartyFact))
        {
            if (!nodes.Contains(f.Subject) || !nodes.Contains(f.Object))
                continue;
            var k = (Math.Min(f.Subject, f.Object), Math.Max(f.Subject, f.Object));
            (ties.TryGetValue(k, out var l) ? l : ties[k] = []).Add(f);
            (adj.TryGetValue(f.Subject, out var x) ? x : adj[f.Subject] = []).Add(f.Object);
            (adj.TryGetValue(f.Object, out var y) ? y : adj[f.Object] = []).Add(f.Subject);
        }
        var net = new Net
        {
            Nodes = nodes.Order().ToList(),
            Adj = adj.ToDictionary(x => x.Key, x => x.Value.ToList()),
            Ties = ties,
        };
        c.Cache[key] = net;
        return net;
    }

    static int Param(Patterns.Pattern p, string key, int fallback) => p.Params[key]?.GetValue<int>() ?? fallback;

    static double Param(Patterns.Pattern p, string key, double fallback) => p.Params[key]?.GetValue<double>() ?? fallback;

    static string Name(Patterns.Context c, long id) => c.Graph.Names.GetValueOrDefault(id, "?");

    static Link Make(string kind, Patterns.Pattern p, IEnumerable<long> ids, string title, List<Fact> facts, double score, Patterns.Context c) =>
        new(
            0,
            0,
            kind,
            $"{kind}:{p.Name}:{string.Join("-", ids.Order())}",
            title,
            p.Why + "\n" + string.Join("\n", facts.Select(f => Connections.Line(f, c.Titles))),
            facts.Select(f => f.Id).ToArray(),
            Math.Round(score, 3),
            "new",
            ""
        );

    /// <summary>The links one network measure makes, in the order it finds them.</summary>
    public static IEnumerable<Link> Run(string kind, Patterns.Pattern p, Patterns.Context c)
    {
        var hub = Param(p, "hub", 60);
        var net = Of(c, hub);
        var actors = c.Actors.Order().ToList();
        // Each measure keeps its `most` best links, by score, ties by signature.
        return Measures(kind, p, c, net, actors, hub)
            .OrderByDescending(l => l.Score)
            .ThenBy(l => l.Signature, StringComparer.Ordinal)
            .Take(Param(p, "most", 10))
            .ToList();
    }

    static IEnumerable<Link> Measures(string kind, Patterns.Pattern p, Patterns.Context c, Net net, List<long> actors, int hub) =>
        Measure(p) switch
        {
            "cut-point" => CutPoints(kind, p, c, net, actors),
            "bridge" => Bridges(kind, p, c, net),
            "clique" => Cliques(kind, p, c, net),
            "star-of-shells" => Stars(kind, p, c, net),
            "hub-new" => Rising(kind, p, c, actors),
            "mirror" => Mirrors(kind, p, c, actors, hub),
            "structural-hole" => Holes(kind, p, c, net, actors),
            "community" => GoBetweens(kind, p, c, net),
            "homophily-break" => Pairings(kind, p, c, net),
            "triangle-closure" => Introductions(kind, p, c, net, hub),
            "ego-change" => Changes(kind, p, c, actors),
            "centrality-gap" => RecordsOnly(kind, p, c, actors),
            "coverage-gap" => CoverageOnly(kind, p, c, actors),
            var m => throw new InvalidDataException("Unknown network measure " + m),
        };

    static string Measure(Patterns.Pattern p) => p.Params["measure"]?.ToString() ?? "";

    /// <summary>The groups left when <paramref name="cut"/> is taken out, from its neighbours in order.</summary>
    static List<List<long>> Parts(long cut, Func<long, IEnumerable<long>> near)
    {
        var seen = new HashSet<long> { cut };
        var parts = new List<List<long>>();
        foreach (var start in near(cut))
        {
            if (!seen.Add(start))
                continue;
            var part = new List<long> { start };
            for (var i = 0; i < part.Count; i++)
                foreach (var n in near(part[i]))
                    if (seen.Add(n))
                        part.Add(n);
            parts.Add(part);
        }
        return parts;
    }

    // net.cut-point: a case party whose removal splits the case's own network.
    static IEnumerable<Link> CutPoints(string kind, Patterns.Pattern p, Patterns.Context c, Net net, List<long> actors)
    {
        var min = Param(p, "min", 2);
        var inCase = actors.ToHashSet();
        IEnumerable<long> Near(long x) => net.Near(x).Where(inCase.Contains);
        foreach (var a in actors)
        {
            var near = Near(a).ToList();
            if (near.Count < 2)
                continue;
            var big = Parts(a, Near).Where(g => g.Count >= min).ToList();
            if (big.Count < 2)
                continue;
            var facts = near.Select(n => net.Between(a, n)[0]).Take(9).ToList();
            yield return Make(kind, p, [a], $"Without {Name(c, a)}, the case's parties fall into {big.Count} separate groups", facts, 0.5 * big.Count * c.Graph.Rarity(a), c);
        }
    }

    // net.bridge: a party outside the case that alone joins groups of the case's parties.
    static IEnumerable<Link> Bridges(string kind, Patterns.Pattern p, Patterns.Context c, Net net)
    {
        var min = Param(p, "min", 1);
        foreach (var q in net.Nodes)
        {
            if (c.Actors.Contains(q) || net.Near(q).Count(c.Actors.Contains) < 2)
                continue;
            var groups = Parts(q, net.Near).Where(g => g.Count(c.Actors.Contains) >= min).ToList();
            if (groups.Count < 2)
                continue;
            var facts = groups.Select(g => net.Between(q, net.Near(q).First(g.Contains))[0]).Take(9).ToList();
            var x = groups[0].Where(c.Actors.Contains).Min();
            var y = groups[1].Where(c.Actors.Contains).Min();
            var more = groups.Count > 2 ? $" and {groups.Count - 2} more group{(groups.Count == 3 ? "" : "s")}" : "";
            yield return Make(kind, p, [q], $"{Name(c, q)}, outside the case, alone joins {Name(c, x)} and {Name(c, y)}{more}", facts, groups.Count * c.Graph.Rarity(q), c);
        }
    }

    // net.clique: maximal groups of at least `size` parties all tied to one another.
    static IEnumerable<Link> Cliques(string kind, Patterns.Pattern p, Patterns.Context c, Net net)
    {
        var size = Param(p, "size", 4);
        var limit = Param(p, "max", 200);
        var keep = net.Nodes.Where(v => net.Near(v).Count >= size - 1).ToHashSet();
        List<long> N(long v) => net.Near(v).Where(keep.Contains).ToList();
        var found = new List<List<long>>();
        void Grow(List<long> r, List<long> pool, List<long> done)
        {
            if (found.Count >= limit)
                return;
            if (pool.Count == 0 && done.Count == 0)
            {
                if (r.Count >= size && r.Any(c.Actors.Contains))
                    found.Add(r.Order().ToList());
                return;
            }
            foreach (var v in pool.ToList())
            {
                var near = N(v).ToHashSet();
                Grow([.. r, v], pool.Where(near.Contains).ToList(), done.Where(near.Contains).ToList());
                pool.Remove(v);
                done.Add(v);
            }
        }
        Grow([], net.Nodes.Where(keep.Contains).ToList(), []);
        foreach (var members in found)
        {
            var facts = new List<Fact>();
            for (var i = 0; i < members.Count; i++)
                for (var j = i + 1; j < members.Count; j++)
                    facts.Add(net.Between(members[i], members[j])[0]);
            yield return Make(kind, p, members, $"{members.Count} parties all tied to one another: {string.Join(", ", members.Select(m => Name(c, m)))}", facts.Take(9).ToList(), 0.2 * members.Count, c);
        }
    }

    // net.star-of-shells: one party at the centre of many organizations tied to little else.
    static IEnumerable<Link> Stars(string kind, Patterns.Pattern p, Patterns.Context c, Net net)
    {
        var min = Param(p, "min", 4);
        var thin = Param(p, "thin", 3);
        foreach (var centre in net.Nodes)
        {
            var shells = net.Near(centre).Where(s => c.Kind(s) == "organization" && c.Graph.Degree.GetValueOrDefault(s) <= thin).ToList();
            if (shells.Count < min || !(c.Actors.Contains(centre) || shells.Any(c.Actors.Contains)))
                continue;
            var facts = shells.Select(s => net.Between(centre, s)[0]).Take(9).ToList();
            yield return Make(kind, p, [centre], $"{Name(c, centre)} is at the centre of {shells.Count} organizations tied to little else", facts, Math.Min(1.5, 0.25 * shells.Count), c);
        }
    }

    // net.hub-new: a case party whose facts crowd into its last two years.
    static IEnumerable<Link> Rising(string kind, Patterns.Pattern p, Patterns.Context c, List<long> actors)
    {
        var min = Param(p, "min", 5);
        var ratio = Param(p, "ratio", 3.0);
        foreach (var a in actors)
        {
            var dated = c.Touching(a).Where(f => Connections.When(f.Date) != null).ToList();
            if (dated.Count == 0)
                continue;
            var last = dated.Max(f => Connections.When(f.Date)!.Value.Year);
            var recent = dated.Where(f => Connections.When(f.Date)!.Value.Year >= last - 1).ToList();
            var earlier = dated.Count - recent.Count;
            if (recent.Count < min || earlier < 1 || recent.Count < ratio * earlier)
                continue;
            yield return Make(kind, p, [a], $"{Name(c, a)} has {recent.Count} facts in {last - 1}–{last}, after {earlier} before", recent.Take(9).ToList(), recent.Count / (double)dated.Count, c);
        }
    }

    // net.mirror: two parties that made the same moves in the same order with different others.
    static IEnumerable<Link> Mirrors(string kind, Patterns.Pattern p, Patterns.Context c, List<long> actors, int hub)
    {
        var steps = Param(p, "steps", 3);
        var moves = new Dictionary<long, List<Fact>>();
        for (var i = 0; i < c.Graph.Facts.Count; i++)
        {
            var f = c.Graph.Facts[i];
            if (PartyFact(f) && Connections.When(f.Date) != null)
                (moves.TryGetValue(f.Subject, out var l) ? l : moves[f.Subject] = []).Add(f);
        }
        foreach (var l in moves.Values)
        {
            var at = l.Select((f, i) => (f, i)).ToList();
            at.Sort((x, y) =>
            {
                var (a, b) = (Connections.When(x.f.Date)!.Value, Connections.When(y.f.Date)!.Value);
                return a.Year != b.Year ? a.Year.CompareTo(b.Year) : a.Month != b.Month ? a.Month.CompareTo(b.Month) : a.Day != b.Day ? a.Day.CompareTo(b.Day) : x.i.CompareTo(y.i);
            });
            l.Clear();
            l.AddRange(at.Select(x => x.f));
        }
        string Step(Fact f) => f.Relation + ">" + c.Kind(f.Object);
        string Key(List<Fact> l, int at) => string.Join("|", l.Skip(at).Take(steps).Select(Step));
        var index = new Dictionary<string, List<(long Party, int At)>>();
        foreach (var (party, l) in moves.OrderBy(m => m.Key))
        {
            if (c.Graph.Degree.GetValueOrDefault(party) > hub)
                continue;
            for (var at = 0; at + steps <= l.Count; at++)
                (index.TryGetValue(Key(l, at), out var x) ? x : index[Key(l, at)] = []).Add((party, at));
        }
        var done = new HashSet<(long, long)>();
        foreach (var a in actors)
        {
            if (!moves.TryGetValue(a, out var mine))
                continue;
            for (var at = 0; at + steps <= mine.Count; at++)
            {
                var own = mine.Skip(at).Take(steps).ToList();
                var others = own.Select(f => f.Object).Append(a).ToHashSet();
                foreach (var (q, at2) in index.GetValueOrDefault(Key(mine, at)) ?? [])
                {
                    if (q == a || done.Contains((Math.Min(a, q), Math.Max(a, q))))
                        continue;
                    var theirs = moves[q].Skip(at2).Take(steps).ToList();
                    if (others.Contains(q) || theirs.Any(f => others.Contains(f.Object)))
                        continue;
                    done.Add((Math.Min(a, q), Math.Max(a, q)));
                    var phrases = string.Join(", ", own.Select(f => Facts.Phrase(f.Relation)));
                    yield return Make(kind, p, [a, q], $"{Name(c, a)} and {Name(c, q)} made the same {steps} moves in the same order: {phrases}", [.. own, .. theirs], c.Graph.Rarity(a) + c.Graph.Rarity(q), c);
                }
            }
        }
    }

    // net.structural-hole: two case parties with many contacts in common and no tie of their own.
    static IEnumerable<Link> Holes(string kind, Patterns.Pattern p, Patterns.Context c, Net net, List<long> actors)
    {
        var shared = Param(p, "shared", 3);
        for (var i = 0; i < actors.Count; i++)
            for (var j = i + 1; j < actors.Count; j++)
            {
                var (a, b) = (actors[i], actors[j]);
                if (net.Between(a, b).Count > 0)
                    continue;
                var theirs = net.Near(b).ToHashSet();
                var common = net.Near(a).Where(theirs.Contains).ToList();
                if (common.Count < shared)
                    continue;
                var facts = common.Take(4).SelectMany(m => new[] { net.Between(a, m)[0], net.Between(b, m)[0] }).ToList();
                yield return Make(kind, p, [a, b], $"{Name(c, a)} and {Name(c, b)} share {common.Count} contacts but are not tied to each other", facts, Math.Min(1.5, 0.25 * common.Count), c);
            }
    }

    /// <summary>Groups by label propagation: in rounds, each party takes the label most of its neighbours have (ties: the smallest).</summary>
    static Dictionary<long, long> Labels(Patterns.Context c, Net net, int rounds)
    {
        var key = "labels:" + rounds;
        if (c.Cache.TryGetValue(key, out var had) && had is Dictionary<long, long> known)
            return known;
        var label = net.Nodes.ToDictionary(v => v, v => v);
        for (var round = 0; round < rounds; round++)
        {
            var changed = false;
            foreach (var v in net.Nodes)
            {
                var near = net.Near(v);
                if (near.Count == 0)
                    continue;
                var best = near.GroupBy(n => label[n]).OrderByDescending(g => g.Count()).ThenBy(g => g.Key).First().Key;
                if (best != label[v])
                {
                    label[v] = best;
                    changed = true;
                }
            }
            if (!changed)
                break;
        }
        c.Cache[key] = label;
        return label;
    }

    // net.community: case parties whose ties reach into two or more of the case's groups.
    static IEnumerable<Link> GoBetweens(string kind, Patterns.Pattern p, Patterns.Context c, Net net)
    {
        var min = Param(p, "min", 3);
        var label = Labels(c, net, Param(p, "rounds", 20));
        var sizes = label.Values.GroupBy(l => l).ToDictionary(g => g.Key, g => g.Count());
        foreach (var v in net.Nodes.Where(c.Actors.Contains))
        {
            var reach = net.Near(v).Select(n => label[n]).Where(l => sizes[l] >= min).Distinct().Order().ToList();
            if (reach.Count < 2)
                continue;
            var facts = reach.Select(l => net.Between(v, net.Near(v).First(n => label[n] == l))[0]).Take(9).ToList();
            yield return Make(kind, p, [v], $"{Name(c, v)} moves between {reach.Count} groups in the case", facts, Math.Min(1.5, 0.3 * reach.Count), c);
        }
    }

    // net.homophily-break: the one tie between two groups that otherwise never mix.
    static IEnumerable<Link> Pairings(string kind, Patterns.Pattern p, Patterns.Context c, Net net)
    {
        var min = Param(p, "min", 3);
        var label = Labels(c, net, Param(p, "rounds", 20));
        var sizes = label.Values.GroupBy(l => l).ToDictionary(g => g.Key, g => g.Count());
        var across = new Dictionary<(long, long), int>();
        foreach (var (a, b) in net.Ties.Keys)
            if (label[a] != label[b])
            {
                var k = (Math.Min(label[a], label[b]), Math.Max(label[a], label[b]));
                across[k] = across.GetValueOrDefault(k) + 1;
            }
        foreach (var (a, b) in net.Ties.Keys.Order())
        {
            var (la, lb) = (label[a], label[b]);
            if (la == lb || sizes[la] < min || sizes[lb] < min || across[(Math.Min(la, lb), Math.Max(la, lb))] != 1)
                continue;
            if (!c.Actors.Contains(a) && !c.Actors.Contains(b))
                continue;
            yield return Make(kind, p, [a, b], $"{Name(c, a)} and {Name(c, b)} are tied, though their groups otherwise never mix", net.Between(a, b).Take(9).ToList(), c.Graph.Rarity(a) + c.Graph.Rarity(b), c);
        }
    }

    // net.triangle-closure: two parties tied to a third, and only later to each other.
    static IEnumerable<Link> Introductions(string kind, Patterns.Pattern p, Patterns.Context c, Net net, int hub)
    {
        foreach (var b in net.Nodes)
        {
            if (c.Graph.Degree.GetValueOrDefault(b) > hub)
                continue;
            var near = net.Near(b).Select(x => (x, f: net.Between(b, x).FirstOrDefault(f => Connections.When(f.Date) != null))).Where(t => t.f != null).ToList();
            for (var i = 0; i < near.Count; i++)
                for (var j = i + 1; j < near.Count; j++)
                {
                    var (x, f1) = near[i];
                    var (z, f2) = near[j];
                    var later = net.Between(x, z);
                    if (later.Count == 0 || !later.All(t => Connections.Before(f1!.Date, t.Date) && Connections.Before(f2!.Date, t.Date)))
                        continue;
                    if (!c.Actors.Contains(x) && !c.Actors.Contains(z) && !c.Actors.Contains(b))
                        continue;
                    var f3 = later[0];
                    var facts = new List<Fact> { f1!, f2!, f3 };
                    yield return Make(kind, p, facts.Select(f => f.Id), $"{Name(c, x)} and {Name(c, z)} were both tied to {Name(c, b)} before they were tied to each other ({f3.Date})", facts, 2 * c.Graph.Rarity(b), c);
                }
        }
    }

    static readonly string[] events = ["scrutiny", "harm", "power"];

    // net.ego-change: a case party whose ties after an event are mostly new.
    static IEnumerable<Link> Changes(string kind, Patterns.Pattern p, Patterns.Context c, List<long> actors)
    {
        var min = Param(p, "min", 3);
        var overlap = Param(p, "overlap", 0.2);
        foreach (var a in actors)
        {
            var ties = c.Touching(a).Where(f => PartyFact(f) && Connections.When(f.Date) != null).ToList();
            foreach (var e in ties.Where(f => events.Contains(Facts.Family(f.Relation))))
            {
                var before = ties.Where(f => Connections.Before(f.Date, e.Date)).ToList();
                var after = ties.Where(f => Connections.Before(e.Date, f.Date)).ToList();
                long Other(Fact f) => f.Subject == a ? f.Object : f.Subject;
                var was = before.Select(Other).ToHashSet();
                var now = after.Select(Other).ToHashSet();
                if (was.Count < min || now.Count < min)
                    continue;
                var both = was.Count(now.Contains);
                var share = both / (double)(was.Count + now.Count - both);
                if (share > overlap)
                    continue;
                yield return Make(kind, p, [a], $"{Name(c, a)}'s ties changed after {e.Sentence}: {was.Count} parties before, {now.Count} after, {both} in both",
                    [e, .. before.Take(4), .. after.Take(4)], 1 - share, c);
                break;
            }
        }
    }

    // net.centrality-gap: a case party that is mostly in the records and barely in the reporting.
    static IEnumerable<Link> RecordsOnly(string kind, Patterns.Pattern p, Patterns.Context c, List<long> actors)
    {
        var min = Param(p, "min", 4);
        var share = Param(p, "share", 0.75);
        foreach (var a in actors)
        {
            var facts = c.Touching(a);
            var records = facts.Where(f => f.Status == "record").ToList();
            var reported = facts.Where(f => f.Status != "record").Select(f => f.Source).Distinct().Count();
            if (facts.Count < min || records.Count < share * facts.Count || reported > 1)
                continue;
            yield return Make(kind, p, [a], $"{Name(c, a)} is in {records.Count} record lines but barely in the reporting", records.Take(9).ToList(), Math.Min(1.5, records.Count / 8.0), c);
        }
    }

    // net.coverage-gap: a case party in many sources that say very little about it.
    static IEnumerable<Link> CoverageOnly(string kind, Patterns.Pattern p, Patterns.Context c, List<long> actors)
    {
        var min = Param(p, "min", 5);
        var most = Param(p, "facts", 2);
        foreach (var a in actors)
        {
            var facts = c.Touching(a);
            var sources = facts.Select(f => f.Source).Distinct().Count();
            var said = facts.GroupBy(f => (f.Subject, f.Relation, f.Object, f.Value)).Select(g => g.First()).ToList();
            if (sources < min || said.Count > most)
                continue;
            yield return Make(kind, p, [a], $"{Name(c, a)} is in {sources} sources, which say only {said.Count} thing{(said.Count == 1 ? "" : "s")} about it", said.Take(9).ToList(), Math.Min(1.0, sources / 10.0), c);
        }
    }
}
