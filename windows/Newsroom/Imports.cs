using System.IO.Compression;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Xml.Linq;

namespace Newsroom;

/// <summary>
/// Ways of reading what has no text layer, supplied by the app: Windows text recognition for
/// pictures and scanned pages, and the local model for speech.
/// </summary>
public sealed class Readers
{
    /// <summary>Text recognized in a picture file.</summary>
    public Func<string, CancellationToken, Task<string>>? Picture { get; init; }

    /// <summary>Text recognized on one page (from 0) of a PDF.</summary>
    public Func<string, int, CancellationToken, Task<string>>? PdfPage { get; init; }

    /// <summary>A transcript of the speech in an audio or video file.</summary>
    public Func<string, Action<string>, CancellationToken, Task<string>>? Speech { get; init; }
}

/// <summary>What became of one file brought in.</summary>
public sealed record Brought(string Path, long Source, string Note, bool Added);

/// <summary>
/// Brings a reporter's own files into the newsroom's memory: documents, spreadsheets, email,
/// web pages, pictures and recordings. Nothing is sent anywhere; reading happens on this PC.
/// </summary>
public static class Imports
{
    public static readonly string[] Text = [".txt", ".md", ".markdown", ".log", ".json", ".xml", ".csv", ".tsv", ".rtf", ".srt", ".vtt"];
    public static readonly string[] Pages = [".html", ".htm", ".xhtml", ".mht"];
    public static readonly string[] Office = [".pdf", ".docx", ".xlsx", ".pptx", ".odt"];
    public static readonly string[] Mail = [".eml"];
    public static readonly string[] Pictures = [".png", ".jpg", ".jpeg", ".tif", ".tiff", ".bmp", ".gif", ".webp", ".heic"];
    public static readonly string[] Sound = [".wav", ".mp3", ".m4a", ".wma", ".aac", ".flac", ".ogg", ".mp4", ".mov", ".m4v", ".wmv", ".avi", ".mkv"];

    public static IEnumerable<string> Supported => Text.Concat(Pages).Concat(Office).Concat(Mail).Concat(Pictures).Concat(Sound);

    static Imports() => Encoding.RegisterProvider(CodePagesEncodingProvider.Instance);

    const int MaxText = 3_000_000;
    const long MaxFile = 2L << 30;

    /// <summary>Every supported file in the given files and folders, folders searched throughout.</summary>
    public static List<string> Expand(IEnumerable<string> paths)
    {
        var supported = Supported.ToHashSet(StringComparer.OrdinalIgnoreCase);
        var files = new List<string>();
        foreach (var p in paths)
        {
            if (Directory.Exists(p))
            {
                var options = new EnumerationOptions { RecurseSubdirectories = true, IgnoreInaccessible = true, AttributesToSkip = FileAttributes.Hidden | FileAttributes.System };
                files.AddRange(Directory.EnumerateFiles(p, "*", options).Where(f => supported.Contains(Path.GetExtension(f))).Take(5000));
            }
            else if (File.Exists(p))
                files.Add(p);
        }
        return files.Distinct(StringComparer.OrdinalIgnoreCase).ToList();
    }

    public static async Task<List<Brought>> Bring(
        Desk desk,
        IEnumerable<string> paths,
        bool confidential,
        Readers readers,
        Action<string> progress,
        CancellationToken ct
    )
    {
        var files = Expand(paths);
        var results = new List<Brought>();
        for (int i = 0; i < files.Count; i++)
        {
            ct.ThrowIfCancellationRequested();
            var path = files[i];
            var name = Path.GetFileName(path);
            progress($"Bringing in {i + 1} of {files.Count}: {name}");
            try
            {
                var info = new FileInfo(path);
                if (info.Length > MaxFile)
                {
                    results.Add(new(path, 0, "Larger than 2 GB; left out.", false));
                    continue;
                }
                var sha = await Fingerprint(path, ct);
                if (desk.SourceWithFingerprint(sha) is > 0 and var known)
                {
                    results.Add(new(path, known, "Already in the newsroom.", false));
                    continue;
                }
                var (title, body, date, note) = await Read(path, readers, progress, ct);
                body = body.Length > MaxText ? body[..MaxText] : body;
                if (body.Trim().Length < 20)
                {
                    results.Add(new(path, 0, note.Length > 0 ? note : "No readable text found.", false));
                    continue;
                }
                var date0 = date.Length > 0 ? date : info.LastWriteTimeUtc.ToString("O");
                var kept = desk.KeepFile(title.Trim().Length > 0 ? title.Trim() : Path.GetFileNameWithoutExtension(path), path, body, date0);
                desk.SetOrigin(kept.Id, path, sha, confidential);
                results.Add(new(path, kept.Id, note, true));
            }
            catch (OperationCanceledException)
            {
                throw;
            }
            catch (Exception e)
            {
                results.Add(new(path, 0, e.GetBaseException().Message, false));
            }
        }
        return results;
    }

    static async Task<string> Fingerprint(string path, CancellationToken ct)
    {
        await using var stream = File.OpenRead(path);
        return Convert.ToHexString(await SHA256.HashDataAsync(stream, ct)).ToLowerInvariant();
    }

    /// <summary>The title, text, date and any note for one file.</summary>
    public static async Task<(string Title, string Body, string Date, string Note)> Read(string path, Readers readers, Action<string> progress, CancellationToken ct)
    {
        var ext = Path.GetExtension(path).ToLowerInvariant();
        var name = Path.GetFileNameWithoutExtension(path);
        if (Text.Contains(ext))
        {
            var text = await File.ReadAllTextAsync(path, ct);
            if (ext == ".rtf")
                text = Rtf(text);
            if (ext is ".srt" or ".vtt")
                text = Regex.Replace(text, @"(?m)^(\d+|WEBVTT.*|[\d:.,]+ --> [\d:.,]+.*)\r?$", "");
            return (name, text, "", "");
        }
        if (Pages.Contains(ext))
        {
            var html = await File.ReadAllTextAsync(path, ct);
            var title = Regex.Match(html, @"<title[^>]*>(.*?)</title>", RegexOptions.IgnoreCase | RegexOptions.Singleline);
            var body = Wire.Readable(html);
            if (body.Length < 200)
                body = Wire.Plain(Regex.Replace(html, @"<(script|style)\b[^>]*>.*?</\1>", " ", RegexOptions.IgnoreCase | RegexOptions.Singleline));
            return (title.Success ? WebUtility.HtmlDecode(title.Groups[1].Value).Trim() : name, body, "", "");
        }
        switch (ext)
        {
            case ".pdf":
                return await Pdf(path, readers, progress, ct);
            case ".docx":
                return Docx(path);
            case ".odt":
                return Odt(path);
            case ".xlsx":
                return (name, Xlsx(path), "", "");
            case ".pptx":
                return (name, Pptx(path), "", "");
            case ".eml":
                return Email(await File.ReadAllTextAsync(path, Encoding.Latin1, ct), name);
        }
        if (Pictures.Contains(ext))
        {
            if (readers.Picture == null)
                return (name, "", "", "Text recognition is not available.");
            var text = await readers.Picture(path, ct);
            return (name, text, "", text.Trim().Length < 20 ? "No legible text in this picture." : "Text read by Windows text recognition; check it against the picture.");
        }
        if (Sound.Contains(ext))
        {
            if (readers.Speech == null)
                return (name, "", "", "Transcribing needs a model that hears audio. Choose one on the Models page.");
            var text = await readers.Speech(path, progress, ct);
            return (name, text, "", "Transcript made by the local model; check quotes against the recording.");
        }
        return (name, "", "", "This kind of file is not supported.");
    }

    // ---- PDF ----------------------------------------------------------------------------

    static async Task<(string, string, string, string)> Pdf(string path, Readers readers, Action<string> progress, CancellationToken ct)
    {
        var name = Path.GetFileNameWithoutExtension(path);
        var pages = new List<string>();
        string title = name, date = "";
        int count;
        using (var document = UglyToad.PdfPig.PdfDocument.Open(path))
        {
            count = document.NumberOfPages;
            if (document.Information.Title is { Length: > 3 } t && !t.Contains("Microsoft Word", StringComparison.OrdinalIgnoreCase))
                title = t.Trim();
            if (document.Information.GetCreatedDateTimeOffset() is { } created)
                date = created.UtcDateTime.ToString("O");
            foreach (var page in document.GetPages())
            {
                ct.ThrowIfCancellationRequested();
                pages.Add(UglyToad.PdfPig.DocumentLayoutAnalysis.TextExtractor.ContentOrderTextExtractor.GetText(page));
            }
        }
        // Pages with no text layer are scans: read them with text recognition.
        int scanned = 0;
        for (int i = 0; i < pages.Count; i++)
            if (pages[i].Trim().Length < 25 && readers.PdfPage != null)
            {
                progress($"Reading scanned page {i + 1} of {count} of {name}");
                pages[i] = await readers.PdfPage(path, i, ct);
                scanned++;
            }
        var body = string.Join("\n\n", pages.Select((p, i) => $"[Page {i + 1}]\n{p.Trim()}"));
        var note = scanned == 0 ? "" : $"{scanned} scanned page{(scanned == 1 ? "" : "s")} read by text recognition; check quotes against the original.";
        return (title, body, date, note);
    }

    // ---- Office files ----------------------------------------------------------------------

    static XDocument? Part(ZipArchive zip, string name)
    {
        var entry = zip.GetEntry(name);
        if (entry == null)
            return null;
        using var s = entry.Open();
        return XDocument.Load(s);
    }

    static string Words(XElement e, string ns) =>
        string.Concat(e.Descendants().Where(d => d.Name.LocalName == "t" && d.Name.NamespaceName == ns).Select(d => d.Value));

    static (string, string, string, string) Docx(string path)
    {
        using var zip = ZipFile.OpenRead(path);
        const string w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
        var doc = Part(zip, "word/document.xml") ?? throw new InvalidDataException("This Word file has no document.");
        var paragraphs = doc.Descendants(XName.Get("p", w)).Select(p => Words(p, w)).Where(t => t.Trim().Length > 0);
        var core = Part(zip, "docProps/core.xml");
        var title = core?.Descendants().FirstOrDefault(e => e.Name.LocalName == "title")?.Value ?? "";
        var created = core?.Descendants().FirstOrDefault(e => e.Name.LocalName == "created")?.Value ?? "";
        return (title.Length > 3 ? title : Path.GetFileNameWithoutExtension(path), string.Join("\n", paragraphs), created, "");
    }

    static (string, string, string, string) Odt(string path)
    {
        using var zip = ZipFile.OpenRead(path);
        var doc = Part(zip, "content.xml") ?? throw new InvalidDataException("This document has no content.");
        var paragraphs = doc.Descendants().Where(e => e.Name.LocalName is "p" or "h").Select(e => e.Value).Where(t => t.Trim().Length > 0);
        return (Path.GetFileNameWithoutExtension(path), string.Join("\n", paragraphs), "", "");
    }

    static string Xlsx(string path)
    {
        using var zip = ZipFile.OpenRead(path);
        const string s = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        var shared = Part(zip, "xl/sharedStrings.xml")?.Root?.Elements(XName.Get("si", s)).Select(si => Words(si, s)).ToList() ?? [];
        var workbook = Part(zip, "xl/workbook.xml");
        var names = workbook?.Descendants(XName.Get("sheet", s)).Select(e => (string?)e.Attribute("name") ?? "Sheet").ToList() ?? [];
        var output = new StringBuilder();
        var sheets = zip.Entries.Where(e => Regex.IsMatch(e.FullName, @"^xl/worksheets/sheet\d+\.xml$"))
            .OrderBy(e => int.Parse(Regex.Match(e.FullName, @"\d+").Value)).ToList();
        int rows = 0;
        for (int n = 0; n < sheets.Count && rows < 50_000; n++)
        {
            output.AppendLine($"[Sheet: {(n < names.Count ? names[n] : "Sheet " + (n + 1))}]");
            var sheet = Part(zip, sheets[n].FullName);
            foreach (var row in sheet?.Descendants(XName.Get("row", s)) ?? [])
            {
                var cells = row.Elements(XName.Get("c", s)).Select(c =>
                {
                    var type = (string?)c.Attribute("t");
                    var v = c.Element(XName.Get("v", s))?.Value ?? "";
                    if (type == "s" && int.TryParse(v, out var i) && i < shared.Count)
                        return shared[i];
                    if (type == "inlineStr")
                        return Words(c, s);
                    return v;
                });
                var line = string.Join("\t", cells);
                if (line.Trim().Length > 0)
                {
                    output.AppendLine(line);
                    rows++;
                }
            }
        }
        return output.ToString();
    }

    static string Pptx(string path)
    {
        using var zip = ZipFile.OpenRead(path);
        const string a = "http://schemas.openxmlformats.org/drawingml/2006/main";
        var slides = zip.Entries.Where(e => Regex.IsMatch(e.FullName, @"^ppt/slides/slide\d+\.xml$"))
            .OrderBy(e => int.Parse(Regex.Match(e.FullName, @"\d+").Value));
        var output = new StringBuilder();
        int n = 1;
        foreach (var slide in slides)
        {
            var doc = Part(zip, slide.FullName);
            var paragraphs = doc?.Descendants(XName.Get("p", a)).Select(p => Words(p, a)).Where(t => t.Trim().Length > 0) ?? [];
            output.AppendLine($"[Slide {n++}]");
            foreach (var p in paragraphs)
                output.AppendLine(p);
        }
        return output.ToString();
    }

    static string Rtf(string rtf)
    {
        var text = Regex.Replace(rtf, @"\\par[d]?", "\n");
        text = Regex.Replace(text, @"\\'([0-9a-f]{2})", m => ((char)Convert.ToInt32(m.Groups[1].Value, 16)).ToString());
        text = Regex.Replace(text, @"\{\\\*[^{}]*\}|\\[a-z]+-?\d* ?|[{}]", "");
        return text;
    }

    // ---- Email ---------------------------------------------------------------------------

    /// <summary>Reads a saved email: who wrote to whom and when, then the readable body.</summary>
    public static (string Title, string Body, string Date, string Note) Email(string raw, string fallback)
    {
        var (headers, body) = Headers(raw);
        string H(string name) => Words(headers.GetValueOrDefault(name.ToLowerInvariant(), ""));
        var text = Body(headers, body);
        var date = "";
        var dateHeader = Regex.Replace(H("Date"), @"\s*\(.*\)\s*$", "");
        if (DateTimeOffset.TryParse(dateHeader, System.Globalization.CultureInfo.InvariantCulture, System.Globalization.DateTimeStyles.AllowWhiteSpaces, out var when))
            date = when.UtcDateTime.ToString("O");
        var head = $"From: {H("From")}\nTo: {H("To")}\n" + (H("Cc").Length > 0 ? $"Cc: {H("Cc")}\n" : "") + $"Date: {H("Date")}\nSubject: {H("Subject")}\n\n";
        var subject = H("Subject");
        return (subject.Length > 0 ? subject : fallback, head + text.Trim(), date, "");
    }

    static (Dictionary<string, string> Headers, string Body) Headers(string raw)
    {
        raw = raw.Replace("\r\n", "\n");
        var split = raw.IndexOf("\n\n", StringComparison.Ordinal);
        var head = split < 0 ? raw : raw[..split];
        var body = split < 0 ? "" : raw[(split + 2)..];
        var headers = new Dictionary<string, string>();
        string? last = null;
        foreach (var line in head.Split('\n'))
        {
            if (line.Length > 0 && char.IsWhiteSpace(line[0]) && last != null)
                headers[last] += " " + line.Trim();
            else if (line.IndexOf(':') is > 0 and var colon)
            {
                last = line[..colon].Trim().ToLowerInvariant();
                headers[last] = line[(colon + 1)..].Trim();
            }
        }
        return (headers, body);
    }

    static string Body(Dictionary<string, string> headers, string body)
    {
        var type = headers.GetValueOrDefault("content-type", "text/plain");
        var boundary = Regex.Match(type, @"boundary=""?([^"";]+)""?", RegexOptions.IgnoreCase);
        if (type.StartsWith("multipart/", StringComparison.OrdinalIgnoreCase) && boundary.Success)
        {
            var parts = body.Split("--" + boundary.Groups[1].Value)
                .Select(p => p.TrimStart('\n'))
                .Where(p => p.Length > 0 && !p.StartsWith("--"))
                .Select(p => Headers(p))
                .ToList();
            var plain = parts.FirstOrDefault(p => p.Headers.GetValueOrDefault("content-type", "text/plain").StartsWith("text/plain", StringComparison.OrdinalIgnoreCase) && !p.Headers.ContainsKey("content-disposition"));
            var html = parts.FirstOrDefault(p => p.Headers.GetValueOrDefault("content-type", "").StartsWith("text/html", StringComparison.OrdinalIgnoreCase));
            var nested = parts.FirstOrDefault(p => p.Headers.GetValueOrDefault("content-type", "").StartsWith("multipart/", StringComparison.OrdinalIgnoreCase));
            var attachments = parts.Select(p => Regex.Match(p.Headers.GetValueOrDefault("content-disposition", "") + " " + p.Headers.GetValueOrDefault("content-type", ""), @"(?:file)?name\*?=""?([^"";]+)""?", RegexOptions.IgnoreCase))
                .Where(m => m.Success).Select(m => Words(m.Groups[1].Value)).ToList();
            var main = plain.Headers != null ? Body(plain.Headers, plain.Body)
                : nested.Headers != null ? Body(nested.Headers, nested.Body)
                : html.Headers != null ? Body(html.Headers, html.Body)
                : "";
            return main + (attachments.Count > 0 ? "\n\nAttachments: " + string.Join(", ", attachments) : "");
        }
        var encoding = headers.GetValueOrDefault("content-transfer-encoding", "").ToLowerInvariant();
        var charset = Regex.Match(type, @"charset=""?([\w-]+)", RegexOptions.IgnoreCase);
        var bytes = encoding switch
        {
            "base64" => TryBase64(body),
            "quoted-printable" => QuotedPrintable(body),
            _ => Encoding.Latin1.GetBytes(body),
        };
        var text = Decode(bytes, charset.Success ? charset.Groups[1].Value : "utf-8");
        return type.StartsWith("text/html", StringComparison.OrdinalIgnoreCase) ? Wire.Plain(Regex.Replace(text, @"<(br|p|div|tr)\b[^>]*>", "\n", RegexOptions.IgnoreCase)) : text;
    }

    static byte[] TryBase64(string s)
    {
        try
        {
            return Convert.FromBase64String(Regex.Replace(s, @"\s", ""));
        }
        catch (FormatException)
        {
            return Encoding.Latin1.GetBytes(s);
        }
    }

    static byte[] QuotedPrintable(string s)
    {
        s = Regex.Replace(s, "=\r?\n", "");
        var bytes = new List<byte>(s.Length);
        for (int i = 0; i < s.Length; i++)
            if (s[i] == '=' && i + 2 < s.Length && Uri.IsHexDigit(s[i + 1]) && Uri.IsHexDigit(s[i + 2]))
            {
                bytes.Add(Convert.ToByte(s.Substring(i + 1, 2), 16));
                i += 2;
            }
            else
                bytes.Add((byte)s[i]);
        return bytes.ToArray();
    }

    static string Decode(byte[] bytes, string charset)
    {
        try
        {
            return Encoding.GetEncoding(charset).GetString(bytes);
        }
        catch (ArgumentException)
        {
            return Encoding.UTF8.GetString(bytes);
        }
    }

    /// <summary>Decodes header words like =?utf-8?B?...?= and =?iso-8859-1?Q?...?=.</summary>
    static string Words(string header) =>
        Regex.Replace(header, @"=\?([\w-]+)\?([BbQq])\?([^?]*)\?=\s*", m =>
        {
            var data = m.Groups[2].Value.ToUpperInvariant() == "B"
                ? TryBase64(m.Groups[3].Value)
                : QuotedPrintable(m.Groups[3].Value.Replace('_', ' '));
            return Decode(data, m.Groups[1].Value);
        });
}
