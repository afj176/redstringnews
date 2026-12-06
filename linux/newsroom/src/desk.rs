//! The desk: the SQLite database every part of the newsroom reads and writes (Desk.cs).
//!
//! [`Desk::open`] creates the database exactly as `shared/schema/desk.sql` says, in the same
//! order as Windows, so a backup made on one OS restores on another. All SQL is the text the
//! C# sends, with `$p0`, `$p1`, … bound by name.
//!
//! The rest of the desk's operations live in [`crate::memory`] (passages, parties, facts, links,
//! follow-ups, vectors) and [`crate::holdings`] (sources, search, collections, watches, kept
//! copies), as `impl Desk` blocks, mirroring the C# partial class.
//!
//! A `Desk` holds one SQLite connection. It is `Send` but not `Sync`: share it between threads
//! behind a `Mutex`, or open a second desk on the same root.

use crate::dotnet_json::Json;
use crate::semantic::Vectors;
use crate::text;
use crate::{Error, Result};
use rusqlite::types::ToSql;
use rusqlite::{Connection, Row};
use serde::Deserialize;
use std::cell::{Cell, OnceCell};
use std::path::{Path, PathBuf};

// ---- Records --------------------------------------------------------------------------------

/// A source: a wire story, a researched page, a record or one of the reporter's files.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Article {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub body: String,
    pub date: String,
    /// The `feeds.id` whose refresh or backfill stored it; 0 when unknown (`scores.md` 1.1).
    pub feed: i64,
    /// UTC "O" when a refresh or backfill first stored it; empty otherwise.
    pub seen: String,
    /// A wire item's outbound links, joined by `\n` (`scores.md` 1.2).
    pub links: String,
}

impl Article {
    pub fn new(id: i64, title: &str, url: &str, body: &str, date: &str) -> Article {
        Article { id, title: title.into(), url: url.into(), body: body.into(), date: date.into(), ..Default::default() }
    }

    /// Where the source lives, for display: `your files` for an imported file, otherwise the
    /// host (punycode) with every `www.` removed.
    pub fn domain(&self) -> String {
        if self.url.len() >= 5 && self.url[..5].eq_ignore_ascii_case("file:") {
            return "your files".into();
        }
        url::Url::parse(&self.url).ok().and_then(|u| u.host_str().map(|h| h.replace("www.", ""))).unwrap_or_default()
    }

    pub(crate) fn from_row(r: &Row) -> rusqlite::Result<Article> {
        // The columns added later are read by name, so a query without them still reads.
        let feed = r.get::<_, Option<i64>>("feed").ok().flatten().unwrap_or(0);
        let seen = r.get::<_, Option<String>>("seen").ok().flatten().unwrap_or_default();
        let links = r.get::<_, Option<String>>("links").ok().flatten().unwrap_or_default();
        Ok(Article { id: r.get(0)?, title: r.get(1)?, url: r.get(2)?, body: r.get(3)?, date: r.get(4)?, feed, seen, links })
    }
}

/// One claim of a draft: what it says, the source id it cites and the exact quotation.
#[derive(Clone, Debug, PartialEq, Deserialize, Default)]
#[serde(default)]
pub struct Claim {
    #[serde(rename = "Text", deserialize_with = "or_default")]
    pub text: String,
    #[serde(rename = "Source", deserialize_with = "or_default")]
    pub source: i64,
    #[serde(rename = "Quote", deserialize_with = "or_default")]
    pub quote: String,
}

impl Claim {
    pub fn new(text: &str, source: i64, quote: &str) -> Claim {
        Claim { text: text.into(), source, quote: quote.into() }
    }
}

/// A person, organization, place, thing or event the story is about.
#[derive(Clone, Debug, PartialEq, Deserialize, Default)]
#[serde(default)]
pub struct Subject {
    #[serde(rename = "Name", deserialize_with = "or_default")]
    pub name: String,
    #[serde(rename = "Kind", deserialize_with = "or_default")]
    pub kind: String,
    #[serde(rename = "Role", deserialize_with = "or_default")]
    pub role: String,
}

impl Subject {
    pub fn new(name: &str, kind: &str, role: &str) -> Subject {
        Subject { name: name.into(), kind: kind.into(), role: role.into() }
    }
}

/// A story draft. Stored in `cases.draft` as compact JSON with the properties `Title`,
/// `Summary`, `Claims`, `OpenQuestion`, `Subjects` in that order (`data.md` 4.2).
#[derive(Clone, Debug, PartialEq, Deserialize, Default)]
#[serde(default)]
pub struct Draft {
    #[serde(rename = "Title", deserialize_with = "or_default")]
    pub title: String,
    #[serde(rename = "Summary", deserialize_with = "or_default")]
    pub summary: String,
    #[serde(rename = "Claims", deserialize_with = "or_default")]
    pub claims: Vec<Claim>,
    #[serde(rename = "OpenQuestion", deserialize_with = "or_default")]
    pub open_question: String,
    /// `None` for drafts saved before subjects existed (absent, not empty).
    #[serde(rename = "Subjects")]
    pub subjects: Option<Vec<Subject>>,
}

impl Draft {
    pub fn new(title: &str, summary: &str, claims: Vec<Claim>, open_question: &str) -> Draft {
        Draft { title: title.into(), summary: summary.into(), claims, open_question: open_question.into(), subjects: None }
    }

    /// The JSON value, properties in declaration order.
    pub fn to_json_value(&self) -> Json {
        Json::object()
            .with("Title", &self.title)
            .with("Summary", &self.summary)
            .with(
                "Claims",
                Json::Array(
                    self.claims
                        .iter()
                        .map(|c| Json::object().with("Text", &c.text).with("Source", c.source).with("Quote", &c.quote))
                        .collect(),
                ),
            )
            .with("OpenQuestion", &self.open_question)
            .with(
                "Subjects",
                self.subjects.as_ref().map(|s| {
                    Json::Array(s.iter().map(|x| Json::object().with("Name", &x.name).with("Kind", &x.kind).with("Role", &x.role)).collect())
                }),
            )
    }

    /// `JsonSerializer.Serialize(draft)`: compact, .NET escaping.
    pub fn to_json(&self) -> String {
        self.to_json_value().to_compact()
    }

    /// `JsonSerializer.Deserialize<Draft>(json)`: property names are case-sensitive and missing
    /// properties take their defaults.
    pub fn from_json(json: &str) -> Result<Draft> {
        Ok(serde_json::from_str(json)?)
    }
}

/// A picture candidate with the attribution needed to use it (Research.cs `Picture`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Picture {
    pub url: String,
    pub thumb: String,
    pub title: String,
    pub credit: String,
    pub license: String,
    pub page: String,
    pub origin: String,
}

impl Picture {
    pub fn new(url: &str, thumb: &str, title: &str, credit: &str, license: &str, page: &str, origin: &str) -> Picture {
        Picture {
            url: url.into(),
            thumb: thumb.into(),
            title: title.into(),
            credit: credit.into(),
            license: license.into(),
            page: page.into(),
            origin: origin.into(),
        }
    }
}

/// A subject pinned to a case board, with its picture and the picture's attribution.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub id: i64,
    pub case: i64,
    pub name: String,
    pub kind: String,
    pub role: String,
    /// Absolute path of the picture, or "". Already looked up under this data folder when the
    /// stored path came from another computer (see [`Desk::local_file`]).
    pub file: String,
    pub credit: String,
    pub license: String,
    pub page: String,
    pub origin: String,
    pub confirmed: bool,
}

impl Figure {
    /// The picture file is set and exists on disk.
    pub fn has_picture(&self) -> bool {
        !self.file.is_empty() && Path::new(&self.file).is_file()
    }
}

/// A case file: the draft, the editor's review state and the claim rulings.
#[derive(Clone, Debug, PartialEq)]
pub struct CaseFile {
    pub id: i64,
    pub draft: Draft,
    pub status: String,
    pub notes: String,
    pub checks: i32,
    pub model: String,
    pub date: String,
    pub meta: CaseMeta,
}

impl CaseFile {
    /// Percent of claims ruled `verified` (integer division; 0 without claims).
    pub fn fact_check(&self) -> i32 {
        let n = self.draft.claims.len() as i32;
        if n == 0 { 0 } else { 100 * self.meta.verified(n as usize) as i32 / n }
    }

    /// Every named individual is `cleared` (true when there are none).
    pub fn legal_clear(&self) -> bool {
        self.meta.people.iter().all(|p| p.legal == "cleared")
    }
}

/// A named individual and their legal clearance (`pending`, `cleared`, `flagged`).
#[derive(Clone, Debug, PartialEq, Deserialize, Default)]
#[serde(default)]
pub struct Person {
    #[serde(rename = "Name", deserialize_with = "or_default")]
    pub name: String,
    #[serde(rename = "Role", deserialize_with = "or_default")]
    pub role: String,
    #[serde(rename = "Legal", deserialize_with = "or_default")]
    pub legal: String,
}

impl Person {
    pub fn new(name: &str, role: &str, legal: &str) -> Person {
        Person { name: name.into(), role: role.into(), legal: legal.into() }
    }
}

/// A board position.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Default)]
#[serde(default)]
pub struct Spot {
    #[serde(rename = "X")]
    pub x: f64,
    #[serde(rename = "Y")]
    pub y: f64,
}

/// Editor-owned state: claim rulings, named individuals and board layout. Stored in
/// `cases.meta` as `{"States":[…],"People":[…],"Layout":{…}}` (`data.md` 4.3).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct CaseMeta {
    pub states: Vec<String>,
    pub people: Vec<Person>,
    /// Board node key → position, in insertion order.
    pub layout: Vec<(String, Spot)>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MetaJson {
    #[serde(rename = "States", deserialize_with = "or_default")]
    states: Vec<Option<String>>,
    #[serde(rename = "People", deserialize_with = "or_default")]
    people: Vec<Person>,
    #[serde(rename = "Layout", deserialize_with = "or_default")]
    layout: serde_json::Map<String, serde_json::Value>,
}

impl CaseMeta {
    /// The ruling for claim `i`; a missing one is `unverified`.
    pub fn state(&self, claim: usize) -> &str {
        self.states.get(claim).map_or("unverified", String::as_str)
    }

    /// How many of the first `claims` claims are `verified`.
    pub fn verified(&self, claims: usize) -> usize {
        (0..claims).filter(|&i| self.state(i) == "verified").count()
    }

    pub fn to_json(&self) -> String {
        Json::object()
            .with("States", self.states.clone())
            .with(
                "People",
                Json::Array(self.people.iter().map(|p| Json::object().with("Name", &p.name).with("Role", &p.role).with("Legal", &p.legal)).collect()),
            )
            .with(
                "Layout",
                Json::Object(self.layout.iter().map(|(k, s)| (k.clone(), Json::object().with("X", s.x).with("Y", s.y))).collect()),
            )
            .to_compact()
    }

    /// Reads stored meta. A JSON `null` gives an empty meta.
    pub fn from_json(json: &str) -> Result<CaseMeta> {
        let parsed: Option<MetaJson> = serde_json::from_str(json)?;
        let m = parsed.unwrap_or_default();
        Ok(CaseMeta {
            states: m.states.into_iter().map(Option::unwrap_or_default).collect(),
            people: m.people,
            layout: m
                .layout
                .into_iter()
                .map(|(k, v)| (k, serde_json::from_value::<Option<Spot>>(v).ok().flatten().unwrap_or_default()))
                .collect(),
        })
    }
}

/// A source the wire reads (`sources.md` 1.1): a feed, a records feed, a search, a watched page
/// or a kept document.
#[derive(Clone, Debug, PartialEq)]
pub struct Feed {
    pub id: i64,
    pub url: String,
    pub enabled: bool,
    pub status: String,
    /// `feed`, `records`, `search`, `watch` or `doc`.
    pub kind: String,
    pub name: String,
    pub meta: std::collections::HashMap<String, String>,
    pub added: String,
    pub seen: String,
    /// Failed refreshes in a row (`scores.md` 1.3).
    pub fails: i64,
    /// UTC "O" of the first failure of the current run of failures.
    pub since: String,
    /// UTC "O" of the last successful refresh.
    pub ok: String,
    /// A feed address that replaces this one, empty when none.
    pub moved: String,
}

impl Feed {
    /// A plain feed with no name, meta or history.
    pub fn new(id: i64, url: &str, enabled: bool, status: &str) -> Feed {
        Feed {
            id,
            url: url.into(),
            enabled,
            status: status.into(),
            kind: "feed".into(),
            name: String::new(),
            meta: Default::default(),
            added: String::new(),
            seen: String::new(),
            fails: 0,
            since: String::new(),
            ok: String::new(),
            moved: String::new(),
        }
    }
}

/// An investigation's log.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: i64,
    pub topic: String,
    pub model: String,
    pub state: String,
    pub trace: String,
    pub date: String,
}

/// Media attached to a source, with the model's description.
#[derive(Clone, Debug, PartialEq)]
pub struct Exhibit {
    pub id: i64,
    pub source: i64,
    pub file: String,
    pub description: String,
    pub model: String,
}

/// Null or a missing property reads as the type's default (System.Text.Json leaves a C#
/// default in place; the C# then treats a null string as empty where it matters).
pub(crate) fn or_default<'de, D, T>(d: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

// ---- Data folder ------------------------------------------------------------------------------

/// The newsroom folder: `$REDSTRING_HOME` when set and not empty, otherwise
/// `$XDG_DATA_HOME/RedStringNews`, otherwise `~/.local/share/RedStringNews`.
pub fn default_root() -> PathBuf {
    if let Some(home) = std::env::var_os("REDSTRING_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home);
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join("RedStringNews");
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".local").join("share").join("RedStringNews")
}

static VEC: std::sync::Once = std::sync::Once::new();

/// Registers the statically linked sqlite-vec 0.1.9 (`sqlite3_vec_init`) for every connection
/// opened afterwards.
pub fn register_vec() {
    VEC.call_once(|| unsafe {
        #[allow(clippy::missing_transmute_annotations)]
        rusqlite::ffi::sqlite3_auto_extension(Some(std::mem::transmute(sqlite_vec::sqlite3_vec_init as *const ())));
    });
}

// ---- The desk ---------------------------------------------------------------------------------

/// The newsroom database and data folder.
pub struct Desk {
    pub(crate) db: Connection,
    root: PathBuf,
    pub(crate) in_batch: Cell<bool>,
    pub(crate) vec: bool,
    vectors: OnceCell<Vectors>,
}

/// The checklist an editor works through before publishing (`data.md` 4.4).
pub const CHECKLIST: [&str; 7] = [
    "Quotations checked against the original sources",
    "Claims, attribution and uncertainty reviewed",
    "Legal review signed off",
    "Identifying information redacted where required",
    "Second source for every person named as a suspect",
    "Right of reply attempted for all named parties",
    "Speculation labeled as speculation, not fact",
];

/// `(1 << 7) - 1` = 127: every checklist item done.
pub const CHECKLIST_DONE: i32 = (1 << CHECKLIST.len()) - 1;

/// The five kinds of subject and party.
pub const KINDS: [&str; 5] = ["person", "organization", "place", "thing", "event"];

/// True when `kind` is one of [`KINDS`].
pub fn is_kind(kind: &str) -> bool {
    KINDS.contains(&kind)
}

const SECTION1: &str = "PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS articles(id INTEGER PRIMARY KEY,title TEXT NOT NULL,url TEXT UNIQUE NOT NULL,body TEXT NOT NULL,date TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS feeds(id INTEGER PRIMARY KEY,url TEXT UNIQUE NOT NULL,enabled INTEGER DEFAULT 1,status TEXT DEFAULT 'Ready');
CREATE TABLE IF NOT EXISTS cases(id INTEGER PRIMARY KEY,draft TEXT NOT NULL,status TEXT DEFAULT 'Review',notes TEXT DEFAULT '',checks INTEGER DEFAULT 0,model TEXT,date TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS settings(name TEXT PRIMARY KEY,value TEXT);
CREATE TABLE IF NOT EXISTS runs(id INTEGER PRIMARY KEY,topic TEXT,model TEXT,state TEXT DEFAULT 'Working',trace TEXT DEFAULT '');
CREATE TABLE IF NOT EXISTS exhibits(id INTEGER PRIMARY KEY,source INTEGER REFERENCES articles(id),file TEXT,description TEXT,model TEXT,UNIQUE(source,file));
CREATE TABLE IF NOT EXISTS vectors(source INTEGER,model TEXT,digest TEXT,data BLOB,PRIMARY KEY(source,model));
CREATE TABLE IF NOT EXISTS figures(id INTEGER PRIMARY KEY,case_id INTEGER NOT NULL,name TEXT NOT NULL,kind TEXT NOT NULL,role TEXT DEFAULT '',file TEXT DEFAULT '',credit TEXT DEFAULT '',license TEXT DEFAULT '',page TEXT DEFAULT '',origin TEXT DEFAULT '',confirmed INTEGER DEFAULT 0,UNIQUE(case_id,name));
";

/// The four feeds a new newsroom starts with, in order: American by default.
pub const DEFAULT_FEEDS: [&str; 4] = [
    "https://feeds.npr.org/1001/rss.xml",
    "https://www.pbs.org/newshour/feeds/rss/headlines",
    "https://www.propublica.org/feeds/propublica/main",
    "https://www.icij.org/feed/",
];

/// The UK world feeds older newsrooms were seeded with, and the US feed that takes each one's place.
const UK_SWAPS: [(&str, &str); 2] = [
    ("https://feeds.bbci.co.uk/news/world/rss.xml", "https://feeds.npr.org/1001/rss.xml"),
    ("https://www.theguardian.com/world/rss", "https://www.pbs.org/newshour/feeds/rss/headlines"),
];

impl Desk {
    /// Opens (creating if needed) the newsroom at `root` and brings its database up to date, in
    /// the order `desk.sql` gives. Call [`crate::backup::apply_pending`] and
    /// [`crate::protection::apply_pending`] first.
    pub fn open(root: impl AsRef<Path>) -> Result<Desk> {
        let root = root.as_ref().to_path_buf();
        std::fs::create_dir_all(&root)?;
        register_vec();
        // An encrypted memory needs its key from the login keyring before anything reads it;
        // without it the desk does not open and nothing is touched.
        let key = if crate::protection::encrypted(&root) {
            Some(crate::protection::key(&root).map_err(|reason| {
                Error::Other(format!(
                    "Red String News could not open the encrypted memory: {reason} Unlock the login keyring (Secret Service) and start Red String News again."
                ))
            })?)
        } else {
            None
        };
        let db = Connection::open(root.join("desk.sqlite3"))?;
        if let Some(key) = &key {
            crate::protection::unlock_database(&db, key)
                .map_err(|e| Error::Other(format!("Red String News could not open the encrypted memory: {e} Nothing was changed.")))?;
        }
        let mut desk = Desk { db, root, in_batch: Cell::new(false), vec: false, vectors: OnceCell::new() };
        desk.db.execute_batch(SECTION1)?;
        if desk.read("SELECT name FROM pragma_table_info('cases') WHERE name='meta'", &[], |_| Ok(1))?.is_empty() {
            desk.exec("ALTER TABLE cases ADD COLUMN meta TEXT DEFAULT '{}'", &[])?;
        }
        if desk.read("SELECT name FROM pragma_table_info('runs') WHERE name='date'", &[], |_| Ok(1))?.is_empty() {
            desk.exec("ALTER TABLE runs ADD COLUMN date TEXT DEFAULT ''", &[])?;
        }
        let feed_columns = [
            ("feeds", "kind", "TEXT DEFAULT 'feed'"),
            ("feeds", "name", "TEXT DEFAULT ''"),
            ("feeds", "meta", "TEXT DEFAULT '{}'"),
            ("feeds", "added", "TEXT DEFAULT ''"),
            ("feeds", "seen", "TEXT DEFAULT ''"),
            // scores.md 1.1, 1.3 and 1.5.
            ("feeds", "fails", "INTEGER DEFAULT 0"),
            ("feeds", "since", "TEXT DEFAULT ''"),
            ("feeds", "ok", "TEXT DEFAULT ''"),
            ("feeds", "moved", "TEXT DEFAULT ''"),
            ("articles", "feed", "INTEGER DEFAULT 0"),
            ("articles", "seen", "TEXT DEFAULT ''"),
            ("articles", "links", "TEXT DEFAULT ''"),
            ("runs", "case_id", "INTEGER DEFAULT 0"),
        ];
        for (table, column, definition) in feed_columns {
            if desk.read(&format!("SELECT name FROM pragma_table_info('{table}') WHERE name=$p0"), &[&column], |_| Ok(1))?.is_empty() {
                desk.exec(&format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"), &[])?;
            }
        }
        desk.db.execute_batch("CREATE TABLE IF NOT EXISTS calls(id INTEGER PRIMARY KEY,tool TEXT NOT NULL,at TEXT NOT NULL,ok INTEGER NOT NULL,note TEXT DEFAULT '',run INTEGER DEFAULT 0);")?;
        let old = crate::iso(chrono::Utc::now() - chrono::Duration::days(400));
        desk.exec("DELETE FROM calls WHERE at<$p0", &[&old])?;
        // A run still marked Working belongs to a process that is gone.
        desk.exec("UPDATE runs SET state='Interrupted' WHERE state='Working'", &[])?;
        desk.recheck_pictures()?;
        desk.open_memory()?;
        desk.open_holdings()?;
        desk.upgrade_picture_readers(cfg!(target_os = "macos"))?;
        if !desk.setting("feeds-seeded")?.is_empty() {
            desk.swap_uk_defaults()?;
            return Ok(desk);
        }
        for url in DEFAULT_FEEDS {
            desk.add_feed(url)?;
        }
        desk.set("feeds-seeded", "yes")?;
        desk.set("feeds-us", "yes")?;
        Ok(desk)
    }

    /// Once, in a newsroom seeded before the defaults were American: each old UK default still
    /// there is replaced by its US one. One the person removed stays removed, and the stories
    /// already stored are kept.
    fn swap_uk_defaults(&self) -> Result<()> {
        if !self.setting("feeds-us")?.is_empty() {
            return Ok(());
        }
        for (old, fresh) in UK_SWAPS {
            if self.exec("DELETE FROM feeds WHERE url=$p0", &[&old])? > 0 {
                self.add_feed(fresh)?;
            }
        }
        self.set("feeds-us", "yes")
    }

    /// The newsroom folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    // ---- SQL helpers (C# Exec / Read / Insert) -------------------------------------------------

    fn command<'a>(&'a self, sql: &str, values: &[&dyn ToSql]) -> Result<rusqlite::CachedStatement<'a>> {
        let mut st = self.db.prepare_cached(sql)?;
        for (i, v) in values.iter().enumerate() {
            if let Some(index) = st.parameter_index(&format!("$p{i}"))? {
                st.raw_bind_parameter(index, v)?;
            }
        }
        Ok(st)
    }

    /// Runs a statement and returns the number of rows it changed.
    pub(crate) fn exec(&self, sql: &str, values: &[&dyn ToSql]) -> Result<usize> {
        let mut st = self.command(sql, values)?;
        let n = st.raw_execute()?;
        Ok(n)
    }

    /// Runs a query and maps every row.
    pub(crate) fn read<T>(&self, sql: &str, values: &[&dyn ToSql], mut map: impl FnMut(&Row) -> rusqlite::Result<T>) -> Result<Vec<T>> {
        let mut st = self.command(sql, values)?;
        let mut rows = st.raw_query();
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(map(r)?);
        }
        Ok(out)
    }

    /// Runs an INSERT with ` RETURNING id` appended and returns the id.
    pub(crate) fn insert(&self, sql: &str, values: &[&dyn ToSql]) -> Result<i64> {
        let sql = format!("{sql} RETURNING id");
        self.read(&sql, values, |r| r.get::<_, i64>(0))?
            .into_iter()
            .next()
            .ok_or_else(|| Error::Other("The insert returned no id.".into()))
    }

    /// Runs `work` in one transaction (C# `Batch`). Nested calls join the outer transaction.
    /// On an error it rolls back and returns the error.
    pub fn batch<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        if self.in_batch.get() {
            return work();
        }
        self.db.execute_batch("BEGIN")?;
        self.in_batch.set(true);
        let result = work();
        self.in_batch.set(false);
        match result {
            Ok(v) => {
                self.db.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.db.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    pub(crate) fn has_table(&self, name: &str) -> Result<bool> {
        Ok(!self.read("SELECT 1 FROM sqlite_master WHERE name=$p0", &[&name], |_| Ok(1))?.is_empty())
    }

    // ---- Settings ---------------------------------------------------------------------------------

    /// The stored value, or "" when there is no row.
    /// Brings picture reader settings to one form, once per desk (data.md 3): `auto`, `""` for
    /// off, or a path. Before 0.12.1 a Mac stored automatic as `""` and off as `off`, while other
    /// systems stored off as `""`. Each setting's name holds its model's path, which says which
    /// system wrote it, so a desk carried between systems is read as each one meant it.
    pub fn upgrade_picture_readers(&self, on_mac: bool) -> Result<()> {
        if !self.setting("projector-format")?.is_empty() {
            return Ok(());
        }
        let blank = self.read("SELECT name FROM settings WHERE name LIKE 'projector:%' AND value=''", &[], |r| r.get::<_, String>(0))?;
        for name in blank {
            if written_on_mac(&name["projector:".len()..], on_mac) {
                self.set(&name, "auto")?;
            }
        }
        self.exec("UPDATE settings SET value='' WHERE name LIKE 'projector:%' AND value='off'", &[])?;
        self.set("projector-format", "2")
    }

    pub fn setting(&self, name: &str) -> Result<String> {
        self.setting_or(name, "")
    }

    /// The stored value, or `fallback` when there is no row.
    pub fn setting_or(&self, name: &str, fallback: &str) -> Result<String> {
        Ok(self
            .read("SELECT value FROM settings WHERE name=$p0", &[&name], |r| r.get::<_, String>(0))?
            .into_iter()
            .next()
            .unwrap_or_else(|| fallback.to_string()))
    }

    pub fn set(&self, name: &str, value: &str) -> Result<()> {
        self.exec("INSERT INTO settings VALUES($p0,$p1) ON CONFLICT(name) DO UPDATE SET value=excluded.value", &[&name, &value])?;
        Ok(())
    }

    // ---- Addresses ------------------------------------------------------------------------------

    /// An absolute http(s) address without user info, normalised (`data.md` 0.8), else
    /// `Enter an HTTP or HTTPS address.`
    pub fn web_url(value: &str) -> Result<url::Url> {
        let bad = || Error::Argument("Enter an HTTP or HTTPS address.".into());
        let u = url::Url::parse(value).map_err(|_| bad())?;
        if !(u.scheme() == "http" || u.scheme() == "https") || !u.username().is_empty() || u.password().is_some() || u.host_str().is_none() {
            return Err(bad());
        }
        Ok(u)
    }

    fn web_url_without_fragment(value: &str) -> Result<String> {
        let mut u = Desk::web_url(value)?;
        u.set_fragment(None);
        Ok(u.to_string())
    }

    /// The `file:` URI the desk stores for a file on this computer (`new Uri(fullPath).AbsoluteUri`).
    pub fn file_url(path: &Path) -> Result<String> {
        let full = std::path::absolute(path)?;
        url::Url::from_file_path(&full).map(|u| u.to_string()).map_err(|_| Error::Argument(format!("{} is not a file path.", path.display())))
    }

    /// A stored absolute path that may have come from another computer: the path itself when
    /// it exists, otherwise the same `media/…` or `snapshots/…` file under this newsroom folder
    /// when that exists (decision "Paths after restore"), otherwise the stored text unchanged.
    pub fn local_file(&self, stored: &str) -> String {
        if stored.is_empty() || Path::new(stored).exists() {
            return stored.to_string();
        }
        let normal = stored.replace('\\', "/");
        for folder in ["media", "snapshots"] {
            let marker = format!("/{folder}/");
            if let Some(at) = normal.rfind(&marker) {
                let rest = &normal[at + 1..];
                let candidate = rest.split('/').fold(self.root.clone(), |p, part| p.join(part));
                if candidate.is_file() {
                    return candidate.to_string_lossy().into_owned();
                }
            }
        }
        stored.to_string()
    }

    /// Reads one of the newsroom's files (pictures, exhibits, kept copies): decrypted when the
    /// file is encrypted, as it is otherwise (`protection::read_file`). Every read of a file
    /// under `media/`, `snapshots/` or a `before-restore-*` folder goes through here.
    pub fn read_file(&self, path: impl AsRef<Path>) -> Result<Vec<u8>> {
        crate::protection::read_file(&self.root, path.as_ref())
    }

    /// Writes one of the newsroom's files atomically: encrypted while the memory is encrypted
    /// (`protection::write_file`). Every write of a file under `media/` or `snapshots/` goes
    /// through here.
    pub fn write_file(&self, path: impl AsRef<Path>, data: &[u8]) -> Result<()> {
        crate::protection::write_file(&self.root, path.as_ref(), data)
    }

    /// A path another app can open for one of the newsroom's files: the file itself, or a
    /// decrypted copy in a private folder when it is encrypted (`protection::readable_copy`).
    pub fn readable_copy(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        crate::protection::readable_copy(&self.root, path.as_ref())
    }

    // ---- Feeds--------------------------------------------------------------------------------

    pub fn add_feed(&self, url: &str) -> Result<()> {
        let u = Desk::web_url(url.trim())?.to_string();
        self.exec("INSERT OR IGNORE INTO feeds(url) VALUES($p0)", &[&u])?;
        Ok(())
    }

    pub fn feed_enabled(&self, id: i64, enabled: bool) -> Result<()> {
        self.exec("UPDATE feeds SET enabled=$p1 WHERE id=$p0", &[&id, &enabled])?;
        Ok(())
    }

    pub fn feed_status(&self, id: i64, status: &str) -> Result<()> {
        self.exec("UPDATE feeds SET status=$p1 WHERE id=$p0", &[&id, &status])?;
        Ok(())
    }

    pub fn feeds(&self) -> Result<Vec<Feed>> {
        self.read("SELECT id,url,enabled,status,kind,name,meta,added,seen,fails,since,ok,moved FROM feeds ORDER BY id", &[], |r| {
            let text = |i: usize, fallback: &str| -> rusqlite::Result<String> { Ok(r.get::<_, Option<String>>(i)?.unwrap_or_else(|| fallback.to_string())) };
            Ok(Feed {
                id: r.get(0)?,
                url: r.get(1)?,
                enabled: r.get(2)?,
                status: r.get(3)?,
                kind: text(4, "feed")?,
                name: text(5, "")?,
                meta: crate::sources::read_meta(&text(6, "{}")?),
                added: text(7, "")?,
                seen: text(8, "")?,
                fails: r.get::<_, Option<i64>>(9)?.unwrap_or(0),
                since: text(10, "")?,
                ok: text(11, "")?,
                moved: text(12, "")?,
            })
        })
    }

    /// A successful refresh (`scores.md` 1.3).
    pub fn feed_ok(&self, id: i64) -> Result<()> {
        self.exec("UPDATE feeds SET fails=0,since='',ok=$p1 WHERE id=$p0", &[&id, &crate::iso_now()])?;
        Ok(())
    }

    /// A failed refresh; returns the failures in a row.
    pub fn feed_failed(&self, id: i64) -> Result<i64> {
        self.exec(
            "UPDATE feeds SET fails=COALESCE(fails,0)+1,since=CASE WHEN COALESCE(since,'')<>'' THEN since ELSE $p1 END WHERE id=$p0",
            &[&id, &crate::iso_now()],
        )?;
        Ok(self.read("SELECT fails FROM feeds WHERE id=$p0", &[&id], |r| r.get::<_, i64>(0))?.into_iter().next().unwrap_or(0))
    }

    /// The address a failing feed moved to (1.4).
    pub fn feed_moved(&self, id: i64, url: &str) -> Result<()> {
        self.exec("UPDATE feeds SET moved=$p1 WHERE id=$p0", &[&id, &url])?;
        Ok(())
    }

    /// Follows a move: the feed takes the new address and starts afresh. When another row already
    /// has that address, this row is removed instead.
    pub fn move_feed(&self, id: i64, url: &str) -> Result<()> {
        let address = Desk::web_url(url.trim())?.to_string();
        let taken = !self.read("SELECT id FROM feeds WHERE url=$p0 AND id<>$p1", &[&address, &id], |r| r.get::<_, i64>(0))?.is_empty();
        if taken {
            return self.remove_feed(id);
        }
        self.exec("UPDATE feeds SET url=$p1,moved='',fails=0,since='',status='Ready' WHERE id=$p0", &[&id, &address])?;
        Ok(())
    }

    // ---- Research calls (scores.md 1.5) ---------------------------------------------------------

    /// Records one research tool call.
    pub fn call(&self, tool: &str, ok: bool, note: &str, run: i64) -> Result<()> {
        self.exec("INSERT INTO calls(tool,at,ok,note,run) VALUES($p0,$p1,$p2,$p3,$p4)", &[&tool, &crate::iso_now(), &ok, &note, &run])?;
        Ok(())
    }

    /// Records one research tool call at a given time (for tests and imports).
    pub fn call_at(&self, tool: &str, at: &str, ok: bool, note: &str, run: i64) -> Result<()> {
        self.exec("INSERT INTO calls(tool,at,ok,note,run) VALUES($p0,$p1,$p2,$p3,$p4)", &[&tool, &at, &ok, &note, &run])?;
        Ok(())
    }

    /// The calls made since `since_utc`, oldest first.
    pub fn calls(&self, since_utc: chrono::DateTime<chrono::Utc>) -> Result<Vec<crate::scores::Call>> {
        self.read("SELECT tool,at,ok,note,run FROM calls WHERE at>=$p0 ORDER BY at,id", &[&crate::iso(since_utc)], |r| {
            Ok(crate::scores::Call {
                tool: r.get(0)?,
                at: r.get(1)?,
                ok: r.get::<_, i64>(2)? != 0,
                note: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                run: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
            })
        })
    }

    /// The case an investigation's run saved.
    pub fn run_case(&self, run: i64, case_id: i64) -> Result<()> {
        self.exec("UPDATE runs SET case_id=$p1 WHERE id=$p0", &[&run, &case_id])?;
        Ok(())
    }

    /// Every run that saved a case: run id → case id.
    pub fn run_cases(&self) -> Result<std::collections::HashMap<i64, i64>> {
        Ok(self.read("SELECT id,case_id FROM runs WHERE COALESCE(case_id,0)<>0", &[], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?.into_iter().collect())
    }

    /// Follows a source of any kind (`sources.md` 1.3). Returns its id when it is new.
    pub fn add_source(&self, url: &str, kind: &str, name: &str, meta: &std::collections::HashMap<String, String>) -> Result<Option<i64>> {
        let address = Desk::web_url(url.trim())?.to_string();
        let added = self.exec(
            "INSERT OR IGNORE INTO feeds(url,kind,name,meta,added) VALUES($p0,$p1,$p2,$p3,$p4)",
            &[&address, &kind, &name.trim(), &crate::sources::write_meta(meta), &crate::iso_now()],
        )? > 0;
        if !added {
            return Ok(None);
        }
        Ok(self.read("SELECT id FROM feeds WHERE url=$p0", &[&address], |r| r.get::<_, i64>(0))?.into_iter().next())
    }

    /// The text last seen on a watched page (at most 18000 characters).
    pub fn watch_seen(&self, id: i64, text: &str) -> Result<()> {
        let cut = text::left16(text, 18000);
        self.exec("UPDATE feeds SET seen=$p1 WHERE id=$p0", &[&id, &cut])?;
        Ok(())
    }

    /// `Name` when not blank, else the host without `www.` and `feeds.`.
    pub fn source_name(f: &Feed) -> String {
        crate::sources::source_name(f)
    }

    /// True when the desk already follows this address (`sources.md` 1.3).
    pub fn is_yours(&self, url: &str) -> Result<bool> {
        Ok(crate::sources::Followed::new(self.feeds()?).is_yours(url))
    }

    /// True when some feed is on this host or names it as its site.
    pub fn follows_host(&self, host: &str) -> Result<bool> {
        Ok(crate::sources::Followed::new(self.feeds()?).follows_host(host))
    }

    /// The newest stories' titles and addresses, without their text.
    pub fn recent_titles(&self, n: i64) -> Result<Vec<(String, String)>> {
        self.read("SELECT title,url FROM articles ORDER BY date DESC,id DESC LIMIT $p0", &[&n], |r| Ok((r.get(0)?, r.get(1)?)))
    }

    pub fn remove_feed(&self, id: i64) -> Result<()> {
        self.exec("DELETE FROM feeds WHERE id=$p0", &[&id])?;
        Ok(())
    }

    // ---- Articles -------------------------------------------------------------------------------

    /// Adds a wire story. Returns true when it was new (and splits it into passages).
    pub fn add_article(&self, title: &str, url: &str, body: &str, date: &str) -> Result<bool> {
        self.add_article_from(title, url, body, date, 0, "")
    }

    /// Adds a wire story with the feed that brought it and its outbound links (`scores.md` 1.1).
    /// An address already on file changes nothing.
    pub fn add_article_from(&self, title: &str, url: &str, body: &str, date: &str, feed: i64, links: &str) -> Result<bool> {
        let u = Desk::web_url_without_fragment(url)?;
        let added = self.exec(
            "INSERT OR IGNORE INTO articles(title,url,body,date,feed,seen,links) VALUES($p0,$p1,$p2,$p3,$p4,$p5,$p6)",
            &[&title, &u, &body, &date, &feed, &if feed != 0 { crate::iso_now() } else { String::new() }, &links],
        )? > 0;
        if added {
            let id = self.read("SELECT id FROM articles WHERE url=$p0", &[&u], |r| r.get::<_, i64>(0))?[0];
            self.chunk(id, title, body)?;
        }
        Ok(added)
    }

    /// Stores a researched page as a source and returns it with its id. A longer reading of a
    /// page already on file replaces the shorter one; the title is never updated.
    pub fn keep(&self, title: &str, url: &str, body: &str, date: &str) -> Result<Article> {
        let u = Desk::web_url_without_fragment(url)?;
        let title = if title.trim().is_empty() { u.clone() } else { title.trim().to_string() };
        let changed = self.exec(
            "INSERT INTO articles(title,url,body,date) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(url) DO UPDATE SET body=excluded.body WHERE length(excluded.body)>length(articles.body)",
            &[&title, &u, &body, &date],
        )? > 0;
        let kept = self.read("SELECT * FROM articles WHERE url=$p0", &[&u], Article::from_row)?.remove(0);
        if changed {
            self.chunk(kept.id, &kept.title, &kept.body)?;
        }
        Ok(kept)
    }

    /// Replaces a source's text and splits it again.
    pub fn body(&self, id: i64, body: &str) -> Result<()> {
        self.exec("UPDATE articles SET body=$p1 WHERE id=$p0", &[&id, &body])?;
        let title = self.read("SELECT title FROM articles WHERE id=$p0", &[&id], |r| r.get::<_, String>(0))?;
        let title = title.into_iter().next().ok_or_else(|| Error::InvalidOperation("Sequence contains no elements".into()))?;
        self.chunk(id, &title, body)
    }

    /// Every source, newest first (text order on `date`, then id).
    pub fn articles(&self) -> Result<Vec<Article>> {
        self.read("SELECT * FROM articles ORDER BY date DESC,id DESC", &[], Article::from_row)
    }

    pub fn article_by_id(&self, id: i64) -> Result<Option<Article>> {
        Ok(self.read("SELECT * FROM articles WHERE id=$p0", &[&id], Article::from_row)?.into_iter().next())
    }

    // ---- Cases ------------------------------------------------------------------------------------

    /// Every case, newest first.
    pub fn cases(&self) -> Result<Vec<CaseFile>> {
        let rows = self.read("SELECT id,draft,status,notes,checks,model,date,meta FROM cases ORDER BY id DESC", &[], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i32>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })?;
        rows.into_iter()
            .map(|(id, draft, status, notes, checks, model, date, meta)| {
                Ok(CaseFile {
                    id,
                    draft: Draft::from_json(&draft)?,
                    status,
                    notes,
                    checks,
                    model,
                    date,
                    meta: CaseMeta::from_json(meta.as_deref().unwrap_or("{}"))?,
                })
            })
            .collect()
    }

    pub fn save_meta(&self, id: i64, meta: &CaseMeta) -> Result<()> {
        self.exec("UPDATE cases SET meta=$p1 WHERE id=$p0", &[&id, &meta.to_json()])?;
        Ok(())
    }

    /// Removes everything the sample brought and everything done in it (`data.md` 5.4,
    /// `guide.md` 4).
    pub fn remove_sample(&self, model: &str, urls: &str) -> Result<()> {
        for table in ["learned_patterns", "named_patterns"] {
            self.exec(&format!("DELETE FROM {table} WHERE link IN (SELECT id FROM links WHERE case_id IN (SELECT id FROM cases WHERE model=$p0))"), &[&model])?;
        }
        for table in ["figures", "links", "followups", "case_sources", "hypotheses", "ideas"] {
            self.exec(&format!("DELETE FROM {table} WHERE case_id IN (SELECT id FROM cases WHERE model=$p0)"), &[&model])?;
        }
        let parties = self.read(
            "SELECT subject FROM facts WHERE source IN (SELECT id FROM articles WHERE url LIKE $p0) \
             UNION SELECT object FROM facts WHERE object<>0 AND source IN (SELECT id FROM articles WHERE url LIKE $p0)",
            &[&urls],
            |r| r.get::<_, i64>(0),
        )?;
        self.exec("DELETE FROM facts WHERE source IN (SELECT id FROM articles WHERE url LIKE $p0)", &[&urls])?;
        for party in parties {
            if !self.read("SELECT 1 FROM facts WHERE subject=$p0 OR object=$p0 LIMIT 1", &[&party], |_| Ok(1))?.is_empty() {
                continue;
            }
            self.exec("DELETE FROM aliases WHERE actor=$p0", &[&party])?;
            self.exec("DELETE FROM actors WHERE id=$p0", &[&party])?;
        }
        for table in [
            "passages WHERE article",
            "facts_read WHERE source",
            "mentions WHERE source",
            "mentions_read WHERE source",
            "misspellings WHERE source",
            "misspellings_read WHERE source",
            "source_info WHERE article",
            "snapshots WHERE article",
            "vectors WHERE source",
        ] {
            self.exec(&format!("DELETE FROM {table} IN (SELECT id FROM articles WHERE url LIKE $p0)"), &[&urls])?;
        }
        self.exec("DELETE FROM collection_items WHERE kind='source' AND ref IN (SELECT id FROM articles WHERE url LIKE $p0)", &[&urls])?;
        self.exec("DELETE FROM cases WHERE model=$p0", &[&model])?;
        self.exec("DELETE FROM exhibits WHERE source IN (SELECT id FROM articles WHERE url LIKE $p0)", &[&urls])?;
        self.exec("DELETE FROM articles WHERE url LIKE $p0", &[&urls])?;
        Ok(())
    }

    /// Saves a new draft for review after checking every claim against its evidence.
    pub fn save_draft(&self, draft: &Draft, model: &str, evidence: &[Article]) -> Result<i64> {
        if draft.title.trim().is_empty() || draft.summary.trim().is_empty() || draft.claims.is_empty() || draft.claims.len() > 12 {
            return Err(Error::InvalidData("The draft needs a headline, summary and one to twelve cited claims.".into()));
        }
        for c in &draft.claims {
            let a = evidence.iter().find(|x| x.id == c.source);
            let ok = match a {
                Some(a) => {
                    let quote = c.quote.trim();
                    !c.text.trim().is_empty()
                        && !quote.is_empty()
                        && text::len16(quote) >= 12
                        && text::contains_ignore_case(&format!("{} {}", a.title, a.body), quote)
                }
                None => false,
            };
            if !ok {
                return Err(Error::InvalidData("A claim needs an exact supporting quotation from a retrieved source.".into()));
            }
        }
        self.insert("INSERT INTO cases(draft,model) VALUES($p0,$p1)", &[&draft.to_json(), &model])
    }

    /// Saves the editor's notes and checklist while the case is under review.
    pub fn review(&self, id: i64, notes: &str, checks: i32) -> Result<()> {
        self.exec("UPDATE cases SET notes=$p1,checks=$p2 WHERE id=$p0 AND status='Review'", &[&id, &notes, &checks])?;
        Ok(())
    }

    fn raw(&self, id: i64) -> Result<String> {
        self.read("SELECT draft FROM cases WHERE id=$p0", &[&id], |r| r.get::<_, String>(0))?
            .into_iter()
            .next()
            .ok_or_else(|| Error::InvalidOperation("Sequence contains no elements".into()))
    }

    /// Edits the words of a case under review. Clears the checklist and every claim ruling.
    pub fn revise(&self, original: &CaseFile, title: &str, summary: &str, question: &str, claims: &[&str]) -> Result<()> {
        if title.trim().is_empty() || summary.trim().is_empty() || claims.len() != original.draft.claims.len() || claims.iter().any(|c| c.trim().is_empty()) {
            return Err(Error::Argument("Provide a headline, summary, and text for each claim.".into()));
        }
        let mut revised = original.draft.clone();
        revised.title = title.trim().into();
        revised.summary = summary.trim().into();
        revised.open_question = question.trim().into();
        for (c, t) in revised.claims.iter_mut().zip(claims) {
            c.text = t.trim().into();
        }
        let stored = self.cases()?.into_iter().find(|c| c.id == original.id);
        let stored_json = stored.map_or("null".to_string(), |c| c.draft.to_json());
        let changed = stored_json != original.draft.to_json() || {
            let raw = self.raw(original.id)?;
            self.exec(
                "UPDATE cases SET draft=$p1,checks=0,meta=json_set(meta,'$.States',json('[]')) WHERE id=$p0 AND status='Review' AND draft=$p2",
                &[&original.id, &revised.to_json(), &raw],
            )? != 1
        };
        if changed {
            return Err(Error::InvalidOperation("This case changed. Reopen it before editing.".into()));
        }
        Ok(())
    }

    /// Moves a case between `Review`, `Published` and `Shelved`.
    pub fn transition(&self, id: i64, status: &str) -> Result<()> {
        let changed = match status {
            "Published" => {
                let case = self.cases()?.into_iter().find(|c| c.id == id).ok_or_else(|| Error::InvalidOperation("Sequence contains no matching element".into()))?;
                if !case.legal_clear() {
                    return Err(Error::InvalidOperation("Clear every named individual before publishing.".into()));
                }
                self.exec("UPDATE cases SET status='Published' WHERE id=$p0 AND status='Review' AND checks=$p1", &[&id, &CHECKLIST_DONE])?
            }
            "Shelved" => self.exec("UPDATE cases SET status='Shelved' WHERE id=$p0 AND status='Review'", &[&id])?,
            "Review" => self.exec("UPDATE cases SET status='Review',checks=0 WHERE id=$p0 AND status IN ('Shelved','Published')", &[&id])?,
            _ => 0,
        };
        if changed != 1 {
            return Err(Error::InvalidOperation("Complete the review checklist before publishing, or reopen this file for review.".into()));
        }
        Ok(())
    }

    // ---- Runs -------------------------------------------------------------------------------------

    pub fn begin(&self, topic: &str, model: &str) -> Result<i64> {
        self.insert("INSERT INTO runs(topic,model,date) VALUES($p0,$p1,$p2)", &[&topic, &model, &crate::iso_now()])
    }

    pub fn log(&self, id: i64, line: &str) -> Result<()> {
        self.exec("UPDATE runs SET trace=trace || $p1 || char(10) WHERE id=$p0", &[&id, &line])?;
        Ok(())
    }

    pub fn finish(&self, id: i64, state: &str) -> Result<()> {
        self.exec("UPDATE runs SET state=$p1 WHERE id=$p0", &[&id, &state])?;
        Ok(())
    }

    /// The newest 100 runs.
    pub fn runs(&self) -> Result<Vec<Run>> {
        self.read("SELECT id,topic,model,state,trace,date FROM runs ORDER BY id DESC LIMIT 100", &[], |r| {
            Ok(Run {
                id: r.get(0)?,
                topic: r.get(1)?,
                model: r.get(2)?,
                state: r.get(3)?,
                trace: r.get(4)?,
                date: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
            })
        })
    }

    // ---- Exhibits -----------------------------------------------------------------------------------

    pub fn exhibits(&self) -> Result<Vec<Exhibit>> {
        let rows = self.read("SELECT * FROM exhibits ORDER BY id DESC", &[], |r| {
            Ok(Exhibit { id: r.get(0)?, source: r.get(1)?, file: r.get(2)?, description: r.get(3)?, model: r.get(4)? })
        })?;
        Ok(rows.into_iter().map(|mut e| {
            e.file = self.local_file(&e.file);
            e
        }).collect())
    }

    pub fn exhibit(&self, source: i64, file: &str, description: &str, model: &str) -> Result<()> {
        self.exec(
            "INSERT INTO exhibits(source,file,description,model) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(source,file) DO UPDATE SET description=excluded.description,model=excluded.model",
            &[&source, &file, &description, &model],
        )?;
        Ok(())
    }

    // ---- Subjects on the board ------------------------------------------------------------------

    pub fn figures(&self, case_id: i64) -> Result<Vec<Figure>> {
        let rows = self.read(
            "SELECT id,case_id,name,kind,role,file,credit,license,page,origin,confirmed FROM figures WHERE case_id=$p0 ORDER BY id",
            &[&case_id],
            |r| {
                Ok(Figure {
                    id: r.get(0)?,
                    case: r.get(1)?,
                    name: r.get(2)?,
                    kind: r.get(3)?,
                    role: r.get(4)?,
                    file: r.get(5)?,
                    credit: r.get(6)?,
                    license: r.get(7)?,
                    page: r.get(8)?,
                    origin: r.get(9)?,
                    confirmed: r.get(10)?,
                })
            },
        )?;
        Ok(rows.into_iter().map(|mut f| {
            f.file = self.local_file(&f.file);
            f
        }).collect())
    }

    /// Pins a subject to a case board. A repeated name keeps its role unless a new one is given.
    pub fn add_figure(&self, case_id: i64, name: &str, kind: &str, role: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Argument("Give the subject a name.".into()));
        }
        let kind = if is_kind(kind) { kind } else { "thing" };
        self.exec(
            "INSERT INTO figures(case_id,name,kind,role) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(case_id,name) DO UPDATE SET role=CASE WHEN excluded.role<>'' THEN excluded.role ELSE figures.role END",
            &[&case_id, &name, &kind, &role.trim()],
        )?;
        Ok(())
    }

    /// Pins a picture to a subject. A picture the editor chose counts as confirmed.
    pub fn set_picture(&self, case_id: i64, name: &str, file: &str, source: Option<&Picture>, confirmed: bool) -> Result<()> {
        let credit = source.map_or("", |p| p.credit.as_str());
        let license = source.map_or("", |p| p.license.as_str());
        let page = source.map_or("", |p| p.page.as_str());
        let origin = source.map_or(if file.is_empty() { "" } else { "Added by the editor" }, |p| p.origin.as_str());
        self.exec(
            "UPDATE figures SET file=$p2,credit=$p3,license=$p4,page=$p5,origin=$p6,confirmed=$p7 WHERE case_id=$p0 AND name=$p1",
            &[&case_id, &name, &file, &credit, &license, &page, &origin, &confirmed],
        )?;
        Ok(())
    }

    /// Holds automatic pictures picked under older, looser rules to the current ones. A picture
    /// the editor chose or confirmed is left alone. Returns how many were taken down.
    pub fn recheck_pictures(&self) -> Result<usize> {
        let rows = self.read(
            "SELECT f.case_id,f.name,f.kind,f.page,f.origin,f.license,c.draft,f.role FROM figures f JOIN cases c ON c.id=f.case_id WHERE f.confirmed=0 AND f.file<>''",
            &[],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            },
        )?;
        let mut stale = Vec::new();
        for (case, name, kind, page, origin, license, draft, role) in rows {
            let draft: Option<Draft> = serde_json::from_str(&draft)?;
            let last = page.split('/').next_back().unwrap_or("");
            let title = unescape_data_string(last).replace('_', " ");
            let picture = Picture::new("", "", &title, "", &license, &page, &origin);
            let context = match &draft {
                None => String::new(),
                Some(d) => format!("{} {} {}", d.title, d.summary, d.claims.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ")),
            } + " "
                + &role;
            if ranked(std::slice::from_ref(&picture), &kind, &name, &context).is_empty() {
                stale.push((case, name));
            }
        }
        for (case, name) in &stale {
            self.set_picture(*case, name, "", None, false)?;
        }
        Ok(stale.len())
    }

    pub fn confirm_figure(&self, case_id: i64, name: &str) -> Result<()> {
        self.exec("UPDATE figures SET confirmed=1 WHERE case_id=$p0 AND name=$p1", &[&case_id, &name])?;
        Ok(())
    }

    pub fn remove_figure(&self, case_id: i64, name: &str) -> Result<()> {
        self.exec("DELETE FROM figures WHERE case_id=$p0 AND name=$p1", &[&case_id, &name])?;
        Ok(())
    }

    // ---- Search by meaning ------------------------------------------------------------------------

    /// Plugs in the embedding engine (the models module's implementation of
    /// [`crate::semantic::Embedder`]). Returns false when one was already set.
    pub fn set_embedder(&self, engine: Box<dyn crate::semantic::Embedder>) -> bool {
        self.vectors.set(Vectors::new(engine)).is_ok()
    }

    /// The newsroom's search-by-meaning index (C# `Desk.Vectors`), once an embedder is set.
    pub fn vectors(&self) -> Option<&Vectors> {
        self.vectors.get()
    }

    // ---- Legacy vectors table ---------------------------------------------------------------------

    /// Legacy per-source vector cache (unused by the app; kept for schema parity).
    pub fn vector(&self, id: i64, model: &str, digest: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .read("SELECT data FROM vectors WHERE source=$p0 AND model=$p1 AND digest=$p2", &[&id, &model, &digest], |r| r.get::<_, Vec<u8>>(0))?
            .into_iter()
            .next())
    }

    pub fn put_vector(&self, id: i64, model: &str, digest: &str, data: &[u8]) -> Result<()> {
        self.exec("INSERT OR REPLACE INTO vectors VALUES($p0,$p1,$p2,$p3)", &[&id, &model, &digest, &data])?;
        Ok(())
    }
}

/// `Uri.UnescapeDataString`: decodes `%XX` sequences that form valid UTF-8; others stay as written.
pub fn unescape_data_string(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(b) = h {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    match String::from_utf8(out) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    }
}

// ---- Picture rules (Research.Ranked) ----------------------------------------------------------

/// Words that every country, person or record shares, which prove nothing about a match.
pub const GENERIC: &str = "united states america american human country national government state city county public people person organization company male female";

/// `Research.Ranked`: safe automatic picture choices, best first. Wikidata's or Wikipedia's
/// own image comes first. People and organizations get nothing else; other subjects may take
/// a collection picture whose title mentions something from the story besides the name. The
/// research module re-exports this.
pub fn ranked(candidates: &[Picture], kind: &str, subject: &str, context: &str) -> Vec<Picture> {
    let encyclopedic = |p: &Picture| p.origin.starts_with("Wikidata") || p.origin.starts_with("Wikipedia");
    let mut out: Vec<Picture> = candidates.iter().filter(|p| encyclopedic(p)).cloned().collect();
    if kind == "person" || kind == "organization" {
        return out;
    }
    let name = text::term_set(&text::bare(subject));
    let generic: std::collections::HashSet<&str> = GENERIC.split(' ').collect();
    let story: std::collections::HashSet<String> =
        text::term_set(context).into_iter().filter(|t| !name.contains(t) && !generic.contains(t.as_str())).collect();
    out.extend(
        candidates
            .iter()
            .filter(|p| {
                !encyclopedic(p)
                    && !text::contains_ignore_case(&p.license, "rights reserved")
                    && (kind == "thing" || kind == "event" || !p.origin.starts_with("Openverse"))
                    && text::terms(&p.title).iter().any(|t| !name.contains(t) && story.contains(t))
            })
            .cloned(),
    );
    out
}

/// `Research.Best`: the first of [`ranked`], or `None`.
pub fn best(candidates: &[Picture], kind: &str, subject: &str, context: &str) -> Option<Picture> {
    ranked(candidates, kind, subject, context).into_iter().next()
}

/// Whether a model path was written by a Mac: never a drive or network path; always a path under
/// /Users/ or /Volumes/ or with a /Library/ folder; and on a Mac, any other absolute path outside the
/// Linux places /home/, /mnt/ and /media/.
pub fn written_on_mac(path: &str, on_mac: bool) -> bool {
    let b = path.as_bytes();
    if b.len() >= 2 && (b[1] == b':' || path.starts_with("\\\\")) {
        return false;
    }
    if path.starts_with("/Users/") || path.starts_with("/Volumes/") || path.contains("/Library/") {
        return true;
    }
    on_mac && path.starts_with('/') && !path.starts_with("/home/") && !path.starts_with("/mnt/") && !path.starts_with("/media/")
}