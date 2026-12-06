using System.Collections.Concurrent;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>Why a llama.cpp build can't read a model: an unknown architecture, tokenizer or pre-tokenizer.</summary>
public sealed record Need(string Kind, string Name)
{
    public override string ToString() => Kind + " " + Name;
}

/// <summary>What a llama.cpp build can read, from its own source (updates.md 2).</summary>
public sealed record Support(string[] Architectures, string[] Tokenizers, string[] Pretokenizers)
{
    static readonly Regex Arch = new(@"\{\s*LLM_ARCH_[A-Z0-9_]+\s*,\s*""([^""]+)""\s*\}");
    static readonly Regex Model = new(@"tokenizer_model\s*==\s*""([^""]+)""");
    static readonly Regex Pre = new(@"tokenizer_pre\s*==\s*""([^""]+)""");
    static readonly Regex Unknown = new(
        @"unknown (model architecture|tokenizer|pre-tokenizer type): '([^']*)'"
    );

    static string[] All(Regex pattern, string text) =>
        pattern
            .Matches(text)
            .Select(m => m.Groups[1].Value)
            .Distinct(StringComparer.Ordinal)
            .Order(StringComparer.Ordinal)
            .ToArray();

    /// <summary>The three lists, or null when any is empty (the files changed shape).</summary>
    public static Support? Parse(string archSource, string vocabSource)
    {
        var s = new Support(All(Arch, archSource), All(Model, vocabSource), All(Pre, vocabSource));
        return s.Architectures.Length == 0 || s.Tokenizers.Length == 0 || s.Pretokenizers.Length == 0
            ? null
            : s;
    }

    /// <summary>What the build is missing for this header, or null when it can read it (or nobody knows).</summary>
    public static Need? Check(Header? header, Support? support)
    {
        if (header == null || support == null || header.Architecture == "audiocpp")
            return null;
        if (header.Architecture.Length > 0 && !support.Architectures.Contains(header.Architecture))
            return new("architecture", header.Architecture);
        if (header.Tokenizer.Length > 0 && !support.Tokenizers.Contains(header.Tokenizer))
            return new("tokenizer", header.Tokenizer);
        if (
            header.Tokenizer == "gpt2"
            && header.Pretokenizer is not ("" or "default")
            && !support.Pretokenizers.Contains(header.Pretokenizer)
        )
            return new("pre-tokenizer", header.Pretokenizer);
        return null;
    }

    /// <summary>The Need llama.cpp printed while it refused a model.</summary>
    public static Need? FromConsole(IEnumerable<string> lines)
    {
        foreach (var line in lines)
        {
            var m = Unknown.Match(line);
            if (m.Success)
                return new(
                    m.Groups[1].Value switch
                    {
                        "model architecture" => "architecture",
                        "tokenizer" => "tokenizer",
                        _ => "pre-tokenizer",
                    },
                    m.Groups[2].Value
                );
        }
        return null;
    }

    /// <summary>The console line worth showing when a load fails (updates.md 2.3).</summary>
    public static string? Reason(IReadOnlyList<string> lines)
    {
        static bool Generic(string l) =>
            l.Contains("exiting due to model loading error") || l.Contains("failed to load model");
        var errors = lines
            .Where(l => l.Contains(" E ") || l.Contains("error", StringComparison.OrdinalIgnoreCase))
            .ToArray();
        return errors.FirstOrDefault(l => !Generic(l)) ?? errors.LastOrDefault();
    }

    static readonly ConcurrentDictionary<string, Lazy<Task<Support?>>> lookups = new();

    /// <summary>A build's support: the cache in runtime/support, else read from GitHub. Null when unknown.</summary>
    public static Task<Support?> For(string root, string tag, CancellationToken ct) =>
        lookups
            .GetOrAdd(
                tag,
                t => new(() => Load(root, t))
            )
            .Value.ContinueWith(
                task =>
                {
                    // A failed lookup is forgotten so the next one tries again.
                    if (task.Result == null)
                        lookups.TryRemove(tag, out _);
                    return task.Result;
                },
                ct,
                TaskContinuationOptions.None,
                TaskScheduler.Default
            );

    static async Task<Support?> Load(string root, string tag)
    {
        var cache = Path.Combine(root, "runtime", "support", tag + ".json");
        try
        {
            if (File.Exists(cache))
            {
                var stored = JsonSerializer.Deserialize<Stored>(await File.ReadAllTextAsync(cache));
                if (stored is { architectures.Length: > 0, tokenizers.Length: > 0, pretokenizers.Length: > 0 })
                    return new(stored.architectures, stored.tokenizers, stored.pretokenizers);
            }
        }
        catch (Exception e) when (e is IOException or JsonException or UnauthorizedAccessException) { }
        try
        {
            using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(60));
            string Raw(string path) =>
                $"https://raw.githubusercontent.com/ggml-org/llama.cpp/{tag}/{path}";
            var arch = Updates.Web.GetStringAsync(Raw("src/llama-arch.cpp"), timeout.Token);
            var vocab = Updates.Web.GetStringAsync(Raw("src/llama-vocab.cpp"), timeout.Token);
            var parsed = Parse(await arch, await vocab);
            if (parsed == null)
                return null;
            Directory.CreateDirectory(Path.GetDirectoryName(cache)!);
            await File.WriteAllTextAsync(
                cache,
                JsonSerializer.Serialize(
                    new Stored(parsed.Architectures, parsed.Tokenizers, parsed.Pretokenizers)
                )
            );
            return parsed;
        }
        catch (Exception e)
            when (e is HttpRequestException or OperationCanceledException or IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    sealed record Stored(string[] architectures, string[] tokenizers, string[] pretokenizers);
}

/// <summary>The header facts that decide whether llama.cpp can read a model.</summary>
public sealed record Header(string Architecture, string Tokenizer, string Pretokenizer)
{
    public static Header Of(Gguf g) => new(g.Architecture, g.Tokenizer, g.Pretokenizer);

    public override string ToString() => $"{Architecture}/{Tokenizer}/{Pretokenizer}";
}
