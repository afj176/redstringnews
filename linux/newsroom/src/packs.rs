//! Domain packs (Packs.cs, `shared/spec/packs.md`): folders of data that teach the app a field,
//! its schemes as patterns, its red flags as breaker rules, its institutions as domains and its
//! questions as lenses. A pack is only ever read, never run, so sharing one is safe. Some come
//! with the app (`shared/packs`); an editor can import more and export the newsroom's own named
//! patterns as one.

use crate::breakers::{self, Breaker};
use crate::desk::Desk;
use crate::lenses::{self, Domain, Lens};
use crate::patterns::{self, Set};
use crate::text::re;
use crate::{Error, Result};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct Pack {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub about: String,
    pub sources: Vec<String>,
    pub sets: Vec<Set>,
    pub breakers: Vec<Breaker>,
    pub domains: Vec<Domain>,
    pub lenses: Vec<Lens>,
    /// The files of the pack that were read, by path inside the pack (`/` between folders).
    pub files: BTreeMap<String, Vec<u8>>,
}

fn slug_ok(s: &str) -> bool {
    re!(r"^[a-z0-9]+(-[a-z0-9]+)*$").is_match(s)
}

fn file_name_ok(s: &str) -> bool {
    re!(r"^[a-z0-9]+(-[a-z0-9]+)*\.json$").is_match(s)
}

fn fixture_name_ok(s: &str) -> bool {
    re!(r"^[a-z0-9]+([.-][a-z0-9]+)*\.json$").is_match(s)
}

/// Words a pack id may not be: `named`, and the first part of every id of the app's own
/// patterns, breakers, lenses and domains.
pub fn reserved() -> Result<&'static HashSet<String>> {
    static RESERVED: OnceLock<std::result::Result<HashSet<String>, String>> = OnceLock::new();
    RESERVED
        .get_or_init(|| {
            let make = || -> Result<HashSet<String>> {
                let mut reserved: HashSet<String> = HashSet::from(["named".to_string()]);
                let ids = patterns::sets()?
                    .iter()
                    .flat_map(|s| s.patterns.iter().map(|p| p.id.as_str()))
                    .chain(breakers::all()?.iter().map(|b| b.id.as_str()))
                    .chain(lenses::all()?.iter().map(|l| l.id.as_str()))
                    .chain(lenses::domains()?.iter().map(|d| d.id.as_str()));
                for id in ids {
                    reserved.insert(id.split('.').next().unwrap_or("").to_string());
                }
                Ok(reserved)
            };
            make().map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| Error::InvalidData(e.clone()))
}

/// The packs that come with the app, in `shared/packs/index.json` order, read once.
pub fn builtin() -> Result<&'static [Pack]> {
    static BUILTIN: OnceLock<std::result::Result<Vec<Pack>, String>> = OnceLock::new();
    BUILTIN
        .get_or_init(|| {
            let make = || -> Result<Vec<Pack>> {
                let index: Value = serde_json::from_str(&crate::shared::text("packs/index.json")?)?;
                let ids = index.get("packs").and_then(Value::as_array).ok_or_else(|| Error::InvalidData("packs/index.json has no packs".into()))?;
                ids.iter()
                    .map(|p| {
                        let p = p.as_str().unwrap_or("");
                        read(|name| crate::shared::file(&format!("packs/{p}/{name}")).ok())
                    })
                    .collect()
            };
            make().map_err(|e| e.to_string())
        })
        .as_deref()
        .map_err(|e| Error::InvalidData(e.clone()))
}

fn json(bytes: &[u8], name: &str) -> Result<Value> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    serde_json::from_slice(bytes).map_err(|e| Error::InvalidData(format!("{name} is not JSON: {e}")))
}

fn text_of(n: &Value, key: &str) -> Result<String> {
    let s = n.get(key).and_then(Value::as_str).map(str::trim).unwrap_or("");
    if s.is_empty() { Err(Error::InvalidData(format!("The pack has no {key}"))) } else { Ok(s.to_string()) }
}

fn names(n: &Value, key: &str) -> Result<Vec<String>> {
    match n.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(str::to_string).ok_or_else(|| Error::InvalidData(format!("{key} must list file names")))).collect(),
        Some(_) => Err(Error::InvalidData(format!("{key} must list file names"))),
    }
}

/// Reads and checks a pack (packs.md 3). `file` gives a file of the pack by its path inside the
/// pack (`pack.json`, `fixtures/patterns/x.json`), or `None` when there is none. Only the files
/// the pack names are read. A pack that breaks a rule is refused whole ([`Error::InvalidData`]).
pub fn read(file: impl Fn(&str) -> Option<Vec<u8>>) -> Result<Pack> {
    read_checked(file).map_err(|e| match e {
        Error::InvalidData(m) => Error::InvalidData(m),
        other => Error::InvalidData(format!("The pack could not be read: {other}")),
    })
}

fn read_checked(file: impl Fn(&str) -> Option<Vec<u8>>) -> Result<Pack> {
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut take = |name: &str| -> Option<Vec<u8>> {
        let bytes = file(name)?;
        files.insert(name.to_string(), bytes.clone());
        Some(bytes)
    };
    let manifest = json(&take("pack.json").ok_or_else(|| Error::InvalidData("There is no pack.json".into()))?, "pack.json")?;
    if !manifest.is_object() {
        return Err(Error::InvalidData("pack.json is not an object".into()));
    }
    let id = text_of(&manifest, "id")?;
    if !slug_ok(&id) {
        return Err(Error::InvalidData(format!("The pack id must be lower-case letters and digits joined by hyphens: {id}")));
    }
    if reserved()?.contains(&id) {
        return Err(Error::InvalidData(format!("The pack id is taken by the app's own library: {id}")));
    }
    let prefix = format!("{id}.");
    let sources: Vec<String> = names(&manifest, "sources")?.iter().map(|s| s.trim().to_string()).collect();
    if sources.is_empty() || sources.iter().any(String::is_empty) {
        return Err(Error::InvalidData("The pack must name its sources".into()));
    }
    let mut sets = Vec::new();
    let mut ids: HashSet<String> = HashSet::new();
    for name in names(&manifest, "patterns")? {
        if !file_name_ok(&name) {
            return Err(Error::InvalidData(format!("A pattern file must be a plain .json name: {name}")));
        }
        let bytes = take(&name).ok_or_else(|| Error::InvalidData(format!("Missing {name}")))?;
        let set = patterns::read_set(&json(&bytes, &name)?)?;
        for p in &set.patterns {
            if !p.id.starts_with(&prefix) || !p.name.starts_with(&prefix) || !ids.insert(p.id.clone()) {
                return Err(Error::InvalidData(format!("Pattern {} must be named {prefix}… and listed once", p.id)));
            }
            if !p.fixture.is_empty() {
                let ok = p.fixture.strip_prefix("patterns/").is_some_and(fixture_name_ok) && take(&format!("fixtures/{}", p.fixture)).is_some();
                if !ok {
                    return Err(Error::InvalidData(format!("Missing fixture {}", p.fixture)));
                }
            }
        }
        sets.push(set);
    }
    let mut breakers_ = Vec::new();
    for name in names(&manifest, "breakers")? {
        if !file_name_ok(&name) {
            return Err(Error::InvalidData(format!("A breaker file must be a plain .json name: {name}")));
        }
        let bytes = take(&name).ok_or_else(|| Error::InvalidData(format!("Missing {name}")))?;
        for b in breakers::read(&json(&bytes, &name)?, true)? {
            if !b.id.starts_with(&prefix) || !ids.insert(b.id.clone()) {
                return Err(Error::InvalidData(format!("Breaker {} must be named {prefix}… and listed once", b.id)));
            }
            if fixture_name_ok(&format!("{}.json", b.id)) {
                take(&format!("fixtures/breakers/{}.json", b.id));
            }
            breakers_.push(b);
        }
    }
    let name = text_of(&manifest, "name")?;
    let version = text_of(&manifest, "version")?;
    let author = text_of(&manifest, "author")?;
    let about = text_of(&manifest, "about")?;
    let domains = lenses::read_domains(manifest.get("domains"), &prefix)?;
    let lenses_ = lenses::read_lenses(manifest.get("lenses"), &prefix)?;
    Ok(Pack { id, name, version, author, about, sources, sets, breakers: breakers_, domains, lenses: lenses_, files })
}

fn under(folder: &Path, name: &str) -> PathBuf {
    name.split('/').fold(folder.to_path_buf(), |p, part| p.join(part))
}

/// Reads a pack from a folder on disk.
pub fn read_folder(folder: &Path) -> Result<Pack> {
    read(|name| {
        let path = under(folder, name);
        if path.is_file() { std::fs::read(&path).ok() } else { None }
    })
}

/// Indented JSON, UTF-8 without a byte-order mark, ending with a newline.
fn write_json(path: &Path, value: &Value) -> Result<()> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    std::fs::write(path, text)?;
    Ok(())
}

/// Writes a pack of one pattern file to a folder and reads it back (packs.md 7).
pub(crate) fn write_pack(folder: &Path, id: &str, name: &str, author: &str, about: &str, sources: &[String], patterns: Vec<Value>, kind: &str) -> Result<Pack> {
    let any = !patterns.is_empty();
    let manifest = serde_json::json!({
        "id": id,
        "name": name,
        "version": "1",
        "author": author,
        "about": about,
        "sources": sources,
        "patterns": if any { vec!["patterns.json"] } else { Vec::new() },
    });
    std::fs::create_dir_all(folder)?;
    write_json(&folder.join("pack.json"), &manifest)?;
    if any {
        write_json(&folder.join("patterns.json"), &serde_json::json!({ "kind": kind, "limit": 10, "order": "score", "patterns": patterns }))?;
    }
    read_folder(folder)
}

impl Desk {
    fn packs_folder(&self) -> PathBuf {
        self.root().join("packs")
    }

    /// The packs the newsroom imported, by id. A pack whose folder no longer reads is left out.
    pub fn imported_packs(&self) -> Result<Vec<Pack>> {
        let mut packs = Vec::new();
        for id in self.read("SELECT id FROM packs ORDER BY id", &[], |r| r.get::<_, String>(0))? {
            if let Ok(p) = read_folder(&self.packs_folder().join(&id)) {
                packs.push(p);
            }
        }
        Ok(packs)
    }

    /// Every pack a case is searched with: those that come with the app, then the imported ones.
    pub fn all_packs(&self) -> Result<Vec<Cow<'static, Pack>>> {
        let mut packs: Vec<Cow<'static, Pack>> = builtin()?.iter().map(Cow::Borrowed).collect();
        packs.extend(self.imported_packs()?.into_iter().map(Cow::Owned));
        Ok(packs)
    }

    /// Checks a pack folder and copies the files it names into the memory folder, replacing an
    /// earlier version of the same pack (packs.md 6). Refused ([`Error::InvalidData`]) when the
    /// pack breaks a rule or has the id of a pack that comes with the app.
    pub fn import_pack(&self, folder: &Path) -> Result<Pack> {
        let pack = read_folder(folder)?;
        if builtin()?.iter().any(|b| b.id == pack.id) {
            return Err(Error::InvalidData(format!("A pack with this id comes with the app: {}", pack.id)));
        }
        let target = self.packs_folder().join(&pack.id);
        let temp = self.packs_folder().join(format!("{}.partial", pack.id));
        if temp.is_dir() {
            std::fs::remove_dir_all(&temp)?;
        }
        for (name, bytes) in &pack.files {
            let path = under(&temp, name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, bytes)?;
        }
        if target.is_dir() {
            std::fs::remove_dir_all(&target)?;
        }
        std::fs::rename(&temp, &target)?;
        let sources = Value::Array(pack.sources.iter().map(|s| Value::String(s.clone())).collect()).to_string();
        self.exec(
            "INSERT INTO packs(id,name,version,author,about,sources) VALUES($p0,$p1,$p2,$p3,$p4,$p5) ON CONFLICT(id) DO UPDATE SET name=excluded.name,version=excluded.version,author=excluded.author,about=excluded.about,sources=excluded.sources,imported=CURRENT_TIMESTAMP",
            &[&pack.id, &pack.name, &pack.version, &pack.author, &pack.about, &sources],
        )?;
        Ok(pack)
    }

    /// Forgets an imported pack and deletes its copy.
    pub fn remove_pack(&self, id: &str) -> Result<()> {
        self.exec("DELETE FROM packs WHERE id=$p0", &[&id])?;
        let folder = self.packs_folder().join(id);
        if !id.is_empty() && !id.contains(['.', '/', '\\']) && folder.is_dir() {
            std::fs::remove_dir_all(&folder)?;
        }
        Ok(())
    }

    /// Writes the newsroom's named patterns (generate.md 3) to a folder as a pack another
    /// newsroom can import (packs.md 7), and returns it as read back.
    pub fn export_pack(&self, folder: &Path, id: &str, name: &str, author: &str, about: &str) -> Result<Pack> {
        let mut patterns_ = Vec::new();
        for p in self.named_patterns()? {
            let mut copy = p.clone();
            let own = p.get("id").and_then(Value::as_str).unwrap_or("");
            let rest = own.get("named.".len()..).unwrap_or("");
            if let Some(o) = copy.as_object_mut() {
                o.insert("id".into(), Value::String(format!("{id}.{rest}")));
                o.insert("name".into(), Value::String(format!("{id}.{rest}")));
                o.shift_remove("fixture");
            }
            patterns_.push(copy);
        }
        write_pack(folder, id, name, author, about, &[format!("Patterns named by the editors of {author}")], patterns_, "chain")
    }

    /// Asks the lenses' questions about a case's parties (packs.md 5.3) and adds them as
    /// follow-ups with no link. Parties named only in confidential sources are not asked about.
    /// Returns how many follow-ups were added.
    pub fn ask_lenses(&self, case_id: i64) -> Result<usize> {
        let confidential = self.confidential()?;
        let usable = crate::connections::usable(self)?;
        let sources: HashSet<i64> = self.case_sources(case_id)?.into_iter().filter(|s| !confidential.contains(s)).collect();
        let mut context = crate::connections::context(usable, sources, &[], Default::default(), Default::default(), Some(self));
        context.fine = Box::new(breakers::cached_fine(move |id| self.fine(id).unwrap_or_default()));
        let packs = self.all_packs()?;
        let all_lenses: Vec<Lens> = lenses::all()?.iter().cloned().chain(packs.iter().flat_map(|p| p.lenses.iter().cloned())).collect();
        let all_domains: Vec<Domain> = lenses::domains()?.iter().cloned().chain(packs.iter().flat_map(|p| p.domains.iter().cloned())).collect();
        let questions = lenses::ask(&context, &all_lenses, &all_domains);
        let before = self.follow_ups(case_id)?.len();
        for q in &questions {
            self.add_follow_up(case_id, 0, &q.text, &q.tool, &q.argument)?;
        }
        Ok(self.follow_ups(case_id)?.len().saturating_sub(before))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_packs_read() {
        let packs = builtin().unwrap();
        assert_eq!(packs.iter().take(3).map(|p| p.id.as_str()).collect::<Vec<_>>(), ["shells", "public-contracts", "campaign-money"]);
        for p in packs {
            assert!(p.breakers.iter().all(|b| b.rule.is_some()));
            assert!(p.breakers.iter().all(|b| p.files.contains_key(&format!("fixtures/breakers/{}.json", b.id))));
        }
        assert!(reserved().unwrap().contains("named"));
        assert!(!reserved().unwrap().contains("shells"));
    }

    #[test]
    fn names_are_checked() {
        assert!(slug_ok("port-desk") && !slug_ok("port--desk") && !slug_ok("Port"));
        assert!(file_name_ok("patterns.json") && !file_name_ok("../patterns.json") && !file_name_ok("a/b.json"));
        assert!(fixture_name_ok("shells.has-staff.json") && !fixture_name_ok("..json"));
    }
}
