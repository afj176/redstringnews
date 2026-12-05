using System.IO.Compression;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace Newsroom;

/// <summary>
/// The whole newsroom in one file: the memory database, pictures and media, and kept copies of
/// cited pages. Models are left out (they can be downloaded again and are large). Restoring
/// happens at the next start, before anything opens the database, and keeps what was there.
/// </summary>
public static class Backup
{
    const string Pending = "restore.pending";
    static readonly string[] Folders = ["media", "snapshots", "packs"];

    public sealed record Contents(string Created, string Machine, int Files, long Bytes, int Sources, int Facts, int Cases);

    public static Contents Create(Desk desk, string path, Action<string> progress, CancellationToken ct)
    {
        var temp = path + ".partial";
        var db = Path.Combine(Path.GetTempPath(), $"rsn-backup-{Guid.NewGuid():N}.sqlite3");
        try
        {
            progress("Copying the memory");
            desk.CopyDatabase(db);
            int files = 0;
            long bytes = 0;
            var sums = new StringBuilder();
            Contents about;
            using (var zip = ZipFile.Open(temp, ZipArchiveMode.Create))
            {
                void Add(string file, string name)
                {
                    ct.ThrowIfCancellationRequested();
                    zip.CreateEntryFromFile(file, name, CompressionLevel.Fastest);
                    using var s = File.OpenRead(file);
                    sums.AppendLine($"{Convert.ToHexString(SHA256.HashData(s)).ToLowerInvariant()}  {name}");
                    files++;
                    bytes += new FileInfo(file).Length;
                }
                Add(db, "desk.sqlite3");
                foreach (var folder in Folders)
                {
                    var full = Path.Combine(desk.Root, folder);
                    if (!Directory.Exists(full))
                        continue;
                    progress($"Adding {folder}");
                    foreach (var f in Directory.EnumerateFiles(full, "*", SearchOption.AllDirectories))
                        Add(f, folder + "/" + Path.GetRelativePath(full, f).Replace('\\', '/'));
                }
                about = new Contents(
                    DateTime.UtcNow.ToString("O"),
                    "Windows",
                    files,
                    bytes,
                    desk.Articles().Count,
                    desk.Holdings().Facts,
                    desk.Cases().Count
                );
                using (var w = new StreamWriter(zip.CreateEntry("checksums.sha256").Open()))
                    w.Write(sums.ToString());
                using (var w = new StreamWriter(zip.CreateEntry("backup.json").Open()))
                    w.Write(JsonSerializer.Serialize(about, new JsonSerializerOptions { WriteIndented = true }));
                progress("Finishing");
            }
            File.Move(temp, path, true);
            return about;
        }
        finally
        {
            File.Delete(db);
            if (File.Exists(temp))
                File.Delete(temp);
        }
    }

    /// <summary>Reads what a backup holds, and checks every file against its checksum.</summary>
    public static Contents Inspect(string path)
    {
        using var zip = ZipFile.OpenRead(path);
        var about = zip.GetEntry("backup.json") ?? throw new InvalidDataException("This is not a Red String News backup.");
        if (zip.GetEntry("desk.sqlite3") == null)
            throw new InvalidDataException("This backup has no memory in it.");
        Contents contents;
        using (var s = about.Open())
            contents = JsonSerializer.Deserialize<Contents>(s) ?? throw new InvalidDataException("The backup's description is unreadable.");
        var sums = zip.GetEntry("checksums.sha256");
        if (sums != null)
        {
            using var r = new StreamReader(sums.Open());
            while (r.ReadLine() is { } line)
            {
                var parts = line.Split("  ", 2);
                if (parts.Length != 2)
                    continue;
                var entry = zip.GetEntry(parts[1]) ?? throw new InvalidDataException($"The backup is missing {parts[1]}.");
                using var e = entry.Open();
                if (!Convert.ToHexString(SHA256.HashData(e)).Equals(parts[0], StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException($"{parts[1]} in the backup is damaged.");
            }
        }
        return contents;
    }

    /// <summary>Sets a checked backup to be restored at the next start.</summary>
    public static void Stage(string root, string path)
    {
        Inspect(path);
        File.WriteAllText(Path.Combine(root, Pending), Path.GetFullPath(path));
    }

    public static bool Staged(string root) => File.Exists(Path.Combine(root, Pending));

    public static void Unstage(string root) => File.Delete(Path.Combine(root, Pending));

    /// <summary>
    /// Restores a staged backup. Call before opening the desk. What was there moves to a
    /// before-restore folder rather than being deleted. Returns that folder, or "" when nothing was staged.
    /// </summary>
    public static string ApplyPending(string root)
    {
        var marker = Path.Combine(root, Pending);
        if (!File.Exists(marker))
            return "";
        var path = File.ReadAllText(marker).Trim();
        File.Delete(marker);
        if (!File.Exists(path))
            return "";
        var keep = Path.Combine(root, $"before-restore-{DateTime.Now:yyyyMMdd-HHmmss}");
        Directory.CreateDirectory(keep);
        foreach (var f in new[] { "desk.sqlite3", "desk.sqlite3-wal", "desk.sqlite3-shm" })
            if (File.Exists(Path.Combine(root, f)))
                File.Move(Path.Combine(root, f), Path.Combine(keep, f));
        foreach (var d in Folders)
            if (Directory.Exists(Path.Combine(root, d)))
                Directory.Move(Path.Combine(root, d), Path.Combine(keep, d));
        var full = Path.GetFullPath(root) + Path.DirectorySeparatorChar;
        using var zip = ZipFile.OpenRead(path);
        foreach (var e in zip.Entries)
        {
            if (e.FullName.EndsWith('/') || e.FullName is "backup.json" or "checksums.sha256")
                continue;
            var target = Path.GetFullPath(Path.Combine(root, e.FullName));
            // Nothing may land outside the newsroom folder.
            if (!target.StartsWith(full, StringComparison.OrdinalIgnoreCase))
                continue;
            if (e.FullName != "desk.sqlite3" && !Folders.Any(d => e.FullName.StartsWith(d + "/")))
                continue;
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            e.ExtractToFile(target, true);
        }
        return keep;
    }
}
