using System.Reflection;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// Domain packs (packs.md): folders of data that teach the app a field, its schemes as patterns,
/// its red flags as breaker rules, its institutions as domains and its questions as lenses. A
/// pack is only ever read, never run, so sharing one is safe. Some come with the app; an editor
/// can import more and export the newsroom's own named patterns as one.
/// </summary>
public static class Packs
{
    public sealed record Pack(
        string Id,
        string Name,
        string Version,
        string Author,
        string About,
        string[] Sources,
        List<Patterns.Set> Sets,
        List<Breakers.Breaker> Breakers,
        List<Lenses.Domain> Domains,
        List<Lenses.Lens> Lenses,
        SortedDictionary<string, byte[]> Files
    );

    static readonly Regex slug = new(@"^[a-z0-9]+(-[a-z0-9]+)*$");
    static readonly Regex fileName = new(@"^[a-z0-9]+(-[a-z0-9]+)*\.json$");
    static readonly Regex fixtureName = new(@"^[a-z0-9]+([.-][a-z0-9]+)*\.json$");

    /// <summary>The packs that come with the app, in <c>shared/packs/index.json</c> order.</summary>
    public static readonly IReadOnlyList<Pack> Builtin;

    /// <summary>Words a pack id may not be: the first part of every id of the app's own library.</summary>
    public static readonly IReadOnlySet<string> Reserved;

    static Packs()
    {
        var reserved = new HashSet<string> { "named" };
        foreach (var id in Patterns.Sets.SelectMany(s => s.Patterns).Select(p => p.Id)
                     .Concat(Newsroom.Breakers.All.Select(b => b.Id))
                     .Concat(Newsroom.Lenses.All.Select(l => l.Id))
                     .Concat(Newsroom.Lenses.Domains.Select(d => d.Id)))
            reserved.Add(id.Split('.')[0]);
        Reserved = reserved;
        var assembly = Assembly.GetExecutingAssembly();
        var names = assembly.GetManifestResourceNames().Where(n => n.StartsWith("packs", StringComparison.Ordinal))
            .ToDictionary(n => n.Replace('\\', '/'), n => n);
        byte[]? Resource(string name)
        {
            if (!names.TryGetValue(name, out var real))
                return null;
            using var stream = assembly.GetManifestResourceStream(real)!;
            using var copy = new MemoryStream();
            stream.CopyTo(copy);
            return copy.ToArray();
        }
        var index = JsonNode.Parse(Resource("packs/index.json") ?? throw new InvalidOperationException("Missing packs/index.json"))!;
        Builtin = index["packs"]!.AsArray().Select(p => Read(name => Resource($"packs/{p}/{name}"))).ToList();
    }

    static JsonNode Json(byte[] bytes, string name)
    {
        try
        {
            return JsonNode.Parse(bytes) ?? throw new InvalidDataException(name + " is empty");
        }
        catch (JsonException e)
        {
            throw new InvalidDataException(name + " is not JSON: " + e.Message);
        }
    }

    static string Text(JsonNode n, string key)
    {
        var s = n[key] is JsonValue v && v.TryGetValue<string>(out var t) ? t.Trim() : "";
        return s != "" ? s : throw new InvalidDataException("The pack has no " + key);
    }

    static string[] Names(JsonNode n, string key) =>
        n[key]?.AsArray().Select(x => x is JsonValue v && v.TryGetValue<string>(out var s) ? s : throw new InvalidDataException(key + " must list file names")).ToArray() ?? [];

    /// <summary>
    /// Reads and checks a pack (packs.md 3). <paramref name="file"/> gives a file of the pack by its
    /// path inside the pack (<c>pack.json</c>, <c>fixtures/patterns/x.json</c>), or null when there is
    /// none. Only the files the pack names are read. A pack that breaks a rule is refused whole.
    /// </summary>
    public static Pack Read(Func<string, byte[]?> file)
    {
        try
        {
            return ReadChecked(file);
        }
        catch (Exception e) when (e is not InvalidDataException)
        {
            throw new InvalidDataException("The pack could not be read: " + e.Message);
        }
    }

    static Pack ReadChecked(Func<string, byte[]?> file)
    {
        var files = new SortedDictionary<string, byte[]>(StringComparer.Ordinal);
        byte[]? Take(string name)
        {
            var bytes = file(name);
            if (bytes != null)
                files[name] = bytes;
            return bytes;
        }
        var manifest = Json(Take("pack.json") ?? throw new InvalidDataException("There is no pack.json"), "pack.json");
        if (manifest is not JsonObject)
            throw new InvalidDataException("pack.json is not an object");
        var id = Text(manifest, "id");
        if (!slug.IsMatch(id))
            throw new InvalidDataException("The pack id must be lower-case letters and digits joined by hyphens: " + id);
        if (Reserved.Contains(id))
            throw new InvalidDataException("The pack id is taken by the app's own library: " + id);
        var prefix = id + ".";
        var sources = Names(manifest, "sources").Select(s => s.Trim()).ToArray();
        if (sources.Length == 0 || sources.Any(s => s == ""))
            throw new InvalidDataException("The pack must name its sources");
        var sets = new List<Patterns.Set>();
        var ids = new HashSet<string>();
        foreach (var name in Names(manifest, "patterns"))
        {
            if (!fileName.IsMatch(name))
                throw new InvalidDataException("A pattern file must be a plain .json name: " + name);
            var set = Patterns.ReadSet(Json(Take(name) ?? throw new InvalidDataException("Missing " + name), name));
            foreach (var p in set.Patterns)
            {
                if (!p.Id.StartsWith(prefix, StringComparison.Ordinal) || !p.Name.StartsWith(prefix, StringComparison.Ordinal) || !ids.Add(p.Id))
                    throw new InvalidDataException($"Pattern {p.Id} must be named {prefix}… and listed once");
                if (p.Fixture != "" && (!p.Fixture.StartsWith("patterns/", StringComparison.Ordinal) || !fixtureName.IsMatch(p.Fixture[9..])
                        || Take("fixtures/" + p.Fixture) == null))
                    throw new InvalidDataException("Missing fixture " + p.Fixture);
            }
            sets.Add(set);
        }
        var breakers = new List<Breakers.Breaker>();
        foreach (var name in Names(manifest, "breakers"))
        {
            if (!fileName.IsMatch(name))
                throw new InvalidDataException("A breaker file must be a plain .json name: " + name);
            foreach (var b in Newsroom.Breakers.Read(Json(Take(name) ?? throw new InvalidDataException("Missing " + name), name), true))
            {
                if (!b.Id.StartsWith(prefix, StringComparison.Ordinal) || !ids.Add(b.Id))
                    throw new InvalidDataException($"Breaker {b.Id} must be named {prefix}… and listed once");
                if (fixtureName.IsMatch(b.Id + ".json"))
                    Take($"fixtures/breakers/{b.Id}.json");
                breakers.Add(b);
            }
        }
        return new(
            id,
            Text(manifest, "name"),
            Text(manifest, "version"),
            Text(manifest, "author"),
            Text(manifest, "about"),
            sources,
            sets,
            breakers,
            Newsroom.Lenses.ReadDomains(manifest["domains"], prefix),
            Newsroom.Lenses.ReadLenses(manifest["lenses"], prefix),
            files
        );
    }

    /// <summary>Reads a pack from a folder on disk.</summary>
    public static Pack ReadFolder(string folder) =>
        Read(name =>
        {
            var path = Path.Combine([folder, .. name.Split('/')]);
            return File.Exists(path) ? File.ReadAllBytes(path) : null;
        });
}

public sealed partial class Desk
{
    string PacksFolder => Path.Combine(Root, "packs");

    /// <summary>The packs the newsroom imported, by id. A pack whose folder no longer reads is left out.</summary>
    public List<Packs.Pack> ImportedPacks()
    {
        var packs = new List<Packs.Pack>();
        foreach (var id in Read("SELECT id FROM packs ORDER BY id", r => r.GetString(0)))
            try
            {
                packs.Add(Newsroom.Packs.ReadFolder(Path.Combine(PacksFolder, id)));
            }
            catch (InvalidDataException) { }
        return packs;
    }

    /// <summary>Every pack a case is searched with: those that come with the app, then the imported ones.</summary>
    public List<Packs.Pack> AllPacks() => [.. Newsroom.Packs.Builtin, .. ImportedPacks()];

    /// <summary>
    /// Checks a pack folder and copies the files it names into the memory folder, replacing an
    /// earlier version of the same pack (packs.md 6). Throws <see cref="InvalidDataException"/> when
    /// the pack breaks a rule or has the id of a pack that comes with the app.
    /// </summary>
    public Packs.Pack ImportPack(string folder)
    {
        var pack = Newsroom.Packs.ReadFolder(folder);
        if (Newsroom.Packs.Builtin.Any(b => b.Id == pack.Id))
            throw new InvalidDataException("A pack with this id comes with the app: " + pack.Id);
        var target = Path.Combine(PacksFolder, pack.Id);
        var temp = target + ".partial";
        if (Directory.Exists(temp))
            Directory.Delete(temp, true);
        foreach (var (name, bytes) in pack.Files)
        {
            var path = Path.Combine([temp, .. name.Split('/')]);
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            File.WriteAllBytes(path, bytes);
        }
        if (Directory.Exists(target))
            Directory.Delete(target, true);
        Directory.Move(temp, target);
        Exec(
            "INSERT INTO packs(id,name,version,author,about,sources) VALUES($p0,$p1,$p2,$p3,$p4,$p5) ON CONFLICT(id) DO UPDATE SET name=excluded.name,version=excluded.version,author=excluded.author,about=excluded.about,sources=excluded.sources,imported=CURRENT_TIMESTAMP",
            pack.Id, pack.Name, pack.Version, pack.Author, pack.About,
            new JsonArray(pack.Sources.Select(s => (JsonNode)s).ToArray()).ToJsonString()
        );
        return pack;
    }

    /// <summary>Forgets an imported pack and deletes its copy.</summary>
    public void RemovePack(string id)
    {
        Exec("DELETE FROM packs WHERE id=$p0", id);
        var folder = Path.Combine(PacksFolder, id);
        if (id != "" && !id.Contains('.') && !id.Contains('/') && !id.Contains('\\') && Directory.Exists(folder))
            Directory.Delete(folder, true);
    }

    /// <summary>
    /// Writes the newsroom's named patterns (generate.md 3) to a folder as a pack another newsroom
    /// can import (packs.md 7), and returns it as read back.
    /// </summary>
    public Packs.Pack ExportPack(string folder, string id, string name, string author, string about)
    {
        var patterns = new JsonArray();
        foreach (var p in NamedPatterns())
        {
            var copy = p.DeepClone().AsObject();
            var rest = p["id"]!.ToString()["named.".Length..];
            copy["id"] = id + "." + rest;
            copy["name"] = id + "." + rest;
            copy.Remove("fixture");
            patterns.Add(copy);
        }
        return WritePack(folder, id, name, author, about, ["Patterns named by the editors of " + author], patterns, "chain");
    }

    /// <summary>Writes a pack of one pattern file to a folder and reads it back (packs.md 7).</summary>
    internal static Packs.Pack WritePack(string folder, string id, string name, string author, string about, List<string> sources, JsonArray patterns, string kind)
    {
        var manifest = new JsonObject
        {
            ["id"] = id,
            ["name"] = name,
            ["version"] = "1",
            ["author"] = author,
            ["about"] = about,
            ["sources"] = new JsonArray(sources.Select(x => (JsonNode)x).ToArray()),
            ["patterns"] = patterns.Count > 0 ? new JsonArray("patterns.json") : new JsonArray(),
        };
        var options = new JsonSerializerOptions { WriteIndented = true, Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
        Directory.CreateDirectory(folder);
        File.WriteAllText(Path.Combine(folder, "pack.json"), manifest.ToJsonString(options).Replace("\r\n", "\n") + "\n", new UTF8Encoding(false));
        if (patterns.Count > 0)
            File.WriteAllText(
                Path.Combine(folder, "patterns.json"),
                new JsonObject { ["kind"] = kind, ["limit"] = 10, ["order"] = "score", ["patterns"] = patterns }.ToJsonString(options).Replace("\r\n", "\n") + "\n",
                new UTF8Encoding(false)
            );
        return Newsroom.Packs.ReadFolder(folder);
    }

    /// <summary>
    /// Asks the lenses' questions about a case's parties (packs.md 5.3) and adds them as follow-ups
    /// with no link. Parties named only in confidential sources are not asked about. Returns how
    /// many follow-ups were added.
    /// </summary>
    public int AskLenses(long caseId)
    {
        var confidential = Confidential();
        var usable = Connections.Usable(this);
        var sources = CaseSources(caseId).Where(s => !confidential.Contains(s)).ToHashSet();
        var context = Connections.Context(usable, sources, [], [], [], this);
        var fine = new Dictionary<long, string>();
        context.Fine = id => fine.TryGetValue(id, out var k) ? k : fine[id] = Fine(id);
        var packs = AllPacks();
        var questions = Lenses.Ask(
            context,
            [.. Lenses.All, .. packs.SelectMany(p => p.Lenses)],
            [.. Lenses.Domains, .. packs.SelectMany(p => p.Domains)]
        );
        var before = FollowUps(caseId).Count;
        foreach (var q in questions)
            AddFollowUp(caseId, 0, q.Text, q.Tool, q.Argument);
        return FollowUps(caseId).Count - before;
    }
}
