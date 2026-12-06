using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using Microsoft.Data.Sqlite;

namespace Newsroom;

/// <summary>A person, organization, place, thing or event the newsroom has facts about.</summary>
public sealed record Actor(long Id, string Name, string Kind, string Wikidata);

/// <summary>
/// One sourced statement: who did what to whom, and when, with the exact words that say so.
/// Model-read facts start as "found"; facts read straight from an official record start as
/// "record". Editors accept or reject either.
/// </summary>
public sealed record Fact(
    long Id,
    long Subject,
    string SubjectName,
    string SubjectKind,
    string Relation,
    long Object,
    string ObjectName,
    string ObjectKind,
    string Value,
    string Date,
    long Source,
    string Quote,
    string Status,
    string Origin,
    string Modality = "stated",
    string Phrase = "",
    string Amount = "",
    string Role = "",
    string Place = "",
    string Until = ""
)
{
    public string Target => Object > 0 ? ObjectName : Value;

    /// <summary>The fact as a sentence; a fact the source does not state as plain fact says so.</summary>
    public string Sentence =>
        $"{SubjectName} {Facts.Phrase(Relation)} {Target}".Trim()
        + (Date.Length > 0 ? $" ({Date})" : "")
        + (Modality is "" or "stated" ? "" : Modality == "not" ? " [did not happen]" : $" [{Modality}]");
}

/// <summary>What a fact carries beyond who, what and when: the source's own wording, how sure it is, and qualifiers.</summary>
public sealed record FactDetail(string Phrase, string Modality, string Amount, string Role, string Place, string Until);

/// <summary>A piece of a stored source, small enough to search and embed on its own.</summary>
public sealed record Passage(long Id, long Article, int Number, string Text);

/// <summary>
/// Something the connection finder noticed for a case: a chain of facts between two subjects,
/// a telling order of events, a subject that also appears elsewhere, or similar reporting.
/// </summary>
public sealed record Link(
    long Id,
    long Case,
    string Kind,
    string Signature,
    string Title,
    string Detail,
    long[] Facts,
    double Score,
    string Status,
    string Created,
    string Pattern = "",
    double Strength = 0,
    double Confidence = 0,
    string Support = "",
    string Against = "",
    string Reason = ""
);

/// <summary>A fact that would confirm or rule out a link, and where to look for it.</summary>
public sealed record FollowUp(
    long Id,
    long Case,
    long Link,
    string Question,
    string Tool,
    string Argument,
    string Status,
    string Result
);

public sealed partial class Desk
{
    SqliteTransaction? batch;
    bool vec;

    /// <summary>True when the bundled sqlite-vec extension loaded, so vectors can be searched.</summary>
    public bool CanSearchVectors => vec;

    void OpenMemory()
    {
        Exec(
            """
            CREATE TABLE IF NOT EXISTS passages(id INTEGER PRIMARY KEY,article INTEGER NOT NULL,n INTEGER NOT NULL,text TEXT NOT NULL,embedded INTEGER DEFAULT 0,UNIQUE(article,n));
            CREATE INDEX IF NOT EXISTS passages_article ON passages(article);
            CREATE VIRTUAL TABLE IF NOT EXISTS passage_text USING fts5(text,content='passages',content_rowid='id',tokenize='porter unicode61');
            CREATE TRIGGER IF NOT EXISTS passages_ai AFTER INSERT ON passages BEGIN INSERT INTO passage_text(rowid,text) VALUES(new.id,new.text); END;
            CREATE TRIGGER IF NOT EXISTS passages_ad AFTER DELETE ON passages BEGIN INSERT INTO passage_text(passage_text,rowid,text) VALUES('delete',old.id,old.text); END;
            CREATE TABLE IF NOT EXISTS actors(id INTEGER PRIMARY KEY,name TEXT NOT NULL,kind TEXT NOT NULL,key TEXT UNIQUE NOT NULL,wikidata TEXT DEFAULT '');
            CREATE TABLE IF NOT EXISTS aliases(alias TEXT PRIMARY KEY,actor INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS facts(id INTEGER PRIMARY KEY,subject INTEGER NOT NULL,relation TEXT NOT NULL,object INTEGER NOT NULL DEFAULT 0,value TEXT NOT NULL DEFAULT '',date TEXT NOT NULL DEFAULT '',source INTEGER NOT NULL,quote TEXT NOT NULL,status TEXT DEFAULT 'found',origin TEXT DEFAULT 'model',embedded INTEGER DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP,UNIQUE(subject,relation,object,value,source));
            CREATE INDEX IF NOT EXISTS facts_subject ON facts(subject);
            CREATE INDEX IF NOT EXISTS facts_object ON facts(object);
            CREATE INDEX IF NOT EXISTS facts_source ON facts(source);
            CREATE TABLE IF NOT EXISTS facts_read(source INTEGER PRIMARY KEY,digest TEXT NOT NULL,model TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS case_sources(case_id INTEGER NOT NULL,source INTEGER NOT NULL,PRIMARY KEY(case_id,source));
            CREATE TABLE IF NOT EXISTS links(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,kind TEXT NOT NULL,signature TEXT NOT NULL,title TEXT NOT NULL,detail TEXT NOT NULL,facts TEXT NOT NULL,score REAL NOT NULL,status TEXT DEFAULT 'new',created TEXT DEFAULT CURRENT_TIMESTAMP,UNIQUE(case_id,signature));
            CREATE TABLE IF NOT EXISTS mentions(source INTEGER NOT NULL,kind TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(source,kind,value));
            CREATE INDEX IF NOT EXISTS mentions_value ON mentions(kind,value);
            CREATE TABLE IF NOT EXISTS mentions_read(source INTEGER PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS misspellings(source INTEGER NOT NULL,word TEXT NOT NULL,PRIMARY KEY(source,word));
            CREATE INDEX IF NOT EXISTS misspellings_word ON misspellings(word);
            CREATE TABLE IF NOT EXISTS misspellings_read(source INTEGER PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS followups(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,link INTEGER NOT NULL DEFAULT 0,question TEXT NOT NULL,tool TEXT NOT NULL,argument TEXT NOT NULL,status TEXT DEFAULT 'open',result TEXT DEFAULT '',UNIQUE(case_id,question));
            CREATE TABLE IF NOT EXISTS named_patterns(id INTEGER PRIMARY KEY,name TEXT UNIQUE NOT NULL,pattern TEXT NOT NULL,link INTEGER NOT NULL DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE IF NOT EXISTS harvests(id INTEGER PRIMARY KEY,source INTEGER UNIQUE NOT NULL,template TEXT NOT NULL,key TEXT NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE IF NOT EXISTS learned_patterns(id INTEGER PRIMARY KEY,name TEXT UNIQUE NOT NULL,shape TEXT UNIQUE NOT NULL,pattern TEXT NOT NULL,link INTEGER NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE IF NOT EXISTS ideas(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,idea TEXT NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE IF NOT EXISTS hypotheses(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,key TEXT NOT NULL,watched INTEGER NOT NULL DEFAULT 0,doubted INTEGER NOT NULL DEFAULT 0,score REAL NOT NULL DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP,UNIQUE(case_id,key));
            CREATE TABLE IF NOT EXISTS packs(id TEXT PRIMARY KEY,name TEXT NOT NULL,version TEXT NOT NULL,author TEXT NOT NULL,about TEXT NOT NULL DEFAULT '',sources TEXT NOT NULL DEFAULT '[]',imported TEXT DEFAULT CURRENT_TIMESTAMP);
            """
        );
        // Facts and parties gained the source's wording, modality, qualifiers and finer kinds;
        // links gained their pattern, strength, confidence, for and against, and a dismissal reason.
        foreach (var (table, column, type) in new[]
        {
            ("facts", "phrase", "TEXT NOT NULL DEFAULT ''"),
            ("facts", "modality", "TEXT NOT NULL DEFAULT 'stated'"),
            ("facts", "amount", "TEXT NOT NULL DEFAULT ''"),
            ("facts", "role", "TEXT NOT NULL DEFAULT ''"),
            ("facts", "place", "TEXT NOT NULL DEFAULT ''"),
            ("facts", "ends", "TEXT NOT NULL DEFAULT ''"),
            ("actors", "fine", "TEXT NOT NULL DEFAULT ''"),
            ("links", "pattern", "TEXT NOT NULL DEFAULT ''"),
            ("links", "strength", "REAL NOT NULL DEFAULT 0"),
            ("links", "confidence", "REAL NOT NULL DEFAULT 0"),
            ("links", "support", "TEXT NOT NULL DEFAULT ''"),
            ("links", "against", "TEXT NOT NULL DEFAULT ''"),
            ("links", "reason", "TEXT NOT NULL DEFAULT ''"),
        })
            if (Read($"SELECT name FROM pragma_table_info('{table}') WHERE name='{column}'", r => 1).Count == 0)
                Exec($"ALTER TABLE {table} ADD COLUMN {column} {type}");
        try
        {
            var library = Path.Combine(AppContext.BaseDirectory, "native", "vec0.dll");
            if (File.Exists(library))
            {
                db.EnableExtensions(true);
                db.LoadExtension(library, "sqlite3_vec_init");
                vec = true;
            }
        }
        catch (SqliteException)
        {
            vec = false;
        }
        // Sources stored before passages existed are split once.
        var pending = Read(
            "SELECT id,title,body FROM articles WHERE id NOT IN (SELECT article FROM passages)",
            r => (r.GetInt64(0), r.GetString(1), r.GetString(2))
        );
        if (pending.Count > 0)
            Batch(() =>
            {
                foreach (var (id, title, body) in pending)
                    Chunk(id, title, body);
            });
        // Sources stored before identifiers were read are read once.
        var unread = Read(
            "SELECT id,title,body FROM articles WHERE id NOT IN (SELECT source FROM mentions_read)",
            r => (r.GetInt64(0), r.GetString(1), r.GetString(2))
        );
        if (unread.Count > 0)
            Batch(() =>
            {
                foreach (var (id, title, body) in unread)
                    Mention(id, title, body);
            });
        // Sources stored before misspellings were read are read once.
        var unspelt = Read(
            "SELECT id,title,body FROM articles WHERE id NOT IN (SELECT source FROM misspellings_read)",
            r => (r.GetInt64(0), r.GetString(1), r.GetString(2))
        );
        if (unspelt.Count > 0)
            Batch(() =>
            {
                foreach (var (id, title, body) in unspelt)
                    Misspell(id, title, body);
            });
    }

    /// <summary>Runs many writes as one transaction, which is far faster in SQLite.</summary>
    public void Batch(Action work)
    {
        if (batch != null)
        {
            work();
            return;
        }
        batch = db.BeginTransaction();
        try
        {
            work();
            batch.Commit();
        }
        catch
        {
            batch.Rollback();
            throw;
        }
        finally
        {
            batch.Dispose();
            batch = null;
        }
    }

    // ---- Passages ----------------------------------------------------------------------

    /// <summary>The title, then paragraphs packed into pieces of about 800 characters.</summary>
    public static List<string> Pieces(string title, string body)
    {
        var pieces = new List<string>();
        if (title.Trim().Length > 0)
            pieces.Add(title.Trim());
        var current = new StringBuilder();
        void Flush()
        {
            if (current.Length > 0)
                pieces.Add(current.ToString());
            current.Clear();
        }
        foreach (var paragraph in body.Split('\n').Select(p => p.Trim()).Where(p => p.Length > 0))
        {
            var sentences = Regex.Split(paragraph, @"(?<=[.!?])\s+(?=[\p{Lu}“""(])");
            foreach (var whole in sentences)
            {
                for (int start = 0; start < whole.Length; start += 800)
                {
                    var sentence = whole.Substring(start, Math.Min(800, whole.Length - start));
                    if (current.Length > 0 && current.Length + sentence.Length > 800)
                        Flush();
                    if (current.Length > 0)
                        current.Append(' ');
                    current.Append(sentence);
                }
            }
            if (current.Length > 500)
                Flush();
        }
        Flush();
        return pieces;
    }

    void Chunk(long article, string title, string body)
    {
        Batch(() =>
        {
            var old = Read("SELECT id FROM passages WHERE article=$p0", r => r.GetInt64(0), article);
            if (old.Count > 0 && HasTable("passage_vectors"))
                foreach (var id in old)
                    Exec("DELETE FROM passage_vectors WHERE rowid=$p0", id);
            Exec("DELETE FROM passages WHERE article=$p0", article);
            var pieces = Pieces(title, body);
            for (int i = 0; i < pieces.Count; i++)
                Exec("INSERT INTO passages(article,n,text) VALUES($p0,$p1,$p2)", article, i, pieces[i]);
            Mention(article, title, body);
            Misspell(article, title, body);
        });
    }

    /// <summary>Records the known misspellings a source contains (Ontology.Misspelt of title + newline + body).</summary>
    void Misspell(long article, string title, string body)
    {
        Exec("DELETE FROM misspellings WHERE source=$p0", article);
        foreach (var word in Ontology.Misspelt(title + "\n" + body))
            Exec("INSERT OR IGNORE INTO misspellings(source,word) VALUES($p0,$p1)", article, word);
        Exec("INSERT OR IGNORE INTO misspellings_read(source) VALUES($p0)", article);
    }

    /// <summary>The sources that contain a misspelling, oldest first.</summary>
    public List<long> SourcesMisspelling(string word) =>
        Read("SELECT source FROM misspellings WHERE word=$p0 ORDER BY source", r => r.GetInt64(0), word);

    /// <summary>Records the identifiers a source contains (Identifiers.Read of title + newline + body).</summary>
    void Mention(long article, string title, string body)
    {
        Exec("DELETE FROM mentions WHERE source=$p0", article);
        foreach (var m in Identifiers.Read(title + "\n" + body))
            Exec("INSERT OR IGNORE INTO mentions(source,kind,value) VALUES($p0,$p1,$p2)", article, m.Kind, m.Value);
        Exec("INSERT OR IGNORE INTO mentions_read(source) VALUES($p0)", article);
    }

    /// <summary>The identifiers a source contains, by kind then value.</summary>
    public List<Identifiers.Mention> Mentions(long source) =>
        Read("SELECT kind,value FROM mentions WHERE source=$p0 ORDER BY kind,value", r => new Identifiers.Mention(r.GetString(0), r.GetString(1)), source);

    /// <summary>The sources that contain an identifier, oldest first.</summary>
    public List<long> SourcesMentioning(string kind, string value) =>
        Read("SELECT source FROM mentions WHERE kind=$p0 AND value=$p1 ORDER BY source", r => r.GetInt64(0), kind, value);

    bool HasTable(string name) =>
        Read("SELECT 1 FROM sqlite_master WHERE name=$p0", r => 1, name).Count > 0;

    public (int Sources, int Passages, int Embedded, int Facts, int Actors) Holdings() =>
        Read(
                "SELECT (SELECT count(*) FROM articles),(SELECT count(*) FROM passages),(SELECT count(*) FROM passages WHERE embedded=1),(SELECT count(*) FROM facts WHERE status<>'rejected'),(SELECT count(*) FROM actors)",
                r => (r.GetInt32(0), r.GetInt32(1), r.GetInt32(2), r.GetInt32(3), r.GetInt32(4))
            )
            .First();

    // ---- Vectors -----------------------------------------------------------------------

    /// <summary>
    /// Makes the vector tables match an embedding model. Vectors from another model are not
    /// comparable, so changing models clears them and everything is embedded again.
    /// </summary>
    public void PrepareVectors(string stamp, int dimensions)
    {
        if (!vec)
            throw new InvalidOperationException("The vector search component (vec0.dll) is missing from the app folder.");
        if (Setting("vector-model") == stamp && HasTable("passage_vectors") && HasTable("fact_vectors"))
            return;
        Batch(() =>
        {
            Exec("DROP TABLE IF EXISTS passage_vectors");
            Exec("DROP TABLE IF EXISTS fact_vectors");
            Exec($"CREATE VIRTUAL TABLE passage_vectors USING vec0(embedding float[{dimensions}] distance_metric=cosine)");
            Exec($"CREATE VIRTUAL TABLE fact_vectors USING vec0(embedding float[{dimensions}] distance_metric=cosine)");
            Exec("UPDATE passages SET embedded=0");
            Exec("UPDATE facts SET embedded=0");
            Set("vector-model", stamp);
        });
    }

    public List<(long Id, string Text)> Unembedded(bool facts, int limit) =>
        facts
            ? Read(
                "SELECT f.id, s.name || ' ' || f.relation || ' ' || CASE WHEN f.object>0 THEN o.name ELSE f.value END || '. ' || f.quote FROM facts f JOIN actors s ON s.id=f.subject LEFT JOIN actors o ON o.id=f.object WHERE f.embedded=0 LIMIT $p0",
                r => (r.GetInt64(0), r.GetString(1)),
                limit
            )
            : Read("SELECT id,text FROM passages WHERE embedded=0 ORDER BY id DESC LIMIT $p0", r => (r.GetInt64(0), r.GetString(1)), limit);

    public void PutVectors(bool facts, IReadOnlyList<(long Id, float[] Vector)> rows)
    {
        var table = facts ? "fact_vectors" : "passage_vectors";
        Batch(() =>
        {
            foreach (var (id, vector) in rows)
            {
                Exec($"DELETE FROM {table} WHERE rowid=$p0", id);
                Exec($"INSERT INTO {table}(rowid,embedding) VALUES($p0,$p1)", id, Blob(vector));
                Exec($"UPDATE {(facts ? "facts" : "passages")} SET embedded=1 WHERE id=$p0", id);
            }
        });
    }

    static byte[] Blob(float[] v) => MemoryMarshal.AsBytes(v.AsSpan()).ToArray();

    /// <summary>Nearest passages or facts to a vector, with cosine distance.</summary>
    public List<(long Id, double Distance)> Nearest(bool facts, float[] vector, int k)
    {
        var table = facts ? "fact_vectors" : "passage_vectors";
        if (!vec || !HasTable(table))
            return [];
        return Read(
            $"SELECT rowid,distance FROM {table} WHERE embedding MATCH $p0 AND k=$p1 ORDER BY distance",
            r => (r.GetInt64(0), r.GetDouble(1)),
            Blob(vector),
            k
        );
    }

    public float[]? VectorOf(bool facts, long id)
    {
        var table = facts ? "fact_vectors" : "passage_vectors";
        if (!vec || !HasTable(table))
            return null;
        var bytes = Read($"SELECT embedding FROM {table} WHERE rowid=$p0", r => (byte[])r[0], id).FirstOrDefault();
        return bytes == null ? null : MemoryMarshal.Cast<byte, float>(bytes).ToArray();
    }

    // ---- Search ------------------------------------------------------------------------

    public List<Passage> PassagesOf(IEnumerable<long> ids)
    {
        var list = ids.Distinct().ToList();
        if (list.Count == 0)
            return [];
        return Read(
            $"SELECT id,article,n,text FROM passages WHERE id IN ({string.Join(",", list)})",
            r => new Passage(r.GetInt64(0), r.GetInt64(1), r.GetInt32(2), r.GetString(3))
        );
    }

    public List<Passage> PassagesOfArticle(long article) =>
        Read(
            "SELECT id,article,n,text FROM passages WHERE article=$p0 ORDER BY n",
            r => new Passage(r.GetInt64(0), r.GetInt64(1), r.GetInt32(2), r.GetString(3)),
            article
        );

    /// <summary>
    /// Word search (SQLite full-text, BM25) and meaning search (vectors) together, merged by
    /// reciprocal rank. Either half works alone when the other has nothing.
    /// </summary>
    public List<(Passage Passage, double Score)> Find(string query, float[]? vector, int limit = 20)
    {
        var score = new Dictionary<long, double>();
        var terms = Index.Terms(query).Take(16).ToList();
        if (terms.Count > 0)
        {
            var match = string.Join(" OR ", terms.Select(t => "\"" + t.Replace("\"", "") + "\""));
            var words = Read(
                "SELECT rowid FROM passage_text WHERE passage_text MATCH $p0 ORDER BY bm25(passage_text) LIMIT 80",
                r => r.GetInt64(0),
                match
            );
            for (int i = 0; i < words.Count; i++)
                score[words[i]] = score.GetValueOrDefault(words[i]) + 1.0 / (30 + i);
        }
        if (vector != null)
        {
            var near = Nearest(false, vector, 80);
            for (int i = 0; i < near.Count; i++)
                if (near[i].Distance < .6)
                    score[near[i].Id] = score.GetValueOrDefault(near[i].Id) + 1.0 / (30 + i);
        }
        var top = score.OrderByDescending(p => p.Value).Take(limit).ToList();
        var found = PassagesOf(top.Select(p => p.Key)).ToDictionary(p => p.Id);
        return top.Where(p => found.ContainsKey(p.Key)).Select(p => (found[p.Key], p.Value)).ToList();
    }

    public Article? ArticleById(long id) =>
        Read(
                "SELECT * FROM articles WHERE id=$p0",
                r => new Article(r.GetInt64(0), r.GetString(1), r.GetString(2), r.GetString(3), r.GetString(4)),
                id
            )
            .FirstOrDefault();

    // ---- Names -------------------------------------------------------------------------

    static readonly Regex title = new(
        @"^(the|mr|mrs|ms|miss|dr|prof|professor|sir|dame|gov|governor|former|sen|senator|rep|representative|congressman|congresswoman|president|vice president|mayor|judge|justice|ceo|chairman|chairwoman|chair|director|secretary|minister|commissioner|attorney general|lt|col|gen|general|sgt|capt|captain|rev|reverend)\s+",
        RegexOptions.IgnoreCase
    );

    static readonly HashSet<string> minor = ["of", "the", "and", "for", "on", "in", "at", "to", "&"];

    /// <summary>A name reduced for matching: no titles, possessives, punctuation or company suffix.</summary>
    public static string NameKey(string name)
    {
        var s = Research.Bare(name).ToLowerInvariant();
        s = Regex.Replace(s, @"['’]s\b", "");
        s = Regex.Replace(s, @"[^\p{L}\p{N}&]+", " ").Trim();
        for (var before = ""; before != s; )
        {
            before = s;
            s = title.Replace(s, "").Trim();
        }
        s = Regex.Replace(s, @"\s+(inc|llc|ltd|corp|corporation|co|plc|sa|ag|gmbh|lp|llp|company)$", "").Trim();
        return s;
    }

    /// <summary>"environmental protection agency" gives "epa".</summary>
    public static string Initials(string key) =>
        string.Concat(key.Split(' ', StringSplitOptions.RemoveEmptyEntries).Where(w => !minor.Contains(w)).Select(w => w[0]));

    long Alias(string alias) =>
        Read("SELECT actor FROM aliases WHERE alias=$p0", r => r.GetInt64(0), alias).FirstOrDefault();

    void AddAlias(string alias, long actor)
    {
        if (alias.Length > 1)
            Exec("INSERT OR IGNORE INTO aliases(alias,actor) VALUES($p0,$p1)", alias, actor);
    }

    public Actor? ActorById(long id) =>
        Read("SELECT id,name,kind,wikidata FROM actors WHERE id=$p0", r => new Actor(r.GetInt64(0), r.GetString(1), r.GetString(2), r.GetString(3)), id)
            .FirstOrDefault();

    /// <summary>The actor a name refers to, if the newsroom knows it, without creating one.</summary>
    public Actor? Known(string name)
    {
        var key = NameKey(name);
        var id = Alias(key);
        if (id == 0 && Regex.Match(name, @"\(([\p{Lu}][\p{L}&.]{1,9})\)") is { Success: true } m)
            id = Alias(NameKey(m.Groups[1].Value));
        // "Flint, Michigan" is Flint; "Acme Corp, Inc." is already handled by NameKey.
        if (id == 0 && name.IndexOf(',') is > 1 and var comma)
            id = Alias(NameKey(name[..comma]));
        return id == 0 ? null : ActorById(id);
    }

    /// <summary>
    /// Finds or creates the actor a name refers to. "EPA", "Environmental Protection Agency"
    /// and "Environmental Protection Agency (EPA)" become one; so do "Snyder" and "Rick Snyder"
    /// when the same source names both.
    /// </summary>
    public long Resolve(string name, string kind, long source = 0)
    {
        var key = NameKey(name);
        if (key.Length < 2)
            return 0;
        if (kind == "person" && source > 0 && Ontology.Unnamed(name))
        {
            // An unnamed person is someone only within one source: two "unnamed officials" in two
            // sources are two parties until a pattern or an editor says otherwise (research.md 6.3).
            var scoped = $"~unnamed {source} {key}";
            var known = Alias(scoped);
            if (known == 0)
                known = Insert(
                    "INSERT INTO actors(name,kind,key) VALUES($p0,'person',$p1) ON CONFLICT(key) DO UPDATE SET key=excluded.key",
                    Research.Bare(name).Trim(),
                    scoped
                );
            AddAlias(scoped, known);
            return known;
        }
        var id = Alias(key);
        var acronym = Regex.Match(name, @"\(([\p{Lu}][\p{L}&.]{1,9})\)");
        var shortKey = acronym.Success ? NameKey(acronym.Groups[1].Value) : "";
        if (id == 0 && shortKey.Length > 1)
            id = Alias(shortKey);
        var words = key.Split(' ');
        if (id == 0 && kind != "person" && words.Length >= 2)
        {
            // A long name whose initials are an acronym already on file is that acronym.
            var initials = Initials(key);
            var known = initials.Length >= 2 ? Alias(initials) : 0;
            if (known > 0 && ActorById(known) is { } a && a.Name.ToUpperInvariant() == a.Name)
            {
                id = known;
                Exec("UPDATE actors SET name=$p1 WHERE id=$p0", id, Research.Bare(name).Trim());
            }
        }
        if (id == 0 && kind != "person" && Regex.IsMatch(name.Trim(), @"^[\p{Lu}&.]{2,8}$"))
            id = Alias("~" + key);
        if (id == 0 && kind == "person" && words.Length == 1 && source > 0)
        {
            // A surname alone means the person of that surname the same source names in full.
            var full = Read(
                "SELECT DISTINCT a.id,a.key FROM actors a JOIN facts f ON (f.subject=a.id OR f.object=a.id) WHERE f.source=$p0 AND a.kind='person'",
                r => (r.GetInt64(0), r.GetString(1)),
                source
            ).Where(x => x.Item2.EndsWith(" " + key)).ToList();
            if (full.Count == 1)
                id = full[0].Item1;
        }
        if (id == 0)
            id = Insert(
                "INSERT INTO actors(name,kind,key) VALUES($p0,$p1,$p2) ON CONFLICT(key) DO UPDATE SET key=excluded.key",
                Research.Bare(name).Trim(),
                Kinds.Contains(kind) ? kind : "thing",
                key
            );
        AddAlias(key, id);
        AddAlias(shortKey, id);
        if (kind != "person" && words.Length >= 2 && Initials(key).Length >= 2)
            AddAlias("~" + Initials(key), id);
        return id;
    }

    /// <summary>Records an actor's Wikidata ID, merging any other actor with the same ID.</summary>
    public void Identify(long actor, string wikidata)
    {
        if (actor == 0 || !Regex.IsMatch(wikidata, @"^Q\d+$"))
            return;
        Batch(() =>
        {
            foreach (var other in Read("SELECT id FROM actors WHERE wikidata=$p0 AND id<>$p1", r => r.GetInt64(0), wikidata, actor))
            {
                Exec("UPDATE actors SET fine=(SELECT fine FROM actors WHERE id=$p0) WHERE id=$p1 AND fine=''", other, actor);
                Exec("UPDATE OR IGNORE facts SET subject=$p1 WHERE subject=$p0", other, actor);
                Exec("UPDATE OR IGNORE facts SET object=$p1 WHERE object=$p0", other, actor);
                Exec("DELETE FROM facts WHERE subject=$p0 OR object=$p0", other);
                Exec("UPDATE aliases SET actor=$p1 WHERE actor=$p0", other, actor);
                Exec("DELETE FROM actors WHERE id=$p0", other);
            }
            Exec("UPDATE actors SET wikidata=$p1 WHERE id=$p0", actor, wikidata);
        });
    }

    // ---- Facts -------------------------------------------------------------------------

    const string FactColumns =
        "SELECT f.id,f.subject,s.name,s.kind,f.relation,f.object,ifnull(o.name,''),ifnull(o.kind,''),f.value,f.date,f.source,f.quote,f.status,f.origin,f.modality,f.phrase,f.amount,f.role,f.place,f.ends FROM facts f JOIN actors s ON s.id=f.subject LEFT JOIN actors o ON o.id=f.object";

    static Fact ReadFact(SqliteDataReader r) =>
        new(
            r.GetInt64(0),
            r.GetInt64(1),
            r.GetString(2),
            r.GetString(3),
            r.GetString(4),
            r.GetInt64(5),
            r.GetString(6),
            r.GetString(7),
            r.GetString(8),
            r.GetString(9),
            r.GetInt64(10),
            r.GetString(11),
            r.GetString(12),
            r.GetString(13),
            r.GetString(14),
            r.GetString(15),
            r.GetString(16),
            r.GetString(17),
            r.GetString(18),
            r.GetString(19)
        );

    /// <summary>Stores a fact. Returns its ID, or 0 when the same fact from the same source is on file.</summary>
    public long AddFact(long subject, string relation, long obj, string value, string date, long source, string quote, string origin, FactDetail? detail = null)
    {
        if (subject == 0 || subject == obj)
            return 0;
        detail ??= new("", "stated", "", "", "", "");
        var added = Exec(
            "INSERT OR IGNORE INTO facts(subject,relation,object,value,date,source,quote,status,origin,phrase,modality,amount,role,place,ends) VALUES($p0,$p1,$p2,$p3,$p4,$p5,$p6,$p7,$p8,$p9,$p10,$p11,$p12,$p13,$p14)",
            subject,
            relation,
            obj,
            obj > 0 ? "" : value.Trim(),
            date,
            source,
            quote,
            origin == "record" ? "record" : "found",
            origin,
            detail.Phrase,
            detail.Modality,
            detail.Amount,
            detail.Role,
            detail.Place,
            detail.Until
        );
        return added == 0
            ? 0
            : Read("SELECT last_insert_rowid()", r => r.GetInt64(0)).First();
    }

    /// <summary>Gives a party its finer kind (as Ontology.Fine), unless it has one already.</summary>
    public void SetFine(long actor, string fine)
    {
        if (actor > 0 && fine != "")
            Exec("UPDATE actors SET fine=$p1 WHERE id=$p0 AND fine=''", actor, fine);
    }

    /// <summary>A party's finer kind, or "".</summary>
    public string Fine(long actor) => Read("SELECT fine FROM actors WHERE id=$p0", r => r.GetString(0), actor).FirstOrDefault() ?? "";

    public List<Fact> AllFacts() => Read(FactColumns + " WHERE f.status<>'rejected'", ReadFact);

    public List<Fact> FactsByIds(IEnumerable<long> ids)
    {
        var list = ids.Distinct().ToList();
        return list.Count == 0 ? [] : Read(FactColumns + $" WHERE f.id IN ({string.Join(",", list)})", ReadFact);
    }

    public List<Fact> FactsAbout(long actor) =>
        Read(FactColumns + " WHERE (f.subject=$p0 OR f.object=$p0) AND f.status<>'rejected' ORDER BY f.date", ReadFact, actor);

    public List<Fact> FactsFrom(IEnumerable<long> sources)
    {
        var list = sources.Distinct().ToList();
        return list.Count == 0 ? [] : Read(FactColumns + $" WHERE f.source IN ({string.Join(",", list)}) AND f.status<>'rejected'", ReadFact);
    }

    public void JudgeFact(long id, bool accepted) =>
        Exec("UPDATE facts SET status=$p1 WHERE id=$p0", id, accepted ? "accepted" : "rejected");

    public bool FactsRead(long source, string digest) =>
        Read("SELECT 1 FROM facts_read WHERE source=$p0 AND digest=$p1", r => 1, source, digest).Count > 0;

    public void MarkFactsRead(long source, string digest, string model) =>
        Exec(
            "INSERT INTO facts_read(source,digest,model) VALUES($p0,$p1,$p2) ON CONFLICT(source) DO UPDATE SET digest=excluded.digest,model=excluded.model",
            source,
            digest,
            model
        );

    /// <summary>Stored sources no model has read for facts yet, newest first.</summary>
    public List<Article> UnreadForFacts(int limit) =>
        Read(
            "SELECT * FROM articles WHERE id NOT IN (SELECT source FROM facts_read) AND length(body)>200 ORDER BY date DESC LIMIT $p0",
            r => new Article(r.GetInt64(0), r.GetString(1), r.GetString(2), r.GetString(3), r.GetString(4)),
            limit
        );

    // ---- Cases and their sources -------------------------------------------------------

    public void AddCaseSources(long caseId, IEnumerable<long> sources) =>
        Batch(() =>
        {
            foreach (var s in sources.Distinct())
                Exec("INSERT OR IGNORE INTO case_sources(case_id,source) VALUES($p0,$p1)", caseId, s);
        });

    /// <summary>Every source a case drew on: what the investigation read and what its claims cite.</summary>
    public List<long> CaseSources(long caseId)
    {
        var listed = Read("SELECT source FROM case_sources WHERE case_id=$p0", r => r.GetInt64(0), caseId);
        var cited = Cases().FirstOrDefault(c => c.Id == caseId)?.Draft.Claims.Select(c => c.Source) ?? [];
        return listed.Concat(cited).Distinct().ToList();
    }

    // ---- Links and follow-ups ----------------------------------------------------------

    static Link ReadLink(SqliteDataReader r) =>
        new(
            r.GetInt64(0),
            r.GetInt64(1),
            r.GetString(2),
            r.GetString(3),
            r.GetString(4),
            r.GetString(5),
            JsonSerializer.Deserialize<long[]>(r.GetString(6)) ?? [],
            r.GetDouble(7),
            r.GetString(8),
            r.GetString(9),
            r.GetString(10),
            r.GetDouble(11),
            r.GetDouble(12),
            r.GetString(13),
            r.GetString(14),
            r.GetString(15)
        );

    const string LinkColumns = "id,case_id,kind,signature,title,detail,facts,score,status,created,pattern,strength,confidence,support,against,reason";

    public Link? LinkById(long id) =>
        Read(
            $"SELECT {LinkColumns} FROM links WHERE id=$p0",
            ReadLink,
            id
        ).FirstOrDefault();

    public List<Link> Links(long caseId) =>
        Read(
            $"SELECT {LinkColumns} FROM links WHERE case_id=$p0 AND status<>'dismissed' ORDER BY status='accepted' DESC, score DESC",
            ReadLink,
            caseId
        );

    /// <summary>
    /// Replaces a case's unreviewed links with a fresh set. Links an editor accepted or
    /// dismissed keep that ruling; new findings are returned so they can be announced.
    /// </summary>
    public List<Link> SaveLinks(long caseId, IReadOnlyList<Link> found)
    {
        var before = Read("SELECT signature FROM links WHERE case_id=$p0", r => r.GetString(0), caseId).ToHashSet();
        Batch(() =>
        {
            var keep = found.Select(l => l.Signature).ToHashSet();
            foreach (var stale in Read("SELECT id,signature FROM links WHERE case_id=$p0 AND status='new'", r => (r.GetInt64(0), r.GetString(1)), caseId))
                if (!keep.Contains(stale.Item2))
                    Exec("DELETE FROM links WHERE id=$p0", stale.Item1);
            foreach (var l in found)
                Exec(
                    "INSERT INTO links(case_id,kind,signature,title,detail,facts,score,pattern,strength,confidence,support,against) VALUES($p0,$p1,$p2,$p3,$p4,$p5,$p6,$p7,$p8,$p9,$p10,$p11) ON CONFLICT(case_id,signature) DO UPDATE SET title=excluded.title,detail=excluded.detail,facts=excluded.facts,score=excluded.score,pattern=excluded.pattern,strength=excluded.strength,confidence=excluded.confidence,support=excluded.support,against=excluded.against",
                    caseId,
                    l.Kind,
                    l.Signature,
                    l.Title,
                    l.Detail,
                    JsonSerializer.Serialize(l.Facts),
                    l.Score,
                    l.Pattern,
                    l.Strength,
                    l.Confidence,
                    l.Support,
                    l.Against
                );
        });
        return Links(caseId).Where(l => !before.Contains(l.Signature)).ToList();
    }

    /// <summary>
    /// An editor's ruling on a link. A dismissal may carry one of the reasons in
    /// shared/breakers/editors.json, which later links between the same parties are weighed by.
    /// </summary>
    public void JudgeLink(long id, string status, string reason = "")
    {
        var s = status is "accepted" or "dismissed" ? status : "new";
        Exec("UPDATE links SET status=$p1,reason=$p2 WHERE id=$p0", id, s, s == "dismissed" && Breakers.Reasons.ContainsKey(reason) ? reason : "");
        // An accepted link teaches its shape; one no longer accepted takes it back (learn.md 2).
        if (s == "accepted")
            Learn(id);
        else
            Exec("DELETE FROM learned_patterns WHERE link=$p0", id);
    }

    /// <summary>
    /// An editor names a link's shape: its facts become a pattern of the newsroom's own library,
    /// which every later search runs first (generate.md 3). Returns the pattern's id, or "" when
    /// there is no such link, the name has no letters or digits, or the name is taken.
    /// </summary>
    public string NamePattern(long linkId, string name)
    {
        if (LinkById(linkId) is not { } link || IsSample(link.Case))
            return "";
        var byId = FactsByIds(link.Facts).ToDictionary(f => f.Id);
        var facts = link.Facts.Where(byId.ContainsKey).Select(id => byId[id]).ToList();
        var inCase = CaseSources(link.Case).ToHashSet();
        facts = facts.Where(f => inCase.Contains(f.Source)).Concat(facts.Where(f => !inCase.Contains(f.Source))).ToList();
        if (Patterns.Generalise(name, facts) is not { } pattern)
            return "";
        var slug = pattern["name"]!.ToString();
        if (Read("SELECT id FROM named_patterns WHERE name=$p0", r => r.GetInt64(0), slug).Count > 0)
            return "";
        Exec("INSERT INTO named_patterns(name,pattern,link) VALUES($p0,$p1,$p2)", slug, pattern.ToJsonString(), linkId);
        return pattern["id"]!.ToString();
    }

    /// <summary>The patterns editors have named, oldest first.</summary>
    public List<System.Text.Json.Nodes.JsonObject> NamedPatterns() =>
        Read("SELECT pattern FROM named_patterns ORDER BY id", r => System.Text.Json.Nodes.JsonNode.Parse(r.GetString(0))!.AsObject());

    /// <summary>Every link an editor accepted or dismissed, in any case, oldest first.</summary>
    public List<Breakers.Ruling> Rulings() =>
        Read(
            "SELECT pattern,status,reason,facts,against FROM links WHERE status IN ('accepted','dismissed') ORDER BY id",
            r => new Breakers.Ruling(
                r.GetString(0),
                r.GetString(1),
                r.GetString(2),
                JsonSerializer.Deserialize<long[]>(r.GetString(3)) ?? [],
                r.GetString(4).Split('\n', StringSplitOptions.RemoveEmptyEntries).Select(l => l.Split('\t')[0]).ToArray()
            )
        );

    public List<FollowUp> FollowUps(long caseId) =>
        Read(
            "SELECT id,case_id,link,question,tool,argument,status,result FROM followups WHERE case_id=$p0 ORDER BY status='open' DESC, id",
            r => new FollowUp(r.GetInt64(0), r.GetInt64(1), r.GetInt64(2), r.GetString(3), r.GetString(4), r.GetString(5), r.GetString(6), r.GetString(7)),
            caseId
        );

    /// <summary>Tools that look up one name in a register; a list of keywords finds nothing there.</summary>
    static readonly HashSet<string> namedTools =
    [
        "spending", "donations", "lobbying", "companies", "filings", "offshore", "sanctions",
        "nonprofits", "ties", "profile", "wiki", "known", "domain", "place", "images",
    ];

    /// <summary>
    /// What a follow-up's tool should be given: one name for a register lookup (the first of a
    /// list, without years), a short query otherwise.
    /// </summary>
    public static string FollowUpArgument(string tool, string argument)
    {
        var text = Regex.Replace(argument ?? "", @"\s+", " ").Trim().Trim('"', '“', '”');
        if (namedTools.Contains(tool))
        {
            var first = text.Split([',', '|', ';', '/'], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
                .FirstOrDefault(p => !Regex.IsMatch(p, @"^\d{4}$")) ?? "";
            return Regex.Replace(first, @"\s*\(?\b(1[89]|20)\d{2}\b\)?", "").Trim();
        }
        if (tool is "open" or "fetch" or "archive")
            return text;
        var words = text.Replace("|", " ").Replace(",", " ").Split(' ', StringSplitOptions.RemoveEmptyEntries);
        return string.Join(" ", words.Take(10));
    }

    public void AddFollowUp(long caseId, long link, string question, string tool, string argument)
    {
        argument = FollowUpArgument(tool, argument);
        if (argument.Length < 2)
            return;
        // The same lookup asked twice in different words runs once.
        if (Read(
                "SELECT 1 FROM followups WHERE case_id=$p0 AND tool=$p1 AND lower(argument)=lower($p2)",
                r => 1, caseId, tool, argument).Count > 0)
            return;
        Exec(
            "INSERT OR IGNORE INTO followups(case_id,link,question,tool,argument) VALUES($p0,$p1,$p2,$p3,$p4)",
            caseId,
            link,
            question.Trim(),
            tool,
            argument
        );
    }

    public void FinishFollowUp(long id, string result) =>
        Exec("UPDATE followups SET status='done',result=$p1 WHERE id=$p0", id, result);

    public void DropFollowUp(long id) => Exec("DELETE FROM followups WHERE id=$p0", id);
}
