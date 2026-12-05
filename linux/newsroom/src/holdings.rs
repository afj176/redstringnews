//! What the newsroom holds: source kinds, confidentiality and provenance, search across
//! everything, parties, editing facts, collections, watched searches and kept copies
//! (Holdings.cs, `shared/spec/data.md` section 6).

use crate::desk::{Article, CaseFile, Desk, is_kind};
use crate::memory::Fact;
use crate::text;
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};

/// One thing the newsroom holds, as a search or browse result.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// `source`, `passage`, `fact` or `party`.
    pub kind: String,
    /// The source, passage, fact or party id.
    pub id: i64,
    /// The source it comes from (0 for a party).
    pub source: i64,
    pub title: String,
    pub text: String,
    pub date: String,
    pub score: f64,
}

impl Hit {
    fn new(kind: &str, id: i64, source: i64, title: &str, text: &str, date: &str, score: f64) -> Hit {
        Hit { kind: kind.into(), id, source, title: title.into(), text: text.into(), date: date.into(), score }
    }
}

/// What to narrow a search to. Empty or zero means any. The default includes confidential sources.
#[derive(Clone, Debug, PartialEq)]
pub struct Narrow {
    pub kind: String,
    pub year: i32,
    pub case: i64,
    pub trusted: bool,
    pub confidential: bool,
}

impl Default for Narrow {
    fn default() -> Narrow {
        Narrow { kind: String::new(), year: 0, case: 0, trusted: false, confidential: true }
    }
}

/// A named collection of things kept together.
#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub count: i32,
    pub created: String,
}

/// Something kept in a collection: a source, passage, fact, party or link, with a note.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub id: i64,
    pub collection: i64,
    pub kind: String,
    pub reference: i64,
    pub note: String,
    pub position: i32,
}

/// A search the newsroom keeps running against what comes in.
#[derive(Clone, Debug, PartialEq)]
pub struct Watch {
    pub id: i64,
    pub query: String,
    pub seen: i64,
    pub created: String,
}

/// A dated copy of a source as it stood when it was cited.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub id: i64,
    pub article: i64,
    pub taken: String,
    pub sha256: String,
    /// Absolute path, already looked up under this data folder when it came from another computer.
    pub file: String,
    pub archive: String,
}

/// A party with how much is on file about it.
#[derive(Clone, Debug, PartialEq)]
pub struct PartyRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub facts: i32,
    pub sources: i32,
}

/// Where a source came from, which decides how it is shown and how far it may travel.
pub mod source_kinds {
    use crate::desk::Article;
    use crate::text::{self, re};

    pub const WIRE: &str = "wire";
    pub const WEB: &str = "web";
    pub const REFERENCE: &str = "reference";
    pub const RECORD: &str = "record";
    pub const DOCUMENT: &str = "document";
    pub const PAPER: &str = "paper";
    pub const FILE: &str = "file";

    /// Keys and labels, in order.
    pub const ALL: [(&str, &str); 7] = [
        (WIRE, "News and wire"),
        (WEB, "Web pages"),
        (REFERENCE, "Reference"),
        (RECORD, "Public records"),
        (DOCUMENT, "Documents"),
        (PAPER, "Research papers"),
        (FILE, "Your files"),
    ];

    /// The label of a kind; `Sources` for an unknown key.
    pub fn label(kind: &str) -> &'static str {
        ALL.iter().find(|k| k.0 == kind).map_or("Sources", |k| k.1)
    }

    const RECORDS: [&str; 19] = [
        "usaspending.gov", "fec.gov", "lda.gov", "lda.senate.gov", "sec.gov", "gleif.org", "icij.org/offshoreleaks", "offshoreleaks.icij.org", "treasury.gov",
        "ofac", "projects.propublica.org/nonprofits", "federalregister.gov", "regulations.gov", "govinfo.gov", "congress.gov", "courtlistener.com",
        "littlesis.org", "rdap", "opensanctions.org",
    ];
    const DOCUMENTS: [&str; 5] = ["documentcloud.org", "archive.org/details", "archive.org/stream", "loc.gov", "chroniclingamerica"];
    const PAPERS: [&str; 6] = ["openalex.org", "pubmed", "ncbi.nlm.nih.gov", "arxiv.org", "doi.org", "crossref.org"];
    const REFERENCES: [&str; 4] = ["wikipedia.org", "wikidata.org", "openstreetmap.org", "wikimedia.org"];

    /// Kind of a source, from where it lives.
    pub fn of(a: &Article) -> &'static str {
        if a.url.len() >= 5 && a.url[..5].eq_ignore_ascii_case("file:") {
            return FILE;
        }
        let url = text::lower(&a.url);
        let any = |list: &[&str]| list.iter().any(|x| url.contains(x));
        if any(&RECORDS) {
            return RECORD;
        }
        if any(&DOCUMENTS) {
            return DOCUMENT;
        }
        if any(&PAPERS) {
            return PAPER;
        }
        if any(&REFERENCES) {
            return REFERENCE;
        }
        if text::len16(&a.date) >= 4 && !url.contains("web.archive.org") && looks_like_news(&url) { WIRE } else { WEB }
    }

    fn looks_like_news(url: &str) -> bool {
        re!(r"/(news|world|politics|article|story|\d{4}/\d{2}/)").is_match(url)
            || url.contains("bbc.")
            || url.contains("theguardian.")
            || url.contains("propublica.org")
            || url.contains("icij.org")
    }

    /// The year a source was published, when its date says (1701–2199), else 0.
    pub fn year(date: &str) -> i32 {
        if text::len16(date) < 4 {
            return 0;
        }
        let head = text::left16(date, 4);
        // int.TryParse allows surrounding white space and a sign.
        match head.trim().parse::<i32>() {
            Ok(y) if y > 1700 && y < 2200 => y,
            _ => 0,
        }
    }
}

const COUNTS: &str = "SELECT a.id,a.name,a.kind,(SELECT count(*) FROM facts f WHERE (f.subject=a.id OR f.object=a.id) AND f.status<>'rejected') n,(SELECT count(DISTINCT source) FROM facts f WHERE (f.subject=a.id OR f.object=a.id) AND f.status<>'rejected') s FROM actors a";

const SECTION4: &str = "PRAGMA secure_delete=ON;
CREATE TABLE IF NOT EXISTS source_info(article INTEGER PRIMARY KEY,confidential INTEGER DEFAULT 0,origin TEXT DEFAULT '',sha256 TEXT DEFAULT '',added TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE INDEX IF NOT EXISTS source_info_sha ON source_info(sha256);
CREATE TABLE IF NOT EXISTS collections(id INTEGER PRIMARY KEY,name TEXT NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS collection_items(id INTEGER PRIMARY KEY,collection INTEGER NOT NULL,kind TEXT NOT NULL,ref INTEGER NOT NULL,note TEXT DEFAULT '',position INTEGER DEFAULT 0,UNIQUE(collection,kind,ref));
CREATE TABLE IF NOT EXISTS watches(id INTEGER PRIMARY KEY,query TEXT UNIQUE NOT NULL,seen INTEGER DEFAULT 0,created TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS snapshots(id INTEGER PRIMARY KEY,article INTEGER NOT NULL,taken TEXT NOT NULL,sha256 TEXT NOT NULL,file TEXT NOT NULL,archive TEXT DEFAULT '');
";

/// The limit `Desk.Search` uses when none is given.
pub const SEARCH_LIMIT: usize = 60;

impl Desk {
    pub(crate) fn open_holdings(&self) -> Result<()> {
        self.db.execute_batch(SECTION4)?;
        Ok(())
    }

    // ---- Sources -----------------------------------------------------------------------------------

    /// Sources a web investigation may see: everything but what is marked confidential.
    pub fn shareable(&self) -> Result<Vec<Article>> {
        let secret = self.confidential()?;
        Ok(self.articles()?.into_iter().filter(|a| !secret.contains(&a.id)).collect())
    }

    /// Ids of sources marked confidential.
    pub fn confidential(&self) -> Result<HashSet<i64>> {
        Ok(self.read("SELECT article FROM source_info WHERE confidential=1", &[], |r| r.get::<_, i64>(0))?.into_iter().collect())
    }

    pub fn is_confidential(&self, article: i64) -> Result<bool> {
        Ok(!self.read("SELECT 1 FROM source_info WHERE article=$p0 AND confidential=1", &[&article], |_| Ok(1))?.is_empty())
    }

    pub fn set_confidential(&self, article: i64, confidential: bool) -> Result<()> {
        let flag = confidential as i64;
        self.exec(
            "INSERT INTO source_info(article,confidential) VALUES($p0,$p1) ON CONFLICT(article) DO UPDATE SET confidential=excluded.confidential",
            &[&article, &flag],
        )?;
        Ok(())
    }

    /// Records where an imported file came from and its fingerprint, to spot it if it comes in again.
    pub fn set_origin(&self, article: i64, origin: &str, sha256: &str, confidential: bool) -> Result<()> {
        let flag = confidential as i64;
        self.exec(
            "INSERT INTO source_info(article,confidential,origin,sha256) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(article) DO UPDATE SET confidential=excluded.confidential,origin=excluded.origin,sha256=excluded.sha256",
            &[&article, &flag, &origin, &sha256],
        )?;
        Ok(())
    }

    /// Stores a file from this computer as a source. Its address is the file's own `file:` URI.
    pub fn keep_file(&self, title: &str, path: &std::path::Path, body: &str, date: &str) -> Result<Article> {
        let uri = Desk::file_url(path)?;
        let changed = self.exec(
            "INSERT INTO articles(title,url,body,date) VALUES($p0,$p1,$p2,$p3) ON CONFLICT(url) DO UPDATE SET title=excluded.title,body=excluded.body,date=excluded.date WHERE excluded.body<>articles.body",
            &[&title, &uri, &body, &date],
        )? > 0;
        let kept = self.read("SELECT * FROM articles WHERE url=$p0", &[&uri], Article::from_row)?.remove(0);
        if changed {
            self.chunk(kept.id, &kept.title, &kept.body)?;
        }
        Ok(kept)
    }

    /// The source already holding a file with this SHA-256 (lower-case hex), or 0.
    pub fn source_with_fingerprint(&self, sha256: &str) -> Result<i64> {
        Ok(self.read("SELECT article FROM source_info WHERE sha256=$p0", &[&sha256], |r| r.get::<_, i64>(0))?.into_iter().next().unwrap_or(0))
    }

    /// Where an imported source came from (absolute path), or "".
    pub fn origin_of(&self, article: i64) -> Result<String> {
        Ok(self.read("SELECT origin FROM source_info WHERE article=$p0", &[&article], |r| r.get::<_, String>(0))?.into_iter().next().unwrap_or_default())
    }

    /// Which cases use each source.
    pub fn cases_by_source(&self) -> Result<HashMap<i64, Vec<i64>>> {
        let mut map: HashMap<i64, Vec<i64>> = HashMap::new();
        for c in self.cases()? {
            for s in self.case_sources(c.id)? {
                map.entry(s).or_default().push(c.id);
            }
        }
        Ok(map)
    }

    /// Removes a source and everything drawn from it. Cases that cite it keep their quotes.
    /// Vector rows and files on disk are left (as on Windows).
    pub fn forget(&self, article: i64) -> Result<()> {
        self.batch(|| {
            for table in [
                "passages WHERE article",
                "facts WHERE source",
                "facts_read WHERE source",
                "case_sources WHERE source",
                "source_info WHERE article",
                "snapshots WHERE article",
                "exhibits WHERE source",
                "vectors WHERE source",
            ] {
                self.exec(&format!("DELETE FROM {table}=$p0"), &[&article])?;
            }
            self.exec("DELETE FROM collection_items WHERE kind='source' AND ref=$p0", &[&article])?;
            self.exec("DELETE FROM articles WHERE id=$p0", &[&article])?;
            Ok(())
        })
    }

    // ---- Search and browse -------------------------------------------------------------------------

    /// Searches everything held, by words and by meaning (`data.md` 6.3). With no query, lists
    /// what is held, newest first. Modes: `everything`, `sources`, `passages`, `facts`,
    /// `parties`. The C# default limit is 60.
    pub fn search(&self, query: &str, vector: Option<&[f32]>, mode: &str, narrow: &Narrow, limit: usize) -> Result<Vec<Hit>> {
        let query = query.trim();
        let list = self.articles()?;
        let index: HashMap<i64, usize> = list.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
        let secret = self.confidential()?;
        let by_case: Option<HashSet<i64>> = if narrow.case > 0 { Some(self.case_sources(narrow.case)?.into_iter().collect()) } else { None };
        let allowed = |source: i64| -> bool {
            let Some(&i) = index.get(&source) else { return false };
            if !narrow.confidential && secret.contains(&source) {
                return false;
            }
            if !narrow.kind.is_empty() && source_kinds::of(&list[i]) != narrow.kind {
                return false;
            }
            if let Some(c) = &by_case {
                if !c.contains(&source) {
                    return false;
                }
            }
            true
        };
        let in_year = |date: &str| narrow.year == 0 || source_kinds::year(date) == narrow.year;
        let mut hits = Vec::new();

        if mode == "everything" || mode == "parties" {
            for p in self.parties(query, if mode == "parties" { limit as i64 } else { 4 })? {
                let text = format!(
                    "{} fact{} from {} source{}",
                    p.facts,
                    if p.facts == 1 { "" } else { "s" },
                    p.sources,
                    if p.sources == 1 { "" } else { "s" }
                );
                hits.push(Hit::new("party", p.id, 0, &p.name, &text, "", 1000.0 + p.facts as f64));
            }
        }

        if mode == "everything" || mode == "sources" || mode == "passages" {
            if query.is_empty() {
                for a in list.iter().filter(|a| allowed(a.id) && in_year(&a.date)).take(limit) {
                    hits.push(Hit::new("source", a.id, a.id, &a.title, &text::lead(&a.body), &a.date, 0.0));
                }
            } else {
                let found: Vec<_> =
                    self.find(query, vector, 240)?.into_iter().filter(|(p, _)| allowed(p.article) && in_year(&list[index[&p.article]].date)).collect();
                if mode == "passages" {
                    for (p, score) in found.iter().take(limit) {
                        let a = &list[index[&p.article]];
                        hits.push(Hit::new("passage", p.id, p.article, &a.title, &p.text, &a.date, *score));
                    }
                } else {
                    let mut groups: Vec<(i64, String, f64)> = Vec::new();
                    let mut at: HashMap<i64, usize> = HashMap::new();
                    for (p, score) in &found {
                        match at.get(&p.article) {
                            Some(&i) => groups[i].2 += score,
                            None => {
                                at.insert(p.article, groups.len());
                                groups.push((p.article, p.text.clone(), *score));
                            }
                        }
                    }
                    for (id, best, sum) in groups.into_iter().take(limit) {
                        let a = &list[index[&id]];
                        hits.push(Hit::new("source", a.id, a.id, &a.title, &best, &a.date, sum));
                    }
                }
            }
        }

        if mode == "facts" || (mode == "everything" && !query.is_empty()) {
            let facts = self.find_facts(query, vector, if mode == "facts" { limit * 2 } else { 12 })?;
            let take = if mode == "facts" { limit } else { 8 };
            for f in facts
                .iter()
                .filter(|f| allowed(f.source) && (narrow.year == 0 || source_kinds::year(&f.date) == narrow.year))
                .filter(|f| !narrow.trusted || f.status == "accepted" || f.status == "record")
                .take(take)
            {
                hits.push(Hit::new("fact", f.id, f.source, &f.sentence(), &f.quote, &f.date, 0.0));
            }
        }
        Ok(hits)
    }

    /// Facts whose parties or quotation match the words, then those nearest in meaning.
    pub fn find_facts(&self, query: &str, vector: Option<&[f32]>, limit: usize) -> Result<Vec<Fact>> {
        let base = "SELECT f.id,f.subject,s.name,s.kind,f.relation,f.object,ifnull(o.name,''),ifnull(o.kind,''),f.value,f.date,f.source,f.quote,f.status,f.origin FROM facts f JOIN actors s ON s.id=f.subject LEFT JOIN actors o ON o.id=f.object";
        if query.is_empty() {
            let n = limit as i64;
            return self.read_facts(&format!("{base} WHERE f.status<>'rejected' ORDER BY f.id DESC LIMIT $p0"), &[&n]);
        }
        let terms: Vec<String> = text::terms(query).into_iter().take(6).collect();
        let mut found = Vec::new();
        if !terms.is_empty() {
            let clauses: Vec<String> = (0..terms.len())
                .map(|i| format!("(lower(f.quote) LIKE $p{i} OR lower(s.name) LIKE $p{i} OR lower(ifnull(o.name,'')) LIKE $p{i} OR lower(f.value) LIKE $p{i})"))
                .collect();
            let patterns: Vec<String> = terms.iter().map(|t| format!("%{t}%")).collect();
            let values: Vec<&dyn rusqlite::types::ToSql> = patterns.iter().map(|p| p as &dyn rusqlite::types::ToSql).collect();
            found = self.read_facts(&format!("{base} WHERE f.status<>'rejected' AND {} ORDER BY f.date DESC LIMIT {limit}", clauses.join(" AND ")), &values)?;
        }
        if let Some(v) = vector {
            if self.vec && found.len() < limit {
                let near: Vec<i64> = self.nearest(true, v, limit as i64)?.into_iter().filter(|n| n.1 < 0.45).map(|n| n.0).collect();
                let seen: HashSet<i64> = found.iter().map(|f| f.id).collect();
                let fresh: Vec<i64> = near.into_iter().filter(|id| !seen.contains(id)).collect();
                found.extend(self.facts_by_ids(&fresh)?.into_iter().filter(|f| f.status != "rejected"));
            }
        }
        found.truncate(limit);
        Ok(found)
    }

    /// Parties whose names match, most documented first; all of them with no query. Only
    /// parties with at least one fact.
    pub fn parties(&self, query: &str, limit: i64) -> Result<Vec<PartyRow>> {
        let key = Desk::name_key(query);
        let map = |r: &rusqlite::Row| Ok(PartyRow { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, facts: r.get(3)?, sources: r.get(4)? });
        let rows = if text::len16(&key) < 2 {
            self.read(&format!("{COUNTS} ORDER BY n DESC LIMIT $p0"), &[&limit], map)?
        } else {
            let pattern = format!("%{key}%");
            self.read(
                &format!("{COUNTS} WHERE a.id IN (SELECT actor FROM aliases WHERE alias LIKE $p0) OR a.key LIKE $p0 ORDER BY n DESC LIMIT $p1"),
                &[&pattern, &limit],
                map,
            )?
        };
        Ok(rows.into_iter().filter(|r| r.facts > 0).collect())
    }

    /// A party with its counts; one with no facts has 0/0; `None` when it is not on file.
    pub fn party(&self, id: i64) -> Result<Option<PartyRow>> {
        if let Some(p) = self.parties("", i32::MAX as i64)?.into_iter().find(|p| p.id == id) {
            return Ok(Some(p));
        }
        Ok(self.actor_by_id(id)?.map(|a| PartyRow { id: a.id, name: a.name, kind: a.kind, facts: 0, sources: 0 }))
    }

    /// The names a party is on file under, as stored (lower case, without titles), longest first.
    pub fn aliases(&self, actor: i64) -> Result<Vec<String>> {
        self.read("SELECT alias FROM aliases WHERE actor=$p0 AND alias NOT LIKE '~%' ORDER BY length(alias) DESC", &[&actor], |r| r.get::<_, String>(0))
    }

    /// Takes a name back out of a party it was wrongly merged into. The name becomes a party of
    /// its own, and facts whose quotation uses that name and not the party's own name go with it.
    pub fn split(&self, actor: i64, alias: &str) -> Result<i64> {
        let party = self.actor_by_id(actor)?.ok_or_else(|| Error::InvalidOperation("That party is no longer on file.".into()))?;
        if Desk::name_key(&party.name) == alias {
            return Err(Error::InvalidOperation("That is the party's own name. Split off one of its other names.".into()));
        }
        let name = text::title_case(alias);
        let key = format!("{alias}#{}", &crate::guid_n()[..6]);
        self.batch(|| {
            let fresh = self.insert(
                "INSERT INTO actors(name,kind,key) VALUES($p0,$p1,$p2) ON CONFLICT(key) DO UPDATE SET name=excluded.name",
                &[&name, &party.kind, &key],
            )?;
            self.exec("UPDATE aliases SET actor=$p1 WHERE alias=$p0", &[&alias, &fresh])?;
            let person = party.kind == "person";
            for f in self.facts_about(actor)? {
                if !crate::facts::named(alias, &f.quote, person) || crate::facts::named(&party.name, &f.quote, person) {
                    continue;
                }
                if f.subject == actor {
                    self.exec("UPDATE OR IGNORE facts SET subject=$p1,embedded=0 WHERE id=$p0", &[&f.id, &fresh])?;
                } else {
                    self.exec("UPDATE OR IGNORE facts SET object=$p1,embedded=0 WHERE id=$p0", &[&f.id, &fresh])?;
                }
            }
            Ok(fresh)
        })
    }

    /// Joins two parties the newsroom has as separate, keeping the first's name.
    pub fn merge(&self, keep: i64, other: i64) -> Result<()> {
        if keep == other {
            return Ok(());
        }
        self.batch(|| self.merge_rows(keep, other))
    }

    // ---- Editing facts -----------------------------------------------------------------------------

    /// Corrects a fact. An editor's correction counts as checked.
    pub fn edit_fact(&self, id: i64, relation: &str, other: &str, other_kind: &str, date: &str) -> Result<()> {
        let fact = self.facts_by_ids(&[id])?.into_iter().next().ok_or_else(|| Error::InvalidOperation("That fact is no longer on file.".into()))?;
        let party = is_kind(other_kind);
        let obj = if party { self.resolve(other, other_kind, fact.source)? } else { 0 };
        if party && obj == 0 {
            return Err(Error::Argument("Name the other party.".into()));
        }
        let value = if party { String::new() } else { other.trim().to_string() };
        self.exec(
            "UPDATE OR REPLACE facts SET relation=$p1,object=$p2,value=$p3,date=$p4,status='accepted',origin=CASE WHEN origin='record' THEN 'record' ELSE 'editor' END,embedded=0 WHERE id=$p0",
            &[&id, &relation, &obj, &value, &crate::facts::day(date)],
        )?;
        Ok(())
    }

    /// Adds a fact an editor read in a source. The quotation must be in the source word for
    /// word (after straightening quotes and collapsing spaces). Returns the id, or 0 when the
    /// same fact is already on file.
    #[allow(clippy::too_many_arguments)]
    pub fn add_editor_fact(
        &self,
        subject: &str,
        subject_kind: &str,
        relation: &str,
        other: &str,
        other_kind: &str,
        date: &str,
        source: &Article,
        quote: &str,
    ) -> Result<i64> {
        fn plain(s: &str) -> String {
            let s = s.replace('’', "'").replace('‘', "'").replace('“', "\"").replace('”', "\"");
            text::trim_chars(text::squash(&s).as_str(), &['"']).to_string()
        }
        let wanted = plain(quote);
        let whole = plain(&format!("{} {}", source.title, source.body));
        let at = if text::len16(&wanted) >= 12 { text::find_ignore_case(&whole, &wanted) } else { None };
        let Some((b, e)) = at else {
            return Err(Error::Argument("That quotation is not in the source. Copy the sentence exactly as it appears.".into()));
        };
        let exact = whole[b..e].to_string();
        let s = self.resolve(subject, subject_kind, source.id)?;
        let party = is_kind(other_kind);
        let o = if party { self.resolve(other, other_kind, source.id)? } else { 0 };
        if s == 0 || (party && o == 0) || (!party && other.trim().is_empty()) {
            return Err(Error::Argument("Name both parties.".into()));
        }
        let id = self.add_fact(s, relation, o, if party { "" } else { other }, &crate::facts::day(date), source.id, &exact, "editor")?;
        if id > 0 {
            self.judge_fact(id, true)?;
        }
        Ok(id)
    }

    // ---- Resurfacing ---------------------------------------------------------------------------------

    /// Facts in sources no case uses yet that involve parties of an open case: material that
    /// came in for nothing in particular and now matters.
    pub fn resurfaced(&self, limit: usize) -> Result<Vec<(CaseFile, Fact)>> {
        let used = self.cases_by_source()?;
        let all = self.all_facts()?;
        let mut found: Vec<(CaseFile, Fact)> = Vec::new();
        for c in self.cases()?.into_iter().filter(|c| c.status == "Review") {
            let sources: HashSet<i64> = self.case_sources(c.id)?.into_iter().collect();
            let parties: HashSet<i64> =
                all.iter().filter(|f| sources.contains(&f.source)).flat_map(|f| [f.subject, f.object]).filter(|&id| id > 0).collect();
            let mut picked: Vec<&Fact> =
                all.iter().filter(|f| !used.contains_key(&f.source) && (parties.contains(&f.subject) || parties.contains(&f.object))).collect();
            picked.sort_by(|a, b| b.id.cmp(&a.id));
            for f in picked.into_iter().take(3) {
                found.push((c.clone(), f.clone()));
            }
        }
        found.sort_by(|a, b| b.1.id.cmp(&a.1.id));
        found.truncate(limit);
        Ok(found)
    }

    // ---- Collections -------------------------------------------------------------------------------

    pub fn collections(&self) -> Result<Vec<Collection>> {
        self.read(
            "SELECT c.id,c.name,(SELECT count(*) FROM collection_items i WHERE i.collection=c.id),c.created FROM collections c ORDER BY c.id",
            &[],
            |r| Ok(Collection { id: r.get(0)?, name: r.get(1)?, count: r.get(2)?, created: r.get(3)? }),
        )
    }

    pub fn add_collection(&self, name: &str) -> Result<i64> {
        let name = if name.trim().is_empty() { "Untitled collection" } else { name.trim() };
        self.insert("INSERT INTO collections(name) VALUES($p0)", &[&name])
    }

    pub fn rename_collection(&self, id: i64, name: &str) -> Result<()> {
        self.exec("UPDATE collections SET name=$p1 WHERE id=$p0", &[&id, &name.trim()])?;
        Ok(())
    }

    pub fn delete_collection(&self, id: i64) -> Result<()> {
        self.batch(|| {
            self.exec("DELETE FROM collection_items WHERE collection=$p0", &[&id])?;
            self.exec("DELETE FROM collections WHERE id=$p0", &[&id])?;
            Ok(())
        })
    }

    /// A collection's items in order.
    pub fn items(&self, collection: i64) -> Result<Vec<Kept>> {
        self.read("SELECT id,collection,kind,ref,note,position FROM collection_items WHERE collection=$p0 ORDER BY position,id", &[&collection], |r| {
            Ok(Kept { id: r.get(0)?, collection: r.get(1)?, kind: r.get(2)?, reference: r.get(3)?, note: r.get(4)?, position: r.get(5)? })
        })
    }

    /// Adds things (kind, id) to a collection, at the end. Returns how many were new to it.
    pub fn add_to_collection(&self, collection: i64, things: &[(&str, i64)]) -> Result<usize> {
        self.batch(|| {
            let mut next = self.read("SELECT ifnull(max(position),0)+1 FROM collection_items WHERE collection=$p0", &[&collection], |r| r.get::<_, i64>(0))?[0];
            let mut added = 0;
            for (kind, id) in things {
                added += self.exec(
                    "INSERT OR IGNORE INTO collection_items(collection,kind,ref,position) VALUES($p0,$p1,$p2,$p3)",
                    &[&collection, kind, id, &next],
                )?;
                next += 1;
            }
            Ok(added)
        })
    }

    pub fn note_item(&self, item: i64, note: &str) -> Result<()> {
        self.exec("UPDATE collection_items SET note=$p1 WHERE id=$p0", &[&item, &note.trim()])?;
        Ok(())
    }

    pub fn remove_item(&self, item: i64) -> Result<()> {
        self.exec("DELETE FROM collection_items WHERE id=$p0", &[&item])?;
        Ok(())
    }

    /// Moves an item up (negative) or down (positive) within its collection.
    pub fn move_item(&self, item: i64, by: i32) -> Result<()> {
        let col = self.read("SELECT collection FROM collection_items WHERE id=$p0", &[&item], |r| r.get::<_, i64>(0))?.into_iter().next().unwrap_or(0);
        let mut list = self.items(col)?;
        let Some(at) = list.iter().position(|i| i.id == item) else { return Ok(()) };
        let to = (at as i64 + by as i64).clamp(0, list.len() as i64 - 1) as usize;
        if to == at {
            return Ok(());
        }
        let moving = list.remove(at);
        list.insert(to, moving);
        self.batch(|| {
            for (i, k) in list.iter().enumerate() {
                let position = i as i64;
                self.exec("UPDATE collection_items SET position=$p1 WHERE id=$p0", &[&k.id, &position])?;
            }
            Ok(())
        })
    }

    // ---- Watched searches -------------------------------------------------------------------------

    pub fn watches(&self) -> Result<Vec<Watch>> {
        self.read("SELECT id,query,seen,created FROM watches ORDER BY id", &[], |r| {
            Ok(Watch { id: r.get(0)?, query: r.get(1)?, seen: r.get(2)?, created: r.get(3)? })
        })
    }

    pub fn add_watch(&self, query: &str) -> Result<()> {
        self.exec("INSERT OR IGNORE INTO watches(query,seen) VALUES($p0,(SELECT ifnull(max(id),0) FROM articles))", &[&query.trim()])?;
        Ok(())
    }

    pub fn drop_watch(&self, id: i64) -> Result<()> {
        self.exec("DELETE FROM watches WHERE id=$p0", &[&id])?;
        Ok(())
    }

    /// Marks everything held now as seen for a watched search.
    pub fn seen_watch(&self, id: i64) -> Result<()> {
        self.exec("UPDATE watches SET seen=(SELECT ifnull(max(id),0) FROM articles) WHERE id=$p0", &[&id])?;
        Ok(())
    }

    /// Sources that arrived after a watch was last looked at and match all its words.
    pub fn fresh(&self, w: &Watch) -> Result<i32> {
        let terms: Vec<String> = text::terms(&w.query).into_iter().take(8).collect();
        if terms.is_empty() {
            return Ok(0);
        }
        let m = terms.iter().map(|t| format!("\"{}\"", t.replace('"', ""))).collect::<Vec<_>>().join(" AND ");
        Ok(self.read(
            "SELECT count(DISTINCT p.article) FROM passage_text t JOIN passages p ON p.id=t.rowid WHERE passage_text MATCH $p0 AND p.article>$p1",
            &[&m, &w.seen],
            |r| r.get::<_, i32>(0),
        )?[0])
    }

    // ---- Kept copies -------------------------------------------------------------------------------

    pub fn add_snapshot(&self, article: i64, taken: &str, sha256: &str, file: &str, archive: &str) -> Result<()> {
        self.exec(
            "INSERT INTO snapshots(article,taken,sha256,file,archive) VALUES($p0,$p1,$p2,$p3,$p4)",
            &[&article, &taken, &sha256, &file, &archive],
        )?;
        Ok(())
    }

    /// A source's kept copies, newest first.
    pub fn snapshots(&self, article: i64) -> Result<Vec<Snapshot>> {
        let rows = self.read("SELECT id,article,taken,sha256,file,archive FROM snapshots WHERE article=$p0 ORDER BY taken DESC", &[&article], |r| {
            Ok(Snapshot { id: r.get(0)?, article: r.get(1)?, taken: r.get(2)?, sha256: r.get(3)?, file: r.get(4)?, archive: r.get(5)? })
        })?;
        Ok(rows
            .into_iter()
            .map(|mut s| {
                s.file = self.local_file(&s.file);
                s
            })
            .collect())
    }

    /// A consistent copy of the whole database, safe to take while the app runs.
    pub fn copy_database(&self, path: &std::path::Path) -> Result<()> {
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        // An encrypted memory is copied out plain, so backups read the same on every OS.
        if crate::protection::encrypted(self.root()) {
            return crate::protection::export_plain(&self.db, path);
        }
        let p = path.to_string_lossy().into_owned();
        self.exec("VACUUM INTO $p0", &[&p])?;
        Ok(())
    }
}
