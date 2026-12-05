//! Protection tests. Most seed this process's key cache, so they need no keyring; the one that
//! talks to a real Secret Service runs only with `RSN_KEYRING_TESTS=1` (see `shared/spec/decisions.md`,
//! "Linux", file encryption: a throwaway HOME, `dbus-run-session` and an unlocked test keyring).

use super::*;
use crate::desk::Desk;
use crate::{Cancel, quiet};
use std::io::Read;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let p = std::env::temp_dir().join(format!("rsn-protection-{name}-{}", crate::guid_n()));
        std::fs::create_dir_all(&p).unwrap();
        Folder(p)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        set_test_key(&self.0, None);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const KEY_A: [u8; 32] = [7; 32];
const KEY_B: [u8; 32] = [9; 32];
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n not really a picture, but bytes all the same";
const PAGE: &[u8] = b"<html><body>The harbor dredging contract was reopened twice.</body></html>";

/// A newsroom with two sources, passage vectors, a picture and a kept copy.
fn seed(root: &Path) -> (i64, PathBuf, PathBuf) {
    let desk = Desk::open(root).unwrap();
    desk.add_article("Harbor contract", "https://example.org/harbor", "The harbor dredging contract went to Acme Builders after two rounds.", "2025-01-02")
        .unwrap();
    desk.add_article("School budget", "https://example.org/school", "The school board cut the music budget in March.", "2025-01-03").unwrap();
    let harbor = desk.articles().unwrap().into_iter().find(|a| a.title == "Harbor contract").unwrap();
    desk.prepare_vectors("test-model", 3).unwrap();
    let rows: Vec<(i64, Vec<f32>)> = desk
        .read("SELECT id,article FROM passages", &[], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
        .unwrap()
        .into_iter()
        .map(|(id, article)| (id, if article == harbor.id { vec![1.0, 0.0, 0.0] } else { vec![0.0, 1.0, 0.0] }))
        .collect();
    desk.put_vectors(false, &rows).unwrap();
    std::fs::create_dir_all(root.join("media")).unwrap();
    let picture = root.join("media").join("ABC.png");
    desk.write_file(&picture, PICTURE).unwrap();
    let kept = crate::snapshots::keep(&desk, &harbor, &|_, _| Ok((PAGE.to_vec(), "text/html".into())), &Cancel::none()).unwrap().unwrap();
    (harbor.id, picture, PathBuf::from(kept.file))
}

/// Word search and meaning search both find the harbor source.
fn searchable(desk: &Desk, harbor: i64) {
    let words = desk.find("dredging", None, 10).unwrap();
    assert!(words.iter().any(|(p, _)| p.article == harbor), "word search");
    let near = desk.nearest(false, &[1.0, 0.0, 0.0], 5).unwrap();
    let first = desk.passages_of(&[near[0].0]).unwrap();
    assert_eq!(first[0].article, harbor, "meaning search");
    let both = desk.find("contract", Some(&[1.0, 0.0, 0.0]), 10).unwrap();
    assert_eq!(both[0].0.article, harbor);
    let fts5: i64 = desk.db.query_row("SELECT count(*) FROM pragma_compile_options WHERE compile_options='ENABLE_FTS5'", [], |r| r.get(0)).unwrap();
    assert_eq!(fts5, 1);
    assert!(desk.can_search_vectors());
}

fn covered(root: &Path) -> usize {
    let db = sorted_entries(root).iter().filter(|(p, d)| !d && p.file_name().unwrap().to_string_lossy().starts_with("desk.sqlite3")).count();
    let mut n = 1 + db;
    for d in ["media", "snapshots"] {
        let (dirs, files) = tree(&root.join(d));
        n += 1 + dirs.len() + files.len();
    }
    n
}

fn sealed_on_disk(path: &Path) -> bool {
    is_sealed(&std::fs::read(path).unwrap())
}

#[test]
fn file_round_trip() {
    let f = Folder::new("files");
    let root = &f.0;
    let plain = root.join("plain.bin");
    // A plain newsroom writes plain files.
    write_file(root, &plain, PICTURE).unwrap();
    assert_eq!(std::fs::read(&plain).unwrap(), PICTURE);
    assert_eq!(read_file(root, &plain).unwrap(), PICTURE);
    assert_eq!(readable_copy(root, &plain).unwrap(), plain);

    let k = Key(KEY_A);
    for data in [&b""[..], PICTURE, &vec![42u8; 200_000][..]] {
        let s = seal(&k, data).unwrap();
        assert!(s.starts_with(MAGIC) && is_sealed(&s));
        assert_eq!(s.len(), MAGIC.len() + NONCE_LEN + data.len() + TAG_LEN);
        assert_eq!(unseal(&k, &s).unwrap(), data);
        // A fresh nonce every time.
        assert_ne!(seal(&k, data).unwrap(), s);
        // Wrong key and tampering fail cleanly.
        assert!(unseal(&Key(KEY_B), &s).is_err());
        let mut bad = s.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(unseal(&k, &bad).is_err());
    }

    // A sealed file reads back through read_file with the key, and not without it.
    let sealed = root.join("sealed.bin");
    std::fs::write(&sealed, seal(&k, PAGE).unwrap()).unwrap();
    set_test_key(root, Some(KEY_A));
    assert_eq!(read_file(root, &sealed).unwrap(), PAGE);
    let copy = readable_copy(root, &sealed).unwrap();
    assert_ne!(copy, sealed);
    assert_eq!(std::fs::read(&copy).unwrap(), PAGE);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&copy).unwrap().permissions().mode() & 0o777, 0o600);
    let _ = std::fs::remove_dir_all(copy.parent().unwrap());
    set_test_key(root, Some(KEY_B));
    assert!(read_file(root, &sealed).is_err());
    // Converting in place keeps the modification time.
    set_test_key(root, Some(KEY_A));
    let t = std::fs::metadata(&plain).unwrap().modified().unwrap();
    convert_file(&plain, true, &mut || key(root)).unwrap();
    assert!(sealed_on_disk(&plain));
    assert_eq!(std::fs::metadata(&plain).unwrap().modified().unwrap(), t);
    assert_eq!(read_file(root, &plain).unwrap(), PICTURE);
    convert_file(&plain, false, &mut || key(root)).unwrap();
    assert_eq!(std::fs::read(&plain).unwrap(), PICTURE);
}

#[test]
fn encrypt_reopen_search_backup_decrypt() {
    let f = Folder::new("desk");
    let root = &f.0;
    let (harbor, picture, kept) = seed(root);
    std::fs::write(root.join("notes.txt"), "a note").unwrap();
    assert!(!encrypted(root));
    set_test_key(root, Some(KEY_A));

    // Encrypt at the next start.
    request(root, true).unwrap();
    assert_eq!(pending(root), "encrypt");
    let n = covered(root) + 1; // + notes.txt
    let note = apply_pending(root);
    assert_eq!(note, format!("The newsroom's files are encrypted for this Linux account ({n} files and folders)."));
    assert_eq!(pending(root), "");
    assert!(encrypted(root));
    let mut head = [0u8; 16];
    std::fs::File::open(root.join("desk.sqlite3")).unwrap().read_exact(&mut head).unwrap();
    assert_ne!(&head, SQLITE_HEADER);
    assert!(sealed_on_disk(&picture) && sealed_on_disk(&kept) && sealed_on_disk(&root.join("notes.txt")));
    // Nothing plain is left beside the database.
    assert!(!root.join("desk.sqlite3.rsne-new").exists());

    // Reopen: searches by words and by meaning still work, and new files are sealed.
    {
        let desk = Desk::open(root).unwrap();
        searchable(&desk, harbor);
        assert_eq!(desk.read_file(&picture).unwrap(), PICTURE);
        assert_eq!(desk.read_file(&kept).unwrap(), PAGE);
        let added = root.join("media").join("NEW.jpg");
        desk.write_file(&added, b"\xFF\xD8 new picture").unwrap();
        assert!(sealed_on_disk(&added));
        assert_eq!(desk.read_file(&added).unwrap(), b"\xFF\xD8 new picture");
        desk.add_article("Late story", "https://example.org/late", "A late story about the ferry schedule.", "2025-01-04").unwrap();

        // A backup of the encrypted newsroom is plain, in the usual format.
        let zip_path = root.join("backup.zip");
        let about = crate::backup::create(&desk, &zip_path, &quiet, &Cancel::none()).unwrap();
        assert_eq!(crate::backup::inspect(&zip_path).unwrap(), about);
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
        let mut entry = |name: &str| {
            let mut v = Vec::new();
            zip.by_name(name).unwrap().read_to_end(&mut v).unwrap();
            v
        };
        let db = entry("desk.sqlite3");
        assert!(db.starts_with(SQLITE_HEADER));
        assert_eq!(entry("media/ABC.png"), PICTURE);
        assert_eq!(entry("media/NEW.jpg"), b"\xFF\xD8 new picture");
        let snap = format!("snapshots/{}", kept.file_name().unwrap().to_string_lossy());
        assert_eq!(entry(&snap), PAGE);
        assert_eq!(about.bytes, (db.len() + PICTURE.len() + b"\xFF\xD8 new picture".len() + PAGE.len()) as i64);
        // The plain copy opens without any key and holds everything, vectors included.
        let copy = root.join("copy.sqlite3");
        std::fs::write(&copy, &db).unwrap();
        let c = rusqlite::Connection::open(&copy).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM articles", [], |r| r.get::<_, i64>(0)).unwrap(), 3);
        assert_eq!(c.query_row("SELECT count(*) FROM passage_text WHERE passage_text MATCH 'dredging'", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        drop(c);
        std::fs::remove_file(&copy).unwrap();
        std::fs::remove_file(&zip_path).unwrap();
    }

    // Turn it off again.
    request(root, false).unwrap();
    let n = covered(root) + 1;
    assert_eq!(apply_pending(root), format!("Encryption is off for the newsroom's files ({n} files and folders)."));
    assert!(!encrypted(root));
    assert_eq!(std::fs::read(&picture).unwrap(), PICTURE);
    assert_eq!(std::fs::read(&kept).unwrap(), PAGE);
    assert_eq!(std::fs::read(root.join("notes.txt")).unwrap(), b"a note");
    // Without any key the plain newsroom opens and searches as before.
    set_test_key(root, None);
    let desk = Desk::open(root).unwrap();
    searchable(&desk, harbor);
    assert_eq!(desk.articles().unwrap().len(), 3);
    let plain_new = root.join("media").join("PLAIN.gif");
    desk.write_file(&plain_new, b"GIF89a").unwrap();
    assert_eq!(std::fs::read(&plain_new).unwrap(), b"GIF89a");
}

#[test]
fn wrong_or_missing_key_fails_cleanly() {
    let f = Folder::new("keys");
    let root = &f.0;
    let (_, picture, _) = seed(root);
    set_test_key(root, Some(KEY_A));
    request(root, true).unwrap();
    assert!(apply_pending(root).starts_with("The newsroom's files are encrypted"));
    let before = std::fs::read(root.join("desk.sqlite3")).unwrap();

    // The wrong key: the desk does not open, nothing is changed.
    set_test_key(root, Some(KEY_B));
    let e = Desk::open(root).err().expect("wrong key must fail").to_string();
    assert!(e.contains("could not open the encrypted memory"), "{e}");
    assert!(read_file(root, &picture).is_err());
    assert_eq!(std::fs::read(root.join("desk.sqlite3")).unwrap(), before);
    assert!(!root.join("desk.sqlite3-wal").exists() || std::fs::metadata(root.join("desk.sqlite3-wal")).unwrap().len() == 0);

    // No key at all (no keyring, or no item for this folder): the same.
    set_test_key(root, None);
    let e = Desk::open(root).err().expect("missing key must fail").to_string();
    assert!(e.starts_with("Red String News could not open the encrypted memory: "), "{e}");
    assert_eq!(std::fs::read(root.join("desk.sqlite3")).unwrap(), before);
    // Turning encryption off without the key changes nothing either.
    request(root, false).unwrap();
    let note = apply_pending(root);
    assert!(note.starts_with("This computer could not turn encryption off: "), "{note}");
    assert!(encrypted(root) && sealed_on_disk(&picture));
    // A restore waits rather than replacing an encrypted newsroom it cannot encrypt again.
    std::fs::write(root.join("restore.pending"), root.join("desk.sqlite3").to_string_lossy().as_bytes()).unwrap();
    assert!(crate::backup::apply_pending(root).is_err());
    assert!(root.join("restore.pending").exists());
    std::fs::remove_file(root.join("restore.pending")).unwrap();

    // With the right key it all opens again.
    set_test_key(root, Some(KEY_A));
    let desk = Desk::open(root).unwrap();
    assert_eq!(desk.read_file(&picture).unwrap(), PICTURE);
}

#[test]
fn restore_onto_encrypted_newsroom_encrypts_again() {
    // A backup made by a plain newsroom (any OS)...
    let a = Folder::new("source");
    let (harbor, _, _) = seed(&a.0);
    let zip_path = a.0.join("backup.zip");
    {
        let desk = Desk::open(&a.0).unwrap();
        crate::backup::create(&desk, &zip_path, &quiet, &Cancel::none()).unwrap();
    }
    // ...restored onto an encrypted one.
    let b = Folder::new("target");
    seed(&b.0);
    set_test_key(&b.0, Some(KEY_A));
    request(&b.0, true).unwrap();
    assert!(apply_pending(&b.0).starts_with("The newsroom's files are encrypted"));
    crate::backup::stage(&b.0, &zip_path).unwrap();
    let kept = crate::backup::apply_pending(&b.0).unwrap();
    assert!(!kept.is_empty());
    assert!(encrypted(&b.0));
    assert!(sealed_on_disk(&b.0.join("media").join("ABC.png")));
    // The memory kept from before the restore is still encrypted, and decrypts with the rest.
    assert!(database_encrypted(&Path::new(&kept).join("desk.sqlite3")));
    {
        let desk = Desk::open(&b.0).unwrap();
        searchable(&desk, harbor);
        assert_eq!(desk.read_file(b.0.join("media").join("ABC.png")).unwrap(), PICTURE);
    }
    request(&b.0, false).unwrap();
    assert!(apply_pending(&b.0).starts_with("Encryption is off"));
    let old = Path::new(&kept).join("desk.sqlite3");
    assert!(std::fs::read(&old).unwrap().starts_with(SQLITE_HEADER));
    assert_eq!(std::fs::read(Path::new(&kept).join("media").join("ABC.png")).unwrap(), PICTURE);
    assert_eq!(rusqlite::Connection::open(&old).unwrap().query_row("SELECT count(*) FROM articles", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
}

/// The real login keyring. Run with `RSN_KEYRING_TESTS=1` inside a test session bus with an
/// unlocked test keyring.
#[test]
fn keyring() {
    if std::env::var("RSN_KEYRING_TESTS").as_deref() != Ok("1") {
        eprintln!("keyring test skipped (set RSN_KEYRING_TESTS=1 in a test keyring session)");
        return;
    }
    assert!(available());
    let f = Folder::new("keyring");
    let root = &f.0;
    let (harbor, picture, _) = seed(root);
    assert!(key(root).is_err(), "no key before the first encrypt");
    request(root, true).unwrap();
    let note = apply_pending(root);
    assert!(note.starts_with("The newsroom's files are encrypted for this Linux account"), "{note}");
    // Forget this process's copy: the next open reads the key from the keyring.
    set_test_key(root, None);
    {
        let desk = Desk::open(root).unwrap();
        searchable(&desk, harbor);
        assert_eq!(desk.read_file(&picture).unwrap(), PICTURE);
    }
    let first = keyring_key(root, false).ok().map(|k| k.0).unwrap();
    assert_eq!(keyring_key(root, true).ok().map(|k| k.0).unwrap(), first, "an existing key is reused");
    // The key never lands in the data folder.
    for (p, d) in sorted_entries(root) {
        if !d {
            let bytes = std::fs::read(&p).unwrap();
            assert!(!bytes.windows(32).any(|w| w == first), "{}", p.display());
            assert!(!String::from_utf8_lossy(&bytes).contains(&crate::hex_lower(&first)), "{}", p.display());
        }
    }
    request(root, false).unwrap();
    assert!(apply_pending(root).starts_with("Encryption is off"));
    // Remove the test item.
    use secret_service::EncryptionType;
    use secret_service::blocking::SecretService;
    let ss = SecretService::connect(EncryptionType::Dh).unwrap();
    let id = root_id(root);
    let found = ss.search_items(HashMap::from([("application", "redstringnews"), ("purpose", "newsroom-key"), ("root", id.as_str())])).unwrap();
    for item in found.unlocked {
        item.delete().unwrap();
    }
    set_test_key(root, None);
    assert!(keyring_key(root, false).is_err());
}
