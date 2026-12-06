//! Red String News core for Linux. Behaviour follows `shared/spec/` exactly; Windows
//! (`windows/Newsroom`) is the reference implementation.
//!
//! Module map: [`desk`] and [`holdings`] (Desk.cs, Holdings.cs),
//! [`memory`] and [`semantic`] (Memory.cs, Semantic.cs), [`backup`], [`exports`], [`snapshots`],
//! [`imports`], [`protection`], [`sample`], [`dotnet_json`] (the .NET JSON encoder), [`shared`]
//! (files under `shared/`), [`ontology`] and [`identifiers`] (Ontology.cs, Identifiers.cs),
//! [`connections`], [`patterns`] and [`breakers`] (Connections.cs, Patterns.cs, Breakers.cs),
//! [`packs`] and [`lenses`] (Packs.cs, Lenses.cs), [`learn`] and [`stories`] (Learn.cs, Stories.cs),
//! [`views`] (Views.cs: layers, link filters, why not), [`topics`] (Topics.cs), [`guide`] (Guide.cs),
//! [`facts`] (the storage side of Facts.cs) and [`text`] (string rules
//! that imitate .NET, plus `Wire.Plain`/`Wire.Readable`/`Index.Terms`/`Research.Bare`).
//!
//! Conventions every module follows:
//! * Errors are [`Error`]; the three .NET validation exceptions the checks treat as refusals
//!   are [`Error::InvalidData`], [`Error::InvalidOperation`] and [`Error::Argument`]. `Display`
//!   gives the message alone, as `Exception.Message` does.
//! * Long operations take a progress callback `&dyn Fn(&str)` and a [`Cancel`] token.
//! * Timestamps are written with [`iso_now`] (.NET round-trip "O" format).

pub mod advisor;
pub mod atlas;
pub mod backup;
pub mod breakers;
pub mod connections;
pub mod desk;
pub mod devices;
pub mod discovery;
pub mod dotnet_json;
pub mod exports;
pub mod facts;
pub mod finder;
pub mod gguf;
pub mod guide;
pub mod harvest;
pub mod holdings;
pub mod identifiers;
pub mod imports;
pub mod investigator;
pub mod learn;
pub mod lenses;
pub mod llm;
pub mod machine;
pub mod memory;
pub mod models;
pub mod network;
pub mod ontology;
pub mod packs;
pub mod patterns;
pub mod pieces;
pub mod protection;
pub mod reach;
pub mod records;
pub mod research;
pub mod sample;
pub mod scores;
pub mod semantic;
pub mod shapes;
pub mod sensors;
pub mod shared;
pub mod snapshots;
pub mod sources;
pub mod speech;
pub mod stores;
pub mod stories;
pub mod support;
pub mod text;
pub mod topics;
pub mod traces;
pub mod trial;
pub mod updates;
pub mod views;
pub mod wire;

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What can go wrong. The message is what the editor sees.
#[derive(Debug)]
pub enum Error {
    /// .NET `InvalidDataException`: input that is not what it should be (a refusal).
    InvalidData(String),
    /// .NET `InvalidOperationException`: not possible in the current state (a refusal).
    InvalidOperation(String),
    /// .NET `ArgumentException`: a bad value from the caller (a refusal).
    Argument(String),
    /// A file-system error (.NET `IOException`).
    Io(std::io::Error),
    /// A database error.
    Sqlite(rusqlite::Error),
    /// A network request failed (.NET `HttpRequestException`), with the HTTP status when a
    /// server answered (research.md 2.4); `None` for DNS or connection failures. Used by the
    /// research and models modules.
    Http(String, Option<u16>),
    /// A request timed out (.NET `TaskCanceledException` without cancellation).
    Timeout(String),
    /// The operation was cancelled (.NET `OperationCanceledException`).
    Cancelled,
    /// Anything else.
    Other(String),
}

impl Error {
    /// True for the validation errors the checks call refusals.
    pub fn is_rejection(&self) -> bool {
        matches!(self, Error::InvalidData(_) | Error::InvalidOperation(_) | Error::Argument(_))
    }

    /// A network failure without a status code (`HttpRequestException`).
    pub fn http(message: impl Into<String>) -> Error {
        Error::Http(message.into(), None)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidData(m) | Error::InvalidOperation(m) | Error::Argument(m) | Error::Http(m, _) | Error::Timeout(m) | Error::Other(m) => {
                f.write_str(m)
            }
            Error::Io(e) => write!(f, "{e}"),
            Error::Sqlite(e) => write!(f, "{e}"),
            Error::Cancelled => f.write_str("The operation was canceled."),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Error {
        Error::Io(e)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Error {
        Error::Sqlite(e)
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Error {
        match e {
            zip::result::ZipError::Io(io) => Error::Io(io),
            other => Error::InvalidData(other.to_string()),
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Error {
        Error::InvalidData(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A cancellation token shared between the caller and long operations (.NET `CancellationToken`).
/// A token made by [`Cancel::linked`] is also cancelled when its parent is
/// (`CancellationTokenSource.CreateLinkedTokenSource`).
#[derive(Clone, Default, Debug)]
pub struct Cancel {
    flag: Arc<AtomicBool>,
    parent: Option<Box<Cancel>>,
}

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    /// A token that is never cancelled (.NET `CancellationToken.None`).
    pub fn none() -> Cancel {
        Cancel::default()
    }

    /// A new token of its own that is also cancelled whenever this one is; cancelling it leaves
    /// this one alone.
    pub fn linked(&self) -> Cancel {
        Cancel { flag: Arc::default(), parent: Some(Box::new(self.clone())) }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst) || self.parent.as_ref().is_some_and(|p| p.is_cancelled())
    }

    /// `ThrowIfCancellationRequested`.
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() { Err(Error::Cancelled) } else { Ok(()) }
    }
}

/// A progress callback that ignores everything.
pub fn quiet(_: &str) {}

/// A UTC time in the .NET round-trip format "O": `yyyy-MM-ddTHH:mm:ss.fffffffZ`.
pub fn iso(t: chrono::DateTime<chrono::Utc>) -> String {
    use chrono::Timelike;
    format!("{}.{:07}Z", t.format("%Y-%m-%dT%H:%M:%S"), t.nanosecond() % 1_000_000_000 / 100)
}

/// The current UTC time in the .NET round-trip format "O" (`DateTime.UtcNow.ToString("O")`).
pub fn iso_now() -> String {
    iso(chrono::Utc::now())
}

/// Lower-case hex of SHA-256 (`Convert.ToHexString(SHA256.HashData(x)).ToLowerInvariant()`).
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex_lower(&sha2::Sha256::digest(bytes))
}

/// Lower-case hex of SHA-256 of a file, read in pieces.
pub fn sha256_file(path: &std::path::Path, cancel: &Cancel) -> Result<String> {
    use sha2::Digest;
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        cancel.check()?;
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

/// Lower-case hex.
pub fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `Guid.NewGuid().ToString("N")`: 32 lower-case hex digits.
pub fn guid_n() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Reports the SQLite and sqlite-vec versions and whether FTS5 is compiled in.
pub fn probe() -> String {
    desk::register_vec();
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.query_row(
        "select sqlite_version(), vec_version(), (select count(*) from pragma_compile_options where compile_options='ENABLE_FTS5')",
        [],
        |r| Ok(format!("{} vec {} fts5 {}", r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)),
    )
    .unwrap()
}
