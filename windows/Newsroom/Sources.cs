using System.Globalization;
using System.Net;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using System.Xml;
using System.Xml.Linq;

namespace Newsroom;

public enum PasteKind
{
    Opml,
    Many,
    Url,
    Name,
}

public sealed record Paste(PasteKind Kind, string[] Values);

public sealed record Found(string Url, string Title);

public sealed record PageFacts(
    string Title,
    string Site,
    string Published,
    string Body,
    int Words,
    bool IsArticle,
    string Language,
    List<Found> Watch
);

public sealed record FeedFacts(
    string Title,
    string Site,
    string Language,
    List<Article> Items,
    DateTime? Newest,
    DateTime? Oldest,
    int Dated,
    double PerDay,
    bool Stale
);

public sealed record Copying(double Share, int Considered, string Of);

/// <summary>A source to propose that is not an outlet: a records feed or a search (sources.md 3.5).</summary>
public sealed record Plan(string Url, string Kind, string Name, string Why, string Scope, bool Needs = false);

/// <summary>One proposed row of the add box or the first-run proposal (sources.md 4.1).</summary>
public sealed class Candidate
{
    public string Url = "";
    public string Kind = "feed";
    public string Name = "";
    public string Detail = "";
    public string Metric = "";
    public string Tone = "plain";
    public string State = "checking";
    public bool Checked;
    public string Why = "";
    public Dictionary<string, string> Meta = [];
    public Research.Page? Page;
    public List<string> Titles = [];
    public Copying? Copy;
    public double PerDay;
    public Area? Place;
    public int Order;

    /// <summary>Takes what a check found, keeping this row's place in the list.</summary>
    public void Take(Candidate c)
    {
        (Url, Kind, Name, Detail, Metric, Tone, State, Checked, Why) = (c.Url, c.Kind, c.Name, c.Detail, c.Metric, c.Tone, c.State, c.Checked, c.Why);
        (Meta, Page, Titles, Copy, PerDay, Place) = (c.Meta, c.Page, c.Titles, c.Copy, c.PerDay, c.Place);
    }
}

/// <summary>
/// Finding, checking and following sources: what a paste is, which feeds a site has, whether a
/// feed is alive and original, and which outlets, records and searches fit a beat.
/// </summary>
public static class Sources
{
    // ---- 2.1 What was pasted ---------------------------------------------------------------

    static readonly Regex Scheme = new(@"^https?://\S+$", RegexOptions.IgnoreCase);
    static readonly Regex Bare = new(@"^(?:[\p{L}\p{N}-]+\.)+\p{L}{2,}(?::\d+)?(?:[/?#]\S*)?$");

    public static string? Address(string token) =>
        Scheme.IsMatch(token) ? token
        : Bare.IsMatch(token) ? "https://" + token
        : null;

    public static Paste Classify(string text)
    {
        var t = text.Trim();
        if (t.Length == 0)
            throw new ArgumentException("Paste a site, a feed, an article, a document or a name.");
        if (t.StartsWith('<') && t.Contains("<opml", StringComparison.OrdinalIgnoreCase))
            return new(PasteKind.Opml, [t]);
        var tokens = Regex.Split(t, @"[\s,]+").Where(s => s.Length > 0).ToArray();
        if (tokens.Length >= 2 && tokens.All(s => Address(s) != null))
            return new(PasteKind.Many, tokens.Select(s => Address(s)!).Distinct().Take(500).ToArray());
        if (tokens.Length == 1 && Address(tokens[0]) is { } one)
            return new(PasteKind.Url, [one]);
        var name = Regex.Replace(t, @"\s+", " ");
        return new(PasteKind.Name, [name[..Math.Min(name.Length, 120)]]);
    }

    // ---- 2.2 Feeds a page links to ---------------------------------------------------------

    static readonly Regex Attribute = new(
        @"\b([\w:-]+)\s*=\s*(?:""([^""]*)""|'([^']*)'|([^\s""'>]+))",
        RegexOptions.IgnoreCase
    );

    static Dictionary<string, string> Attributes(string tag)
    {
        var a = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (Match m in Attribute.Matches(tag))
        {
            var value = m.Groups[2].Success ? m.Groups[2].Value
                : m.Groups[3].Success ? m.Groups[3].Value
                : m.Groups[4].Value;
            a.TryAdd(m.Groups[1].Value, WebUtility.HtmlDecode(value));
        }
        return a;
    }

    static readonly string[] FeedTypes =
    [
        "application/rss+xml",
        "application/atom+xml",
        "application/rdf+xml",
        "application/xml",
        "text/xml",
    ];
    static readonly Regex FeedPath = new(
        @"(^|/)(feed|rss|atom)(/|\.xml|\.rss|$)|\.rss$|/(rss|feed|atom)\.xml$|[?&]feed=(rss2?|atom)"
    );
    static readonly Regex NotAFeed = new("comments|/wp-json/|oembed", RegexOptions.IgnoreCase);

    static string HostOf(Uri u) => u.Host.StartsWith("www.", StringComparison.OrdinalIgnoreCase) ? u.Host[4..] : u.Host;

    public static List<Found> FeedLinks(string html, string pageUrl)
    {
        var page = new Uri(pageUrl);
        var found = new List<Found>();
        void Add(string href, string title)
        {
            if (href.Trim().Length == 0 || !Uri.TryCreate(page, href.Trim(), out var u))
                return;
            if (u.Scheme is not ("http" or "https") || NotAFeed.IsMatch(u.AbsoluteUri))
                return;
            if (found.Any(f => f.Url == u.AbsoluteUri))
                return;
            found.Add(new(u.AbsoluteUri, title));
        }
        foreach (Match m in Regex.Matches(html, @"<link\b[^>]*>", RegexOptions.IgnoreCase))
        {
            var a = Attributes(m.Value);
            var rel = a.GetValueOrDefault("rel", "").ToLowerInvariant().Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries);
            var type = a.GetValueOrDefault("type", "").Trim().ToLowerInvariant();
            if (rel.Contains("alternate") && FeedTypes.Contains(type) && a.GetValueOrDefault("href", "").Trim().Length > 0)
                Add(a["href"], a.GetValueOrDefault("title", "").Trim());
        }
        var host = HostOf(page);
        foreach (Match m in Regex.Matches(html, @"<a\b[^>]*>", RegexOptions.IgnoreCase))
        {
            var a = Attributes(m.Value);
            if (!a.TryGetValue("href", out var href) || !Uri.TryCreate(page, href.Trim(), out var u))
                continue;
            if (u.Scheme is not ("http" or "https"))
                continue;
            var h = HostOf(u);
            var sameSite =
                h.Equals(host, StringComparison.OrdinalIgnoreCase)
                || h.Equals("feeds." + host, StringComparison.OrdinalIgnoreCase)
                || h.Equals("rss." + host, StringComparison.OrdinalIgnoreCase);
            if (sameSite && FeedPath.IsMatch((u.AbsolutePath + u.Query).ToLowerInvariant()))
                Add(href, "");
        }
        return found.Take(12).ToList();
    }

    // ---- 2.3 Where feeds usually are -------------------------------------------------------

    public static List<string> Guesses(string url)
    {
        var u = new Uri(url);
        var root = u.GetLeftPart(UriPartial.Authority);
        return
        [
            .. new[] { "/feed", "/rss", "/feed.xml", "/rss.xml", "/atom.xml", "/index.xml", "/feeds/posts/default", "/?feed=rss2" }.Select(p => root + p),
        ];
    }

    // ---- 2.4 / 2.5 What a page is ---------------------------------------------------------

    public static string Meta(string html, params string[] names)
    {
        foreach (var name in names)
        {
            var m = Regex.Match(
                html,
                $@"<meta[^>]+(?:property|name|itemprop)=[""']{Regex.Escape(name)}[""'][^>]*>",
                RegexOptions.IgnoreCase
            );
            var content = Regex.Match(m.Value, @"content=[""']([^""']*)[""']", RegexOptions.IgnoreCase);
            if (content.Success && content.Groups[1].Value.Trim().Length > 0)
                return WebUtility.HtmlDecode(content.Groups[1].Value.Trim());
        }
        return "";
    }

    public const string DefaultWatch =
        "agendas?|minutes|meetings?|press|news ?releases?|notices?|bids?|procurement|tenders?|solicitations?|public notices?|council|board";

    public static Regex WatchWords(IEnumerable<Topic> topics) =>
        new(@"\b(" + string.Join("|", topics.Select(t => t.Watch).Prepend(DefaultWatch)) + @")\b");

    public static PageFacts Facts(string html, string url)
    {
        var u = new Uri(url);
        var title = Meta(html, "og:title", "twitter:title");
        if (title.Length == 0)
            title = Wire.Plain(Regex.Match(html, @"<title[^>]*>(.*?)</title>", RegexOptions.Singleline | RegexOptions.IgnoreCase).Groups[1].Value);
        var site = Meta(html, "og:site_name", "application-name");
        if (site.Length == 0)
            site = HostOf(u);
        var published = Meta(html, "article:published_time", "datePublished", "date", "dc.date", "pubdate");
        published = DateTimeOffset.TryParse(published, out var d) ? d.UtcDateTime.ToString("O") : "";
        var body = Wire.Readable(html);
        var words = Regex.Matches(body, @"\S+").Count;
        var article =
            Meta(html, "og:type").Equals("article", StringComparison.OrdinalIgnoreCase)
            || published.Length > 0
            || Regex.IsMatch(html, @"""@type""\s*:\s*""(NewsArticle|Article|ReportageNewsArticle|AnalysisNewsArticle|BlogPosting)""")
            || (body.Length >= 1500 && html.Contains("<article", StringComparison.OrdinalIgnoreCase));
        var lang = Regex.Match(html, @"<html\b[^>]*\blang\s*=\s*[""']?([A-Za-z]{2,3})", RegexOptions.IgnoreCase);
        return new(
            title,
            site,
            published,
            body,
            words,
            article,
            lang.Success ? lang.Groups[1].Value.ToLowerInvariant() : "",
            WatchLinks(html, url, WatchWords([]))
        );
    }

    public static List<Found> WatchLinks(string html, string url, Regex words)
    {
        var page = new Uri(url);
        var host = HostOf(page);
        var found = new List<Found>();
        foreach (
            Match m in Regex.Matches(
                html,
                @"<a\b[^>]*?href\s*=\s*[""']([^""']+)[""'][^>]*>(.*?)</a>",
                RegexOptions.IgnoreCase | RegexOptions.Singleline
            )
        )
        {
            if (!Uri.TryCreate(page, WebUtility.HtmlDecode(m.Groups[1].Value).Trim(), out var u) || u.Scheme is not ("http" or "https"))
                continue;
            u = new UriBuilder(u) { Fragment = "" }.Uri;
            if (!HostOf(u).Equals(host, StringComparison.OrdinalIgnoreCase) || u.AbsoluteUri == new UriBuilder(page) { Fragment = "" }.Uri.AbsoluteUri)
                continue;
            var text = Wire.Plain(m.Groups[2].Value);
            if (!words.IsMatch((text + " " + u.AbsolutePath).ToLowerInvariant()))
                continue;
            // A story, not a page that changes: a dated path or a long slug.
            var last = u.AbsolutePath.TrimEnd('/').Split('/')[^1];
            if (Regex.IsMatch(u.AbsolutePath, @"/(19|20)\d{2}/\d{1,2}/") || last.Count(ch => ch == '-') >= 4)
                continue;
            if (found.Any(f => f.Url == u.AbsoluteUri))
                continue;
            found.Add(new(u.AbsoluteUri, text.Length == 0 ? u.AbsolutePath : Short(text, 60)));
            if (found.Count == 6)
                break;
        }
        return found;
    }

    public static string Short(string s, int n) => s.Length <= n ? s : s[..n].TrimEnd() + "…";

    // ---- 2.6 What a feed is ----------------------------------------------------------------

    static XDocument Xml(string xml)
    {
        using var reader = XmlReader.Create(
            new StringReader(xml),
            new()
            {
                DtdProcessing = DtdProcessing.Ignore,
                XmlResolver = null,
                MaxCharactersInDocument = 3_000_000,
            }
        );
        return XDocument.Load(reader);
    }

    public static FeedFacts Describe(string xml, string feedUrl, DateTime now)
    {
        var items = Wire.Parse(xml, feedUrl);
        var doc = Xml(xml);
        var root = doc.Root!;
        XElement? Child(XElement? e, string name) => e?.Elements().FirstOrDefault(x => x.Name.LocalName == name);
        var channel = Child(root, "channel");
        var head = channel ?? root;
        var title = Wire.Plain(Child(head, "title")?.Value ?? "");
        var site = "";
        if (channel != null)
            site = Child(channel, "link")?.Value.Trim() ?? "";
        else
            site =
                (string?)root.Elements()
                    .FirstOrDefault(e => e.Name.LocalName == "link" && (string?)e.Attribute("rel") is null or "alternate")
                    ?.Attribute("href")
                ?? "";
        if (site.Length > 0)
            site = Uri.TryCreate(new Uri(feedUrl), site, out var s) ? s.AbsoluteUri : "";
        var language = Child(channel, "language")?.Value.Trim() ?? "";
        if (language.Length == 0)
            language = (string?)root.Attribute(XNamespace.Xml + "lang") ?? "";
        language = language.Length >= 2 ? language[..2].ToLowerInvariant() : "";
        var dates = new List<DateTime>();
        foreach (var item in root.Descendants().Where(x => x.Name.LocalName is "item" or "entry").Take(60))
        {
            var raw = new[] { "pubDate", "published", "updated", "date" }
                .Select(k => item.Elements().FirstOrDefault(e => e.Name.LocalName == k)?.Value)
                .FirstOrDefault(x => !string.IsNullOrWhiteSpace(x));
            if (raw != null && DateTimeOffset.TryParse(raw, out var d))
                dates.Add(d.UtcDateTime);
        }
        DateTime? newest = dates.Count > 0 ? dates.Max() : null;
        DateTime? oldest = dates.Count > 0 ? dates.Min() : null;
        var perDay = dates.Count >= 2 ? dates.Count / Math.Max(1, (newest!.Value - oldest!.Value).TotalDays) : 0;
        return new(title, site, language, items, newest, oldest, dates.Count, perDay, newest != null && newest < now.AddDays(-30));
    }

    public static string Cadence(double perDay) =>
        perDay >= 1 ? $"~{Math.Round(perDay, MidpointRounding.ToEven)} a day"
        : perDay >= 1.0 / 7 ? $"~{Math.Round(perDay * 7, MidpointRounding.ToEven)} a week"
        : perDay > 0 ? "now and then"
        : "";

    // ---- 2.7 Copies ------------------------------------------------------------------------

    public static Copying Copies(IEnumerable<string> titles, IReadOnlyList<(string Title, string Label)> others)
    {
        var them = others
            .Select(o => (Terms: Index.Terms(o.Title), o.Label))
            .Where(o => o.Terms.Count >= 3)
            .ToList();
        int considered = 0,
            copies = 0;
        var votes = new List<(string Label, int Count)>();
        foreach (var t in titles)
        {
            var mine = Index.Terms(t);
            if (mine.Count < 3)
                continue;
            considered++;
            foreach (var o in them)
            {
                var shared = mine.Count(o.Terms.Contains);
                var union = mine.Count + o.Terms.Count - shared;
                if ((double)shared / union >= 0.6)
                {
                    copies++;
                    var i = votes.FindIndex(v => v.Label == o.Label);
                    if (i < 0)
                        votes.Add((o.Label, 1));
                    else
                        votes[i] = (o.Label, votes[i].Count + 1);
                    break;
                }
            }
        }
        var top = "";
        int best = 0;
        foreach (var (label, count) in votes)
            if (count > best)
                (top, best) = (label, count);
        return new(considered == 0 ? 0 : (double)copies / considered, considered, top);
    }

    // ---- 2.8 Watching a page ---------------------------------------------------------------

    public static List<string> Changed(string old, string now)
    {
        var before = old.Split('\n').Select(l => l.Trim()).ToHashSet(StringComparer.Ordinal);
        return now.Split('\n')
            .Select(l => l.Trim())
            .Where(l => l.Length > 0 && !before.Contains(l))
            .Distinct(StringComparer.Ordinal)
            .ToList();
    }

    // ---- 2.9 OPML ------------------------------------------------------------------------

    public static List<Found> Opml(string xml)
    {
        XDocument doc;
        try
        {
            doc = Xml(xml);
        }
        catch (XmlException)
        {
            throw new InvalidDataException("That file lists no feeds.");
        }
        var found = new List<Found>();
        foreach (var o in doc.Descendants().Where(e => e.Name.LocalName == "outline"))
        {
            var url = (string?)o.Attribute("xmlUrl");
            if (url == null || !Uri.TryCreate(url.Trim(), UriKind.Absolute, out var u) || u.Scheme is not ("http" or "https"))
                continue;
            if (found.Any(f => f.Url == u.AbsoluteUri))
                continue;
            var title = ((string?)o.Attribute("title") ?? (string?)o.Attribute("text") ?? "").Trim();
            found.Add(new(u.AbsoluteUri, title));
            if (found.Count == 500)
                break;
        }
        if (found.Count == 0)
            throw new InvalidDataException("That file lists no feeds.");
        return found;
    }

    // ---- 2.10 Mix --------------------------------------------------------------------------

    public static readonly string[] Parts = ["local", "regional", "national", "wire", "records", "watch"];

    public static string Part(Feed f) =>
        f.Meta.GetValueOrDefault("scope", "") switch
        {
            "" => "national",
            "search" => "records",
            "doc" => "watch",
            var s when Parts.Contains(s) => s,
            _ => "national",
        };

    public static List<(string Part, int Count)> Mix(IEnumerable<Feed> feeds)
    {
        var enabled = feeds.Where(f => f.Enabled).ToList();
        return Parts.Select(p => (p, enabled.Count(f => Part(f) == p))).ToList();
    }

    public static List<(string Part, int Count)> Mix(IEnumerable<Candidate> rows) =>
        Parts.Select(p => (p, rows.Count(r => r.Checked && PartOf(r.Meta.GetValueOrDefault("scope", ""), r.Kind) == p))).ToList();

    static string PartOf(string scope, string kind) =>
        scope switch
        {
            "" => kind switch
            {
                "records" or "search" => "records",
                "watch" or "doc" => "watch",
                _ => "national",
            },
            "search" => "records",
            "doc" => "watch",
            var s when Parts.Contains(s) => s,
            _ => "national",
        };

    public static string Legend(string part, int n) =>
        part switch
        {
            "national" => $"{n} national and world",
            "records" => $"{n} records and searches",
            "watch" => $"{n} watches and documents",
            _ => $"{n} {part}",
        };

    public static string Thin(IEnumerable<(string Part, int Count)> mix)
    {
        var m = mix.ToDictionary(x => x.Part, x => x.Count);
        foreach (var p in new[] { "local", "records", "regional", "watch" })
            if (m.GetValueOrDefault(p) == 0)
                return p;
        return "";
    }

    // ---- 3.5 / 3.6 Plans -------------------------------------------------------------------

    static string E(string s) => Uri.EscapeDataString(s.Trim());

    public static string Gdelt(string q) =>
        "https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=rss&maxrecords=50&sort=datedesc&timespan=1w&query=" + E(q);

    static string Words(string slug) =>
        string.Join(" ", slug.Split('-').Select(w => w.Length == 0 ? w : char.ToUpperInvariant(w[0]) + w[1..]));

    public static List<Plan> Plans(IReadOnlyList<Area> places, IReadOnlyList<Topic> topics)
    {
        var plans = new List<Plan>();
        var terms = topics.SelectMany(t => t.Terms).Distinct().Take(6).ToList();
        foreach (var p in places)
        {
            var q = $"\"{p.Name}\"" + (terms.Count > 0 ? " (" + string.Join(" OR ", terms) + ")" : "");
            plans.Add(new(Gdelt(q), "search", $"News mentioning {p.Name}", "worldwide news search", "search"));
        }
        var us = places.Any(p => p.Country == "US");
        if (us)
            foreach (var slug in topics.SelectMany(t => t.Federal).Distinct().Take(6))
                plans.Add(
                    new(
                        $"https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bagencies%5D%5B%5D={slug}",
                        "records",
                        $"Federal Register: {Words(slug)}",
                        "federal rules and notices",
                        "records"
                    )
                );
        if (us && topics.Any(t => t.Courts))
            foreach (var p in places.Where(p => !p.IsCountry))
                plans.Add(
                    new(
                        "https://www.courtlistener.com/feed/search/?type=o&q=" + E("\"" + p.Name + "\""),
                        "records",
                        $"Court opinions mentioning {p.Name}",
                        "court opinions",
                        "records"
                    )
                );
        if (places.Any(p => p.Country == "GB"))
            foreach (var t in topics.Where(t => t.Govuk.Length > 0))
                plans.Add(
                    new(
                        "https://www.gov.uk/search/news-and-communications.atom?keywords=" + E(t.Govuk),
                        "records",
                        $"GOV.UK: {t.Label}",
                        "government announcements",
                        "records"
                    )
                );
        return plans.DistinctBy(p => p.Url).ToList();
    }

    public static string Quoted(string name) => name.Contains(' ') && !name.Contains('"') ? $"\"{name}\"" : name;

    public static List<Plan> NamePlans(string name, string cik, string secContact)
    {
        var q = Quoted(name);
        var plans = new List<Plan>
        {
            new(Gdelt(q), "search", $"News mentioning {name}", "worldwide news search", "search"),
            new(
                "https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bterm%5D=" + E(q),
                "records",
                $"Federal Register mentions of {name}",
                "federal rules and notices",
                "records"
            ),
            new(
                "https://www.courtlistener.com/feed/search/?type=o&q=" + E(q),
                "records",
                $"Court opinions mentioning {name}",
                "court opinions",
                "records"
            ),
        };
        if (cik.Length > 0)
            plans.Add(
                secContact.Trim().Length > 0
                    ? new(
                        $"https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK={cik}&type=&dateb=&owner=include&count=40&output=atom",
                        "records",
                        $"SEC filings by {name}",
                        "company filings",
                        "records"
                    )
                    : new(
                        $"https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK={cik}&type=&dateb=&owner=include&count=40&output=atom",
                        "records",
                        $"SEC filings by {name}",
                        "Add an SEC contact in Settings to follow filings",
                        "records",
                        true
                    )
            );
        return plans;
    }

    // ---- Words shown in rows ---------------------------------------------------------------

    static readonly Dictionary<string, string> LanguageNames = new()
    {
        ["en"] = "English",
        ["es"] = "Spanish",
        ["fr"] = "French",
        ["de"] = "German",
        ["pt"] = "Portuguese",
        ["it"] = "Italian",
        ["nl"] = "Dutch",
        ["ar"] = "Arabic",
        ["zh"] = "Chinese",
        ["ru"] = "Russian",
        ["ja"] = "Japanese",
        ["uk"] = "Ukrainian",
        ["pl"] = "Polish",
        ["tr"] = "Turkish",
    };

    public static string Language(string code) => LanguageNames.GetValueOrDefault(code, code);

    public static string Ago(DateTime then, DateTime now)
    {
        var span = now - then;
        return span.TotalMinutes < 1 ? "just now"
            : span.TotalHours < 1 ? $"{(int)span.TotalMinutes}m ago"
            : span.TotalDays < 1 ? $"{(int)span.TotalHours}h ago"
            : span.TotalDays < 30 ? $"{(int)span.TotalDays}d ago"
            : then.ToString("d MMM yyyy", CultureInfo.InvariantCulture);
    }

    public static string Join(params string[] parts) => string.Join(" · ", parts.Where(p => p.Length > 0));

    // ---- Meta JSON (1.2) -------------------------------------------------------------------

    public static readonly string[] MetaKeys = ["scope", "place", "country", "language", "owner", "site", "why", "atlas"];

    public static string WriteMeta(IReadOnlyDictionary<string, string> meta)
    {
        var o = new JsonObject();
        foreach (var k in MetaKeys)
            if (meta.TryGetValue(k, out var v) && v.Length > 0)
                o[k] = v;
        return o.ToJsonString(new JsonSerializerOptions { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping });
    }

    public static Dictionary<string, string> ReadMeta(string json)
    {
        var meta = new Dictionary<string, string>();
        try
        {
            if (JsonNode.Parse(json) is JsonObject o)
                foreach (var (k, v) in o)
                    if (v is JsonValue value && value.TryGetValue<string>(out var s))
                        meta[k] = s;
        }
        catch (JsonException) { }
        return meta;
    }

    // ---- 4 Looking things up ---------------------------------------------------------------

    /// <summary>What one fetch gave back: final address, media type and text.</summary>
    public sealed record Fetched(Uri Url, string Media, string Text, bool Pdf);

    static readonly SemaphoreSlim six = new(6, 6);

    /// <summary>
    /// One discovery fetch: at most 6 at once, each given up after 12 seconds, or 90 for GDELT,
    /// which answers slowly and one request at a time (4.2).
    /// </summary>
    static async Task<T> Limited<T>(Func<CancellationToken, Task<T>> work, CancellationToken ct, int seconds = 12)
    {
        await six.WaitAsync(ct);
        try
        {
            using var patience = CancellationTokenSource.CreateLinkedTokenSource(ct);
            patience.CancelAfter(TimeSpan.FromSeconds(seconds));
            return await work(patience.Token);
        }
        finally
        {
            six.Release();
        }
    }

    /// <summary>Seconds a discovery fetch of this address may take (4.2).</summary>
    public static int Patience(string url) =>
        Uri.TryCreate(url, UriKind.Absolute, out var u) && u.Host.Equals("api.gdeltproject.org", StringComparison.OrdinalIgnoreCase) ? 90 : 12;

    static bool IsFeedText(string text) =>
        Regex.IsMatch(text.TrimStart().Length > 600 ? text.TrimStart()[..600] : text.TrimStart(), @"<(rss|feed|rdf:RDF)\b", RegexOptions.IgnoreCase);

    /// <summary>4.2: fetch and judge one feed. Fills the candidate and returns it.</summary>
    public static async Task<Candidate> CheckFeed(
        Candidate c,
        IReadOnlyList<(string Title, string Label)> others,
        CancellationToken ct
    )
    {
        try
        {
            var got = await Limited(t => Research.Fetch(c.Url, t), ct, Patience(c.Url));
            var facts = Describe(got.Text, c.Url, DateTime.UtcNow);
            Judge(c, facts, others);
        }
        catch (Exception e) when (!ct.IsCancellationRequested && e is HttpRequestException or TaskCanceledException or IOException)
        {
            Leave(c, "didn't answer");
        }
        catch (Exception e) when (!ct.IsCancellationRequested && e is XmlException or InvalidDataException or ArgumentException or UriFormatException)
        {
            Leave(c, "not a feed");
        }
        return c;
    }

    static void Leave(Candidate c, string why)
    {
        c.State = "left";
        c.Checked = false;
        c.Detail = why;
        c.Metric = "";
    }

    /// <summary>The verdict on a described feed (4.2), shared by every caller.</summary>
    public static void Judge(Candidate c, FeedFacts facts, IReadOnlyList<(string Title, string Label)> others)
    {
        if (c.Name.Length == 0)
            c.Name = facts.Title.Length > 0 ? facts.Title : new Uri(c.Url).Host;
        c.Titles = facts.Items.Select(i => i.Title).ToList();
        c.PerDay = facts.PerDay;
        if (facts.Language.Length > 0 && !c.Meta.ContainsKey("language"))
            c.Meta["language"] = facts.Language;
        if (facts.Items.Count == 0)
        {
            Leave(c, "no stories in it");
            return;
        }
        if (facts.Stale)
        {
            Leave(c, "last story " + Ago(facts.Newest!.Value, DateTime.UtcNow));
            return;
        }
        c.State = "proposed";
        c.Detail = Join(c.Detail, Cadence(facts.PerDay), Language(c.Meta.GetValueOrDefault("language", "")));
        c.Metric = facts.Newest is { } n ? "newest " + Ago(n, DateTime.UtcNow) : "";
        c.Tone = "plain";
        c.Copy = Copies(c.Titles, others);
        if (c.Copy.Share >= 0.5 && c.Copy.Considered >= 5)
        {
            c.Metric = $"{Math.Round(c.Copy.Share * 100, MidpointRounding.ToEven)}% copies of {c.Copy.Of}";
            c.Tone = "warn";
        }
    }

    /// <summary>
    /// 4.3: a site's feeds. Returns the candidates found, best first and checked; or one page
    /// watch when the site has no feed.
    /// </summary>
    public static async Task<List<Candidate>> Discover(
        string siteUrl,
        IReadOnlyList<(string Title, string Label)> others,
        bool watchIfNone,
        Action<string> progress,
        CancellationToken ct,
        string knownFeed = ""
    )
    {
        // The atlas often knows an outlet's feed already (Wikidata P1019): when it is alive, that is it.
        if (knownFeed.Length > 0)
        {
            var known = await CheckFeed(new Candidate { Url = knownFeed, Meta = new() { ["site"] = siteUrl } }, others, ct);
            if (known.State == "proposed")
            {
                known.Checked = true;
                return [known];
            }
        }
        var found = new List<Found>();
        Fetched? page = null;
        string pageTitle = "";
        bool answered = true;
        bool silent = false;
        try
        {
            page = await Limited(t => Research.Fetch(siteUrl, t), ct);
            if (IsFeedText(page.Text))
                found.Add(new(siteUrl, ""));
            else if (!page.Pdf)
            {
                found.AddRange(FeedLinks(page.Text, page.Url.AbsoluteUri));
                pageTitle = Facts(page.Text, page.Url.AbsoluteUri).Title;
                if (found.Count == 0 && page.Url.AbsolutePath != "/")
                {
                    var root = page.Url.GetLeftPart(UriPartial.Authority) + "/";
                    var home = await Limited(t => Research.Fetch(root, t), ct);
                    found.AddRange(FeedLinks(home.Text, home.Url.AbsoluteUri));
                }
            }
        }
        catch (Exception e) when (!ct.IsCancellationRequested && e is HttpRequestException or TaskCanceledException or IOException or InvalidDataException)
        {
            // Many news sites turn programs away from their front page but still serve their
            // feeds to feed readers: the usual feed addresses are tried all the same, unless the
            // site gave no answer at all (a timeout or no connection), when they would only wait too.
            answered = page != null;
            silent = page == null && (e is TaskCanceledException || (e is HttpRequestException h && h.StatusCode == null));
        }
        if (found.Count == 0 && !silent)
        {
            progress($"Looking for a feed on {new Uri(siteUrl).Host}…");
            // The usual addresses four at a time; the first in order that is a feed wins.
            foreach (var wave in Guesses(siteUrl).Chunk(4))
            {
                var tries = wave.Select(async guess =>
                    {
                        try
                        {
                            var g = await Limited(t => Research.Fetch(guess, t), ct);
                            return IsFeedText(g.Text) ? guess : null;
                        }
                        catch (Exception e) when (!ct.IsCancellationRequested && e is HttpRequestException or TaskCanceledException or IOException or XmlException or InvalidDataException)
                        {
                            return null;
                        }
                    })
                    .ToList();
                if ((await Task.WhenAll(tries)).FirstOrDefault(g => g != null) is { } hit)
                {
                    found.Add(new(hit, ""));
                    break;
                }
            }
        }
        if (found.Count == 0)
        {
            if (!watchIfNone || !answered)
            {
                var none = new Candidate { Url = siteUrl, Kind = "feed", Name = new Uri(siteUrl).Host };
                Leave(none, answered ? "no feed found" : "didn't answer");
                return [none];
            }
            return
            [
                new Candidate
                {
                    Url = page?.Url.AbsoluteUri ?? siteUrl,
                    Kind = "watch",
                    Name = pageTitle.Length > 0 ? pageTitle : new Uri(siteUrl).Host,
                    Detail = "no feed, so the page is watched for changes",
                    State = "proposed",
                    Checked = true,
                    Meta = new() { ["scope"] = "watch", ["site"] = siteUrl },
                },
            ];
        }
        progress($"Checking {found.Count} feed{(found.Count == 1 ? "" : "s")} on {new Uri(siteUrl).Host}…");
        var checks = found
            .Take(6)
            .Select((l, i) => CheckFeed(new Candidate { Url = l.Url, Name = l.Title, Order = i, Meta = new() { ["site"] = siteUrl } }, others, ct))
            .ToList();
        var done = (await Task.WhenAll(checks)).ToList();
        var best = done.Where(c => c.State == "proposed")
            .OrderBy(c => c.Copy?.Share ?? 0)
            .ThenByDescending(c => c.PerDay)
            .ThenBy(c => c.Order)
            .FirstOrDefault();
        foreach (var c in done)
        {
            c.Checked = c == best;
            if (c != best && c.State == "proposed")
                c.Why = "another feed on the same site";
        }
        return done.OrderBy(c => c == best ? 0 : 1).ThenBy(c => c.Order).ToList();
    }

    /// <summary>Titles already on the desk from other hosts, for spotting copies (4.2).</summary>
    public static List<(string Title, string Label)> Others(Desk desk, string? exceptHost = null) =>
        desk.RecentTitles(600)
            .Select(a => (a.Title, Label: Uri.TryCreate(a.Url, UriKind.Absolute, out var u) ? HostOf(u) : ""))
            .Where(a => exceptHost == null || !a.Label.Equals(HostOf(new Uri("https://" + exceptHost)), StringComparison.OrdinalIgnoreCase))
            .Take(500)
            .ToList();

    // ---- 4.4 The add box -------------------------------------------------------------------

    /// <summary>What the add box found, streamed: <paramref name="header"/> once, rows as they come.</summary>
    public sealed class Lookup
    {
        public string Header = "";
        public readonly List<Candidate> Rows = [];
        public string Progress = "";
        public bool Done;
        public Action Changed = () => { };

        public void Add(Candidate c)
        {
            lock (Rows)
            {
                c.Order = Rows.Count;
                Rows.Add(c);
            }
            Changed();
        }

        public void Say(string text)
        {
            Progress = text;
            Changed();
        }
    }

    public static async Task Resolve(Desk desk, string text, Lookup into, IReadOnlyList<string> languages, CancellationToken ct)
    {
        var paste = Classify(text);
        try
        {
            switch (paste.Kind)
            {
                case PasteKind.Url:
                    try
                    {
                        await ResolveUrl(desk, paste.Values[0], into, languages, ct);
                    }
                    catch (Exception e)
                        when (!ct.IsCancellationRequested && into.Rows.Count == 0 && e is HttpRequestException or TaskCanceledException or IOException or InvalidDataException)
                    {
                        into.Header = "That address didn't answer.";
                        into.Add(new Candidate { Url = paste.Values[0], Name = new Uri(paste.Values[0]).Host, State = "left", Detail = e.Message });
                    }
                    break;
                case PasteKind.Many:
                    into.Header = $"{paste.Values.Length} addresses.";
                    await ResolveMany(desk, paste.Values.Select(v => new Found(v, "")).ToList(), into, ct);
                    break;
                case PasteKind.Opml:
                    var list = Opml(paste.Values[0]);
                    into.Header = $"A feed list with {list.Count} feeds.";
                    await ResolveMany(desk, list, into, ct);
                    break;
                case PasteKind.Name:
                    await ResolveName(desk, paste.Values[0], into, languages, ct);
                    break;
            }
        }
        finally
        {
            // A row found along the way that the desk already follows is shown as yours.
            lock (into.Rows)
                foreach (var c in into.Rows)
                    if (c.State == "proposed" && c.Kind is "feed" or "records" or "search" or "watch" && c.Url.Length > 0 && desk.IsYours(c.Url))
                    {
                        c.State = "yours";
                        c.Checked = false;
                        c.Detail = "you already follow this";
                    }
            into.Done = true;
            into.Say("checked live just now");
        }
    }

    static Candidate Yours(string name) => new() { Name = name, State = "yours", Kind = "feed" };

    static async Task ResolveUrl(Desk desk, string url, Lookup into, IReadOnlyList<string> languages, CancellationToken ct)
    {
        var u = Desk.WebUrl(url);
        if (desk.IsYours(u.AbsoluteUri))
        {
            into.Header = "You already follow this.";
            into.Add(Yours(u.Host));
            return;
        }
        into.Say($"Reading {u.Host}…");
        var others = Others(desk, HostOf(u));
        var got = await Research.Fetch(u.AbsoluteUri, ct);
        if (got.Pdf)
        {
            var page = await Research.Open(u.AbsoluteUri, ct);
            into.Header = "A document.";
            into.Add(
                new Candidate
                {
                    Url = page.Url,
                    Kind = "doc",
                    Name = page.Title,
                    Detail = $"kept as a primary document · {Regex.Matches(page.Body, @"\S+").Count:N0} words",
                    State = "proposed",
                    Checked = true,
                    Page = page,
                    Meta = new() { ["scope"] = "doc" },
                }
            );
            return;
        }
        if (IsFeedText(got.Text))
        {
            into.Header = "A feed.";
            var c = new Candidate { Url = u.AbsoluteUri, Kind = "feed", Checked = true };
            Judge(c, Describe(got.Text, u.AbsoluteUri, DateTime.UtcNow), others);
            c.Checked = c.State == "proposed";
            into.Add(c);
            return;
        }
        var facts = Facts(got.Text, got.Url.AbsoluteUri);
        var root = got.Url.GetLeftPart(UriPartial.Authority) + "/";
        if (facts.IsArticle)
        {
            into.Header = "An article.";
            var date = facts.Published.Length > 0 ? facts.Published[..10] : "";
            into.Add(
                new Candidate
                {
                    Url = got.Url.AbsoluteUri,
                    Kind = "story",
                    Name = facts.Title.Length > 0 ? facts.Title : got.Url.Host,
                    Detail = Join(facts.Site, date, $"{facts.Words:N0} words"),
                    State = "proposed",
                    Checked = true,
                    Page = new(facts.Title, got.Url.AbsoluteUri, facts.Body, facts.Published.Length > 0 ? facts.Published : DateTime.UtcNow.ToString("O"), ""),
                }
            );
            var followed = desk.FollowsHost(got.Url.Host);
            foreach (var c in await Discover(root, others, false, into.Say, ct))
            {
                if (c.State == "left")
                    continue;
                if (followed)
                    c.Checked = false;
                else if (c.Checked)
                    c.Why = "the site this story is from";
                Site(c, facts.Site, root);
                into.Add(c);
            }
        }
        else
        {
            into.Header = got.Url.AbsolutePath == "/" ? "A site." : "A page.";
            foreach (var c in await Discover(got.Url.AbsoluteUri, others, true, into.Say, ct))
            {
                Site(c, facts.Site, root);
                into.Add(c);
            }
            foreach (var w in facts.Watch.Take(3))
                if (!desk.IsYours(w.Url))
                    into.Add(Watch(w, false, ""));
        }
        await Neighbours(desk, got.Url.Host, into, languages, others, ct);
    }

    static void Site(Candidate c, string site, string root)
    {
        if (c.Kind == "feed" && (c.Name.Length == 0 || c.Name == new Uri(c.Url).Host) && site.Length > 0)
            c.Name = site;
        c.Meta.TryAdd("site", root);
    }

    static Candidate Watch(Found w, bool on, string why) =>
        new()
        {
            Url = w.Url,
            Kind = "watch",
            Name = w.Title,
            Detail = "watched for changes",
            State = "proposed",
            Checked = on,
            Why = why,
            Meta = new() { ["scope"] = "watch" },
        };

    static async Task Neighbours(
        Desk desk,
        string host,
        Lookup into,
        IReadOnlyList<string> languages,
        IReadOnlyList<(string Title, string Label)> others,
        CancellationToken ct
    )
    {
        var outlet = Atlas.ByHost(host);
        if (outlet?.Lat is null)
            return;
        var place = new Area(outlet.Place, outlet.Country, outlet.Lat, outlet.Lon);
        var near = Atlas.Propose([place], languages)
            .Where(p => p.Scope == "local" && p.Outlet.Id != outlet.Id && !desk.FollowsHost(new Uri(p.Outlet.Site).Host))
            .Take(3)
            .ToList();
        if (near.Count == 0)
            return;
        into.Say($"Looking for neighbours in {outlet.Place}…");
        var found = await Task.WhenAll(near.Select(p => Discover(p.Outlet.Site, others, false, _ => { }, ct, p.Outlet.Feed)));
        for (int i = 0; i < near.Count; i++)
            if (found[i].FirstOrDefault(c => c.State == "proposed") is { } best)
            {
                FromOutlet(best, near[i], languages);
                best.Checked = false;
                best.Why = $"also covers {outlet.Place}";
                into.Add(best);
            }
    }

    static async Task ResolveMany(Desk desk, List<Found> links, Lookup into, CancellationToken ct)
    {
        var others = Others(desk);
        into.Say($"Checking {links.Count} feeds…");
        var tasks = links.Select(async l =>
        {
            if (desk.IsYours(l.Url))
                return Yours(l.Title.Length > 0 ? l.Title : new Uri(l.Url).Host);
            var c = await CheckFeed(new Candidate { Url = l.Url, Name = l.Title }, others, ct);
            if (c.State == "left" && c.Detail == "not a feed")
                return (await Discover(l.Url, others, false, _ => { }, ct)).First();
            c.Checked = c.State == "proposed";
            return c;
        });
        foreach (var c in await Task.WhenAll(tasks))
            into.Add(c);
    }

    static readonly Regex PlaceWords = new(
        @"\b(city|town|village|county|state|province|municipality|country|region|borough|district|capital|parish|township)\b"
    );

    /// <summary>A Wikidata item as the add box needs it.</summary>
    public sealed record Entity(string Id, string Label, string Description, string Site, double? Lat, double? Lon, string Cik, string[] Kinds);

    public static async Task<Entity?> Wikidata(string name, CancellationToken ct)
    {
        var search = await Research.JsonAt(
            "https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=3&format=json&search=" + E(name),
            ct
        );
        var id = search["search"]?.AsArray().FirstOrDefault()?["id"]?.ToString();
        if (id == null)
            return null;
        return await Item(id, ct);
    }

    public static async Task<Entity?> Item(string id, CancellationToken ct)
    {
        var e = (await Research.JsonAt(
            $"https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels|descriptions|claims&languages=en&format=json&ids={id}",
            ct
        ))["entities"]?[id];
        if (e == null)
            return null;
        JsonNode? Value(string p) => e["claims"]?[p]?.AsArray().FirstOrDefault()?["mainsnak"]?["datavalue"]?["value"];
        var coord = Value("P625");
        var kinds = (e["claims"]?["P31"]?.AsArray() ?? [])
            .Select(c => c?["mainsnak"]?["datavalue"]?["value"]?["id"]?.ToString() ?? "")
            .Where(s => s.Length > 0)
            .ToArray();
        return new(
            id,
            e["labels"]?["en"]?["value"]?.ToString() ?? id,
            e["descriptions"]?["en"]?["value"]?.ToString() ?? "",
            Value("P856")?.ToString() ?? "",
            coord?["latitude"]?.GetValue<double>(),
            coord?["longitude"]?.GetValue<double>(),
            Value("P5531")?.ToString() ?? "",
            kinds
        );
    }

    /// <summary>A place Wikidata knows, with the country of the nearest atlas town within 25 km.</summary>
    public static Area Nearest(string name, double lat, double lon)
    {
        var near = Atlas.Places.Where(p => !p.IsCountry)
            .Select(p => (p, d: Atlas.Distance(lat, lon, p.Lat!.Value, p.Lon!.Value)))
            .Where(x => x.d <= 25)
            .OrderBy(x => x.d)
            .FirstOrDefault();
        return new Area(name, near.p?.Country ?? "", lat, lon);
    }

    /// <summary>A feed's title when it says something: not blank, not its host, no "RSS" or "feed".</summary>
    public static string? Plainly(string title, string url) =>
        title.Trim().Length == 0
        || title.Equals(new Uri(url).Host, StringComparison.OrdinalIgnoreCase)
        || Regex.IsMatch(title, @"\b(rss|feed|atom)\b", RegexOptions.IgnoreCase)
            ? null
            : title.Trim();

    static bool IsPlace(Entity i) => i.Lat != null && PlaceWords.IsMatch(i.Description);

    static async Task ResolveName(Desk desk, string name, Lookup into, IReadOnlyList<string> languages, CancellationToken ct)
    {
        var others = Others(desk);
        var first = name.Split(',')[0].Trim();
        var exact = Atlas.FindPlaces(first).FirstOrDefault(p => p.Name.Equals(first, StringComparison.OrdinalIgnoreCase));
        if (exact != null)
        {
            into.Header = "A place.";
            into.Add(PlaceRow(exact));
        }
        into.Say($"Asking Wikidata about “{name}”…");
        Entity? item = null;
        try
        {
            item = await Wikidata(name, ct);
        }
        catch (Exception e) when (!ct.IsCancellationRequested && e is HttpRequestException or InvalidDataException or JsonException or TaskCanceledException) { }
        if (item != null && IsPlace(item))
        {
            into.Header = "A place.";
            if (exact == null)
                into.Add(PlaceRow(Nearest(item.Label, item.Lat!.Value, item.Lon!.Value)));
            if (item.Site.Length > 0)
                await OwnSite(desk, item.Site, into, true, $"{item.Label}'s own site", others, ct, item.Label);
            return;
        }
        var label = item?.Label ?? name;
        into.Header = item == null ? "A topic."
            : item.Description.Length > 0 ? $"{item.Label}: {item.Description}."
            : $"{item.Label}.";
        if (item?.Site.Length > 0)
            await OwnSite(desk, item.Site, into, false, "its own site", others, ct);
        await Coverage(desk, label, into, others, languages, ct);
        into.Say("Checking public records…");
        var plans = NamePlans(label, item?.Cik ?? "", Research.SecContact);
        var checks = plans.Select(p => PlanRow(p, others, ct)).ToList();
        foreach (var c in await Task.WhenAll(checks))
            into.Add(c);
        if (item != null)
        {
            var list =
                item.Kinds.Contains("Q5") ? "campaign donations, LittleSis, Wikidata"
                : item.Cik.Length > 0 || item.Description.Contains("company", StringComparison.OrdinalIgnoreCase) ? "company registries, SEC filings, offshore leaks"
                : "federal spending, federal rules, court opinions";
            into.Add(Yours($"Investigators already check {list}"));
        }
    }

    public static Candidate PlaceRow(Area s) =>
        new()
        {
            Kind = "place",
            Name = $"Build a wire for {s.Name}",
            Detail = s.IsCountry ? "the whole country" : Atlas.Countries.GetValueOrDefault(s.Country, ""),
            State = "proposed",
            Place = s,
        };

    static async Task OwnSite(
        Desk desk,
        string site,
        Lookup into,
        bool watchesOn,
        string why,
        IReadOnlyList<(string Title, string Label)> others,
        CancellationToken ct,
        string place = ""
    )
    {
        if (!Uri.TryCreate(site, UriKind.Absolute, out var u) || u.Scheme is not ("http" or "https"))
            return;
        // A place's own site is a public body: its feed is a record, and its rows carry its name.
        string Named(string name) => place.Length == 0 ? name : $"{place}: {name}";
        into.Say($"Reading {u.Host}…");
        foreach (var c in await Discover(u.AbsoluteUri, others, false, into.Say, ct))
        {
            if (c.State == "left")
                continue;
            if (c.Checked)
                c.Why = why;
            c.Meta.TryAdd("site", u.AbsoluteUri);
            if (place.Length > 0 && c.Kind == "feed")
            {
                c.Kind = "records";
                c.Name = Named(Plainly(c.Name, c.Url) ?? "news and notices");
                c.Meta["scope"] = "records";
                c.Meta["place"] = place;
            }
            into.Add(c);
        }
        try
        {
            var home = await Limited(t => Research.Fetch(u.AbsoluteUri, t), ct);
            foreach (var w in WatchLinks(home.Text, home.Url.AbsoluteUri, WatchWords([])).Take(4))
                if (!desk.IsYours(w.Url))
                {
                    var c = Watch(w, watchesOn, why);
                    c.Name = Named(c.Name);
                    if (place.Length > 0)
                        c.Meta["place"] = place;
                    into.Add(c);
                }
        }
        catch (Exception e) when (!ct.IsCancellationRequested && e is HttpRequestException or TaskCanceledException or IOException or InvalidDataException) { }
    }

    /// <summary>4.4 Name 2b: the outlets GDELT saw covering a name in the last three months.</summary>
    static async Task Coverage(
        Desk desk,
        string name,
        Lookup into,
        IReadOnlyList<(string Title, string Label)> others,
        IReadOnlyList<string> languages,
        CancellationToken ct
    )
    {
        into.Say("Asking GDELT who covered it…");
        JsonNode list;
        try
        {
            list = await Research.JsonAt(
                "https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=json&maxrecords=250&sort=datedesc&timespan=3m&query=" + E(Quoted(name)),
                ct
            );
        }
        catch (Exception e) when (!ct.IsCancellationRequested && e is HttpRequestException or InvalidDataException or JsonException or TaskCanceledException)
        {
            return;
        }
        // Only outlets that write in the beat's languages (GDELT names them in English).
        var speaks = languages.Select(Language).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var counts = new List<(string Domain, int N)>();
        foreach (var a in list["articles"]?.AsArray() ?? [])
        {
            var d = a?["domain"]?.ToString() ?? "";
            var language = a?["language"]?.ToString() ?? "";
            if (d.Length == 0 || (speaks.Count > 0 && language.Length > 0 && !speaks.Contains(language)))
                continue;
            var i = counts.FindIndex(c => c.Domain == d);
            if (i < 0)
                counts.Add((d, 1));
            else
                counts[i] = (d, counts[i].N + 1);
        }
        var top = counts
            .Where(c => c.N >= 2 && !desk.FollowsHost(c.Domain))
            .OrderByDescending(c => c.N)
            .Take(8)
            .ToList();
        if (top.Count == 0)
            return;
        into.Say($"Finding feeds for {top.Count} outlets that covered it…");
        // Each outlet joins the list as soon as its feed is checked; the three that covered it
        // most (at least 3 times) are ticked.
        await Task.WhenAll(
            top.Select(
                async (t, rank) =>
                {
                    var outlet = Atlas.ByHost(t.Domain);
                    var found = await Discover($"https://{t.Domain}/", others, false, _ => { }, ct, outlet?.Feed ?? "");
                    if (found.FirstOrDefault(c => c.State == "proposed") is not { } best)
                        return;
                    if (outlet != null && (best.Name.Length == 0 || best.Name == new Uri(best.Url).Host))
                        best.Name = outlet.Name;
                    best.Why = $"covered it {t.N} times";
                    if (best.Tone != "warn")
                        (best.Metric, best.Tone) = ($"covered it {t.N} times", "good");
                    best.Checked = rank < 3 && t.N >= 3;
                    best.Meta.TryAdd("site", $"https://{t.Domain}/");
                    into.Add(best);
                }
            )
        );
    }

    static async Task<Candidate> PlanRow(Plan p, IReadOnlyList<(string Title, string Label)> others, CancellationToken ct)
    {
        var c = new Candidate
        {
            Url = p.Url,
            Kind = p.Kind,
            Name = p.Name,
            Why = p.Why,
            Meta = new() { ["scope"] = p.Scope, ["why"] = p.Why },
        };
        if (p.Needs)
        {
            c.State = "needs";
            c.Detail = p.Why;
            return c;
        }
        await CheckFeed(c, others, ct);
        if (c.State == "left" && c.Detail == "no stories in it")
        {
            c.State = "proposed";
            c.Detail = "nothing yet; would watch for new ones";
            c.Checked = false;
        }
        else
            c.Checked = c.State == "proposed";
        return c;
    }

    static void FromOutlet(Candidate c, Pick p, IReadOnlyCollection<string> languages)
    {
        var o = p.Outlet;
        c.Name = o.Name;
        // The feed's own language first; else one the beat reads; else English; else the first listed.
        var language = c.Meta.GetValueOrDefault("language", "");
        if (language.Length == 0)
            language =
                o.Languages.FirstOrDefault(languages.Contains)
                ?? o.Languages.FirstOrDefault(l => l == "en")
                ?? o.Languages.FirstOrDefault()
                ?? "";
        c.Meta = new()
        {
            ["scope"] = p.Scope,
            ["place"] = o.Place,
            ["country"] = o.Country,
            ["language"] = language,
            ["owner"] = o.Owner,
            ["site"] = o.Site,
            ["atlas"] = o.Id,
        };
        var where = o.Place.Length > 0 ? o.Place : Atlas.Countries.GetValueOrDefault(o.Country, o.Country);
        var checkedDetail = c.Detail;
        c.Detail = Join(p.Scope, where, Language(language));
        if (c.State == "proposed")
        {
            var cadence = Cadence(c.PerDay);
            if (cadence.Length > 0)
                c.Detail = Join(c.Detail, cadence);
        }
        else if (c.State != "checking")
            c.Detail = checkedDetail;
    }

    // ---- 4.5 The first-run proposal --------------------------------------------------------

    public sealed record Beat(List<Area> Places, List<Topic> Topics, List<string> Languages);

    /// <summary>
    /// Proposes a whole wire for a beat (4.5). Every pick and plan is added at once as a
    /// <c>checking</c> row and filled in when its check ends, so the list grows and settles
    /// in front of the editor. Rows already checked for an earlier answer are reused by URL.
    /// </summary>
    public static async Task Propose(
        Desk desk,
        Beat beat,
        Lookup into,
        Dictionary<string, Candidate> known,
        CancellationToken ct
    )
    {
        var others = Others(desk);
        into.Header = "";
        var picks = Atlas.Propose(beat.Places, beat.Languages);
        var plans = Plans(beat.Places, beat.Topics);
        int done = 0,
            total = picks.Count + plans.Count;
        into.Say($"Checking {total} sources…");
        void Tick() => into.Say($"Checking sources… {Interlocked.Increment(ref done)} of {total}");
        Candidate? Known(string key)
        {
            lock (known)
                return known.GetValueOrDefault(key);
        }
        void Keep(string key, Candidate c)
        {
            lock (known)
                known[key] = c;
        }

        async Task<Candidate> Outlet(Pick p)
        {
            if (Known(p.Outlet.Site) is { } seen)
            {
                into.Add(seen);
                Tick();
                return seen;
            }
            var row = new Candidate { Url = p.Outlet.Site, Name = p.Outlet.Name };
            FromOutlet(row, p, beat.Languages);
            if (desk.FollowsHost(new Uri(p.Outlet.Site).Host))
            {
                row.State = "yours";
                row.Detail = "you already follow it";
                into.Add(row);
                Keep(p.Outlet.Site, row);
                Tick();
                return row;
            }
            into.Add(row);
            var found = await Discover(p.Outlet.Site, others, false, _ => { }, ct, p.Outlet.Feed);
            var best = found.FirstOrDefault(c => c.State == "proposed") ?? found[0];
            if (best.State != "proposed")
            {
                best.Url = p.Outlet.Site;
                best.Detail = best.Detail == "didn't answer" ? "didn't answer" : "no feed found";
            }
            FromOutlet(best, p, beat.Languages);
            best.Checked = best.State == "proposed";
            row.Take(best);
            Keep(p.Outlet.Site, row);
            Tick();
            return row;
        }
        async Task<Candidate> Planned(Plan p)
        {
            if (Known(p.Url) is { } seen)
            {
                into.Add(seen);
                Tick();
                return seen;
            }
            var row = new Candidate
            {
                Url = p.Url,
                Kind = p.Kind,
                Name = p.Name,
                Why = p.Why,
                Meta = new() { ["scope"] = p.Scope, ["why"] = p.Why },
            };
            into.Add(row);
            if (desk.IsYours(p.Url))
            {
                row.State = "yours";
                row.Detail = "you already follow this";
            }
            else
                row.Take(await PlanRow(p, others, ct));
            Keep(p.Url, row);
            Tick();
            return row;
        }
        // Started from the caller's thread so every desk call stays there; the waiting is on the network.
        var outletTasks = picks.Select(Outlet).ToList();
        var planTasks = plans.Select(Planned).ToList();
        var watchTask = PlaceSites(desk, beat, others, into, known, ct);

        var outlets = await Task.WhenAll(outletTasks);
        // A later pick that mostly repeats an earlier one is left out.
        var kept = new List<Candidate>();
        foreach (var c in outlets)
        {
            if (c.State != "proposed")
                continue;
            foreach (var k in kept)
            {
                var copy = Copies(c.Titles, k.Titles.Select(t => (t, k.Name)).ToList());
                if (copy.Share >= 0.8 && copy.Considered >= 5)
                {
                    c.State = "left";
                    c.Checked = false;
                    c.Detail = $"{Math.Round(copy.Share * 100, MidpointRounding.ToEven)}% copies of {k.Name}";
                    break;
                }
            }
            if (c.State == "proposed")
                kept.Add(c);
        }
        into.Changed();
        await Task.WhenAll(planTasks);
        await watchTask;
        into.Done = true;
        into.Say("checked live just now");
    }

    /// <summary>
    /// The places' own websites (a town hall, a county): their feed when they have one, and the
    /// pages where agendas, minutes, notices and bids appear (4.5 step 3).
    /// </summary>
    static async Task PlaceSites(
        Desk desk,
        Beat beat,
        IReadOnlyList<(string Title, string Label)> others,
        Lookup into,
        Dictionary<string, Candidate> known,
        CancellationToken ct
    )
    {
        var words = WatchWords(beat.Topics);
        bool Fresh(string url)
        {
            lock (known)
                return !known.ContainsKey(url) && !desk.IsYours(url);
        }
        foreach (var p in beat.Places.Where(p => !p.IsCountry))
        {
            try
            {
                into.Say($"Looking for {p.Name}'s own site…");
                var search = await Research.JsonAt(
                    "https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=5&format=json&search=" + E(p.Name),
                    ct
                );
                foreach (var hit in search["search"]?.AsArray() ?? [])
                {
                    var id = hit?["id"]?.ToString();
                    if (id == null || await Item(id, ct) is not { } item || item.Lat is null || item.Site.Length == 0)
                        continue;
                    if (Atlas.Distance(p.Lat!.Value, p.Lon!.Value, item.Lat.Value, item.Lon!.Value) > 30)
                        continue;
                    var why = $"{p.Name}'s own site";
                    var feeds = await Discover(item.Site, others, false, _ => { }, ct);
                    if (feeds.FirstOrDefault(c => c.State == "proposed") is { } feed && Fresh(feed.Url))
                    {
                        feed.Kind = "records";
                        feed.Name = $"{p.Name}: {Plainly(feed.Name, feed.Url) ?? "news and notices"}";
                        feed.Why = why;
                        feed.Checked = true;
                        feed.Meta = new() { ["scope"] = "records", ["place"] = p.Name, ["country"] = p.Country, ["site"] = item.Site, ["why"] = why };
                        lock (known)
                            known[feed.Url] = feed;
                        into.Add(feed);
                    }
                    var home = await Limited(t => Research.Fetch(item.Site, t), ct);
                    foreach (var w in WatchLinks(home.Text, home.Url.AbsoluteUri, words).Take(4))
                    {
                        if (!Fresh(w.Url))
                            continue;
                        var c = Watch(w, true, why);
                        c.Name = $"{p.Name}: {w.Title}";
                        c.Detail = Join("watched for changes", why);
                        c.Meta["place"] = p.Name;
                        c.Meta["country"] = p.Country;
                        c.Meta["site"] = item.Site;
                        c.Meta["why"] = why;
                        lock (known)
                            known[w.Url] = c;
                        into.Add(c);
                    }
                    break;
                }
            }
            catch (Exception e) when (!ct.IsCancellationRequested && e is HttpRequestException or TaskCanceledException or IOException or InvalidDataException or JsonException) { }
        }
    }

    // ---- Following -------------------------------------------------------------------------

    /// <summary>Adds the checked rows (4.4 Following). Returns the new source ids and whether a story was added.</summary>
    public static (List<long> Ids, bool Story) Follow(Desk desk, IEnumerable<Candidate> rows)
    {
        var ids = new List<long>();
        bool story = false;
        foreach (var c in rows.Where(r => r.Checked && r.State == "proposed"))
        {
            switch (c.Kind)
            {
                case "story" when c.Page is { } page:
                    story |= desk.AddArticle(page.Title, page.Url, page.Body, page.Date);
                    break;
                case "doc" when c.Page is { } doc:
                    desk.Keep(doc.Title, doc.Url, doc.Body, doc.Date);
                    if (desk.AddSource(doc.Url, "doc", c.Name, c.Meta) is { } d)
                    {
                        desk.FeedEnabled(d, false);
                        ids.Add(d);
                    }
                    break;
                case "feed" or "records" or "search" or "watch":
                    var meta = new Dictionary<string, string>(c.Meta);
                    if (c.Why.Length > 0)
                        meta.TryAdd("why", c.Why);
                    if (!meta.ContainsKey("scope"))
                        meta["scope"] = c.Kind switch
                        {
                            "records" => "records",
                            "search" => "search",
                            "watch" => "watch",
                            _ => "",
                        };
                    if (desk.AddSource(c.Url, c.Kind, c.Name, meta) is { } id)
                        ids.Add(id);
                    break;
            }
        }
        return (ids, story);
    }

    // ---- 4.6 History -----------------------------------------------------------------------

    public static async Task<int> Backfill(Desk desk, IReadOnlyCollection<long> ids, Action<string> progress, CancellationToken ct)
    {
        int added = await Wire.Refresh(desk, progress, ct, ids);
        var rows = desk.Feeds().Where(f => ids.Contains(f.Id) && f.Kind is "feed" or "records" or "search").ToList();
        var since = DateTime.UtcNow.AddDays(-30);
        for (int i = 0; i < rows.Count; i++)
        {
            ct.ThrowIfCancellationRequested();
            var f = rows[i];
            progress($"History for {Desk.SourceName(f)} ({i + 1} of {rows.Count})");
            try
            {
                var index = await Research.JsonAt(
                    $"https://web.archive.org/cdx/search/cdx?url={E(f.Url)}&output=json&from={since:yyyyMMdd}&filter=statuscode:200&collapse=digest&limit=6",
                    ct
                );
                var stamps = (index as JsonArray ?? [])
                    .Skip(1)
                    .Select(r => r?.AsArray().ElementAtOrDefault(1)?.ToString() ?? "")
                    .Where(s => s.Length > 0)
                    .ToList();
                foreach (var stamp in stamps)
                {
                    var copy = await Research.Fetch($"https://web.archive.org/web/{stamp}id_/{f.Url}", ct);
                    foreach (var a in Wire.Parse(copy.Text, f.Url))
                        if (DateTime.TryParse(a.Date, CultureInfo.InvariantCulture, DateTimeStyles.AdjustToUniversal, out var d) && d >= since)
                            if (desk.AddArticle(a.Title, a.Url, a.Body, a.Date, f.Id, a.Links))
                                added++;
                }
            }
            catch (Exception e) when (!ct.IsCancellationRequested && e is HttpRequestException or TaskCanceledException or IOException or InvalidDataException or JsonException or XmlException) { }
        }
        return added;
    }
}

public static partial class Research
{
    /// <summary>
    /// One GET through the research client (address guard, pacing, retries, SEC contact), not
    /// cached, read as text. Used to find and check sources (sources.md §4).
    /// </summary>
    public static async Task<Sources.Fetched> Fetch(string address, CancellationToken ct)
    {
        var url = Desk.WebUrl(address);
        using var res = await Send(() => new(HttpMethod.Get, url), ct);
        var type = res.Content.Headers.ContentType?.MediaType ?? "";
        var final = res.RequestMessage?.RequestUri ?? url;
        if (final.Host == "web.archive.org")
            final = url;
        var raw = await res.Content.ReadAsByteArrayAsync(ct);
        var pdf = type == "application/pdf" || raw.AsSpan().StartsWith("%PDF"u8);
        return new(final, type, pdf ? "" : Encoding.UTF8.GetString(raw), pdf);
    }

    /// <summary>A JSON answer through the research client's one-hour cache.</summary>
    public static Task<JsonNode> JsonAt(string url, CancellationToken ct) => Json(url, ct);
}
