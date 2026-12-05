using System.Globalization;
using System.IO.Compression;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Xml.Linq;

namespace Newsroom;

/// <summary>How much to take out, and what to leave behind.</summary>
/// <param name="SourceText">Include a copy of each source's text (evidence packs).</param>
/// <param name="TrustedOnly">Only facts an editor checked, or that come straight from a record.</param>
/// <param name="Confidential">Include sources marked confidential. Off unless asked for.</param>
public sealed record ExportOptions(bool SourceText = true, bool TrustedOnly = false, bool Confidential = false);

/// <summary>Everything an export draws on, with sources numbered for citation.</summary>
public sealed class Bundle
{
    public string Title { get; init; } = "";
    public List<Article> Sources { get; } = [];
    public List<Fact> Facts { get; } = [];
    public List<(Passage Passage, string Note)> Passages { get; } = [];
    public List<PartyRow> Parties { get; } = [];
    public List<Link> Links { get; } = [];
    public Dictionary<(string Kind, long Ref), string> Notes { get; } = [];
    public int LeftOut { get; set; }

    public int Number(long source)
    {
        var i = Sources.FindIndex(a => a.Id == source);
        return i + 1;
    }
}

public static class Exports
{
    public static readonly (string Key, string Name, string What, string Extension)[] Formats =
    [
        ("pack", "Evidence pack", "A readable dossier with numbered citations, the facts as a spreadsheet, a timeline, and a copy of every source, with checksums so anyone can confirm nothing changed.", ".zip"),
        ("dossier", "Dossier", "One readable document: parties, dated facts with their quotes, and numbered sources.", ".md"),
        ("facts", "Spreadsheet of facts", "One row per fact: who, what, whom, when, the exact quote, the source and how it was checked.", ".csv"),
        ("timeline", "Timeline", "Dated events in order, ready for a graphic or a calendar.", ".csv"),
        ("citations", "Citations", "A numbered list of sources with when they were kept and archive links.", ".md"),
        ("json", "Data", "Parties, facts, sources and links as JSON for other tools.", ".json"),
        ("graph", "Network", "Parties and their ties as GraphML for Gephi, yEd or similar.", ".graphml"),
    ];

    /// <summary>Gathers what the chosen things stand for: a party brings its facts, a source its facts too.</summary>
    public static Bundle Gather(Desk desk, string title, IEnumerable<(string Kind, long Ref, string Note)> things, ExportOptions o)
    {
        var b = new Bundle { Title = title };
        var secret = desk.Confidential();
        var facts = new Dictionary<long, Fact>();
        var sources = new List<long>();
        void Source(long id)
        {
            if (!sources.Contains(id))
                sources.Add(id);
        }
        foreach (var (kind, id, note) in things)
        {
            if (note.Length > 0)
                b.Notes[(kind, id)] = note;
            switch (kind)
            {
                case "source":
                    Source(id);
                    foreach (var f in desk.FactsFrom([id]))
                        facts.TryAdd(f.Id, f);
                    break;
                case "passage":
                    if (desk.PassagesOf([id]).FirstOrDefault() is { } p)
                    {
                        b.Passages.Add((p, note));
                        Source(p.Article);
                    }
                    break;
                case "fact":
                    foreach (var f in desk.FactsByIds([id]))
                        facts.TryAdd(f.Id, f);
                    break;
                case "party":
                    if (desk.Party(id) is { } party)
                        b.Parties.Add(party);
                    foreach (var f in desk.FactsAbout(id))
                        facts.TryAdd(f.Id, f);
                    break;
                case "link":
                    var link = desk.LinkById(id);
                    if (link != null)
                    {
                        b.Links.Add(link);
                        foreach (var f in desk.FactsByIds(link.Facts))
                            facts.TryAdd(f.Id, f);
                    }
                    break;
            }
        }
        foreach (var f in facts.Values.OrderBy(f => f.Date.Length == 0).ThenBy(f => f.Date))
        {
            if (o.TrustedOnly && f.Status is not ("accepted" or "record"))
                continue;
            if (!o.Confidential && secret.Contains(f.Source))
            {
                b.LeftOut++;
                continue;
            }
            b.Facts.Add(f);
            Source(f.Source);
        }
        foreach (var id in sources)
        {
            if (!o.Confidential && secret.Contains(id))
            {
                b.LeftOut++;
                continue;
            }
            if (desk.ArticleById(id) is { } a)
                b.Sources.Add(a);
        }
        b.Passages.RemoveAll(p => b.Number(p.Passage.Article) == 0);
        // Parties named by the facts, when the selection did not name them itself.
        var named = b.Parties.Select(p => p.Id).ToHashSet();
        foreach (var id in b.Facts.SelectMany(f => new[] { f.Subject, f.Object }).Where(id => id > 0).Distinct())
            if (named.Add(id) && desk.Party(id) is { } p)
                b.Parties.Add(p);
        return b;
    }

    static string Trust(Fact f) =>
        f.Status switch
        {
            "accepted" => "checked by an editor",
            "record" => "from an official record",
            _ => f.Origin == "editor" ? "added by an editor" : "read by the model, not yet checked",
        };

    // ---- Formats ----------------------------------------------------------------------

    public static string Dossier(Desk desk, Bundle b)
    {
        var md = new StringBuilder();
        md.AppendLine($"# {b.Title}");
        md.AppendLine();
        md.AppendLine($"Prepared {DateTime.Now:d MMMM yyyy} from the Red String News memory. {b.Facts.Count} facts from {b.Sources.Count} sources. Every fact quotes its source; numbers in brackets refer to the sources at the end.");
        if (b.LeftOut > 0)
            md.AppendLine($"\n{b.LeftOut} confidential items were left out.");
        if (b.Parties.Count > 0)
        {
            md.AppendLine("\n## Parties\n");
            foreach (var p in b.Parties.OrderByDescending(p => p.Facts))
            {
                md.AppendLine($"- **{p.Name}** ({p.Kind}){(b.Notes.TryGetValue(("party", p.Id), out var n) ? " — " + n : "")}");
            }
        }
        if (b.Links.Count > 0)
        {
            md.AppendLine("\n## Possible links (leads, not findings)\n");
            foreach (var l in b.Links)
                md.AppendLine($"- {l.Title}{(b.Notes.TryGetValue(("link", l.Id), out var n) ? " — " + n : "")}");
        }
        if (b.Facts.Count > 0)
        {
            md.AppendLine("\n## What is on file, in order\n");
            foreach (var f in b.Facts)
            {
                md.AppendLine($"- **{(f.Date.Length > 0 ? f.Date : "Undated")}** — {f.Sentence}. “{f.Quote}” [{b.Number(f.Source)}] _({Trust(f)})_");
                if (b.Notes.TryGetValue(("fact", f.Id), out var n))
                    md.AppendLine($"  - Note: {n}");
            }
        }
        if (b.Passages.Count > 0)
        {
            md.AppendLine("\n## Passages\n");
            foreach (var (p, note) in b.Passages)
            {
                md.AppendLine($"> {Regex.Replace(p.Text, @"\s+", " ").Trim()} [{b.Number(p.Article)}]\n");
                if (note.Length > 0)
                    md.AppendLine($"Note: {note}\n");
            }
        }
        md.AppendLine("\n## Sources\n");
        md.Append(Citations(desk, b, false));
        return md.ToString();
    }

    public static string Citations(Desk desk, Bundle b, bool heading = true)
    {
        var md = new StringBuilder();
        if (heading)
            md.AppendLine($"# Sources: {b.Title}\n");
        for (int i = 0; i < b.Sources.Count; i++)
        {
            var a = b.Sources[i];
            var where = a.Url.StartsWith("file:", StringComparison.OrdinalIgnoreCase) ? "Your file: " + Uri.UnescapeDataString(new Uri(a.Url).LocalPath) : a.Url;
            md.Append($"[{i + 1}] {a.Title}. {a.Domain}. {Day(a.Date)}. {where}");
            var copy = desk.Snapshots(a.Id).FirstOrDefault();
            if (copy != null)
                md.Append($" Copy kept {Day(copy.Taken)}, SHA-256 {copy.Sha256[..16]}…");
            if (desk.IsConfidential(a.Id))
                md.Append(" CONFIDENTIAL.");
            md.AppendLine();
            if (b.Notes.TryGetValue(("source", a.Id), out var n))
                md.AppendLine($"    Note: {n}");
        }
        return md.ToString();
    }

    static string Day(string date) =>
        DateTime.TryParse(date, CultureInfo.InvariantCulture, DateTimeStyles.AdjustToUniversal, out var d) ? d.ToString("yyyy-MM-dd") : date;

    static string Csv(params string[] cells) =>
        string.Join(",", cells.Select(c => c.IndexOfAny([',', '"', '\n', '\r']) >= 0 ? "\"" + c.Replace("\"", "\"\"") + "\"" : c));

    public static string FactsCsv(Bundle b)
    {
        var csv = new StringBuilder();
        csv.AppendLine(Csv("date", "subject", "relation", "object", "quote", "source_number", "source_title", "source_url", "status", "note"));
        foreach (var f in b.Facts)
        {
            var a = b.Sources.FirstOrDefault(x => x.Id == f.Source);
            csv.AppendLine(Csv(f.Date, f.SubjectName, Facts.Phrase(f.Relation), f.Target, f.Quote, b.Number(f.Source).ToString(), a?.Title ?? "", a?.Url ?? "", Trust(f), b.Notes.GetValueOrDefault(("fact", f.Id), "")));
        }
        return csv.ToString();
    }

    public static string TimelineCsv(Bundle b)
    {
        var csv = new StringBuilder();
        csv.AppendLine(Csv("date", "event", "quote", "source_number", "source_url", "status"));
        foreach (var f in b.Facts.Where(f => f.Date.Length > 0))
            csv.AppendLine(Csv(f.Date, f.Sentence, f.Quote, b.Number(f.Source).ToString(), b.Sources.FirstOrDefault(x => x.Id == f.Source)?.Url ?? "", Trust(f)));
        return csv.ToString();
    }

    public static string Json(Desk desk, Bundle b) =>
        JsonSerializer.Serialize(
            new
            {
                title = b.Title,
                exported = DateTime.UtcNow.ToString("O"),
                parties = b.Parties.Select(p => new { id = p.Id, name = p.Name, kind = p.Kind, names = desk.Aliases(p.Id) }),
                facts = b.Facts.Select(f => new
                {
                    id = f.Id,
                    subject = f.SubjectName,
                    subject_id = f.Subject,
                    relation = f.Relation,
                    @object = f.Target,
                    object_id = f.Object,
                    date = f.Date,
                    quote = f.Quote,
                    source = b.Number(f.Source),
                    status = f.Status,
                    note = b.Notes.GetValueOrDefault(("fact", f.Id), ""),
                }),
                links = b.Links.Select(l => new { kind = l.Kind, title = l.Title, facts = l.Facts, status = l.Status }),
                sources = b.Sources.Select((a, i) => new { number = i + 1, title = a.Title, url = a.Url, date = a.Date, kind = SourceKinds.Of(a) }),
            },
            new JsonSerializerOptions { WriteIndented = true }
        );

    public static string GraphMl(Bundle b)
    {
        XNamespace g = "http://graphml.graphdrawing.org/xmlns";
        var nodes = b.Facts.SelectMany(f => new[] { (f.Subject, f.SubjectName, f.SubjectKind), (f.Object, f.ObjectName, f.ObjectKind) })
            .Where(n => n.Item1 > 0).DistinctBy(n => n.Item1);
        var graph = new XElement(g + "graph", new XAttribute("edgedefault", "directed"));
        foreach (var (id, name, kind) in nodes)
            graph.Add(new XElement(g + "node", new XAttribute("id", "p" + id), new XElement(g + "data", new XAttribute("key", "label"), name), new XElement(g + "data", new XAttribute("key", "kind"), kind)));
        foreach (var f in b.Facts.Where(f => f.Object > 0))
            graph.Add(new XElement(g + "edge", new XAttribute("source", "p" + f.Subject), new XAttribute("target", "p" + f.Object),
                new XElement(g + "data", new XAttribute("key", "relation"), Facts.Phrase(f.Relation)),
                new XElement(g + "data", new XAttribute("key", "date"), f.Date),
                new XElement(g + "data", new XAttribute("key", "quote"), f.Quote),
                new XElement(g + "data", new XAttribute("key", "source"), b.Number(f.Source))));
        var root = new XElement(g + "graphml",
            new XElement(g + "key", new XAttribute("id", "label"), new XAttribute("for", "node"), new XAttribute("attr.name", "label"), new XAttribute("attr.type", "string")),
            new XElement(g + "key", new XAttribute("id", "kind"), new XAttribute("for", "node"), new XAttribute("attr.name", "kind"), new XAttribute("attr.type", "string")),
            new XElement(g + "key", new XAttribute("id", "relation"), new XAttribute("for", "edge"), new XAttribute("attr.name", "relation"), new XAttribute("attr.type", "string")),
            new XElement(g + "key", new XAttribute("id", "date"), new XAttribute("for", "edge"), new XAttribute("attr.name", "date"), new XAttribute("attr.type", "string")),
            new XElement(g + "key", new XAttribute("id", "quote"), new XAttribute("for", "edge"), new XAttribute("attr.name", "quote"), new XAttribute("attr.type", "string")),
            new XElement(g + "key", new XAttribute("id", "source"), new XAttribute("for", "edge"), new XAttribute("attr.name", "source"), new XAttribute("attr.type", "int")),
            graph);
        return new XDocument(new XDeclaration("1.0", "utf-8", null), root).ToString();
    }

    /// <summary>Writes one format to a file. An evidence pack is a zip of all of them plus the sources.</summary>
    public static void Write(Desk desk, Bundle b, string format, string path, ExportOptions o)
    {
        if (format != "pack")
        {
            File.WriteAllText(path, format switch
            {
                "dossier" => Dossier(desk, b),
                "facts" => FactsCsv(b),
                "timeline" => TimelineCsv(b),
                "citations" => Citations(desk, b),
                "json" => Json(desk, b),
                "graph" => GraphMl(b),
                _ => throw new ArgumentException("Unknown format."),
            }, new UTF8Encoding(true));
            return;
        }
        var temp = path + ".partial";
        using (var zip = ZipFile.Open(temp, ZipArchiveMode.Create))
        {
            var sums = new StringBuilder();
            void Add(string name, byte[] bytes)
            {
                var entry = zip.CreateEntry(name, CompressionLevel.Optimal);
                using (var s = entry.Open())
                    s.Write(bytes);
                sums.AppendLine($"{Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant()}  {name}");
            }
            byte[] U(string text) => new UTF8Encoding(true).GetBytes(text);
            Add("dossier.md", U(Dossier(desk, b)));
            Add("facts.csv", U(FactsCsv(b)));
            Add("timeline.csv", U(TimelineCsv(b)));
            Add("citations.md", U(Citations(desk, b)));
            Add("data.json", U(Json(desk, b)));
            Add("network.graphml", U(GraphMl(b)));
            if (o.SourceText)
                for (int i = 0; i < b.Sources.Count; i++)
                {
                    var a = b.Sources[i];
                    var stem = $"sources/{i + 1:000}-{Slug(a.Title)}";
                    Add(stem + ".txt", U($"{a.Title}\n{a.Url}\nDated: {a.Date}\n\n{a.Body}"));
                    foreach (var copy in desk.Snapshots(a.Id).Take(1))
                        if (File.Exists(copy.File))
                            Add($"{stem}-as-cited{Path.GetExtension(copy.File)}", File.ReadAllBytes(copy.File));
                }
            Add("README.txt", U($"{b.Title}\nExported {DateTime.Now:d MMMM yyyy HH:mm} by Red String News.\n\ndossier.md — the readable file, with numbered sources.\nfacts.csv, timeline.csv — the same facts as spreadsheets.\ndata.json, network.graphml — for other tools.\nsources/ — the text of each numbered source, and the copy kept when it was cited.\nchecksums.sha256 — SHA-256 of every file here. Check with: certutil -hashfile <file> SHA256 (Windows), shasum -a 256 <file> (macOS) or sha256sum <file> (Linux)\n"));
            var check = zip.CreateEntry("checksums.sha256");
            using (var s = new StreamWriter(check.Open()))
                s.Write(sums.ToString());
        }
        File.Move(temp, path, true);
    }

    static string Slug(string title)
    {
        var s = Regex.Replace(title.ToLowerInvariant(), @"[^\p{L}\p{Nd}]+", "-").Trim('-');
        return s.Length > 48 ? s[..48].TrimEnd('-') : s.Length == 0 ? "source" : s;
    }
}
