using System.Security.Cryptography;

namespace Newsroom;

/// <summary>
/// Copies of web sources as they stood when a story cited them, so a page that later changes
/// or disappears can still be shown. Copies stay on this PC and are never sent anywhere.
/// </summary>
public static class Snapshots
{
    /// <summary>Keeps a copy of a source now. Returns the copy, or null for sources that are not web pages.</summary>
    public static async Task<Snapshot?> Keep(Desk desk, Article source, CancellationToken ct)
    {
        if (!source.Url.StartsWith("http", StringComparison.OrdinalIgnoreCase))
            return null;
        var (bytes, type) = await Research.Raw(source.Url, ct);
        if (bytes.Length == 0)
            return null;
        var hash = Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant();
        var last = desk.Snapshots(source.Id).FirstOrDefault();
        // An unchanged page needs no second copy.
        if (last != null && last.Sha256 == hash && File.Exists(last.File))
            return last;
        var folder = Path.Combine(desk.Root, "snapshots");
        Directory.CreateDirectory(folder);
        var ext = type switch
        {
            "application/pdf" => ".pdf",
            "application/json" => ".json",
            "text/plain" => ".txt",
            "text/xml" or "application/xml" => ".xml",
            _ => ".html",
        };
        var taken = DateTime.UtcNow;
        var file = Path.Combine(folder, $"{source.Id}-{taken:yyyyMMddHHmmss}{ext}");
        await File.WriteAllBytesAsync(file, bytes, ct);
        desk.AddSnapshot(source.Id, taken.ToString("O"), hash, file, "");
        return desk.Snapshots(source.Id).FirstOrDefault();
    }

    /// <summary>Keeps copies of every web source a draft cites that has no copy yet. Returns how many were kept.</summary>
    public static async Task<int> KeepCited(Desk desk, IEnumerable<long> cited, Action<string> progress, CancellationToken ct)
    {
        int kept = 0;
        foreach (var id in cited.Distinct())
        {
            if (desk.ArticleById(id) is not { } a || desk.Snapshots(id).Count > 0)
                continue;
            try
            {
                if (await Keep(desk, a, ct) != null)
                {
                    kept++;
                    progress($"Kept a copy of {a.Domain}");
                }
            }
            catch (Exception e) when (e is HttpRequestException or TaskCanceledException or IOException && !ct.IsCancellationRequested)
            {
                progress($"Could not keep a copy of {a.Domain}: {e.Message}");
            }
        }
        return kept;
    }
}
