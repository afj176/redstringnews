using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>Who keeps the models in a place. The order is the order places are shown and read in.</summary>
public enum PlaceKind
{
    Ollama,
    LMStudio,
    HuggingFace,
    Unsloth,
    Library,
    Folder,
    Imported,
}

/// <summary>A folder that holds models. Auto places are found; the others were added by hand.</summary>
public sealed record Place(PlaceKind Kind, string Path, bool Auto, string Why)
{
    public string Name =>
        Kind switch
        {
            PlaceKind.Ollama => "Ollama",
            PlaceKind.LMStudio => "LM Studio",
            PlaceKind.HuggingFace => "Hugging Face",
            PlaceKind.Unsloth => "Unsloth",
            PlaceKind.Library => "Red String",
            PlaceKind.Imported => "Files you chose",
            _ => Path,
        };

    /// <summary>The origin line under a model (ui.md 11.9).</summary>
    public string Origin =>
        Kind switch
        {
            PlaceKind.Ollama => "Ollama",
            PlaceKind.LMStudio => "LM Studio",
            PlaceKind.HuggingFace => "Hugging Face cache",
            PlaceKind.Unsloth => "Unsloth",
            PlaceKind.Library => "Downloaded",
            PlaceKind.Imported => "Imported",
            _ => "Added folder",
        };
}

/// <summary>A model file as a store lists it, before its header is read.</summary>
public sealed record StoreFile(string Path, string Title, string Publisher, string[] Projectors, PlaceKind Kind);

/// <summary>A folder with GGUF files that belongs to no app, seen while sweeping a drive.</summary>
public sealed record Suggestion(string Path, int Files, long Bytes);

/// <summary>A time limit for reading one place. Expired is set when reading stopped early.</summary>
public sealed class Budget(TimeSpan limit)
{
    readonly Stopwatch clock = Stopwatch.StartNew();
    public bool Expired { get; private set; }

    public bool Over()
    {
        if (clock.Elapsed > limit)
            Expired = true;
        return Expired;
    }
}

/// <summary>What one sweep of a drive or home folder turned up.</summary>
public sealed record Swept(string Root, List<Place> Places, List<Suggestion> Suggestions, int Folders, bool Complete);

/// <summary>
/// Where Ollama, LM Studio, Hugging Face and Unsloth keep their models, and how each lays them out
/// (models.md 2.6). Files are read where they are; nothing here writes, copies or moves a model.
/// </summary>
public static class Stores
{
    public const int SweepDepth = 4;
    public const int FolderDepth = 6;
    public const int StoreDepth = 6;

    static readonly StringComparer Paths = StringComparer.OrdinalIgnoreCase;

    /// <summary>Folder names a drive sweep never enters (compared ignoring case).</summary>
    public static readonly HashSet<string> Skipped = new(StringComparer.OrdinalIgnoreCase)
    {
        "Windows", "Program Files", "Program Files (x86)", "ProgramData", "$Recycle.Bin",
        "$WinREAgent", "System Volume Information", "Recovery", "PerfLogs", "AppData",
        "node_modules", "__pycache__", "site-packages", "venv", "Library", "System",
        "Applications", "private", "proc", "sys", "dev", "run", "snap", "boot", "etc", "usr",
        "bin", "sbin", "lib", "lib32", "lib64", "var", "tmp", "lost+found",
    };

    /// <summary>Hidden folders a sweep still enters, because apps keep models in them.</summary>
    public static readonly HashSet<string> HiddenAllowed = new(StringComparer.OrdinalIgnoreCase)
    {
        ".ollama", ".lmstudio", ".cache", ".unsloth", "huggingface", "hub", "lm-studio",
    };

    static readonly Regex Blob = new("^sha256-[0-9a-f]{64}$");

    static string Join(string a, params string[] rest) => System.IO.Path.Combine([a, .. rest]);

    static string? Env(Func<string, string?> env, string name)
    {
        var v = env(name)?.Trim().Trim('"', '\'');
        return string.IsNullOrEmpty(v) ? null : v;
    }

    /// <summary>
    /// The places each app keeps models in by default, by environment variable, or by its own
    /// settings, that exist on this computer. Order: Ollama, LM Studio, Hugging Face, Unsloth.
    /// </summary>
    public static List<Place> Known(Func<string, string?> env, string home, IEnumerable<string>? system = null)
    {
        var all = new List<Place>();
        // Ollama (Linux passes SystemOllama: where its packages keep the service's models)
        if (Env(env, "OLLAMA_MODELS") is { } om)
            all.Add(new(PlaceKind.Ollama, om, true, "OLLAMA_MODELS"));
        all.Add(new(PlaceKind.Ollama, Join(home, ".ollama", "models"), true, "default"));
        foreach (var s in system ?? [])
            all.Add(new(PlaceKind.Ollama, s, true, "system"));
        // LM Studio
        foreach (var lms in LmStudioHomes(home))
        {
            var custom = LmStudioDownloads(lms);
            all.Add(
                custom != null
                    ? new(PlaceKind.LMStudio, custom, true, "LM Studio settings")
                    : new(PlaceKind.LMStudio, Join(lms, "models"), true, "default")
            );
        }
        // Hugging Face (llama.cpp's -hf downloads use the same layout under LLAMA_CACHE)
        if (Env(env, "HF_HUB_CACHE") is { } hc)
            all.Add(new(PlaceKind.HuggingFace, hc, true, "HF_HUB_CACHE"));
        if (Env(env, "HUGGINGFACE_HUB_CACHE") is { } hc2)
            all.Add(new(PlaceKind.HuggingFace, hc2, true, "HUGGINGFACE_HUB_CACHE"));
        if (Env(env, "HF_HOME") is { } hh)
            all.Add(new(PlaceKind.HuggingFace, Join(hh, "hub"), true, "HF_HOME"));
        if (Env(env, "XDG_CACHE_HOME") is { } xc)
            all.Add(new(PlaceKind.HuggingFace, Join(xc, "huggingface", "hub"), true, "XDG_CACHE_HOME"));
        all.Add(new(PlaceKind.HuggingFace, Join(home, ".cache", "huggingface", "hub"), true, "default"));
        if (Env(env, "LLAMA_CACHE") is { } lc)
            all.Add(new(PlaceKind.HuggingFace, lc, true, "LLAMA_CACHE"));
        // Unsloth Studio
        var studio =
            Env(env, "UNSLOTH_STUDIO_HOME")
            ?? Env(env, "STUDIO_HOME")
            ?? (Env(env, "UNSLOTH_HOME") is { } uh ? Join(uh, "studio") : null)
            ?? Join(home, ".unsloth", "studio");
        all.Add(new(PlaceKind.Unsloth, Join(studio, "exports"), true, "Unsloth Studio"));
        all.Add(new(PlaceKind.Unsloth, Join(studio, "outputs"), true, "Unsloth Studio"));
        all.Add(new(PlaceKind.Unsloth, Join(studio, "cache", "huggingface", "hub"), true, "Unsloth Studio"));
        return Distinct(all.Where(p => Directory.Exists(p.Path) && (p.Kind != PlaceKind.Ollama || IsOllama(p.Path))));
    }

    /// <summary>Where Linux packages put Ollama's service user's models.</summary>
    public static readonly string[] SystemOllama =
    [
        "/usr/share/ollama/.ollama/models",
        "/var/lib/ollama/.ollama/models",
        "/var/lib/ollama/models",
        "/var/lib/ollama",
    ];

    public static List<Place> Distinct(IEnumerable<Place> places)
    {
        var seen = new HashSet<string>(Paths);
        var result = new List<Place>();
        foreach (var p in places)
            if (seen.Add(Norm(p.Path)))
                result.Add(p);
        return result;
    }

    public static string Norm(string path)
    {
        try
        {
            return System.IO.Path.TrimEndingDirectorySeparator(System.IO.Path.GetFullPath(path));
        }
        catch (Exception e) when (e is ArgumentException or NotSupportedException or PathTooLongException)
        {
            return path;
        }
    }

    /// <summary>LM Studio's home folders: the one its pointer file names, then its old and new defaults.</summary>
    public static List<string> LmStudioHomes(string home)
    {
        var homes = new List<string>();
        var pointer = Join(home, ".lmstudio-home-pointer");
        try
        {
            if (File.Exists(pointer))
            {
                var named = File.ReadAllText(pointer).Trim().TrimStart('﻿').Trim();
                if (named.Length > 0)
                    homes.Add(named);
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        homes.Add(Join(home, ".cache", "lm-studio"));
        homes.Add(Join(home, ".lmstudio"));
        return homes.Where(Directory.Exists).Distinct(Paths).ToList();
    }

    /// <summary>The downloads folder LM Studio's settings name, if any.</summary>
    public static string? LmStudioDownloads(string lmHome)
    {
        try
        {
            var file = Join(lmHome, "settings.json");
            if (!File.Exists(file))
                return null;
            var text = File.ReadAllText(file).TrimStart('﻿');
            return JsonNode.Parse(text)?["downloadsFolder"] is JsonValue v
                && v.TryGetValue<string>(out var folder)
                && folder.Trim().Length > 0
                ? folder.Trim()
                : null;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException)
        {
            return null;
        }
    }

    public static bool IsOllama(string dir) =>
        Directory.Exists(Join(dir, "blobs"))
        && (Directory.Exists(Join(dir, "manifests")) || Directory.Exists(Join(dir, "manifests-v2")));

    static bool IsHub(string dir)
    {
        try
        {
            return Directory.EnumerateDirectories(dir, "models--*").Any();
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    // ---- Reading a place ---------------------------------------------------------------

    /// <summary>
    /// The model files in a place, sorted by path (ordinal, ignoring case). Every folder walked is
    /// added to <paramref name="dirs"/> with its last-write time, so a later look can tell whether
    /// anything changed.
    /// </summary>
    public static List<StoreFile> Read(Place place, IDictionary<string, long> dirs, Budget? budget = null)
    {
        if (!Directory.Exists(place.Path))
            return [];
        return place.Kind switch
        {
            PlaceKind.Ollama => Ollama(place.Path, dirs),
            PlaceKind.HuggingFace => Hub(place.Path, dirs),
            PlaceKind.Unsloth when IsHub(place.Path) => Hub(place.Path, dirs, unsloth: true),
            PlaceKind.LMStudio => Files(place, StoreDepth, dirs, budget, publisher: true),
            PlaceKind.Library => Files(place, StoreDepth, dirs, budget, publisher: true),
            PlaceKind.Unsloth => Files(place, StoreDepth, dirs, budget, publisher: false),
            _ => Files(place, FolderDepth, dirs, budget, publisher: false),
        };
    }

    public static long Stamp(string path)
    {
        try
        {
            return new DateTimeOffset(Directory.GetLastWriteTimeUtc(path)).ToUnixTimeMilliseconds();
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException)
        {
            return 0;
        }
    }

    static IEnumerable<string> Children(string dir)
    {
        try
        {
            return Directory.EnumerateDirectories(dir).ToArray();
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return [];
        }
    }

    static IEnumerable<string> Ggufs(string dir)
    {
        try
        {
            return Directory
                .EnumerateFiles(dir)
                .Where(f => f.EndsWith(".gguf", StringComparison.OrdinalIgnoreCase))
                .Where(f => (File.GetAttributes(f) & FileAttributes.System) == 0)
                .ToArray();
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return [];
        }
    }

    /// <summary>Every *.gguf at most <paramref name="depth"/> folders below <paramref name="root"/>.</summary>
    static List<string> Walk(string root, int depth, IDictionary<string, long> dirs, Budget? budget)
    {
        var files = new List<string>();
        void Visit(string dir, int level)
        {
            if (budget?.Over() == true)
                return;
            dirs[dir] = Stamp(dir);
            files.AddRange(Ggufs(dir));
            if (level >= depth)
                return;
            foreach (var child in Children(dir))
            {
                var name = System.IO.Path.GetFileName(child);
                if (name.StartsWith(".unsloth_gguf_convert_", StringComparison.OrdinalIgnoreCase))
                    continue;
                Visit(child, level + 1);
            }
        }
        Visit(root, 0);
        return files;
    }

    static List<StoreFile> Files(Place place, int depth, IDictionary<string, long> dirs, Budget? budget, bool publisher)
    {
        var files = Walk(place.Path, depth, dirs, budget);
        return files
            .Where(Models.IsEntry)
            .OrderBy(f => f, Paths)
            .Select(f =>
            {
                var rel = System.IO.Path.GetRelativePath(place.Path, f).Split('\\', '/');
                var who = publisher && rel.Length > 1 ? rel[0] : "";
                if (place.Kind == PlaceKind.Library)
                    who = who.Split('_')[0];
                return new StoreFile(f, LocalModel.Clean(f), who, Models.ProjectorsFor(f), place.Kind);
            })
            .ToList();
    }

    /// <summary>A Hugging Face hub cache: models--{org}--{name}/snapshots/{rev}/…/*.gguf.</summary>
    public static List<StoreFile> Hub(string hub, IDictionary<string, long> dirs, bool unsloth = false)
    {
        var found = new List<StoreFile>();
        dirs[hub] = Stamp(hub);
        foreach (var repo in Children(hub).OrderBy(d => d, Paths))
        {
            var m = Regex.Match(System.IO.Path.GetFileName(repo), "^models--([^\\\\/]+?)--(.+)$");
            if (!m.Success)
                continue;
            var org = m.Groups[1].Value;
            var snapshots = Join(repo, "snapshots");
            dirs[repo] = Stamp(repo);
            if (!Directory.Exists(snapshots))
                continue;
            foreach (var file in Walk(snapshots, 5, dirs, null).Where(Models.IsEntry).OrderBy(f => f, Paths))
                found.Add(
                    new(
                        file,
                        LocalModel.Clean(file),
                        org,
                        Models.ProjectorsFor(file),
                        unsloth || org.Equals("unsloth", StringComparison.OrdinalIgnoreCase)
                            ? PlaceKind.Unsloth
                            : PlaceKind.HuggingFace
                    )
                );
        }
        return found;
    }

    // ---- Ollama --------------------------------------------------------------------------

    const string ModelLayer = "application/vnd.ollama.image.model";
    const string ProjectorLayer = "application/vnd.ollama.image.projector";
    const string TensorLayer = "application/vnd.ollama.image.tensor";
    const string ListType = "application/vnd.ollama.manifest.list.v2+json";

    public static string BlobPath(string models, string digest) =>
        Join(models, "blobs", digest.Replace(':', '-'));

    static JsonObject? Json(string path)
    {
        try
        {
            return File.Exists(path) ? JsonNode.Parse(File.ReadAllText(path)) as JsonObject : null;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException)
        {
            return null;
        }
    }

    static string Str(JsonNode? n) => n is JsonValue v && v.TryGetValue<string>(out var s) ? s : "";

    /// <summary>
    /// Models named by Ollama's manifests (both the manifests and manifests-v2 trees), each pointing
    /// at its GGUF weight blob. Safetensors models, cloud models and split weights are skipped.
    /// </summary>
    public static List<StoreFile> Ollama(string models, IDictionary<string, long> dirs)
    {
        var named = new List<(string Name, string Publisher, string Blob, string[] Projectors)>();
        foreach (var tree in new[] { "manifests-v2", "manifests" })
        {
            var top = Join(models, tree);
            if (!Directory.Exists(top))
                continue;
            dirs[top] = Stamp(top);
            foreach (var host in Children(top).OrderBy(d => d, Paths))
            {
                dirs[host] = Stamp(host);
                foreach (var ns in Children(host).OrderBy(d => d, Paths))
                {
                    dirs[ns] = Stamp(ns);
                    foreach (var model in Children(ns).OrderBy(d => d, Paths))
                    {
                        dirs[model] = Stamp(model);
                        string[] tags;
                        try
                        {
                            tags = Directory.EnumerateFiles(model).ToArray();
                        }
                        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                        {
                            continue;
                        }
                        foreach (var tag in tags.OrderBy(t => t, Paths))
                        {
                            var hostName = Uri.UnescapeDataString(System.IO.Path.GetFileName(host));
                            var space = System.IO.Path.GetFileName(ns);
                            var name =
                                (hostName is "registry.ollama.ai" or "ollama.com" ? "" : hostName + "/")
                                + (space == "library" ? "" : space + "/")
                                + System.IO.Path.GetFileName(model)
                                + ":"
                                + System.IO.Path.GetFileName(tag);
                            if (Manifest(models, tag) is { } m)
                                named.Add((name, space == "library" ? "" : space, m.Blob, m.Projectors));
                        }
                    }
                }
            }
        }
        var byName = new HashSet<string>(StringComparer.Ordinal);
        var byBlob = new HashSet<string>(Paths);
        return named
            .OrderBy(n => n.Name, StringComparer.OrdinalIgnoreCase)
            .Where(n => byName.Add(n.Name) && byBlob.Add(n.Blob))
            .Select(n => new StoreFile(n.Blob, n.Name, n.Publisher, n.Projectors, PlaceKind.Ollama))
            .ToList();
    }

    /// <summary>The GGUF weight and projector a manifest points at, or null when it has no usable GGUF.</summary>
    public static (string Blob, string[] Projectors)? Manifest(string models, string file)
    {
        var m = Json(file);
        if (m == null)
            return null;
        if (Str(m["mediaType"]) == ListType)
        {
            JsonObject? chosen = null;
            foreach (var child in m["manifests"] as JsonArray ?? [])
            {
                if (child is not JsonObject c)
                    continue;
                var format = Str(c["format"]);
                var runner = Str(c["runner"]);
                if (format != "gguf" && runner is not ("llamacpp" or "ggml"))
                    continue;
                chosen = c["layers"] is JsonArray ? c : Json(BlobPath(models, Str(c["digest"])));
                if (chosen != null)
                    break;
            }
            if (chosen == null)
                return null;
            m = chosen;
        }
        if (Str(m["format"]) == "safetensors")
            return null;
        var layers = (m["layers"] as JsonArray ?? []).OfType<JsonObject>().ToArray();
        if (layers.Any(l => Str(l["mediaType"]) == TensorLayer))
            return null;
        var weights = layers.Where(l => Str(l["mediaType"]) == ModelLayer).ToArray();
        if (weights.Length != 1)
            return null;
        if (m["config"] is JsonObject config && Json(BlobPath(models, Str(config["digest"]))) is { } cfg)
        {
            if (Str(cfg["remote_host"]).Length > 0 || Str(cfg["remote_model"]).Length > 0)
                return null;
            if (Str(cfg["model_format"]) == "safetensors")
                return null;
        }
        var digest = Str(weights[0]["digest"]).Replace(':', '-');
        if (!Blob.IsMatch(digest))
            return null;
        var blob = BlobPath(models, digest);
        if (!IsGguf(blob))
            return null;
        var projectors = layers
            .Where(l => Str(l["mediaType"]) == ProjectorLayer)
            .Select(l => BlobPath(models, Str(l["digest"])))
            .Where(File.Exists)
            .ToArray();
        return (blob, projectors);
    }

    public static bool IsGguf(string path)
    {
        try
        {
            using var f = File.OpenRead(path);
            Span<byte> magic = stackalloc byte[4];
            return f.Read(magic) == 4 && magic.SequenceEqual("GGUF"u8);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    // ---- Sweeping a drive ----------------------------------------------------------------

    /// <summary>
    /// Looks through <paramref name="root"/>, at most <paramref name="depth"/> folders deep, for the
    /// folders apps keep models in, and for folders of GGUF files that belong to no app. System,
    /// code and hidden folders are skipped, and links are not followed. Stops early, with Complete
    /// false, when the budget runs out.
    /// </summary>
    public static Swept Sweep(string root, int depth, CancellationToken ct, Budget? budget = null, Action<int>? folders = null)
    {
        var places = new List<Place>();
        var suggestions = new List<Suggestion>();
        int count = 0;
        bool complete = true;
        var why = "found in " + root;
        void Visit(string dir, int level)
        {
            ct.ThrowIfCancellationRequested();
            if (budget?.Over() == true)
            {
                complete = false;
                return;
            }
            count++;
            if (count % 200 == 0)
                folders?.Invoke(count);
            var name = System.IO.Path.GetFileName(System.IO.Path.TrimEndingDirectorySeparator(dir));
            if (IsOllama(dir))
            {
                places.Add(new(PlaceKind.Ollama, dir, true, why));
                return;
            }
            if (IsHub(dir))
            {
                places.Add(new(PlaceKind.HuggingFace, dir, true, why));
                return;
            }
            if (name.Equals(".unsloth", StringComparison.OrdinalIgnoreCase))
            {
                foreach (var sub in new[] { "exports", "outputs" })
                    if (Directory.Exists(Join(dir, "studio", sub)))
                        places.Add(new(PlaceKind.Unsloth, Join(dir, "studio", sub), true, why));
                return;
            }
            if (name is ".lmstudio" or "lm-studio" or "lmstudio" or "LM Studio" && Directory.Exists(Join(dir, "models")))
            {
                places.Add(new(PlaceKind.LMStudio, LmStudioDownloads(dir) ?? Join(dir, "models"), true, why));
                return;
            }
            var ggufs = Ggufs(dir).Where(Models.IsEntry).ToArray();
            if (ggufs.Length > 0 && level > 0)
            {
                long bytes = 0;
                foreach (var g in ggufs)
                    try
                    {
                        bytes += new FileInfo(g).Length;
                    }
                    catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
                suggestions.Add(new(dir, ggufs.Length, bytes));
                return;
            }
            if (level >= depth)
                return;
            string[] children;
            try
            {
                children = new DirectoryInfo(dir)
                    .EnumerateDirectories()
                    .Where(d => (d.Attributes & (FileAttributes.ReparsePoint | FileAttributes.System)) == 0)
                    .Select(d => d.FullName)
                    .OrderBy(d => d, Paths)
                    .ToArray();
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                return;
            }
            foreach (var child in children)
            {
                var n = System.IO.Path.GetFileName(child);
                if (Skipped.Contains(n))
                    continue;
                if (n.StartsWith('.') && !HiddenAllowed.Contains(n))
                    continue;
                Visit(child, level + 1);
            }
        }
        Visit(root, 0);
        folders?.Invoke(count);
        return new(root, places, suggestions, count, complete);
    }

    /// <summary>
    /// The places to read, in the order they are shown: Ollama, LM Studio, Hugging Face, Unsloth
    /// (known ones before swept ones), then Red String's downloads, then added folders in the order
    /// they were added. A path listed twice keeps its first entry; hidden automatic places are left out.
    /// </summary>
    public static List<Place> Plan(string library, IEnumerable<Place> known, IEnumerable<Place> swept, IEnumerable<string> added, IEnumerable<string> hidden)
    {
        var hide = new HashSet<string>(hidden.Select(Norm), Paths);
        var auto = known.Concat(swept).Where(p => !hide.Contains(Norm(p.Path))).ToList();
        var ordered = new List<Place>();
        foreach (var kind in new[] { PlaceKind.Ollama, PlaceKind.LMStudio, PlaceKind.HuggingFace, PlaceKind.Unsloth })
            ordered.AddRange(auto.Where(p => p.Kind == kind));
        ordered.Add(new(PlaceKind.Library, library, true, "Red String downloads"));
        ordered.AddRange(added.Where(a => a.Trim().Length > 0).Select(a => new Place(PlaceKind.Folder, a.Trim(), false, "added")));
        return Distinct(ordered.Select(p => p with { Path = Norm(p.Path) }));
    }
}
