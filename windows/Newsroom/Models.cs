using System.Diagnostics;
using System.IO.Compression;
using System.Net.Http.Json;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

public sealed record Part(string Name, long Bytes, string Hash);

public sealed record Weight(string Name, string Revision, Part[] Parts)
{
    public long Bytes => Parts.Sum(p => p.Bytes);
    public string Quant => Gguf.Quant(Name);
}

public sealed record HubRepo(string Id, long Downloads, long Likes, string Updated, string Task);

public sealed record HubFiles(Weight[] Weights, Weight[] Projectors);

public sealed record Progress(string File, long Done, long Total);

public sealed record Reply(string Text, double TokensPerSecond, int Tokens);

public enum EngineState
{
    Idle,
    Loading,
    Ready,
}

public sealed class Models(string root) : IDisposable
{
    public const string RuntimeBuild = Runtimes.Build;
    static readonly HttpClient web = CreateWeb();

    static HttpClient CreateWeb()
    {
        var client = new HttpClient { Timeout = Timeout.InfiniteTimeSpan };
        client.DefaultRequestHeaders.UserAgent.ParseAdd("RedStringNews/1.0");
        return client;
    }

    readonly HttpClient local = new(
        new HttpClientHandler { AllowAutoRedirect = false, UseProxy = false }
    )
    {
        Timeout = Timeout.InfiniteTimeSpan,
    };
    readonly Queue<string> console = new();
    Process? server;
    string loaded = "";
    string endpoint = "";
    public string Projector { get; set; } = "";
    /// <summary>Why the GPU is not in use, when the runtime turned out not to support it.</summary>
    public static string GpuProblem { get; private set; } = "";
    public string Backend => GpuProblem.Length > 0 ? "cpu" : Machine.Current.Backend;
    public int Context { get; set; } = 8192;

    /// <summary>Layers to offload to the GPU. Null lets llama.cpp decide.</summary>
    public int? GpuLayers { get; set; }
    public EngineState State { get; private set; }
    public string LoadedModel { get; private set; } = "";

    /// <summary>Raised from any thread when the engine state or console changes.</summary>
    public event Action? Changed;
    public string Library => Path.Combine(root, "models");

    public string[] Console()
    {
        lock (console)
            return console.ToArray();
    }

    void Print(string line)
    {
        lock (console)
        {
            console.Enqueue(line);
            while (console.Count > 400)
                console.Dequeue();
        }
        Changed?.Invoke();
    }

    void Enter(EngineState state, string model = "")
    {
        State = state;
        LoadedModel = model;
        Changed?.Invoke();
    }

    static string Bundled => Path.Combine(AppContext.BaseDirectory, "runtime", Runtimes.Server);

    string Installation =>
        Path.Combine(root, "runtime", Runtimes.Folder(Machine.Current), Runtimes.Server);

    public bool RuntimeInstalled => File.Exists(Bundled) || File.Exists(Installation);
    public static long RuntimeBytes => Runtimes.For(Machine.Current).Sum(p => p.Bytes);

    static readonly EnumerationOptions walk = new()
    {
        RecurseSubdirectories = true,
        IgnoreInaccessible = true,
        AttributesToSkip = FileAttributes.System,
    };

    static bool IsProjector(string path) =>
        Path.GetFileName(path).Contains("mmproj", StringComparison.OrdinalIgnoreCase);

    /// <summary>Quantization matrices and draft heads ship beside weights but cannot run alone.</summary>
    static bool IsHelper(string path) =>
        Regex.IsMatch(Path.GetFileName(path), @"^(imatrix|mtp)[-_.]", RegexOptions.IgnoreCase);

    /// <summary>Standalone weights and the first shard of split weights.</summary>
    static bool IsEntry(string path)
    {
        if (IsProjector(path) || IsHelper(path))
            return false;
        var shard = Regex.Match(path, @"-(\d{5})-of-\d{5}\.gguf$", RegexOptions.IgnoreCase);
        return !shard.Success || shard.Groups[1].Value == "00001";
    }

    public IEnumerable<string> Installed() =>
        Directory.Exists(Library)
            ? Directory.EnumerateFiles(Library, "*.gguf", walk).Where(IsEntry)
            : [];

    public static IEnumerable<string> Cached()
    {
        var hfHome = Environment.GetEnvironmentVariable("HF_HOME")
            ?? Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),
                ".cache",
                "huggingface"
            );
        var cache = Environment.GetEnvironmentVariable("HF_HUB_CACHE")
            ?? Path.Combine(hfHome, "hub");
        if (!Directory.Exists(cache))
            return [];
        return Directory
            .EnumerateFiles(cache, "*.gguf", walk)
            .Where(p => IsEntry(p) && File.Exists(p));
    }

    static long Length(string path)
    {
        var file = new FileInfo(path);
        return file.ResolveLinkTarget(true) is FileInfo target ? target.Length : file.Length;
    }

    static string[] Shards(string path)
    {
        var m = Regex.Match(path, @"^(.*)-00001-of-(\d{5})\.gguf$", RegexOptions.IgnoreCase);
        return m.Success
            ? Enumerable
                .Range(1, int.Parse(m.Groups[2].Value))
                .Select(i => $"{m.Groups[1].Value}-{i:00000}-of-{m.Groups[2].Value}.gguf")
                .ToArray()
            : [path];
    }

    public static string[] ProjectorsFor(string model)
    {
        var dir = Path.GetDirectoryName(model);
        return Directory.Exists(dir)
            ? Directory.EnumerateFiles(dir, "*.gguf").Where(IsProjector).Order().ToArray()
            : [];
    }

    /// <summary>Scan disk for usable weights. Reads headers, so call it off the UI thread.</summary>
    public List<LocalModel> Scan(IEnumerable<string> imports)
    {
        var library = Path.GetFullPath(Library) + Path.DirectorySeparatorChar;
        var result = new List<LocalModel>();
        foreach (
            var path in Installed()
                .Concat(Cached())
                .Concat(imports)
                .Where(File.Exists)
                .Distinct(StringComparer.OrdinalIgnoreCase)
        )
        {
            try
            {
                var shards = Shards(path);
                if (!shards.All(File.Exists))
                    continue;
                var managed = Path.GetFullPath(path)
                    .StartsWith(library, StringComparison.OrdinalIgnoreCase);
                var hub = Regex.Match(path, @"models--([^\\/]+?)--([^\\/]+)");
                var publisher = hub.Success ? hub.Groups[1].Value : "";
                if (managed)
                    publisher = Path.GetRelativePath(library, path)
                        .Split('\\', '/')[0]
                        .Split('_')[0];
                result.Add(
                    new(
                        path,
                        LocalModel.Clean(path),
                        publisher,
                        managed ? "Downloaded" : hub.Success ? "Hugging Face cache" : "Imported",
                        Gguf.Quant(LocalModel.Clean(path)),
                        shards.Sum(Length),
                        managed,
                        Gguf.Read(path),
                        ProjectorsFor(path)
                    )
                );
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }
        return result;
    }

    /// <summary>Delete a weight the app downloaded. Files outside the library are refused.</summary>
    public void Delete(LocalModel model)
    {
        if (!model.Managed)
            throw new InvalidOperationException(
                "Only weights downloaded by the app can be deleted."
            );
        if (LoadedModel == model.Path)
            Stop();
        foreach (var shard in Shards(model.Path))
            File.Delete(shard);
    }

    public static async Task<HubRepo[]> Search(string term, CancellationToken ct)
    {
        var url =
            "https://huggingface.co/api/models?filter=gguf&sort=downloads&direction=-1&limit=40&search="
            + Uri.EscapeDataString(term.Trim());
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(TimeSpan.FromSeconds(30));
        var rows = await web.GetFromJsonAsync<JsonArray>(url, timeout.Token);
        return rows!
            .Select(r => new HubRepo(
                r!["id"]!.ToString(),
                (long?)r["downloads"] ?? 0,
                (long?)r["likes"] ?? 0,
                (r["lastModified"] ?? r["createdAt"])?.ToString() ?? "",
                r["pipeline_tag"]?.ToString() ?? ""
            ))
            .ToArray();
    }

    static string Repo(string repo)
    {
        if (!Regex.IsMatch(repo, @"^[\w-][\w.-]*/[\w-][\w.-]*$"))
            throw new ArgumentException("Select a Hugging Face repository.");
        return repo;
    }

    public static async Task<HubFiles> Files(string repo, CancellationToken ct)
    {
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(TimeSpan.FromSeconds(30));
        var info = (
            await web.GetFromJsonAsync<JsonObject>(
                "https://huggingface.co/api/models/" + Repo(repo) + "?blobs=true",
                timeout.Token
            )
        )!;
        var revision = info["sha"]!.ToString();
        var files = info["siblings"]!
            .AsArray()
            .Where(r =>
                r!["rfilename"]!.ToString().EndsWith(".gguf", StringComparison.OrdinalIgnoreCase)
                && r["lfs"]?["sha256"] != null
            )
            .Select(r => new Part(
                r!["rfilename"]!.ToString(),
                r["size"]!.GetValue<long>(),
                r["lfs"]!["sha256"]!.ToString()
            ))
            .ToArray();
        var weights = files
            .Where(p => !IsProjector(p.Name) && !IsHelper(p.Name))
            .GroupBy(p => Regex.Replace(p.Name, @"-\d{5}-of-\d{5}(?=\.gguf$)", ""))
            .Where(g =>
            {
                var m = Regex.Match(g.First().Name, @"-of-(\d{5})\.gguf$");
                return !m.Success || int.Parse(m.Groups[1].Value) == g.Count();
            })
            .Select(g => new Weight(g.Key, revision, g.OrderBy(p => p.Name).ToArray()))
            .OrderBy(w => w.Bytes)
            .ToArray();
        return new(
            weights,
            files
                .Where(p => IsProjector(p.Name))
                .Select(p => new Weight(p.Name, revision, [p]))
                .OrderBy(w => w.Bytes)
                .ToArray()
        );
    }

    /// <summary>Resumable download. An interrupted file keeps a .part that the next attempt continues.</summary>
    static async Task Download(
        string url,
        string target,
        string hash,
        long length,
        Action<long> progress,
        CancellationToken ct
    )
    {
        Directory.CreateDirectory(Path.GetDirectoryName(target)!);
        var part = target + "." + hash[..12] + ".part";
        bool verified;
        try
        {
            await using (
                var output = new FileStream(
                    part,
                    FileMode.OpenOrCreate,
                    FileAccess.ReadWrite,
                    FileShare.None
                )
            )
            {
                if (output.Length > length)
                    output.SetLength(0);
                using var digest = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
                var buffer = new byte[1 << 18];
                int n;
                long total = 0;
                while ((n = await output.ReadAsync(buffer, ct)) > 0)
                {
                    digest.AppendData(buffer, 0, n);
                    total += n;
                }
                progress(total);
                if (total < length)
                {
                    using var request = new HttpRequestMessage(HttpMethod.Get, url);
                    if (total > 0)
                        request.Headers.Range = new(total, null);
                    using var reply = await web.SendAsync(
                        request,
                        HttpCompletionOption.ResponseHeadersRead,
                        ct
                    );
                    reply.EnsureSuccessStatusCode();
                    if (total > 0 && reply.StatusCode != System.Net.HttpStatusCode.PartialContent)
                    {
                        output.SetLength(0);
                        digest.GetHashAndReset();
                        total = 0;
                    }
                    await using var input = await reply.Content.ReadAsStreamAsync(ct);
                    long shown = Environment.TickCount64;
                    while (true)
                    {
                        using var stall = CancellationTokenSource.CreateLinkedTokenSource(ct);
                        stall.CancelAfter(TimeSpan.FromSeconds(60));
                        try
                        {
                            n = await input.ReadAsync(buffer, stall.Token);
                        }
                        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
                        {
                            throw new IOException("The download stalled. Start it again to resume.");
                        }
                        if (n == 0)
                            break;
                        await output.WriteAsync(buffer.AsMemory(0, n), ct);
                        digest.AppendData(buffer, 0, n);
                        total += n;
                        if (total > length)
                            break;
                        if (Environment.TickCount64 - shown > 150)
                        {
                            shown = Environment.TickCount64;
                            progress(total);
                        }
                    }
                }
                if (total < length)
                    throw new IOException("The connection closed early. Start it again to resume.");
                verified =
                    total == length
                    && Convert
                        .ToHexString(digest.GetHashAndReset())
                        .Equals(hash, StringComparison.OrdinalIgnoreCase);
            }
            if (!verified)
            {
                File.Delete(part);
                throw new InvalidDataException("Download failed the integrity check.");
            }
            File.Move(part, target, true);
            progress(length);
        }
        catch (HttpRequestException e)
            when (e.StatusCode
                    is System.Net.HttpStatusCode.Unauthorized
                        or System.Net.HttpStatusCode.Forbidden
            )
        {
            throw new IOException("This repository is gated and needs a Hugging Face login.", e);
        }
    }

    public async Task<string> Install(
        string repo,
        Weight w,
        Action<Progress> progress,
        CancellationToken ct
    )
    {
        var folder = Path.Combine(Library, Repo(repo).Replace('/', '_'), w.Revision);
        string Target(Part p) => Path.Combine(folder, Path.GetFileName(p.Name));
        bool Done(Part p) => File.Exists(Target(p)) && new FileInfo(Target(p)).Length == p.Bytes;
        var drive = new DriveInfo(Path.GetPathRoot(Path.GetFullPath(folder))!);
        if (drive.AvailableFreeSpace < w.Parts.Where(p => !Done(p)).Sum(p => p.Bytes))
            throw new IOException(
                $"Not enough space on {drive.Name} This needs {w.Bytes / 1073741824d:0.0} GiB."
            );
        long finished = 0;
        foreach (var part in w.Parts)
        {
            var before = finished;
            if (!Done(part))
                await Task.Run(
                    () =>
                        Download(
                            $"https://huggingface.co/{repo}/resolve/{w.Revision}/"
                                + string.Join(
                                    "/",
                                    part.Name.Split('/').Select(Uri.EscapeDataString)
                                ),
                            Target(part),
                            part.Hash,
                            part.Bytes,
                            done => progress(new(part.Name, before + done, w.Bytes)),
                            ct
                        ),
                    ct
                );
            finished += part.Bytes;
        }
        return Target(w.Parts[0]);
    }

    async Task<string> Runtime(Action<string> progress, CancellationToken ct)
    {
        if (File.Exists(Bundled))
            return Bundled;
        var exe = Installation;
        if (File.Exists(exe))
            return exe;
        var dir = Path.GetDirectoryName(exe)!;
        var machine = Machine.Current;
        var packages = Runtimes.For(machine);
        var total = packages.Sum(p => p.Bytes);
        // Archives sit at a stable path so an interrupted download resumes.
        var zips = packages
            .Select(p => Path.Combine(root, "runtime", "downloads", p.Name))
            .ToArray();
        long finished = 0;
        for (int i = 0; i < packages.Length; i++)
        {
            var p = packages[i];
            var before = finished;
            if (!File.Exists(zips[i]))
                await Download(
                    $"https://github.com/ggml-org/llama.cpp/releases/download/{RuntimeBuild}/{p.Name}",
                    zips[i],
                    p.Sha,
                    p.Bytes,
                    done =>
                        progress(
                            $"Downloading the {Label(machine.Backend)} runtime · {(before + done) * 100 / total}% of {total / 1_000_000:N0} MB"
                        ),
                    ct
                );
            finished += p.Bytes;
        }
        progress($"Unpacking the {Label(machine.Backend)} runtime");
        var stage = dir + "-" + Guid.NewGuid();
        Directory.CreateDirectory(stage);
        try
        {
            var first = Path.Combine(stage, "package");
            await Task.Run(() => ZipFile.ExtractToDirectory(zips[0], first), ct);
            var home = Path.GetDirectoryName(
                Directory.GetFiles(first, Runtimes.Server, SearchOption.AllDirectories).Single()
            )!;
            // CUDA libraries ship in a second archive and must sit beside the executable.
            foreach (var zip in zips.Skip(1))
            {
                var extra = Path.Combine(stage, "extra");
                await Task.Run(() => ZipFile.ExtractToDirectory(zip, extra, true), ct);
                foreach (var dll in Directory.GetFiles(extra, "*.dll", SearchOption.AllDirectories))
                    File.Move(dll, Path.Combine(home, Path.GetFileName(dll)), true);
            }
            if (!Directory.Exists(dir))
                Directory.Move(home, dir);
        }
        catch (InvalidDataException)
        {
            foreach (var zip in zips)
                File.Delete(zip);
            throw;
        }
        finally
        {
            Directory.Delete(stage, true);
        }
        foreach (var zip in zips)
            File.Delete(zip);
        return exe;
    }

    public static string Label(string backend) =>
        backend switch
        {
            "cuda" => "CUDA",
            "vulkan" => "Vulkan",
            _ => "CPU",
        };

    /// <summary>The runtime's own IDs for the detected cards, or none when it does not support them.</summary>
    static async Task<string[]> DeviceIds(string exe, CancellationToken ct)
    {
        var found = await Devices(exe, ct);
        var machine = Machine.Current;
        return found
            .Where(d =>
                machine.Gpus.Any(g => d.Name.StartsWith(g.Name, StringComparison.OrdinalIgnoreCase))
            )
            .Select(d => d.Id)
            .ToArray();
    }

    static async Task<(string Id, string Name)[]> Devices(string exe, CancellationToken ct)
    {
        using var process = Process.Start(
            new ProcessStartInfo(exe, "--list-devices")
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
        try
        {
            var output = process.StandardOutput.ReadToEndAsync(timeout.Token);
            var errors = process.StandardError.ReadToEndAsync(timeout.Token);
            await process.WaitForExitAsync(timeout.Token);
            await errors;
            return process.ExitCode != 0
                ? []
                : Regex
                    .Matches(await output, @"^\s+(\w+\d+): (.+?)\r?$", RegexOptions.Multiline)
                    .Select(m => (m.Groups[1].Value, m.Groups[2].Value))
                    .ToArray();
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            return [];
        }
        finally
        {
            if (!process.HasExited)
                process.Kill();
        }
    }

    public async Task Ready(
        string model,
        Action<string> progress,
        CancellationToken ct,
        bool embeddings = false
    )
    {
        var signature = string.Join('|', model, embeddings, Context, GpuLayers, Projector);
        if (server is { HasExited: false } && loaded == signature)
            return;
        Stop();
        if (!File.Exists(model) || !model.EndsWith(".gguf", StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Choose a model on the Models page first.");
        Enter(EngineState.Loading, model);
        try
        {
            await Launch(model, signature, progress, ct, embeddings);
        }
        catch
        {
            Stop();
            Enter(EngineState.Idle);
            throw;
        }
    }

    async Task Launch(
        string model,
        string signature,
        Action<string> progress,
        CancellationToken ct,
        bool embeddings
    )
    {
        var exe = await Runtime(progress, ct);
        string? device = null;
        if (Machine.Current.Backend != "cpu")
        {
            var ids = await DeviceIds(exe, ct);
            GpuProblem =
                ids.Length > 0
                    ? ""
                    : $"{Machine.Current.GpuNames} is not usable by the {Label(Machine.Current.Backend)} runtime, so models run on the CPU. A graphics driver update may help.";
            if (GpuProblem.Length > 0)
                progress(GpuProblem);
            device = ids.Length > 0 ? string.Join(",", ids) : "none";
        }
        int? layers = Backend == "cpu" ? null : GpuLayers;
        using var listener = new TcpListener(System.Net.IPAddress.Loopback, 0);
        listener.Start();
        var port = ((System.Net.IPEndPoint)listener.LocalEndpoint).Port;
        listener.Stop();
        var start = new ProcessStartInfo(exe)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardError = true,
            RedirectStandardOutput = true,
            WorkingDirectory = Path.GetDirectoryName(exe)!,
        };
        var key = Convert.ToHexString(RandomNumberGenerator.GetBytes(32));
        foreach (
            var arg in new[]
            {
                "-m",
                model,
                "--host",
                "127.0.0.1",
                "--port",
                port.ToString(),
                "--ctx-size",
                Context.ToString(),
                "--parallel",
                "1",
                "--alias",
                "newsroom",
                "--api-key",
                key,
            }
        )
            start.ArgumentList.Add(arg);
        if (device != null)
        {
            start.ArgumentList.Add("--device");
            start.ArgumentList.Add(device);
        }
        if (layers is int count)
        {
            start.ArgumentList.Add("--n-gpu-layers");
            start.ArgumentList.Add(count.ToString());
        }
        if (embeddings)
        {
            start.ArgumentList.Add("--embedding");
            // Respect the pooling the checkpoint was trained with; mean is only a fallback.
            if (Gguf.Read(model)?.HasPooling != true)
            {
                start.ArgumentList.Add("--pooling");
                start.ArgumentList.Add("mean");
            }
        }
        else if (Projector.Length != 0)
        {
            if (!File.Exists(Projector))
                throw new FileNotFoundException(
                    "The selected multimodal projector is missing.",
                    Projector
                );
            start.ArgumentList.Add("--mmproj");
            start.ArgumentList.Add(Projector);
        }
        lock (console)
            console.Clear();
        var process =
            Process.Start(start) ?? throw new IOException("Could not start the model runtime.");
        ProcessLeash.Attach(process);
        server = process;
        process.OutputDataReceived += (_, e) =>
        {
            if (e.Data != null)
                Print(e.Data);
        };
        process.ErrorDataReceived += (_, e) =>
        {
            if (e.Data != null)
                Print(e.Data);
        };
        process.EnableRaisingEvents = true;
        process.Exited += (_, _) =>
        {
            if (ReferenceEquals(server, process) && State == EngineState.Ready)
                Enter(EngineState.Idle);
        };
        process.BeginOutputReadLine();
        process.BeginErrorReadLine();
        local.DefaultRequestHeaders.Authorization = new("Bearer", key);
        endpoint = $"http://127.0.0.1:{port}";
        progress("Loading " + Path.GetFileName(model));
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(TimeSpan.FromMinutes(5));
        try
        {
            while (!process.HasExited)
            {
                try
                {
                    using var res = await local.GetAsync(endpoint + "/health", timeout.Token);
                    if (res.IsSuccessStatusCode)
                    {
                        loaded = signature;
                        Enter(EngineState.Ready, model);
                        return;
                    }
                }
                catch (HttpRequestException) { }
                await Task.Delay(300, timeout.Token);
            }
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            throw new TimeoutException("The model did not load within five minutes.");
        }
        var reason = Console()
            .LastOrDefault(l => l.Contains("error", StringComparison.OrdinalIgnoreCase));
        throw new IOException(
            $"The runtime exited ({process.ExitCode}). "
                + (reason ?? "Check model compatibility and available memory.")
        );
    }

    public async Task<string> Chat(
        string system,
        string prompt,
        CancellationToken ct,
        object? schema = null,
        int maxTokens = 1400
    )
    {
        var payload = new Dictionary<string, object>
        {
            ["model"] = "newsroom",
            ["messages"] = new[]
            {
                new { role = "system", content = system },
                new { role = "user", content = prompt },
            },
            ["temperature"] = 0.15,
            ["max_tokens"] = maxTokens,
            ["chat_template_kwargs"] = new { enable_thinking = false },
        };
        if (schema != null)
            payload["response_format"] = new
            {
                type = "json_schema",
                json_schema = new { name = "newsroom", schema },
            };
        using var res = await local.PostAsJsonAsync(endpoint + "/v1/chat/completions", payload, ct);
        if (!res.IsSuccessStatusCode)
            throw new IOException("Inference failed: " + await res.Content.ReadAsStringAsync(ct));
        var result = await res.Content.ReadFromJsonAsync<JsonObject>(ct);
        return result!["choices"]![0]!["message"]!["content"]!.ToString();
    }

    /// <summary>Stream a reply token by token. Used by the model bench.</summary>
    public async Task<Reply> Stream(
        string system,
        string prompt,
        double temperature,
        Action<string> token,
        CancellationToken ct
    )
    {
        var messages = new List<object>();
        if (!string.IsNullOrWhiteSpace(system))
            messages.Add(new { role = "system", content = system });
        messages.Add(new { role = "user", content = prompt });
        using var request = new HttpRequestMessage(
            HttpMethod.Post,
            endpoint + "/v1/chat/completions"
        )
        {
            Content = JsonContent.Create(
                new
                {
                    model = "newsroom",
                    messages,
                    temperature,
                    max_tokens = 1024,
                    stream = true,
                }
            ),
        };
        using var res = await local.SendAsync(
            request,
            HttpCompletionOption.ResponseHeadersRead,
            ct
        );
        if (!res.IsSuccessStatusCode)
            throw new IOException("Inference failed: " + await res.Content.ReadAsStringAsync(ct));
        using var reader = new StreamReader(await res.Content.ReadAsStreamAsync(ct));
        var text = new System.Text.StringBuilder();
        var clock = new Stopwatch();
        int tokens = 0;
        double speed = 0;
        while (await reader.ReadLineAsync(ct) is string line)
        {
            if (!line.StartsWith("data: ") || line == "data: [DONE]")
                continue;
            var chunk = JsonNode.Parse(line[6..])!;
            if (chunk["timings"] is JsonNode t)
            {
                speed = (double?)t["predicted_per_second"] ?? 0;
                tokens = (int?)t["predicted_n"] ?? tokens;
            }
            if (chunk["choices"] is not JsonArray { Count: > 0 } choices)
                continue;
            var delta = choices[0]!["delta"];
            var piece = delta?["content"]?.ToString() ?? "";
            if (piece.Length == 0)
                piece = delta?["reasoning_content"]?.ToString() ?? "";
            if (piece.Length == 0)
                continue;
            clock.Start();
            tokens = speed > 0 ? tokens : tokens + 1;
            text.Append(piece);
            token(piece);
        }
        if (speed == 0 && clock.Elapsed.TotalSeconds > 0)
            speed = tokens / clock.Elapsed.TotalSeconds;
        return new(text.ToString(), speed, tokens);
    }

    public async Task<float[]> Embed(string input, CancellationToken ct) => (await Embed([input], ct))[0];

    /// <summary>Embeds several texts in one request, in order.</summary>
    public async Task<float[][]> Embed(IReadOnlyList<string> inputs, CancellationToken ct)
    {
        using var reply = await local.PostAsJsonAsync(
            endpoint + "/v1/embeddings",
            new { model = "newsroom", input = inputs },
            ct
        );
        reply.EnsureSuccessStatusCode();
        var data = await reply.Content.ReadFromJsonAsync<JsonObject>(ct);
        return data!["data"]!.AsArray()
            .OrderBy(d => d!["index"]?.GetValue<int>() ?? 0)
            .Select(d => d!["embedding"]!.Deserialize<float[]>()!)
            .ToArray();
    }

    public async Task<string> Describe(string mediaType, byte[] bytes, CancellationToken ct)
    {
        if (Projector.Length == 0)
            throw new InvalidOperationException(
                "Select the matching multimodal projector on the Models page."
            );
        if (bytes.Length > 16 * 1024 * 1024)
            throw new ArgumentException("Media input exceeds 16 MiB.");
        string data = Convert.ToBase64String(bytes);
        bool audio = mediaType == "audio/wav";
        object media = audio
            ? new { type = "input_audio", input_audio = new { data, format = "wav" } }
            : new
            {
                type = "image_url",
                image_url = new { url = "data:" + mediaType + ";base64," + data },
            };
        object[] parts =
        [
            new
            {
                type = "text",
                text = audio
                    ? "Transcribe audible speech. Mark uncertain words."
                    : "Describe visible evidence and transcribe legible text. Identify uncertainties.",
            },
            media,
        ];
        using var res = await local.PostAsJsonAsync(
            endpoint + "/v1/chat/completions",
            new
            {
                model = "newsroom",
                messages = new[] { new { role = "user", content = parts } },
                max_tokens = 900,
            },
            ct
        );
        res.EnsureSuccessStatusCode();
        var result = await res.Content.ReadFromJsonAsync<JsonObject>(ct);
        return result!["choices"]![0]!["message"]!["content"]!.ToString();
    }

    public void Stop()
    {
        var process = server;
        if (process == null)
            return;
        server = null;
        loaded = "";
        try
        {
            if (!process.HasExited)
            {
                process.Kill(true);
                process.WaitForExit(5000);
            }
        }
        finally
        {
            process.Dispose();
            Enter(EngineState.Idle);
        }
    }

    public void Dispose()
    {
        Stop();
        local.Dispose();
    }
}
