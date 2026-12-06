using System.Net;
using System.Text.RegularExpressions;
using System.Xml;
using System.Xml.Linq;

namespace Newsroom;

public static class Wire
{
    static readonly HttpClient client = new()
    {
        Timeout = TimeSpan.FromSeconds(22),
        MaxResponseContentBufferSize = 3_000_000,
    };

    static Wire() => client.DefaultRequestHeaders.UserAgent.ParseAdd("RedStringNews/1.0");

    public static string Plain(string html) =>
        Regex
            .Replace(WebUtility.HtmlDecode(Regex.Replace(html, "<[^>]+>", " ")), @"\s+", " ")
            .Trim();

    public static async Task<string> Extract(string url, CancellationToken ct)
    {
        var body = Readable(await client.GetStringAsync(Desk.WebUrl(url), ct));
        if (body.Length < 50)
            throw new InvalidDataException("This page has no readable article text.");
        return body;
    }

    /// <summary>The paragraphs of a page, inside its article element when it has one.</summary>
    public static string Readable(string html)
    {
        html = Regex.Replace(
            html,
            @"<(script|style|header|footer|nav|aside|form)\b[^>]*>.*?</\1>",
            " ",
            RegexOptions.IgnoreCase | RegexOptions.Singleline
        );
        var article = Regex.Match(
            html,
            @"<article\b[^>]*>(.*?)</article>",
            RegexOptions.Singleline | RegexOptions.IgnoreCase
        );
        var scope =
            article.Success && article.Groups[1].Value.Length > 500 ? article.Groups[1].Value : html;
        var paragraphs = Regex
            .Matches(
                scope,
                @"<(p|li|h[1-4]|td|blockquote)\b[^>]*>(.*?)</\1>",
                RegexOptions.IgnoreCase | RegexOptions.Singleline
            )
            .Select(m => Regex.Replace(Plain(m.Groups[2].Value), @"\[\s*(\d+|[a-z]|edit|citation needed)\s*\]", ""))
            .Where(s => s.Length > 35 && !s.Contains("{{") && !s.Contains("[["))
            .Distinct();
        var body = string.Join("\n", paragraphs);
        return body[..Math.Min(body.Length, 18000)];
    }

    public static async Task<int> Refresh(
        Desk desk,
        Action<string> progress,
        CancellationToken ct,
        IReadOnlyCollection<long>? only = null
    )
    {
        int count = 0,
            ok = 0;
        var errors = new List<string>();
        foreach (var feed in desk.Feeds().Where(f => f.Enabled && f.Kind != "doc" && (only == null || only.Contains(f.Id))))
        {
            ct.ThrowIfCancellationRequested();
            progress("Reading " + Desk.WebUrl(feed.Url).Host);
            try
            {
                if (feed.Kind == "watch")
                {
                    count += await Watch(desk, feed, ct);
                    ok++;
                    continue;
                }
                var xml =
                    feed.Kind is "records" or "search"
                        ? (await Research.Fetch(feed.Url, ct)).Text
                        : await client.GetStringAsync(feed.Url, ct);
                var rows = Parse(xml, feed.Url);
                int added = 0;
                foreach (var a in rows)
                    if (desk.AddArticle(a.Title, a.Url, a.Body, a.Date))
                        added++;
                count += added;
                ok++;
                desk.FeedStatus(feed.Id, $"{DateTime.Now:t} · {added} new");
            }
            catch (Exception ex) when (!ct.IsCancellationRequested)
            {
                desk.FeedStatus(feed.Id, ex.Message);
                errors.Add(ex.Message);
            }
        }
        if (ok == 0 && errors.Count > 0)
            throw new IOException("Feed refresh failed. " + errors[0]);
        return count;
    }

    /// <summary>A watched page: what is new on it since last time becomes a story (sources.md 4.7).</summary>
    static async Task<int> Watch(Desk desk, Feed feed, CancellationToken ct)
    {
        var body = (await Research.Open(feed.Url, ct)).Body;
        if (feed.Seen.Length == 0)
        {
            desk.WatchSeen(feed.Id, body);
            desk.FeedStatus(feed.Id, $"Watching since {DateTime.Now:t}");
            return 0;
        }
        var cut = body[..Math.Min(body.Length, 18000)];
        var lines = Sources.Changed(feed.Seen, cut);
        if (cut != feed.Seen)
            desk.WatchSeen(feed.Id, cut);
        if (lines.Count == 0)
        {
            desk.FeedStatus(feed.Id, $"{DateTime.Now:t} · nothing new");
            return 0;
        }
        var added = desk.AddArticle(
            $"{Desk.SourceName(feed)}: {Sources.Short(lines[0], 90)}",
            ChangeUrl(feed.Url, DateTime.UtcNow),
            string.Join('\n', lines) is var text && text.Length > 18000 ? text[..18000] : text,
            DateTime.UtcNow.ToString("O")
        );
        desk.FeedStatus(feed.Id, $"{DateTime.Now:t} · changed");
        return added ? 1 : 0;
    }

    public static string ChangeUrl(string url, DateTime utc) =>
        url + (new Uri(url).Query.Length > 0 ? "&" : "?") + "rsn-change=" + utc.ToString("yyyyMMddHHmm", System.Globalization.CultureInfo.InvariantCulture);

    public static List<Article> Parse(string xml, string feed)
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
        var doc = XDocument.Load(reader);
        if (doc.Root?.Name.LocalName is not ("rss" or "feed" or "RDF"))
            throw new InvalidDataException("Expected an RSS or Atom feed.");
        var result = new List<Article>();
        foreach (
            var item in doc.Descendants().Where(x => x.Name.LocalName is "item" or "entry").Take(60)
        )
        {
            string Field(params string[] keys) =>
                keys.Select(k => item.Elements().FirstOrDefault(e => e.Name.LocalName == k)?.Value)
                    .FirstOrDefault(x => !string.IsNullOrWhiteSpace(x))
                ?? "";
            var link = item.Elements()
                .FirstOrDefault(e =>
                    e.Name.LocalName == "link" && (string?)e.Attribute("rel") is null or "alternate"
                );
            if (
                !Uri.TryCreate(
                    new Uri(feed),
                    (string?)link?.Attribute("href") ?? link?.Value,
                    out var url
                )
                || url.Scheme is not ("http" or "https")
                || link == null
            )
                continue;
            var title = Plain(Field("title"));
            if (title.Length == 0)
                continue;
            var body = Plain(Field("encoded", "content", "description", "summary"));
            var date = DateTimeOffset.TryParse(
                Field("pubDate", "published", "updated", "date"),
                out var d
            )
                ? d
                : DateTimeOffset.UtcNow;
            result.Add(
                new(
                    0,
                    title,
                    url.AbsoluteUri,
                    body[..Math.Min(body.Length, 18000)],
                    date.UtcDateTime.ToString("O")
                )
            );
        }
        return result;
    }
}

public sealed record Lead(string Anchor, Article[] Sources, double Score)
{
    public int Publishers => Sources.Select(a => a.Domain).Distinct().Count();
}

public static class Index
{
    static readonly HashSet<string> stop = new(
        "about after again against all also amid and any are around article back been before being but can could did does down each first for former friday from had has have her his how into its just latest like made make many may monday more most much new news not now off one only other our out over people report reports said says she should since some still such sunday than that the their them then there these they this those through thursday today too tuesday under update very was way wednesday were what when where which while who why will with world would year years yet you your saturday".Split(
            ' '
        )
    );

    public static HashSet<string> Terms(string s) =>
        Regex
            .Matches(s.ToLowerInvariant(), @"[\p{L}\p{N}][\p{L}\p{N}-]{2,}")
            .Select(m => m.Value)
            .Where(t => !stop.Contains(t))
            .ToHashSet();

    public static Article[] Search(IEnumerable<Article> rows, string q, int limit = 12)
    {
        var terms = Terms(q);
        return rows.Select(a =>
                (
                    a,
                    score: Terms(a.Title).Intersect(terms).Count() * 4
                        + Terms(a.Body).Intersect(terms).Count()
                )
            )
            .Where(p => terms.Count == 0 || p.score > 0)
            .OrderByDescending(p => p.score)
            .ThenByDescending(p => p.a.Date)
            .Take(limit)
            .Select(p => p.a)
            .ToArray();
    }

    /// <summary>
    /// Clusters recent headlines by TF-IDF similarity across publishers. Two shared terms are
    /// required, so one common word ("government") cannot make a lead on its own.
    /// </summary>
    public static List<Lead> Leads(IEnumerable<Article> rows)
    {
        var corpus = rows.Take(500)
            .Select(a => (Article: a, Terms: Terms(a.Title), Time: When(a.Date)))
            .Where(p => p.Terms.Count > 1)
            .ToArray();
        if (corpus.Length < 2)
            return [];
        var df = corpus
            .SelectMany(p => p.Terms)
            .GroupBy(t => t)
            .ToDictionary(g => g.Key, g => g.Count());
        double Idf(string t) => Math.Log(1 + (double)corpus.Length / df[t]);
        var norms = corpus.Select(p => Math.Sqrt(p.Terms.Sum(t => Idf(t) * Idf(t)))).ToArray();
        var postings = new Dictionary<string, List<int>>();
        for (int i = 0; i < corpus.Length; i++)
            foreach (var t in corpus[i].Terms.Where(t => df[t] > 1))
            {
                if (!postings.TryGetValue(t, out var list))
                    postings[t] = list = [];
                list.Add(i);
            }
        var newest = corpus.Max(p => p.Time);
        var candidates = new List<Lead>();
        for (int i = 0; i < corpus.Length; i++)
        {
            var shared = new Dictionary<int, (int Count, double Dot)>();
            foreach (var t in corpus[i].Terms.Where(t => df[t] > 1))
                foreach (var j in postings[t])
                    if (j != i)
                    {
                        var (count, dot) = shared.GetValueOrDefault(j);
                        shared[j] = (count + 1, dot + Idf(t) * Idf(t));
                    }
            var members = shared
                .Select(p =>
                    (
                        Index: p.Key,
                        p.Value.Count,
                        Similarity: p.Value.Dot / (norms[i] * norms[p.Key])
                    )
                )
                .Where(m =>
                    m.Count >= 2
                    && m.Similarity >= .22
                    && Math.Abs((corpus[m.Index].Time - corpus[i].Time).TotalDays) <= 14
                )
                .OrderByDescending(m => m.Similarity)
                .ToArray();
            var sources = members
                .Select(m => corpus[m.Index].Article)
                .Prepend(corpus[i].Article)
                .DistinctBy(a => a.Title, StringComparer.OrdinalIgnoreCase)
                .ToArray();
            var publishers = sources.Select(a => a.Domain).Distinct().Count();
            if (publishers < 2)
                continue;
            var anchor = corpus[i]
                .Terms.Where(t => members.Any(m => corpus[m.Index].Terms.Contains(t)))
                .OrderByDescending(t =>
                    Idf(t) * members.Count(m => corpus[m.Index].Terms.Contains(t))
                )
                .Take(4);
            var age = (newest - corpus[i].Time).TotalDays;
            var score =
                members.Average(m => m.Similarity)
                * Math.Log2(1 + publishers)
                * (1 + .5 * Math.Exp(-age / 3));
            candidates.Add(new(string.Join(" ", anchor), sources, score));
        }
        var result = new List<Lead>();
        foreach (var lead in candidates.OrderByDescending(l => l.Score))
        {
            var ids = lead.Sources.Select(a => a.Id).ToHashSet();
            if (result.Any(r => r.Sources.Count(a => ids.Contains(a.Id)) * 2 >= ids.Count))
                continue;
            result.Add(lead);
            if (result.Count == 16)
                break;
        }
        return result;
    }

    static DateTime When(string date) =>
        DateTime.TryParse(
            date,
            System.Globalization.CultureInfo.InvariantCulture,
            System.Globalization.DateTimeStyles.AdjustToUniversal
                | System.Globalization.DateTimeStyles.AssumeUniversal,
            out var d
        )
            ? d
            : DateTime.UnixEpoch;
}
