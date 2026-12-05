using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// From connections to stories (stories.md): a case's links that share parties and fit in time
/// are grouped into hypotheses. Each says what it rests on, what argues against it (the innocent
/// account and any rival), what would settle it, and what a sceptic doubts.
/// </summary>
public static class Stories
{
    public sealed record Member(long Party, string Name, string Kind, int Links);

    public sealed record Step(long Link, string Question, string Tool, string Argument);

    public sealed record Row(long Fact, string Guilty, string Innocent, string Rival);

    public sealed record Hypothesis(
        string Key,
        string Account,
        double Score,
        List<Member> Cast,
        List<Link> Links,
        List<Fact> Timeline,
        long[] Money,
        long[] Motive,
        long[] Means,
        long[] Opportunity,
        List<string> Innocent,
        List<string> Rival,
        List<Row> Matrix,
        List<Step> Settle
    );

    /// <summary>Links further apart than this many years do not belong to one account.</summary>
    public const int Years = 5;

    /// <summary>At most this many hypotheses for a case, and this many steps for each.</summary>
    public const int Most = 5;

    public const int Steps = 6;

    static readonly JsonNode settle;
    static readonly JsonNode schema;

    static Stories()
    {
        settle = JsonNode.Parse(Resource("stories.settle.json"))!;
        schema = JsonNode.Parse(Resource("prompts.sceptic-schema.json"))!;
    }

    static string Resource(string name)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(name)
            ?? throw new InvalidOperationException("Missing " + name);
        return new StreamReader(stream).ReadToEnd();
    }

    static readonly string[] innocentGroups = ["alt.", "norm."];

    static IEnumerable<long> Parties(Fact f) => f.Object > 0 ? [f.Subject, f.Object] : [f.Subject];

    static int? Year(Fact f) => Connections.When(f.Date)?.Year;

    /// <summary>
    /// The case's hypotheses (stories.md 2): links joined when they share a party and fit in time,
    /// groups of at least two links, best first.
    /// </summary>
    public static List<Hypothesis> Build(IReadOnlyList<Link> links, IReadOnlyDictionary<long, Fact> facts, Patterns.Context c)
    {
        var usable = links.Select(l => (Link: l, Facts: l.Facts.Where(facts.ContainsKey).Select(id => facts[id]).ToList()))
            .Where(x => x.Facts.Count > 0).ToList();
        var n = usable.Count;
        var parent = Enumerable.Range(0, n).ToArray();
        int Root(int i) => parent[i] == i ? i : parent[i] = Root(parent[i]);
        var parties = usable.Select(x => x.Facts.SelectMany(Parties).ToHashSet()).ToList();
        var years = usable.Select(x => x.Facts.Select(Year).OfType<int>().ToList()).ToList();
        for (var i = 0; i < n; i++)
            for (var j = i + 1; j < n; j++)
            {
                if (!parties[i].Overlaps(parties[j]))
                    continue;
                if (years[i].Count > 0 && years[j].Count > 0
                    && Math.Max(years[i].Min(), years[j].Min()) - Math.Min(years[i].Max(), years[j].Max()) > Years)
                    continue;
                var (a, b) = (Root(i), Root(j));
                if (a != b)
                    parent[Math.Max(a, b)] = Math.Min(a, b);
            }
        var groups = new List<List<int>>();
        var at = new Dictionary<int, List<int>>();
        for (var i = 0; i < n; i++)
        {
            var r = Root(i);
            if (!at.TryGetValue(r, out var g))
                groups.Add(at[r] = g = []);
            g.Add(i);
        }
        // A group needs two links and two parties; of hypotheses with the same key, the best is kept.
        var built = groups.Where(g => g.Count >= 2 && g.SelectMany(i => parties[i]).Distinct().Count() >= 2)
            .Select(g => Make(g.Select(i => usable[i]).ToList(), c)).ToList();
        return built.OrderByDescending(h => h.Score).ThenBy(h => h.Key, StringComparer.Ordinal).DistinctBy(h => h.Key).Take(Most).ToList();
    }

    static Hypothesis Make(List<(Link Link, List<Fact> Facts)> group, Patterns.Context c)
    {
        var names = c.Graph.Names;
        // The cast: each party with how many links it is in, most first, then first appearance.
        var order = new List<long>();
        var count = new Dictionary<long, int>();
        foreach (var (_, fs) in group)
            foreach (var p in fs.SelectMany(Parties).Distinct())
            {
                if (!count.ContainsKey(p))
                    order.Add(p);
                count[p] = count.GetValueOrDefault(p) + 1;
            }
        var cast = order.Select((p, i) => (p, i)).OrderByDescending(x => count[x.p]).ThenBy(x => x.i)
            .Select(x => new Member(x.p, names.GetValueOrDefault(x.p, ""), c.Kind(x.p), count[x.p])).ToList();
        var key = "h:" + string.Join(",", cast.Take(2).Select(m => m.Party).Order());
        // The timeline: every fact once, dated ones by date, then the undated, each by id.
        var all = group.SelectMany(x => x.Facts).DistinctBy(f => f.Id).ToList();
        var timeline = all.Where(f => Connections.When(f.Date) != null)
            .OrderBy(f => Connections.When(f.Date)!.Value.Year).ThenBy(f => Connections.When(f.Date)!.Value.Month).ThenBy(f => Connections.When(f.Date)!.Value.Day).ThenBy(f => f.Id)
            .Concat(all.Where(f => Connections.When(f.Date) == null).OrderBy(f => f.Id)).ToList();
        long[] Of(params string[] families) => timeline.Where(f => families.Contains(Ontology.Top(f.Relation))).Select(f => f.Id).ToArray();
        var score = Math.Round(group.Sum(x => x.Link.Score), 3);
        var ys = timeline.Select(Year).OfType<int>().ToList();
        var span = ys.Count == 0 ? "undated" : ys.Min() == ys.Max() ? $"{ys.Min()}" : $"{ys.Min()}–{ys.Max()}";
        var strongest = group.Select(x => x.Link).OrderByDescending(l => l.Score).ThenBy(l => l.Signature, StringComparer.Ordinal).First();
        var account = $"{cast[0].Name} and {cast[1].Name}: {group.Count} connections, {span}. Strongest: {strongest.Title}";

        // The innocent account: what the breakers that look for innocent explanations said.
        var innocent = new List<string>();
        var explained = new HashSet<long>();
        foreach (var (link, fs) in group)
            foreach (var line in link.Against.Split('\n', StringSplitOptions.RemoveEmptyEntries))
            {
                var tab = line.IndexOf('\t');
                if (tab < 0 || !innocentGroups.Any(g => line.StartsWith(g, StringComparison.Ordinal)))
                    continue;
                var text = line[(tab + 1)..];
                if (!innocent.Contains(text))
                    innocent.Add(text);
                explained.UnionWith(fs.Select(f => f.Id));
            }

        // The rival: others the same party favoured about the same time.
        var castIds = cast.Select(m => m.Party).ToHashSet();
        var rivalFacts = new HashSet<long>();
        var rival = new List<string>();
        foreach (var f in timeline.Where(f => f.Object > 0 && Ontology.Top(f.Relation) == "favor"))
        {
            var others = c.Graph.Around(f.Subject)
                .Where(g => g.Subject == f.Subject && g.Object > 0 && !castIds.Contains(g.Object) && Ontology.Top(g.Relation) == "favor"
                    && (Year(f) is not { } a || Year(g) is not { } b || Math.Abs(a - b) <= 2))
                .Select(g => names.GetValueOrDefault(g.Object, "")).Distinct().Order(StringComparer.Ordinal).ToList();
            if (others.Count == 0)
                continue;
            rivalFacts.Add(f.Id);
            var line = $"{f.SubjectName} also favoured {string.Join(", ", others.Take(3))}{(others.Count > 3 ? $" and {others.Count - 3} more" : "")}: someone else may have gained.";
            if (!rival.Contains(line))
                rival.Add(line);
        }

        // Analysis of competing hypotheses: each fact for, against or neutral in each account.
        var matrix = timeline.Select(f => new Row(
            f.Id,
            "for",
            explained.Contains(f.Id) ? "for" : f.Status is "record" or "accepted" ? "against" : "neutral",
            rivalFacts.Contains(f.Id) ? "for" : "neutral")).ToList();

        var steps = new List<Step>();
        var seen = new HashSet<string>();
        foreach (var (link, fs) in group.OrderByDescending(x => x.Link.Score).ThenBy(x => x.Link.Signature, StringComparer.Ordinal))
            foreach (var s in Settle(link, fs))
                if (steps.Count < Steps && seen.Add(s.Tool + "\n" + Desk.FollowUpArgument(s.Tool, s.Argument).ToLowerInvariant()))
                    steps.Add(s);

        return new(key, account, score, cast, group.Select(x => x.Link).ToList(), timeline, Of("money"), Of("favor", "politics"),
            Of("office", "governance", "regulation"), Of("kinship", "social", "employment", "membership", "ownership", "contact"), innocent, rival, matrix, steps);
    }

    static readonly Regex slot = new(@"\{f(\d+)\.(subject|phrase|target|year)\}");

    static string Fill(string template, List<Fact> facts) =>
        Regex.Replace(
            slot.Replace(template, m =>
            {
                var i = int.Parse(m.Groups[1].Value) - 1;
                if (i < 0 || i >= facts.Count)
                    return "";
                var f = facts[i];
                return m.Groups[2].Value switch
                {
                    "subject" => f.SubjectName,
                    "phrase" => Facts.Phrase(f.Relation),
                    "target" => f.Target,
                    _ => Year(f) is { } y ? y.ToString() : "",
                };
            }),
            @"\s+", " ").Trim();

    static IEnumerable<Step> FromTemplates(JsonNode? list, long link, List<Fact> facts)
    {
        foreach (var t in list as JsonArray ?? [])
            yield return new(link, Fill(t!["ask"]!.ToString(), facts), t["tool"]!.ToString(), Fill(t["argument"]!.ToString(), facts));
    }

    /// <summary>The steps that would settle a link (stories.md 5): its pattern's, then each fact's family's.</summary>
    public static List<Step> Settle(Link link, List<Fact> facts)
    {
        var steps = FromTemplates(settle["patterns"]?[link.Pattern], link.Id, facts).ToList();
        foreach (var f in facts)
        {
            var family = settle["families"]?[Ontology.Top(f.Relation)];
            steps.AddRange(FromTemplates(family ?? settle["default"], link.Id, [f]));
        }
        return steps;
    }

    /// <summary>A hypothesis for the drafting desk (stories.md 7): its account, cited facts and what argues against it.</summary>
    public static string Brief(Hypothesis h, IReadOnlyDictionary<long, string> titles)
    {
        var lines = new List<string> { "Account: " + h.Account, "Facts:" };
        lines.AddRange(h.Timeline.Select(f => $"- {f.Sentence} [{titles.GetValueOrDefault(f.Source, "source " + f.Source)}]"));
        lines.Add("Against:");
        lines.AddRange(h.Innocent.Concat(h.Rival).Select(s => "- " + s));
        if (h.Innocent.Count + h.Rival.Count == 0)
            lines.Add("- Nothing on record argues against it yet; say what is not known.");
        return string.Join("\n", lines);
    }

    public sealed record Doubt(string Text, string Question, string Tool, string Argument);

    static string Clean(string? s, int most)
    {
        var t = Regex.Replace(s ?? "", @"\s+", " ").Trim();
        return t.Length > most ? t[..most].TrimEnd() : t;
    }

    static string Text(JsonNode? n, string key) => (n as JsonObject)?[key] is JsonValue v && v.TryGetValue<string>(out var s) ? s : "";

    /// <summary>The sceptic's doubts (stories.md 4): at most 5, each with a question to settle it.</summary>
    public static List<Doubt> Doubts(string answer)
    {
        JsonNode? root;
        try
        {
            root = JsonNode.Parse(answer);
        }
        catch (JsonException)
        {
            return [];
        }
        var doubts = new List<Doubt>();
        foreach (var n in (root as JsonObject)?["Doubts"] as JsonArray ?? [])
        {
            var text = Clean(Text(n, "Doubt"), 200);
            var question = Clean(Text(n, "Question"), 200);
            if (text == "" || question == "" || doubts.Any(d => d.Text == text))
                continue;
            var tool = Clean(Text(n, "Tool"), 20).ToLowerInvariant();
            doubts.Add(new(text, question, Lenses.Tools.Contains(tool) ? tool : "web", Clean(Text(n, "Argument"), 120)));
            if (doubts.Count == 5)
                break;
        }
        return doubts;
    }

    /// <summary>Asks the sceptic what would make a hypothesis wrong (stories.md 4).</summary>
    public static async Task<List<Doubt>> Ask(Models models, Hypothesis h, CancellationToken ct)
    {
        var facts = string.Join("\n", h.Timeline.Select(f => "- " + f.Sentence));
        var against = string.Join("\n", h.Innocent.Concat(h.Rival).Select(s => "- " + s));
        var answer = await models.Chat(
            Resource("prompts.sceptic-system.txt"),
            Resource("prompts.sceptic-ask.txt").Replace("{{account}}", h.Account).Replace("{{facts}}", facts).Replace("{{against}}", against == "" ? "- (none on record)" : against),
            ct,
            schema,
            1500
        );
        return Doubts(answer);
    }
}

public sealed partial class Desk
{
    /// <summary>A case's hypotheses (stories.md 2), from its links that are not dismissed.</summary>
    public List<Stories.Hypothesis> Hypotheses(long caseId)
    {
        var links = Links(caseId);
        var facts = FactsByIds(links.SelectMany(l => l.Facts).Distinct().ToList()).ToDictionary(f => f.Id);
        var context = Connections.Context(Connections.Usable(this), CaseSources(caseId).ToHashSet(), [], [], [], this);
        var fine = new Dictionary<long, string>();
        context.Fine = id => fine.TryGetValue(id, out var k) ? k : fine[id] = Fine(id);
        return Stories.Build(links, facts, context);
    }

    /// <summary>Adds a hypothesis's settle steps as follow-ups, each with its link (stories.md 5). Returns how many were added.</summary>
    public int AddSettle(long caseId, string key)
    {
        if (Hypotheses(caseId).FirstOrDefault(h => h.Key == key) is not { } h)
            return 0;
        var before = FollowUps(caseId).Count;
        foreach (var s in h.Settle)
            AddFollowUp(caseId, s.Link, s.Question, s.Tool, s.Argument);
        return FollowUps(caseId).Count - before;
    }

    /// <summary>Keeps the sceptic's doubts about a hypothesis as follow-ups with no link, once per hypothesis (stories.md 4).</summary>
    public int AddDoubts(long caseId, string key, IEnumerable<Stories.Doubt> doubts)
    {
        var before = FollowUps(caseId).Count;
        foreach (var d in doubts)
            AddFollowUp(caseId, 0, d.Question, d.Tool, d.Argument);
        Exec("INSERT INTO hypotheses(case_id,key,doubted) VALUES($p0,$p1,1) ON CONFLICT(case_id,key) DO UPDATE SET doubted=1", caseId, key);
        return FollowUps(caseId).Count - before;
    }

    /// <summary>Whether the sceptic has been asked about a hypothesis.</summary>
    public bool Doubted(long caseId, string key) =>
        Read("SELECT 1 FROM hypotheses WHERE case_id=$p0 AND key=$p1 AND doubted=1", r => 1, caseId, key).Count > 0;

    /// <summary>Whether an editor watches a hypothesis.</summary>
    public bool Watched(long caseId, string key) =>
        Read("SELECT 1 FROM hypotheses WHERE case_id=$p0 AND key=$p1 AND watched=1", r => 1, caseId, key).Count > 0;

    /// <summary>Asks the sceptic about the case's hypotheses not yet doubted, at most 3 (stories.md 4). Returns follow-ups added.</summary>
    public async Task<int> Doubt(long caseId, Models models, CancellationToken ct)
    {
        var added = 0;
        foreach (var h in Hypotheses(caseId).Where(h => !Doubted(caseId, h.Key)).Take(3))
            added += AddDoubts(caseId, h.Key, await Stories.Ask(models, h, ct));
        return added;
    }

    /// <summary>Watches a hypothesis (stories.md 6): its score now is the mark later changes are told against.</summary>
    public void WatchHypothesis(long caseId, string key)
    {
        var score = Hypotheses(caseId).FirstOrDefault(h => h.Key == key)?.Score ?? 0;
        Exec("INSERT INTO hypotheses(case_id,key,watched,score) VALUES($p0,$p1,1,$p2) ON CONFLICT(case_id,key) DO UPDATE SET watched=1,score=excluded.score", caseId, key, score);
    }

    public void UnwatchHypothesis(long caseId, string key) =>
        Exec("UPDATE hypotheses SET watched=0 WHERE case_id=$p0 AND key=$p1", caseId, key);

    /// <summary>
    /// The watched hypotheses whose score changed since last told (stories.md 6), as
    /// <c>stronger</c> or <c>weaker</c>, each with the score before and after; the new score is kept.
    /// </summary>
    public List<(string Key, string Change, double Before, double After)> Rewatch(long caseId)
    {
        var now = Hypotheses(caseId).ToDictionary(h => h.Key, h => h.Score);
        var changes = new List<(string, string, double, double)>();
        foreach (var (key, before) in Read("SELECT key,score FROM hypotheses WHERE case_id=$p0 AND watched=1 ORDER BY id", r => (r.GetString(0), r.GetDouble(1)), caseId))
        {
            var after = now.GetValueOrDefault(key);
            if (after == before)
                continue;
            changes.Add((key, after > before ? "stronger" : "weaker", before, after));
            Exec("UPDATE hypotheses SET score=$p2 WHERE case_id=$p0 AND key=$p1", caseId, key, after);
        }
        return changes;
    }
}
