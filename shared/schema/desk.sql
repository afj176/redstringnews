-- =====================================================================================
-- Red String News: the desk database (desk.sqlite3)
--
-- SOURCE OF TRUTH. The Windows, macOS and Linux apps must create this database
-- IDENTICALLY: same tables, same column order, same column types and defaults, same
-- constraint and index names, same statements in the same order. A backup made on one OS
-- (a zip holding desk.sqlite3, see spec/data.md) must open and work unchanged on another.
--
-- Taken verbatim from the Windows reference:
--   windows/Newsroom/Desk.cs      Desk constructor          (section 1)
--   windows/Newsroom/Memory.cs    Desk.OpenMemory           (section 3)
--   windows/Newsroom/Holdings.cs  Desk.OpenHoldings         (section 4)
--   windows/Newsroom/Memory.cs    Desk.PrepareVectors       (section 6, created lazily)
--
-- Statement text is copied character for character (no spaces after commas, exactly as the
-- C# sends it). Keep it that way: SQLite stores the CREATE text in sqlite_master, and keeping
-- it identical keeps the files identical.
--
-- Engine requirements (what Windows ships, Microsoft.Data.Sqlite 10.0.15 / SQLitePCLRaw
-- e_sqlite3): SQLite >= 3.35 (RETURNING, VACUUM INTO, UPSERT), FTS5 compiled in, loadable
-- extensions enabled, no ICU (lower()/LIKE are ASCII-only case-insensitive).
-- Vector search: sqlite-vec 0.1.9 loadable extension, entry point sqlite3_vec_init
-- (Windows loads <app folder>/native/vec0.dll). If it fails to load, the app runs without
-- vector search (words only); nothing else changes.
--
-- ORDER OF OPERATIONS WHEN THE DESK OPENS (Desk constructor, Windows):
--   0. Before opening: Backup.ApplyPending(root), then Protection.ApplyPending(root)
--      (see spec/data.md "Startup order").
--   1. Open <root>/desk.sqlite3 (created if missing). Run SECTION 1 as one batch.
--   2. Run the SECTION 2 migrations, each only when its column is missing.
--   3. UPDATE runs SET state='Interrupted' WHERE state='Working';
--   4. RecheckPictures (application logic; see spec/data.md).
--   5. Run SECTION 3 (OpenMemory) as one batch; then try to load sqlite-vec; then split
--      any article that has no passages into passages (one transaction).
--   6. Run SECTION 4 (OpenHoldings) as one batch.
--   7. If setting 'feeds-seeded' is empty: insert the four default feeds (SECTION 5) and
--      set feeds-seeded='yes'.
-- SECTION 6 (vector tables) is NOT run at open. It runs the first time anything is
-- embedded, once the embedding model's dimension is known.
-- =====================================================================================


-- -------------------------------------------------------------------------------------
-- SECTION 1. Core tables (Desk.cs, Desk constructor). Executed as one multi-statement batch.
-- -------------------------------------------------------------------------------------
PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS articles(id INTEGER PRIMARY KEY,title TEXT NOT NULL,url TEXT UNIQUE NOT NULL,body TEXT NOT NULL,date TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS feeds(id INTEGER PRIMARY KEY,url TEXT UNIQUE NOT NULL,enabled INTEGER DEFAULT 1,status TEXT DEFAULT 'Ready');
CREATE TABLE IF NOT EXISTS cases(id INTEGER PRIMARY KEY,draft TEXT NOT NULL,status TEXT DEFAULT 'Review',notes TEXT DEFAULT '',checks INTEGER DEFAULT 0,model TEXT,date TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS settings(name TEXT PRIMARY KEY,value TEXT);
CREATE TABLE IF NOT EXISTS runs(id INTEGER PRIMARY KEY,topic TEXT,model TEXT,state TEXT DEFAULT 'Working',trace TEXT DEFAULT '');
CREATE TABLE IF NOT EXISTS exhibits(id INTEGER PRIMARY KEY,source INTEGER REFERENCES articles(id),file TEXT,description TEXT,model TEXT,UNIQUE(source,file));
CREATE TABLE IF NOT EXISTS vectors(source INTEGER,model TEXT,digest TEXT,data BLOB,PRIMARY KEY(source,model));
CREATE TABLE IF NOT EXISTS figures(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,name TEXT NOT NULL,kind TEXT NOT NULL,role TEXT DEFAULT '',file TEXT DEFAULT '',credit TEXT DEFAULT '',license TEXT DEFAULT '',page TEXT DEFAULT '',origin TEXT DEFAULT '',confirmed INTEGER DEFAULT 0,UNIQUE(case_id,name));


-- -------------------------------------------------------------------------------------
-- SECTION 2. Migrations (Desk.cs). Applied in this order, each ONLY when the column is
-- missing. A brand-new database is created by SECTION 1 without these columns, so on a
-- new database both ALTERs always run (the result is identical to an upgraded one).
--
--   Check: SELECT name FROM pragma_table_info('cases') WHERE name='meta'   -- no row => run:
ALTER TABLE cases ADD COLUMN meta TEXT DEFAULT '{}';
--   Check: SELECT name FROM pragma_table_info('runs') WHERE name='date'    -- no row => run:
ALTER TABLE runs ADD COLUMN date TEXT DEFAULT '';
--
-- Resulting column order:
--   cases: id, draft, status, notes, checks, model, date, meta
--   runs:  id, topic, model, state, trace, date
--
-- Housekeeping run right after the migrations, at every open (not schema, but required):
--   UPDATE runs SET state='Interrupted' WHERE state='Working';
-- -------------------------------------------------------------------------------------


-- -------------------------------------------------------------------------------------
-- SECTION 3. Memory: passages, full-text index, parties, facts, links (Memory.cs,
-- Desk.OpenMemory). Executed as one multi-statement batch.
--
-- passage_text is an EXTERNAL-CONTENT FTS5 table over passages(text), rowid = passages.id,
-- tokenizer 'porter unicode61' (Porter stemming over the unicode61 tokenizer, default
-- unicode61 options: remove_diacritics 1, no extra token characters). It is kept in step by
-- the two triggers below. There is deliberately NO update trigger: passage text is never
-- updated in place (passages are deleted and re-inserted; only passages.embedded is updated).
-- FTS5 creates its own shadow tables (passage_text_data, passage_text_idx,
-- passage_text_docsize, passage_text_config); never create them by hand.
-- -------------------------------------------------------------------------------------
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
CREATE TABLE IF NOT EXISTS followups(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,link INTEGER NOT NULL DEFAULT 0,question TEXT NOT NULL,tool TEXT NOT NULL,argument TEXT NOT NULL,status TEXT DEFAULT 'open',result TEXT DEFAULT '',UNIQUE(case_id,question));
CREATE TABLE IF NOT EXISTS named_patterns(id INTEGER PRIMARY KEY,name TEXT UNIQUE NOT NULL,pattern TEXT NOT NULL,link INTEGER NOT NULL DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS harvests(id INTEGER PRIMARY KEY,source INTEGER UNIQUE NOT NULL,template TEXT NOT NULL,key TEXT NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS learned_patterns(id INTEGER PRIMARY KEY,name TEXT UNIQUE NOT NULL,shape TEXT UNIQUE NOT NULL,pattern TEXT NOT NULL,link INTEGER NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS ideas(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,idea TEXT NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS hypotheses(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,key TEXT NOT NULL,watched INTEGER NOT NULL DEFAULT 0,doubted INTEGER NOT NULL DEFAULT 0,score REAL NOT NULL DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP,UNIQUE(case_id,key));
CREATE TABLE IF NOT EXISTS packs(id TEXT PRIMARY KEY,name TEXT NOT NULL,version TEXT NOT NULL,author TEXT NOT NULL,about TEXT NOT NULL DEFAULT '',sources TEXT NOT NULL DEFAULT '[]',imported TEXT DEFAULT CURRENT_TIMESTAMP);
--
-- After this batch (still in OpenMemory):
--   0) Migrations, in this order, each only when its column is missing
--      (Check: SELECT name FROM pragma_table_info('<table>') WHERE name='<column>'):
--        ALTER TABLE facts ADD COLUMN phrase TEXT NOT NULL DEFAULT ''
--        ALTER TABLE facts ADD COLUMN modality TEXT NOT NULL DEFAULT 'stated'
--        ALTER TABLE facts ADD COLUMN amount TEXT NOT NULL DEFAULT ''
--        ALTER TABLE facts ADD COLUMN role TEXT NOT NULL DEFAULT ''
--        ALTER TABLE facts ADD COLUMN place TEXT NOT NULL DEFAULT ''
--        ALTER TABLE facts ADD COLUMN ends TEXT NOT NULL DEFAULT ''
--        ALTER TABLE actors ADD COLUMN fine TEXT NOT NULL DEFAULT ''
--        ALTER TABLE links ADD COLUMN pattern TEXT NOT NULL DEFAULT ''
--        ALTER TABLE links ADD COLUMN strength REAL NOT NULL DEFAULT 0
--        ALTER TABLE links ADD COLUMN confidence REAL NOT NULL DEFAULT 0
--        ALTER TABLE links ADD COLUMN support TEXT NOT NULL DEFAULT ''
--        ALTER TABLE links ADD COLUMN against TEXT NOT NULL DEFAULT ''
--        ALTER TABLE links ADD COLUMN reason TEXT NOT NULL DEFAULT ''
--      (on a new database all thirteen run, so new and upgraded files are identical).
--   a) Load sqlite-vec (entry point sqlite3_vec_init). Failure => vector search off.
--   b) Back-fill passages for articles stored before passages existed, in ONE transaction:
--        SELECT id,title,body FROM articles WHERE id NOT IN (SELECT article FROM passages)
--      and for each row run the chunker (spec/data.md "Passage chunking").
--   c) Read identifiers from articles stored before identifiers were read, in ONE transaction:
--        SELECT id,title,body FROM articles WHERE id NOT IN (SELECT source FROM mentions_read)
--      and for each row run Mention(id, title, body) (spec/data.md 7.1).


-- -------------------------------------------------------------------------------------
-- SECTION 4. Holdings: source info, collections, watched searches, kept copies
-- (Holdings.cs, Desk.OpenHoldings). Executed as one multi-statement batch.
-- secure_delete is a per-connection pragma: every connection the app opens must set it
-- (Windows sets it once on its single connection here).
-- -------------------------------------------------------------------------------------
PRAGMA secure_delete=ON;
CREATE TABLE IF NOT EXISTS source_info(article INTEGER PRIMARY KEY,confidential INTEGER DEFAULT 0,origin TEXT DEFAULT '',sha256 TEXT DEFAULT '',added TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE INDEX IF NOT EXISTS source_info_sha ON source_info(sha256);
CREATE TABLE IF NOT EXISTS collections(id INTEGER PRIMARY KEY,name TEXT NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS collection_items(id INTEGER PRIMARY KEY,collection INTEGER NOT NULL,kind TEXT NOT NULL,ref INTEGER NOT NULL,note TEXT DEFAULT '',position INTEGER DEFAULT 0,UNIQUE(collection,kind,ref));
CREATE TABLE IF NOT EXISTS watches(id INTEGER PRIMARY KEY,query TEXT UNIQUE NOT NULL,seen INTEGER DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS snapshots(id INTEGER PRIMARY KEY,article INTEGER NOT NULL,taken TEXT NOT NULL,sha256 TEXT NOT NULL,file TEXT NOT NULL,archive TEXT DEFAULT '');


-- -------------------------------------------------------------------------------------
-- SECTION 5. Seed data (Desk.cs). Only when the setting 'feeds-seeded' is missing/empty.
-- The C# calls AddFeed(url) four times, i.e. for each URL in this order:
--   INSERT OR IGNORE INTO feeds(url) VALUES(<normalised absolute URL>)
-- then sets feeds-seeded. The URLs below are already in their normalised form.
-- -------------------------------------------------------------------------------------
-- INSERT OR IGNORE INTO feeds(url) VALUES('https://feeds.npr.org/1001/rss.xml');
-- INSERT OR IGNORE INTO feeds(url) VALUES('https://www.pbs.org/newshour/feeds/rss/headlines');
-- INSERT OR IGNORE INTO feeds(url) VALUES('https://www.propublica.org/feeds/propublica/main');
-- INSERT OR IGNORE INTO feeds(url) VALUES('https://www.icij.org/feed/');
-- INSERT INTO settings VALUES('feeds-seeded','yes') ON CONFLICT(name) DO UPDATE SET value=excluded.value;
-- (Commented so that running this file at open does not re-add feeds the user removed:
--  apply them only under the feeds-seeded condition above.)


-- -------------------------------------------------------------------------------------
-- SECTION 6. Vector tables (Memory.cs, Desk.PrepareVectors). sqlite-vec vec0.
-- NOT created at open. Created the first time the embedder starts (and again whenever the
-- embedding model changes), in ONE transaction, only when sqlite-vec loaded:
--
--   if setting 'vector-model' == <stamp> AND passage_vectors AND fact_vectors exist: skip.
--   else, in one transaction:
--     DROP TABLE IF EXISTS passage_vectors;
--     DROP TABLE IF EXISTS fact_vectors;
--     CREATE VIRTUAL TABLE passage_vectors USING vec0(embedding float[{D}] distance_metric=cosine);
--     CREATE VIRTUAL TABLE fact_vectors USING vec0(embedding float[{D}] distance_metric=cosine);
--     UPDATE passages SET embedded=0;
--     UPDATE facts SET embedded=0;
--     INSERT INTO settings VALUES('vector-model',<stamp>) ON CONFLICT(name) DO UPDATE SET value=excluded.value;
--
-- {D} = length of the vector the model returns for the probe text "probe".
-- With the default model (ggml-org/bge-small-en-v1.5-Q8_0-GGUF, BGE small en v1.5) D = 384,
-- giving exactly:
--     CREATE VIRTUAL TABLE passage_vectors USING vec0(embedding float[384] distance_metric=cosine);
--     CREATE VIRTUAL TABLE fact_vectors USING vec0(embedding float[384] distance_metric=cosine);
-- <stamp> = "v3|" + <embedding model file name> + "|" + <file size in bytes>.
--
-- passage_vectors.rowid = passages.id ; fact_vectors.rowid = facts.id.
-- embedding = little-endian IEEE-754 float32 array, D*4 bytes, bound as a BLOB.
-- vec0 creates its own shadow tables (passage_vectors_chunks, _rowids, _info,
-- _vector_chunks00, ...); never create them by hand. They are sqlite-vec 0.1.9's on-disk
-- format: all three apps must ship a sqlite-vec that reads 0.1.9 tables, or a restored
-- backup loses vector search until it is re-indexed.
--
-- Rows are written per item as:
--   DELETE FROM {table} WHERE rowid=?;  INSERT INTO {table}(rowid,embedding) VALUES(?,?);
--   UPDATE {passages|facts} SET embedded=1 WHERE id=?;
-- and queried as:
--   SELECT rowid,distance FROM {table} WHERE embedding MATCH ? AND k=? ORDER BY distance
-- -------------------------------------------------------------------------------------


-- -------------------------------------------------------------------------------------
-- Notes on legacy/unused objects (keep them; they are part of the identical schema)
--   * vectors(source,model,digest,data): legacy per-source vector cache. Still created and
--     still has accessors (Desk.Vector / Desk.PutVector: "INSERT OR REPLACE INTO vectors
--     VALUES(?,?,?,?)"), but nothing in the current Windows app calls them. Forget() deletes
--     from it.
--   * exhibits.source REFERENCES articles(id): foreign keys are NOT enabled
--     (PRAGMA foreign_keys is left at its default, off). Do not enable it.
-- -------------------------------------------------------------------------------------
