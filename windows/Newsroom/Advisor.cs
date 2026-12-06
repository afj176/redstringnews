using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// Suggests general-purpose models for this PC, judged on the newsroom's work: reading sources
/// for facts with exact quotes, following tool steps, and drafting with citations. Families are
/// a short list known to do that well; the files come live from Hugging Face, from publishers
/// that convert models faithfully.
/// </summary>
public static class Advisor
{
    /// <summary>A model family: its search term, a readable name, its size in billions of parameters, and a note.</summary>
    public sealed record Family(string Search, string Name, double Billions, string Strength);

    public static readonly Family[] Families =
    [
        new("Qwen3-4B", "Qwen3 4B", 4, "Quick replies; fine for short sources"),
        new("Qwen3-8B", "Qwen3 8B", 8.2, "Quick and dependable on everyday sources"),
        new("gemma-3-12b-it", "Gemma 3 12B", 12, "Careful reader of long articles"),
        new("Qwen3-14B", "Qwen3 14B", 14.8, "Good quotes and tool use at moderate size"),
        new("Mistral-Small-3.2-24B-Instruct", "Mistral Small 3.2 24B", 24, "Handles long records and filings well"),
        new("gemma-3-27b-it", "Gemma 3 27B", 27, "Strong on long documents and drafting"),
        new("Qwen3-32B", "Qwen3 32B", 32.8, "Most careful facts and drafts at this size"),
        new("Llama-3.3-70B-Instruct", "Llama 3.3 70B", 70.6, "Best results; needs a lot of memory"),
    ];

    /// <summary>Publishers whose GGUF conversions are widely used and kept current, most preferred first.</summary>
    public static readonly string[] Publishers = ["bartowski", "unsloth", "lmstudio-community", "ggml-org", "Qwen", "google", "mistralai"];

    public sealed record Tier(string Key, string Label, string Why);

    public static readonly Tier[] Tiers =
    [
        new("quick", "Quick", "Fast replies for grading the wire and short follow-ups"),
        new("balanced", "Balanced", "The best fit for this PC: accurate and still quick"),
        new("best", "Best results", "Slower and most careful; worth it for long investigations"),
    ];

    /// <summary>Bits per weight for the usual quantizations, for estimating size before looking.</summary>
    public static string QuantFor(double billions) => billions <= 9 ? "Q5_K_M" : "Q4_K_M";

    static double Bits(string quant) => quant == "Q5_K_M" ? 5.7 : 4.85;

    /// <summary>Estimated memory to run a family: weights, a 16k context and working buffers.</summary>
    public static long Estimate(Family f) =>
        (long)(f.Billions * 1e9 * Bits(QuantFor(f.Billions)) / 8) + (long)(f.Billions * 0.09e9) + (900L << 20);

    /// <summary>
    /// Picks a family for each tier from the memory a model can use. On a graphics card that is
    /// its memory; without one, system memory, with smaller picks because the CPU is slow.
    /// </summary>
    public static Dictionary<string, Family> Pick(long gpuMemory, long ram, bool gpu)
    {
        var picks = new Dictionary<string, Family>();
        Family Largest(double share, long budget, double cap = double.MaxValue) =>
            Families.Where(f => f.Billions <= cap && Estimate(f) <= budget * share).MaxBy(f => f.Billions) ?? Families[0];
        if (gpu && gpuMemory > (3L << 30))
        {
            picks["best"] = Largest(.94, gpuMemory);
            picks["balanced"] = Largest(.72, gpuMemory);
            picks["quick"] = Largest(.42, gpuMemory, 9);
        }
        else
        {
            var budget = (long)(ram * .5);
            picks["best"] = Largest(1, budget, 15);
            picks["balanced"] = Largest(1, budget, 9);
            picks["quick"] = Families[0];
        }
        // Tiers should differ; when memory is tight they collapse, and the smaller ones step down.
        if (picks["balanced"] == picks["best"])
            picks["balanced"] = Families.Where(f => f.Billions < picks["best"].Billions).LastOrDefault() ?? picks["best"];
        if (picks["quick"].Billions >= picks["balanced"].Billions)
            picks["quick"] = Families.Where(f => f.Billions < picks["balanced"].Billions).LastOrDefault() ?? Families[0];
        return picks;
    }

    /// <summary>The context windows a model can be given, in tokens.</summary>
    public static readonly int[] Contexts = [4096, 8192, 16384, 32768, 65536, 131072];

    /// <summary>
    /// Memory a model needs (models.md 6.9): its weights, a 16-bit KV cache for the context (a
    /// twelfth of the weights when the header does not say), 700 MiB of working buffers, and the
    /// picture reader (projector) when one is on.
    /// </summary>
    public static long Needed(long weights, Gguf? info, int context, long projector = 0) =>
        weights + (info?.KvBytes(context) ?? weights / 12) + (700L << 20) + projector;

    /// <summary>The settings recommended for a model on this computer: context, GPU layers (null: automatic) and whether its picture reader is on.</summary>
    public sealed record Setup(int Context, int? GpuLayers, bool Pictures);

    /// <summary>
    /// Recommends settings for a model (models.md 6.9). <paramref name="gpu"/> is true when it runs
    /// on a graphics card with memory of its own. The budget is 90% of that memory, or half the
    /// system memory without one. Pictures are on when the model has a picture reader and both fit
    /// at 8,192 tokens; the context is the longest that fits the budget, up to the model's limit and
    /// 65,536 tokens (16,384 on the processor, which reads long prompts slowly); all layers go to
    /// the graphics card when the whole model fits there, else llama.cpp decides.
    /// </summary>
    public static Setup Tune(long weights, Gguf? info, long projector, bool gpu, long gpuMemory, long ram)
    {
        var budget = gpu ? (long)(gpuMemory * .9) : (long)(ram * .5);
        long cap = gpu ? 65536 : 16384;
        if (info is { ContextLength: > 0 })
            cap = Math.Min(cap, info.ContextLength);
        bool pictures = projector > 0 && Needed(weights, info, 8192, projector) <= budget;
        var extra = pictures ? projector : 0;
        var fits = Contexts.Where(c => c <= cap && Needed(weights, info, c, extra) <= budget).ToArray();
        var context = fits.Length > 0 ? fits.Max() : Contexts[0];
        int? layers = gpu && fits.Length > 0 ? 999 : null;
        return new(context, layers, pictures);
    }

    static readonly Regex unsuitable =new(@"coder|code|vl\b|vision|embed|abliterat|uncensor|merge|distill|-math|reward|guard|base\b|qat|imatrix-test", RegexOptions.IgnoreCase);

    /// <summary>Finds a trusted repository for a family and the right file in it, or null.</summary>
    public static async Task<(string Repo, Weight Weight)?> Resolve(Family f, CancellationToken ct)
    {
        var repos = await Models.Search(f.Search, ct);
        var name = f.Search.ToLowerInvariant();
        var candidates = repos
            .Where(r =>
            {
                var parts = r.Id.Split('/');
                var model = parts[^1].ToLowerInvariant();
                return parts.Length == 2
                    && Publishers.Contains(parts[0], StringComparer.OrdinalIgnoreCase)
                    && model.Contains(name)
                    && !unsuitable.IsMatch(model.Replace(name, ""));
            })
            .OrderBy(r => Array.FindIndex(Publishers, p => p.Equals(r.Id.Split('/')[0], StringComparison.OrdinalIgnoreCase)))
            .ThenByDescending(r => r.Downloads)
            .Take(3);
        var quant = QuantFor(f.Billions);
        foreach (var repo in candidates)
        {
            var files = await Models.Files(repo.Id, ct);
            var weight = files.Weights.FirstOrDefault(w => w.Name.Contains(quant, StringComparison.OrdinalIgnoreCase))
                ?? files.Weights.FirstOrDefault(w => w.Name.Contains("Q4_K_M", StringComparison.OrdinalIgnoreCase));
            if (weight != null)
                return (repo.Id, weight);
        }
        return null;
    }

    /// <summary>A plain note about a model in use, when it is not suited to the newsroom's work.</summary>
    public static string Caution(string file, Gguf? info)
    {
        var name = Path.GetFileName(file).ToLowerInvariant();
        if (Regex.IsMatch(name, @"coder|code-|starcoder|codestral|deepseek-coder"))
            return "is tuned for writing code rather than reading reporting. Run the test story to see how it does, and compare a general model before relying on it.";
        if (Regex.IsMatch(name, @"vl|vision|llava"))
            return "is built mainly for pictures. Run the test story to see how it handles reporting.";
        if (info is { HasChatTemplate: false })
            return "has no chat template, so it may answer in the wrong form. An instruct model works better.";
        return "";
    }
}
