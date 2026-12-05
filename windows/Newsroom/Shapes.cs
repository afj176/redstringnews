namespace Newsroom;

/// <summary>
/// Unusual shapes (shared/spec/generate.md 1): small connected groups of facts around a case that no
/// pattern describes, kept when parties like these rarely have ties like these together. Nobody
/// has to think of a shape for it to surface; an editor can name one, which makes it a pattern.
/// </summary>
public static class Shapes
{
    static bool PartyFact(Fact f) => f.Object > 0 && f.Object != f.Subject;

    /// <summary>How a fact looks from one of its parties: its direction, its relation's family and the other party's kind.</summary>
    static string Type(Patterns.Context c, Fact f, long from) =>
        (f.Subject == from ? "out:" : "in:") + Facts.Family(f.Relation) + ":" + c.Kind(f.Subject == from ? f.Object : f.Subject);

    /// <summary>
    /// How often parties of each kind have ties of each type: what is ordinary in this memory. Types
    /// are numbered in ordinal order of their text, so sorting numbers sorts the text.
    /// </summary>
    sealed class Rates
    {
        readonly Patterns.Context c;
        readonly Dictionary<long, Dictionary<int, int>> profile = [];
        readonly List<long>[] withType;
        readonly Dictionary<Fact, (int Out, int In)> types = new(ReferenceEqualityComparer.Instance);
        readonly Dictionary<(string, int), List<long>> having = [];
        readonly Dictionary<(string, int, int), double> shares = [];

        public Rates(Patterns.Context context)
        {
            c = context;
            var text = new Dictionary<Fact, (string Out, string In)>(ReferenceEqualityComparer.Instance);
            var all = new SortedSet<string>(StringComparer.Ordinal);
            foreach (var f in c.Graph.Facts.Where(PartyFact))
            {
                var t = (Type(c, f, f.Subject), Type(c, f, f.Object));
                text[f] = t;
                all.Add(t.Item1);
                all.Add(t.Item2);
            }
            var number = all.Select((t, i) => (t, i)).ToDictionary(x => x.t, x => x.i, StringComparer.Ordinal);
            withType = new List<long>[number.Count];
            for (var i = 0; i < withType.Length; i++)
                withType[i] = [];
            foreach (var f in c.Graph.Facts.Where(PartyFact))
            {
                var (o, i) = (number[text[f].Out], number[text[f].In]);
                types[f] = (o, i);
                foreach (var (x, t) in new[] { (f.Subject, o), (f.Object, i) })
                {
                    var p = profile.TryGetValue(x, out var had) ? had : profile[x] = [];
                    if (!p.ContainsKey(t))
                        withType[t].Add(x);
                    p[t] = p.GetValueOrDefault(t) + 1;
                }
            }
        }

        /// <summary>A fact's type as its subject sees it and as its object sees it.</summary>
        public (int Out, int In) TypesOf(Fact f) => types[f];

        /// <summary>Of parties of this kind with a tie of type <paramref name="a"/>, the share that also have one of type <paramref name="b"/>.</summary>
        public double Share(string kind, int a, int b)
        {
            if (shares.TryGetValue((kind, a, b), out var known))
                return known;
            if (!having.TryGetValue((kind, a), out var with))
                having[(kind, a)] = with = withType[a].Where(x => c.Kind(x) == kind).ToList();
            var n = with.Count(x => profile[x].GetValueOrDefault(b) >= (a == b ? 2 : 1));
            return shares[(kind, a, b)] = (n + 0.5) / (with.Count + 1);
        }
    }

    /// <summary>
    /// How surprising a group of facts is, in bits: for each party two or more of them share, in
    /// ascending id, and each of its ties' types after the first (sorted), the rarity of that type
    /// alongside the first among parties of its kind.
    /// </summary>
    static double Surprise(Patterns.Context c, Rates rates, List<Fact> shape)
    {
        var ends = new List<(long Party, int Type)>(shape.Count * 2);
        foreach (var f in shape)
        {
            var (o, i) = rates.TypesOf(f);
            ends.Add((f.Subject, o));
            ends.Add((f.Object, i));
        }
        ends.Sort();
        var bits = 0.0;
        for (var start = 0; start < ends.Count;)
        {
            var end = start + 1;
            while (end < ends.Count && ends[end].Party == ends[start].Party)
                end++;
            if (end - start >= 2)
            {
                var kind = c.Kind(ends[start].Party);
                for (var i = start + 1; i < end; i++)
                    bits -= Math.Log2(rates.Share(kind, ends[start].Type, ends[i].Type));
            }
            start = end;
        }
        return bits;
    }

    /// <summary>True when the facts form one group through the parties they share.</summary>
    static bool Joined(List<Fact> facts)
    {
        var reached = new HashSet<long> { facts[0].Subject, facts[0].Object };
        var left = facts.Skip(1).ToList();
        for (var grew = true; grew && left.Count > 0;)
        {
            grew = false;
            foreach (var f in left.ToList())
                if (reached.Contains(f.Subject) || reached.Contains(f.Object))
                {
                    reached.Add(f.Subject);
                    reached.Add(f.Object);
                    left.Remove(f);
                    grew = true;
                }
        }
        return left.Count == 0;
    }

    public static IEnumerable<Link> Run(string kind, Patterns.Pattern p, Patterns.Context c)
    {
        int Param(string key, int fallback) => p.Params[key]?.GetValue<int>() ?? fallback;
        var size = Param("size", 4);
        var least = Param("least", 3);
        var hub = Param("hub", 60);
        var max = Param("max", 20000);
        var floor = p.Params["bits"]?.GetValue<double>() ?? 8;
        var gain = p.Params["gain"]?.GetValue<double>() ?? 2;

        // Shapes grow only through the case's parties and their circles, and not through parties
        // tied to everything.
        var region = new HashSet<long>(c.Actors);
        foreach (var a in c.Actors)
            region.UnionWith(c.Circle(a));
        bool Through(long x) => region.Contains(x) && c.Graph.Degree.GetValueOrDefault(x) <= hub;

        var seen = new HashSet<string>();
        var level = new List<List<Fact>>();
        foreach (var f in c.InCase.Where(PartyFact))
            if (seen.Add(f.Id.ToString()))
                level.Add([f]);
        var shapes = new List<List<Fact>>();
        var made = 0;
        for (var n = 2; n <= size && made < max; n++)
        {
            var next = new List<List<Fact>>();
            foreach (var s in level)
            {
                var parties = new List<long>();
                foreach (var f in s)
                    foreach (var x in new[] { f.Subject, f.Object })
                        if (!parties.Contains(x))
                            parties.Add(x);
                foreach (var x in parties.Where(Through))
                    foreach (var f in c.Touching(x).Where(PartyFact))
                    {
                        if (made >= max || s.Any(g => g.Id == f.Id))
                            continue;
                        var grown = s.Append(f).ToList();
                        if (!seen.Add(string.Join("-", grown.Select(g => g.Id).Order())))
                            continue;
                        next.Add(grown);
                        made++;
                    }
            }
            if (n >= least)
                shapes.AddRange(next);
            level = next;
        }

        var rates = new Rates(c);
        var scored = new List<(List<Fact> Facts, double Bits, string Ids)>();
        foreach (var s in shapes)
        {
            // Two sources at least, the same fact never twice, and nothing a pattern already showed.
            if (s.Select(f => f.Source).Distinct().Count() < 2
                || s.Select(f => (f.Subject, f.Relation, f.Object)).Distinct().Count() < s.Count
                || c.Taken.Any(t => s.All(f => t.Contains(f.Id))))
                continue;
            var bits = Math.Round(Surprise(c, rates, s), 6);
            if (bits < floor)
                continue;
            // Every fact must earn its place: a shape is dropped when leaving one fact out keeps it
            // connected and costs less than `gain` bits.
            var padded = s.Count > least && s.Any(f =>
            {
                var rest = s.Where(g => g != f).ToList();
                return Joined(rest) && Math.Round(Surprise(c, rates, rest), 6) > bits - gain;
            });
            if (!padded)
                scored.Add((s.OrderBy(f => f.Id).ToList(), bits, string.Join("-", s.Select(f => f.Id).Order())));
        }
        var kept = new List<List<Fact>>();
        foreach (var (facts, bits, ids) in scored.OrderByDescending(x => x.Bits).ThenBy(x => x.Ids, StringComparer.Ordinal))
        {
            if (kept.Any(k => facts.Count(f => k.Contains(f)) >= facts.Count - 1))
                continue;
            kept.Add(facts);
            var odds = 1L << Math.Min(62, (int)Math.Floor(bits));
            yield return new(
                0,
                0,
                kind,
                $"{kind}:{p.Name}:{ids}",
                "Unusual shape: " + string.Join("; ", facts.Select(f => $"{f.SubjectName} {Facts.Phrase(f.Relation)} {f.ObjectName}")),
                $"No pattern describes this, but parties like these rarely have ties like these together (rarer than 1 in {odds.ToString("N0", System.Globalization.CultureInfo.InvariantCulture)}). Unusual is a reason to look, not a finding.\n"
                    + string.Join("\n", facts.Select(f => Connections.Line(f, c.Titles))),
                facts.Select(f => f.Id).ToArray(),
                Math.Round(Math.Min(1.5, bits / 16), 3),
                "new",
                ""
            );
        }
    }
}
