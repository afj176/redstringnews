using System.Runtime.Versioning;

namespace Newsroom;

/// <summary>
/// Windows file encryption (EFS) for the newsroom's own data: the memory, pictures and kept
/// copies. Files are readable only by this Windows account. Models and the model runtime are
/// left alone; they hold nothing about the reporting and are large. Changes happen at start,
/// before the database is open.
/// </summary>
[SupportedOSPlatform("windows")]
public static class Protection
{
    const string Encrypt = "encrypt.pending", Decrypt = "decrypt.pending";
    static readonly string[] Folders = ["media", "snapshots"];

    public static bool Encrypted(string root)
    {
        var db = Path.Combine(root, "desk.sqlite3");
        return File.Exists(db) && File.GetAttributes(db).HasFlag(FileAttributes.Encrypted);
    }

    public static string Pending(string root) =>
        File.Exists(Path.Combine(root, Encrypt)) ? "encrypt" : File.Exists(Path.Combine(root, Decrypt)) ? "decrypt" : "";

    /// <summary>Asks for encryption to be turned on or off at the next start.</summary>
    public static void Request(string root, bool on)
    {
        File.Delete(Path.Combine(root, on ? Decrypt : Encrypt));
        File.WriteAllText(Path.Combine(root, on ? Encrypt : Decrypt), DateTime.UtcNow.ToString("O"));
    }

    public static void Cancel(string root)
    {
        File.Delete(Path.Combine(root, Encrypt));
        File.Delete(Path.Combine(root, Decrypt));
    }

    /// <summary>Applies a pending change. Returns a sentence for the editor, or "" when nothing was pending.</summary>
    public static string ApplyPending(string root)
    {
        var mode = Pending(root);
        if (mode.Length == 0)
            return "";
        Cancel(root);
        bool on = mode == "encrypt";
        int done = 0;
        void One(string path)
        {
            if (on)
                File.Encrypt(path);
            else
                File.Decrypt(path);
            done++;
        }
        try
        {
            // The folder itself first, so files made from now on are encrypted too.
            One(root);
            foreach (var f in Directory.EnumerateFiles(root, "desk.sqlite3*"))
                One(f);
            foreach (var f in Directory.EnumerateFiles(root, "*.json").Concat(Directory.EnumerateFiles(root, "*.txt")))
                One(f);
            foreach (var d in Folders.Select(d => Path.Combine(root, d)).Concat(Directory.EnumerateDirectories(root, "before-restore-*")))
            {
                if (!Directory.Exists(d))
                    continue;
                One(d);
                foreach (var sub in Directory.EnumerateDirectories(d, "*", SearchOption.AllDirectories))
                    One(sub);
                foreach (var f in Directory.EnumerateFiles(d, "*", SearchOption.AllDirectories))
                    One(f);
            }
            return on
                ? $"The newsroom's files are encrypted for this Windows account ({done} files and folders)."
                : $"Encryption is off for the newsroom's files ({done} files and folders).";
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or PlatformNotSupportedException)
        {
            return on
                ? "Windows could not encrypt the newsroom's files: " + e.Message + " File encryption needs Windows Pro, Enterprise or Education and an NTFS drive. BitLocker device encryption protects the whole drive instead."
                : "Windows could not turn encryption off: " + e.Message;
        }
    }
}
