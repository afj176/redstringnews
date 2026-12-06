using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace Newsroom;

/// <summary>A source's track record over the last 400 days (scores.md 2).</summary>
public sealed record Record(long Feed)
{
    public int Stories { get; init; }
    public int Today { get; init; }
    public double Own { get; init; }
    public double[] Months { get; init; } = [.. Enumerable.Repeat(-1.0, 12)];
    public int First { get; init; }
    public int Held { get; init; }
    public long CopiedFrom { get; init; }
    public (double Share, int Count) Recent { get; init; }
    public (double Share, int Count) Before { get; init; }
    public (double Share, int Count) Month { get; init; }
}

/// <summary>Something the wire noticed about a source (scores.md 3).</summary>
public sealed record Alert(string Kind, string Key, long Feed, string Title, string Detail, string Action);

/// <summary>A research source's tile (scores.md 4.2).</summary>
public sealed record ResearchTile(string Name, string Dot, string Line1, string Line2)
{
    public string[] Tools { get; init; } = [];
    public int Week { get; init; }
}

/// <summary>A site the followed sources keep linking to (scores.md 5).</summary>
public sealed record Cited(string Host, int Feeds, int Links, string Url);

/// <summary>Everything the Sources and Stories tabs show about sources, computed at once (scores.md 1.6).</summary>
public sealed class ScoreBoard
{
    public List<Feed> Feeds { get; init; } = [];
    public Dictionary<long, Record> Records { get; init; } = [];
    public List<Alert> Alerts { get; init; } = [];
    public List<ResearchTile> Research { get; init; } = [];
    public List<Call> Calls { get; init; } = [];
    public int Today { get; init; }
    public string LastOk { get; init; } = "";
    public DateTime Built { get; init; }
    public TimeSpan Offset { get; init; }

    /// <summary>Alerts that ask for a look: all but <c>right</c>.</summary>
    public int ToLookAt => Alerts.Count(a => a.Kind != "right");

    public Record? Of(long feed) => Records.GetValueOrDefault(feed);
}

public static class Scores
{
    static readonly CultureInfo Inv = CultureInfo.InvariantCulture;

    /// <summary>A stored date as UTC, or null (Index dates: invariant, assume universal).</summary>
    public static DateTime? Date(string s) =>
        DateTime.TryParse(s, Inv, DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal, out var d) ? d : null;

    // ---- 1.5 Why a call failed ---------------------------------------------------------------

    public static string Note(string message) =>
        message.Contains("asked us to slow down", StringComparison.OrdinalIgnoreCase)
        || message.Contains("answered 429", StringComparison.OrdinalIgnoreCase)
            ? "limit"
        : message.Contains("human check", StringComparison.OrdinalIgnoreCase) ? "check"
        : "down";

    // ---- 2 Track records --------------------------------------------------------------------

    sealed class Item
    {
        public required Article A;
        public DateTime D;
        public string[] Terms = [];
        public HashSet<string> Set = [];
        public int CopyOf = -1;
    }

    static int Round(double x) => (int)Math.Round(x, MidpointRounding.ToEven);

    /// <summary>Records per feed, in feed id order (scores.md 2).</summary>
    public static List<Record> Records(IReadOnlyList<Feed> feeds, IReadOnlyList<Article> articles, DateTime now)
    {
        var kinds = feeds.GroupBy(f => f.Id).ToDictionary(g => g.Key, g => g.First().Kind);
        var from = now.AddDays(-400);
        var items = new List<Item>();
        foreach (var a in articles)
            if (a.Feed != 0 && Date(a.Date) is { } d && d >= from)
                items.Add(new Item { A = a, D = d });
        items.Sort((x, y) => x.D != y.D ? x.D.CompareTo(y.D) : x.A.Id.CompareTo(y.A.Id));

        // Terms, rarest first, so a short prefix of each title is enough to find its near copies
        // (prefix filtering): two titles with Jaccard >= 0.6 always share a term in their prefixes.
        var df = new Dictionary<string, int>(StringComparer.Ordinal);
        foreach (var it in items)
        {
            it.Set = Index.Terms(it.A.Title);
            if (it.Set.Count >= 3)
                foreach (var t in it.Set)
                    df[t] = df.GetValueOrDefault(t) + 1;
        }
        foreach (var it in items.Where(i => i.Set.Count >= 3))
            it.Terms = [.. it.Set.OrderBy(t => df[t]).ThenBy(t => t, StringComparer.Ordinal)];
        static int Prefix(int n) => n - (3 * n + 4) / 5 + 1;

        var postings = new Dictionary<string, List<int>>(StringComparer.Ordinal);
        for (int i = 0; i < items.Count; i++)
        {
            var a = items[i];
            if (a.Terms.Length < 3)
                continue;
            int n = a.Terms.Length,
                best = -1;
            for (int p = 0; p < Prefix(n); p++)
            {
                if (!postings.TryGetValue(a.Terms[p], out var list))
                    continue;
                foreach (var j in list)
                {
                    if (best >= 0 && j >= best)
                        continue;
                    var b = items[j];
                    if (b.A.Feed == a.A.Feed)
                        continue;
                    int m = b.Terms.Length;
                    if (5 * Math.Min(n, m) < 3 * Math.Max(n, m))
                        continue;
                    var (small, large) = n <= m ? (a.Terms, b.Set) : (b.Terms, a.Set);
                    int shared = 0;
                    foreach (var t in small)
                        if (large.Contains(t))
                            shared++;
                    if (5 * shared >= 3 * (n + m - shared))
                        best = j;
                }
            }
            if (best >= 0)
            {
                a.CopyOf = best;
                continue;
            }
            for (int p = 0; p < Prefix(n); p++)
            {
                if (!postings.TryGetValue(a.Terms[p], out var list))
                    postings[a.Terms[p]] = list = [];
                list.Add(i);
            }
        }

        // Stories: each original starts one; a copy joins its source's.
        var members = new Dictionary<int, List<int>>();
        for (int i = 0; i < items.Count; i++)
        {
            var s = items[i].CopyOf >= 0 ? items[i].CopyOf : i;
            if (!members.TryGetValue(s, out var list))
                members[s] = list = [];
            list.Add(i);
        }
        var started = new Dictionary<long, (int First, int Held)>();
        foreach (var (s, list) in members)
        {
            var publishers = list.Select(i => items[i].A.Feed).Distinct().Count();
            if (publishers < 2)
                continue;
            var until = items[s].D.AddDays(14);
            var early = list.Where(i => items[i].D <= until).ToList();
            bool confirmed =
                early.Select(i => items[i].A.Feed).Distinct().Count() >= 3
                || early.Any(i => kinds.GetValueOrDefault(items[i].A.Feed) == "records");
            var (f, h) = started.GetValueOrDefault(items[s].A.Feed);
            started[items[s].A.Feed] = (f + 1, h + (confirmed ? 1 : 0));
        }

        var byFeed = new Dictionary<long, List<Item>>();
        foreach (var it in items)
        {
            if (!byFeed.TryGetValue(it.A.Feed, out var list))
                byFeed[it.A.Feed] = list = [];
            list.Add(it);
        }
        int thisMonth = now.Year * 12 + now.Month - 1;
        (double, int) ShareOf(IEnumerable<Item> some)
        {
            int count = 0,
                own = 0;
            foreach (var it in some)
            {
                count++;
                if (it.CopyOf < 0)
                    own++;
            }
            return (count == 0 ? 0 : (double)own / count, count);
        }
        var records = new List<Record>();
        foreach (var feed in feeds.Select(f => f.Id).Distinct().OrderBy(id => id))
        {
            var mine = byFeed.GetValueOrDefault(feed) ?? [];
            var months = new double[12];
            for (int m = 0; m < 12; m++)
            {
                var (share, count) = ShareOf(mine.Where(it => it.D.Year * 12 + it.D.Month - 1 == thisMonth - (11 - m)));
                months[m] = count == 0 ? -1 : share;
            }
            var copied = mine.Where(it => it.CopyOf >= 0 && it.D >= now.AddDays(-30))
                .GroupBy(it => items[it.CopyOf].A.Feed)
                .OrderByDescending(g => g.Count())
                .ThenBy(g => g.Key)
                .Select(g => g.Key)
                .FirstOrDefault();
            var (first, held) = started.GetValueOrDefault(feed);
            records.Add(
                new Record(feed)
                {
                    Stories = mine.Count,
                    Today = mine.Count(it => Date(it.A.Seen) is { } seen && seen <= now && seen > now.AddHours(-24)),
                    Own = ShareOf(mine).Item1,
                    Months = months,
                    First = first,
                    Held = held,
                    CopiedFrom = copied,
                    Recent = ShareOf(mine.Where(it => it.D >= now.AddDays(-21))),
                    Before = ShareOf(mine.Where(it => it.D >= now.AddDays(-111) && it.D < now.AddDays(-21))),
                    Month = ShareOf(mine.Where(it => it.D >= now.AddDays(-30))),
                }
            );
        }
        return records;
    }

    /// <summary>How a record sorts tiles and proposals: higher first; −1 when there is too little.</summary>
    public static double Rank(Record? r) =>
        r == null ? -1
        : r.First >= 3 ? (double)r.Held / r.First
        : r.Stories >= 10 ? r.Own * 0.8
        : -1;

    public static string Bucket(double share) =>
        share < 0 ? "empty"
        : share < 0.15 ? "none"
        : share < 0.4 ? "little"
        : share < 0.65 ? "some"
        : share < 0.85 ? "most"
        : "nearly all";

    // ---- 3 Alerts ---------------------------------------------------------------------------

    public static string When(DateTime utc, DateTime now, TimeSpan offset)
    {
        var local = utc + offset;
        return local.Date == (now + offset).Date ? local.ToString("HH:mm", Inv) : local.ToString("d MMM HH:mm", Inv);
    }

    /// <summary>The heading over an alert of this kind.</summary>
    public static string Heading(string kind) =>
        kind switch
        {
            "changed" => "Changed hands",
            "failing" => "Not answering",
            "quiet" => "Went quiet",
            "copies" => "Adds nothing new",
            "right" => "Proved right",
            _ => kind,
        };

    public static List<Alert> Alerts(
        IReadOnlyList<Feed> feeds,
        IReadOnlyList<Record> records,
        IReadOnlyList<Article> articles,
        DateTime now,
        TimeSpan offset,
        IReadOnlySet<string> dismissed
    )
    {
        var byId = feeds.GroupBy(f => f.Id).ToDictionary(g => g.Key, g => g.First());
        var on = feeds.Where(f => f.Enabled).Select(f => f.Id).ToHashSet();
        var used = new HashSet<long>();
        var alerts = new List<Alert>();
        var month = now.ToString("yyyy-MM", Inv);
        string Name(long id) => byId.TryGetValue(id, out var f) ? Desk.SourceName(f) : "";
        bool Feedish(Record r) => byId.TryGetValue(r.Feed, out var f) && f.Kind == "feed";
        void Add(Alert a)
        {
            if (a.Feed != 0)
                used.Add(a.Feed);
            alerts.Add(a);
        }
        var live = records.Where(r => on.Contains(r.Feed)).OrderBy(r => r.Feed).ToList();

        // 1. Changed hands
        foreach (var r in live.Where(Feedish))
            if (
                !used.Contains(r.Feed)
                && r.Before.Count >= 10
                && r.Recent.Count >= 10
                && r.Before.Share >= 0.3
                && r.Recent.Share <= r.Before.Share / 2
            )
            {
                var other = r.CopiedFrom != 0 && byId.ContainsKey(r.CopiedFrom) ? Name(r.CopiedFrom) : "";
                Add(
                    new(
                        "changed",
                        $"changed:{r.Feed}:{month}",
                        r.Feed,
                        other.Length > 0 ? $"{Name(r.Feed)} now reads like {other}" : $"{Name(r.Feed)} now mostly repeats other sources",
                        $"Own reporting fell from {Round(r.Before.Share * 100)}% to {Round(r.Recent.Share * 100)}% in three weeks.",
                        "Pause it"
                    )
                );
            }

        // 2. Not answering
        foreach (var f in feeds.Where(f => f.Enabled && f.Fails >= 3).OrderBy(f => f.Id))
        {
            if (used.Contains(f.Id))
                continue;
            var since = Date(f.Since) is { } s ? $", since {When(s, now, offset)}" : "";
            string detail = f.Status,
                action = "Pause it";
            if (f.Moved.Length > 0)
            {
                detail = "Moved to " + Where(f.Url, f.Moved);
                action = "Follow the move";
            }
            Add(new("failing", $"failing:{f.Id}:{f.Since}", f.Id, Desk.SourceName(f) + since, detail, action));
        }

        // 3. Went quiet
        if (Quiet(articles, now).FirstOrDefault() is { Term: not null } q)
            Add(
                new(
                    "quiet",
                    $"quiet:{q.Term}:{q.Last.ToString("yyyy-MM-dd", Inv)}",
                    0,
                    $"Nobody has mentioned “{q.Term}” in {q.Days} days",
                    $"{q.Sources} sources covered it most weeks before.",
                    "Open as a lead"
                )
            );

        // 4. Adds nothing new
        foreach (var r in live.Where(Feedish))
            if (!used.Contains(r.Feed) && r.Month.Count >= 20 && r.Month.Share <= 0.1)
            {
                var pct = Round((1 - r.Month.Share) * 100);
                var other = r.CopiedFrom != 0 && byId.ContainsKey(r.CopiedFrom) ? Name(r.CopiedFrom) : "";
                Add(
                    new(
                        "copies",
                        $"copies:{r.Feed}:{month}",
                        r.Feed,
                        $"{Name(r.Feed)} adds nothing new",
                        other.Length > 0 ? $"{pct}% copies of {other}" : $"{pct}% copies",
                        "Pause it"
                    )
                );
            }

        // 5. Proved right: the one with the most held scoops.
        var right = live.Where(r => !used.Contains(r.Feed) && r.First >= 5 && (double)r.Held / r.First >= 0.8)
            .OrderByDescending(r => r.Held)
            .ThenBy(r => r.Feed)
            .FirstOrDefault();
        if (right != null)
            Add(
                new(
                    "right",
                    $"right:{right.Feed}:{month}",
                    right.Feed,
                    $"{Name(right.Feed)}: {right.Held} of {right.First} scoops held up",
                    $"When it reports something first, others and the record agree {Round(100.0 * right.Held / right.First)}% of the time.",
                    "See them"
                )
            );
        return alerts.Where(a => !dismissed.Contains(a.Key)).ToList();
    }

    /// <summary>Where a feed moved: the path and query on the same host, else the whole address.</summary>
    public static string Where(string feedUrl, string moved)
    {
        if (
            Uri.TryCreate(feedUrl, UriKind.Absolute, out var f)
            && Uri.TryCreate(moved, UriKind.Absolute, out var m)
            && Bare(f.Host).Equals(Bare(m.Host), StringComparison.OrdinalIgnoreCase)
        )
            return m.PathAndQuery;
        return moved;
    }

    static string Bare(string host)
    {
        var h = host.ToLowerInvariant();
        return h.StartsWith("www.") ? h[4..] : h;
    }

    // ---- 3.1 Went quiet ---------------------------------------------------------------------

    public static List<(string Term, int Days, int Sources, DateTime Last)> Quiet(IReadOnlyList<Article> articles, DateTime now)
    {
        var cut = now.AddDays(-9);
        var start = cut.AddDays(-63);
        var recent = new HashSet<string>(StringComparer.Ordinal);
        var weeks = new Dictionary<string, int>(StringComparer.Ordinal);
        var sources = new Dictionary<string, HashSet<string>>(StringComparer.Ordinal);
        var last = new Dictionary<string, DateTime>(StringComparer.Ordinal);
        foreach (var a in articles)
        {
            if (Date(a.Date) is not { } d || d < start || d > now)
                continue;
            var terms = Index.Terms(a.Title).Where(t => t.Length >= 4 && !t.All(char.IsDigit));
            if (d > cut)
            {
                recent.UnionWith(terms);
                continue;
            }
            int week = (int)((cut - d).TotalDays / 7);
            string who = a.Feed != 0 ? "f" + a.Feed : "d" + DomainOf(a.Url);
            foreach (var t in terms)
            {
                if (!last.TryGetValue(t, out var l) || d > l)
                    last[t] = d;
                if (week >= 8)
                    continue;
                weeks[t] = weeks.GetValueOrDefault(t) | (1 << week);
                if (!sources.TryGetValue(t, out var set))
                    sources[t] = set = [];
                set.Add(who);
            }
        }
        return weeks
            .Select(p => (Term: p.Key, Weeks: System.Numerics.BitOperations.PopCount((uint)p.Value), Sources: sources[p.Key].Count))
            .Where(x => x.Weeks >= 6 && x.Sources >= 3 && !recent.Contains(x.Term))
            .OrderByDescending(x => x.Sources)
            .ThenByDescending(x => x.Weeks)
            .ThenBy(x => x.Term, StringComparer.Ordinal)
            .Take(5)
            .Select(x => (x.Term, (int)(now - last[x.Term]).TotalDays, x.Sources, last[x.Term]))
            .ToList();
    }

    static string DomainOf(string url) => Uri.TryCreate(url, UriKind.Absolute, out var u) ? Bare(u.Host) : url;

    // ---- 4.2 Research tiles -----------------------------------------------------------------

    public static readonly (string Name, string[] Tools)[] ResearchSources =
    [
        ("Web search", ["web"]),
        ("Worldwide news", ["news"]),
        ("Federal spending", ["spending"]),
        ("Campaign donations", ["donations"]),
        ("Lobbying", ["lobbying"]),
        ("Company registries", ["companies"]),
        ("SEC filings", ["filings"]),
        ("Offshore leaks", ["offshore"]),
        ("Sanctions lists", ["sanctions"]),
        ("Nonprofit filings", ["nonprofits"]),
        ("Court opinions", ["courts"]),
        ("Federal rules", ["rules"]),
        ("DocumentCloud", ["documents"]),
        ("Internet Archive", ["archive", "history"]),
        ("Historic newspapers", ["history"]),
        ("Research papers", ["papers"]),
        ("LittleSis", ["ties"]),
        ("Wikidata", ["wiki", "profile"]),
    ];

    static string Times(int n) => n == 1 ? "1 time" : $"{n} times";

    public static List<ResearchTile> Research(IReadOnlyList<Call> calls, IReadOnlyDictionary<long, long> runCases, DateTime now, TimeSpan offset)
    {
        var week = now.AddDays(-7);
        var tiles = new List<(ResearchTile Tile, int Order)>();
        foreach (var (name, tools) in ResearchSources)
        {
            var mine = calls.Where(c => tools.Contains(c.Tool))
                .Select(c => (Call: c, At: Date(c.At) ?? DateTime.MinValue))
                .OrderBy(c => c.At)
                .ThenBy(c => c.Call.Id)
                .ToList();
            int answered = mine.Count(c => c.Call.Ok && c.At >= week);
            var last = mine.TakeLast(3).ToList();
            DateTime? down = last.Count == 3 && last.All(c => !c.Call.Ok && c.Call.Note == "down") ? last[0].At : null;
            int limited = mine.Count(c => !c.Call.Ok && c.Call.Note is "limit" or "check" && c.At >= week);
            long caseId = mine.Where(c => c.Call.Ok).Select(c => runCases.GetValueOrDefault(c.Call.Run)).DefaultIfEmpty(0).Max();
            string dot,
                line1;
            int order;
            if (down is { } since)
            {
                (dot, order) = ("red", 0);
                line1 = $"Not answering since {When(since, now, offset)}";
            }
            else if (limited > 0)
            {
                (dot, order) = ("amber", 1);
                line1 = name == "Web search" ? $"Asked for a human check {Times(limited)}" : $"Shared limit hit {Times(limited)}";
            }
            else
            {
                (dot, order) = ("green", 2);
                line1 = answered == 0 ? "No questions this week" : answered == 1 ? "1 answer this week" : $"{answered} answers this week";
            }
            var line2 =
                limited > 0 && name == "Web search" ? "Add a Brave key"
                : limited > 0 && name is "Campaign donations" or "Court opinions" or "Federal rules" ? "Add a free key"
                : caseId > 0 ? $"In RSN-{caseId:000}"
                : "Nothing in cases yet";
            tiles.Add((new ResearchTile(name, dot, line1, line2) { Tools = tools, Week = answered }, order));
        }
        return tiles
            .OrderBy(t => t.Order)
            .ThenByDescending(t => t.Tile.Week)
            .ThenBy(t => t.Tile.Name, StringComparer.OrdinalIgnoreCase)
            .Select(t => t.Tile)
            .ToList();
    }

    // ---- 5 Sources your sources use ----------------------------------------------------------

    public static readonly string[] Platforms =
    [
        "facebook.com", "twitter.com", "x.com", "instagram.com", "youtube.com", "youtu.be", "tiktok.com", "linkedin.com",
        "t.co", "bit.ly", "google.com", "apple.com", "amazon.com", "wikipedia.org", "reddit.com", "pinterest.com",
        "whatsapp.com", "threads.net", "bsky.app", "archive.org",
    ];

    public static bool IsPlatform(string host)
    {
        var h = Bare(host);
        return Platforms.Any(p => h == p || h.EndsWith("." + p, StringComparison.Ordinal));
    }

    public static List<Cited> Cited(IReadOnlyList<Feed> feeds, IReadOnlyList<Article> articles, DateTime now)
    {
        var since = now.AddDays(-30);
        var stats = new Dictionary<string, (HashSet<long> Feeds, int Links, Dictionary<string, int> Roots)>(StringComparer.Ordinal);
        var follows = new Dictionary<string, bool>(StringComparer.Ordinal);
        foreach (var a in articles)
        {
            if (a.Feed == 0 || a.Links.Length == 0)
                continue;
            bool fresh = Date(a.Seen) is { } s && s >= since || Date(a.Date) is { } d && d >= since;
            if (!fresh)
                continue;
            foreach (var link in a.Links.Split('\n', StringSplitOptions.RemoveEmptyEntries))
            {
                if (!Uri.TryCreate(link.Trim(), UriKind.Absolute, out var u) || u.Scheme is not ("http" or "https"))
                    continue;
                var host = Bare(u.Host);
                if (IsPlatform(host))
                    continue;
                if (!follows.TryGetValue(host, out var followed))
                    follows[host] = followed = Desk.FollowsHost(feeds, host);
                if (followed)
                    continue;
                if (!stats.TryGetValue(host, out var st))
                    stats[host] = st = ([], 0, new(StringComparer.Ordinal));
                st.Feeds.Add(a.Feed);
                var root = u.GetLeftPart(UriPartial.Authority) + "/";
                st.Roots[root] = st.Roots.GetValueOrDefault(root) + 1;
                stats[host] = (st.Feeds, st.Links + 1, st.Roots);
            }
        }
        return stats
            .Where(p => p.Value.Feeds.Count >= 3)
            .OrderByDescending(p => p.Value.Feeds.Count)
            .ThenByDescending(p => p.Value.Links)
            .ThenBy(p => p.Key, StringComparer.Ordinal)
            .Take(8)
            .Select(p => new Cited(p.Key, p.Value.Feeds.Count, p.Value.Links, p.Value.Roots.OrderByDescending(r => r.Value).First().Key))
            .ToList();
    }

    /// <summary>
    /// Once a local day, after a refresh: the most cited sites are checked for a feed, and those
    /// with one are kept as setting <c>cited</c> (scores.md 5).
    /// </summary>
    public static async Task CitedPass(Desk desk, Action<string> progress, CancellationToken ct)
    {
        var day = DateTime.Now.ToString("yyyy-MM-dd", Inv);
        if (desk.Setting("cited-day") == day)
            return;
        desk.Set("cited-day", day);
        var top = Cited(desk.Feeds(), desk.ScoreArticles(), DateTime.UtcNow).Take(5).ToList();
        var others = Sources.Others(desk);
        var rows = new List<Candidate>();
        foreach (var c in top)
        {
            ct.ThrowIfCancellationRequested();
            try
            {
                progress($"Checking {c.Host}, cited by {c.Feeds} of your sources");
                var found = await Sources.Discover(c.Url, others, false, _ => { }, ct);
                var best = found.FirstOrDefault(x => x.State == "proposed" && x.Checked) ?? found.FirstOrDefault(x => x.State == "proposed");
                if (best == null)
                    continue;
                best.Why = $"cited {c.Links} times by {c.Feeds} of your sources";
                best.Checked = true;
                best.Meta.TryAdd("site", c.Url);
                rows.Add(best);
            }
            catch (Exception) when (!ct.IsCancellationRequested) { }
        }
        desk.Set("cited", SaveRows(rows));
    }

    // ---- 6 Cases leave sources behind ---------------------------------------------------------

    public static List<Candidate> CasePages(long caseId, IEnumerable<Article> read, Func<string, bool> isYours)
    {
        var rows = new List<Candidate>();
        var hosts = new HashSet<string>(StringComparer.Ordinal);
        foreach (var a in read)
        {
            if (!Uri.TryCreate(a.Url, UriKind.Absolute, out var u) || u.Scheme is not ("http" or "https"))
                continue;
            var host = Bare(u.Host);
            if (IsPlatform(host) || isYours(a.Url) || !hosts.Add(host))
                continue;
            rows.Add(
                new Candidate
                {
                    Url = a.Url,
                    Kind = "watch",
                    Name = a.Title.Trim().Length > 0 ? Sources.Short(a.Title.Trim(), 60) : host,
                    Detail = "watched for changes",
                    Why = $"RSN-{caseId:000} relied on it",
                    State = "proposed",
                    Checked = true,
                    Meta = new() { ["scope"] = "watch", ["site"] = u.GetLeftPart(UriPartial.Authority) + "/" },
                }
            );
            if (rows.Count == 3)
                break;
        }
        return rows;
    }

    /// <summary>After an investigation saves a case: its pages worth watching, kept as setting <c>case-pages</c>.</summary>
    public static void KeepCasePages(Desk desk, long caseId)
    {
        var read = desk.CaseSources(caseId).Select(desk.ArticleById).OfType<Article>().ToList();
        var rows = CasePages(
            caseId,
            read,
            url =>
            {
                try
                {
                    return desk.IsYours(url);
                }
                catch (ArgumentException)
                {
                    return true;
                }
            }
        );
        if (rows.Count > 0)
            desk.Set("case-pages", new JsonObject { ["case"] = caseId, ["rows"] = JsonNode.Parse(SaveRows(rows)) }.ToJsonString());
    }

    /// <summary>The case whose pages are waiting, and those pages; (0, []) when none.</summary>
    public static (long Case, List<Candidate> Rows) CasePagesSaved(Desk desk)
    {
        try
        {
            if (JsonNode.Parse(desk.Setting("case-pages", "{}")) is JsonObject o && o["case"] is JsonValue v && v.TryGetValue<long>(out var id))
                return (id, LoadRows(o["rows"]?.ToJsonString() ?? "[]"));
        }
        catch (JsonException) { }
        return (0, []);
    }

    // ---- Saved candidate rows: {url, name, why, site, kind} -----------------------------------

    public static string SaveRows(IEnumerable<Candidate> rows)
    {
        var a = new JsonArray();
        foreach (var c in rows)
            a.Add(
                new JsonObject
                {
                    ["url"] = c.Url,
                    ["name"] = c.Name,
                    ["why"] = c.Why,
                    ["site"] = c.Meta.GetValueOrDefault("site", ""),
                    ["kind"] = c.Kind,
                }
            );
        return a.ToJsonString(new JsonSerializerOptions { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping });
    }

    public static List<Candidate> LoadRows(string json)
    {
        var rows = new List<Candidate>();
        try
        {
            if (JsonNode.Parse(json) is JsonArray a)
                foreach (var n in a.OfType<JsonObject>())
                {
                    string S(string k) => n[k] is JsonValue v && v.TryGetValue<string>(out var s) ? s : "";
                    if (S("url").Length == 0)
                        continue;
                    var c = new Candidate
                    {
                        Url = S("url"),
                        Name = S("name"),
                        Why = S("why"),
                        Kind = S("kind") is { Length: > 0 } k ? k : "feed",
                        State = "proposed",
                        Checked = true,
                        Order = rows.Count,
                    };
                    if (S("site").Length > 0)
                        c.Meta["site"] = S("site");
                    if (c.Kind == "watch")
                    {
                        c.Detail = "watched for changes";
                        c.Meta["scope"] = "watch";
                    }
                    rows.Add(c);
                }
        }
        catch (JsonException) { }
        return rows;
    }

    // ---- Dismissed alerts (3.2) ---------------------------------------------------------------

    public static HashSet<string> Dismissed(Desk desk) =>
        desk.Setting("dismissed-alerts").Split('\n', StringSplitOptions.RemoveEmptyEntries).ToHashSet(StringComparer.Ordinal);

    public static void Dismiss(Desk desk, string key)
    {
        var keys = desk.Setting("dismissed-alerts").Split('\n', StringSplitOptions.RemoveEmptyEntries).Where(k => k != key).Append(key).ToList();
        desk.Set("dismissed-alerts", string.Join('\n', keys.TakeLast(200)));
    }

    // ---- 1.6 Building the scores --------------------------------------------------------------

    /// <summary>What the scores are computed from, read from the desk in one go.</summary>
    public sealed record Inputs(
        List<Feed> Feeds,
        List<Article> Articles,
        List<Call> Calls,
        Dictionary<long, long> RunCases,
        HashSet<string> Dismissed
    );

    /// <summary>Reads what the scores need. Uses the desk, so it runs where the desk is used.</summary>
    public static Inputs Read(Desk desk, DateTime now) =>
        new(desk.Feeds(), desk.ScoreArticles(), desk.Calls(now.AddDays(-400)), desk.RunCases(), Dismissed(desk));

    /// <summary>Computes the scores from what was read; pure, so it may run off the UI thread.</summary>
    public static ScoreBoard Compute(Inputs input, DateTime now, TimeSpan offset)
    {
        var records = Records(input.Feeds, input.Articles, now);
        return new ScoreBoard
        {
            Feeds = input.Feeds,
            Records = records.ToDictionary(r => r.Feed),
            Alerts = Alerts(input.Feeds, records, input.Articles, now, offset, input.Dismissed),
            Research = Research(input.Calls, input.RunCases, now, offset),
            Calls = input.Calls,
            Today = input.Articles.Count(a => Date(a.Seen) is { } s && s <= now && s > now.AddHours(-24)),
            LastOk = input.Feeds.Select(f => f.Ok).Where(o => o.Length > 0).DefaultIfEmpty("").Max() ?? "",
            Built = now,
            Offset = offset,
        };
    }

    public static ScoreBoard Build(Desk desk, DateTime now) =>
        Compute(Read(desk, now), now, TimeZoneInfo.Local.GetUtcOffset(now));
}
