using System.Text.Json;
using System.Text.Json.Nodes;

namespace Newsroom;

/// <summary>How reading one place went. State: ok, slow (stopped early) or missing (not connected).</summary>
public sealed record PlaceReport(Place Place, string State, int Models, int New, long Bytes, bool Reread);

/// <summary>Where a look has got to (ui.md 11.9).</summary>
public sealed record LookProgress(string Current, int Done, int Total, int Folders);

/// <summary>
/// Finds the models on this computer and remembers what it found in {root}/models-found.json, so
/// the Library shows at once and a later look reads again only the places that changed
/// (models.md 2.6).
/// </summary>
public sealed class ModelFinder(string file)
{
    public static readonly TimeSpan SlowAfter = TimeSpan.FromSeconds(15);
    public static readonly TimeSpan SweepAgain = TimeSpan.FromHours(24);

    sealed class Entry
    {
        public Place Place = null!;
        public string State = "ok";
        public string Checked = "";
        public Dictionary<string, long> Dirs = new(StringComparer.OrdinalIgnoreCase);
        public List<StoreFile> Files = [];
    }

    sealed record Header(long Size, long Stamp, Gguf? Info);

    readonly Dictionary<string, Entry> places = new(StringComparer.OrdinalIgnoreCase);
    readonly Dictionary<string, Header> headers = new(StringComparer.OrdinalIgnoreCase);
    readonly Dictionary<string, Swept> sweeps = new(StringComparer.OrdinalIgnoreCase);
    readonly Dictionary<string, string> swept = new(StringComparer.OrdinalIgnoreCase);
    readonly object gate = new();

    /// <summary>Places read again in the last look, and model headers opened (for checks 3f).</summary>
    public int PlacesRead { get; private set; }
    public int HeadersRead { get; private set; }

    /// <summary>Model paths seen for the first time in the last look.</summary>
    public HashSet<string> New { get; } = new(StringComparer.OrdinalIgnoreCase);
    public List<PlaceReport> Reports { get; private set; } = [];

    // ---- Remembering ---------------------------------------------------------------------

    static JsonObject Save(Gguf g) =>
        new()
        {
            ["architecture"] = g.Architecture,
            ["name"] = g.Name,
            ["sizeLabel"] = g.SizeLabel,
            ["contextLength"] = g.ContextLength,
            ["layers"] = g.Layers,
            ["embedding"] = g.Embedding,
            ["heads"] = g.Heads,
            ["kvHeads"] = g.KvHeads,
            ["hasPooling"] = g.HasPooling,
            ["hasChatTemplate"] = g.HasChatTemplate,
            ["family"] = g.Family,
            ["tokenizer"] = g.Tokenizer,
            ["pretokenizer"] = g.Pretokenizer,
        };

    static Gguf? LoadGguf(JsonNode? n) =>
        n is JsonObject o
            ? new(
                (string?)o["architecture"] ?? "",
                (string?)o["name"] ?? "",
                (string?)o["sizeLabel"] ?? "",
                (long?)o["contextLength"] ?? 0,
                (long?)o["layers"] ?? 0,
                (long?)o["embedding"] ?? 0,
                (long?)o["heads"] ?? 0,
                (long?)o["kvHeads"] ?? 0,
                (bool?)o["hasPooling"] ?? false,
                (bool?)o["hasChatTemplate"] ?? false,
                (string?)o["family"] ?? "",
                (string?)o["tokenizer"] ?? "",
                (string?)o["pretokenizer"] ?? ""
            )
            : null;

    static JsonObject Save(Place p) =>
        new() { ["kind"] = p.Kind.ToString(), ["path"] = p.Path, ["auto"] = p.Auto, ["why"] = p.Why };

    static Place LoadPlace(JsonObject o) =>
        new(
            Enum.TryParse<PlaceKind>((string?)o["kind"], out var k) ? k : PlaceKind.Folder,
            (string?)o["path"] ?? "",
            (bool?)o["auto"] ?? false,
            (string?)o["why"] ?? ""
        );

    static JsonArray Strings(IEnumerable<string> s) => new(s.Select(x => (JsonNode)x).ToArray());

    public bool Loaded { get; private set; }

    /// <summary>The places earlier drive sweeps found, however old, to show before sweeping again.</summary>
    public List<Place> CachedPlaces()
    {
        lock (gate)
            return sweeps.Values.SelectMany(s => s.Places).ToList();
    }

    /// <summary>Reads what earlier looks found. A missing or unreadable file means nothing is known yet.</summary>
    public void Load()
    {
        lock (gate)
        {
            Loaded = true;
            places.Clear();
            headers.Clear();
            sweeps.Clear();
            swept.Clear();
            try
            {
                if (!File.Exists(file) || JsonNode.Parse(File.ReadAllText(file)) is not JsonObject root || (int?)root["version"] != 2)
                    return;
                foreach (var p in root["places"] as JsonArray ?? [])
                {
                    if (p is not JsonObject o || o["place"] is not JsonObject po)
                        continue;
                    var e = new Entry { Place = LoadPlace(po), State = (string?)o["state"] ?? "ok", Checked = (string?)o["checked"] ?? "" };
                    foreach (var (k, v) in o["dirs"] as JsonObject ?? [])
                        e.Dirs[k] = (long?)v ?? 0;
                    foreach (var f in o["files"] as JsonArray ?? [])
                        if (f is JsonObject fo)
                            e.Files.Add(
                                new(
                                    (string?)fo["path"] ?? "",
                                    (string?)fo["title"] ?? "",
                                    (string?)fo["publisher"] ?? "",
                                    (fo["projectors"] as JsonArray ?? []).Select(x => (string?)x ?? "").ToArray(),
                                    Enum.TryParse<PlaceKind>((string?)fo["kind"], out var fk) ? fk : e.Place.Kind
                                )
                            );
                    places[e.Place.Path] = e;
                }
                foreach (var (k, v) in root["headers"] as JsonObject ?? [])
                    if (v is JsonObject h)
                        headers[k] = new((long?)h["size"] ?? -1, (long?)h["stamp"] ?? -1, LoadGguf(h["gguf"]));
                foreach (var s in root["sweeps"] as JsonArray ?? [])
                {
                    if (s is not JsonObject so)
                        continue;
                    var r = (string?)so["root"] ?? "";
                    sweeps[r] = new(
                        r,
                        (so["places"] as JsonArray ?? []).OfType<JsonObject>().Select(LoadPlace).ToList(),
                        (so["suggestions"] as JsonArray ?? [])
                            .OfType<JsonObject>()
                            .Select(x => new Suggestion((string?)x["path"] ?? "", (int?)x["files"] ?? 0, (long?)x["bytes"] ?? 0))
                            .ToList(),
                        (int?)so["folders"] ?? 0,
                        (bool?)so["complete"] ?? false
                    );
                    swept[r] = (string?)so["checked"] ?? "";
                }
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException or FormatException or InvalidOperationException)
            {
                places.Clear();
                headers.Clear();
                sweeps.Clear();
                swept.Clear();
            }
        }
    }

    void Write()
    {
        var root = new JsonObject
        {
            ["version"] = 2,
            ["places"] = new JsonArray(
                places.Values.Select(e => (JsonNode)new JsonObject
                {
                    ["place"] = Save(e.Place),
                    ["state"] = e.State,
                    ["checked"] = e.Checked,
                    ["dirs"] = new JsonObject(e.Dirs.Select(d => KeyValuePair.Create(d.Key, (JsonNode?)d.Value))),
                    ["files"] = new JsonArray(
                        e.Files.Select(f => (JsonNode)new JsonObject
                        {
                            ["path"] = f.Path,
                            ["title"] = f.Title,
                            ["publisher"] = f.Publisher,
                            ["projectors"] = Strings(f.Projectors),
                            ["kind"] = f.Kind.ToString(),
                        }).ToArray()
                    ),
                }).ToArray()
            ),
            ["headers"] = new JsonObject(
                headers.Select(h => KeyValuePair.Create(
                    h.Key,
                    (JsonNode?)new JsonObject
                    {
                        ["size"] = h.Value.Size,
                        ["stamp"] = h.Value.Stamp,
                        ["gguf"] = h.Value.Info is { } g ? Save(g) : null,
                    }
                ))
            ),
            ["sweeps"] = new JsonArray(
                sweeps.Values.Select(s => (JsonNode)new JsonObject
                {
                    ["root"] = s.Root,
                    ["checked"] = swept.GetValueOrDefault(s.Root, ""),
                    ["complete"] = s.Complete,
                    ["folders"] = s.Folders,
                    ["places"] = new JsonArray(s.Places.Select(p => (JsonNode)Save(p)).ToArray()),
                    ["suggestions"] = new JsonArray(
                        s.Suggestions.Select(x => (JsonNode)new JsonObject { ["path"] = x.Path, ["files"] = x.Files, ["bytes"] = x.Bytes }).ToArray()
                    ),
                }).ToArray()
            ),
        };
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            var temp = file + ".tmp";
            File.WriteAllText(temp, root.ToJsonString());
            File.Move(temp, file, true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }

    // ---- Sweeping drives -----------------------------------------------------------------

    /// <summary>
    /// Sweeps each root that has not been swept completely in the last 24 hours (or every root when
    /// forced). Roots in <paramref name="patient"/> get no time limit.
    /// </summary>
    public List<Swept> Sweeps(IEnumerable<string> roots, bool force, ISet<string> patient, Action<LookProgress>? progress, CancellationToken ct)
    {
        var list = roots.ToList();
        var result = new List<Swept>();
        for (int i = 0; i < list.Count; i++)
        {
            var r = list[i];
            Swept? known;
            string when;
            lock (gate)
            {
                sweeps.TryGetValue(r, out known);
                when = swept.GetValueOrDefault(r, "");
            }
            if (
                !force
                && known is { Complete: true }
                && DateTimeOffset.TryParse(when, out var at)
                && DateTimeOffset.UtcNow - at < SweepAgain
            )
            {
                result.Add(known);
                continue;
            }
            if (!Directory.Exists(r))
                continue;
            var s = Stores.Sweep(
                r,
                Stores.SweepDepth,
                ct,
                patient.Contains(r) ? null : new Budget(SlowAfter),
                n => progress?.Invoke(new(r, i, list.Count, n))
            );
            lock (gate)
            {
                sweeps[r] = s;
                swept[r] = DateTimeOffset.UtcNow.ToString("O");
            }
            result.Add(s);
        }
        lock (gate)
            Write();
        return result;
    }

    // ---- Looking -------------------------------------------------------------------------

    static long FileStamp(string path)
    {
        var info = new FileInfo(path);
        var target = info.ResolveLinkTarget(true) as FileInfo ?? info;
        return new DateTimeOffset(target.LastWriteTimeUtc).ToUnixTimeMilliseconds();
    }

    static long FileSize(string path)
    {
        var info = new FileInfo(path);
        return (info.ResolveLinkTarget(true) as FileInfo ?? info).Length;
    }

    bool Unchanged(Entry e)
    {
        if (e.State != "ok" || e.Dirs.Count == 0)
            return false;
        foreach (var (dir, stamp) in e.Dirs)
            if (Stores.Stamp(dir) != stamp)
                return false;
        foreach (var f in e.Files)
        {
            try
            {
                if (!File.Exists(f.Path) || !headers.TryGetValue(f.Path, out var h) || h.Size != FileSize(f.Path) || h.Stamp != FileStamp(f.Path))
                    return false;
            }
            catch (Exception x) when (x is IOException or UnauthorizedAccessException)
            {
                return false;
            }
        }
        return true;
    }

    Gguf? Info(string path, long size, long stamp)
    {
        lock (gate)
            if (headers.TryGetValue(path, out var h) && h.Size == size && h.Stamp == stamp)
                return h.Info;
        HeadersRead++;
        var info = Gguf.Read(path);
        lock (gate)
            headers[path] = new(size, stamp, info);
        return info;
    }

    /// <summary>
    /// The models in what was found before, without touching the disk beyond checking that the
    /// files are still there. Used to show the Library at once while a look runs.
    /// </summary>
    public List<LocalModel> Remembered(IReadOnlyList<Place> plan, IEnumerable<string> imports)
    {
        var models = new List<LocalModel>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var chosen = new Place(PlaceKind.Imported, "", false, "chosen");
        lock (gate)
        {
            foreach (var place in plan)
                if (places.TryGetValue(place.Path, out var e))
                    foreach (var f in e.Files)
                        if (seen.Add(f.Path) && headers.TryGetValue(f.Path, out var h) && File.Exists(f.Path))
                            Add(models, place, f, h.Size, h.Info);
            foreach (var path in Imports(imports))
                if (seen.Add(path) && headers.TryGetValue(path, out var h) && File.Exists(path))
                    Add(models, chosen, new(path, LocalModel.Clean(path), "", Models.ProjectorsFor(path), PlaceKind.Imported), h.Size, h.Info);
        }
        Models.Remember(models);
        return models;
    }

    static string[] Imports(IEnumerable<string> imports) =>
        imports.Where(p => p.Trim().Length > 0).Select(p => Stores.Norm(p.Trim())).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();

    static void Add(List<LocalModel> models, Place place, StoreFile f, long size, Gguf? info)
    {
        if (info is { IsAudio: true, IsSpeech: false })
            return;
        var shards = Models.Shards(f.Path);
        long bytes = size;
        if (shards.Length > 1)
        {
            if (!shards.All(File.Exists))
                return;
            bytes = shards.Sum(FileSize);
        }
        var origin = f.Kind == place.Kind ? place : place with { Kind = f.Kind };
        models.Add(
            new(
                f.Path,
                f.Title,
                f.Publisher,
                origin.Origin,
                Gguf.Quant(f.Title),
                bytes,
                place.Kind == PlaceKind.Library,
                info,
                f.Projectors,
                place.Path
            )
        );
    }

    /// <summary>
    /// Reads every place in the plan (models.md 2.6): a place whose folders and files have not
    /// changed since the last look is not read again. Then the files the editor chose one by one.
    /// A file found in two places stays with the first. Added folders, and places in
    /// <paramref name="patient"/> excepted, stop after 15 seconds and are reported slow.
    /// </summary>
    public List<LocalModel> Look(
        IReadOnlyList<Place> plan,
        IEnumerable<string> imports,
        ISet<string> patient,
        Action<LookProgress, PlaceReport?>? progress,
        CancellationToken ct
    )
    {
        PlacesRead = 0;
        HeadersRead = 0;
        New.Clear();
        HashSet<string> before;
        lock (gate)
            before = new(places.Values.SelectMany(e => e.Files.Select(f => f.Path)), StringComparer.OrdinalIgnoreCase);
        bool first = before.Count == 0 && places.Count == 0;
        var models = new List<LocalModel>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var reports = new List<PlaceReport>();
        var all = plan.ToList();
        var imported = Imports(imports);
        int total = all.Count + (imported.Length > 0 ? 1 : 0);
        for (int i = 0; i < all.Count; i++)
        {
            ct.ThrowIfCancellationRequested();
            var place = all[i];
            progress?.Invoke(new(place.Path, i, total, 0), null);
            Entry? e;
            lock (gate)
                places.TryGetValue(place.Path, out e);
            if (!Directory.Exists(place.Path))
            {
                var r0 = new PlaceReport(place, "missing", 0, 0, 0, false);
                reports.Add(r0);
                progress?.Invoke(new(place.Path, i + 1, total, 0), r0);
                continue;
            }
            bool reread = false;
            if (e == null || e.Place.Kind != place.Kind || !Unchanged(e))
            {
                reread = true;
                PlacesRead++;
                var dirs = new Dictionary<string, long>(StringComparer.OrdinalIgnoreCase);
                var budget = place.Auto || patient.Contains(place.Path) ? null : new Budget(SlowAfter);
                var files = Stores.Read(place, dirs, budget);
                e = new Entry
                {
                    Place = place,
                    State = budget?.Expired == true ? "slow" : "ok",
                    Checked = DateTimeOffset.UtcNow.ToString("O"),
                    Dirs = dirs,
                    Files = files,
                };
                lock (gate)
                    places[place.Path] = e;
            }
            int count = 0, fresh = 0;
            long bytes = 0;
            foreach (var f in e.Files)
            {
                if (!seen.Add(f.Path))
                    continue;
                try
                {
                    if (!File.Exists(f.Path))
                        continue;
                    var size = FileSize(f.Path);
                    var info = Info(f.Path, size, FileStamp(f.Path));
                    var n = models.Count;
                    Add(models, place, f, size, info);
                    if (models.Count > n)
                    {
                        count++;
                        bytes += models[^1].Bytes;
                        if (!first && !before.Contains(f.Path))
                        {
                            fresh++;
                            New.Add(f.Path);
                        }
                    }
                }
                catch (Exception x) when (x is IOException or UnauthorizedAccessException) { }
            }
            var report = new PlaceReport(place, e.State, count, fresh, bytes, reread);
            reports.Add(report);
            progress?.Invoke(new(place.Path, i + 1, total, 0), report);
        }
        if (imported.Length > 0)
        {
            var chosen = new Place(PlaceKind.Imported, "", false, "chosen");
            foreach (var path in imported)
            {
                if (!seen.Add(path) || !File.Exists(path))
                    continue;
                try
                {
                    var size = FileSize(path);
                    Add(models, chosen, new(path, LocalModel.Clean(path), "", Models.ProjectorsFor(path), PlaceKind.Imported), size, Info(path, size, FileStamp(path)));
                }
                catch (Exception x) when (x is IOException or UnauthorizedAccessException) { }
            }
        }
        lock (gate)
        {
            // Places no longer in the plan, and headers of files no longer listed anywhere, are forgotten.
            var planned = new HashSet<string>(all.Select(p => p.Path), StringComparer.OrdinalIgnoreCase);
            foreach (var k in places.Keys.Where(k => !planned.Contains(k)).ToArray())
                places.Remove(k);
            var listed = new HashSet<string>(places.Values.SelectMany(p => p.Files.Select(f => f.Path)).Concat(imported), StringComparer.OrdinalIgnoreCase);
            foreach (var k in headers.Keys.Where(k => !listed.Contains(k)).ToArray())
                headers.Remove(k);
            Reports = reports;
            Write();
        }
        Models.Remember(models);
        return models;
    }
}
