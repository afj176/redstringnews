using System.Diagnostics;
using System.IO.Compression;
using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>One file of an update: where it comes from, its size and its SHA-256.</summary>
public sealed record Asset(string Name, string Url, long Bytes, string Sha);

/// <summary>The newest release of the app (app), llama.cpp (llama) or audio.cpp (audio) (updates.md 3.7).</summary>
public sealed record Offer(
    string Kind,
    string Version,
    string Build,
    string Notes,
    string Page,
    string Published,
    Asset[] Packages
)
{
    public long Bytes => Packages.Sum(p => p.Bytes);

    /// <summary>False when the release has no build for this computer.</summary>
    public bool Fits => Packages.Length > 0;
}

/// <summary>What the last check found, kept in updates.json.</summary>
public sealed record Latest(string Checked, Offer[] Offers, string[] Failed)
{
    public static readonly Latest None = new("", [], []);

    public Offer? Of(string kind) => Offers.FirstOrDefault(o => o.Kind == kind);
}

/// <summary>Whether the llama.cpp in use can read a model, and the update that can (updates.md 2.5).</summary>
public sealed record Verdict(Need? Need, Offer? Offer, bool Unsupported, bool Offline)
{
    public static readonly Verdict Fine = new(null, null, false, false);
    public bool Ready => Need == null;
}

/// <summary>A model llama.cpp refused because it is too old for it.</summary>
public sealed class RuntimeTooOldException(Need need)
    : IOException($"llama.cpp {Runtimes.Active} can't read this model: it uses the {need.Name} {need.Kind}.")
{
    public Need Need { get; } = need;
}

/// <summary>Finding, downloading and installing updates for the app and its runtimes (updates.md).</summary>
public static class Updates
{
    public const string AppRepo = "afj176/redstringnews";
    public const string LlamaRepo = "ggml-org/llama.cpp";
    public const string AudioRepo = "0xShug0/audio.cpp";

    public static readonly HttpClient Web = CreateWeb();

    static HttpClient CreateWeb()
    {
        var client = new HttpClient { Timeout = Timeout.InfiniteTimeSpan };
        client.DefaultRequestHeaders.UserAgent.ParseAdd("RedStringNews/1.0");
        return client;
    }

    // ---- Versions (updates.md 1) --------------------------------------------------------

    public static int BuildNumber(string tag)
    {
        var m = Regex.Match(tag, @"^b(\d+)$");
        return m.Success && int.TryParse(m.Groups[1].Value, out var n) ? n : -1;
    }

    public static (int Major, int Minor, int Patch)? Version(string text)
    {
        var t = text.Trim();
        if (t.StartsWith('v') || t.StartsWith('V'))
            t = t[1..];
        var cut = t.IndexOfAny(['-', '+']);
        if (cut >= 0)
            t = t[..cut];
        var parts = t.Split('.');
        if (parts.Length > 3)
            return null;
        var n = new int[3];
        for (int i = 0; i < parts.Length; i++)
        {
            if (parts[i].Length == 0 || !parts[i].All(char.IsAsciiDigit) || !int.TryParse(parts[i], out n[i]))
                return null;
        }
        return (n[0], n[1], n[2]);
    }

    public static bool Newer(string a, string b) =>
        Version(a) is { } x && Version(b) is { } y && x.CompareTo(y) > 0;

    public static bool Offered(string kind, string current, string version, string build, string skipped) =>
        (kind == "llama" ? BuildNumber(build) > BuildNumber(current) : Newer(version, current))
        && !string.Equals(version, skipped, StringComparison.Ordinal);

    /// <summary>The app's own version, without build metadata.</summary>
    public static string AppVersion { get; } =
        (
            Assembly.GetEntryAssembly()?.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion
            ?? "0.0.0"
        ).Split('+')[0];

    /// <summary>A build that was not packaged by the release workflow: it never installs over itself.</summary>
    public static bool Development => Version(AppVersion) is (0, 0, 0) or null;

    /// <summary>How this copy was installed: installer, zip (Windows).</summary>
    public static string InstalledFrom
    {
        get
        {
            var programs = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "Programs",
                "Red String News"
            );
            return string.Equals(
                AppContext.BaseDirectory.TrimEnd('\\', '/'),
                programs.TrimEnd('\\', '/'),
                StringComparison.OrdinalIgnoreCase
            )
                ? "installer"
                : "zip";
        }
    }

    public static string AppAsset =>
        InstalledFrom == "installer" ? "RedStringNews-windows-x64-setup.exe" : "RedStringNews-windows-x64.zip";

    // ---- Release data (updates.md 3) ----------------------------------------------------

    /// <summary>The pinned packages renamed for a release, or none when one is missing or has no digest.</summary>
    public static Asset[]? Packages(IReadOnlyList<string> pinned, string pinnedTag, JsonNode release)
    {
        var tag = release["tag_name"]?.ToString() ?? "";
        var assets = release["assets"]?.AsArray() ?? [];
        var found = new List<Asset>();
        foreach (var name in pinned)
        {
            var wanted = name.Replace(pinnedTag, tag);
            var a = assets.FirstOrDefault(x => x?["name"]?.ToString() == wanted);
            var digest = a?["digest"]?.ToString() ?? "";
            if (a == null || !digest.StartsWith("sha256:"))
                return null;
            found.Add(
                new(
                    wanted,
                    a["browser_download_url"]?.ToString() ?? "",
                    (long?)a["size"] ?? 0,
                    digest["sha256:".Length..].ToLowerInvariant()
                )
            );
        }
        return [.. found];
    }

    public static Dictionary<string, string> Sums(string text)
    {
        if (text.StartsWith('﻿'))
            text = text[1..];
        var sums = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var raw in text.Split('\n'))
        {
            var m = Regex.Match(raw.Trim(), @"^([0-9a-fA-F]{64})\s+\*?(.+)$");
            if (m.Success)
                sums[m.Groups[2].Value.Trim()] = m.Groups[1].Value.ToLowerInvariant();
        }
        return sums;
    }

    static async Task<JsonNode> Api(string path, CancellationToken ct)
    {
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(TimeSpan.FromSeconds(30));
        using var request = new HttpRequestMessage(HttpMethod.Get, "https://api.github.com/repos/" + path);
        request.Headers.Accept.ParseAdd("application/vnd.github+json");
        using var reply = await Web.SendAsync(request, timeout.Token);
        reply.EnsureSuccessStatusCode();
        return JsonNode.Parse(await reply.Content.ReadAsStringAsync(timeout.Token))!;
    }

    static async Task<string> Text(string url, CancellationToken ct)
    {
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(TimeSpan.FromSeconds(30));
        return await Web.GetStringAsync(url, timeout.Token);
    }

    static string Notes(JsonNode release)
    {
        var body = (release["body"]?.ToString() ?? "").Replace("\r\n", "\n").Trim();
        return body.Length > 4000 ? body[..4000] + "…" : body;
    }

    static Offer Make(string kind, string version, string build, JsonNode release, Asset[]? packages) =>
        new(
            kind,
            version,
            build,
            Notes(release),
            release["html_url"]?.ToString() ?? "",
            release["published_at"]?.ToString() ?? "",
            packages ?? []
        );

    static Asset? AssetOf(JsonNode release, string name) =>
        release["assets"]?.AsArray().FirstOrDefault(a => a?["name"]?.ToString() == name) is { } a
            ? new(
                name,
                a["browser_download_url"]?.ToString() ?? "",
                (long?)a["size"] ?? 0,
                (a["digest"]?.ToString() ?? "").Replace("sha256:", "").ToLowerInvariant()
            )
            : null;

    static Asset[]? LlamaPackages(JsonNode buildRelease)
    {
        try
        {
            return Packages(Runtimes.For(Machine.Current).Select(p => p.Name).ToArray(), Runtimes.Build, buildRelease);
        }
        catch (PlatformNotSupportedException)
        {
            return null;
        }
    }

    /// <summary>The latest stable llama.cpp release and the build it points to (updates.md 3.2).</summary>
    public static async Task<Offer?> Llama(CancellationToken ct)
    {
        var stable = await Api(LlamaRepo + "/releases/latest", ct);
        if (AssetOf(stable, "nightly-tag.txt") is not { } pointer)
            return null;
        var build = (await Text(pointer.Url, ct)).Trim();
        if (BuildNumber(build) < 0)
            return null;
        var release = await Api(LlamaRepo + "/releases/tags/" + build, ct);
        return Make("llama", stable["tag_name"]!.ToString(), build, stable, LlamaPackages(release));
    }

    /// <summary>The newest llama.cpp build, stable or not (updates.md 3.3). Only for blocked models.</summary>
    public static async Task<Offer?> NewestLlama(CancellationToken ct)
    {
        var list = (await Api(LlamaRepo + "/releases?per_page=20", ct)).AsArray();
        var release = list.FirstOrDefault(r => BuildNumber(r?["tag_name"]?.ToString() ?? "") >= 0);
        if (release == null)
            return null;
        var build = release["tag_name"]!.ToString();
        return Make("llama", build, build, release, LlamaPackages(release));
    }

    public static async Task<Offer?> Audio(CancellationToken ct)
    {
        var release = await Api(AudioRepo + "/releases/latest", ct);
        var tag = release["tag_name"]!.ToString();
        var packages = AudioRuntimes.Pinned is { } b ? Packages([b.Asset], AudioRuntimes.Version, release) : null;
        return Make("audio", tag, tag, release, packages);
    }

    public static async Task<Offer?> App(CancellationToken ct)
    {
        var release = await Api(AppRepo + "/releases/latest", ct);
        var tag = release["tag_name"]!.ToString();
        Asset[]? packages = null;
        if (AssetOf(release, AppAsset) is { } file && AssetOf(release, "SHA256SUMS.txt") is { } sumsFile)
        {
            var sums = Sums(await Text(sumsFile.Url, ct));
            if (
                sums.TryGetValue(file.Name, out var sha)
                && (file.Sha.Length == 0 || file.Sha == sha)
            )
                packages = [file with { Sha = sha }];
        }
        return Make("app", tag, tag, release, packages);
    }

    // ---- Checking (updates.md 3.8) -------------------------------------------------------

    static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        WriteIndented = true,
    };

    public static Latest Load(string root)
    {
        try
        {
            var path = Path.Combine(root, "updates.json");
            return File.Exists(path)
                ? JsonSerializer.Deserialize<Latest>(File.ReadAllText(path), Json) ?? Latest.None
                : Latest.None;
        }
        catch (Exception e) when (e is IOException or JsonException or UnauthorizedAccessException)
        {
            return Latest.None;
        }
    }

    /// <summary>Ask GitHub for all three. A part that fails keeps what the last check found.</summary>
    public static async Task<Latest> Check(string root, Latest previous, CancellationToken ct)
    {
        var parts = new (string Kind, Func<CancellationToken, Task<Offer?>> Ask)[]
        {
            ("app", App),
            ("llama", Llama),
            ("audio", Audio),
        };
        var results = await Task.WhenAll(
            parts.Select(async p =>
            {
                try
                {
                    return (p.Kind, Offer: await p.Ask(ct), Failed: false);
                }
                catch (Exception e) when (e is HttpRequestException or JsonException or InvalidOperationException or NullReferenceException or OperationCanceledException && !ct.IsCancellationRequested)
                {
                    return (p.Kind, Offer: previous.Of(p.Kind), Failed: true);
                }
            })
        );
        ct.ThrowIfCancellationRequested();
        var found = new Latest(
            DateTime.UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ"),
            results.Where(r => r.Offer != null).Select(r => r.Offer!).ToArray(),
            results.Where(r => r.Failed).Select(r => r.Kind).ToArray()
        );
        var path = Path.Combine(root, "updates.json");
        await File.WriteAllTextAsync(path + ".tmp", JsonSerializer.Serialize(found, Json), ct);
        File.Move(path + ".tmp", path, true);
        return found;
    }

    /// <summary>True when the last check is missing, unreadable or at least 20 hours old.</summary>
    public static bool Due(string checkedAt) =>
        !DateTime.TryParse(
            checkedAt,
            null,
            System.Globalization.DateTimeStyles.AdjustToUniversal | System.Globalization.DateTimeStyles.AssumeUniversal,
            out var at
        ) || DateTime.UtcNow - at >= TimeSpan.FromHours(20);

    // ---- Models llama.cpp can't read (updates.md 2.5) ------------------------------------

    static readonly Dictionary<string, Verdict> verdicts = [];
    static Offer? stableCache;
    static DateTime stableAt;

    /// <summary>The verdict cached for this header and build, if Judge has run.</summary>
    public static Verdict? Known(Header header)
    {
        lock (verdicts)
            return verdicts.GetValueOrDefault(header + "|" + Runtimes.Active);
    }

    public static void Forget()
    {
        lock (verdicts)
            verdicts.Clear();
    }

    public static async Task<Verdict> Judge(string root, Header header, Latest latest, CancellationToken ct)
    {
        var key = header + "|" + Runtimes.Active;
        lock (verdicts)
            if (verdicts.TryGetValue(key, out var known) && !known.Offline)
                return known;
        var verdict = await Decide(root, header, latest, ct);
        lock (verdicts)
            verdicts[key] = verdict;
        return verdict;
    }

    static async Task<Verdict> Decide(string root, Header header, Latest latest, CancellationToken ct)
    {
        var active = Runtimes.Active;
        var need = Support.Check(header, await Support.For(root, active, ct));
        if (need == null)
            return Verdict.Fine;
        try
        {
            async Task<bool> Reads(Offer? o) =>
                o is { Fits: true }
                && BuildNumber(o.Build) > BuildNumber(active)
                && await Support.For(root, o.Build, ct) is { } s
                && Support.Check(header, s) == null;
            var stable = latest.Of("llama");
            if (stable == null || DateTime.UtcNow - stableAt > TimeSpan.FromHours(1))
            {
                stable = stableCache = await Llama(ct) ?? stable;
                stableAt = DateTime.UtcNow;
            }
            if (await Reads(stable))
                return new(need, stable, false, false);
            var newest = await NewestLlama(ct);
            if (await Reads(newest))
                return new(need, newest, false, false);
            return new(need, null, true, false);
        }
        catch (Exception e) when (e is HttpRequestException or JsonException or OperationCanceledException && !ct.IsCancellationRequested)
        {
            return new(need, null, false, true);
        }
    }

    // ---- Installing a runtime (updates.md 5) ---------------------------------------------

    /// <summary>Use the builds the settings name, when their folders are there (updates.md 5.1).</summary>
    public static void Activate(string root, Desk desk)
    {
        var llama = desk.Setting("llama-build");
        Runtimes.Active =
            llama.Length > 0 && File.Exists(Path.Combine(root, "runtime", Runtimes.Folder(Machine.Current, llama), Runtimes.Server))
                ? llama
                : Runtimes.Build;
        var audio = desk.Setting("audio-build");
        AudioRuntimes.Active =
            audio.Length > 0
            && AudioRuntimes.Pinned is { } b
            && File.Exists(Path.Combine(root, "runtime", (b with { Tag = audio }).Folder, AudioRuntimes.Server))
                ? audio
                : AudioRuntimes.Version;
    }

    /// <summary>Download, unpack and test a runtime build, then switch to it.</summary>
    public static async Task InstallRuntime(
        string root,
        Desk desk,
        Offer offer,
        Action<long, long> progress,
        Action<string> phase,
        CancellationToken ct
    )
    {
        if (!offer.Fits)
            throw new InvalidOperationException($"{offer.Version} has no build for this computer.");
        bool llama = offer.Kind == "llama";
        string exe;
        if (llama)
            exe = await Runtimes.Install(root, offer.Build, offer.Packages, progress, ct);
        else
        {
            var build = AudioRuntimes.Pinned! with
            {
                Tag = offer.Build,
                Asset = offer.Packages[0].Name,
                Bytes = offer.Packages[0].Bytes,
                Sha = offer.Packages[0].Sha,
            };
            exe = await AudioRuntimes.Install(root, build, offer.Packages[0].Url, progress, ct);
        }
        phase("Checking the new build…");
        if (!await Starts(exe, llama ? "--version" : "--help", ct))
        {
            Directory.Delete(Path.GetDirectoryName(exe)!, true);
            var name = llama ? "llama.cpp" : "audio.cpp";
            throw new IOException(
                $"{name} {offer.Build} did not start on this computer, so the app kept {(llama ? Runtimes.Active : AudioRuntimes.Active)}."
            );
        }
        phase($"Switching to {offer.Build}…");
        Switch(root, desk, offer.Kind, offer.Build);
    }

    /// <summary>Make a build the active one and keep the one before it (updates.md 5.2 steps 4-5).</summary>
    public static void Switch(string root, Desk desk, string kind, string build)
    {
        var active = kind == "llama" ? Runtimes.Active : AudioRuntimes.Active;
        desk.Set(kind + "-previous", active);
        desk.Set(kind + "-build", build);
        if (kind == "llama")
            Runtimes.Active = build;
        else
            AudioRuntimes.Active = build;
        Forget();
        Tidy(root, kind, [build, active]);
    }

    /// <summary>The previous build, when its folder is still there.</summary>
    public static string Previous(string root, Desk desk, string kind)
    {
        var previous = desk.Setting(kind + "-previous");
        if (previous.Length == 0 || previous == (kind == "llama" ? Runtimes.Active : AudioRuntimes.Active))
            return "";
        var folder = kind == "llama"
            ? Runtimes.Folder(Machine.Current, previous)
            : AudioRuntimes.Pinned is { } b ? (b with { Tag = previous }).Folder : "";
        return folder.Length > 0 && Directory.Exists(Path.Combine(root, "runtime", folder)) ? previous : "";
    }

    static void Tidy(string root, string kind, string[] keep)
    {
        var runtime = Path.Combine(root, "runtime");
        try
        {
            if (kind == "llama")
            {
                var m = Machine.Current;
                var kept = keep.Append(Runtimes.Build).Select(b => Runtimes.Folder(m, b)).ToHashSet(StringComparer.OrdinalIgnoreCase);
                var suffix = Runtimes.Folder(m, "")[0..];
                foreach (var dir in Directory.EnumerateDirectories(runtime, "b*"))
                {
                    var name = Path.GetFileName(dir);
                    // Only this machine's flavour (b{n}-cuda, b{n}-vulkan…) of other builds is removed.
                    if (Regex.IsMatch(name, @"^b\d+" + Regex.Escape(suffix) + "$") && !kept.Contains(name))
                        Directory.Delete(dir, true);
                }
                var folders = Directory.EnumerateDirectories(runtime, "b*").Select(Path.GetFileName).ToArray();
                var support = Path.Combine(runtime, "support");
                if (Directory.Exists(support))
                    foreach (var file in Directory.EnumerateFiles(support, "*.json"))
                    {
                        var tag = Path.GetFileNameWithoutExtension(file);
                        if (tag != Runtimes.Build && !folders.Any(f => f!.StartsWith(tag + "-")))
                            File.Delete(file);
                    }
            }
            else if (AudioRuntimes.Pinned is { } b)
            {
                var kept = keep.Append(AudioRuntimes.Version).Select(t => (b with { Tag = t }).Folder).ToHashSet(StringComparer.OrdinalIgnoreCase);
                foreach (var dir in Directory.EnumerateDirectories(runtime, "audio-*-" + b.Kind))
                    if (!kept.Contains(Path.GetFileName(dir)))
                        Directory.Delete(dir, true);
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }

    static async Task<bool> Starts(string exe, string arg, CancellationToken ct)
    {
        try
        {
            using var process = Process.Start(
                new ProcessStartInfo(exe, arg)
                {
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    RedirectStandardOutput = true,
                    RedirectStandardError = true,
                    WorkingDirectory = Path.GetDirectoryName(exe)!,
                }
            )!;
            ProcessLeash.Attach(process);
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
            timeout.CancelAfter(TimeSpan.FromSeconds(60));
            var output = process.StandardOutput.ReadToEndAsync(timeout.Token);
            var errors = process.StandardError.ReadToEndAsync(timeout.Token);
            try
            {
                await process.WaitForExitAsync(timeout.Token);
                await Task.WhenAll(output, errors);
            }
            catch (OperationCanceledException) when (!ct.IsCancellationRequested)
            {
                process.Kill(true);
                return false;
            }
            return process.ExitCode == 0;
        }
        catch (System.ComponentModel.Win32Exception)
        {
            return false;
        }
    }

    // ---- Installing the app (updates.md 6) -----------------------------------------------

    /// <summary>Download the app's package to {root}/updates and verify it. Returns its path.</summary>
    public static async Task<string> DownloadApp(string root, Offer offer, Action<long, long> progress, CancellationToken ct)
    {
        if (!offer.Fits)
            throw new InvalidOperationException("This release has no download for this computer.");
        var file = offer.Packages[0];
        var folder = Path.Combine(root, "updates");
        var target = Path.Combine(folder, file.Name);
        Directory.CreateDirectory(folder);
        foreach (var old in Directory.EnumerateFileSystemEntries(folder))
            if (!Path.GetFileName(old).StartsWith(file.Name, StringComparison.OrdinalIgnoreCase))
                try
                {
                    if (Directory.Exists(old))
                        Directory.Delete(old, true);
                    else
                        File.Delete(old);
                }
                catch (IOException) { }
        if (File.Exists(target) && new FileInfo(target).Length == file.Bytes && Sha(target) == file.Sha)
        {
            progress(file.Bytes, file.Bytes);
            return target;
        }
        File.Delete(target);
        await Models.Download(file.Url, target, file.Sha, file.Bytes, done => progress(done, file.Bytes), ct);
        return target;
    }

    /// <summary>The downloaded package, when it is there and verified.</summary>
    public static string? Downloaded(string root, Offer offer)
    {
        if (!offer.Fits)
            return null;
        var target = Path.Combine(root, "updates", offer.Packages[0].Name);
        return File.Exists(target) && new FileInfo(target).Length == offer.Packages[0].Bytes ? target : null;
    }

    static string Sha(string path)
    {
        using var stream = File.OpenRead(path);
        return Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(stream)).ToLowerInvariant();
    }

    /// <summary>Start the installer (or the swap script). The caller then quits the app.</summary>
    public static void StartInstall(string root, string package)
    {
        if (package.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
        {
            Process.Start(
                new ProcessStartInfo(package, "/SILENT /SP- /NOCANCEL /NORESTART /CLOSEAPPLICATIONS /RELAUNCH=yes")
                {
                    UseShellExecute = true,
                }
            );
            return;
        }
        // The zip: unpack beside the download, then swap it in once this process has ended.
        var stage = Path.Combine(root, "updates", "stage-" + Guid.NewGuid());
        ZipFile.ExtractToDirectory(package, stage);
        var top = Directory.GetFiles(stage, "RedString.exe", SearchOption.AllDirectories).FirstOrDefault()
            ?? throw new InvalidDataException("The download has no RedString.exe in it.");
        var source = Path.GetDirectoryName(top)!;
        var app = AppContext.BaseDirectory.TrimEnd('\\');
        var script = Path.Combine(root, "updates", "swap.cmd");
        File.WriteAllText(
            script,
            string.Join(
                "\r\n",
                "@echo off",
                ":wait",
                $"tasklist /FI \"PID eq {Environment.ProcessId}\" 2>nul | find \"{Environment.ProcessId}\" >nul && (timeout /t 1 /nobreak >nul & goto wait)",
                $"robocopy \"{source}\" \"{app}\" /E /IS /IT /NFL /NDL /NJH /NJS >nul",
                $"rmdir /s /q \"{stage}\"",
                $"start \"\" \"{Path.Combine(app, "RedString.exe")}\"",
                ""
            )
        );
        Process.Start(
            new ProcessStartInfo("cmd.exe", $"/c \"{script}\"")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                WindowStyle = ProcessWindowStyle.Hidden,
            }
        );
    }
}
