namespace Newsroom;

/// <summary>
/// Embeds everything the newsroom stores, passages and facts alike, into sqlite-vec so it
/// can be searched by meaning. Runs a small embedding model in its own local llama.cpp
/// process. When no embedding model is chosen, a small one (BGE small, about 36 MB) is
/// installed the first time it is needed, so search by meaning never needs setting up.
/// </summary>
public sealed class Embedder(Desk desk) : IDisposable
{
    public const string DefaultRepo = "ggml-org/bge-small-en-v1.5-Q8_0-GGUF";

    readonly SemaphoreSlim gate = new(1, 1);
    Models? engine;
    string stamp = "";
    string path = "";

    async Task<string> Model(Action<string> progress, CancellationToken ct)
    {
        var chosen = desk.Setting("embedding");
        if (File.Exists(chosen))
            return chosen;
        progress("Installing the search model (about 36 MB, once)");
        using var library = new Models(desk.Root);
        var weight = (await Models.Files(DefaultRepo, ct)).Weights.First();
        var installed = await library.Install(
            DefaultRepo,
            weight,
            p => progress(p.Total > 0 ? $"Installing the search model: {100 * p.Done / p.Total}%" : "Installing the search model"),
            ct
        );
        desk.Set("embedding", installed);
        return installed;
    }

    async Task<Models> Engine(Action<string> progress, CancellationToken ct)
    {
        path = await Model(progress, ct);
        engine ??= new Models(desk.Root) { Context = 2048 };
        await engine.Ready(path, progress, ct, true);
        var current = "v3|" + Path.GetFileName(path) + "|" + new FileInfo(path).Length;
        if (current != stamp)
        {
            var probe = await engine.Embed(["probe"], ct);
            desk.PrepareVectors(current, probe[0].Length);
            stamp = current;
        }
        return engine;
    }

    // BGE models retrieve better when a search is introduced as one.
    string AsQuery(string text) =>
        Path.GetFileName(path).Contains("bge", StringComparison.OrdinalIgnoreCase)
            ? "Represent this sentence for searching relevant passages: " + text
            : text;

    /// <summary>The vector for a search, or null when vector search cannot run on this PC.</summary>
    public async Task<float[]?> Query(string text, Action<string> progress, CancellationToken ct)
    {
        if (!desk.CanSearchVectors)
            return null;
        await gate.WaitAsync(ct);
        try
        {
            var e = await Engine(progress, ct);
            return (await e.Embed([AsQuery(text)], ct))[0];
        }
        finally
        {
            gate.Release();
        }
    }

    /// <summary>Embeds texts as documents (not searches), for comparing them with each other.</summary>
    public async Task<float[][]> Documents(IReadOnlyList<string> texts, Action<string> progress, CancellationToken ct)
    {
        await gate.WaitAsync(ct);
        try
        {
            var e = await Engine(progress, ct);
            return await e.Embed(texts, ct);
        }
        finally
        {
            gate.Release();
        }
    }

    /// <summary>
    /// Embeds every passage and fact that has no vector yet, newest first. Returns how many
    /// were embedded. Safe to call often: it does nothing when everything is indexed.
    /// </summary>
    public async Task<int> CatchUp(Action<string> progress, CancellationToken ct, int limit = int.MaxValue)
    {
        if (!desk.CanSearchVectors)
            return 0;
        await gate.WaitAsync(ct);
        try
        {
            int done = 0;
            var (_, passages, embedded, _, _) = desk.Holdings();
            var total = passages - embedded;
            foreach (var facts in new[] { false, true })
            {
                while (done < limit)
                {
                    var rows = desk.Unembedded(facts, 32);
                    if (rows.Count == 0)
                        break;
                    var e = await Engine(progress, ct);
                    var vectors = await e.Embed(rows.Select(r => r.Text[..Math.Min(r.Text.Length, 1600)]).ToList(), ct);
                    desk.PutVectors(facts, rows.Select((r, i) => (r.Id, vectors[i])).ToList());
                    done += rows.Count;
                    if (!facts)
                        progress($"Indexing for search: {Math.Min(done, total)} of {total} passages");
                }
            }
            return done;
        }
        finally
        {
            gate.Release();
        }
    }

    public void Dispose()
    {
        engine?.Dispose();
        engine = null;
    }
}

public static class Semantic
{
    /// <summary>Stored sources ranked by words and meaning together, best first.</summary>
    /// <remarks>Sources marked confidential are left out unless asked for: this feeds web research.</remarks>
    public static async Task<Article[]> Search(Desk desk, string query, Action<string> progress, CancellationToken ct, bool confidential = false)
    {
        var secret = confidential ? [] : desk.Confidential();
        float[]? vector = null;
        try
        {
            await desk.Vectors.CatchUp(progress, ct, 4000);
            vector = await desk.Vectors.Query(query, progress, ct);
        }
        catch (Exception e) when (e is HttpRequestException or IOException or InvalidOperationException && !ct.IsCancellationRequested)
        {
            progress("Search by meaning is unavailable, so this search uses words only: " + e.Message);
        }
        return desk.Find(query, vector, 40)
            .Where(p => !secret.Contains(p.Passage.Article))
            .GroupBy(p => p.Passage.Article)
            .Select(g => desk.ArticleById(g.Key))
            .OfType<Article>()
            .Take(10)
            .ToArray();
    }
}
