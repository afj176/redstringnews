using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// The scheme harvester (harvest.md): reads prosecuted, audited and exposed cases from the public
/// record and turns each into a scheme template, its parties made roles and its acts put in order.
/// Templates of the same shape merge, and how many real cases share a shape says how common the
/// scheme is. The merged templates run on every case as patterns, each traceable to its cases.
///
/// Only the reading is done by the model. Everything from its answer on is exact, so every
/// platform makes the same templates from the same answer.
/// </summary>
public static class Harvest
{
    public sealed record Role(string Kind, string Fine);

    public sealed record Act(string Relation, int Subject, int Object, string Date);

    /// <summary>One case's scheme: its words, then its shape (harvest.md 3).</summary>
    public sealed record Template(
        string Name,
        string Summary,
        string Outcome,
        string Caught,
        string[] Flags,
        string[] Records,
        string[] Defences,
        List<Role> Roles,
        List<Act> Acts,
        string[] Order,
        string Key
    );

    /// <summary>Templates of one shape, merged (harvest.md 4).</summary>
    public sealed record Scheme(
        string Id,
        Template First,
        long[] Sources,
        string[] Flags,
        string[] Records,
        string[] Defences,
        string[] Caught,
        SortedDictionary<string, int> Outcomes
    )
    {
        public int Count => Sources.Length;
    }

    public static readonly string[] Outcomes = ["charged", "convicted", "pleaded", "settled", "fined", "debarred", "audited", "other"];

    static readonly string[] parties = ["person", "organization", "place", "thing", "event"];

    /// <summary>Hosts of the public record (<c>shared/harvest/sources.json</c>); their subdomains count too.</summary>
    public static readonly IReadOnlyList<string> Domains;

    /// <summary>The feeds of enforcement news an editor can follow in one step (harvest.md 7.1).</summary>
    public static readonly IReadOnlyList<(string Name, string Url)> Feeds;

    /// <summary>How many records of the wire are read after one refresh (harvest.md 7.2).</summary>
    public const int EachRefresh = 5;

    static readonly JsonNode schema;

    static Harvest()
    {
        var sources = JsonNode.Parse(Resource("harvest.sources.json"))!;
        Domains = sources["domains"]!.AsArray().Select(d => d!.ToString()).ToList();
        Feeds = sources["feeds"]!.AsArray().Select(f => (f!["name"]!.ToString(), f["url"]!.ToString())).ToList();
        schema = JsonNode.Parse(Resource("prompts.harvest-schema.json"))!;
    }

    static string Resource(string name)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(name)
            ?? throw new InvalidOperationException("Missing " + name);
        return new StreamReader(stream).ReadToEnd();
    }

    /// <summary>Whether a source is from the public record of enforcement (harvest.md 2).</summary>
    public static bool IsRecord(string url)
    {
        var host = Breakers.Domain(url);
        return host != "" && Domains.Any(d => host == d || host.EndsWith("." + d, StringComparison.Ordinal));
    }

    static string Clean(string? s, int most)
    {
        var t = Regex.Replace(s ?? "", @"\s+", " ").Trim();
        return t.Length > most ? t[..most].TrimEnd() : t;
    }

    static string[] Clean(JsonNode? list, int each, int most)
    {
        var kept = new List<string>();
        foreach (var n in list as JsonArray ?? [])
        {
            var s = Clean(n is JsonValue v && v.TryGetValue<string>(out var t) ? t : "", each);
            if (s != "" && !kept.Any(k => string.Equals(k, s, StringComparison.OrdinalIgnoreCase)) && kept.Count < most)
                kept.Add(s);
        }
        return [.. kept];
    }

    static string Name(string s) => Regex.Replace(s, @"\s+", " ").Trim().ToLowerInvariant();

    /// <summary>
    /// A case's template from the model's answer (harvest.md 3), or null when the answer has no
    /// scheme of at least two acts between at least two parties.
    /// </summary>
    public static Template? Read(string answer)
    {
        JsonNode? root;
        try
        {
            root = JsonNode.Parse(answer);
        }
        catch (JsonException)
        {
            return null;
        }
        if (root is not JsonObject)
            return null;
        var scheme = root["Scheme"] as JsonObject;
        string Text(string key) => scheme?[key] is JsonValue v && v.TryGetValue<string>(out var s) ? s : "";
        var name = Clean(Text("Name"), 80);
        if (name == "")
            return null;
        var outcome = Clean(Text("Outcome"), 20).ToLowerInvariant();
        // Each act: subject, its kind and finer kind, relation, object (or ""), its kind and finer kind, date.
        var acts = new List<(string S, string SKind, string SFine, string Rel, string O, string OKind, string OFine, string Date)>();
        foreach (var f in Facts.Parse(answer))
        {
            if (f.Modality is "not" or "planned" || !parties.Contains(f.SubjectKind))
                continue;
            var s = Name(f.Subject);
            if (s == "")
                continue;
            var relation = Ontology.Map(f.Relation, f.Family);
            if (relation == "other")
                continue;
            var party = parties.Contains(f.ObjectKind) && Name(f.Object) != "";
            var o = party ? Name(f.Object) : "";
            if (o == s)
                continue;
            acts.Add((s, f.SubjectKind, Ontology.Fine(f.SubjectType, f.SubjectKind), relation, o, party ? f.ObjectKind : "",
                party ? Ontology.Fine(f.ObjectType, f.ObjectKind) : "", Facts.Day(f.Date)));
        }
        if (acts.Count == 0)
            return null;
        // Joined to the first act, in order; each act once; at most six.
        var joined = new HashSet<string> { acts[0].S };
        if (acts[0].O != "")
            joined.Add(acts[0].O);
        var keep = new List<int> { 0 };
        for (var grew = true; grew;)
        {
            grew = false;
            for (var i = 1; i < acts.Count; i++)
                if (!keep.Contains(i) && (joined.Contains(acts[i].S) || acts[i].O != "" && joined.Contains(acts[i].O)))
                {
                    keep.Add(i);
                    joined.Add(acts[i].S);
                    if (acts[i].O != "")
                        joined.Add(acts[i].O);
                    grew = true;
                }
        }
        keep.Sort();
        var seen = new HashSet<(string, string, string)>();
        var kept = keep.Select(i => acts[i]).Where(a => seen.Add((a.Rel, a.S, a.O))).Take(6).ToList();
        var names = new List<string>();
        var roles = new List<Role>();
        int RoleOf(string n, string kind, string fine)
        {
            if (n == "")
                return 0;
            var i = names.IndexOf(n);
            if (i < 0)
            {
                names.Add(n);
                roles.Add(new(kind, fine));
                i = names.Count - 1;
            }
            return i + 1;
        }
        var shaped = new List<Act>();
        foreach (var a in kept)
        {
            var s = RoleOf(a.S, a.SKind, a.SFine);
            var o = RoleOf(a.O, a.OKind, a.OFine);
            shaped.Add(new(a.Rel, s, o, a.Date));
        }
        if (shaped.Count < 2 || roles.Count < 2)
            return null;
        var order = new List<string>();
        for (var i = 0; i < shaped.Count; i++)
            for (var j = i + 1; j < shaped.Count; j++)
                if (Connections.Before(shaped[i].Date, shaped[j].Date))
                    order.Add($"a{i + 1} before a{j + 1}");
                else if (Connections.Before(shaped[j].Date, shaped[i].Date))
                    order.Add($"a{j + 1} before a{i + 1}");
        var key = string.Join(";", shaped.Select(a => $"{a.Relation}(p{a.Subject},{(a.Object > 0 ? "p" + a.Object : "")})"))
            + "|" + string.Join(",", roles.Select((r, i) => $"p{i + 1}:{r.Kind}"))
            + "|" + string.Join(",", order);
        return new(
            name,
            Clean(Text("Summary"), 300),
            Outcomes.Contains(outcome) ? outcome : "other",
            Clean(Text("Caught"), 200),
            Clean(scheme?["Flags"], 120, 8),
            Clean(scheme?["Records"], 120, 6),
            Clean(scheme?["Defences"], 120, 6),
            roles,
            shaped,
            [.. order],
            key
        );
    }

    /// <summary>A template as stored (harvest.md 5): compact, with the default encoder (json-encoding.md).</summary>
    public static string ToJson(Template t) => JsonSerializer.Serialize(t);

    public static Template FromJson(string s) => JsonSerializer.Deserialize<Template>(s)!;

    static string Slug(string name)
    {
        var s = Regex.Replace(name.ToLowerInvariant(), "[^a-z0-9]+", "-").Trim('-');
        if (s.Length > 60)
            s = s[..60].Trim('-');
        return s == "" ? "scheme" : s;
    }

    static string[] Union(IEnumerable<string[]> lists, int most)
    {
        var all = new List<string>();
        foreach (var s in lists.SelectMany(l => l))
            if (!all.Any(k => string.Equals(k, s, StringComparison.OrdinalIgnoreCase)) && all.Count < most)
                all.Add(s);
        return [.. all];
    }

    /// <summary>
    /// Merges templates of the same shape (harvest.md 4). <paramref name="harvests"/> are the cases'
    /// templates by source; schemes come in the order their first source does.
    /// </summary>
    public static List<Scheme> Library(IEnumerable<(long Source, Template Template)> harvests)
    {
        var groups = new List<List<(long Source, Template Template)>>();
        var byKey = new Dictionary<string, List<(long, Template)>>();
        foreach (var h in harvests.OrderBy(h => h.Source))
        {
            if (!byKey.TryGetValue(h.Template.Key, out var g))
                groups.Add(byKey[h.Template.Key] = g = []);
            g.Add(h);
        }
        var ids = new HashSet<string>();
        var schemes = new List<Scheme>();
        foreach (var g in groups)
        {
            var slug = Slug(g[0].Template.Name);
            var id = "harvest." + slug;
            for (var n = 2; !ids.Add(id); n++)
                id = $"harvest.{slug}-{n}";
            var outcomes = new SortedDictionary<string, int>(StringComparer.Ordinal);
            foreach (var (_, t) in g)
                outcomes[t.Outcome] = outcomes.GetValueOrDefault(t.Outcome) + 1;
            schemes.Add(new(
                id,
                g[0].Template,
                g.Select(h => h.Source).Distinct().ToArray(),
                Union(g.Select(h => h.Template.Flags), 12),
                Union(g.Select(h => h.Template.Records), 12),
                Union(g.Select(h => h.Template.Defences), 12),
                Union(g.Select(h => h.Template.Caught == "" ? [] : new[] { h.Template.Caught }), 6),
                outcomes
            ));
        }
        return schemes;
    }

    /// <summary>A scheme as a pattern (harvest.md 6).</summary>
    public static JsonObject Pattern(Scheme s)
    {
        var t = s.First;
        var match = new JsonArray();
        for (var i = 0; i < t.Acts.Count; i++)
        {
            var a = t.Acts[i];
            var family = Ontology.Get(a.Relation) is { Parent: "" };
            var slot = new JsonObject { ["as"] = "a" + (i + 1), ["relation"] = new JsonArray(family ? "under:" + a.Relation : a.Relation), ["subject"] = "p" + a.Subject };
            if (a.Object > 0)
                slot["object"] = "p" + a.Object;
            match.Add(slot);
        }
        var where = new JsonArray();
        for (var i = 0; i < t.Roles.Count; i++)
            if (Regex.IsMatch(t.Roles[i].Kind, @"^\w+$"))
                where.Add($"kind(p{i + 1}) is {t.Roles[i].Kind}");
        foreach (var o in t.Order)
            where.Add(o);
        var cases = s.Count == 1 ? "1 case" : $"{s.Count} cases";
        return new JsonObject
        {
            ["id"] = s.Id,
            ["name"] = s.Id,
            ["title"] = $"{t.Name} ({cases} on the record): " + string.Join("; ", t.Acts.Select((_, i) => $"{{a{i + 1}.subject}} {{a{i + 1}.phrase}} {{a{i + 1}.target}}")),
            ["why"] = (t.Summary == "" ? "" : t.Summary + " ") + $"A scheme seen in {cases} on the public record. Like every lead, it is a reason to look, not a finding.",
            ["strength"] = 1.0 + 0.1 * Math.Min(s.Count - 1, 5),
            ["dated"] = t.Acts.All(a => a.Date.Length >= 4),
            ["match"] = match,
            ["where"] = where,
        };
    }

    /// <summary>The harvested schemes as one set, run after the packs and before the library (harvest.md 6).</summary>
    public static Patterns.Set Set(IEnumerable<Scheme> schemes) => Patterns.Named(schemes.Select(Pattern));

    static string Prompt(string file) => Resource("prompts." + file);

    /// <summary>
    /// The wire's records of enforcement not read yet (harvest.md 7.2): newest first, as the wire
    /// lists them, at most <paramref name="most"/>.
    /// </summary>
    public static List<Article> Waiting(Desk desk, int most = EachRefresh) =>
        desk.Articles().Where(a => IsRecord(a.Url) && !desk.Harvested(a.Id)).Take(most).ToList();

    /// <summary>
    /// After a refresh: reads the records waiting on the wire. A wire item often holds only a
    /// summary, so a body under 1500 characters is replaced by the page's own text when the page
    /// opens and says more. Returns how many templates were kept.
    /// </summary>
    public static async Task<int> Wire(Desk desk, Models models, Action<string> log, CancellationToken ct)
    {
        var waiting = Waiting(desk);
        if (waiting.Count == 0)
            return 0;
        await models.Ready(desk.Setting("model"), log, ct);
        var full = new List<Article>();
        foreach (var a in waiting)
        {
            var text = a.Body;
            if (text.Length < 1500)
                try
                {
                    var page = await Research.Open(a.Url, ct);
                    if (page.Body.Length > text.Length)
                        text = page.Body;
                }
                catch (Exception e) when (e is HttpRequestException or InvalidDataException or IOException or ArgumentException or TaskCanceledException && !ct.IsCancellationRequested) { }
            full.Add(a with { Body = text });
        }
        return await Run(desk, models, full, log, ct);
    }

    /// <summary>
    /// Reads the sources of the public record not read before (harvest.md 7), and keeps each one's
    /// template, or that it has none. Returns how many templates were kept.
    /// </summary>
    public static async Task<int> Run(Desk desk, Models models, IEnumerable<Article> sources, Action<string> log, CancellationToken ct)
    {
        var kept = 0;
        foreach (var a in sources.Where(a => IsRecord(a.Url) && !desk.Harvested(a.Id)).ToList())
        {
            log("Reading the scheme in: " + a.Title);
            var window = Math.Clamp((models.Context - 2400) * 3, 3000, 24000);
            var text = a.Body.Length > window ? a.Body[..window] : a.Body;
            var answer = await models.Chat(
                Prompt("harvest-system.txt"),
                Prompt("harvest-extract.txt").Replace("{{title}}", a.Title).Replace("{{date}}", a.Date).Replace("{{text}}", text),
                ct,
                schema,
                3000
            );
            var t = Read(answer);
            desk.AddHarvest(a.Id, t);
            if (t != null)
                kept++;
        }
        return kept;
    }
}

public sealed partial class Desk
{
    /// <summary>Keeps a source's template, or that it has none (harvest.md 5).</summary>
    public void AddHarvest(long source, Harvest.Template? template) =>
        Exec(
            "INSERT INTO harvests(source,template,key) VALUES($p0,$p1,$p2) ON CONFLICT(source) DO UPDATE SET template=excluded.template,key=excluded.key",
            source, template == null ? "" : Harvest.ToJson(template), template?.Key ?? ""
        );

    /// <summary>Whether every feed of enforcement news is on the wire (harvest.md 7.1).</summary>
    public bool FollowsEnforcement()
    {
        var have = Feeds().Select(f => f.Url).ToHashSet(StringComparer.Ordinal);
        return Harvest.Feeds.All(f => have.Contains(WebUrl(f.Url).AbsoluteUri));
    }

    /// <summary>Adds the feeds of enforcement news not on the wire yet, named; returns how many were added.</summary>
    public int FollowEnforcement()
    {
        var have = Feeds().Select(f => f.Url).ToHashSet(StringComparer.Ordinal);
        var added = 0;
        foreach (var (name, url) in Harvest.Feeds)
        {
            var address = WebUrl(url).AbsoluteUri;
            if (have.Contains(address))
                continue;
            AddFeed(address);
            Exec("UPDATE feeds SET name=$p1 WHERE url=$p0 AND ifnull(name,'')=''", address, name);
            added++;
        }
        return added;
    }

    /// <summary>Whether a source was read by the harvester.</summary>
    public bool Harvested(long source) => Read("SELECT 1 FROM harvests WHERE source=$p0", r => 1, source).Count > 0;

    /// <summary>Every source's template, by source.</summary>
    public List<(long Source, Harvest.Template Template)> Harvests() =>
        Read("SELECT source,template FROM harvests WHERE template<>'' ORDER BY source", r => (r.GetInt64(0), Harvest.FromJson(r.GetString(1))));

    /// <summary>The harvested schemes, merged by shape.</summary>
    public List<Harvest.Scheme> HarvestLibrary() => Harvest.Library(Harvests());

    /// <summary>
    /// Writes the harvested schemes as a pack (harvest.md 8), each traceable to its cases: the pack's
    /// sources are the titles and addresses of the cases behind them.
    /// </summary>
    public Packs.Pack ExportHarvest(string folder, string id, string name, string author, string about)
    {
        var schemes = HarvestLibrary();
        var patterns = new JsonArray();
        foreach (var s in schemes)
        {
            var p = Harvest.Pattern(s);
            var rest = s.Id["harvest.".Length..];
            p["id"] = id + "." + rest;
            p["name"] = id + "." + rest;
            patterns.Add(p);
        }
        var sources = new List<string>();
        foreach (var source in schemes.SelectMany(s => s.Sources).Distinct().Order())
            if (ArticleById(source) is { } a)
                sources.Add($"{a.Title} ({a.Url})");
        if (sources.Count == 0)
            sources.Add("Schemes harvested by " + author);
        return WritePack(folder, id, name, author, about, sources, patterns, "chain");
    }
}
