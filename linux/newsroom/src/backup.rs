//! The whole newsroom in one file (Backup.cs, `shared/spec/data.md` section 12): the memory
//! database, pictures and media, and kept copies of cited pages. Models are left out. Restoring
//! happens at the next start, before anything opens the database, and keeps what was there.

use crate::desk::Desk;
use crate::dotnet_json::Json;
use crate::{Cancel, Error, Result};
use serde::Deserialize;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;

const PENDING: &str = "restore.pending";
const FOLDERS: [&str; 3] = ["media", "snapshots", "packs"];

/// What a backup holds (`backup.json`).
#[derive(Clone, Debug, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Contents {
    #[serde(rename = "Created")]
    pub created: String,
    #[serde(rename = "Machine")]
    pub machine: String,
    #[serde(rename = "Files")]
    pub files: i32,
    #[serde(rename = "Bytes")]
    pub bytes: i64,
    #[serde(rename = "Sources")]
    pub sources: i32,
    #[serde(rename = "Facts")]
    pub facts: i32,
    #[serde(rename = "Cases")]
    pub cases: i32,
}

impl Contents {
    /// `backup.json` as Windows writes it: indented, CRLF, no trailing newline.
    pub fn to_json(&self) -> String {
        Json::object()
            .with("Created", self.created.as_str())
            .with("Machine", self.machine.as_str())
            .with("Files", self.files)
            .with("Bytes", self.bytes)
            .with("Sources", self.sources)
            .with("Facts", self.facts)
            .with("Cases", self.cases)
            .to_indented()
    }
}

/// The name this OS writes into `Machine`.
pub const MACHINE: &str = "Linux";

/// The current local time as a zip entry time (.NET `CreateEntry` uses now).
pub(crate) fn zip_now() -> zip::DateTime {
    zip_time(std::time::SystemTime::now())
}

pub(crate) fn zip_time(t: std::time::SystemTime) -> zip::DateTime {
    use chrono::{Datelike, Timelike};
    let local: chrono::DateTime<chrono::Local> = t.into();
    zip::DateTime::from_date_and_time(
        local.year().clamp(1980, 2107) as u16,
        local.month() as u8,
        local.day() as u8,
        local.hour() as u8,
        local.minute() as u8,
        local.second() as u8,
    )
    .unwrap_or_default()
}

/// Every file under `dir`, recursively, in directory order (the order .NET's enumerator
/// gives: a folder's files as they are listed, its subfolders afterwards, breadth first).
pub(crate) fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut queue = std::collections::VecDeque::from([dir.to_path_buf()]);
    while let Some(d) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => queue.push_back(p),
                Ok(_) => out.push(p),
                Err(_) => {}
            }
        }
    }
    out
}

/// Makes a backup at `path` (`Backup.Create`). Reports `Copying the memory`, `Adding {folder}`
/// and `Finishing`.
pub fn create(desk: &Desk, path: &Path, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<Contents> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".partial");
    let temp = PathBuf::from(temp);
    let db = std::env::temp_dir().join(format!("rsn-backup-{}.sqlite3", crate::guid_n()));
    let result = (|| -> Result<Contents> {
        progress("Copying the memory");
        desk.copy_database(&db)?;
        let mut files = 0i32;
        let mut bytes = 0i64;
        let mut sums = String::new();
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&temp)?);
        let mut add = |zip: &mut zip::ZipWriter<std::fs::File>, file: &Path, name: &str| -> Result<()> {
            cancel.check()?;
            let meta = std::fs::metadata(file)?;
            let options = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .compression_level(Some(1))
                .large_file(meta.len() >= 0xFFFF_FFFF)
                .last_modified_time(zip_time(meta.modified()?));
            zip.start_file(name, options)?;
            // Plain in the backup even when the newsroom's files are encrypted.
            let data = desk.read_file(file)?;
            zip.write_all(&data)?;
            sums.push_str(&format!("{}  {}\r\n", crate::sha256_hex(&data), name));
            files += 1;
            bytes += data.len() as i64;
            Ok(())
        };
        add(&mut zip, &db, "desk.sqlite3")?;
        for folder in FOLDERS {
            let full = desk.root().join(folder);
            if !full.is_dir() {
                continue;
            }
            progress(&format!("Adding {folder}"));
            for f in files_under(&full) {
                let rel = f.strip_prefix(&full).unwrap_or(&f).to_string_lossy().replace('\\', "/");
                add(&mut zip, &f, &format!("{folder}/{rel}"))?;
            }
        }
        let about = Contents {
            created: crate::iso_now(),
            machine: MACHINE.into(),
            files,
            bytes,
            sources: desk.articles()?.len() as i32,
            facts: desk.holdings()?.facts,
            cases: desk.cases()?.len() as i32,
        };
        let now = zip_now();
        let meta = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(now);
        zip.start_file("checksums.sha256", meta)?;
        zip.write_all(sums.as_bytes())?;
        zip.start_file("backup.json", meta)?;
        zip.write_all(about.to_json().as_bytes())?;
        progress("Finishing");
        zip.finish()?;
        std::fs::rename(&temp, path)?;
        Ok(about)
    })();
    let _ = std::fs::remove_file(&db);
    if temp.exists() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<std::fs::File>> {
    Ok(zip::ZipArchive::new(std::fs::File::open(path)?)?)
}

fn entry_bytes(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Result<Option<Vec<u8>>> {
    let mut entry = match zip.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut data = Vec::new();
    entry.read_to_end(&mut data)?;
    Ok(Some(data))
}

/// Text as `StreamReader` reads it: a byte-order mark chooses the encoding, else UTF-8.
pub(crate) fn reader_text(bytes: &[u8]) -> String {
    crate::imports::decode_text(bytes)
}

/// Lines as `StreamReader.ReadLine` gives them (split at CRLF, CR or LF; no final empty line).
pub(crate) fn read_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(std::mem::take(&mut current));
            }
            '\n' => lines.push(std::mem::take(&mut current)),
            other => current.push(other),
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Reads what a backup holds and checks every file against its checksum (`Backup.Inspect`).
pub fn inspect(path: &Path) -> Result<Contents> {
    let mut zip = open_zip(path)?;
    let about = entry_bytes(&mut zip, "backup.json")?.ok_or_else(|| Error::InvalidData("This is not a Red String News backup.".into()))?;
    if zip.by_name("desk.sqlite3").is_err() {
        return Err(Error::InvalidData("This backup has no memory in it.".into()));
    }
    let contents: Option<Contents> = serde_json::from_str(&reader_text(&about))?;
    let contents = contents.ok_or_else(|| Error::InvalidData("The backup's description is unreadable.".into()))?;
    if let Some(sums) = entry_bytes(&mut zip, "checksums.sha256")? {
        for line in read_lines(&reader_text(&sums)) {
            let Some((hash, name)) = line.split_once("  ") else { continue };
            let data = entry_bytes(&mut zip, name)?.ok_or_else(|| Error::InvalidData(format!("The backup is missing {name}.")))?;
            if !crate::sha256_hex(&data).eq_ignore_ascii_case(hash) {
                return Err(Error::InvalidData(format!("{name} in the backup is damaged.")));
            }
        }
    }
    Ok(contents)
}

/// Sets a checked backup to be restored at the next start (`Backup.Stage`).
pub fn stage(root: &Path, path: &Path) -> Result<()> {
    inspect(path)?;
    let full = std::path::absolute(path)?;
    std::fs::write(root.join(PENDING), full.to_string_lossy().as_bytes())?;
    Ok(())
}

/// Whether a restore is waiting for the next start.
pub fn staged(root: &Path) -> bool {
    root.join(PENDING).exists()
}

/// Cancels a waiting restore.
pub fn unstage(root: &Path) -> Result<()> {
    match std::fs::remove_file(root.join(PENDING)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// `Path.GetFullPath(Path.Combine(root, name))` without touching the disk.
fn full_path(root: &Path, name: &str) -> PathBuf {
    let joined = if name.starts_with('/') { PathBuf::from(name) } else { root.join(name) };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Restores a staged backup (`Backup.ApplyPending`). Call before opening the desk. What was
/// there moves to a `before-restore-{yyyyMMdd-HHmmss}` folder rather than being deleted.
/// Returns that folder, or `""` when nothing was staged.
pub fn apply_pending(root: &Path) -> Result<String> {
    let marker = root.join(PENDING);
    if !marker.exists() {
        return Ok(String::new());
    }
    let path = reader_text(&std::fs::read(&marker)?).trim().to_string();
    // Restoring onto an encrypted newsroom encrypts what arrives; without the key nothing is
    // touched and the restore waits for the next start.
    let encrypted = crate::protection::encrypted(root);
    if encrypted && Path::new(&path).is_file() {
        crate::protection::key(root)
            .map_err(|reason| Error::Other(format!("The backup was not restored yet: the newsroom is encrypted and its key could not be read. {reason}")))?;
    }
    std::fs::remove_file(&marker)?;
    if !Path::new(&path).is_file() {
        return Ok(String::new());
    }
    let keep = root.join(format!("before-restore-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    std::fs::create_dir_all(&keep)?;
    for f in ["desk.sqlite3", "desk.sqlite3-wal", "desk.sqlite3-shm"] {
        if root.join(f).is_file() {
            std::fs::rename(root.join(f), keep.join(f))?;
        }
    }
    for d in FOLDERS {
        if root.join(d).is_dir() {
            std::fs::rename(root.join(d), keep.join(d))?;
        }
    }
    let root_full = full_path(&std::path::absolute(root)?, "");
    let prefix = format!("{}/", root_full.to_string_lossy().trim_end_matches('/'));
    let mut zip = open_zip(Path::new(&path))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name().to_string();
        if name.ends_with('/') || name == "backup.json" || name == "checksums.sha256" {
            continue;
        }
        let target = full_path(&root_full, &name);
        // Nothing may land outside the newsroom folder.
        if !crate::text::upper(&target.to_string_lossy()).starts_with(&crate::text::upper(&prefix)) {
            continue;
        }
        if name != "desk.sqlite3" && !FOLDERS.iter().any(|d| name.starts_with(&format!("{d}/"))) {
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&target)?;
        std::io::copy(&mut entry, &mut out)?;
    }
    drop(zip);
    if encrypted {
        crate::protection::encrypt_restored(root)
            .map_err(|reason| Error::Other(format!("The backup was restored, but its files could not be encrypted: {reason}")))?;
    }
    Ok(keep.to_string_lossy().into_owned())
}
