using System.Text.Json;
using Microsoft.Data.Sqlite;

namespace Newsroom;

public sealed record Article(long Id, string Title, string Url, string Body, string Date)
{
    /// <summary>The feeds.id whose refresh or backfill stored it; 0 when unknown (scores.md 1.1).</summary>
    public long Feed { get; init; }

    /// <summary>UTC "O" when a refresh or backfill first stored it; empty otherwise.</summary>
    public string Seen { get; init; } = "";

    /// <summary>A wire item's outbound links, joined by a line break.</summary>
    public string Links { get; init; } = "";

    public string Domain =>
        Url.StartsWith("file:", StringComparison.OrdinalIgnoreCase) ? "your files" : new Uri(Url).IdnHost.Replace("www.", "");
}

public sealed record Claim(string Text, long Source, string Quote);

/// <summary>A person, organization, place, thing or event the story is about.</summary>
public sealed record Subject(string Name, string Kind, string Role);

public sealed record Draft(
    string Title,
    string Summary,
    Claim[] Claims,
    string OpenQuestion,
    Subject[]? Subjects = null
);

/// <summary>A subject pinned to a case board, with its picture and the picture's attribution.</summary>
public sealed record Figure(
    long Id,
    long Case,
    string Name,
    string Kind,
    string Role,
    string File,
    string Credit,
    string License,
    string Page,
    string Origin,
    bool Confirmed
)
{
    public bool HasPicture => File.Length > 0 && System.IO.File.Exists(File);
}

public sealed record CaseFile(
    long Id,
    Draft Draft,
    string Status,
    string Notes,
    int Checks,
    string Model,
    string Date,
    CaseMeta Meta
)
{
    public int FactCheck =>
        Draft.Claims.Length == 0
            ? 0
            : 100 * Meta.Verified(Draft.Claims.Length) / Draft.Claims.Length;
    public bool LegalClear => Meta.People.All(p => p.Legal == "cleared");
}

public sealed record Person(string Name, string Role, string Legal);

public sealed record Spot(double X, double Y);

/// <summary>Editor-owned state: claim rulings, named individuals and board layout.</summary>
public sealed record CaseMeta
{
    public string[] States { get; init; } = [];
    public Person[] People { get; init; } = [];
    public Dictionary<string, Spot> Layout { get; init; } = [];

    public string State(int claim) => claim < States.Length ? States[claim] : "unverified";

    public int Verified(int claims) =>
        Enumerable.Range(0, claims).Count(i => State(i) == "verified");
}

public sealed record Feed(long Id, string Url, bool Enabled, string Status)
{
    public string Kind { get; init; } = "feed";
    public string Name { get; init; } = "";
    public Dictionary<string, string> Meta { get; init; } = [];
    public string Added { get; init; } = "";
    public string Seen { get; init; } = "";

    /// <summary>Failed refreshes in a row (scores.md 1.3).</summary>
    public int Fails { get; init; }

    /// <summary>UTC "O" of the first failure of the current run of failures.</summary>
    public string Since { get; init; } = "";

    /// <summary>UTC "O" of the last successful refresh.</summary>
    public string Ok { get; init; } = "";

    /// <summary>A feed address that replaces this one, when one was found.</summary>
    public string Moved { get; init; } = "";
}

/// <summary>One question an investigator put to a research source (scores.md 1.5).</summary>
public sealed record Call(long Id, string Tool, string At, bool Ok, string Note, long Run);

public sealed record Run(long Id, string Topic, string Model, string State, string Trace, string Date);

public sealed record Exhibit(long Id, long Source, string File, string Description, string Model);

public sealed partial class Desk : IDisposable
{
    readonly SqliteConnection db;
    public string Root { get; }

    /// <summary>REDSTRING_HOME when it is set and not empty; otherwise null.</summary>
    public static string? HomeOverride() =>
        Environment.GetEnvironmentVariable("REDSTRING_HOME") is { Length: > 0 } home ? home : null;

    /// <summary>
    /// A stored file path as it is on this machine. After a backup is restored on another
    /// computer, stored paths still name the old data folder; a missing file under media/ or
    /// snapshots/ is looked for at the same place under this data folder.
    /// </summary>
    public string LocalFile(string stored)
    {
        if (stored.Length == 0 || File.Exists(stored))
            return stored;
        var normal = stored.Replace('\\', '/');
        foreach (var folder in new[] { "media", "snapshots" })
        {
            var at = normal.LastIndexOf("/" + folder + "/", StringComparison.Ordinal);
            if (at < 0)
                continue;
            var candidate = Path.Combine([Root, .. normal[(at + 1)..].Split('/')]);
            if (File.Exists(candidate))
                return candidate;
        }
        return stored;
    }

    public Desk(string root)
    {
        Root = root;
        Directory.CreateDirectory(root);
        db = new(
            new SqliteConnectionStringBuilder
            {
                DataSource = Path.Combine(root, "desk.sqlite3"),
            }.ToString()
        );
        db.Open();
        Exec(
            """
            PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS articles(id INTEGER PRIMARY KEY,title TEXT NOT NULL,url TEXT UNIQUE NOT NULL,body TEXT NOT NULL,date TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS feeds(id INTEGER PRIMARY KEY,url TEXT UNIQUE NOT NULL,enabled INTEGER DEFAULT 1,status TEXT DEFAULT 'Ready');
            CREATE TABLE IF NOT EXISTS cases(id INTEGER PRIMARY KEY,draft TEXT NOT NULL,status TEXT DEFAULT 'Review',notes TEXT DEFAULT '',checks INTEGER DEFAULT 0,model TEXT,date TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE IF NOT EXISTS settings(name TEXT PRIMARY KEY,value TEXT);
            CREATE TABLE IF NOT EXISTS runs(id INTEGER PRIMARY KEY,topic TEXT,model TEXT,state TEXT DEFAULT 'Working',trace TEXT DEFAULT '');
            CREATE TABLE IF NOT EXISTS exhibits(id INTEGER PRIMARY KEY,source INTEGER REFERENCES articles(id),file TEXT,description TEXT,model TEXT,UNIQUE(source,file));
            CREATE TABLE IF NOT EXISTS vectors(source INTEGER,model TEXT,digest TEXT,data BLOB,PRIMARY KEY(source,model));
            CREATE TABLE IF NOT EXISTS figures(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,name TEXT NOT NULL,kind TEXT NOT NULL,role TEXT DEFAULT '',file TEXT DEFAULT '',credit TEXT DEFAULT '',license TEXT DEFAULT '',page TEXT DEFAULT '',origin TEXT DEFAULT '',confirmed INTEGER DEFAULT 0,UNIQUE(case_id,name));
            """
        );
        if (Read("SELECT name FROM pragma_table_info('cases') WHERE name='meta'", r => 1).Count == 0)
            Exec("ALTER TABLE cases ADD COLUMN meta TEXT DEFAULT '{}'");
        if (Read("SELECT name FROM pragma_table_info('runs') WHERE name='date'", r => 1).Count == 0)
            Exec("ALTER TABLE runs ADD COLUMN date TEXT DEFAULT ''");
        foreach (var (column, definition) in new[]
        {
            ("kind", "TEXT DEFAULT 'feed'"),
            ("name", "TEXT DEFAULT ''"),
            ("meta", "TEXT DEFAULT '{}'"),
            ("added", "TEXT DEFAULT ''"),
            ("seen", "TEXT DEFAULT ''"),
            ("fails", "INTEGER DEFAULT 0"),
            ("since", "TEXT DEFAULT ''"),
            ("ok", "TEXT DEFAULT ''"),
            ("moved", "TEXT DEFAULT ''"),
        })
            if (Read("SELECT name FROM pragma_table_info('feeds') WHERE name=$p0", r => 1, column).Count == 0)
                Exec($"ALTER TABLE feeds ADD COLUMN {column} {definition}");
        // Scores (scores.md 1.1, 1.5): which feed stored an article, research calls, a run's case.
        foreach (var (column, definition) in new[] { ("feed", "INTEGER DEFAULT 0"), ("seen", "TEXT DEFAULT ''"), ("links", "TEXT DEFAULT ''") })
            if (Read("SELECT name FROM pragma_table_info('articles') WHERE name=$p0", r => 1, column).Count == 0)
                Exec($"ALTER TABLE articles ADD COLUMN {column} {definition}");
        if (Read("SELECT name FROM pragma_table_info('runs') WHERE name='case_id'", r => 1).Count == 0)
            Exec("ALTER TABLE runs ADD COLUMN case_id INTEGER DEFAULT 0");
        Exec("CREATE TABLE IF NOT EXISTS calls(id INTEGER PRIMARY KEY,tool TEXT NOT NULL,at TEXT NOT NULL,ok INTEGER NOT NULL,note TEXT DEFAULT '',run INTEGER DEFAULT 0)");
        Exec("DELETE FROM calls WHERE at<$p0", DateTime.UtcNow.AddDays(-400).ToString("O"));
        // A run still marked Working belongs to a process that is gone.
        Exec("UPDATE runs SET state='Interrupted' WHERE state='Working'");
        RecheckPictures();
        OpenMemory();
        OpenHoldings();
        UpgradePictureReaders(onMac: false);
        if (Setting("feeds-seeded") != "")
        {
            SwapUkDefaults();
            return;
        }
        foreach (var url in DefaultFeeds)
            AddFeed(url);
        Set("feeds-seeded", "yes");
        Set("feeds-us", "yes");
    }

    /// <summary>The four feeds a new newsroom starts with, in order: American by default.</summary>
    public static readonly string[] DefaultFeeds =
    {
        "https://feeds.npr.org/1001/rss.xml",
        "https://www.pbs.org/newshour/feeds/rss/headlines",
        "https://www.propublica.org/feeds/propublica/main",
        "https://www.icij.org/feed/",
    };

    /// <summary>The UK world feeds older newsrooms were seeded with, and the US feed that takes each one's place.</summary>
    static readonly (string Old, string New)[] UkSwaps =
    {
        ("https://feeds.bbci.co.uk/news/world/rss.xml", "https://feeds.npr.org/1001/rss.xml"),
        ("https://www.theguardian.com/world/rss", "https://www.pbs.org/newshour/feeds/rss/headlines"),
    };

    /// <summary>
    /// Once, in a newsroom seeded before the defaults were American: each old UK default still
    /// there is replaced by its US one. One the person removed stays removed, and the stories
    /// already stored are kept.
    /// </summary>
    void SwapUkDefaults()
    {
        if (Setting("feeds-us") != "")
            return;
        foreach (var (old, fresh) in UkSwaps)
            if (Exec("DELETE FROM feeds WHERE url=$p0", old) > 0)
                AddFeed(fresh);
        Set("feeds-us", "yes");
    }

    SqliteCommand Command(string sql, object[] values)
    {
        var cmd = db.CreateCommand();
        cmd.CommandText = sql;
        cmd.Transaction = batch;
        for (int i = 0; i < values.Length; i++)
            cmd.Parameters.AddWithValue("$p" + i, values[i]);
        return cmd;
    }

    int Exec(string sql, params object[] values)
    {
        using var cmd = Command(sql, values);
        return cmd.ExecuteNonQuery();
    }

    List<T> Read<T>(string sql, Func<SqliteDataReader, T> map, params object[] values)
    {
        using var cmd = Command(sql, values);
        using var reader = cmd.ExecuteReader();
        var rows = new List<T>();
        while (reader.Read())
            rows.Add(map(reader));
        return rows;
    }

    long Insert(string sql, params object[] values)
    {
        using var cmd = Command(sql + " RETURNING id", values);
        return Convert.ToInt64(cmd.ExecuteScalar());
    }

    /// <summary>
    /// Brings picture reader settings to one form, once per desk (data.md 3): <c>auto</c>, <c>""</c>
    /// for off, or a path. Before 0.12.1 a Mac stored automatic as <c>""</c> and off as <c>off</c>,
    /// while other systems stored off as <c>""</c>. Each setting's name holds its model's path, which
    /// says which system wrote it, so a desk carried between systems is read as each one meant it.
    /// </summary>
    public void UpgradePictureReaders(bool onMac)
    {
        if (Setting("projector-format") != "")
            return;
        foreach (var name in Read("SELECT name FROM settings WHERE name LIKE 'projector:%' AND value=''", r => r.GetString(0)))
            if (WrittenOnMac(name["projector:".Length..], onMac))
                Set(name, "auto");
        Exec("UPDATE settings SET value='' WHERE name LIKE 'projector:%' AND value='off'");
        Set("projector-format", "2");
    }

    /// <summary>
    /// Whether a model path was written by a Mac: never a drive or network path; always a path
    /// under /Users/ or /Volumes/ or with a /Library/ folder; and on a Mac, any other absolute path
    /// outside the Linux places /home/, /mnt/ and /media/.
    /// </summary>
    public static bool WrittenOnMac(string path, bool onMac)
    {
        if (path.Length >= 2 && (path[1] == ':' || path.StartsWith(@"\\")))
            return false;
        if (path.StartsWith("/Users/") || path.StartsWith("/Volumes/") || path.Contains("/Library/"))
            return true;
        return onMac && path.StartsWith('/') && !path.StartsWith("/home/") && !path.StartsWith("/mnt/") && !path.StartsWith("/media/");
    }

    public string Setting(string name, string fallback = "") =>
        Read("SELECT value FROM settings WHERE name=$p0", r => r.GetString(0), name)
            .FirstOrDefault()
        ?? fallback;

    public void Set(string name, string value) =>
        Exec(
            "INSERT INTO settings VALUES($p0,$p1) ON CONFLICT(name) DO UPDATE SET value=excluded.value",
            name,
            value
        );

    public static Uri WebUrl(string value)
    {
        if (
            !Uri.TryCreate(value, UriKind.Absolute, out var u)
            || u.Scheme is not ("http" or "https")
            || u.UserInfo.Length != 0
        )
            throw new ArgumentException("Enter an HTTP or HTTPS address.");
        return u;
    }

    public void AddFeed(string url) =>
        Exec("INSERT OR IGNORE INTO feeds(url) VALUES($p0)", WebUrl(url.Trim()).AbsoluteUri);

    public void FeedEnabled(long id, bool enabled) =>
        Exec("UPDATE feeds SET enabled=$p1 WHERE id=$p0", id, enabled);

    public void FeedStatus(long id, string status) =>
        Exec("UPDATE feeds SET status=$p1 WHERE id=$p0", id, status);

    public List<Feed> Feeds() =>
        Read(
            "SELECT id,url,enabled,status,kind,name,meta,added,seen,fails,since,ok,moved FROM feeds ORDER BY id",
            r => new Feed(r.GetInt64(0), r.GetString(1), r.GetBoolean(2), r.GetString(3))
            {
                Kind = r.IsDBNull(4) ? "feed" : r.GetString(4),
                Name = r.IsDBNull(5) ? "" : r.GetString(5),
                Meta = Sources.ReadMeta(r.IsDBNull(6) ? "{}" : r.GetString(6)),
                Added = r.IsDBNull(7) ? "" : r.GetString(7),
                Seen = r.IsDBNull(8) ? "" : r.GetString(8),
                Fails = r.IsDBNull(9) ? 0 : r.GetInt32(9),
                Since = r.IsDBNull(10) ? "" : r.GetString(10),
                Ok = r.IsDBNull(11) ? "" : r.GetString(11),
                Moved = r.IsDBNull(12) ? "" : r.GetString(12),
            }
        );

    // ---- Feed health (scores.md 1.3) -------------------------------------------------

    public void FeedOk(long id) =>
        Exec("UPDATE feeds SET fails=0,since='',ok=$p1 WHERE id=$p0", id, DateTime.UtcNow.ToString("O"));

    /// <summary>Counts one more failed refresh; returns how many in a row.</summary>
    public int FeedFailed(long id)
    {
        Exec(
            "UPDATE feeds SET fails=ifnull(fails,0)+1,since=CASE WHEN ifnull(since,'')<>'' THEN since ELSE $p1 END WHERE id=$p0",
            id,
            DateTime.UtcNow.ToString("O")
        );
        return Read("SELECT ifnull(fails,0) FROM feeds WHERE id=$p0", r => r.GetInt32(0), id).FirstOrDefault();
    }

    public void FeedMoved(long id, string url) => Exec("UPDATE feeds SET moved=$p1 WHERE id=$p0", id, url);

    /// <summary>Follows a feed to its new address; when that address is already followed, this row goes.</summary>
    public void MoveFeed(long id, string url)
    {
        var address = WebUrl(url.Trim()).AbsoluteUri;
        if (Read("SELECT id FROM feeds WHERE url=$p0 AND id<>$p1", r => r.GetInt64(0), address, id).Count > 0)
        {
            RemoveFeed(id);
            return;
        }
        Exec("UPDATE feeds SET url=$p1,moved='',fails=0,since='',status='Ready' WHERE id=$p0", id, address);
    }

    // ---- Research calls (scores.md 1.5) ----------------------------------------------

    public void Call(string tool, bool ok, string note, long run) =>
        Exec("INSERT INTO calls(tool,at,ok,note,run) VALUES($p0,$p1,$p2,$p3,$p4)", tool, DateTime.UtcNow.ToString("O"), ok ? 1 : 0, note, run);

    /// <summary>Research calls since a moment, oldest first.</summary>
    public List<Call> Calls(DateTime sinceUtc) =>
        Read(
            "SELECT id,tool,at,ok,note,run FROM calls WHERE at>=$p0 ORDER BY at,id",
            r => new Call(r.GetInt64(0), r.GetString(1), r.GetString(2), r.GetInt64(3) != 0, r.IsDBNull(4) ? "" : r.GetString(4), r.IsDBNull(5) ? 0 : r.GetInt64(5)),
            sinceUtc.ToUniversalTime().ToString("O")
        );

    public void RunCase(long run, long caseId) => Exec("UPDATE runs SET case_id=$p1 WHERE id=$p0", run, caseId);

    /// <summary>Each run that saved a case, with that case.</summary>
    public Dictionary<long, long> RunCases() =>
        Read("SELECT id,case_id FROM runs WHERE ifnull(case_id,0)<>0", r => (r.GetInt64(0), r.GetInt64(1))).ToDictionary(p => p.Item1, p => p.Item2);

    /// <summary>Follows a source of any kind (sources.md 1.3). Returns its id when it is new.</summary>
    public long? AddSource(string url, string kind, string name, IReadOnlyDictionary<string, string> meta)
    {
        var address = WebUrl(url.Trim()).AbsoluteUri;
        var added = Exec(
            "INSERT OR IGNORE INTO feeds(url,kind,name,meta,added) VALUES($p0,$p1,$p2,$p3,$p4)",
            address,
            kind,
            name.Trim(),
            Sources.WriteMeta(meta),
            DateTime.UtcNow.ToString("O")
        ) > 0;
        return added ? Read("SELECT id FROM feeds WHERE url=$p0", r => r.GetInt64(0), address).First() : null;
    }

    public void WatchSeen(long id, string text) =>
        Exec("UPDATE feeds SET seen=$p1 WHERE id=$p0", id, text[..Math.Min(text.Length, 18000)]);

    static string Trimmed(string host)
    {
        var h = host.ToLowerInvariant();
        foreach (var lead in new[] { "www.", "feeds." })
            if (h.StartsWith(lead))
                h = h[lead.Length..];
        return h;
    }

    public static string SourceName(Feed f) =>
        f.Name.Trim().Length > 0 ? f.Name.Trim()
        : Uri.TryCreate(f.Url, UriKind.Absolute, out var u) ? Trimmed(u.Host)
        : f.Url;

    public bool IsYours(string url)
    {
        var u = WebUrl(url);
        static string Bare(string h) => h.StartsWith("www.", StringComparison.OrdinalIgnoreCase) ? h[4..] : h;
        foreach (var f in Feeds())
        {
            if (f.Url == u.AbsoluteUri)
                return true;
            if (f.Kind is not ("feed" or "watch" or "doc") || !Uri.TryCreate(f.Url, UriKind.Absolute, out var v))
                continue;
            if (
                Bare(v.Host).Equals(Bare(u.Host), StringComparison.OrdinalIgnoreCase)
                && v.AbsolutePath.TrimEnd('/') == u.AbsolutePath.TrimEnd('/')
            )
                return true;
        }
        return false;
    }

    public bool FollowsHost(string host) => FollowsHost(Feeds(), host);

    /// <summary>Whether a feed among these comes from a host, by its address or its site.</summary>
    public static bool FollowsHost(IEnumerable<Feed> feeds, string host)
    {
        var h = Trimmed(host);
        foreach (var f in feeds.Where(f => f.Kind == "feed"))
        {
            if (Uri.TryCreate(f.Url, UriKind.Absolute, out var u) && Trimmed(u.Host) == h)
                return true;
            if (
                f.Meta.TryGetValue("site", out var site)
                && Uri.TryCreate(site, UriKind.Absolute, out var s)
                && Trimmed(s.Host) == h
            )
                return true;
        }
        return false;
    }

    public bool AddArticle(string title, string url, string body, string date) => AddArticle(title, url, body, date, 0, "");

    /// <summary>
    /// Stores a story once; a refresh or backfill names the feed that brought it and the item's
    /// links (scores.md 1.1). An address already on file changes nothing.
    /// </summary>
    public bool AddArticle(string title, string url, string body, string date, long feed, string links = "")
    {
        var uri = new UriBuilder(WebUrl(url)) { Fragment = "" }.Uri;
        var added = Exec(
                "INSERT OR IGNORE INTO articles(title,url,body,date,feed,seen,links) VALUES($p0,$p1,$p2,$p3,$p4,$p5,$p6)",
                title,
                uri.AbsoluteUri,
                body,
                date,
                feed,
                feed != 0 ? DateTime.UtcNow.ToString("O") : "",
                links
            ) > 0;
        if (added)
            Chunk(Read("SELECT id FROM articles WHERE url=$p0", r => r.GetInt64(0), uri.AbsoluteUri).First(), title, body);
        return added;
    }

    /// <summary>
    /// Stores a researched page as a source and returns it with its ID. A longer reading of a
    /// page already on file replaces the shorter one.
    /// </summary>
    public Article Keep(string title, string url, string body, string date)
    {
        var uri = new UriBuilder(WebUrl(url)) { Fragment = "" }.Uri.AbsoluteUri;
        var changed = Exec(
            "INSERT INTO articles(title,url,body,date) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(url) DO UPDATE SET body=excluded.body WHERE length(excluded.body)>length(articles.body)",
            title.Trim().Length > 0 ? title.Trim() : uri,
            uri,
            body,
            date
        ) > 0;
        var kept = Read(
                "SELECT * FROM articles WHERE url=$p0",
                r => new Article(r.GetInt64(0), r.GetString(1), r.GetString(2), r.GetString(3), r.GetString(4)),
                uri
            )
            .First();
        if (changed)
            Chunk(kept.Id, kept.Title, kept.Body);
        return kept;
    }

    public void Body(long id, string body)
    {
        Exec("UPDATE articles SET body=$p1 WHERE id=$p0", id, body);
        Chunk(id, Read("SELECT title FROM articles WHERE id=$p0", r => r.GetString(0), id).First(), body);
    }

    public List<Article> Articles() =>
        Read("SELECT id,title,url,body,date,ifnull(feed,0),ifnull(seen,''),ifnull(links,'') FROM articles ORDER BY date DESC,id DESC", r => new Article(
            r.GetInt64(0),
            r.GetString(1),
            r.GetString(2),
            r.GetString(3),
            r.GetString(4)
        )
        {
            Feed = r.GetInt64(5),
            Seen = r.GetString(6),
            Links = r.GetString(7),
        });

    /// <summary>Every article without its text, for scoring sources (scores.md 2).</summary>
    public List<Article> ScoreArticles() =>
        Read("SELECT id,title,url,date,ifnull(feed,0),ifnull(seen,''),ifnull(links,'') FROM articles", r => new Article(
            r.GetInt64(0),
            r.GetString(1),
            r.GetString(2),
            "",
            r.GetString(3)
        )
        {
            Feed = r.GetInt64(4),
            Seen = r.GetString(5),
            Links = r.GetString(6),
        });

    /// <summary>The newest stories' titles and addresses, without their text.</summary>
    public List<(string Title, string Url)> RecentTitles(int n) =>
        Read("SELECT title,url FROM articles ORDER BY date DESC,id DESC LIMIT $p0", r => (r.GetString(0), r.GetString(1)), n);

    public List<CaseFile> Cases() =>
        Read("SELECT id,draft,status,notes,checks,model,date,meta FROM cases ORDER BY id DESC", r => new CaseFile(
            r.GetInt64(0),
            JsonSerializer.Deserialize<Draft>(r.GetString(1))!,
            r.GetString(2),
            r.GetString(3),
            r.GetInt32(4),
            r.GetString(5),
            r.GetString(6),
            JsonSerializer.Deserialize<CaseMeta>(r.IsDBNull(7) ? "{}" : r.GetString(7)) ?? new()
        ));

    public void SaveMeta(long id, CaseMeta meta) =>
        Exec("UPDATE cases SET meta=$p1 WHERE id=$p0", id, JsonSerializer.Serialize(meta));

    public void RemoveSample(string model, string urls)
    {
        // Nothing the sample brought, and nothing done in it, stays (guide.md 4).
        foreach (var table in new[] { "learned_patterns", "named_patterns" })
            Exec($"DELETE FROM {table} WHERE link IN (SELECT id FROM links WHERE case_id IN (SELECT id FROM cases WHERE model=$p0))", model);
        foreach (var table in new[] { "figures", "links", "followups", "case_sources", "hypotheses", "ideas" })
            Exec($"DELETE FROM {table} WHERE case_id IN (SELECT id FROM cases WHERE model=$p0)", model);
        var parties = Read(
            "SELECT subject FROM facts WHERE source IN (SELECT id FROM articles WHERE url LIKE $p0) "
                + "UNION SELECT object FROM facts WHERE object<>0 AND source IN (SELECT id FROM articles WHERE url LIKE $p0)",
            r => r.GetInt64(0),
            urls
        );
        Exec("DELETE FROM facts WHERE source IN (SELECT id FROM articles WHERE url LIKE $p0)", urls);
        foreach (var party in parties)
        {
            if (Read("SELECT 1 FROM facts WHERE subject=$p0 OR object=$p0 LIMIT 1", r => 1, party).Count > 0)
                continue;
            Exec("DELETE FROM aliases WHERE actor=$p0", party);
            Exec("DELETE FROM actors WHERE id=$p0", party);
        }
        foreach (var table in new[] { "passages WHERE article", "facts_read WHERE source", "mentions WHERE source", "mentions_read WHERE source", "misspellings WHERE source", "misspellings_read WHERE source", "source_info WHERE article", "snapshots WHERE article", "vectors WHERE source" })
            Exec($"DELETE FROM {table} IN (SELECT id FROM articles WHERE url LIKE $p0)", urls);
        Exec("DELETE FROM collection_items WHERE kind='source' AND ref IN (SELECT id FROM articles WHERE url LIKE $p0)", urls);
        Exec("DELETE FROM cases WHERE model=$p0", model);
        Exec(
            "DELETE FROM exhibits WHERE source IN (SELECT id FROM articles WHERE url LIKE $p0)",
            urls
        );
        Exec("DELETE FROM articles WHERE url LIKE $p0", urls);
    }

    public void RemoveFeed(long id) => Exec("DELETE FROM feeds WHERE id=$p0", id);

    public static readonly string[] Checklist =
    [
        "Quotations checked against the original sources",
        "Claims, attribution and uncertainty reviewed",
        "Legal review signed off",
        "Identifying information redacted where required",
        "Second source for every person named as a suspect",
        "Right of reply attempted for all named parties",
        "Speculation labeled as speculation, not fact",
    ];

    public static int ChecklistDone => (1 << Checklist.Length) - 1;

    public long SaveDraft(Draft draft, string model, IReadOnlyCollection<Article> evidence)
    {
        if (
            string.IsNullOrWhiteSpace(draft.Title)
            || string.IsNullOrWhiteSpace(draft.Summary)
            || draft.Claims is not { Length: > 0 and <= 12 }
        )
            throw new InvalidDataException(
                "The draft needs a headline, summary and one to twelve cited claims."
            );
        foreach (var c in draft.Claims)
        {
            var a = evidence.FirstOrDefault(x => x.Id == c.Source);
            if (
                a == null
                || string.IsNullOrWhiteSpace(c.Text)
                || string.IsNullOrWhiteSpace(c.Quote)
                || c.Quote.Trim().Length < 12
                || !(a.Title + " " + a.Body).Contains(
                    c.Quote.Trim(),
                    StringComparison.OrdinalIgnoreCase
                )
            )
                throw new InvalidDataException(
                    "A claim needs an exact supporting quotation from a retrieved source."
                );
        }
        return Insert(
            "INSERT INTO cases(draft,model) VALUES($p0,$p1)",
            JsonSerializer.Serialize(draft),
            model
        );
    }

    public void Review(long id, string notes, int checks) =>
        Exec(
            "UPDATE cases SET notes=$p1,checks=$p2 WHERE id=$p0 AND status='Review'",
            id,
            notes,
            checks
        );

    string Raw(long id) =>
        Read("SELECT draft FROM cases WHERE id=$p0", r => r.GetString(0), id).First();

    public void Revise(
        CaseFile original,
        string title,
        string summary,
        string question,
        IReadOnlyList<string> claims
    )
    {
        if (
            string.IsNullOrWhiteSpace(title)
            || string.IsNullOrWhiteSpace(summary)
            || claims.Count != original.Draft.Claims.Length
            || claims.Any(string.IsNullOrWhiteSpace)
        )
            throw new ArgumentException("Provide a headline, summary, and text for each claim.");
        var revised = original.Draft with
        {
            Title = title.Trim(),
            Summary = summary.Trim(),
            OpenQuestion = question.Trim(),
            Claims = original
                .Draft.Claims.Select((c, i) => c with { Text = claims[i].Trim() })
                .ToArray(),
        };
        var stored = Cases().FirstOrDefault(c => c.Id == original.Id);
        if (
            JsonSerializer.Serialize(stored?.Draft) != JsonSerializer.Serialize(original.Draft)
            || Exec(
                "UPDATE cases SET draft=$p1,checks=0,meta=json_set(meta,'$.States',json('[]')) WHERE id=$p0 AND status='Review' AND draft=$p2",
                original.Id,
                JsonSerializer.Serialize(revised),
                Raw(original.Id)
            ) != 1
        )
            throw new InvalidOperationException("This case changed. Reopen it before editing.");
    }

    public void Transition(long id, string status)
    {
        var changed = status switch
        {
            "Published" => Cases().First(c => c.Id == id).LegalClear
                ? Exec(
                    "UPDATE cases SET status='Published' WHERE id=$p0 AND status='Review' AND checks=$p1",
                    id,
                    ChecklistDone
                )
                : throw new InvalidOperationException(
                    "Clear every named individual before publishing."
                ),
            "Shelved" => Exec(
                "UPDATE cases SET status='Shelved' WHERE id=$p0 AND status='Review'",
                id
            ),
            "Review" => Exec(
                "UPDATE cases SET status='Review',checks=0 WHERE id=$p0 AND status IN ('Shelved','Published')",
                id
            ),
            _ => 0,
        };
        if (changed != 1)
            throw new InvalidOperationException(
                "Complete the review checklist before publishing, or reopen this file for review."
            );
    }

    public long Begin(string topic, string model) =>
        Insert(
            "INSERT INTO runs(topic,model,date) VALUES($p0,$p1,$p2)",
            topic,
            model,
            DateTime.UtcNow.ToString("O")
        );

    public void Log(long id, string line) =>
        Exec("UPDATE runs SET trace=trace || $p1 || char(10) WHERE id=$p0", id, line);

    public void Finish(long id, string state) =>
        Exec("UPDATE runs SET state=$p1 WHERE id=$p0", id, state);

    public List<Run> Runs() =>
        Read("SELECT id,topic,model,state,trace,date FROM runs ORDER BY id DESC LIMIT 100", r => new Run(
            r.GetInt64(0),
            r.GetString(1),
            r.GetString(2),
            r.GetString(3),
            r.GetString(4),
            r.IsDBNull(5) ? "" : r.GetString(5)
        ));

    public List<Exhibit> Exhibits() =>
        Read("SELECT * FROM exhibits ORDER BY id DESC", r => new Exhibit(
            r.GetInt64(0),
            r.GetInt64(1),
            LocalFile(r.GetString(2)),
            r.GetString(3),
            r.GetString(4)
        ));

    public void Exhibit(long source, string file, string description, string model) =>
        Exec(
            "INSERT INTO exhibits(source,file,description,model) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(source,file) DO UPDATE SET description=excluded.description,model=excluded.model",
            source,
            file,
            description,
            model
        );

    // ---- Subjects on the board -----------------------------------------------------

    public List<Figure> Figures(long caseId) =>
        Read(
            "SELECT id,case_id,name,kind,role,file,credit,license,page,origin,confirmed FROM figures WHERE case_id=$p0 ORDER BY id",
            r => new Figure(
                r.GetInt64(0),
                r.GetInt64(1),
                r.GetString(2),
                r.GetString(3),
                r.GetString(4),
                LocalFile(r.GetString(5)),
                r.GetString(6),
                r.GetString(7),
                r.GetString(8),
                r.GetString(9),
                r.GetBoolean(10)
            ),
            caseId
        );

    public static readonly string[] Kinds = ["person", "organization", "place", "thing", "event"];

    public void AddFigure(long caseId, string name, string kind, string role)
    {
        name = name.Trim();
        if (name.Length == 0)
            throw new ArgumentException("Give the subject a name.");
        Exec(
            "INSERT INTO figures(case_id,name,kind,role) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(case_id,name) DO UPDATE SET role=CASE WHEN excluded.role<>'' THEN excluded.role ELSE figures.role END",
            caseId,
            name,
            Kinds.Contains(kind) ? kind : "thing",
            role.Trim()
        );
    }

    /// <summary>Pins a picture to a subject. A picture the editor chose counts as confirmed.</summary>
    public void SetPicture(long caseId, string name, string file, Picture? source, bool confirmed) =>
        Exec(
            "UPDATE figures SET file=$p2,credit=$p3,license=$p4,page=$p5,origin=$p6,confirmed=$p7 WHERE case_id=$p0 AND name=$p1",
            caseId,
            name,
            file,
            source?.Credit ?? "",
            source?.License ?? "",
            source?.Page ?? "",
            source?.Origin ?? (file.Length > 0 ? "Added by the editor" : ""),
            confirmed
        );

    /// <summary>
    /// Holds automatic pictures picked under older, looser rules to the current ones. A picture
    /// the editor chose or confirmed is left alone. Returns how many were taken down.
    /// </summary>
    public int RecheckPictures()
    {
        var stale = Read(
            "SELECT f.case_id,f.name,f.kind,f.page,f.origin,f.license,c.draft,f.role FROM figures f JOIN cases c ON c.id=f.case_id WHERE f.confirmed=0 AND f.file<>''",
            r =>
            {
                var draft = System.Text.Json.JsonSerializer.Deserialize<Draft>(r.GetString(6));
                var page = r.GetString(3);
                var title = Uri.UnescapeDataString(page.Split('/').LastOrDefault() ?? "").Replace('_', ' ');
                var picture = new Picture("", "", title, "", r.GetString(5), page, r.GetString(4));
                var context =
                    (draft == null ? "" : draft.Title + " " + draft.Summary + " " + string.Join(" ", draft.Claims.Select(c => c.Text)))
                    + " " + r.GetString(7);
                var fits = Research.Ranked([picture], r.GetString(2), r.GetString(1), context).Any();
                return (Case: r.GetInt64(0), Name: r.GetString(1), Fits: fits);
            }
        ).Where(x => !x.Fits).ToList();
        foreach (var x in stale)
            SetPicture(x.Case, x.Name, "", null, false);
        return stale.Count;
    }

    public void ConfirmFigure(long caseId, string name) =>
        Exec("UPDATE figures SET confirmed=1 WHERE case_id=$p0 AND name=$p1", caseId, name);

    public void RemoveFigure(long caseId, string name) =>
        Exec("DELETE FROM figures WHERE case_id=$p0 AND name=$p1", caseId, name);

    Embedder? embedder;

    /// <summary>The newsroom's search-by-meaning index.</summary>
    public Embedder Vectors => embedder ??= new(this);

    public void Dispose()
    {
        embedder?.Dispose();
        db.Dispose();
    }

    public byte[]? Vector(long id, string model, string digest) =>
        Read(
                "SELECT data FROM vectors WHERE source=$p0 AND model=$p1 AND digest=$p2",
                r => (byte[])r[0],
                id,
                model,
                digest
            )
            .FirstOrDefault();

    public void PutVector(long id, string model, string digest, byte[] data) =>
        Exec("INSERT OR REPLACE INTO vectors VALUES($p0,$p1,$p2,$p3)", id, model, digest, data);
}
