//! The newsroom's memory: passages and their word and vector indexes, parties (actors) and
//! their names, sourced facts, the sources of each case, links and follow-ups (Memory.cs).
//! `shared/spec/data.md` sections 7, 8.3, 9 and 10.

use crate::desk::{Article, Desk, is_kind};
use crate::dotnet_json::Json;
use crate::text::{self, re};
use crate::{Error, Result};
use rusqlite::Row;
use std::collections::{HashMap, HashSet};

/// A person, organization, place, thing or event the newsroom has facts about.
#[derive(Clone, Debug, PartialEq)]
pub struct Actor {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub wikidata: String,
}

/// One sourced statement: who did what to whom, and when, with the exact words that say so.
/// Model-read facts start as `found`; facts read straight from an official record start as
/// `record`. Editors accept or reject either.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub id: i64,
    pub subject: i64,
    pub subject_name: String,
    pub subject_kind: String,
    pub relation: String,
    pub object: i64,
    pub object_name: String,
    pub object_kind: String,
    pub value: String,
    pub date: String,
    pub source: i64,
    pub quote: String,
    pub status: String,
    pub origin: String,
    /// How sure the source is: `stated`, `alleged`, `disputed`, `planned`, `reported` or `not`.
    pub modality: String,
    /// The source's own wording of the relation (model facts).
    pub phrase: String,
    pub amount: String,
    pub role: String,
    pub place: String,
    /// When it ended (as `Day`).
    pub until: String,
}

/// What a fact carries beyond who, what and when: the source's own wording, how sure it is,
/// and qualifiers.
#[derive(Clone, Debug, PartialEq)]
pub struct FactDetail {
    pub phrase: String,
    pub modality: String,
    pub amount: String,
    pub role: String,
    pub place: String,
    pub until: String,
}

impl Default for FactDetail {
    fn default() -> Self {
        FactDetail { phrase: String::new(), modality: "stated".into(), amount: String::new(), role: String::new(), place: String::new(), until: String::new() }
    }
}

impl Fact {
    /// The object party's name, or the value when there is no object party.
    pub fn target(&self) -> &str {
        if self.object > 0 { &self.object_name } else { &self.value }
    }

    /// `{Subject} {phrase} {Target}`, trimmed, plus ` ({Date})` when dated; a fact the source
    /// does not state as plain fact says so (` [alleged]`, ` [did not happen]`).
    pub fn sentence(&self) -> String {
        let mut s = format!("{} {} {}", self.subject_name, crate::facts::phrase(&self.relation), self.target()).trim().to_string();
        if !self.date.is_empty() {
            s = format!("{s} ({})", self.date);
        }
        match self.modality.as_str() {
            "" | "stated" => s,
            "not" => format!("{s} [did not happen]"),
            m => format!("{s} [{m}]"),
        }
    }

    fn from_row(r: &Row) -> rusqlite::Result<Fact> {
        Ok(Fact {
            id: r.get(0)?,
            subject: r.get(1)?,
            subject_name: r.get(2)?,
            subject_kind: r.get(3)?,
            relation: r.get(4)?,
            object: r.get(5)?,
            object_name: r.get(6)?,
            object_kind: r.get(7)?,
            value: r.get(8)?,
            date: r.get(9)?,
            source: r.get(10)?,
            quote: r.get(11)?,
            status: r.get(12)?,
            origin: r.get(13)?,
            modality: r.get(14)?,
            phrase: r.get(15)?,
            amount: r.get(16)?,
            role: r.get(17)?,
            place: r.get(18)?,
            until: r.get(19)?,
        })
    }
}

/// A piece of a stored source, small enough to search and embed on its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Passage {
    pub id: i64,
    pub article: i64,
    pub number: i32,
    pub text: String,
}

impl Passage {
    fn from_row(r: &Row) -> rusqlite::Result<Passage> {
        Ok(Passage { id: r.get(0)?, article: r.get(1)?, number: r.get(2)?, text: r.get(3)? })
    }
}

/// Something the connection finder noticed for a case.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Link {
    pub id: i64,
    pub case: i64,
    pub kind: String,
    pub signature: String,
    pub title: String,
    pub detail: String,
    pub facts: Vec<i64>,
    pub score: f64,
    pub status: String,
    pub created: String,
    /// The pattern that made it (`breakers.md`).
    pub pattern: String,
    /// How much it would matter if real, 0-1.
    pub strength: f64,
    /// How well the evidence holds it up, 0-1.
    pub confidence: f64,
    /// The lines for it, joined by `\n`.
    pub support: String,
    /// The lines against it (`{breaker id}\t{text}`), joined by `\n`.
    pub against: String,
    /// A dismissal reason key, or "".
    pub reason: String,
}

pub(crate) const LINK_COLUMNS: &str = "id,case_id,kind,signature,title,detail,facts,score,status,created,pattern,strength,confidence,support,against,reason";

impl Link {
    pub(crate) fn from_row(r: &Row) -> rusqlite::Result<Link> {
        let facts: String = r.get(6)?;
        Ok(Link {
            id: r.get(0)?,
            case: r.get(1)?,
            kind: r.get(2)?,
            signature: r.get(3)?,
            title: r.get(4)?,
            detail: r.get(5)?,
            facts: serde_json::from_str::<Option<Vec<i64>>>(&facts).ok().flatten().unwrap_or_default(),
            score: r.get(7)?,
            status: r.get(8)?,
            created: r.get(9)?,
            pattern: r.get(10)?,
            strength: r.get(11)?,
            confidence: r.get(12)?,
            support: r.get(13)?,
            against: r.get(14)?,
            reason: r.get(15)?,
        })
    }
}

/// A fact that would confirm or rule out a link, and where to look for it.
#[derive(Clone, Debug, PartialEq)]
pub struct FollowUp {
    pub id: i64,
    pub case: i64,
    pub link: i64,
    pub question: String,
    pub tool: String,
    pub argument: String,
    pub status: String,
    pub result: String,
}

/// Counts for the memory page (`Desk.Holdings()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holdings {
    pub sources: i32,
    pub passages: i32,
    pub embedded: i32,
    pub facts: i32,
    pub actors: i32,
}

const SECTION3: &str = "CREATE TABLE IF NOT EXISTS passages(id INTEGER PRIMARY KEY,article INTEGER NOT NULL,n INTEGER NOT NULL,text TEXT NOT NULL,embedded INTEGER DEFAULT 0,UNIQUE(article,n));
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
";

pub(crate) const FACT_COLUMNS: &str = "SELECT f.id,f.subject,s.name,s.kind,f.relation,f.object,ifnull(o.name,''),ifnull(o.kind,''),f.value,f.date,f.source,f.quote,f.status,f.origin,f.modality,f.phrase,f.amount,f.role,f.place,f.ends FROM facts f JOIN actors s ON s.id=f.subject LEFT JOIN actors o ON o.id=f.object";

/// Tools that look up one name in a register; a list of keywords finds nothing there.
const NAMED_TOOLS: [&str; 15] = [
    "spending", "donations", "lobbying", "companies", "filings", "offshore", "sanctions", "nonprofits", "ties", "profile", "wiki", "known", "domain",
    "place", "images",
];

const MINOR: [&str; 9] = ["of", "the", "and", "for", "on", "in", "at", "to", "&"];

fn join_ids(ids: &[i64]) -> String {
    ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
}

/// float32 little-endian bytes of a vector (`MemoryMarshal.AsBytes`).
pub fn blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

impl Desk {
    pub(crate) fn open_memory(&mut self) -> Result<()> {
        self.db.execute_batch(SECTION3)?;
        // Facts and parties gained the source's wording, modality, qualifiers and finer kinds;
        // links gained their pattern, strength, confidence, for and against, and a dismissal reason.
        for (table, column, kind) in [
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
        ] {
            if self.read(&format!("SELECT name FROM pragma_table_info('{table}') WHERE name='{column}'"), &[], |_| Ok(1))?.is_empty() {
                self.exec(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"), &[])?;
            }
        }
        // sqlite-vec is compiled in and registered for every connection; check that it answers.
        self.vec = self.db.query_row("SELECT vec_version()", [], |r| r.get::<_, String>(0)).is_ok();
        // Sources stored before passages existed are split once.
        let pending = self.read("SELECT id,title,body FROM articles WHERE id NOT IN (SELECT article FROM passages)", &[], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?;
        if !pending.is_empty() {
            self.batch(|| {
                for (id, title, body) in &pending {
                    self.chunk(*id, title, body)?;
                }
                Ok(())
            })?;
        }
        // Sources stored before identifiers were read are read once.
        let unread = self.read("SELECT id,title,body FROM articles WHERE id NOT IN (SELECT source FROM mentions_read)", &[], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?;
        if !unread.is_empty() {
            self.batch(|| {
                for (id, title, body) in &unread {
                    self.mention(*id, title, body)?;
                }
                Ok(())
            })?;
        }
        // Sources stored before misspellings were read are read once.
        let unspelt = self.read("SELECT id,title,body FROM articles WHERE id NOT IN (SELECT source FROM misspellings_read)", &[], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?;
        if !unspelt.is_empty() {
            self.batch(|| {
                for (id, title, body) in &unspelt {
                    self.misspell(*id, title, body)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// True when the sqlite-vec extension is available, so vectors can be searched.
    pub fn can_search_vectors(&self) -> bool {
        self.vec
    }

    // ---- Passages ----------------------------------------------------------------------------

    /// The title, then paragraphs packed into pieces of about 800 units (`data.md` 9).
    pub fn pieces(title: &str, body: &str) -> Vec<String> {
        let mut pieces = Vec::new();
        if !title.trim().is_empty() {
            pieces.push(title.trim().to_string());
        }
        let mut current = String::new();
        let mut current_len = 0usize;
        let flush = |pieces: &mut Vec<String>, current: &mut String, len: &mut usize| {
            if !current.is_empty() {
                pieces.push(std::mem::take(current));
            }
            *len = 0;
        };
        for paragraph in body.split('\n').map(str::trim).filter(|p| !p.is_empty()) {
            let sentences = text::split_sentences(paragraph, &['.', '!', '?'], |c| is_lu(c) || c == '“' || c == '"' || c == '(');
            for whole in sentences {
                let total = text::len16(&whole);
                let mut start = 0;
                while start < total {
                    let take = 800.min(total - start);
                    let sentence = text::slice16(&whole, start, take);
                    if current_len > 0 && current_len + take > 800 {
                        flush(&mut pieces, &mut current, &mut current_len);
                    }
                    if current_len > 0 {
                        current.push(' ');
                        current_len += 1;
                    }
                    current.push_str(&sentence);
                    current_len += take;
                    start += 800;
                }
            }
            if current_len > 500 {
                flush(&mut pieces, &mut current, &mut current_len);
            }
        }
        flush(&mut pieces, &mut current, &mut current_len);
        pieces
    }

    /// Splits a source into passages again, replacing the old ones and their vectors.
    pub(crate) fn chunk(&self, article: i64, title: &str, body: &str) -> Result<()> {
        self.batch(|| {
            let old = self.read("SELECT id FROM passages WHERE article=$p0", &[&article], |r| r.get::<_, i64>(0))?;
            if !old.is_empty() && self.has_table("passage_vectors")? {
                for id in &old {
                    self.exec("DELETE FROM passage_vectors WHERE rowid=$p0", &[id])?;
                }
            }
            self.exec("DELETE FROM passages WHERE article=$p0", &[&article])?;
            for (i, piece) in Desk::pieces(title, body).iter().enumerate() {
                let n = i as i64;
                self.exec("INSERT INTO passages(article,n,text) VALUES($p0,$p1,$p2)", &[&article, &n, piece])?;
            }
            self.mention(article, title, body)?;
            self.misspell(article, title, body)
        })
    }

    /// Records the known misspellings a source contains (`ontology::misspelt` of title + newline + body).
    fn misspell(&self, article: i64, title: &str, body: &str) -> Result<()> {
        self.exec("DELETE FROM misspellings WHERE source=$p0", &[&article])?;
        for word in crate::ontology::misspelt(&format!("{title}\n{body}")) {
            self.exec("INSERT OR IGNORE INTO misspellings(source,word) VALUES($p0,$p1)", &[&article, &word])?;
        }
        self.exec("INSERT OR IGNORE INTO misspellings_read(source) VALUES($p0)", &[&article])?;
        Ok(())
    }

    /// The sources that contain a misspelling, oldest first.
    pub fn sources_misspelling(&self, word: &str) -> Result<Vec<i64>> {
        self.read("SELECT source FROM misspellings WHERE word=$p0 ORDER BY source", &[&word], |r| r.get::<_, i64>(0))
    }

    /// Records the identifiers a source contains (`identifiers::read` of title + newline + body).
    fn mention(&self, article: i64, title: &str, body: &str) -> Result<()> {
        self.exec("DELETE FROM mentions WHERE source=$p0", &[&article])?;
        for m in crate::identifiers::read(&format!("{title}\n{body}")) {
            self.exec("INSERT OR IGNORE INTO mentions(source,kind,value) VALUES($p0,$p1,$p2)", &[&article, &m.kind, &m.value])?;
        }
        self.exec("INSERT OR IGNORE INTO mentions_read(source) VALUES($p0)", &[&article])?;
        Ok(())
    }

    /// The identifiers a source contains, by kind then value.
    pub fn mentions(&self, source: i64) -> Result<Vec<crate::identifiers::Mention>> {
        self.read("SELECT kind,value FROM mentions WHERE source=$p0 ORDER BY kind,value", &[&source], |r| {
            Ok(crate::identifiers::Mention { kind: r.get(0)?, value: r.get(1)? })
        })
    }

    /// The sources that contain an identifier, oldest first.
    pub fn sources_mentioning(&self, kind: &str, value: &str) -> Result<Vec<i64>> {
        self.read("SELECT source FROM mentions WHERE kind=$p0 AND value=$p1 ORDER BY source", &[&kind, &value], |r| r.get::<_, i64>(0))
    }

    /// Sources, passages, embedded passages, facts (not rejected) and parties.
    pub fn holdings(&self) -> Result<Holdings> {
        Ok(self.read(
            "SELECT (SELECT count(*) FROM articles),(SELECT count(*) FROM passages),(SELECT count(*) FROM passages WHERE embedded=1),(SELECT count(*) FROM facts WHERE status<>'rejected'),(SELECT count(*) FROM actors)",
            &[],
            |r| Ok(Holdings { sources: r.get(0)?, passages: r.get(1)?, embedded: r.get(2)?, facts: r.get(3)?, actors: r.get(4)? }),
        )?[0])
    }

    // ---- Vectors -----------------------------------------------------------------------------

    /// Makes the vector tables match an embedding model. Vectors from another model are not
    /// comparable, so changing models clears them and everything is embedded again.
    pub fn prepare_vectors(&self, stamp: &str, dimensions: usize) -> Result<()> {
        if !self.vec {
            return Err(Error::InvalidOperation("The vector search component (sqlite-vec) is missing from the app.".into()));
        }
        if self.setting("vector-model")? == stamp && self.has_table("passage_vectors")? && self.has_table("fact_vectors")? {
            return Ok(());
        }
        self.batch(|| {
            self.exec("DROP TABLE IF EXISTS passage_vectors", &[])?;
            self.exec("DROP TABLE IF EXISTS fact_vectors", &[])?;
            self.exec(&format!("CREATE VIRTUAL TABLE passage_vectors USING vec0(embedding float[{dimensions}] distance_metric=cosine)"), &[])?;
            self.exec(&format!("CREATE VIRTUAL TABLE fact_vectors USING vec0(embedding float[{dimensions}] distance_metric=cosine)"), &[])?;
            self.exec("UPDATE passages SET embedded=0", &[])?;
            self.exec("UPDATE facts SET embedded=0", &[])?;
            self.set("vector-model", stamp)
        })
    }

    /// Passages (newest first) or facts that have no vector yet, with the text to embed.
    pub fn unembedded(&self, facts: bool, limit: i64) -> Result<Vec<(i64, String)>> {
        if facts {
            self.read(
                "SELECT f.id, s.name || ' ' || f.relation || ' ' || CASE WHEN f.object>0 THEN o.name ELSE f.value END || '. ' || f.quote FROM facts f JOIN actors s ON s.id=f.subject LEFT JOIN actors o ON o.id=f.object WHERE f.embedded=0 LIMIT $p0",
                &[&limit],
                |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default())),
            )
        } else {
            self.read("SELECT id,text FROM passages WHERE embedded=0 ORDER BY id DESC LIMIT $p0", &[&limit], |r| Ok((r.get(0)?, r.get(1)?)))
        }
    }

    /// Stores vectors for passages or facts and marks them embedded, in one transaction.
    pub fn put_vectors(&self, facts: bool, rows: &[(i64, Vec<f32>)]) -> Result<()> {
        let table = if facts { "fact_vectors" } else { "passage_vectors" };
        let owner = if facts { "facts" } else { "passages" };
        self.batch(|| {
            for (id, vector) in rows {
                self.exec(&format!("DELETE FROM {table} WHERE rowid=$p0"), &[id])?;
                self.exec(&format!("INSERT INTO {table}(rowid,embedding) VALUES($p0,$p1)"), &[id, &blob(vector)])?;
                self.exec(&format!("UPDATE {owner} SET embedded=1 WHERE id=$p0"), &[id])?;
            }
            Ok(())
        })
    }

    /// Nearest passages or facts to a vector, with cosine distance, nearest first.
    pub fn nearest(&self, facts: bool, vector: &[f32], k: i64) -> Result<Vec<(i64, f64)>> {
        let table = if facts { "fact_vectors" } else { "passage_vectors" };
        if !self.vec || !self.has_table(table)? {
            return Ok(Vec::new());
        }
        self.read(
            &format!("SELECT rowid,distance FROM {table} WHERE embedding MATCH $p0 AND k=$p1 ORDER BY distance"),
            &[&blob(vector), &k],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    /// The stored vector of a passage or fact, if any.
    pub fn vector_of(&self, facts: bool, id: i64) -> Result<Option<Vec<f32>>> {
        let table = if facts { "fact_vectors" } else { "passage_vectors" };
        if !self.vec || !self.has_table(table)? {
            return Ok(None);
        }
        let bytes = self.read(&format!("SELECT embedding FROM {table} WHERE rowid=$p0"), &[&id], |r| r.get::<_, Vec<u8>>(0))?;
        Ok(bytes.into_iter().next().map(|b| b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()))
    }

    // ---- Search ------------------------------------------------------------------------------

    /// Passages with these ids (distinct), in SQLite's order for `id IN (…)`.
    pub fn passages_of(&self, ids: &[i64]) -> Result<Vec<Passage>> {
        let list = text::distinct(ids.iter().copied());
        if list.is_empty() {
            return Ok(Vec::new());
        }
        self.read(&format!("SELECT id,article,n,text FROM passages WHERE id IN ({})", join_ids(&list)), &[], Passage::from_row)
    }

    /// A source's passages in order.
    pub fn passages_of_article(&self, article: i64) -> Result<Vec<Passage>> {
        self.read("SELECT id,article,n,text FROM passages WHERE article=$p0 ORDER BY n", &[&article], Passage::from_row)
    }

    /// Word search (FTS5, BM25) and meaning search (vectors) together, merged by reciprocal
    /// rank with k = 30 (`data.md` 10.4). Best first.
    pub fn find(&self, query: &str, vector: Option<&[f32]>, limit: usize) -> Result<Vec<(Passage, f64)>> {
        let mut order: Vec<(i64, f64)> = Vec::new();
        let mut at: HashMap<i64, usize> = HashMap::new();
        let mut add = |id: i64, value: f64| match at.get(&id) {
            Some(&i) => order[i].1 += value,
            None => {
                at.insert(id, order.len());
                order.push((id, value));
            }
        };
        let terms: Vec<String> = text::terms(query).into_iter().take(16).collect();
        if !terms.is_empty() {
            let m = terms.iter().map(|t| format!("\"{}\"", t.replace('"', ""))).collect::<Vec<_>>().join(" OR ");
            let words = self.read("SELECT rowid FROM passage_text WHERE passage_text MATCH $p0 ORDER BY bm25(passage_text) LIMIT 80", &[&m], |r| {
                r.get::<_, i64>(0)
            })?;
            for (i, id) in words.iter().enumerate() {
                add(*id, 1.0 / (30 + i) as f64);
            }
        }
        if let Some(v) = vector {
            let near = self.nearest(false, v, 80)?;
            for (i, (id, distance)) in near.iter().enumerate() {
                if *distance < 0.6 {
                    add(*id, 1.0 / (30 + i) as f64);
                }
            }
        }
        // Stable: ties keep insertion order.
        order.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        order.truncate(limit);
        let ids: Vec<i64> = order.iter().map(|p| p.0).collect();
        let found: HashMap<i64, Passage> = self.passages_of(&ids)?.into_iter().map(|p| (p.id, p)).collect();
        Ok(order.into_iter().filter_map(|(id, score)| found.get(&id).map(|p| (p.clone(), score))).collect())
    }

    // ---- Names -------------------------------------------------------------------------------

    /// A name reduced for matching: no titles, possessives, punctuation or company suffix
    /// (`data.md` 8.3).
    pub fn name_key(name: &str) -> String {
        let mut s = text::lower(&text::bare(name));
        s = re!(r"['’]s\b").replace_all(&s, "").into_owned();
        s = re!(r"[^\p{L}\p{N}&]+").replace_all(&s, " ").trim().to_string();
        let title = re!(
            r"(?i)^(the|mr|mrs|ms|miss|dr|prof|professor|sir|dame|gov|governor|former|sen|senator|rep|representative|congressman|congresswoman|president|vice president|mayor|judge|justice|ceo|chairman|chairwoman|chair|director|secretary|minister|commissioner|attorney general|lt|col|gen|general|sgt|capt|captain|rev|reverend)\s+"
        );
        loop {
            let before = s.clone();
            s = title.replace(&s, "").trim().to_string();
            if s == before {
                break;
            }
        }
        re!(r"\s+(inc|llc|ltd|corp|corporation|co|plc|sa|ag|gmbh|lp|llp|company)$").replace(&s, "").trim().to_string()
    }

    /// "environmental protection agency" gives "epa".
    pub fn initials(key: &str) -> String {
        key.split(' ').filter(|w| !w.is_empty() && !MINOR.contains(w)).filter_map(|w| w.chars().next()).collect()
    }

    fn alias(&self, alias: &str) -> Result<i64> {
        Ok(self.read("SELECT actor FROM aliases WHERE alias=$p0", &[&alias], |r| r.get::<_, i64>(0))?.into_iter().next().unwrap_or(0))
    }

    fn add_alias(&self, alias: &str, actor: i64) -> Result<()> {
        if text::len16(alias) > 1 {
            self.exec("INSERT OR IGNORE INTO aliases(alias,actor) VALUES($p0,$p1)", &[&alias, &actor])?;
        }
        Ok(())
    }

    pub fn actor_by_id(&self, id: i64) -> Result<Option<Actor>> {
        Ok(self
            .read("SELECT id,name,kind,wikidata FROM actors WHERE id=$p0", &[&id], |r| {
                Ok(Actor { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, wikidata: r.get(3)? })
            })?
            .into_iter()
            .next())
    }

    /// The actor a name refers to, if the newsroom knows it, without creating one.
    pub fn known(&self, name: &str) -> Result<Option<Actor>> {
        let mut id = self.alias(&Desk::name_key(name))?;
        if id == 0 {
            if let Some(m) = re!(r"\(([\p{Lu}][\p{L}&.]{1,9})\)").captures(name) {
                id = self.alias(&Desk::name_key(&m[1]))?;
            }
        }
        // "Flint, Michigan" is Flint; "Acme Corp, Inc." is already handled by NameKey.
        if id == 0 {
            if let Some(comma) = name.find(',') {
                if text::units_before(name, comma) > 1 {
                    id = self.alias(&Desk::name_key(&name[..comma]))?;
                }
            }
        }
        if id == 0 { Ok(None) } else { self.actor_by_id(id) }
    }

    /// Finds or creates the actor a name refers to (`data.md` 7.2). "EPA", "Environmental
    /// Protection Agency" and "Environmental Protection Agency (EPA)" become one; so do
    /// "Snyder" and "Rick Snyder" when the same source names both. Returns 0 for a name too
    /// short to file.
    pub fn resolve(&self, name: &str, kind: &str, source: i64) -> Result<i64> {
        let key = Desk::name_key(name);
        if text::len16(&key) < 2 {
            return Ok(0);
        }
        if kind == "person" && source > 0 && crate::ontology::unnamed(name) {
            // An unnamed person is someone only within one source: two "unnamed officials" in two
            // sources are two parties until a pattern or an editor says otherwise (research.md 6.3).
            let scoped = format!("~unnamed {source} {key}");
            let mut known = self.alias(&scoped)?;
            if known == 0 {
                known = self.insert(
                    "INSERT INTO actors(name,kind,key) VALUES($p0,'person',$p1) ON CONFLICT(key) DO UPDATE SET key=excluded.key",
                    &[&text::bare(name).trim(), &scoped],
                )?;
            }
            self.add_alias(&scoped, known)?;
            return Ok(known);
        }
        let mut id = self.alias(&key)?;
        let short_key = re!(r"\(([\p{Lu}][\p{L}&.]{1,9})\)").captures(name).map(|m| Desk::name_key(&m[1])).unwrap_or_default();
        if id == 0 && text::len16(&short_key) > 1 {
            id = self.alias(&short_key)?;
        }
        let words: Vec<&str> = key.split(' ').collect();
        if id == 0 && kind != "person" && words.len() >= 2 {
            // A long name whose initials are an acronym already on file is that acronym.
            let initials = Desk::initials(&key);
            let known = if text::len16(&initials) >= 2 { self.alias(&initials)? } else { 0 };
            if known > 0 {
                if let Some(a) = self.actor_by_id(known)? {
                    if text::upper(&a.name) == a.name {
                        id = known;
                        self.exec("UPDATE actors SET name=$p1 WHERE id=$p0", &[&id, &text::bare(name).trim()])?;
                    }
                }
            }
        }
        if id == 0 && kind != "person" && re!(r"^[\p{Lu}&.]{2,8}$").is_match(name.trim()) {
            id = self.alias(&format!("~{key}"))?;
        }
        if id == 0 && kind == "person" && words.len() == 1 && source > 0 {
            // A surname alone means the person of that surname the same source names in full.
            let ending = format!(" {key}");
            let full: Vec<i64> = self
                .read(
                    "SELECT DISTINCT a.id,a.key FROM actors a JOIN facts f ON (f.subject=a.id OR f.object=a.id) WHERE f.source=$p0 AND a.kind='person'",
                    &[&source],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                )?
                .into_iter()
                .filter(|(_, k)| k.ends_with(&ending))
                .map(|(i, _)| i)
                .collect();
            if full.len() == 1 {
                id = full[0];
            }
        }
        if id == 0 {
            let kind = if is_kind(kind) { kind } else { "thing" };
            id = self.insert(
                "INSERT INTO actors(name,kind,key) VALUES($p0,$p1,$p2) ON CONFLICT(key) DO UPDATE SET key=excluded.key",
                &[&text::bare(name).trim(), &kind, &key],
            )?;
        }
        self.add_alias(&key, id)?;
        self.add_alias(&short_key, id)?;
        if kind != "person" && words.len() >= 2 && text::len16(&Desk::initials(&key)) >= 2 {
            self.add_alias(&format!("~{}", Desk::initials(&key)), id)?;
        }
        Ok(id)
    }

    /// Records an actor's Wikidata id, merging any other actor with the same id.
    pub fn identify(&self, actor: i64, wikidata: &str) -> Result<()> {
        if actor == 0 || !re!(r"^Q\d+$").is_match(wikidata) {
            return Ok(());
        }
        self.batch(|| {
            for other in self.read("SELECT id FROM actors WHERE wikidata=$p0 AND id<>$p1", &[&wikidata, &actor], |r| r.get::<_, i64>(0))? {
                self.merge_rows(actor, other)?;
            }
            self.exec("UPDATE actors SET wikidata=$p1 WHERE id=$p0", &[&actor, &wikidata])?;
            Ok(())
        })
    }

    pub(crate) fn merge_rows(&self, keep: i64, other: i64) -> Result<()> {
        self.exec("UPDATE actors SET fine=(SELECT fine FROM actors WHERE id=$p0) WHERE id=$p1 AND fine=''", &[&other, &keep])?;
        self.exec("UPDATE OR IGNORE facts SET subject=$p1 WHERE subject=$p0", &[&other, &keep])?;
        self.exec("UPDATE OR IGNORE facts SET object=$p1 WHERE object=$p0", &[&other, &keep])?;
        self.exec("DELETE FROM facts WHERE subject=$p0 OR object=$p0", &[&other])?;
        self.exec("UPDATE aliases SET actor=$p1 WHERE actor=$p0", &[&other, &keep])?;
        self.exec("DELETE FROM actors WHERE id=$p0", &[&other])?;
        Ok(())
    }

    // ---- Facts -------------------------------------------------------------------------------

    pub(crate) fn read_facts(&self, sql: &str, values: &[&dyn rusqlite::types::ToSql]) -> Result<Vec<Fact>> {
        self.read(sql, values, Fact::from_row)
    }

    /// Stores a fact. Returns its id, or 0 when the same fact from the same source is on file
    /// (or the subject is missing or the same as the object). `detail` defaults to
    /// [`FactDetail::default`] (stated, nothing else).
    #[allow(clippy::too_many_arguments)]
    pub fn add_fact(
        &self,
        subject: i64,
        relation: &str,
        obj: i64,
        value: &str,
        date: &str,
        source: i64,
        quote: &str,
        origin: &str,
        detail: Option<&FactDetail>,
    ) -> Result<i64> {
        if subject == 0 || subject == obj {
            return Ok(0);
        }
        let fallback = FactDetail::default();
        let d = detail.unwrap_or(&fallback);
        let value = if obj > 0 { "" } else { value.trim() };
        let status = if origin == "record" { "record" } else { "found" };
        let added = self.exec(
            "INSERT OR IGNORE INTO facts(subject,relation,object,value,date,source,quote,status,origin,phrase,modality,amount,role,place,ends) VALUES($p0,$p1,$p2,$p3,$p4,$p5,$p6,$p7,$p8,$p9,$p10,$p11,$p12,$p13,$p14)",
            &[&subject, &relation, &obj, &value, &date, &source, &quote, &status, &origin, &d.phrase, &d.modality, &d.amount, &d.role, &d.place, &d.until],
        )?;
        if added == 0 {
            return Ok(0);
        }
        Ok(self.read("SELECT last_insert_rowid()", &[], |r| r.get::<_, i64>(0))?[0])
    }

    /// Gives a party its finer kind (as `ontology::fine`), unless it has one already.
    pub fn set_fine(&self, actor: i64, fine: &str) -> Result<()> {
        if actor > 0 && !fine.is_empty() {
            self.exec("UPDATE actors SET fine=$p1 WHERE id=$p0 AND fine=''", &[&actor, &fine])?;
        }
        Ok(())
    }

    /// A party's finer kind, or "".
    pub fn fine(&self, actor: i64) -> Result<String> {
        Ok(self.read("SELECT fine FROM actors WHERE id=$p0", &[&actor], |r| r.get::<_, String>(0))?.into_iter().next().unwrap_or_default())
    }

    /// Every fact not rejected.
    pub fn all_facts(&self) -> Result<Vec<Fact>> {
        self.read_facts(&format!("{FACT_COLUMNS} WHERE f.status<>'rejected'"), &[])
    }

    /// Facts with these ids (distinct), rejected ones included, in SQLite's order.
    pub fn facts_by_ids(&self, ids: &[i64]) -> Result<Vec<Fact>> {
        let list = text::distinct(ids.iter().copied());
        if list.is_empty() {
            return Ok(Vec::new());
        }
        self.read_facts(&format!("{FACT_COLUMNS} WHERE f.id IN ({})", join_ids(&list)), &[])
    }

    /// Facts naming a party as subject or object, by date.
    pub fn facts_about(&self, actor: i64) -> Result<Vec<Fact>> {
        self.read_facts(&format!("{FACT_COLUMNS} WHERE (f.subject=$p0 OR f.object=$p0) AND f.status<>'rejected' ORDER BY f.date"), &[&actor])
    }

    /// Facts drawn from these sources.
    pub fn facts_from(&self, sources: &[i64]) -> Result<Vec<Fact>> {
        let list = text::distinct(sources.iter().copied());
        if list.is_empty() {
            return Ok(Vec::new());
        }
        self.read_facts(&format!("{FACT_COLUMNS} WHERE f.source IN ({}) AND f.status<>'rejected'", join_ids(&list)), &[])
    }

    pub fn judge_fact(&self, id: i64, accepted: bool) -> Result<()> {
        self.exec("UPDATE facts SET status=$p1 WHERE id=$p0", &[&id, &if accepted { "accepted" } else { "rejected" }])?;
        Ok(())
    }

    /// This version of the source was read for facts.
    pub fn facts_read(&self, source: i64, digest: &str) -> Result<bool> {
        Ok(!self.read("SELECT 1 FROM facts_read WHERE source=$p0 AND digest=$p1", &[&source, &digest], |_| Ok(1))?.is_empty())
    }

    pub fn mark_facts_read(&self, source: i64, digest: &str, model: &str) -> Result<()> {
        self.exec(
            "INSERT INTO facts_read(source,digest,model) VALUES($p0,$p1,$p2) ON CONFLICT(source) DO UPDATE SET digest=excluded.digest,model=excluded.model",
            &[&source, &digest, &model],
        )?;
        Ok(())
    }

    /// Stored sources no model has read for facts yet, newest first.
    pub fn unread_for_facts(&self, limit: i64) -> Result<Vec<Article>> {
        self.read(
            "SELECT * FROM articles WHERE id NOT IN (SELECT source FROM facts_read) AND length(body)>200 ORDER BY date DESC LIMIT $p0",
            &[&limit],
            Article::from_row,
        )
    }

    // ---- Cases and their sources ---------------------------------------------------------------

    pub fn add_case_sources(&self, case_id: i64, sources: &[i64]) -> Result<()> {
        self.batch(|| {
            for s in text::distinct(sources.iter().copied()) {
                self.exec("INSERT OR IGNORE INTO case_sources(case_id,source) VALUES($p0,$p1)", &[&case_id, &s])?;
            }
            Ok(())
        })
    }

    /// Every source a case drew on: what the investigation read and what its claims cite.
    pub fn case_sources(&self, case_id: i64) -> Result<Vec<i64>> {
        let listed = self.read("SELECT source FROM case_sources WHERE case_id=$p0", &[&case_id], |r| r.get::<_, i64>(0))?;
        let cited: Vec<i64> = self.cases()?.into_iter().find(|c| c.id == case_id).map(|c| c.draft.claims.iter().map(|x| x.source).collect()).unwrap_or_default();
        Ok(text::distinct(listed.into_iter().chain(cited)))
    }

    // ---- Links and follow-ups -------------------------------------------------------------------

    pub fn link_by_id(&self, id: i64) -> Result<Option<Link>> {
        Ok(self
            .read(&format!("SELECT {LINK_COLUMNS} FROM links WHERE id=$p0"), &[&id], Link::from_row)?
            .into_iter()
            .next())
    }

    /// A case's links that are not dismissed: accepted first, then by score.
    pub fn links(&self, case_id: i64) -> Result<Vec<Link>> {
        self.read(
            &format!("SELECT {LINK_COLUMNS} FROM links WHERE case_id=$p0 AND status<>'dismissed' ORDER BY status='accepted' DESC, score DESC"),
            &[&case_id],
            Link::from_row,
        )
    }

    /// Replaces a case's unreviewed links with a fresh set. Links an editor accepted or
    /// dismissed keep that ruling; new findings are returned so they can be announced.
    pub fn save_links(&self, case_id: i64, found: &[Link]) -> Result<Vec<Link>> {
        let before: HashSet<String> = self.read("SELECT signature FROM links WHERE case_id=$p0", &[&case_id], |r| r.get::<_, String>(0))?.into_iter().collect();
        self.batch(|| {
            let keep: HashSet<&str> = found.iter().map(|l| l.signature.as_str()).collect();
            for (id, signature) in self.read("SELECT id,signature FROM links WHERE case_id=$p0 AND status='new'", &[&case_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })? {
                if !keep.contains(signature.as_str()) {
                    self.exec("DELETE FROM links WHERE id=$p0", &[&id])?;
                }
            }
            for l in found {
                let facts = Json::from(l.facts.clone()).to_compact();
                self.exec(
                    "INSERT INTO links(case_id,kind,signature,title,detail,facts,score,pattern,strength,confidence,support,against) VALUES($p0,$p1,$p2,$p3,$p4,$p5,$p6,$p7,$p8,$p9,$p10,$p11) ON CONFLICT(case_id,signature) DO UPDATE SET title=excluded.title,detail=excluded.detail,facts=excluded.facts,score=excluded.score,pattern=excluded.pattern,strength=excluded.strength,confidence=excluded.confidence,support=excluded.support,against=excluded.against",
                    &[&case_id, &l.kind, &l.signature, &l.title, &l.detail, &facts, &l.score, &l.pattern, &l.strength, &l.confidence, &l.support, &l.against],
                )?;
            }
            Ok(())
        })?;
        Ok(self.links(case_id)?.into_iter().filter(|l| !before.contains(&l.signature)).collect())
    }

    /// Rules on a link: `accepted` or `dismissed`; anything else makes it `new` again. A
    /// dismissal may carry one of the reasons in `shared/breakers/editors.json`, which later
    /// links between the same parties are weighed by; any other reason is stored as "".
    pub fn judge_link(&self, id: i64, status: &str, reason: &str) -> Result<()> {
        let status = if status == "accepted" || status == "dismissed" { status } else { "new" };
        let known = status == "dismissed" && crate::breakers::reasons()?.iter().any(|(k, _)| k == reason);
        let reason = if known { reason } else { "" };
        self.exec("UPDATE links SET status=$p1,reason=$p2 WHERE id=$p0", &[&id, &status, &reason])?;
        // An accepted link teaches its shape; one no longer accepted takes it back (learn.md 2).
        if status == "accepted" {
            self.learn(id)?;
        } else {
            self.unlearn(id)?;
        }
        Ok(())
    }

    /// An editor names a link's shape: its facts become a pattern of the newsroom's own library,
    /// which every later search runs first (generate.md 3). Returns the pattern's id, or "" when
    /// there is no such link, the name has no letters or digits, or the name is taken.
    pub fn name_pattern(&self, link_id: i64, name: &str) -> Result<String> {
        let Some(link) = self.link_by_id(link_id)?.filter(|l| !self.is_sample(l.case).unwrap_or(false)) else { return Ok(String::new()) };
        let by_id: HashMap<i64, Fact> = self.facts_by_ids(&link.facts)?.into_iter().map(|f| (f.id, f)).collect();
        let facts: Vec<Fact> = link.facts.iter().filter_map(|id| by_id.get(id).cloned()).collect();
        let in_case: HashSet<i64> = self.case_sources(link.case)?.into_iter().collect();
        let facts: Vec<Fact> = facts.iter().filter(|f| in_case.contains(&f.source)).chain(facts.iter().filter(|f| !in_case.contains(&f.source))).cloned().collect();
        let Some(pattern) = crate::patterns::generalise(name, &facts) else { return Ok(String::new()) };
        let slug = pattern["name"].as_str().unwrap_or("").to_string();
        if !self.read("SELECT id FROM named_patterns WHERE name=$p0", &[&slug], |r| r.get::<_, i64>(0))?.is_empty() {
            return Ok(String::new());
        }
        self.exec("INSERT INTO named_patterns(name,pattern,link) VALUES($p0,$p1,$p2)", &[&slug, &pattern.to_string(), &link_id])?;
        Ok(pattern["id"].as_str().unwrap_or("").to_string())
    }

    /// The patterns editors have named, oldest first.
    pub fn named_patterns(&self) -> Result<Vec<serde_json::Value>> {
        let texts = self.read("SELECT pattern FROM named_patterns ORDER BY id", &[], |r| r.get::<_, String>(0))?;
        texts.iter().map(|t| Ok(serde_json::from_str(t)?)).collect()
    }

    /// Every link an editor accepted or dismissed, in any case, oldest first.
    pub fn rulings(&self) -> Result<Vec<crate::breakers::Ruling>> {
        self.read("SELECT pattern,status,reason,facts,against FROM links WHERE status IN ('accepted','dismissed') ORDER BY id", &[], |r| {
            let facts: String = r.get(3)?;
            let against: String = r.get(4)?;
            Ok(crate::breakers::Ruling {
                pattern: r.get(0)?,
                status: r.get(1)?,
                reason: r.get(2)?,
                facts: serde_json::from_str::<Option<Vec<i64>>>(&facts).ok().flatten().unwrap_or_default(),
                against: against.split('\n').filter(|l| !l.is_empty()).map(|l| l.split('\t').next().unwrap_or("").to_string()).collect(),
            })
        })
    }

    /// A case's follow-ups, open ones first.
    pub fn follow_ups(&self, case_id: i64) -> Result<Vec<FollowUp>> {
        self.read(
            "SELECT id,case_id,link,question,tool,argument,status,result FROM followups WHERE case_id=$p0 ORDER BY status='open' DESC, id",
            &[&case_id],
            |r| {
                Ok(FollowUp {
                    id: r.get(0)?,
                    case: r.get(1)?,
                    link: r.get(2)?,
                    question: r.get(3)?,
                    tool: r.get(4)?,
                    argument: r.get(5)?,
                    status: r.get(6)?,
                    result: r.get(7)?,
                })
            },
        )
    }

    /// What a follow-up's tool should be given: one name for a register lookup (the first of a
    /// list, without years), a short query otherwise (`data.md` 7.7).
    pub fn follow_up_argument(tool: &str, argument: &str) -> String {
        let collapsed = text::squash(argument);
        let text_ = text::trim_chars(&collapsed, &['"', '“', '”']).to_string();
        if NAMED_TOOLS.contains(&tool) {
            let first = text_
                .split([',', '|', ';', '/'])
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .find(|p| !re!(r"^\d{4}$").is_match(p))
                .unwrap_or("")
                .to_string();
            return re!(r"\s*\(?\b(1[89]|20)\d{2}\b\)?").replace_all(&first, "").trim().to_string();
        }
        if tool == "open" || tool == "fetch" || tool == "archive" {
            return text_;
        }
        let replaced = text_.replace('|', " ").replace(',', " ");
        replaced.split(' ').filter(|w| !w.is_empty()).take(10).collect::<Vec<_>>().join(" ")
    }

    pub fn add_follow_up(&self, case_id: i64, link: i64, question: &str, tool: &str, argument: &str) -> Result<()> {
        let argument = Desk::follow_up_argument(tool, argument);
        if text::len16(&argument) < 2 {
            return Ok(());
        }
        // The same lookup asked twice in different words runs once.
        if !self
            .read("SELECT 1 FROM followups WHERE case_id=$p0 AND tool=$p1 AND lower(argument)=lower($p2)", &[&case_id, &tool, &argument], |_| Ok(1))?
            .is_empty()
        {
            return Ok(());
        }
        self.exec(
            "INSERT OR IGNORE INTO followups(case_id,link,question,tool,argument) VALUES($p0,$p1,$p2,$p3,$p4)",
            &[&case_id, &link, &question.trim(), &tool, &argument],
        )?;
        Ok(())
    }

    pub fn finish_follow_up(&self, id: i64, result: &str) -> Result<()> {
        self.exec("UPDATE followups SET status='done',result=$p1 WHERE id=$p0", &[&id, &result])?;
        Ok(())
    }

    pub fn drop_follow_up(&self, id: i64) -> Result<()> {
        self.exec("DELETE FROM followups WHERE id=$p0", &[&id])?;
        Ok(())
    }
}

/// `\p{Lu}`: an upper-case letter (general category Lu). Rust's `is_uppercase` also accepts a
/// few other-letter and symbol characters, so the regex decides.
pub(crate) fn is_lu(c: char) -> bool {
    let mut buf = [0u8; 4];
    re!(r"^\p{Lu}$").is_match(c.encode_utf8(&mut buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(Desk::name_key("Gov. Rick Snyder"), "rick snyder");
        assert_eq!(Desk::name_key("Rick Snyder's"), "rick snyder");
        assert_eq!(Desk::name_key("Environmental Protection Agency (EPA)"), "environmental protection agency");
        assert_eq!(Desk::initials("environmental protection agency"), "epa");
        assert_eq!(Desk::follow_up_argument("lobbying", "Purdue Frederick Company, 1952"), "Purdue Frederick Company");
        assert_eq!(Desk::follow_up_argument("spending", "Purdue Pharma | Sackler family"), "Purdue Pharma");
        assert_eq!(Desk::follow_up_argument("filings", "Purdue Pharma (1996)"), "Purdue Pharma");
        assert_eq!(Desk::follow_up_argument("web", "a, b | c d e f g h i j k l"), "a b c d e f g h i j");
    }

    #[test]
    fn pieces() {
        let p = Desk::pieces("  Title ", "One. Two.\n\nThree");
        assert_eq!(p, vec!["Title", "One. Two. Three"]);
    }
}
