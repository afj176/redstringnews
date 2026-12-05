using System.Reflection;
using System.Text.Json.Nodes;

namespace Newsroom;

/// <summary>
/// Breakers and scoring (shared/spec/breakers.md): the reasons a connection might not be what it
/// seems, read from shared/breakers, and the strength and confidence every link carries with its
/// lines for and against.
/// </summary>
public static class Breakers
{
    public sealed record Breaker(string Id, string Group, double Weight, bool Veto, string Text, JsonObject Params, Patterns.Rule? Rule = null);

    /// <summary>An editor's ruling on a link, as later links are weighed by it.</summary>
    public sealed record Ruling(string Pattern, string Status, string Reason, long[] Facts, string[] Against);

    public sealed record Source(long Id, string Title, string Url, string Date, bool Confidential);

    /// <summary>What breakers look at beyond the pattern's facts (breakers.md 2).</summary>
    public sealed class Evidence(List<Fact> all, Dictionary<long, Source> sources, Func<long, string> fine, List<Ruling> rulings)
    {
        public List<Fact> All { get; } = all;
        public Dictionary<long, Source> Sources { get; } = sources;
        public Func<long, string> Fine { get; } = fine;
        public List<Ruling> Rulings { get; } = rulings;
        public Dictionary<long, Fact> ById { get; } = all.GroupBy(f => f.Id).ToDictionary(g => g.Key, g => g.First());

        public Dictionary<(long, string, long, string), List<Fact>> Same { get; } =
            all.GroupBy(f => (f.Subject, f.Relation, f.Object, f.Value)).ToDictionary(g => g.Key, g => g.ToList());

        public Source SourceOf(long id) => Sources.GetValueOrDefault(id) ?? new(id, "source " + id, "", "", false);

        Dictionary<long, List<Fact>>? touching;
        Dictionary<long, int>? perSource;

        /// <summary>The facts naming the party as subject or object, in the order of <see cref="All"/>.</summary>
        public List<Fact> Touching(long party)
        {
            if (touching == null)
            {
                touching = [];
                foreach (var f in All)
                {
                    (touching.TryGetValue(f.Subject, out var a) ? a : touching[f.Subject] = []).Add(f);
                    if (f.Object > 0 && f.Object != f.Subject)
                        (touching.TryGetValue(f.Object, out var b) ? b : touching[f.Object] = []).Add(f);
                }
            }
            return touching.GetValueOrDefault(party) ?? [];
        }

        /// <summary>How many facts come from the source.</summary>
        public int FactsFrom(long source)
        {
            if (perSource == null)
            {
                perSource = [];
                foreach (var f in All)
                    perSource[f.Source] = perSource.GetValueOrDefault(f.Source) + 1;
            }
            return perSource.GetValueOrDefault(source);
        }
    }

    public static readonly IReadOnlyList<Breaker> All;
    public static readonly IReadOnlyDictionary<string, string> Reasons;

    static readonly string[] known =
    [
        "id.single-word-name", "id.common-name",
        "time.uncertain", "time.reporting-date", "time.tie-ended", "time.before-tie",
        "src.single-source", "src.not-independent", "src.opinion", "src.satire-or-fiction", "src.aggregator", "src.anonymous-only", "src.quote-weak",
        "fact.alleged", "fact.contradicted", "fact.planned-not-done", "fact.hedged", "fact.rumoured", "fact.amount-mismatch",
        "ruling.dismissed-similar", "ruling.reason",
        "safe.private-individual", "safe.victim", "safe.confidential-source", "safe.protected-traits", "safe.guilt-by-association",
        "norm.base-rate", "net.hub-only", "net.community-internal", "net.size-artifact", "net.random-baseline",
    ];

    static Breakers()
    {
        var all = new List<Breaker>();
        var reasons = new Dictionary<string, string>();
        foreach (var file in Load("index.json")["files"]!.AsArray())
        {
            var group = Load(file!.ToString());
            foreach (var b in Read(group, false))
            {
                if (all.Any(x => x.Id == b.Id))
                    throw new InvalidDataException("Breaker listed twice: " + b.Id);
                all.Add(b);
            }
            foreach (var r in group["reasons"]?.AsArray() ?? [])
                reasons[r!["key"]!.ToString()] = r["text"]!.ToString();
        }
        All = all;
        Reasons = reasons;
    }

    /// <summary>
    /// A file's breakers (breakers.md 1). With <paramref name="rulesOnly"/> (a domain pack, packs.md 2)
    /// every breaker must be a rule: a pack never names code.
    /// </summary>
    public static List<Breaker> Read(JsonNode group, bool rulesOnly)
    {
        var list = new List<Breaker>();
        foreach (var b in group["breakers"]!.AsArray())
        {
            var o = b!.AsObject();
            var extra = new JsonObject();
            foreach (var (k, v) in o)
                if (k is not ("id" or "weight" or "veto" or "text"))
                    extra[k] = v?.DeepClone();
            var id = o["id"]!.ToString();
            var rule = o["each"] != null ? Patterns.ReadRule(o) : null;
            if (rule == null && (rulesOnly || !known.Contains(id)))
                throw new InvalidDataException("Unknown breaker " + id);
            list.Add(new(id, group["group"]!.ToString(), o["weight"]?.GetValue<double>() ?? 0, o["veto"]?.GetValue<bool>() ?? false, o["text"]!.ToString(), extra, rule));
        }
        return list;
    }

    static JsonNode Load(string file)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("breakers." + file)
            ?? throw new InvalidOperationException("Missing breaker file " + file);
        return JsonNode.Parse(stream)!;
    }

    static string[] List(Breaker b, string key) => b.Params[key]?.AsArray().Select(x => x!.ToString()).ToArray() ?? [];

    static readonly HashSet<string> circleTies = ["works_for", "leads", "member_of", "owns", "part_of", "founded"];

    /// <summary>A URL's host, lower case, without a leading <c>www.</c>.</summary>
    public static string Domain(string url)
    {
        var u = url.ToLowerInvariant();
        var at = u.IndexOf("://", StringComparison.Ordinal);
        if (at >= 0)
            u = u[(at + 3)..];
        var end = u.IndexOfAny(['/', '?', '#', ':']);
        if (end >= 0)
            u = u[..end];
        return u.StartsWith("www.", StringComparison.Ordinal) ? u[4..] : u;
    }

    static bool InDomains(string domain, string[] list) => domain != "" && list.Any(d => domain == d || domain.EndsWith("." + d, StringComparison.Ordinal));

    static bool ContainsAny(string text, string[] markers)
    {
        var t = text.ToLowerInvariant();
        return markers.Any(m => t.Contains(m, StringComparison.Ordinal));
    }

    /// <summary>The link's parties: subjects and party objects of its facts, first seen first.</summary>
    static List<(long Id, string Name, string Kind)> Parties(List<Fact> facts)
    {
        var seen = new List<(long, string, string)>();
        foreach (var f in facts)
        {
            if (!seen.Any(p => p.Item1 == f.Subject))
                seen.Add((f.Subject, f.SubjectName, f.SubjectKind));
            if (f.Object > 0 && !seen.Any(p => p.Item1 == f.Object))
                seen.Add((f.Object, f.ObjectName, f.ObjectKind));
        }
        return seen;
    }

    static HashSet<long> PartiesOf(IEnumerable<long> factIds, Evidence e)
    {
        var set = new HashSet<long>();
        foreach (var id in factIds)
            if (e.ById.TryGetValue(id, out var f))
            {
                set.Add(f.Subject);
                if (f.Object > 0)
                    set.Add(f.Object);
            }
        return set;
    }

    static string Fill(string text, params (string Key, string Value)[] values)
    {
        foreach (var (k, v) in values)
            text = text.Replace("{" + k + "}", v);
        return text;
    }

    /// <summary>The latest of the facts' dates: replaced only by one certainly later.</summary>
    static string Latest(List<Fact> facts)
    {
        var latest = "";
        foreach (var f in facts.Where(f => f.Date.Length >= 4))
            if (latest == "" || Connections.Before(latest, f.Date))
                latest = f.Date;
        return latest;
    }

    /// <summary>The lines one breaker writes for a link; none when it does not fire.</summary>
    public static List<string> Lines(Breaker b, Link link, List<Fact> facts, Patterns.Context c, Evidence e)
    {
        var parties = Parties(facts);
        if (b.Rule != null)
            return Patterns.RuleLines(b.Rule, b.Text, link, facts, parties.Select(p => p.Id).ToList(), c);
        var lines = new List<string>();
        var sourceIds = facts.Select(f => f.Source).Distinct().ToList();
        double Num(string key, double fallback) => b.Params[key]?.GetValue<double>() ?? fallback;
        switch (b.Id)
        {
            case "norm.base-rate":
            {
                var first = facts[0];
                var kind = first.SubjectKind;
                var total = c.Subjects(kind, "");
                var users = c.Subjects(kind, first.Relation);
                if (users >= Num("min", 5) && users >= Num("share", 0.3) * total)
                    lines.Add(Fill(b.Text, ("count", users.ToString()), ("total", total.ToString()), ("party", first.SubjectName), ("phrase", Facts.Phrase(first.Relation))));
                break;
            }
            case "net.hub-only":
                if (link.Kind == "chain" && parties.Count >= 3 && parties.Skip(1).SkipLast(1).All(p => c.Graph.Degree.GetValueOrDefault(p.Id) >= Num("degree", 25)))
                    lines.Add(Fill(b.Text, ("parties", string.Join(" and ", parties.Skip(1).SkipLast(1).Select(p => p.Name)))));
                break;
            case "net.community-internal":
                if (link.Kind == "chain" && parties.Count >= 3)
                {
                    var inLink = parties.Select(p => p.Id).ToHashSet();
                    var shared = c.Circle(parties[0].Id).Intersect(c.Circle(parties[^1].Id)).Count(id => !inLink.Contains(id));
                    if (shared >= Num("shared", 3))
                        lines.Add(Fill(b.Text, ("parties", parties[0].Name + " and " + parties[^1].Name), ("count", shared.ToString())));
                }
                break;
            case "net.size-artifact":
                if (sourceIds.Count == 1)
                {
                    var count = e.FactsFrom(sourceIds[0]);
                    if (count >= Num("facts", 25))
                        lines.Add(Fill(b.Text, ("source", e.SourceOf(sourceIds[0]).Title), ("count", count.ToString())));
                }
                break;
            case "net.random-baseline":
                if (link.Kind == "chain" && parties.Count >= 2)
                {
                    var start = parties[0].Id;
                    var near = c.Graph.Around(start).Select(f => f.Subject == start ? f.Object : f.Subject).Where(id => id > 0).ToHashSet();
                    var reach = near.SelectMany(n => c.Graph.Around(n).Select(f => f.Subject == n ? f.Object : f.Subject)).Where(id => id > 0).Concat(near).ToHashSet();
                    reach.Remove(start);
                    var total = c.Graph.Names.Count - 1;
                    if (total >= Num("min", 20) && reach.Count >= Num("share", 0.5) * total)
                        lines.Add(Fill(b.Text, ("party", parties[0].Name), ("count", reach.Count.ToString()), ("total", total.ToString())));
                }
                break;
            case "id.single-word-name":
                foreach (var p in parties.Where(p => p.Kind == "person" && Ontology.Norm(p.Name).Split(' ').Length == 1))
                    lines.Add(Fill(b.Text, ("party", p.Name)));
                break;
            case "id.common-name":
                var surnames = List(b, "surnames");
                foreach (var p in parties.Where(p => p.Kind == "person"))
                {
                    var words = Ontology.Norm(p.Name).Split(' ');
                    if (words.Length is 2 or 3 && surnames.Contains(words[^1]))
                        lines.Add(Fill(b.Text, ("party", p.Name)));
                }
                break;
            case "time.uncertain":
                if (link.Kind == "timing")
                    foreach (var f in facts.Where(f => f.Date.Length == 4))
                        lines.Add(Fill(b.Text, ("fact", f.Sentence), ("date", f.Date)));
                break;
            case "time.reporting-date":
                foreach (var f in facts.Where(f => f.Date.Length == 10 && e.SourceOf(f.Source).Date == f.Date))
                    lines.Add(Fill(b.Text, ("fact", f.Sentence), ("date", f.Date)));
                break;
            case "time.tie-ended":
            case "time.before-tie":
                var latest = Latest(facts);
                if (latest == "")
                    break;
                var own = facts.Select(f => f.Id).ToHashSet();
                for (int i = 0; i < parties.Count; i++)
                    for (int j = i + 1; j < parties.Count; j++)
                    {
                        var (a, z) = (parties[i].Id, parties[j].Id);
                        var ties = e.Touching(a).Where(f => !own.Contains(f.Id) && f.Modality != "not" && circleTies.Contains(f.Relation)
                            && ((f.Subject == a && f.Object == z) || (f.Subject == z && f.Object == a))).ToList();
                        if (ties.Count == 0)
                            continue;
                        if (b.Id == "time.tie-ended" && ties.All(t => t.Until != "" && Connections.Before(t.Until, latest)))
                            lines.Add(Fill(b.Text, ("date", ties[0].Until), ("fact", ties[0].Sentence)));
                        if (b.Id == "time.before-tie" && ties.All(t => t.Date != "" && Connections.Before(latest, t.Date)))
                            lines.Add(Fill(b.Text, ("date", ties[0].Date), ("fact", ties[0].Sentence)));
                    }
                break;
            case "src.single-source":
                if (facts.Count >= 2 && sourceIds.Count == 1)
                    lines.Add(Fill(b.Text, ("source", e.SourceOf(sourceIds[0]).Title)));
                break;
            case "src.not-independent":
                var domains = sourceIds.Select(id => Domain(e.SourceOf(id).Url)).ToList();
                if (sourceIds.Count >= 2 && domains[0] != "" && domains.All(d => d == domains[0]))
                    lines.Add(Fill(b.Text, ("count", sourceIds.Count.ToString()), ("domain", domains[0])));
                break;
            case "src.opinion":
                foreach (var s in sourceIds.Select(e.SourceOf))
                    if (ContainsAny(s.Url, List(b, "paths")) || ContainsAny(s.Title, List(b, "titles")))
                        lines.Add(Fill(b.Text, ("source", s.Title)));
                break;
            case "src.satire-or-fiction":
                foreach (var s in sourceIds.Select(e.SourceOf))
                    if (InDomains(Domain(s.Url), List(b, "domains")) || ContainsAny(s.Title, ["satire"]))
                        lines.Add(Fill(b.Text, ("source", s.Title)));
                break;
            case "src.aggregator":
                foreach (var s in sourceIds.Select(e.SourceOf))
                    if (InDomains(Domain(s.Url), List(b, "domains")))
                        lines.Add(Fill(b.Text, ("source", s.Title), ("domain", Domain(s.Url))));
                break;
            case "src.anonymous-only":
                foreach (var f in facts.Where(f => ContainsAny(f.Quote, List(b, "markers"))))
                    lines.Add(Fill(b.Text, ("fact", f.Sentence)));
                break;
            case "src.quote-weak":
                foreach (var f in facts)
                {
                    var quote = Ontology.Norm(f.Quote).Split(' ').ToHashSet();
                    foreach (var (name, has) in new[] { (f.SubjectName, true), (f.ObjectName, f.Object > 0) })
                    {
                        var words = Ontology.Norm(name).Split(' ').Where(w => w.Length >= 3).ToList();
                        if (has && words.Count > 0 && !words.Any(quote.Contains))
                            lines.Add(Fill(b.Text, ("fact", f.Sentence), ("party", name)));
                    }
                }
                break;
            case "fact.alleged":
            case "fact.planned-not-done":
                var modality = b.Id == "fact.alleged" ? "alleged" : "planned";
                foreach (var f in facts.Where(f => f.Modality == modality))
                    lines.Add(Fill(b.Text, ("fact", f.Sentence)));
                break;
            case "fact.contradicted":
                foreach (var f in facts)
                {
                    if (f.Modality == "disputed")
                    {
                        lines.Add(Fill(b.Text, ("fact", f.Sentence)));
                        continue;
                    }
                    var not = e.Same.GetValueOrDefault((f.Subject, f.Relation, f.Object, f.Value))?.FirstOrDefault(o => o.Source != f.Source && o.Modality == "not");
                    if (not != null)
                        lines.Add(Fill(b.Params["text-other"]!.ToString(), ("source", e.SourceOf(not.Source).Title), ("fact", f.Sentence)));
                }
                break;
            case "fact.hedged":
                foreach (var f in facts.Where(f => f.Modality == "reported" || (f.Modality == "stated" && ContainsAny(f.Quote, List(b, "markers")))))
                    lines.Add(Fill(b.Text, ("fact", f.Sentence)));
                break;
            case "fact.rumoured":
                foreach (var f in facts.Where(f => ContainsAny(f.Quote, List(b, "markers"))))
                    lines.Add(Fill(b.Text, ("fact", f.Sentence)));
                break;
            case "fact.amount-mismatch":
                foreach (var f in facts)
                {
                    var amounts = (e.Same.GetValueOrDefault((f.Subject, f.Relation, f.Object, f.Value)) ?? [])
                        .Where(o => o.Modality != "not" && o.Amount != "")
                        .Select(o => o.Amount)
                        .Distinct()
                        .ToList();
                    if (amounts.Count >= 2)
                        lines.Add(Fill(b.Text, ("fact", f.Sentence), ("amounts", string.Join(", ", amounts))));
                }
                break;
            case "ruling.dismissed-similar":
                if (link.Pattern == "")
                    break;
                var needed = b.Params["count"]?.GetValue<int>() ?? 2;
                var similar = e.Rulings.Where(r => r.Status == "dismissed" && r.Pattern == link.Pattern).Select(r => PartiesOf(r.Facts, e)).ToList();
                foreach (var p in parties)
                {
                    var n = similar.Count(s => s.Contains(p.Id));
                    if (n >= needed)
                        lines.Add(Fill(b.Text, ("count", n.ToString()), ("party", p.Name)));
                }
                break;
            case "ruling.reason":
                foreach (var r in e.Rulings.Where(r => r.Status == "dismissed" && Reasons.ContainsKey(r.Reason)))
                {
                    var theirs = PartiesOf(r.Facts, e);
                    var shared = parties.Where(p => theirs.Contains(p.Id)).Select(p => p.Name).ToList();
                    if (shared.Count >= 2)
                        lines.Add(Fill(b.Text, ("parties", string.Join(" and ", shared)), ("reason", Reasons[r.Reason])));
                }
                break;
            case "safe.private-individual":
                foreach (var p in parties.Where(p => e.Fine(p.Id) == "person/private individual"))
                    lines.Add(Fill(b.Text, ("party", p.Name)));
                break;
            case "safe.victim":
                foreach (var f in facts.Where(f => Facts.Family(f.Relation) == "harm" && List(b, "kinds").Contains(e.Fine(f.Subject))))
                    lines.Add(Fill(b.Text, ("party", f.SubjectName)));
                break;
            case "safe.confidential-source":
                foreach (var f in facts.Where(f => e.SourceOf(f.Source).Confidential && !c.CaseSources.Contains(f.Source)))
                    lines.Add(Fill(b.Text, ("fact", f.Sentence)));
                break;
            case "safe.protected-traits":
                var kinds = List(b, "kinds");
                bool Protected(long id) => id > 0 && kinds.Contains(e.Fine(id));
                if (facts.Count >= 2 && facts.All(f => Protected(f.Subject) || Protected(f.Object)))
                    lines.Add(Fill(b.Text, ("party", parties.First(p => Protected(p.Id)).Name)));
                break;
            case "safe.guilt-by-association":
                var branches = List(b, "branches");
                if (facts.Count > 0 && facts.All(f => branches.Any(br => Ontology.Under(f.Relation, br))))
                    lines.Add(b.Text);
                break;
        }
        return lines;
    }

    /// <summary>
    /// Weighs links (breakers.md 4): strength, confidence, lines for and against. Links a breaker
    /// vetoes, or with confidence under 0.25, are left out.
    /// </summary>
    public static List<Link> Judge(IEnumerable<Link> links, Patterns.Context c, Evidence e)
    {
        var kept = new List<Link>();
        foreach (var link in links)
            if (Weigh(link, c, e) is { Veto: false } w && w.Link.Confidence >= 0.25)
                kept.Add(w.Link);
        return kept;
    }

    /// <summary>
    /// One link weighed (breakers.md 4): the link with its strength, confidence and lines for and
    /// against, and whether a breaker vetoed it; null when none of its facts is known.
    /// </summary>
    public static (Link Link, bool Veto)? Weigh(Link link, Patterns.Context c, Evidence e)
    {
        {
            var facts = link.Facts.Select(id => e.ById.GetValueOrDefault(id)).OfType<Fact>().ToList();
            if (facts.Count == 0)
                return null;
            var support = new List<string>();
            var against = new List<string>();
            var weakest = double.MaxValue;
            foreach (var f in facts)
            {
                var s = f.Status switch { "record" => 2.0, "accepted" => 1.5, _ => 0.5 };
                var others = (e.Same.GetValueOrDefault((f.Subject, f.Relation, f.Object, f.Value)) ?? [])
                    .Where(o => o.Source != f.Source && o.Modality != "not")
                    .Select(o => o.Source)
                    .Distinct()
                    .Count();
                if (others > 0)
                {
                    s += 0.5;
                    support.Add($"{f.Sentence}: also in {others} other source{(others == 1 ? "" : "s")}");
                }
                weakest = Math.Min(weakest, s);
            }
            var sources = facts.Select(f => f.Source).Distinct().Count();
            var x = weakest + Math.Min(0.75, 0.25 * (sources - 1));
            if (sources >= 2)
                support.Add($"{sources} independent sources");
            int accepted = 0, dismissed = 0;
            if (link.Pattern != "")
                foreach (var r in e.Rulings.Where(r => r.Pattern == link.Pattern))
                    if (r.Status == "accepted")
                        accepted++;
                    else
                        dismissed++;
            string? record = null;
            if (accepted + dismissed > 0)
            {
                var adjust = 0.5 * Math.Log((1.0 + accepted) / (1.0 + dismissed));
                x += adjust;
                if (adjust > 0)
                    support.Add($"Editors accepted {accepted} of {accepted + dismissed} links like this");
                else if (adjust < 0)
                    record = $"ruling.record\tEditors dismissed {dismissed} of {accepted + dismissed} links like this";
            }
            var veto = false;
            foreach (var b in c.BreakerSet)
            {
                var lines = Lines(b, link, facts, c, e);
                if (lines.Count == 0)
                    continue;
                foreach (var l in lines)
                    against.Add(b.Id + "\t" + l);
                if (b.Veto)
                {
                    veto = true;
                    continue;
                }
                var right = e.Rulings.Count(r => r.Status == "dismissed" && r.Against.Contains(b.Id));
                var wrong = e.Rulings.Count(r => r.Status == "accepted" && r.Against.Contains(b.Id));
                var factor = Math.Clamp((1.0 + right) / (1.0 + wrong), 0.5, 2);
                var weight = b.Weight;
                if (b.Id == "ruling.reason" && e.Rulings.Any(r => r.Status == "dismissed" && List(b, "stronger").Contains(r.Reason)
                        && Parties(facts).Count(p => PartiesOf(r.Facts, e).Contains(p.Id)) >= 2))
                    weight *= 2;
                x -= weight * factor;
            }
            if (record != null)
                against.Add(record);
            var confidence = Math.Round(1 / (1 + Math.Exp(-x)), 3);
            return (link with
            {
                Strength = Math.Round(Math.Min(1, link.Score), 3),
                Confidence = confidence,
                Score = Math.Round(link.Score * confidence, 3),
                Support = string.Join("\n", support),
                Against = string.Join("\n", against),
            }, veto);
        }
    }
}
