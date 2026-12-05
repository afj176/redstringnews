//! File encryption for the newsroom's own data (Protection.cs, `shared/spec/data.md` section 16).
//!
//! Windows uses EFS. Linux has no per-account file encryption in the file system, so the
//! newsroom does it itself (`shared/spec/decisions.md`, "Linux"):
//!
//! * **The key** is 32 random bytes, made on the first encrypt and kept only in the user's login
//!   keyring through the Secret Service (GNOME Keyring, KWallet, KeePassXC…), with the attributes
//!   `application=redstringnews`, `purpose=newsroom-key`, `root=<data folder>`. It is never
//!   written to disk or to a log. The keyring is unlocked when the user signs in, so the files are
//!   readable only in this Linux account's session, even if the drive is taken out.
//! * **The memory** (`desk.sqlite3`, with its WAL) is a SQLCipher database keyed with the raw key.
//!   [`apply_pending`] migrates it with `sqlcipher_export` into a new file and swaps it in with a
//!   rename; turning encryption off does the reverse. [`encrypted`] is true when `desk.sqlite3`
//!   no longer starts with the plain SQLite header.
//! * **Files** in `media/`, `snapshots/`, every `before-restore-*` folder, and `*.json` / `*.txt`
//!   directly in the root are sealed one by one with AES-256-GCM: `RSNE1`, a 12-byte nonce, then
//!   the ciphertext and tag (the magic is the associated data). Every read and write of those
//!   files goes through [`read_file`] / [`write_file`] (or `Desk::read_file` / `Desk::write_file`),
//!   which seal new files while the memory is encrypted and open sealed files transparently.
//!   Plain files are always read as they are, so a half-finished change never loses anything.
//!
//! Markers, timing, covered paths, their order and the count are as on Windows. Backups and
//! exports stay plain, in exactly the format every OS reads; restoring onto an encrypted
//! newsroom encrypts again (`backup::apply_pending`).
//!
//! The SQLite `secure_delete=ON` pragma still overwrites deleted content inside the database.

use crate::{Error, Result};
use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const ENCRYPT: &str = "encrypt.pending";
const DECRYPT: &str = "decrypt.pending";
const FOLDERS: [&str; 2] = ["media", "snapshots"];

/// The first bytes of a sealed file.
pub const MAGIC: &[u8; 5] = b"RSNE1";
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

// ---- The key ------------------------------------------------------------------------------------

/// The newsroom key. Not `Debug` or `Display`, and wiped when dropped, so it cannot end up in a
/// log by accident.
#[derive(Clone)]
pub struct Key([u8; 32]);

impl Key {
    fn random() -> Key {
        Key(Aes256Gcm::generate_key(OsRng).into())
    }

    fn from_slice(bytes: &[u8]) -> Option<Key> {
        <[u8; 32]>::try_from(bytes).ok().map(Key)
    }

    /// SQLCipher's raw-key form, `x'…'` (64 hex digits): no key derivation.
    fn sql(&self) -> String {
        format!("x'{}'", crate::hex_lower(&self.0))
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new((&self.0).into())
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        for b in self.0.iter_mut() {
            // Volatile so the wipe is not optimised away.
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

/// Keys already read from the keyring in this process, by data folder.
static KEYS: Mutex<Vec<(String, Key)>> = Mutex::new(Vec::new());

/// The data folder as the keyring item names it: the absolute path, without a trailing `/`.
fn root_id(root: &Path) -> String {
    let full = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    let s = full.to_string_lossy().into_owned();
    if s.len() > 1 { s.trim_end_matches('/').to_string() } else { s }
}

fn cached(root: &Path) -> Option<Key> {
    let id = root_id(root);
    KEYS.lock().ok()?.iter().find(|(r, _)| *r == id).map(|(_, k)| k.clone())
}

fn remember(root: &Path, key: &Key) {
    let id = root_id(root);
    if let Ok(mut keys) = KEYS.lock() {
        keys.retain(|(r, _)| *r != id);
        keys.push((id, key.clone()));
    }
}

#[cfg(test)]
pub(crate) fn set_test_key(root: &Path, key: Option<[u8; 32]>) {
    match key {
        Some(k) => remember(root, &Key(k)),
        None => {
            let id = root_id(root);
            KEYS.lock().unwrap().retain(|(r, _)| *r != id);
        }
    }
}

/// A Secret Service error as a sentence for the editor.
fn keyring_error(e: secret_service::Error) -> String {
    use secret_service::Error as E;
    match e {
        E::Unavailable => "No Secret Service (login keyring) is running in this session.".into(),
        E::Locked => "The login keyring is locked.".into(),
        E::Prompt | E::PromptDisconnected => "The login keyring stayed locked (the unlock prompt was dismissed).".into(),
        E::NoResult => "The login keyring has no default collection.".into(),
        other => format!("The login keyring could not be reached ({other})."),
    }
}

/// Reads the newsroom key from the login keyring, or with `create` makes one and stores it in
/// the default collection when there is none yet.
fn keyring_key(root: &Path, create: bool) -> std::result::Result<Key, String> {
    use secret_service::EncryptionType;
    use secret_service::blocking::SecretService;
    let ss = SecretService::connect(EncryptionType::Dh).map_err(keyring_error)?;
    let id = root_id(root);
    let attributes = HashMap::from([("application", "redstringnews"), ("purpose", "newsroom-key"), ("root", id.as_str())]);
    let found = ss.search_items(attributes.clone()).map_err(keyring_error)?;
    if let Some(item) = found.unlocked.into_iter().chain(found.locked).next() {
        // Unlocking may show the system's keyring prompt.
        if item.is_locked().map_err(keyring_error)? {
            item.unlock().map_err(keyring_error)?;
        }
        let secret = item.get_secret().map_err(keyring_error)?;
        return Key::from_slice(&secret).ok_or_else(|| "The newsroom key in the login keyring is damaged.".to_string());
    }
    if !create {
        return Err("The login keyring has no key for this newsroom folder.".into());
    }
    let collection = ss.get_default_collection().map_err(keyring_error)?;
    if collection.is_locked().map_err(keyring_error)? {
        collection.unlock().map_err(keyring_error)?;
    }
    let key = Key::random();
    collection
        .create_item("Red String News newsroom key", attributes.clone(), &key.0, true, "application/octet-stream")
        .map_err(keyring_error)?;
    // Read it back: nothing is encrypted with a key the keyring did not keep.
    let stored = ss.search_items(attributes).map_err(keyring_error)?;
    let back = stored.unlocked.into_iter().next().ok_or_else(|| "The login keyring did not keep the new key.".to_string())?;
    if back.get_secret().map_err(keyring_error)? != key.0 {
        return Err("The login keyring did not keep the new key.".into());
    }
    Ok(key)
}

/// The key for this data folder: from this process's memory, else from the login keyring.
fn key_for(root: &Path, create: bool) -> std::result::Result<Key, String> {
    if let Some(k) = cached(root) {
        return Ok(k);
    }
    let k = keyring_key(root, create)?;
    remember(root, &k);
    Ok(k)
}

/// The newsroom key, read from the login keyring (never created here).
pub fn key(root: &Path) -> std::result::Result<Key, String> {
    key_for(root, false)
}

/// Whether this system can encrypt the newsroom's files: a Secret Service answers on the
/// session bus and has a default collection to keep the key in.
pub fn available() -> bool {
    use secret_service::EncryptionType;
    use secret_service::blocking::SecretService;
    SecretService::connect(EncryptionType::Dh).is_ok_and(|ss| ss.get_default_collection().is_ok())
}

// ---- State and markers ----------------------------------------------------------------------------

fn database_encrypted(db: &Path) -> bool {
    let Ok(mut f) = std::fs::File::open(db) else { return false };
    let mut head = [0u8; 16];
    match f.read_exact(&mut head) {
        Ok(()) => &head != SQLITE_HEADER,
        Err(_) => false,
    }
}

/// Whether the memory is encrypted by Red String News: `desk.sqlite3` exists and is a
/// SQLCipher database rather than a plain SQLite one.
pub fn encrypted(root: &Path) -> bool {
    database_encrypted(&root.join("desk.sqlite3"))
}

/// `encrypt`, `decrypt` or `""`: what was asked for the next start.
pub fn pending(root: &Path) -> String {
    if root.join(ENCRYPT).exists() {
        "encrypt".into()
    } else if root.join(DECRYPT).exists() {
        "decrypt".into()
    } else {
        String::new()
    }
}

fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Asks for encryption to be turned on or off at the next start.
pub fn request(root: &Path, on: bool) -> crate::Result<()> {
    remove(&root.join(if on { DECRYPT } else { ENCRYPT }))?;
    std::fs::write(root.join(if on { ENCRYPT } else { DECRYPT }), crate::iso_now())?;
    Ok(())
}

/// Withdraws a request.
pub fn cancel(root: &Path) -> crate::Result<()> {
    remove(&root.join(ENCRYPT))?;
    remove(&root.join(DECRYPT))?;
    Ok(())
}

// ---- Sealed files ---------------------------------------------------------------------------------

/// True when the bytes are a sealed file.
pub fn is_sealed(bytes: &[u8]) -> bool {
    bytes.len() >= MAGIC.len() + NONCE_LEN + TAG_LEN && bytes.starts_with(MAGIC)
}

fn seal(key: &Key, plain: &[u8]) -> Result<Vec<u8>> {
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let sealed = key
        .cipher()
        .encrypt(&nonce, Payload { msg: plain, aad: MAGIC })
        .map_err(|_| Error::Other("The file could not be encrypted.".into()))?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + sealed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

fn unseal(key: &Key, data: &[u8]) -> Result<Vec<u8>> {
    let bad = || Error::InvalidData("This file could not be decrypted with the newsroom's key.".into());
    if !is_sealed(data) {
        return Err(bad());
    }
    let nonce = Nonce::from_slice(&data[MAGIC.len()..MAGIC.len() + NONCE_LEN]);
    key.cipher().decrypt(nonce, Payload { msg: &data[MAGIC.len() + NONCE_LEN..], aad: MAGIC }).map_err(|_| bad())
}

fn key_error(reason: String) -> Error {
    Error::Other(format!("This file is encrypted and the newsroom's key is not available: {reason}"))
}

/// Writes `data` next to `path` and renames it into place, so a reader sees the old file or
/// the new one, never half of either. Keeps the old file's permissions and, with `keep_time`,
/// its modification time.
fn replace_file(path: &Path, data: &[u8], keep_time: bool) -> Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temp = path.with_file_name(format!(".{name}.{}.rsne-part", &crate::guid_n()[..8]));
    let old = std::fs::metadata(path).ok();
    let result = (|| -> Result<()> {
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(data)?;
        if let Some(meta) = &old {
            f.set_permissions(meta.permissions())?;
            if keep_time {
                if let Ok(t) = meta.modified() {
                    f.set_modified(t)?;
                }
            }
        }
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// Reads one of the newsroom's files: a sealed file is opened with the key, a plain file is
/// returned as it is.
pub fn read_file(root: &Path, path: &Path) -> Result<Vec<u8>> {
    let data = std::fs::read(path)?;
    if !is_sealed(&data) {
        return Ok(data);
    }
    let key = key(root).map_err(key_error)?;
    unseal(&key, &data)
}

/// Writes one of the newsroom's files (atomically): sealed while the memory is encrypted, plain
/// otherwise.
pub fn write_file(root: &Path, path: &Path, data: &[u8]) -> Result<()> {
    if encrypted(root) {
        let key = key(root).map_err(key_error)?;
        replace_file(path, &seal(&key, data)?, false)
    } else {
        replace_file(path, data, false)
    }
}

/// Where readable copies of sealed files are put for other apps to open: a private folder in
/// `$XDG_RUNTIME_DIR` (memory only on most systems), else in the temp folder.
fn open_copies() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(std::env::temp_dir)
        .join("redstringnews-open")
}

/// A path another app can open: the file itself when it is plain, otherwise a decrypted copy in
/// a private folder (mode 0700, file 0600) that [`clear_open_copies`] removes at the next start.
pub fn readable_copy(root: &Path, path: &Path) -> Result<PathBuf> {
    let mut head = [0u8; 5];
    let sealed = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == MAGIC;
    if !sealed {
        return Ok(path.to_path_buf());
    }
    let plain = read_file(root, path)?;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = open_copies().join(crate::guid_n());
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    let out = dir.join(path.file_name().unwrap_or_else(|| std::ffi::OsStr::new("file")));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&out)?;
    f.write_all(&plain)?;
    Ok(out)
}

/// Removes the readable copies left from the last run.
pub fn clear_open_copies() {
    let _ = std::fs::remove_dir_all(open_copies());
}

// ---- The memory -----------------------------------------------------------------------------------

/// Gives a freshly opened connection its key (`PRAGMA key` must come first) and checks that the
/// database opens with it.
pub(crate) fn unlock_database(db: &rusqlite::Connection, key: &Key) -> Result<()> {
    // PRAGMA takes no bound parameters; the statement text lives only in memory.
    db.execute_batch(&format!("PRAGMA key = \"{}\";", key.sql()))?;
    db.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
        .map(|_| ())
        .map_err(|_| Error::InvalidData("The newsroom's memory could not be opened with the key in the login keyring.".into()))
}

/// Copies a whole database into a new file with another key (`None` = plain) via
/// `sqlcipher_export`, then checks the copy.
fn export_database(src: &Path, src_key: Option<&Key>, dst: &Path, dst_key: Option<&Key>) -> Result<()> {
    crate::desk::register_vec();
    for p in [dst.to_path_buf(), PathBuf::from(format!("{}-wal", dst.display())), PathBuf::from(format!("{}-shm", dst.display()))] {
        remove(&p)?;
    }
    let tables = {
        if !src.is_file() {
            return Err(Error::Other(format!("{} is missing.", src.display())));
        }
        // Default flags: the attached target inherits them and must be creatable.
        let db = rusqlite::Connection::open(src)?;
        if let Some(k) = src_key {
            unlock_database(&db, k)?;
        }
        db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        let tables: i64 = db.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?;
        let target = dst_key.map(Key::sql).unwrap_or_default();
        db.execute("ATTACH DATABASE ?1 AS target KEY ?2", rusqlite::params![dst.to_string_lossy(), target])?;
        db.query_row("SELECT sqlcipher_export('target')", [], |_| Ok(()))?;
        db.execute("DETACH DATABASE target", [])?;
        tables
    };
    let copy = rusqlite::Connection::open_with_flags(dst, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    if let Some(k) = dst_key {
        unlock_database(&copy, k)?;
    }
    let check: String = copy.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    let copied: i64 = copy.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?;
    if check != "ok" || copied != tables {
        return Err(Error::Other("The converted memory did not check out; nothing was changed.".into()));
    }
    Ok(())
}

/// Converts the database at `db` in place: export to a new file, then rename it over the old
/// one. The old journal is folded in and removed first, so it can never be replayed against
/// the new file.
fn convert_database(db: &Path, from: Option<&Key>, to: Option<&Key>) -> Result<()> {
    let name = db.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let new = db.with_file_name(format!("{name}.rsne-new"));
    let result = (|| -> Result<()> {
        export_database(db, from, &new, to)?;
        let wal = db.with_file_name(format!("{name}-wal"));
        if std::fs::metadata(&wal).is_ok_and(|m| m.len() > 0) {
            return Err(Error::Other("The memory is still in use by another copy of Red String News.".into()));
        }
        remove(&wal)?;
        remove(&db.with_file_name(format!("{name}-shm")))?;
        if let Ok(meta) = std::fs::metadata(db) {
            std::fs::set_permissions(&new, meta.permissions())?;
        }
        std::fs::File::open(&new)?.sync_all()?;
        std::fs::rename(&new, db)?;
        if let Some(parent) = db.parent() {
            let _ = std::fs::File::open(parent).and_then(|d| d.sync_all());
        }
        Ok(())
    })();
    let _ = remove(&new);
    result
}

/// Makes a plain copy of the open (encrypted) memory at `path` for a backup.
pub(crate) fn export_plain(db: &rusqlite::Connection, path: &Path) -> Result<()> {
    db.execute("ATTACH DATABASE ?1 AS plain KEY ''", [path.to_string_lossy()])?;
    let result = db.query_row("SELECT sqlcipher_export('plain')", [], |_| Ok(()));
    db.execute("DETACH DATABASE plain", [])?;
    Ok(result?)
}

// ---- Applying a change ------------------------------------------------------------------------------

/// Seals (`on`) or opens one file in place. Files already in the wanted state are left alone.
fn convert_file(path: &Path, on: bool, key: &mut dyn FnMut() -> std::result::Result<Key, String>) -> std::result::Result<(), String> {
    let io = |e: std::io::Error| format!("{} ({e}).", path.display());
    let mut head = [0u8; 5];
    let sealed = std::fs::File::open(path).map_err(io)?.read_exact(&mut head).is_ok() && &head == MAGIC;
    if sealed == on {
        return Ok(());
    }
    let k = key()?;
    let data = std::fs::read(path).map_err(io)?;
    let out = if on { seal(&k, &data) } else { unseal(&k, &data) }.map_err(|e| format!("{} ({e})", path.display()))?;
    replace_file(path, &out, true).map_err(|e| format!("{} ({e}).", path.display()))
}

fn sorted_entries(dir: &Path) -> Vec<(PathBuf, bool)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(PathBuf, bool)> = entries.flatten().map(|e| (e.path(), e.file_type().is_ok_and(|t| t.is_dir()))).collect();
    out.sort();
    out
}

/// Every subfolder and every file under `dir`, recursively (leftover temp files skipped).
fn tree(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    let mut queue = std::collections::VecDeque::from([dir.to_path_buf()]);
    while let Some(d) = queue.pop_front() {
        for (p, is_dir) in sorted_entries(&d) {
            if is_dir {
                dirs.push(p.clone());
                queue.push_back(p);
            } else if !p.to_string_lossy().ends_with(".rsne-part") {
                files.push(p);
            }
        }
    }
    (dirs, files)
}

/// Applies the change to every covered path in the Windows order and returns how many files
/// and folders were covered, or the reason it stopped.
fn apply(root: &Path, on: bool) -> std::result::Result<usize, String> {
    // The key first: nothing changes unless it is at hand (on: made and kept in the keyring).
    let mut held: Option<Key> = if on || encrypted(root) { Some(key_for(root, on)?) } else { None };
    let mut need = || -> std::result::Result<Key, String> {
        if held.is_none() {
            held = Some(key(root)?);
        }
        Ok(held.clone().unwrap())
    };
    let mut done = 0usize;
    // The folder itself: from now on new files in it are sealed.
    done += 1;
    let db_files: Vec<PathBuf> = sorted_entries(root)
        .into_iter()
        .filter(|(p, d)| !d && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("desk.sqlite3") && !n.to_string_lossy().ends_with(".rsne-new")))
        .map(|(p, _)| p)
        .collect();
    let db = root.join("desk.sqlite3");
    if db.is_file() && encrypted(root) != on {
        let k = need()?;
        let r = if on { convert_database(&db, None, Some(&k)) } else { convert_database(&db, Some(&k), None) };
        r.map_err(|e| e.to_string())?;
    }
    done += db_files.len();
    for ext in ["json", "txt"] {
        for (p, is_dir) in sorted_entries(root) {
            if !is_dir && p.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(ext)) {
                convert_file(&p, on, &mut need)?;
                done += 1;
            }
        }
    }
    let mut folders: Vec<PathBuf> = FOLDERS.iter().map(|d| root.join(d)).collect();
    folders.extend(
        sorted_entries(root).into_iter().filter(|(p, d)| *d && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("before-restore-"))).map(|(p, _)| p),
    );
    for d in folders {
        if !d.is_dir() {
            continue;
        }
        done += 1;
        let (dirs, files) = tree(&d);
        done += dirs.len();
        for f in &files {
            convert_file(f, on, &mut need)?;
            done += 1;
        }
        // A memory kept by a restore onto an encrypted newsroom is a SQLCipher database: open it too.
        if !on && d.file_name().is_some_and(|n| n.to_string_lossy().starts_with("before-restore-")) {
            let kept = d.join("desk.sqlite3");
            if database_encrypted(&kept) && !std::fs::read(&kept).is_ok_and(|b| is_sealed(&b)) {
                let k = need()?;
                convert_database(&kept, Some(&k), None).map_err(|e| format!("{} ({e})", kept.display()))?;
            }
        }
    }
    Ok(done)
}

/// Encrypts again after a backup was restored onto an encrypted newsroom (the restored memory
/// and files arrive plain). Called by `backup::apply_pending`.
pub(crate) fn encrypt_restored(root: &Path) -> std::result::Result<(), String> {
    apply(root, true).map(|_| ())
}

/// Applies a pending change at start-up (after `backup::apply_pending`, before the desk opens).
/// Returns a sentence for the editor, or `""` when nothing was pending.
pub fn apply_pending(root: &Path) -> String {
    let mode = pending(root);
    if mode.is_empty() {
        return String::new();
    }
    let _ = cancel(root);
    let on = mode == "encrypt";
    match apply(root, on) {
        Ok(n) if on => format!("The newsroom's files are encrypted for this Linux account ({n} files and folders)."),
        Ok(n) => format!("Encryption is off for the newsroom's files ({n} files and folders)."),
        Err(reason) if on => format!(
            "This computer could not encrypt the newsroom's files: {reason} File encryption keeps its key in the login keyring (Secret Service), which must be running and unlocked. Full-disk encryption (LUKS) protects the whole drive instead."
        ),
        Err(reason) => format!("This computer could not turn encryption off: {reason}"),
    }
}

#[cfg(test)]
mod tests;
