using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

public sealed record WebHit(string Title, string Url, string Snippet, string Date = "", string Site = "");

/// <summary>A candidate image with the attribution needed to use it.</summary>
public sealed record Picture(
    string Url,
    string Thumb,
    string Title,
    string Credit,
    string License,
    string Page,
    string Origin
);

/// <summary>Structured facts about a person, place or organization from Wikidata.</summary>
public sealed record Entity(
    string Id,
    string Label,
    string Description,
    string Facts,
    string Image,
    string Logo
)
{
    public string Url => "https://www.wikidata.org/wiki/" + Id;
}

/// <summary>
/// Web research for investigators: search, open pages, reference works, registries and
/// freely licensed imagery. Every request goes to the public internet only; addresses on
/// this PC or the local network are refused, so a page cannot steer the model inward.
/// </summary>
public static partial class Research
{
    public const string Agent = "RedStringNews/1.0 (desktop investigative newsroom)";

    /// <summary>An optional contact address the editor gave for SEC's fair-access policy.</summary>
    public static string SecContact { get; set; } = "";
    static readonly HttpClient web = Client();

    static HttpClient Client()
    {
        var handler = new SocketsHttpHandler
        {
            ConnectCallback = async (context, ct) =>
            {
                var addresses = await Dns.GetHostAddressesAsync(context.DnsEndPoint.Host, ct);
                if (addresses.Length == 0 || addresses.Any(a => !Public(a)))
                    throw new HttpRequestException(
                        $"{context.DnsEndPoint.Host} is on a private or local network, which research may not reach."
                    );
                var socket = new Socket(SocketType.Stream, ProtocolType.Tcp) { NoDelay = true };
                try
                {
                    await socket.ConnectAsync(addresses, context.DnsEndPoint.Port, ct);
                    return new NetworkStream(socket, true);
                }
                catch
                {
                    socket.Dispose();
                    throw;
                }
            },
            AutomaticDecompression = DecompressionMethods.All,
            MaxAutomaticRedirections = 6,
            PooledConnectionLifetime = TimeSpan.FromMinutes(5),
            UseProxy = false,
        };
        var client = new HttpClient(handler)
        {
            Timeout = TimeSpan.FromSeconds(45),
            MaxResponseContentBufferSize = 10_000_000,
        };
        client.DefaultRequestHeaders.UserAgent.ParseAdd(Agent);
        client.DefaultRequestHeaders.AcceptLanguage.ParseAdd("en");
        return client;
    }

    /// <summary>True for addresses on the public internet.</summary>
    public static bool Public(IPAddress a)
    {
        if (a.IsIPv4MappedToIPv6)
            a = a.MapToIPv4();
        if (IPAddress.IsLoopback(a))
            return false;
        var b = a.GetAddressBytes();
        if (a.AddressFamily == AddressFamily.InterNetwork)
            return !(
                b[0] is 0 or 10 or 127
                || b[0] >= 224
                || (b[0] == 169 && b[1] == 254)
                || (b[0] == 172 && b[1] is >= 16 and < 32)
                || (b[0] == 192 && b[1] == 168)
                || (b[0] == 100 && b[1] is >= 64 and < 128)
                || (b[0] == 198 && b[1] is 18 or 19)
            );
        return !(
            a.Equals(IPAddress.IPv6Any)
            || a.IsIPv6LinkLocal
            || a.IsIPv6SiteLocal
            || a.IsIPv6Multicast
            || (b[0] & 0xFE) == 0xFC
        );
    }

    // ---- Pacing --------------------------------------------------------------------

    // Services that publish a request rate get it; everything else is unthrottled.
    static readonly Dictionary<string, TimeSpan> spacing = new()
    {
        ["api.gdeltproject.org"] = TimeSpan.FromSeconds(5.5),
        ["nominatim.openstreetmap.org"] = TimeSpan.FromSeconds(1.1),
        ["html.duckduckgo.com"] = TimeSpan.FromSeconds(2),
        ["lite.duckduckgo.com"] = TimeSpan.FromSeconds(2),
        ["api.openverse.org"] = TimeSpan.FromSeconds(1),
        ["www.wikidata.org"] = TimeSpan.FromSeconds(1),
        ["commons.wikimedia.org"] = TimeSpan.FromSeconds(.35),
        ["en.wikipedia.org"] = TimeSpan.FromSeconds(.35),
        ["upload.wikimedia.org"] = TimeSpan.FromSeconds(.5),
        ["web.archive.org"] = TimeSpan.FromSeconds(1),
    };
    static readonly Dictionary<string, DateTime> lastCall = [];
    static readonly SemaphoreSlim pace = new(1, 1);
    static readonly SemaphoreSlim single = new(1, 1);

    static async Task Wait(Uri u, CancellationToken ct)
    {
        if (!spacing.TryGetValue(u.Host, out var gap))
            return;
        await pace.WaitAsync(ct);
        try
        {
            var due = lastCall.GetValueOrDefault(u.Host) + gap - DateTime.UtcNow;
            if (due > TimeSpan.Zero)
                await Task.Delay(due, ct);
            lastCall[u.Host] = DateTime.UtcNow;
        }
        finally
        {
            pace.Release();
        }
    }

    // A service that keeps refusing is left alone for a while, so asking again cannot turn a
    // slowdown into a block, and callers fall back at once instead of waiting.
    static readonly System.Collections.Concurrent.ConcurrentDictionary<string, DateTime> resting = new();

    public static void Rest(string host, TimeSpan span) => resting[host] = DateTime.UtcNow + span;

    public static bool Resting(string host) =>
        resting.TryGetValue(host, out var until) && until > DateTime.UtcNow;

    static async Task<HttpResponseMessage> Send(
        Func<HttpRequestMessage> request,
        CancellationToken ct
    )
    {
        for (int attempt = 0; ; attempt++)
        {
            var message = request();
            var host = message.RequestUri!.Host;
            if (Resting(host))
                throw new HttpRequestException(
                    $"{host} asked us to slow down. It will be tried again after {resting[host].ToLocalTime():t}.",
                    null,
                    HttpStatusCode.TooManyRequests
                );
            // SEC asks automated clients to name a contact; an editor may add one in settings.
            if (SecContact.Length > 0 && host.EndsWith("sec.gov"))
                message.Headers.TryAddWithoutValidation("User-Agent", "RedStringNews/1.0 " + SecContact);
            // GDELT counts its interval from the previous answer, and answers can take many
            // seconds: one request at a time, and the interval starts when the answer is in.
            var alone = host == "api.gdeltproject.org";
            if (alone)
                await single.WaitAsync(ct);
            HttpResponseMessage res;
            try
            {
                await Wait(message.RequestUri!, ct);
                res = await web.SendAsync(message, HttpCompletionOption.ResponseContentRead, ct);
            }
            finally
            {
                if (alone)
                {
                    pace.Wait();
                    lastCall[host] = DateTime.UtcNow;
                    pace.Release();
                    single.Release();
                }
            }
            if (
                attempt < 2
                && (res.StatusCode == HttpStatusCode.TooManyRequests || (int)res.StatusCode >= 500)
            )
            {
                // Services say how long to back off; wait that long, within reason.
                var after = res.Headers.RetryAfter?.Delta
                    ?? (res.Headers.RetryAfter?.Date - DateTimeOffset.UtcNow)
                    ?? TimeSpan.FromSeconds(message.RequestUri!.Host.Contains("gdelt") ? 6.5 : 2 + attempt * 3);
                res.Dispose();
                await Task.Delay(TimeSpan.FromSeconds(Math.Clamp(after.TotalSeconds, 1, 12)), ct);
                continue;
            }
            if (!res.IsSuccessStatusCode)
            {
                if (res.StatusCode == HttpStatusCode.TooManyRequests)
                {
                    // As long as the service asks, at least a minute, never more than ten.
                    var asked = res.Headers.RetryAfter?.Delta ?? (res.Headers.RetryAfter?.Date - DateTimeOffset.UtcNow) ?? TimeSpan.FromMinutes(2);
                    Rest(host, TimeSpan.FromSeconds(Math.Clamp(asked.TotalSeconds, 60, 600)));
                }
                res.Dispose();
                throw new HttpRequestException($"{host} answered {(int)res.StatusCode}.", null, res.StatusCode);
            }
            return res;
        }
    }

    // Answers are reused for an hour: investigations look up the same people, pages and
    // pictures again and again, and every repeat would count against the services' limits.
    static readonly System.Collections.Concurrent.ConcurrentDictionary<string, (DateTime At, string Text)> answers = new();
    static readonly TimeSpan fresh = TimeSpan.FromHours(1);

    static string? Remembered(string key) =>
        answers.TryGetValue(key, out var a) && DateTime.UtcNow - a.At < fresh ? a.Text : null;

    static void Remember(string key, string text)
    {
        if (answers.Count >= 400)
            foreach (var old in answers.OrderBy(p => p.Value.At).Take(100).Select(p => p.Key).ToList())
                answers.TryRemove(old, out _);
        answers[key] = (DateTime.UtcNow, text);
    }

    static async Task<string> Get(string url, CancellationToken ct)
    {
        if (Remembered(url) is { } known)
            return known;
        using var res = await Send(() => new(HttpMethod.Get, url), ct);
        var text = await res.Content.ReadAsStringAsync(ct);
        if (text.Trim().Length > 0)
            Remember(url, text);
        return text;
    }

    static async Task<JsonNode> Json(string url, CancellationToken ct)
    {
        for (int attempt = 0; ; attempt++)
        {
            var text = await Get(url, ct);
            try
            {
                if (text.Trim().Length > 0 && JsonNode.Parse(text) is { } node)
                    return node;
            }
            catch (System.Text.Json.JsonException) when (attempt == 0) { }
            answers.TryRemove(url, out _);
            if (attempt > 0)
                throw new InvalidDataException("No usable answer from " + new Uri(url).Host + ".");
            await Task.Delay(1500, ct);
        }
    }

    static string E(string s) => Uri.EscapeDataString(s.Trim());

    static string S(JsonNode? n) => n?.ToString() ?? "";

    /// <summary>An array element, or null when the array is shorter. JsonArray throws instead.</summary>
    static JsonNode? At(JsonNode? n, int i) => n is JsonArray a && a.Count > i ? a[i] : null;

    // ---- Search --------------------------------------------------------------------

    /// <summary>
    /// General web search. Uses the Brave Search API when the editor has added a key, and
    /// DuckDuckGo's HTML results otherwise.
    /// </summary>
    public static async Task<List<WebHit>> Web(string query, string braveKey, CancellationToken ct)
    {
        var key = "web:" + query.Trim().ToLowerInvariant();
        if (Remembered(key) is { } known)
            return System.Text.Json.JsonSerializer.Deserialize<List<WebHit>>(known) ?? [];
        var found = await Search(query, braveKey, ct);
        if (found.Count > 0)
            Remember(key, System.Text.Json.JsonSerializer.Serialize(found));
        return found;
    }

    static async Task<List<WebHit>> Search(string query, string braveKey, CancellationToken ct)
    {
        if (braveKey.Length > 0)
        {
            try
            {
                using var res = await Send(
                    () =>
                    {
                        var r = new HttpRequestMessage(
                            HttpMethod.Get,
                            "https://api.search.brave.com/res/v1/web/search?count=10&q=" + E(query)
                        );
                        r.Headers.Add("X-Subscription-Token", braveKey);
                        r.Headers.Accept.ParseAdd("application/json");
                        return r;
                    },
                    ct
                );
                var json = JsonNode.Parse(await res.Content.ReadAsStringAsync(ct));
                var hits = (json?["web"]?["results"]?.AsArray() ?? [])
                    .Select(r => new WebHit(
                        Wire.Plain(S(r?["title"])),
                        S(r?["url"]),
                        Wire.Plain(S(r?["description"])),
                        S(r?["page_age"]),
                        S(r?["meta_url"]?["hostname"])
                    ))
                    .Where(h => h.Url.StartsWith("http"))
                    .ToList();
                if (hits.Count > 0)
                    return hits;
            }
            catch (HttpRequestException) { }
        }
        // DuckDuckGo has two keyless front ends. When one asks for a human check it is left
        // alone for half an hour and the other is tried; answering the check is not ours to do.
        HttpRequestException? refused = null;
        foreach (var (host, parse) in new (string, Func<string, List<WebHit>>)[]
        {
            ("html.duckduckgo.com", ParseDuckDuckGo),
            ("lite.duckduckgo.com", ParseDuckDuckGoLite),
        })
        {
            try
            {
                using var answer = await Send(
                    () =>
                        new(HttpMethod.Post, $"https://{host}/{(host.StartsWith("lite") ? "lite" : "html")}/")
                        {
                            Content = new FormUrlEncodedContent(
                                new Dictionary<string, string> { ["q"] = query, ["kl"] = "wt-wt" }
                            ),
                        },
                    ct
                );
                var html = await answer.Content.ReadAsStringAsync(ct);
                var found = parse(html);
                if (found.Count > 0 || !Challenged(html))
                    return found;
                Rest(host, TimeSpan.FromMinutes(30));
                refused = new HttpRequestException("DuckDuckGo asked for a human check.");
            }
            catch (HttpRequestException e)
            {
                refused = e;
            }
        }
        throw new HttpRequestException(
            (refused?.Message ?? "Web search failed.")
                + " Searching again later should work, or add a Brave Search key under Source wire → Web research."
        );
    }

    static bool Challenged(string html) =>
        html.Contains("anomaly", StringComparison.OrdinalIgnoreCase)
        || html.Contains("challenge-form", StringComparison.OrdinalIgnoreCase);

    public static List<WebHit> ParseDuckDuckGoLite(string html)
    {
        var hits = new List<WebHit>();
        foreach (var block in Regex.Split(html, @"(?=<a[^>]*class=['""]result-link['""])").Skip(1))
        {
            var link = Regex.Match(block, @"href=""([^""]+)""[^>]*class=['""]result-link['""][^>]*>(.*?)</a>", RegexOptions.Singleline);
            if (!link.Success)
                link = Regex.Match(block, @"class=['""]result-link['""][^>]*href=""([^""]+)""[^>]*>(.*?)</a>", RegexOptions.Singleline);
            if (!link.Success)
                continue;
            var href = WebUtility.HtmlDecode(link.Groups[1].Value);
            if (href.StartsWith("//"))
                href = "https:" + href;
            var redirect = Regex.Match(href, @"[?&]uddg=([^&]+)");
            if (redirect.Success)
                href = Uri.UnescapeDataString(redirect.Groups[1].Value);
            if (
                !Uri.TryCreate(href, UriKind.Absolute, out var url)
                || url.Scheme is not ("http" or "https")
                || url.Host.EndsWith("duckduckgo.com")
            )
                continue;
            var snippet = Regex.Match(block, @"class=['""]result-snippet['""][^>]*>(.*?)</td>", RegexOptions.Singleline);
            hits.Add(new(Wire.Plain(link.Groups[2].Value), url.AbsoluteUri, Wire.Plain(snippet.Groups[1].Value), "", url.Host.Replace("www.", "")));
        }
        return hits.DistinctBy(h => h.Url).Take(10).ToList();
    }

    public static List<WebHit> ParseDuckDuckGo(string html)
    {
        var hits = new List<WebHit>();
        var blocks = Regex.Split(html, @"(?=<a[^>]*class=""result__a"")");
        foreach (var block in blocks.Skip(1))
        {
            var link = Regex.Match(block, @"class=""result__a""[^>]*href=""([^""]+)""[^>]*>(.*?)</a>", RegexOptions.Singleline);
            if (!link.Success)
                continue;
            var href = WebUtility.HtmlDecode(link.Groups[1].Value);
            if (href.StartsWith("//"))
                href = "https:" + href;
            var redirect = Regex.Match(href, @"[?&]uddg=([^&]+)");
            if (redirect.Success)
                href = Uri.UnescapeDataString(redirect.Groups[1].Value);
            if (
                !Uri.TryCreate(href, UriKind.Absolute, out var url)
                || url.Scheme is not ("http" or "https")
                || url.Host.EndsWith("duckduckgo.com")
            )
                continue;
            var snippet = Regex.Match(block, @"class=""result__snippet""[^>]*>(.*?)</a>", RegexOptions.Singleline);
            hits.Add(
                new(
                    Wire.Plain(link.Groups[2].Value),
                    url.AbsoluteUri,
                    Wire.Plain(snippet.Groups[1].Value),
                    "",
                    url.Host.Replace("www.", "")
                )
            );
        }
        return hits.DistinctBy(h => h.Url).Take(10).ToList();
    }

    /// <summary>Encyclopedia articles matching a query, for when general search is unavailable.</summary>
    public static async Task<List<WebHit>> Encyclopedia(string query, CancellationToken ct)
    {
        var json = await Json(
            "https://en.wikipedia.org/w/api.php?action=query&list=search&srlimit=8&srprop=snippet|timestamp&format=json&srsearch=" + E(query),
            ct
        );
        return (json["query"]?["search"]?.AsArray() ?? [])
            .Select(r => new WebHit(
                S(r?["title"]),
                "https://en.wikipedia.org/wiki/" + Uri.EscapeDataString(S(r?["title"]).Replace(' ', '_')),
                Wire.Plain(S(r?["snippet"])),
                S(r?["timestamp"]) is { Length: >= 10 } t ? t[..10] : "",
                "en.wikipedia.org"
            ))
            .ToList();
    }

    /// <summary>Worldwide news coverage from the GDELT index, newest first.</summary>
    public static async Task<List<WebHit>> News(string query, CancellationToken ct)
    {
        // GDELT refuses most punctuation, and an exact phrase only helps for a short name.
        var words = Regex.Replace(query, @"[^\p{L}\p{N}\s'-]", " ").Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var terms = query.Contains('"') ? query
            : words.Length is > 1 and <= 3 ? $"\"{string.Join(' ', words)}\""
            : string.Join(' ', words.Take(8));
        var json = await Json(
            "https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=json&maxrecords=15&sort=datedesc&timespan=3m&query="
                + E(terms + " sourcelang:english"),
            ct
        );
        return (json["articles"]?.AsArray() ?? [])
            .Select(a => new WebHit(
                Wire.Plain(S(a?["title"])),
                S(a?["url"]),
                S(a?["sourcecountry"]),
                Stamp(S(a?["seendate"])),
                S(a?["domain"])
            ))
            .Where(h => h.Url.StartsWith("http"))
            .ToList();
    }

    static string Stamp(string gdelt) =>
        gdelt.Length >= 8 ? $"{gdelt[..4]}-{gdelt[4..6]}-{gdelt[6..8]}" : gdelt;

    // ---- Pages ---------------------------------------------------------------------

    public sealed record Page(string Title, string Url, string Body, string Date, string Image);

    /// <summary>Read a public web page as plain article text.</summary>
    public static async Task<Page> Open(string address, CancellationToken ct)
    {
        var url = Desk.WebUrl(address.Trim());
        if (await Document(url, ct) is { } document)
            return document;
        if (url.Host is "en.wikipedia.org" or "en.m.wikipedia.org" && url.AbsolutePath.StartsWith("/wiki/"))
        {
            var article = await WikipediaPage(Uri.UnescapeDataString(url.AbsolutePath[6..]).Replace('_', ' '), ct);
            if (article != null)
                return article;
        }
        try
        {
            using var res = await Send(() => new(HttpMethod.Get, url), ct);
            return await Read(res, url, ct);
        }
        catch (HttpRequestException refused) when (Regex.IsMatch(refused.Message, "answered (401|403|429|451)|slow down"))
        {
            // Many publishers turn away anything that is not a browser. The Wayback Machine's
            // copy of the same page is a fair stand-in, and is labelled as one.
            try
            {
                var copy = $"https://web.archive.org/web/{DateTime.UtcNow.Year}id_/{url.AbsoluteUri}";
                using var res = await Send(() => new(HttpMethod.Get, copy), ct);
                var page = await Read(res, url, ct);
                return page with
                {
                    Title = page.Title + " (Wayback Machine copy)",
                    Url = url.AbsoluteUri,
                };
            }
            catch (Exception e) when (e is HttpRequestException or InvalidDataException && !ct.IsCancellationRequested)
            {
                throw new HttpRequestException(refused.Message + " No archived copy could be read either.");
            }
        }
    }

    /// <summary>
    /// The full text behind document viewers that are pictures of pages in a browser:
    /// DocumentCloud's text layer and the Internet Archive's OCR text.
    /// </summary>
    static async Task<Page?> Document(Uri url, CancellationToken ct)
    {
        try
        {
            var cloud = Regex.Match(url.AbsoluteUri, @"documentcloud\.org/documents/(\d+)");
            if (cloud.Success)
            {
                var meta = await Json($"https://api.www.documentcloud.org/api/documents/{cloud.Groups[1].Value}/", ct);
                var text = await Get($"{S(meta["asset_url"])}documents/{cloud.Groups[1].Value}/{S(meta["slug"])}.txt", ct);
                return new(S(meta["title"]), url.AbsoluteUri, Clean(text), S(meta["created_at"]), "");
            }
            var archive = Regex.Match(url.AbsoluteUri, @"archive\.org/details/([^/?#]+)");
            if (archive.Success)
            {
                var id = archive.Groups[1].Value;
                var meta = await Json($"https://archive.org/metadata/{id}", ct);
                var file = (meta["files"]?.AsArray() ?? [])
                    .Select(f => S(f?["name"]))
                    .Where(n => n.EndsWith(".txt", StringComparison.OrdinalIgnoreCase))
                    .OrderByDescending(n => n.EndsWith("_djvu.txt"))
                    .FirstOrDefault();
                var title = S(meta["metadata"]?["title"]);
                var description = Wire.Plain(S(meta["metadata"]?["description"]));
                var text = file == null ? description : await Get($"https://archive.org/download/{id}/{Uri.EscapeDataString(file)}", ct);
                if (text.Trim().Length < 50)
                    return null;
                return new(title.Length > 0 ? title : id, url.AbsoluteUri, Clean(text), S(meta["metadata"]?["date"]), "");
            }
        }
        catch (Exception e) when (e is HttpRequestException or InvalidDataException && !ct.IsCancellationRequested) { }
        return null;
    }

    static string Clean(string text)
    {
        text = Regex.Replace(text.Replace("\r", ""), @"[ \t]+", " ");
        text = Regex.Replace(text, @"\n{3,}", "\n\n").Trim();
        return text[..Math.Min(text.Length, 60000)];
    }

    static async Task<Page> Read(HttpResponseMessage res, Uri url, CancellationToken ct)
    {
        var type = res.Content.Headers.ContentType?.MediaType ?? "";
        var final = res.RequestMessage?.RequestUri ?? url;
        if (final.Host == "web.archive.org")
            final = url;
        var raw = await res.Content.ReadAsByteArrayAsync(ct);
        // Reports, filings and court records are often PDFs.
        if (type == "application/pdf" || raw.AsSpan().StartsWith("%PDF"u8))
            return Pdf(raw, final);
        if (type.Length > 0 && !type.Contains("html") && !type.Contains("xml") && !type.StartsWith("text/"))
            throw new InvalidDataException($"That address is {type}, not a readable page.");
        var html = System.Text.Encoding.UTF8.GetString(raw);
        string Meta(params string[] names)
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
        var title = Meta("og:title", "twitter:title");
        if (title.Length == 0)
            title = Wire.Plain(Regex.Match(html, @"<title[^>]*>(.*?)</title>", RegexOptions.Singleline | RegexOptions.IgnoreCase).Groups[1].Value);
        var date = Meta("article:published_time", "datePublished", "date", "dc.date", "pubdate");
        date = DateTimeOffset.TryParse(date, out var d)
            ? d.UtcDateTime.ToString("O")
            : DateTime.UtcNow.ToString("O");
        var image = Meta("og:image", "twitter:image");
        if (image.Length > 0 && Uri.TryCreate(final, image, out var absolute))
            image = absolute.AbsoluteUri;
        var body = Wire.Readable(html);
        if (body.Length < 50)
        {
            var description = Meta("og:description", "description");
            body = description.Length >= 50 ? description : throw new InvalidDataException("This page has no readable text.");
        }
        return new(
            title.Length > 0 ? title : final.Host,
            final.AbsoluteUri,
            body,
            date,
            image
        );
    }

    static Page Pdf(byte[] bytes, Uri url)
    {
        using var document = UglyToad.PdfPig.PdfDocument.Open(bytes);
        var text = new StringBuilder();
        foreach (var page in document.GetPages().Take(60))
        {
            var words = UglyToad.PdfPig.DocumentLayoutAnalysis.TextExtractor.ContentOrderTextExtractor.GetText(page);
            text.AppendLine(Regex.Replace(words, @"[ \t]+", " ").Trim());
            if (text.Length > 18000)
                break;
        }
        var body = Regex.Replace(text.ToString(), @"\n{3,}", "\n\n").Trim();
        if (body.Length < 50)
            throw new InvalidDataException("This PDF has no text layer. It may be a scan.");
        var title = document.Information.Title;
        if (string.IsNullOrWhiteSpace(title))
            title = Uri.UnescapeDataString(Path.GetFileNameWithoutExtension(url.AbsolutePath)).Replace('_', ' ').Replace('-', ' ');
        return new(
            title.Trim() + " (PDF)",
            url.AbsoluteUri,
            body[..Math.Min(body.Length, 18000)],
            DateTime.UtcNow.ToString("O"),
            ""
        );
    }

    // ---- Reference works -----------------------------------------------------------

    /// <summary>The best-matching English Wikipedia article as plain text.</summary>
    public static async Task<Page?> Wikipedia(string subject, CancellationToken ct)
    {
        var found = await Json(
            "https://en.wikipedia.org/w/api.php?action=query&list=search&srlimit=1&format=json&srsearch=" + E(subject),
            ct
        );
        var title = S(At(found["query"]?["search"], 0)?["title"]);
        return title.Length == 0 ? null : await WikipediaPage(title, ct);
    }

    /// <summary>One English Wikipedia article by title, as clean plain text.</summary>
    public static async Task<Page?> WikipediaPage(string title, CancellationToken ct)
    {
        var json = await Json(
            "https://en.wikipedia.org/w/api.php?action=query&prop=extracts|pageimages&explaintext=1&exsectionformat=plain&redirects=1&piprop=original&format=json&titles="
                + E(title),
            ct
        );
        var page = json["query"]?["pages"]?.AsObject().FirstOrDefault().Value;
        var text = S(page?["extract"]);
        if (text.Length == 0)
            return null;
        text = Regex.Replace(text, @"\n{2,}", "\n");
        title = S(page?["title"]) is { Length: > 0 } resolved ? resolved : title;
        return new(
            title + " — Wikipedia",
            "https://en.wikipedia.org/wiki/" + Uri.EscapeDataString(title.Replace(' ', '_')),
            text[..Math.Min(text.Length, 18000)],
            DateTime.UtcNow.ToString("O"),
            S(page?["original"]?["source"])
        );
    }

    static readonly (string Id, string Name)[] facts =
    [
        ("P31", "Is a"),
        ("P106", "Occupation"),
        ("P39", "Position held"),
        ("P108", "Employer"),
        ("P102", "Political party"),
        ("P463", "Member of"),
        ("P27", "Citizenship"),
        ("P569", "Born"),
        ("P19", "Birthplace"),
        ("P570", "Died"),
        ("P69", "Educated at"),
        ("P26", "Spouse"),
        ("P22", "Father"),
        ("P25", "Mother"),
        ("P17", "Country"),
        ("P131", "Located in"),
        ("P159", "Headquarters"),
        ("P571", "Founded"),
        ("P576", "Dissolved"),
        ("P112", "Founded by"),
        ("P169", "Chief executive"),
        ("P488", "Chair"),
        ("P35", "Head of state"),
        ("P6", "Head of government"),
        ("P127", "Owned by"),
        ("P749", "Parent organization"),
        ("P355", "Subsidiary"),
        ("P452", "Industry"),
        ("P1128", "Employees"),
        ("P2139", "Revenue"),
        ("P1082", "Population"),
        ("P625", "Coordinates"),
        ("P856", "Website"),
    ];

    /// <summary>Structured facts for the best Wikidata match.</summary>
    public static async Task<Entity?> Profile(string subject, CancellationToken ct)
    {
        var found = await Json(
            "https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=1&format=json&search=" + E(subject),
            ct
        );
        var id = S(At(found["search"], 0)?["id"]);
        return id.Length == 0 ? null : await Describe(id, ct);
    }

    static async Task<Entity> Describe(string id, CancellationToken ct)
    {
        var json = await Json(
            $"https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels|descriptions|claims&languages=en&format=json&ids={id}",
            ct
        );
        var entity = json["entities"]![id]!;
        var claims = entity["claims"]?.AsObject();
        var rows = new List<(string Name, List<string> Values)>();
        var wanted = new HashSet<string>();
        foreach (var (pid, name) in facts)
        {
            if (claims?[pid] is not JsonArray list)
                continue;
            var values = new List<string>();
            foreach (var claim in list.Where(c => S(c?["rank"]) != "deprecated").Take(6))
            {
                var data = claim?["mainsnak"]?["datavalue"];
                var value = data?["value"];
                var text = S(data?["type"]) switch
                {
                    "wikibase-entityid" => "@" + S(value?["id"]),
                    "time" => Date(S(value?["time"])),
                    "quantity" => S(value?["amount"]).TrimStart('+')
                        + (S(value?["unit"]) is var unit && unit.Contains("/entity/Q")
                            ? " @" + unit[(unit.LastIndexOf('/') + 1)..]
                            : ""),
                    "globecoordinate" => $"{value?["latitude"]}, {value?["longitude"]}",
                    "monolingualtext" => S(value?["text"]),
                    "string" => S(value),
                    _ => "",
                };
                // A held position or employer reads better with its dates.
                var qualifiers = claim?["qualifiers"]?.AsObject();
                var from = Date(S(At(qualifiers?["P580"], 0)?["datavalue"]?["value"]?["time"]));
                var to = Date(S(At(qualifiers?["P582"], 0)?["datavalue"]?["value"]?["time"]));
                if (from.Length > 0 || to.Length > 0)
                    text += $" ({from}–{to})";
                foreach (Match m in Regex.Matches(text, @"@(Q\d+)"))
                    wanted.Add(m.Groups[1].Value);
                if (text.Length > 0)
                    values.Add(text);
            }
            if (values.Count > 0)
                rows.Add((name, values));
        }
        var labels = await Labels(wanted, ct);
        var label = S(entity["labels"]?["en"]?["value"]);
        var description = S(entity["descriptions"]?["en"]?["value"]);
        var lines = new StringBuilder($"{label}: {description}.\n");
        foreach (var (name, values) in rows)
            lines.AppendLine(
                name
                    + ": "
                    + string.Join(
                        "; ",
                        values.Select(v => Regex.Replace(v, @"@(Q\d+)", m => labels.GetValueOrDefault(m.Groups[1].Value, m.Groups[1].Value)))
                    )
            );
        string File(string pid) => S(At(claims?[pid], 0)?["mainsnak"]?["datavalue"]?["value"]);
        return new(id, label, description, lines.ToString().Trim(), File("P18"), File("P154"));
    }

    static string Date(string wikidata)
    {
        var m = Regex.Match(wikidata, @"^[+-]?(\d{4})-(\d{2})-(\d{2})");
        if (!m.Success)
            return "";
        return m.Groups[2].Value == "00" ? m.Groups[1].Value
            : m.Groups[3].Value == "00" ? $"{m.Groups[1].Value}-{m.Groups[2].Value}"
            : $"{m.Groups[1].Value}-{m.Groups[2].Value}-{m.Groups[3].Value}";
    }

    static async Task<Dictionary<string, string>> Labels(IEnumerable<string> ids, CancellationToken ct)
    {
        var labels = new Dictionary<string, string>();
        foreach (var batch in ids.Chunk(50))
        {
            var json = await Json(
                "https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels&languages=en&format=json&ids=" + string.Join("|", batch),
                ct
            );
            foreach (var (key, value) in json["entities"]?.AsObject() ?? [])
                if (S(value?["labels"]?["en"]?["value"]) is { Length: > 0 } l)
                    labels[key] = l;
        }
        return labels;
    }

    /// <summary>Where a place is, according to OpenStreetMap.</summary>
    public static async Task<string> Place(string name, CancellationToken ct)
    {
        var json = await Json(
            "https://nominatim.openstreetmap.org/search?format=jsonv2&limit=3&q=" + E(name),
            ct
        );
        var rows = (json.AsArray())
            .Select(p => $"{S(p?["display_name"])} ({S(p?["addresstype"])}, {S(p?["type"])}) at {S(p?["lat"])}, {S(p?["lon"])}")
            .ToArray();
        return rows.Length == 0
            ? "No place found by that name."
            : string.Join("\n", rows) + "\nMap data © OpenStreetMap contributors.";
    }

    /// <summary>Registration record for a domain name (RDAP).</summary>
    public static async Task<Page> Domain(string address, CancellationToken ct)
    {
        var host = address.Trim();
        if (Uri.TryCreate(host, UriKind.Absolute, out var u))
            host = u.Host;
        host = host.Trim('/').ToLowerInvariant();
        if (host.StartsWith("www."))
            host = host[4..];
        if (!Regex.IsMatch(host, @"^[a-z0-9-]+(\.[a-z0-9-]+)+$"))
            throw new ArgumentException("Give a domain name such as example.com.");
        var json = await Json("https://rdap.org/domain/" + host, ct);
        var lines = new List<string> { "Domain: " + host };
        foreach (var e in json["events"]?.AsArray() ?? [])
        {
            var action = S(e?["eventAction"]);
            var when = S(e?["eventDate"]);
            if (action.Length > 0 && when.Length >= 10)
                lines.Add($"{char.ToUpper(action[0]) + action[1..]}: {when[..10]}");
        }
        foreach (var entity in json["entities"]?.AsArray() ?? [])
        {
            var roles = string.Join(", ", (entity?["roles"]?.AsArray() ?? []).Select(S));
            var card = At(entity?["vcardArray"], 1) as JsonArray;
            var name = At(card?.FirstOrDefault(f => S(At(f, 0)) is "fn" or "org"), 3);
            if (S(name).Length > 0 && !S(name).Contains("REDACTED", StringComparison.OrdinalIgnoreCase))
                lines.Add($"{roles}: {S(name)}");
        }
        var status = (json["status"]?.AsArray() ?? []).Select(S).ToArray();
        if (status.Length > 0)
            lines.Add("Status: " + string.Join(", ", status));
        var ns = (json["nameservers"]?.AsArray() ?? []).Select(n => S(n?["ldhName"]).ToLowerInvariant()).ToArray();
        if (ns.Length > 0)
            lines.Add("Name servers: " + string.Join(", ", ns));
        return new(
            "Domain registration record for " + host,
            "https://rdap.org/domain/" + host,
            string.Join("\n", lines),
            DateTime.UtcNow.ToString("O"),
            ""
        );
    }

    /// <summary>
    /// The bytes of a public page as served now, with its media type, through the same guarded
    /// client research uses (public addresses only, size-capped).
    /// </summary>
    public static async Task<(byte[] Bytes, string MediaType)> Raw(string url, CancellationToken ct)
    {
        using var res = await Send(() => new(HttpMethod.Get, url), ct);
        res.EnsureSuccessStatusCode();
        return (await res.Content.ReadAsByteArrayAsync(ct), res.Content.Headers.ContentType?.MediaType ?? "");
    }

    /// <summary>When the Internet Archive first and last saw an address.</summary>
    public static async Task<string> Archive(string address, CancellationToken ct)
    {
        var target = address.Trim();
        string Cdx(int limit) =>
            "https://web.archive.org/cdx/search/cdx?output=json&fl=timestamp,original,statuscode&filter=statuscode:200&limit="
            + limit
            + "&url="
            + E(target);
        var first = JsonNode.Parse(await Get(Cdx(1), ct))?.AsArray();
        var last = JsonNode.Parse(await Get(Cdx(-1), ct))?.AsArray();
        if (first is not { Count: > 1 })
            return "The Internet Archive has no capture of that address.";
        string When(JsonNode? row)
        {
            var t = S(At(row, 0));
            return t.Length >= 8 ? $"{t[..4]}-{t[4..6]}-{t[6..8]}" : t;
        }
        string Link(JsonNode? row) => $"https://web.archive.org/web/{S(At(row, 0))}/{S(At(row, 1))}";
        var lines = new List<string>
        {
            $"First capture: {When(first[1])} · {Link(first[1])}",
        };
        if (last is { Count: > 1 })
            lines.Add($"Latest capture: {When(last[^1])} · {Link(last[^1])}");
        lines.Add("Open a capture link to read the page as it was then.");
        return string.Join("\n", lines);
    }

    // ---- Imagery -------------------------------------------------------------------

    /// <summary>
    /// Freely licensed candidate images of a subject: Wikidata's own image first, then
    /// Wikimedia Commons, then Openverse. Openverse is skipped for people, because a search
    /// by name finds strangers.
    /// </summary>
    public static async Task<List<Picture>> Pictures(
        string subject,
        string kind,
        string context,
        CancellationToken ct,
        List<string>? problems = null
    )
    {
        var found = new List<Picture>();
        async Task Try(Func<Task<IEnumerable<Picture>>> source)
        {
            try
            {
                found.AddRange(await source());
            }
            catch (Exception e) when (e is HttpRequestException or InvalidDataException or System.Text.Json.JsonException or TaskCanceledException && !ct.IsCancellationRequested)
            {
                problems?.Add(e.Message);
            }
        }
        await Try(async () =>
        {
            Entity? entity;
            try
            {
                entity = await Match(subject, context, ct);
            }
            catch (HttpRequestException busy) when (!ct.IsCancellationRequested)
            {
                // Wikidata is throttling; Wikipedia's article on the same subject, held to the
                // same namesake checks, carries the same lead picture.
                problems?.Add(busy.Message);
                return await WikipediaLead(subject, context, ct);
            }
            if (entity == null)
                return [];
            var file = entity.Image.Length > 0 ? entity.Image : kind == "organization" ? entity.Logo : "";
            if (file.Length == 0)
                return [];
            return (await Commons("titles=" + E("File:" + file), ct))
                .Select(p => p with { Origin = "Wikidata · " + entity.Description });
        });
        subject = Bare(subject);
        await Try(async () =>
            await Commons(
                "generator=search&gsrnamespace=6&gsrlimit=10&gsrsearch=" + E(subject + " filetype:bitmap"),
                ct
            )
        );
        if (kind != "person")
            await Try(() => Openverse(subject, ct));
        return found.DistinctBy(p => p.Url).Take(18).ToList();
    }

    /// <summary>
    /// The Wikidata entity this story means. A namesake is rejected: the entity's label and
    /// description must cover the whole name, and when the label alone is the name, the
    /// description must share a word with the story ("river in Michigan" for a Michigan story,
    /// not "river in Georgia").
    /// </summary>
    public static async Task<Entity?> Match(string subject, string context, CancellationToken ct)
    {
        subject = Bare(subject);
        var found = await Json(
            "https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=5&format=json&search=" + E(subject),
            ct
        );
        int checkedFacts = 0;
        foreach (var hit in found["search"]?.AsArray() ?? [])
        {
            string label = S(hit?["label"]), description = S(hit?["description"]);
            if (!Covers(label, description, subject))
                continue;
            if (Fits(label, description, subject, context))
                return await Describe(S(hit?["id"]), ct);
            // A short description ("American politician") can hide the match; the record's
            // facts ("Governor of Michigan") settle it.
            if (checkedFacts++ < 3)
            {
                var entity = await Describe(S(hit?["id"]), ct);
                if (Fits(label, entity.Facts, subject, context))
                    return entity;
            }
        }
        return null;
    }

    /// <summary>
    /// The lead picture of the Wikipedia article this story means, for when Wikidata is busy.
    /// The article's title and short description must pass the same namesake checks, with its
    /// opening sentences standing in for Wikidata's facts.
    /// </summary>
    static async Task<IEnumerable<Picture>> WikipediaLead(string subject, string context, CancellationToken ct)
    {
        subject = Bare(subject);
        var json = await Json(
            "https://en.wikipedia.org/w/api.php?action=query&format=json&redirects=1&generator=search&gsrlimit=5&prop=pageimages|description|extracts&piprop=name&exintro=1&explaintext=1&exsentences=3&exlimit=5&gsrsearch="
                + E(subject),
            ct
        );
        var pages = (json["query"]?["pages"]?.AsObject() ?? [])
            .Select(p => p.Value)
            .OrderBy(p => p?["index"]?.GetValue<int>() ?? 99);
        foreach (var page in pages)
        {
            string label = S(page?["title"]), description = S(page?["description"]), image = S(page?["pageimage"]);
            if (!Covers(label, description, subject))
                continue;
            if (!Fits(label, description, subject, context) && !Fits(label, description + " " + S(page?["extract"]), subject, context))
                continue;
            if (image.Length == 0)
                return [];
            return (await Commons("titles=" + E("File:" + image), ct))
                .Select(p => p with { Origin = "Wikipedia · " + (description.Length > 0 ? description : label) });
        }
        return [];
    }

    /// <summary>A name without a parenthetical abbreviation: "Agency (EPA)" is "Agency".</summary>
    public static string Bare(string name) => Regex.Replace(name, @"\s*\([^)]*\)", "").Trim();

    // Words that every country, person or record shares, which prove nothing about a match.
    static readonly HashSet<string> generic = new(
        "united states america american human country national government state city county public people person organization company male female".Split(' ')
    );

    static bool Covers(string label, string description, string subject)
    {
        var name = Index.Terms(Bare(subject));
        var titled = Index.Terms(label);
        var described = Index.Terms(description);
        return name.Count > 0
            && titled.Overlaps(name)
            && name.All(t => titled.Contains(t) || described.Contains(t));
    }

    public static bool Fits(string label, string description, string subject, string context)
    {
        if (!Covers(label, description, subject))
            return false;
        var name = Index.Terms(Bare(subject));
        if (context.Trim().Length == 0 || !name.All(Index.Terms(label).Contains))
            return true;
        var story = Index.Terms(context);
        story.ExceptWith(name);
        story.ExceptWith(generic);
        return Index.Terms(description).Except(name).Any(story.Contains);
    }

    static async Task<IEnumerable<Picture>> Commons(string selector, CancellationToken ct)
    {
        var json = await Json(
            "https://commons.wikimedia.org/w/api.php?action=query&format=json&prop=imageinfo&iiprop=url|mime|extmetadata&iiurlwidth=960&iiextmetadatafilter=Artist|LicenseShortName|ObjectName&"
                + selector,
            ct
        );
        var pages = json["query"]?["pages"]?.AsObject();
        if (pages == null)
            return [];
        var list = new List<(int Order, Picture Picture)>();
        foreach (var (_, page) in pages)
        {
            var info = At(page?["imageinfo"], 0);
            var mime = S(info?["mime"]);
            if (info == null || !mime.StartsWith("image/"))
                continue;
            var meta = info["extmetadata"];
            string M(string key) => Wire.Plain(S(meta?[key]?["value"]));
            var title = M("ObjectName");
            if (title.Length == 0)
                title = Path.GetFileNameWithoutExtension(S(page?["title"]).Replace("File:", ""));
            var thumb = S(info["thumburl"]);
            list.Add(
                (
                    page?["index"]?.GetValue<int>() ?? 0,
                    new(
                        S(info["url"]),
                        thumb.Length > 0 ? thumb : S(info["url"]),
                        title,
                        M("Artist"),
                        M("LicenseShortName"),
                        S(info["descriptionurl"]),
                        "Wikimedia Commons"
                    )
                )
            );
        }
        return list.OrderBy(p => p.Order).Select(p => p.Picture);
    }

    static async Task<IEnumerable<Picture>> Openverse(string subject, CancellationToken ct)
    {
        var json = await Json(
            "https://api.openverse.org/v1/images/?page_size=10&mature=false&license_type=commercial&q=" + E(subject),
            ct
        );
        return (json["results"]?.AsArray() ?? [])
            .Select(r => new Picture(
                S(r?["url"]),
                S(r?["thumbnail"]) is { Length: > 0 } t ? t : S(r?["url"]),
                Wire.Plain(S(r?["title"])),
                S(r?["creator"]),
                $"CC {S(r?["license"]).ToUpperInvariant()} {S(r?["license_version"])}".Replace("CC PDM", "Public domain").Replace("CC CC0", "CC0").Trim(),
                S(r?["foreign_landing_url"]),
                "Openverse · " + S(r?["source"])
            ))
            .Where(p => p.Url.StartsWith("http"));
    }

    /// <summary>The lead image a publisher set for one of its pages. Rights stay with them.</summary>
    public static async Task<Picture?> LeadImage(Article source, CancellationToken ct)
    {
        var page = await Open(source.Url, ct);
        return page.Image.StartsWith("http")
            ? new(page.Image, page.Image, source.Title, source.Domain, "Publisher's image, rights reserved", source.Url, source.Domain)
            : null;
    }

    /// <summary>Saves an image under media/ by content hash. Only real image files are kept.</summary>
    public static async Task<string> Download(Picture picture, string root, CancellationToken ct)
    {
        byte[] bytes;
        try
        {
            bytes = await Bytes(picture.Thumb, ct);
        }
        catch (HttpRequestException) when (picture.Url.Length > 0 && picture.Url != picture.Thumb)
        {
            bytes = await Bytes(picture.Url, ct);
        }
        var ext = Sniff(bytes) ?? throw new InvalidDataException("That address did not return a picture.");
        var folder = Path.Combine(root, "media");
        Directory.CreateDirectory(folder);
        var path = Path.Combine(folder, Convert.ToHexString(SHA256.HashData(bytes)) + ext);
        if (!File.Exists(path))
            await File.WriteAllBytesAsync(path, bytes, ct);
        return path;
    }

    /// <summary>Raw bytes of a picture, through the same public-internet-only client.</summary>
    public static async Task<byte[]> Bytes(string url, CancellationToken ct)
    {
        using var res = await Send(() => new(HttpMethod.Get, Desk.WebUrl(url)), ct);
        return await res.Content.ReadAsByteArrayAsync(ct);
    }

    public static string? Sniff(byte[] b) =>
        b.Length < 12 ? null
        : b[0] == 0xFF && b[1] == 0xD8 ? ".jpg"
        : b[0] == 0x89 && b[1] == 0x50 && b[2] == 0x4E && b[3] == 0x47 ? ".png"
        : b[0] == 'G' && b[1] == 'I' && b[2] == 'F' ? ".gif"
        : b[0] == 'R' && b[1] == 'I' && b[2] == 'F' && b[3] == 'F' && b[8] == 'W' && b[9] == 'E' && b[10] == 'B' && b[11] == 'P' ? ".webp"
        : null;

    /// <summary>
    /// The image to pin automatically, or null when nothing is a safe match. Wikidata's own
    /// image wins, since its entity was matched to the story. People get nothing else: a
    /// search by name finds strangers. Other subjects may take a collection picture whose
    /// title mentions something from the story besides the name.
    /// </summary>
    public static Picture? Best(IReadOnlyList<Picture> candidates, string kind, string subject, string context) =>
        Ranked(candidates, kind, subject, context).FirstOrDefault();

    /// <summary>Safe automatic choices, best first. See <see cref="Best"/>.</summary>
    public static IEnumerable<Picture> Ranked(IReadOnlyList<Picture> candidates, string kind, string subject, string context)
    {
        static bool Encyclopedic(Picture p) => p.Origin.StartsWith("Wikidata") || p.Origin.StartsWith("Wikipedia");
        foreach (var p in candidates.Where(Encyclopedic))
            yield return p;
        // A person's name finds strangers, and an agency's name finds other agencies.
        if (kind is "person" or "organization")
            yield break;
        var name = Index.Terms(Bare(subject));
        var story = Index.Terms(context);
        story.ExceptWith(name);
        story.ExceptWith(generic);
        foreach (
            var p in candidates.Where(p =>
                !Encyclopedic(p)
                && !p.License.Contains("rights reserved", StringComparison.OrdinalIgnoreCase)
                && (kind is "thing" or "event" || !p.Origin.StartsWith("Openverse"))
                && Index.Terms(p.Title).Except(name).Any(story.Contains)
            )
        )
            yield return p;
    }
}
