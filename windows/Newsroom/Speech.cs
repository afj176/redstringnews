using System.Diagnostics;
using System.Formats.Tar;
using System.IO.Compression;
using System.Net.Sockets;
using System.Text.Json.Nodes;

namespace Newsroom;

/// <summary>A speech model the app offers to download (models.md 2.7).</summary>
public sealed record SpeechPick(
    string Name,
    string File,
    long Bytes,
    string Sha,
    string Family,
    string Languages,
    string Licence
)
{
    public Weight Weight => new(File, Speech.Revision, [new Part(File, Bytes, Sha)]);
}

/// <summary>Speech models for audio.cpp and how recordings are routed (models.md 1.11, 2.7).</summary>
public static class Speech
{
    public const string Repo = "audio-cpp/audio.cpp-gguf";
    public const string Revision = "680397a54fcb7164b8bbcbb6c124b15f225f0806";

    /// <summary>GPU memory at which Best results pairs the larger speech model.</summary>
    public const long RoomyGpu = 12L << 30;

    /// <summary>audio.cpp families that turn speech into text.</summary>
    public static readonly HashSet<string> Families =
    [
        "audio8_asr", "audio_flamingo", "canary_asr", "citrinet_asr", "cohere_asr",
        "confucius4_r2t2", "crisperwhisper", "edda_asr", "firered_audio", "fluid_speech",
        "fun_asr_nano", "gigaam_asr", "granite5asr", "granite_speech5", "haas_asr",
        "higgs_audio_stt", "hviske_asr", "hviske_asr_v6", "index_echo", "kroko_asr",
        "lfm2_audio", "lfm3_audio", "ming3_audio", "moonshine_asr", "moss_transcribe_diarize",
        "nemo_conformer_ctc", "nemotron_asr", "nemotron_transcribe", "niagara_asr", "owsm",
        "owsm_ctc", "parakeet_tdt", "phonon2_asr", "qwen3_asr", "sense_asr",
        "underdog_bark3", "vibeasr", "vibevoice_asr", "vibevoice_asr_streaming",
        "voxtral_realtime", "whistle_asr",
    ];

    public static readonly SpeechPick Parakeet = new(
        "Parakeet TDT 0.6B v3",
        "Parakeet-TDT-0.6B-v3-GGUF/parakeet-tdt-0.6b-v3-q8_0.gguf",
        915735472,
        "50d4acd0c99b71cd16a8521c3ffc14aa95fc7363b85df8e7cb5dae0c6c5c1b06",
        "parakeet_tdt",
        "25 European languages",
        "CC-BY-4.0"
    );

    public static readonly SpeechPick Qwen3Asr = new(
        "Qwen3-ASR 1.7B",
        "Qwen3-ASR-1.7B-GGUF/qwen3-asr-1.7b-q8_0.gguf",
        2473017600,
        "3bc2462eca3a3a8f56abcd860d0943ffdc0546547dde55a9d08589607d6f3936",
        "qwen3_asr",
        "52 languages",
        "Apache-2.0"
    );

    public static readonly SpeechPick Moonshine = new(
        "Moonshine Tiny",
        "Moonshine-Streaming-GGUF/moonshine-streaming-tiny-q8_0.gguf",
        60409088,
        "0f795f14924dbfe40d2ee0e220382c9b23cd9e89064c6ffb97e236d81f1d7020",
        "moonshine_asr",
        "English",
        "MIT"
    );

    public static readonly SpeechPick[] Picks = [Parakeet, Qwen3Asr, Moonshine];

    /// <summary>The pick a file is, by its file name.</summary>
    public static SpeechPick? PickFor(string path) =>
        Picks.FirstOrDefault(p =>
            Path.GetFileName(p.File).Equals(Path.GetFileName(path), StringComparison.OrdinalIgnoreCase)
        );

    /// <summary>A speech model's name for people: the pick's name, else the store's.</summary>
    public static string Name(string path) => PickFor(path)?.Name ?? Models.Name(path);

    /// <summary>Speech models in the order Automatic tries them: picks first, then by file name.</summary>
    public static string[] Rank(IEnumerable<string> paths) =>
        paths
            .OrderBy(p => PickFor(p) is { } pick ? Array.IndexOf(Picks, pick) : Picks.Length)
            .ThenBy(p => Path.GetFileName(p), StringComparer.OrdinalIgnoreCase)
            .ThenBy(p => p, StringComparer.Ordinal)
            .ToArray();

    /// <summary>
    /// How recordings are read (data.md 14.5). The setting is "" for Automatic, "model" for the
    /// investigation model's own audio projector, "off", or the path of a speech model. Route is
    /// "audio.cpp", "model" or "none"; Path is the speech model for audio.cpp.
    /// </summary>
    public static (string Route, string Path) Choose(
        string setting,
        IReadOnlyList<string> speechModels,
        bool runtimeAvailable,
        bool hearing
    )
    {
        var fallback = hearing ? ("model", "") : ("none", "");
        return setting switch
        {
            "off" => ("none", ""),
            "model" => fallback,
            "" when runtimeAvailable && speechModels.Count > 0 => ("audio.cpp", Rank(speechModels)[0]),
            "" => fallback,
            _ when runtimeAvailable => ("audio.cpp", setting),
            _ => fallback,
        };
    }

    /// <summary>The speech model a Recommended tier downloads beside its chat model (ui.md 11.8).</summary>
    public static SpeechPick Pair(string tier, long gpuMemory) =>
        tier == "best" && gpuMemory >= RoomyGpu ? Qwen3Asr : Parakeet;

    /// <summary>Memory the speech model takes while transcribing: its file plus a quarter for work buffers.</summary>
    public static long Memory(long fileBytes) => fileBytes + fileBytes / 4;
}

/// <summary>A pinned audio.cpp build for one system, processor and backend.</summary>
public sealed record AudioBuild(
    string Asset,
    long Bytes,
    string Sha,
    string Kind,
    string Backend,
    string Tag = AudioRuntimes.Version
)
{
    public string Url =>
        $"https://github.com/0xShug0/audio.cpp/releases/download/{Tag}/{Asset}";

    /// <summary>Folder under {root}/runtime/.</summary>
    public string Folder => $"audio-{Tag}-{Kind}";
}

/// <summary>Pinned audio.cpp builds (models.md 1.11). The whole table is kept in every port.</summary>
public static class AudioRuntimes
{
    public const string Version = "v0.9.7";

    static AudioBuild B(string asset, long bytes, string sha, string kind, string backend) =>
        new(asset, bytes, sha, kind, backend);

    static readonly AudioBuild WindowsCpu = B("audio-v0.9.7-bin-windows-x64-cpu-portable.zip", 38205663, "d6eb194ad9e009d962ac0274825bb042e12d9db82976ca992d6c27cbc6bd078f", "cpu", "cpu");
    static readonly AudioBuild WindowsVulkan = B("audio-v0.9.7-bin-windows-x64-vulkan-portable.zip", 55515226, "8adbafdc9156f6ed5b5e2d15c9e4ece773f5b21a532ff3e28f106b5e5222ae36", "vulkan", "vulkan");
    static readonly AudioBuild LinuxCpu = B("audio-v0.9.7-bin-ubuntu-x64-cpu-portable.tar.gz", 73750946, "32b0e038296de3ebc4aff83d8b24d8cea4f620c9a7420cfacf1914895d7027f5", "cpu", "cpu");
    static readonly AudioBuild LinuxVulkan = B("audio-v0.9.7-bin-ubuntu-x64-vulkan-portable.tar.gz", 87567326, "31b238ae41289fd72829fd0bf83c0813eef9e4ba99dcb407baf64161875eb91a", "vulkan", "vulkan");
    static readonly AudioBuild MacArm = B("audio-v0.9.7-bin-macos-arm64-metal.tar.gz", 42090031, "10a56675e169c68a3c61fbf87d9243e3cb549352e74babc919cdf93ab86f215f", "metal", "metal");
    static readonly AudioBuild MacIntel = B("audio-v0.9.7-bin-macos-x64-metal.tar.gz", 44567786, "0f9a802e43ac100f62704e50858c2d1373b4e7d4803c0f1f7cbdc3485ae3779c", "metal", "cpu");

    /// <summary>
    /// The build for a system ("windows", "linux", "macos"), processor ("x64", "arm64") and the
    /// llama.cpp backend in use. CUDA machines take the Vulkan build. Null where audio.cpp has
    /// no build: recordings then go to the investigation model.
    /// </summary>
    public static AudioBuild? Pick(string os, string arch, string llamaBackend)
    {
        var gpu = llamaBackend is "cuda" or "vulkan";
        return (os, arch) switch
        {
            ("windows", "x64") => gpu ? WindowsVulkan : WindowsCpu,
            ("linux", "x64") => gpu ? LinuxVulkan : LinuxCpu,
            ("macos", "arm64") => MacArm,
            ("macos", "x64") => MacIntel,
            _ => null,
        };
    }

    /// <summary>The pinned build for this machine.</summary>
    public static AudioBuild? Pinned =>
        Pick("windows", Machine.Arch, Models.GpuProblem.Length > 0 ? "cpu" : Machine.Current.Backend);

    /// <summary>The build in use: the pinned tag, or an update the user installed (updates.md 5.1).</summary>
    public static string Active { get; set; } = Version;

    /// <summary>The build in use for this machine. An installed update keeps the pinned build's kind.</summary>
    public static AudioBuild? Current =>
        Pinned is { } b && Active != Version
            ? b with { Tag = Active, Asset = b.Asset.Replace(Version, Active) }
            : Pinned;

    /// <summary>Download and unpack a build into runtime/{Folder}. Returns the server path.</summary>
    public static async Task<string> Install(
        string root,
        AudioBuild build,
        string url,
        Action<long, long> progress,
        CancellationToken ct
    )
    {
        var exe = Path.Combine(root, "runtime", build.Folder, Server);
        if (File.Exists(exe))
            return exe;
        var dir = Path.GetDirectoryName(exe)!;
        var archive = Path.Combine(root, "runtime", "downloads", build.Asset);
        if (!File.Exists(archive))
            await Models.Download(url, archive, build.Sha, build.Bytes, done => progress(done, build.Bytes), ct);
        progress(-1, build.Bytes);
        var stage = dir + "-" + Guid.NewGuid();
        Directory.CreateDirectory(stage);
        try
        {
            if (build.Asset.EndsWith(".zip"))
                await Task.Run(() => ZipFile.ExtractToDirectory(archive, stage), ct);
            else
                await Task.Run(
                    () =>
                    {
                        using var gz = new GZipStream(File.OpenRead(archive), CompressionMode.Decompress);
                        TarFile.ExtractToDirectory(gz, stage, true);
                    },
                    ct
                );
            var home = Path.GetDirectoryName(
                Directory.GetFiles(stage, Server, SearchOption.AllDirectories).Single()
            )!;
            if (!Directory.Exists(dir))
                Directory.Move(home, dir);
        }
        catch (InvalidDataException)
        {
            File.Delete(archive);
            throw;
        }
        finally
        {
            if (Directory.Exists(stage))
                Directory.Delete(stage, true);
        }
        File.Delete(archive);
        return exe;
    }

    public const string Server = "audiocpp_server.exe";

    /// <summary>Arguments that start the server with one speech model (models.md 1.11).</summary>
    public static string[] Args(AudioBuild build, int port, string model, string family) =>
    [
        "--host", "127.0.0.1",
        "--port", port.ToString(),
        "--backend", build.Backend,
        "--no-ui",
        "--model", model,
        "--family", family,
        "--model-id", "speech",
        "--task", "asr",
        "--mode", "offline",
        "--max-loaded-models", "1",
    ];

    public static string Label(AudioBuild build) =>
        build.Kind switch
        {
            "vulkan" => "Vulkan",
            "metal" => "Metal",
            _ => "CPU",
        };
}

/// <summary>
/// The audio.cpp server, started for an import that has recordings and stopped when it ends.
/// It keeps its own console beside the llama.cpp one (ui.md 11.10).
/// </summary>
public sealed class Hearing(string root) : IDisposable
{
    readonly HttpClient local = new(new HttpClientHandler { AllowAutoRedirect = false, UseProxy = false })
    {
        Timeout = Timeout.InfiniteTimeSpan,
    };
    readonly Queue<string> console = new();
    readonly SemaphoreSlim gate = new(1, 1);
    Process? server;
    string loaded = "";
    string endpoint = "";

    public EngineState State { get; private set; }
    public string LoadedModel { get; private set; } = "";
    public event Action? Changed;

    public static Hearing? Shared { get; set; }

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

    string? Installation(AudioBuild build) =>
        Path.Combine(root, "runtime", build.Folder, AudioRuntimes.Server);

    public bool RuntimeInstalled =>
        AudioRuntimes.Current is { } b && File.Exists(Installation(b));

    async Task<string> Runtime(AudioBuild build, Action<string> progress, CancellationToken ct)
    {
        var exe = Installation(build)!;
        if (File.Exists(exe))
            return exe;
        // An update whose folder went missing falls back to the pinned build (updates.md 5.1).
        AudioRuntimes.Active = AudioRuntimes.Version;
        var pinned = AudioRuntimes.Pinned!;
        return await AudioRuntimes.Install(
            root,
            pinned,
            pinned.Url,
            (done, total) =>
                progress(
                    done < 0
                        ? "Unpacking audio.cpp"
                        : $"Downloading audio.cpp · {done * 100 / total}% of {total / 1_000_000:N0} MB"
                ),
            ct
        );
    }

    /// <summary>Starts the server with this speech model, downloading audio.cpp the first time.</summary>
    public async Task Ready(string model, Action<string> progress, CancellationToken ct)
    {
        await gate.WaitAsync(ct);
        try
        {
            if (server is { HasExited: false } && loaded == model + "|" + AudioRuntimes.Active)
                return;
            Stop();
            var build =
                AudioRuntimes.Current
                ?? throw new PlatformNotSupportedException(
                    $"audio.cpp has no build for Windows {Machine.Arch}."
                );
            var family = Gguf.Read(model) is { IsSpeech: true } g
                ? g.Family
                : throw new InvalidOperationException(
                    "This file is not a speech model audio.cpp can run."
                );
            Enter(EngineState.Loading, model);
            try
            {
                await Launch(build, model, family, progress, ct);
            }
            catch
            {
                Stop();
                Enter(EngineState.Idle);
                throw;
            }
        }
        finally
        {
            gate.Release();
        }
    }

    async Task Launch(
        AudioBuild build,
        string model,
        string family,
        Action<string> progress,
        CancellationToken ct
    )
    {
        var exe = await Runtime(build, progress, ct);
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
        foreach (var arg in AudioRuntimes.Args(build, port, model, family))
            start.ArgumentList.Add(arg);
        lock (console)
            console.Clear();
        var process = Process.Start(start) ?? throw new IOException("Could not start audio.cpp.");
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
        endpoint = $"http://127.0.0.1:{port}";
        progress("Loading " + Speech.Name(model));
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
                        loaded = model + "|" + AudioRuntimes.Active;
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
            throw new TimeoutException("The speech model did not load within five minutes.");
        }
        var reason = Console()
            .LastOrDefault(l => l.Contains("error", StringComparison.OrdinalIgnoreCase));
        throw new IOException(
            $"audio.cpp exited ({process.ExitCode}). " + (reason ?? "Check the speech model and available memory.")
        );
    }

    /// <summary>Writes out one 16 kHz mono WAV piece.</summary>
    public async Task<string> Transcribe(byte[] wav, CancellationToken ct)
    {
        if (State != EngineState.Ready)
            throw new InvalidOperationException("The speech model is not loaded.");
        using var form = new MultipartFormDataContent();
        form.Add(new StringContent("speech"), "model");
        var file = new ByteArrayContent(wav);
        file.Headers.ContentType = new("audio/wav");
        form.Add(file, "file", "piece.wav");
        using var reply = await local.PostAsync(endpoint + "/v1/audio/transcriptions", form, ct);
        var body = await reply.Content.ReadAsStringAsync(ct);
        if (!reply.IsSuccessStatusCode)
            throw new IOException("Transcription failed: " + body);
        return (JsonNode.Parse(body)?["text"]?.ToString() ?? "").Trim();
    }

    public void Stop()
    {
        var process = server;
        server = null;
        loaded = "";
        if (process is { HasExited: false })
        {
            try
            {
                process.Kill(true);
                process.WaitForExit(5000);
            }
            catch (InvalidOperationException) { }
        }
        process?.Dispose();
        if (State != EngineState.Idle)
            Enter(EngineState.Idle);
    }

    public void Dispose()
    {
        Stop();
        local.Dispose();
    }
}
