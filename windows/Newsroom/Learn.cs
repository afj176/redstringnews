using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// The newsroom's own judgement becomes patterns (learn.md 2): a connection an editor accepts is
/// generalised, its parties made roles, and every later search looks for its twin.
/// </summary>
public static class Learned
{
    /// <summary>
    /// Where a link's pattern came from, for the reader (learn.md 2.1): what this newsroom
    /// learned or named, the public record, a pack by its name, or "" for the app's own library.
    /// </summary>
    public static string Origin(string pattern, IEnumerable<Packs.Pack> packs)
    {
        if (pattern.StartsWith("learned.", StringComparison.Ordinal))
            return "Learned here";
        if (pattern.StartsWith("named.", StringComparison.Ordinal))
            return "Named here";
        if (pattern.StartsWith("harvest.", StringComparison.Ordinal))
            return "From the public record";
        var dot = pattern.IndexOf('.');
        if (dot <= 0)
            return "";
        var id = pattern[..dot];
        return packs.FirstOrDefault(p => p.Id == id)?.Name ?? "";
    }

    /// <summary>
    /// The pattern learned from an accepted link's facts, or null when there are none. Its id is
    /// <c>learned.</c> and the link's pattern (or kind) made a slug; <paramref name="taken"/> are ids in use.
    /// </summary>
    public static JsonObject? Pattern(Link link, List<Fact> facts, ICollection<string> taken)
    {
        if (Patterns.Generalise("learned", facts) is not { } p)
            return null;
        var from = link.Pattern != "" ? link.Pattern : link.Kind;
        var slug = Regex.Replace(from.ToLowerInvariant(), "[^a-z0-9]+", "-").Trim('-');
        if (slug == "")
            slug = "link";
        var id = "learned." + slug;
        for (var n = 2; taken.Contains(id); n++)
            id = $"learned.{slug}-{n}";
        p["id"] = id;
        p["name"] = id;
        p["title"] = "Like a connection editors accepted: " + string.Join("; ", facts.Select((_, i) => $"{{a{i + 1}.subject}} {{a{i + 1}.phrase}} {{a{i + 1}.target}}"));
        p["why"] = "Editors accepted a connection of this shape before. Like every lead, it is a reason to look, not a finding.";
        return p;
    }

    /// <summary>A pattern's shape: its slots and tests, which two learned patterns must not share.</summary>
    public static string Shape(JsonObject p) => p["match"]!.ToJsonString() + "|" + p["where"]!.ToJsonString();
}

/// <summary>
/// The ties that are probably there (learn.md 3): two parties tied to the same others but not to
/// each other. A prediction is never a fact; it becomes a research step.
/// </summary>
public static class Predict
{
    public sealed record Tie(long A, long B, long[] Common, double Score, string Question, string Argument);

    /// <summary>At most this many ties are predicted for a case.</summary>
    public const int Most = 5;

    /// <summary>Parties tied to more than this many others say little about who else is tied.</summary>
    public const int Hub = 60;

    static readonly string[] kinds = ["person", "organization"];

    /// <summary>The case's predicted ties, best first (learn.md 3).</summary>
    public static List<Tie> Ties(Patterns.Context c)
    {
        var g = c.Graph;
        var near = new Dictionary<long, SortedSet<long>>();
        SortedSet<long> Near(long p)
        {
            if (near.TryGetValue(p, out var s))
                return s;
            s = [];
            foreach (var f in g.Around(p))
                s.Add(f.Subject == p ? f.Object : f.Subject);
            s.Remove(p);
            return near[p] = s;
        }
        var parties = new List<long>();
        foreach (var f in c.InCase)
            foreach (var p in f.Object > 0 ? new[] { f.Subject, f.Object } : [f.Subject])
                if (!parties.Contains(p))
                    parties.Add(p);
        var seen = new HashSet<(long, long)>();
        var ties = new List<Tie>();
        foreach (var a in parties)
        {
            if (!kinds.Contains(c.Kind(a)))
                continue;
            var mine = Near(a);
            var others = new SortedSet<long>();
            foreach (var n in mine)
                if (Near(n).Count <= Hub)
                    others.UnionWith(Near(n));
            foreach (var b in others)
            {
                if (b == a || mine.Contains(b) || !kinds.Contains(c.Kind(b)) || !seen.Add((Math.Min(a, b), Math.Max(a, b))))
                    continue;
                var common = mine.Where(n => Near(b).Contains(n) && Near(n).Count <= Hub).ToArray();
                if (common.Length < 2)
                    continue;
                var score = 0.0;
                foreach (var n in common)
                    score += 1.0 / Near(n).Count;
                ties.Add(new(a, b, common, Math.Round(score, 3), "", ""));
            }
        }
        string Name(long p) => g.Names.GetValueOrDefault(p, "");
        return ties
            .OrderByDescending(t => t.Score)
            .ThenBy(t => Name(t.A), StringComparer.Ordinal)
            .ThenBy(t => Name(t.B), StringComparer.Ordinal)
            .Take(Most)
            .Select(t => t with { Question = Question(t, c), Argument = Name(t.A) + " " + Name(t.B) })
            .ToList();
    }

    static string Question(Tie t, Patterns.Context c)
    {
        var g = c.Graph;
        var common = t.Common.ToHashSet();
        var years = new List<int>();
        foreach (var end in new[] { t.A, t.B })
            foreach (var f in g.Around(end))
                if (common.Contains(f.Subject == end ? f.Object : f.Subject) && Connections.When(f.Date) is { } w)
                    years.Add(w.Year);
        var span = years.Count == 0 ? "" : years.Min() == years.Max() ? $" ({years.Min()})" : $" ({years.Min()}–{years.Max()})";
        var names = t.Common.Select(p => g.Names.GetValueOrDefault(p, "")).Order(StringComparer.Ordinal).ToList();
        var list = names.Count <= 3
            ? string.Join(", ", names.Take(names.Count - 1)) + " and " + names[^1]
            : string.Join(", ", names.Take(3)) + $" and {names.Count - 3} more";
        return $"Is there a tie between {g.Names.GetValueOrDefault(t.A, "")} and {g.Names.GetValueOrDefault(t.B, "")}{span}? Both are tied to {list}.";
    }
}

/// <summary>
/// The model brainstorms connections freely (learn.md 4); nothing it says reaches the board
/// unless facts on record bear every act of it out. The rest become research steps.
/// </summary>
public static class Brainstorm
{
    public sealed record Act(string Subject, string Relation, string Object);

    public sealed record Idea(string Text, List<Act> Acts, string Question, string Tool, string Argument);

    /// <summary>At most this many ideas are kept from one answer, and this many links shown.</summary>
    public const int Most = 8;

    public const int Shown = 5;

    static readonly JsonNode schema;

    static Brainstorm()
    {
        schema = JsonNode.Parse(Resource("prompts.brainstorm-schema.json"))!;
    }

    static string Resource(string name)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(name)
            ?? throw new InvalidOperationException("Missing " + name);
        return new StreamReader(stream).ReadToEnd();
    }

    static string Clean(string? s, int most)
    {
        var t = Regex.Replace(s ?? "", @"\s+", " ").Trim();
        return t.Length > most ? t[..most].TrimEnd() : t;
    }

    static string Text(JsonNode? n, string key) => (n as JsonObject)?[key] is JsonValue v && v.TryGetValue<string>(out var s) ? s : "";

    /// <summary>The ideas in the model's answer (learn.md 4.1).</summary>
    public static List<Idea> Read(string answer)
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
        var ideas = new List<Idea>();
        foreach (var n in (root as JsonObject)?["Ideas"] as JsonArray ?? [])
        {
            if (n is not JsonObject)
                continue;
            var text = Clean(Text(n, "Idea"), 200);
            if (text == "" || ideas.Any(i => i.Text == text))
                continue;
            var acts = new List<Act>();
            foreach (var a in n["Acts"] as JsonArray ?? [])
            {
                var act = new Act(Clean(Text(a, "Subject"), 120), Clean(Text(a, "Relation"), 80), Clean(Text(a, "Object"), 120));
                if (act.Subject != "" && act.Relation != "" && act.Object != "" && acts.Count < 4)
                    acts.Add(act);
            }
            var look = n["Look"];
            var tool = Clean(Text(look, "Tool"), 20).ToLowerInvariant();
            ideas.Add(new(text, acts, Clean(Text(look, "Question"), 200), Lenses.Tools.Contains(tool) ? tool : "web", Clean(Text(look, "Argument"), 120)));
            if (ideas.Count == Most)
                break;
        }
        return ideas;
    }

    static string Key(string s) => Regex.Replace(s, @"\s+", " ").Trim().ToLowerInvariant();

    /// <summary>
    /// The facts that bear an idea out, one per act, or null (learn.md 4.2): each act's parties
    /// named as on record, a fact between them (either way round) whose relation falls under the
    /// act's, each fact once, and at least one from the case's own sources.
    /// </summary>
    public static List<Fact>? Proof(Idea idea, Patterns.Context c)
    {
        if (idea.Acts.Count == 0)
            return null;
        var used = new List<Fact>();
        foreach (var act in idea.Acts)
        {
            var relation = Ontology.Map(act.Relation, "");
            if (relation == "other")
                return null;
            var (s, o) = (Key(act.Subject), Key(act.Object));
            Fact? found = null;
            foreach (var f in c.Graph.Facts)
            {
                if (f.Object == 0 || used.Contains(f) || !Ontology.Under(f.Relation, relation))
                    continue;
                var (fs, fo) = (Key(f.SubjectName), Key(f.ObjectName));
                if ((fs == s && fo == o || fs == o && fo == s) && (found == null || f.Id < found.Id))
                    found = f;
            }
            if (found == null)
                return null;
            used.Add(found);
        }
        return used.Any(f => c.CaseSources.Contains(f.Source)) ? used : null;
    }

    /// <summary>The ideas facts bear out, as links weighed like any other (learn.md 4.2).</summary>
    public static List<Link> Links(IEnumerable<Idea> ideas, Patterns.Context c)
    {
        var links = new List<Link>();
        foreach (var idea in ideas)
        {
            if (Proof(idea, c) is not { } facts)
                continue;
            var ids = facts.Select(f => f.Id).ToArray();
            var signature = "brainstorm:" + string.Join(",", ids.Order());
            if (links.Any(l => l.Signature == signature))
                continue;
            links.Add(new Link(0, 0, "brainstorm", signature, "Imagined, then found on the record: " + idea.Text,
                string.Join("\n", facts.Select(f => f.Sentence)), ids, 0.5, "new", "", "brainstorm"));
        }
        IEnumerable<Link> kept = links;
        if (c.Evidence != null)
            kept = Breakers.Judge(kept, c, c.Evidence);
        return kept.OrderByDescending(l => l.Score).ThenBy(l => l.Signature, StringComparer.Ordinal).Take(Shown).ToList();
    }

    /// <summary>What the model is shown of a case: its facts, then those touching its parties, at most 60.</summary>
    public static string Lines(Patterns.Context c)
    {
        var facts = new List<Fact>(c.InCase);
        foreach (var f in c.Graph.Facts)
            if (!facts.Contains(f) && (c.Actors.Contains(f.Subject) || f.Object > 0 && c.Actors.Contains(f.Object)))
                facts.Add(f);
        return string.Join("\n", facts.Take(60).Select(f => "- " + f.Sentence));
    }

    /// <summary>Asks the model to brainstorm about a case (learn.md 4.3).</summary>
    public static async Task<List<Idea>> Ask(Models models, string title, Patterns.Context c, CancellationToken ct)
    {
        var answer = await models.Chat(
            Resource("prompts.brainstorm-system.txt"),
            Resource("prompts.brainstorm-ask.txt").Replace("{{title}}", title).Replace("{{facts}}", Lines(c)),
            ct,
            schema,
            2000
        );
        return Read(answer);
    }

    public static string ToJson(Idea i) => JsonSerializer.Serialize(i);

    public static Idea FromJson(string s) => JsonSerializer.Deserialize<Idea>(s)!;
}

public sealed partial class Desk
{
    /// <summary>The patterns learned from accepted links, oldest first (learn.md 2).</summary>
    public List<JsonObject> LearnedPatterns() =>
        Read("SELECT pattern FROM learned_patterns ORDER BY id", r => JsonNode.Parse(r.GetString(0))!.AsObject());

    /// <summary>
    /// Learns from an accepted link (learn.md 2): its facts generalised into a pattern, unless one
    /// of the same shape was learned before. Returns the pattern's id, or "".
    /// </summary>
    public string Learn(long linkId)
    {
        if (LinkById(linkId) is not { Status: "accepted" } link)
            return "";
        // The sample teaches nothing (guide.md 4).
        if (IsSample(link.Case))
            return "";
        var byId = FactsByIds(link.Facts).ToDictionary(f => f.Id);
        var facts = link.Facts.Where(byId.ContainsKey).Select(id => byId[id]).ToList();
        var inCase = CaseSources(link.Case).ToHashSet();
        facts = facts.Where(f => inCase.Contains(f.Source)).Concat(facts.Where(f => !inCase.Contains(f.Source))).ToList();
        var taken = Read("SELECT name FROM learned_patterns", r => r.GetString(0)).ToHashSet();
        if (Learned.Pattern(link, facts, taken) is not { } pattern)
            return "";
        var shape = Learned.Shape(pattern);
        if (Read("SELECT 1 FROM learned_patterns WHERE shape=$p0", r => 1, shape).Count > 0)
            return "";
        Exec("INSERT INTO learned_patterns(name,shape,pattern,link) VALUES($p0,$p1,$p2,$p3)", pattern["name"]!.ToString(), shape, pattern.ToJsonString(), linkId);
        return pattern["id"]!.ToString();
    }

    /// <summary>The links of a case an editor accepted or dismissed.</summary>
    public List<Link> RuledLinks(long caseId) =>
        Read($"SELECT {LinkColumns} FROM links WHERE case_id=$p0 AND status IN ('accepted','dismissed') ORDER BY id", ReadLink, caseId);

    /// <summary>A case's context for prediction and brainstorming: confidential sources left out.</summary>
    Patterns.Context CaseContext(long caseId)
    {
        var confidential = Confidential();
        var sources = CaseSources(caseId).Where(s => !confidential.Contains(s)).ToHashSet();
        var usable = Connections.Usable(this).Where(f => !confidential.Contains(f.Source)).ToList();
        var context = Connections.Context(usable, sources, [], [], [], this);
        var fine = new Dictionary<long, string>();
        context.Fine = id => fine.TryGetValue(id, out var k) ? k : fine[id] = Fine(id);
        return context;
    }

    /// <summary>Adds the case's predicted ties as follow-ups with no link (learn.md 3). Returns how many were added.</summary>
    public int PredictTies(long caseId)
    {
        var before = FollowUps(caseId).Count;
        foreach (var t in Predict.Ties(CaseContext(caseId)))
            AddFollowUp(caseId, 0, t.Question, "web", t.Argument);
        return FollowUps(caseId).Count - before;
    }

    /// <summary>A case's brainstormed ideas, oldest first.</summary>
    public List<Brainstorm.Idea> Ideas(long caseId) =>
        Read("SELECT idea FROM ideas WHERE case_id=$p0 ORDER BY id", r => Brainstorm.FromJson(r.GetString(0)), caseId);

    /// <summary>
    /// Keeps a case's new ideas (learn.md 4.3); each one facts do not yet bear out becomes a
    /// follow-up with no link. Returns how many follow-ups were added.
    /// </summary>
    public int AddIdeas(long caseId, IEnumerable<Brainstorm.Idea> ideas)
    {
        var known = Ideas(caseId).Select(i => i.Text).ToHashSet();
        var context = CaseContext(caseId);
        var before = FollowUps(caseId).Count;
        foreach (var idea in ideas)
        {
            if (!known.Add(idea.Text))
                continue;
            Exec("INSERT INTO ideas(case_id,idea) VALUES($p0,$p1)", caseId, Brainstorm.ToJson(idea));
            if (Brainstorm.Proof(idea, context) == null && idea.Question != "")
                AddFollowUp(caseId, 0, idea.Question, idea.Tool, idea.Argument);
        }
        return FollowUps(caseId).Count - before;
    }

    /// <summary>Asks the model to brainstorm about a case and keeps its ideas (learn.md 4.3).</summary>
    public async Task<int> BrainstormCase(long caseId, Models models, CancellationToken ct)
    {
        var title = Cases().First(c => c.Id == caseId).Draft.Title;
        return AddIdeas(caseId, await Brainstorm.Ask(models, title, CaseContext(caseId), ct));
    }
}
