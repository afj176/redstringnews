using System.Globalization;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>One thing the newsroom holds, as a search or browse result.</summary>
/// <param name="Kind">source, passage, fact or party</param>
/// <param name="Id">The source, passage, fact or party ID.</param>
/// <param name="Source">The source it comes from (0 for a party).</param>
public sealed record Hit(string Kind, long Id, long Source, string Title, string Text, string Date, double Score);

/// <summary>What to narrow a search to. Empty or zero means any.</summary>
public sealed record Narrow(string Kind = "", int Year = 0, long Case = 0, bool Trusted = false, bool Confidential = true);

public sealed record Collection(long Id, string Name, int Count, string Created);

/// <summary>Something kept in a collection: a source, passage, fact, party or link, with a note.</summary>
public sealed record Kept(long Id, long Collection, string Kind, long Ref, string Note, int Position);

/// <summary>A search the newsroom keeps running against what comes in.</summary>
public sealed record Watch(long Id, string Query, long Seen, string Created);

/// <summary>A dated copy of a source as it stood when it was cited.</summary>
public sealed record Snapshot(long Id, long Article, string Taken, string Sha256, string File, string Archive);

/// <summary>A party with how much is on file about it.</summary>
public sealed record PartyRow(long Id, string Name, string Kind, int Facts, int Sources);

/// <summary>Where a source came from, which decides how it is shown and how far it may travel.</summary>
public static class SourceKinds
{
    public const string Wire = "wire", Web = "web", Reference = "reference", Record = "record", Document = "document", Paper = "paper", File = "file";

    public static readonly (string Key, string Label)[] All =
    [
        (Wire, "News and wire"),
        (Web, "Web pages"),
        (Reference, "Reference"),
        (Record, "Public records"),
        (Document, "Documents"),
        (Paper, "Research papers"),
        (File, "Your files"),
    ];

    public static string Label(string kind) => All.FirstOrDefault(k => k.Key == kind).Label ?? "Sources";

    static readonly string[] records =
    [
        "usaspending.gov", "fec.gov", "lda.gov", "lda.senate.gov", "sec.gov", "gleif.org", "icij.org/offshoreleaks", "offshoreleaks.icij.org",
        "treasury.gov", "ofac", "projects.propublica.org/nonprofits", "federalregister.gov", "regulations.gov", "govinfo.gov",
        "congress.gov", "courtlistener.com", "littlesis.org", "rdap", "opensanctions.org",
    ];

    static readonly string[] documents = ["documentcloud.org", "archive.org/details", "archive.org/stream", "loc.gov", "chroniclingamerica"];
    static readonly string[] papers = ["openalex.org", "pubmed", "ncbi.nlm.nih.gov", "arxiv.org", "doi.org", "crossref.org"];
    static readonly string[] reference = ["wikipedia.org", "wikidata.org", "openstreetmap.org", "wikimedia.org"];

    /// <summary>Kind of a source, from where it lives.</summary>
    public static string Of(Article a)
    {
        if (a.Url.StartsWith("file:", StringComparison.OrdinalIgnoreCase))
            return File;
        var url = a.Url.ToLowerInvariant();
        if (records.Any(url.Contains))
            return Record;
        if (documents.Any(url.Contains))
            return Document;
        if (papers.Any(url.Contains))
            return Paper;
        if (reference.Any(url.Contains))
            return Reference;
        return a.Date.Length >= 4 && !url.Contains("web.archive.org") && LooksLikeNews(url) ? Wire : Web;
    }

    static bool LooksLikeNews(string url) =>
        Regex.IsMatch(url, @"/(news|world|politics|article|story|\d{4}/\d{2}/)") || url.Contains("bbc.") || url.Contains("theguardian.") || url.Contains("propublica.org") || url.Contains("icij.org");

    /// <summary>The year a source was published, when its date says.</summary>
    public static int Year(string date) =>
        date.Length >= 4 && int.TryParse(date[..4], out var y) && y is > 1700 and < 2200 ? y : 0;
}

public sealed partial class Desk
{
    void OpenHoldings()
    {
        Exec(
            """
            PRAGMA secure_delete=ON;
            CREATE TABLE IF NOT EXISTS source_info(article INTEGER PRIMARY KEY,confidential INTEGER DEFAULT 0,origin TEXT DEFAULT '',sha256 TEXT DEFAULT '',added TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE INDEX IF NOT EXISTS source_info_sha ON source_info(sha256);
            CREATE TABLE IF NOT EXISTS collections(id INTEGER PRIMARY KEY,name TEXT NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE IF NOT EXISTS collection_items(id INTEGER PRIMARY KEY,collection INTEGER NOT NULL,kind TEXT NOT NULL,ref INTEGER NOT NULL,note TEXT DEFAULT '',position INTEGER DEFAULT 0,UNIQUE(collection,kind,ref));
            CREATE TABLE IF NOT EXISTS watches(id INTEGER PRIMARY KEY,query TEXT UNIQUE NOT NULL,seen INTEGER DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE IF NOT EXISTS snapshots(id INTEGER PRIMARY KEY,article INTEGER NOT NULL,taken TEXT NOT NULL,sha256 TEXT NOT NULL,file TEXT NOT NULL,archive TEXT DEFAULT '');
            """
        );
    }

    // ---- Sources ------------------------------------------------------------------------

    /// <summary>Sources a web investigation may see: everything but what is marked confidential.</summary>
    public List<Article> Shareable()
    {
        var secret = Confidential();
        return Articles().Where(a => !secret.Contains(a.Id)).ToList();
    }

    public HashSet<long> Confidential() =>
        Read("SELECT article FROM source_info WHERE confidential=1", r => r.GetInt64(0)).ToHashSet();

    public bool IsConfidential(long article) =>
        Read("SELECT 1 FROM source_info WHERE article=$p0 AND confidential=1", r => 1, article).Count > 0;

    public void SetConfidential(long article, bool confidential) =>
        Exec(
            "INSERT INTO source_info(article,confidential) VALUES($p0,$p1) ON CONFLICT(article) DO UPDATE SET confidential=excluded.confidential",
            article,
            confidential ? 1 : 0
        );

    /// <summary>Records where an imported file came from and its fingerprint, to spot it if it comes in again.</summary>
    public void SetOrigin(long article, string origin, string sha256, bool confidential) =>
        Exec(
            "INSERT INTO source_info(article,confidential,origin,sha256) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(article) DO UPDATE SET confidential=excluded.confidential,origin=excluded.origin,sha256=excluded.sha256",
            article,
            confidential ? 1 : 0,
            origin,
            sha256
        );

    /// <summary>Stores a file from this PC as a source. Its address is the file's own path.</summary>
    public Article KeepFile(string title, string path, string body, string date)
    {
        var uri = new Uri(Path.GetFullPath(path)).AbsoluteUri;
        var changed = Exec(
            "INSERT INTO articles(title,url,body,date) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(url) DO UPDATE SET title=excluded.title,body=excluded.body,date=excluded.date WHERE excluded.body<>articles.body",
            title,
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

    public long SourceWithFingerprint(string sha256) =>
        Read("SELECT article FROM source_info WHERE sha256=$p0", r => r.GetInt64(0), sha256).FirstOrDefault();

    public string OriginOf(long article) =>
        Read("SELECT origin FROM source_info WHERE article=$p0", r => r.GetString(0), article).FirstOrDefault() ?? "";

    /// <summary>Which cases use each source.</summary>
    public Dictionary<long, List<long>> CasesBySource()
    {
        var map = new Dictionary<long, List<long>>();
        foreach (var c in Cases())
            foreach (var s in CaseSources(c.Id))
                (map.TryGetValue(s, out var list) ? list : map[s] = []).Add(c.Id);
        return map;
    }

    /// <summary>Removes a source and everything drawn from it. Cases that cite it keep their quotes.</summary>
    public void Forget(long article) =>
        Batch(() =>
        {
            foreach (var table in new[] { "passages WHERE article", "facts WHERE source", "facts_read WHERE source", "mentions WHERE source", "mentions_read WHERE source", "misspellings WHERE source", "misspellings_read WHERE source", "case_sources WHERE source", "source_info WHERE article", "snapshots WHERE article", "exhibits WHERE source", "vectors WHERE source" })
                Exec($"DELETE FROM {table}=$p0", article);
            Exec("DELETE FROM collection_items WHERE kind='source' AND ref=$p0", article);
            Exec("DELETE FROM articles WHERE id=$p0", article);
        });

    // ---- Search and browse -------------------------------------------------------------

    /// <summary>
    /// Searches everything held, by words and by meaning. With no query, lists what is held,
    /// newest first. Modes: everything, sources, passages, facts, parties.
    /// </summary>
    public List<Hit> Search(string query, float[]? vector, string mode, Narrow narrow, int limit = 60)
    {
        query = query.Trim();
        var articles = Articles().ToDictionary(a => a.Id);
        var secret = Confidential();
        var byCase = narrow.Case > 0 ? CaseSources(narrow.Case).ToHashSet() : null;
        bool Allowed(long source)
        {
            if (!articles.TryGetValue(source, out var a))
                return false;
            if (!narrow.Confidential && secret.Contains(source))
                return false;
            if (narrow.Kind.Length > 0 && SourceKinds.Of(a) != narrow.Kind)
                return false;
            if (byCase != null && !byCase.Contains(source))
                return false;
            return true;
        }
        bool InYear(string date) => narrow.Year == 0 || SourceKinds.Year(date) == narrow.Year;
        var hits = new List<Hit>();

        if (mode is "everything" or "parties")
            foreach (var p in Parties(query, mode == "parties" ? limit : 4))
                hits.Add(new("party", p.Id, 0, p.Name, $"{p.Facts} fact{(p.Facts == 1 ? "" : "s")} from {p.Sources} source{(p.Sources == 1 ? "" : "s")}", "", 1000 + p.Facts));

        if (mode is "everything" or "sources" or "passages")
        {
            if (query.Length == 0)
            {
                foreach (var a in articles.Values.Where(a => Allowed(a.Id) && InYear(a.Date)).Take(limit))
                    hits.Add(new("source", a.Id, a.Id, a.Title, Lead(a.Body), a.Date, 0));
            }
            else
            {
                var found = Find(query, vector, 240).Where(p => Allowed(p.Passage.Article) && InYear(articles[p.Passage.Article].Date)).ToList();
                if (mode == "passages")
                    hits.AddRange(found.Take(limit).Select(p => new Hit("passage", p.Passage.Id, p.Passage.Article, articles[p.Passage.Article].Title, p.Passage.Text, articles[p.Passage.Article].Date, p.Score)));
                else
                    hits.AddRange(found.GroupBy(p => p.Passage.Article).Take(limit).Select(g =>
                    {
                        var best = g.First();
                        var a = articles[g.Key];
                        return new Hit("source", a.Id, a.Id, a.Title, best.Passage.Text, a.Date, g.Sum(x => x.Score));
                    }));
            }
        }

        if (mode is "facts" || (mode == "everything" && query.Length > 0))
        {
            var facts = FindFacts(query, vector, mode == "facts" ? limit * 2 : 12)
                .Where(f => Allowed(f.Source) && (narrow.Year == 0 || SourceKinds.Year(f.Date) == narrow.Year))
                .Where(f => !narrow.Trusted || f.Status is "accepted" or "record");
            hits.AddRange(facts.Take(mode == "facts" ? limit : 8).Select(f => new Hit("fact", f.Id, f.Source, f.Sentence, f.Quote, f.Date, 0)));
        }
        return hits;
    }

    static string Lead(string body)
    {
        var text = Regex.Replace(body, @"\s+", " ").Trim();
        return text.Length > 320 ? text[..320] + "…" : text;
    }

    /// <summary>Facts whose parties or quotation match the words, then those nearest in meaning.</summary>
    public List<Fact> FindFacts(string query, float[]? vector, int limit)
    {
        if (query.Length == 0)
            return Read(FactColumns + " WHERE f.status<>'rejected' ORDER BY f.id DESC LIMIT $p0", ReadFact, limit);
        var terms = Index.Terms(query).Take(6).ToList();
        var found = new List<Fact>();
        if (terms.Count > 0)
        {
            var where = string.Join(" AND ", terms.Select((_, i) => $"(lower(f.quote) LIKE $p{i} OR lower(s.name) LIKE $p{i} OR lower(ifnull(o.name,'')) LIKE $p{i} OR lower(f.value) LIKE $p{i})"));
            found = Read(FactColumns + $" WHERE f.status<>'rejected' AND {where} ORDER BY f.date DESC LIMIT {limit}", ReadFact, terms.Select(t => (object)$"%{t}%").ToArray());
        }
        if (vector != null && vec && found.Count < limit)
        {
            var near = Nearest(true, vector, limit).Where(n => n.Distance < .45).Select(n => n.Id).ToList();
            var seen = found.Select(f => f.Id).ToHashSet();
            found.AddRange(FactsByIds(near.Where(id => !seen.Contains(id))).Where(f => f.Status != "rejected"));
        }
        return found.Take(limit).ToList();
    }

    /// <summary>Parties whose names match, most documented first; all of them with no query.</summary>
    public List<PartyRow> Parties(string query, int limit)
    {
        const string counts = "SELECT a.id,a.name,a.kind,(SELECT count(*) FROM facts f WHERE (f.subject=a.id OR f.object=a.id) AND f.status<>'rejected') n,(SELECT count(DISTINCT source) FROM facts f WHERE (f.subject=a.id OR f.object=a.id) AND f.status<>'rejected') s FROM actors a";
        var key = NameKey(query);
        var rows = key.Length < 2
            ? Read(counts + " ORDER BY n DESC LIMIT $p0", ReadParty, limit)
            : Read(counts + " WHERE a.id IN (SELECT actor FROM aliases WHERE alias LIKE $p0) OR a.key LIKE $p0 ORDER BY n DESC LIMIT $p1", ReadParty, $"%{key}%", limit);
        return rows.Where(r => r.Facts > 0).ToList();
    }

    static PartyRow ReadParty(Microsoft.Data.Sqlite.SqliteDataReader r) =>
        new(r.GetInt64(0), r.GetString(1), r.GetString(2), r.GetInt32(3), r.GetInt32(4));

    public PartyRow? Party(long id) =>
        Parties("", int.MaxValue).FirstOrDefault(p => p.Id == id)
        ?? (ActorById(id) is { } a ? new PartyRow(a.Id, a.Name, a.Kind, 0, 0) : null);

    /// <summary>The names a party is on file under, as stored (lower case, without titles).</summary>
    public List<string> Aliases(long actor) =>
        Read("SELECT alias FROM aliases WHERE actor=$p0 AND alias NOT LIKE '~%' ORDER BY length(alias) DESC", r => r.GetString(0), actor);

    /// <summary>
    /// Takes a name back out of a party it was wrongly merged into. The name becomes a party of
    /// its own, and facts whose quotation uses that name and not the party's own name go with it.
    /// </summary>
    public long Split(long actor, string alias)
    {
        var party = ActorById(actor) ?? throw new InvalidOperationException("That party is no longer on file.");
        if (NameKey(party.Name) == alias)
            throw new InvalidOperationException("That is the party's own name. Split off one of its other names.");
        var name = CultureInfo.InvariantCulture.TextInfo.ToTitleCase(alias);
        long fresh = 0;
        Batch(() =>
        {
            fresh = Insert("INSERT INTO actors(name,kind,key) VALUES($p0,$p1,$p2) ON CONFLICT(key) DO UPDATE SET name=excluded.name", name, party.Kind, alias + "#" + Guid.NewGuid().ToString("N")[..6]);
            Exec("UPDATE aliases SET actor=$p1 WHERE alias=$p0", alias, fresh);
            foreach (var f in FactsAbout(actor))
            {
                if (!Facts.Named(alias, f.Quote, party.Kind == "person") || Facts.Named(party.Name, f.Quote, party.Kind == "person"))
                    continue;
                if (f.Subject == actor)
                    Exec("UPDATE OR IGNORE facts SET subject=$p1,embedded=0 WHERE id=$p0", f.Id, fresh);
                else
                    Exec("UPDATE OR IGNORE facts SET object=$p1,embedded=0 WHERE id=$p0", f.Id, fresh);
            }
        });
        return fresh;
    }

    /// <summary>Joins two parties the newsroom has as separate, keeping the first's name.</summary>
    public void Merge(long keep, long other)
    {
        if (keep == other)
            return;
        Batch(() =>
        {
            Exec("UPDATE actors SET fine=(SELECT fine FROM actors WHERE id=$p0) WHERE id=$p1 AND fine=''", other, keep);
            Exec("UPDATE OR IGNORE facts SET subject=$p1 WHERE subject=$p0", other, keep);
            Exec("UPDATE OR IGNORE facts SET object=$p1 WHERE object=$p0", other, keep);
            Exec("DELETE FROM facts WHERE subject=$p0 OR object=$p0", other);
            Exec("UPDATE aliases SET actor=$p1 WHERE actor=$p0", other, keep);
            Exec("DELETE FROM actors WHERE id=$p0", other);
        });
    }

    // ---- Editing facts ------------------------------------------------------------------

    /// <summary>Corrects a fact. An editor's correction counts as checked.</summary>
    public void EditFact(long id, string relation, string other, string otherKind, string date)
    {
        var fact = FactsByIds([id]).FirstOrDefault() ?? throw new InvalidOperationException("That fact is no longer on file.");
        bool party = Desk.Kinds.Contains(otherKind);
        var obj = party ? Resolve(other, otherKind, fact.Source) : 0;
        if (party && obj == 0)
            throw new ArgumentException("Name the other party.");
        Exec(
            "UPDATE OR REPLACE facts SET relation=$p1,object=$p2,value=$p3,date=$p4,status='accepted',origin=CASE WHEN origin='record' THEN 'record' ELSE 'editor' END,embedded=0 WHERE id=$p0",
            id,
            relation,
            obj,
            party ? "" : other.Trim(),
            Facts.Day(date)
        );
    }

    /// <summary>
    /// Adds a fact an editor read in a source. The quotation must be in the source, so every
    /// fact on file can be traced to words someone actually wrote.
    /// </summary>
    public long AddEditorFact(string subject, string subjectKind, string relation, string other, string otherKind, string date, Article source, string quote)
    {
        // An editor pastes the words, so they must be there: no loose matching to a nearby sentence.
        static string Plain(string s) =>
            Regex.Replace(s.Replace('’', '\'').Replace('‘', '\'').Replace('“', '"').Replace('”', '"'), @"\s+", " ").Trim().Trim('"');
        var wanted = Plain(quote ?? "");
        var whole = Plain(source.Title + " " + source.Body);
        var at = wanted.Length >= 12 ? whole.IndexOf(wanted, StringComparison.OrdinalIgnoreCase) : -1;
        if (at < 0)
            throw new ArgumentException("That quotation is not in the source. Copy the sentence exactly as it appears.");
        var exact = whole.Substring(at, wanted.Length);
        var s = Resolve(subject, subjectKind, source.Id);
        bool party = Desk.Kinds.Contains(otherKind);
        var o = party ? Resolve(other, otherKind, source.Id) : 0;
        if (s == 0 || (party && o == 0) || (!party && other.Trim().Length == 0))
            throw new ArgumentException("Name both parties.");
        var id = AddFact(s, relation, o, party ? "" : other, Facts.Day(date), source.Id, exact, "editor");
        if (id > 0)
            JudgeFact(id, true);
        return id;
    }

    // ---- Resurfacing --------------------------------------------------------------------

    /// <summary>
    /// Facts in sources no case uses yet that involve parties of an open case: material that
    /// came in for nothing in particular and now matters.
    /// </summary>
    public List<(CaseFile Case, Fact Fact)> Resurfaced(int limit)
    {
        var used = CasesBySource();
        var found = new List<(CaseFile, Fact)>();
        var all = AllFacts();
        foreach (var c in Cases().Where(c => c.Status == "Review"))
        {
            var sources = CaseSources(c.Id).ToHashSet();
            var parties = all.Where(f => sources.Contains(f.Source)).SelectMany(f => new[] { f.Subject, f.Object }).Where(id => id > 0).ToHashSet();
            foreach (var f in all.Where(f => !used.ContainsKey(f.Source) && (parties.Contains(f.Subject) || parties.Contains(f.Object))).OrderByDescending(f => f.Id).Take(3))
                found.Add((c, f));
        }
        return found.OrderByDescending(x => x.Item2.Id).Take(limit).ToList();
    }

    // ---- Collections --------------------------------------------------------------------

    public List<Collection> Collections() =>
        Read(
            "SELECT c.id,c.name,(SELECT count(*) FROM collection_items i WHERE i.collection=c.id),c.created FROM collections c ORDER BY c.id",
            r => new Collection(r.GetInt64(0), r.GetString(1), r.GetInt32(2), r.GetString(3))
        );

    public long AddCollection(string name) =>
        Insert("INSERT INTO collections(name) VALUES($p0)", name.Trim().Length > 0 ? name.Trim() : "Untitled collection");

    public void RenameCollection(long id, string name) =>
        Exec("UPDATE collections SET name=$p1 WHERE id=$p0", id, name.Trim());

    public void DeleteCollection(long id) =>
        Batch(() =>
        {
            Exec("DELETE FROM collection_items WHERE collection=$p0", id);
            Exec("DELETE FROM collections WHERE id=$p0", id);
        });

    public List<Kept> Items(long collection) =>
        Read(
            "SELECT id,collection,kind,ref,note,position FROM collection_items WHERE collection=$p0 ORDER BY position,id",
            r => new Kept(r.GetInt64(0), r.GetInt64(1), r.GetString(2), r.GetInt64(3), r.GetString(4), r.GetInt32(5)),
            collection
        );

    /// <summary>Adds things to a collection, at the end. Returns how many were new to it.</summary>
    public int AddToCollection(long collection, IEnumerable<(string Kind, long Ref)> things)
    {
        int added = 0;
        Batch(() =>
        {
            var next = Read("SELECT ifnull(max(position),0)+1 FROM collection_items WHERE collection=$p0", r => r.GetInt32(0), collection).First();
            foreach (var (kind, id) in things)
                added += Exec("INSERT OR IGNORE INTO collection_items(collection,kind,ref,position) VALUES($p0,$p1,$p2,$p3)", collection, kind, id, next++);
        });
        return added;
    }

    public void NoteItem(long item, string note) => Exec("UPDATE collection_items SET note=$p1 WHERE id=$p0", item, note.Trim());

    public void RemoveItem(long item) => Exec("DELETE FROM collection_items WHERE id=$p0", item);

    /// <summary>Moves an item up (negative) or down (positive) within its collection.</summary>
    public void MoveItem(long item, int by)
    {
        var col = Read("SELECT collection FROM collection_items WHERE id=$p0", r => r.GetInt64(0), item).FirstOrDefault();
        var list = Items(col);
        var at = list.FindIndex(i => i.Id == item);
        var to = Math.Clamp(at + by, 0, list.Count - 1);
        if (at < 0 || to == at)
            return;
        var moving = list[at];
        list.RemoveAt(at);
        list.Insert(to, moving);
        Batch(() =>
        {
            for (int i = 0; i < list.Count; i++)
                Exec("UPDATE collection_items SET position=$p1 WHERE id=$p0", list[i].Id, i);
        });
    }

    // ---- Watched searches --------------------------------------------------------------

    public List<Watch> Watches() =>
        Read("SELECT id,query,seen,created FROM watches ORDER BY id", r => new Watch(r.GetInt64(0), r.GetString(1), r.GetInt64(2), r.GetString(3)));

    public void AddWatch(string query) =>
        Exec("INSERT OR IGNORE INTO watches(query,seen) VALUES($p0,(SELECT ifnull(max(id),0) FROM articles))", query.Trim());

    public void DropWatch(long id) => Exec("DELETE FROM watches WHERE id=$p0", id);

    /// <summary>Marks everything held now as seen for a watched search.</summary>
    public void SeenWatch(long id) => Exec("UPDATE watches SET seen=(SELECT ifnull(max(id),0) FROM articles) WHERE id=$p0", id);

    /// <summary>Sources that arrived after a watch was last looked at and match its words.</summary>
    public int Fresh(Watch w)
    {
        var terms = Index.Terms(w.Query).Take(8).ToList();
        if (terms.Count == 0)
            return 0;
        var match = string.Join(" AND ", terms.Select(t => "\"" + t.Replace("\"", "") + "\""));
        return Read(
            "SELECT count(DISTINCT p.article) FROM passage_text t JOIN passages p ON p.id=t.rowid WHERE passage_text MATCH $p0 AND p.article>$p1",
            r => r.GetInt32(0),
            match,
            w.Seen
        ).First();
    }

    // ---- Kept copies --------------------------------------------------------------------

    public void AddSnapshot(long article, string taken, string sha256, string file, string archive) =>
        Exec("INSERT INTO snapshots(article,taken,sha256,file,archive) VALUES($p0,$p1,$p2,$p3,$p4)", article, taken, sha256, file, archive);

    public List<Snapshot> Snapshots(long article) =>
        Read(
            "SELECT id,article,taken,sha256,file,archive FROM snapshots WHERE article=$p0 ORDER BY taken DESC",
            r => new Snapshot(r.GetInt64(0), r.GetInt64(1), r.GetString(2), r.GetString(3), LocalFile(r.GetString(4)), r.GetString(5)),
            article
        );

    /// <summary>A consistent copy of the whole database, safe to take while the app runs.</summary>
    public void CopyDatabase(string path)
    {
        if (File.Exists(path))
            File.Delete(path);
        Exec("VACUUM INTO $p0", path);
    }
}
