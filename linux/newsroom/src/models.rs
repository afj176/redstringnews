//! Local models: the llama.cpp runtime, Hugging Face, downloads and inference (Models.cs and
//! Runtimes.cs, `shared/spec/models.md` sections 1, 2, 5 and 9).
//!
//! The runtime is llama.cpp `b12716` for Linux (`.tar.gz`, unpacked keeping executable bits and
//! symlinks): CUDA 13.5 or 12.8, Vulkan or CPU, downloaded once into `{root}/runtime/`, verified
//! against pinned sizes and SHA-256 digests. Each [`Models`] runs its own `llama-server` on
//! 127.0.0.1 with a random port and API key. Child processes are tied to the app: they get
//! `PR_SET_PDEATHSIG(SIGKILL)` and their own process group, which [`Models::stop`] kills whole.
//! Processes are started from one long-lived thread, because the parent-death signal follows
//! the thread that forked, not the process.
//!
//! Everything blocks; long calls take a [`Cancel`] token and progress callbacks.

use crate::dotnet_json::{self, Json};
use crate::gguf::{self, Gguf, LocalModel};
use crate::machine::{self, Machine};
use crate::semantic::Embedder;
use crate::text::{self, re};
use crate::{Cancel, Error, Result};
use std::collections::VecDeque;
use std::io::{BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

// ---- Runtime packages (Runtimes.cs) ---------------------------------------------------------

/// The pinned llama.cpp builds for Linux, by processor, backend and CUDA toolkit
/// (`models.md` 1.3).
pub mod runtimes {
    use super::Machine;
    use crate::{Error, Result};

    /// The llama.cpp release tag.
    pub const BUILD: &str = "b12716";
    /// The server executable's file name.
    pub const SERVER: &str = "llama-server";

    /// A release asset: file name, exact size and lower-case SHA-256.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Package {
        pub name: &'static str,
        pub bytes: i64,
        pub sha: &'static str,
    }

    const fn p(name: &'static str, bytes: i64, sha: &'static str) -> Package {
        Package { name, bytes, sha }
    }

    /// (arch, backend, toolkit) → packages, in table order.
    pub static ALL: &[(&str, &str, &str, &[Package])] = &[
        ("x64", "cpu", "", &[p("llama-b12716-bin-ubuntu-x64.tar.gz", 23380287, "fc44d7a0b5f5a0fafef04f6fd0ae547dadae9943fe6b613c783a76543afb386c")]),
        ("x64", "vulkan", "", &[p("llama-b12716-bin-ubuntu-vulkan-x64.tar.gz", 37090227, "9e2888122abcb68fb8e415292939ac61cd71305cb7eb1f466a8c8bb92ff7040d")]),
        (
            "x64",
            "cuda",
            "13.5",
            &[
                p("llama-b12716-bin-ubuntu-cuda-13.5-x64.tar.gz", 224876336, "ff203094363f84c4765e36c9cd2bdda6c0585d0c15dc94a9763c0a8365ae1e55"),
                p("cudart-llama-b12716-bin-ubuntu-cuda-13.5-x64.tar.gz", 444077874, "64696aecfb15b0dc6f26873ec9cdf4d646267a2a4b591fea7ff0da3fcdd4957f"),
            ],
        ),
        ("arm64", "cpu", "", &[p("llama-b12716-bin-ubuntu-arm64.tar.gz", 18936109, "516084ed3fd5f8166aaacd4aa337627b9a4bad6e237ecaddde4183b8bd00b90f")]),
        ("arm64", "vulkan", "", &[p("llama-b12716-bin-ubuntu-vulkan-arm64.tar.gz", 30061849, "3e4a8a71a4c36343311f947964d4d79f93dd6f7d24e3e53e79755d3abc712143")]),
        (
            "arm64",
            "cuda",
            "13.5",
            &[
                p("llama-b12716-bin-ubuntu-cuda-13.5-arm64.tar.gz", 219806157, "45c649df971b2faa33d29251b43aa0d977628a7afb99cfb91d708ff1db70354d"),
                p("cudart-llama-b12716-bin-ubuntu-cuda-13.5-arm64.tar.gz", 559872736, "bb5c9c987f3871383161172a6ec2f69bcf3e35ee18beaae9cbc0993d337adae0"),
            ],
        ),
        (
            "x64",
            "cuda",
            "12.8",
            &[
                p("llama-b12716-bin-ubuntu-cuda-12.8-x64.tar.gz", 220522500, "1502419dee163fd72eb75ace3c5cbacb6382ca5b23650a62e255a4e3c6ba7dea"),
                p("cudart-llama-b12716-bin-ubuntu-cuda-12.8-x64.tar.gz", 594372517, "4318dc3eedd2efe02242b2a8f3a7b2e1cf6b6b8ae0b013643c4bc0fb3842ff92"),
            ],
        ),
    ];

    fn find(backend: &str, toolkit: &str) -> Option<&'static [Package]> {
        let arch = crate::machine::arch();
        ALL.iter().find(|e| e.0 == arch && e.1 == backend && e.2 == toolkit).map(|e| e.3)
    }

    /// Whether a build exists for this processor, backend and toolkit.
    pub fn exists(backend: &str, toolkit: &str) -> bool {
        find(backend, toolkit).is_some()
    }

    /// The packages for a machine, in download order.
    pub fn for_machine(m: &Machine) -> Result<&'static [Package]> {
        find(&m.backend, &m.toolkit)
            .ok_or_else(|| Error::Other(format!("llama.cpp has no build for Linux {}.", crate::machine::arch())))
    }

    static ACTIVE: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

    /// The build in use: the pinned one, or an update the user installed (`updates.md` 5.1).
    pub fn active() -> String {
        let a = ACTIVE.read().unwrap_or_else(|e| e.into_inner());
        if a.is_empty() { BUILD.to_string() } else { a.clone() }
    }

    pub fn set_active(build: &str) {
        *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = build.to_string();
    }

    /// The install folder of the active build (see [`folder_of`]).
    pub fn folder(m: &Machine) -> String {
        folder_of(m, &active())
    }

    /// `{build}-{backend}`, plus `-{toolkit}` unless it is "" or 13.5.
    pub fn folder_of(m: &Machine, build: &str) -> String {
        format!("{build}-{}", m.backend) + if m.toolkit.is_empty() || m.toolkit == "13.5" { String::new() } else { format!("-{}", m.toolkit) }.as_str()
    }

    /// The pinned packages for this machine, as downloads.
    pub fn pinned(m: &Machine) -> Result<Vec<crate::updates::Asset>> {
        Ok(for_machine(m)?
            .iter()
            .map(|p| crate::updates::Asset {
                name: p.name.to_string(),
                url: format!("https://github.com/ggml-org/llama.cpp/releases/download/{BUILD}/{}", p.name),
                bytes: p.bytes,
                sha: p.sha.to_string(),
            })
            .collect())
    }

    /// Downloads a build's packages and unpacks them into `runtime/{folder_of(build)}`
    /// (`models.md` 1.4). Archives sit at a stable path so an interrupted download resumes.
    /// `progress(done, total)`; `done < 0` while unpacking. Returns the server path.
    pub fn install(
        root: &std::path::Path,
        build: &str,
        packages: &[crate::updates::Asset],
        progress: &dyn Fn(i64, i64),
        cancel: &crate::Cancel,
    ) -> Result<std::path::PathBuf> {
        use std::path::{Path, PathBuf};
        let machine = Machine::current();
        let dir = root.join("runtime").join(folder_of(machine, build));
        let exe = dir.join(SERVER);
        if exe.is_file() {
            return Ok(exe);
        }
        let total: i64 = packages.iter().map(|p| p.bytes).sum();
        let archives: Vec<PathBuf> = packages.iter().map(|p| root.join("runtime").join("downloads").join(&p.name)).collect();
        let mut finished = 0i64;
        for (p, archive) in packages.iter().zip(&archives) {
            let before = finished;
            if !archive.exists() {
                super::download(&p.url, archive, &p.sha, p.bytes, &|d| progress(before + d, total), cancel)?;
            }
            finished += p.bytes;
        }
        progress(-1, total);
        let stage = PathBuf::from(format!("{}-{}", dir.display(), uuid::Uuid::new_v4().hyphenated()));
        std::fs::create_dir_all(&stage)?;
        let unpacked = (|| -> Result<()> {
            let first = stage.join("package");
            super::untar(&archives[0], &first, cancel)?;
            let servers: Vec<PathBuf> = super::walk(&first).into_iter().filter(|p| p.file_name().is_some_and(|n| n == SERVER)).collect();
            let server = match servers.len() {
                1 => &servers[0],
                0 => return Err(Error::InvalidOperation("Sequence contains no elements".into())),
                _ => return Err(Error::InvalidOperation("Sequence contains more than one element".into())),
            };
            let home = server.parent().map(Path::to_path_buf).unwrap_or_default();
            // CUDA libraries ship in a second archive and must sit beside the executable.
            for archive in archives.iter().skip(1) {
                let extra = stage.join("extra");
                super::untar(archive, &extra, cancel)?;
                for lib in super::walk(&extra).into_iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().contains(".so"))) {
                    let to = home.join(lib.file_name().unwrap());
                    if std::fs::symlink_metadata(&to).is_ok() {
                        std::fs::remove_file(&to)?;
                    }
                    std::fs::rename(&lib, &to)?;
                }
            }
            if !dir.exists() {
                std::fs::rename(&home, &dir)?;
            }
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&stage);
        match unpacked {
            Err(e @ Error::InvalidData(_)) => {
                for a in &archives {
                    let _ = std::fs::remove_file(a);
                }
                return Err(e);
            }
            Err(e) => return Err(e),
            Ok(()) => {}
        }
        for a in &archives {
            let _ = std::fs::remove_file(a);
        }
        Ok(exe)
    }
}

// ---- Records --------------------------------------------------------------------------------

/// One file of a weight on Hugging Face.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub bytes: i64,
    pub hash: String,
}

/// A downloadable weight: one file, or the shards of a split one.
#[derive(Clone, Debug, PartialEq)]
pub struct Weight {
    pub name: String,
    pub revision: String,
    pub parts: Vec<Part>,
}

impl Weight {
    pub fn bytes(&self) -> i64 {
        self.parts.iter().map(|p| p.bytes).sum()
    }
    pub fn quant(&self) -> String {
        gguf::quant(&self.name)
    }
}

/// A Hugging Face repository in search results.
#[derive(Clone, Debug, PartialEq)]
pub struct HubRepo {
    pub id: String,
    pub downloads: i64,
    pub likes: i64,
    pub updated: String,
    pub task: String,
}

/// A repository's weights and multimodal projectors, smallest first.
#[derive(Clone, Debug, PartialEq)]
pub struct HubFiles {
    pub weights: Vec<Weight>,
    pub projectors: Vec<Weight>,
}

/// Download progress of a weight.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub file: String,
    pub done: i64,
    pub total: i64,
}

/// A streamed reply.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub text: String,
    pub tokens_per_second: f64,
    pub tokens: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineState {
    Idle,
    Loading,
    Ready,
}

// ---- Number text (.NET formatting, en-US) ---------------------------------------------------

/// A double in a .NET custom format with `decimals` places (`{x:0}`, `{x:0.0}`): 15 significant
/// digits, then rounded half away from zero.
pub fn fixed(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return if v.is_nan() { "NaN".into() } else if v > 0.0 { "∞".into() } else { "-∞".into() };
    }
    let sci = format!("{:.14e}", v.abs());
    let (mantissa, exp) = sci.split_once('e').unwrap_or(("0", "0"));
    let exp: i64 = exp.parse().unwrap_or(0);
    let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    // Digits kept: the integer part (exp + 1 digits) plus the decimals.
    let keep = exp + 1 + decimals as i64;
    let mut kept: Vec<u8> = if keep <= 0 { Vec::new() } else { digits.iter().take(keep as usize).copied().collect() };
    while (kept.len() as i64) < keep {
        kept.push(0);
    }
    let next = if keep < 0 { 0 } else { digits.get(keep as usize).copied().unwrap_or(0) };
    let mut value: Vec<u8> = kept;
    if next >= 5 {
        let mut i = value.len();
        loop {
            if i == 0 {
                value.insert(0, 1);
                break;
            }
            i -= 1;
            if value[i] == 9 {
                value[i] = 0;
            } else {
                value[i] += 1;
                break;
            }
        }
    }
    while value.len() < decimals + 1 {
        value.insert(0, 0);
    }
    let split = value.len() - decimals;
    let mut int_part: String = value[..split].iter().map(|d| (b'0' + d) as char).collect();
    let trimmed = int_part.trim_start_matches('0');
    int_part = if trimmed.is_empty() { "0".into() } else { trimmed.into() };
    let frac: String = value[split..].iter().map(|d| (b'0' + d) as char).collect();
    let zero = value.iter().all(|d| *d == 0);
    let sign = if v < 0.0 && !zero { "-" } else { "" };
    if decimals == 0 { format!("{sign}{int_part}") } else { format!("{sign}{int_part}.{frac}") }
}

/// An integer with en-US thousands separators (`{n:N0}`).
pub fn n0(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Bytes as the interface shows them: `4.7 GB`, `350 MB`, `12 KB` (binary units).
pub fn bytes(n: i64) -> String {
    const GIB: f64 = (1u64 << 30) as f64;
    const MIB: f64 = (1u64 << 20) as f64;
    let v = n as f64;
    if n >= 1 << 30 {
        format!("{} GB", fixed(v / GIB, 1))
    } else if n >= 1 << 20 {
        format!("{} MB", fixed(v / MIB, 0))
    } else {
        format!("{} KB", fixed(v / 1024.0, 0))
    }
}

/// Counts as the interface shows them: `1.2M`, `35K`, `950`.
pub fn short(n: i64) -> String {
    let v = n as f64;
    let hash = |x: f64| {
        let s = fixed(x, 1);
        s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
    };
    if n >= 1_000_000 {
        format!("{}M", hash(v / 1e6))
    } else if n >= 1000 {
        format!("{}K", hash(v / 1e3))
    } else {
        n.to_string()
    }
}

// ---- HTTP -----------------------------------------------------------------------------------

/// The User-Agent for GitHub and Hugging Face.
pub const USER_AGENT: &str = "RedStringNews/1.0";

type Client = reqwest::blocking::Client;
type Response = reqwest::blocking::Response;

/// The client for GitHub and Hugging Face: proxy from the environment honoured, redirects
/// followed, no overall timeout (calls set their own).
pub(crate) fn web() -> Result<&'static Client> {
    static WEB: LazyLock<std::result::Result<Client, String>> = LazyLock::new(|| {
        Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::limited(50))
            .timeout(None::<Duration>)
            .build()
            .map_err(|e| e.to_string())
    });
    WEB.as_ref().map_err(|e| Error::http(e.clone()))
}

/// The download client: as [`web`], with a 60-second stall timeout on every read (the blocking
/// client applies its timeout to each read of the body). No decompression, so byte ranges and
/// lengths are the file's own.
fn downloads() -> Result<&'static Client> {
    static DOWNLOADS: LazyLock<std::result::Result<Client, String>> = LazyLock::new(|| {
        Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::limited(50))
            .timeout(Duration::from_secs(60))
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .build()
            .map_err(|e| e.to_string())
    });
    DOWNLOADS.as_ref().map_err(|e| Error::http(e.clone()))
}

/// The client for the local server: no proxy, no redirects, no timeout.
pub(crate) fn local() -> Client {
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(None::<Duration>)
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .build()
        .unwrap_or_default()
}

/// `HttpRequestException` for a status that is not a success, worded as .NET words it.
fn status_error(code: u16, reason: &str) -> Error {
    Error::http(format!("Response status code does not indicate success: {code} ({reason})."))
}

pub(crate) fn http_error(e: reqwest::Error) -> Error {
    if e.is_timeout() { Error::Timeout(e.to_string()) } else { Error::http(e.to_string()) }
}

/// The reply when its status is a success, otherwise the .NET-worded status error.
pub(crate) fn success(r: Response) -> Result<Response> {
    let status = r.status();
    if status.is_success() { Ok(r) } else { Err(status_error(status.as_u16(), status.canonical_reason().unwrap_or(""))) }
}

/// Runs a blocking call on a helper thread so the caller can be cancelled while it waits.
pub(crate) fn cancellable<T: Send + 'static>(cancel: &Cancel, call: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    cancel.check()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(call());
    });
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(r) => return r,
            Err(mpsc::RecvTimeoutError::Timeout) => cancel.check()?,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::Other("The request ended without an answer.".into())),
        }
    }
}

/// GETs JSON from the web with a 30-second timeout.
fn get_json(url: String, cancel: &Cancel) -> Result<serde_json::Value> {
    cancellable(cancel, move || {
        let reply = success(web()?.get(&url).timeout(Duration::from_secs(30)).send().map_err(http_error)?)?;
        let body = reply.text().map_err(http_error)?;
        Ok(serde_json::from_str(&body)?)
    })
}

/// `Uri.EscapeDataString`: RFC 3986 unreserved characters stay, everything else is %XX of UTF-8.
pub fn escape_data(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `JsonNode.ToString()` for a value: a string as itself, anything else as JSON.
pub(crate) fn node_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

// ---- Child processes --------------------------------------------------------------------------

type Spawn = (Command, mpsc::Sender<std::io::Result<Child>>);

/// Starts a process from the one long-lived spawner thread, tied to the app.
pub(crate) fn spawn(mut command: Command) -> std::io::Result<Child> {
    static SPAWNER: OnceLock<Mutex<mpsc::Sender<Spawn>>> = OnceLock::new();
    let parent = std::process::id() as libc::pid_t;
    // SAFETY: only async-signal-safe calls run between fork and exec.
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(move || {
            libc::setpgid(0, 0);
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            if libc::getppid() != parent {
                libc::_exit(1);
            }
            Ok(())
        });
    }
    let sender = SPAWNER
        .get_or_init(|| {
            let (tx, rx) = mpsc::channel::<Spawn>();
            std::thread::Builder::new()
                .name("rsn-spawner".into())
                .spawn(move || {
                    for (mut command, reply) in rx {
                        let _ = reply.send(command.spawn());
                    }
                })
                .expect("spawner thread");
            Mutex::new(tx)
        })
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let (tx, rx) = mpsc::channel();
    sender.send((command, tx)).map_err(|_| std::io::Error::other("Could not start the model runtime."))?;
    rx.recv().map_err(|_| std::io::Error::other("Could not start the model runtime."))?
}

/// A command for an executable in the runtime folder: working directory and library path set
/// to the folder, no input.
pub(crate) fn runtime_command(exe: &Path) -> Command {
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut c = Command::new(exe);
    c.current_dir(&dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut path = dir.as_os_str().to_os_string();
    if let Some(old) = std::env::var_os("LD_LIBRARY_PATH").filter(|v| !v.is_empty()) {
        path.push(":");
        path.push(old);
    }
    c.env("LD_LIBRARY_PATH", path);
    c
}

/// .NET `Process.ExitCode` on Unix: the code, or 128 + the signal that ended it.
pub(crate) fn exit_code(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

/// Kills a child's whole process group.
pub(crate) fn kill_group(pid: i32) {
    // SAFETY: plain signals to a process group and a process.
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
        libc::kill(pid, libc::SIGKILL);
    }
}

type Exit = Arc<(Mutex<Option<i32>>, Condvar)>;

/// A running llama-server.
struct Server {
    id: u64,
    pid: i32,
    exit: Exit,
    readers: Arc<(Mutex<usize>, Condvar)>,
}

impl Server {
    fn exited(&self) -> Option<i32> {
        *self.exit.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// State the server's watcher threads share with the engine.
struct Engine {
    state: Mutex<(EngineState, String)>,
    console: Mutex<VecDeque<String>>,
    changed: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    current: AtomicU64,
}

impl Engine {
    fn raise(&self) {
        let f = self.changed.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(f) = f {
            f();
        }
    }
    fn print(&self, line: String) {
        {
            let mut c = self.console.lock().unwrap_or_else(|e| e.into_inner());
            c.push_back(line);
            while c.len() > 400 {
                c.pop_front();
            }
        }
        self.raise();
    }
    fn enter(&self, state: EngineState, model: &str) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = (state, model.to_string());
        self.raise();
    }
}

static NEXT_SERVER: AtomicU64 = AtomicU64::new(1);
static KNOWN: LazyLock<Mutex<std::collections::HashMap<String, LocalModel>>> = LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));
static GPU_PROBLEM: Mutex<String> = Mutex::new(String::new());

/// Why the GPU is not in use, when the runtime turned out not to support it ("" otherwise).
pub fn gpu_problem() -> String {
    GPU_PROBLEM.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The backend models actually run on: `cpu` when the runtime could not use the GPU.
pub fn backend() -> String {
    if gpu_problem().is_empty() { Machine::current().backend.clone() } else { "cpu".into() }
}

/// `CUDA`, `Vulkan` or `CPU`.
pub fn label(backend: &str) -> &'static str {
    match backend {
        "cuda" => "CUDA",
        "vulkan" => "Vulkan",
        _ => "CPU",
    }
}

// ---- Models -----------------------------------------------------------------------------------

/// One llama.cpp engine and the model library under a data root (C# class `Models`).
pub struct Models {
    root: PathBuf,
    /// The multimodal projector to load with chat models ("" = none).
    pub projector: String,
    /// The context size in tokens.
    pub context: i32,
    /// Layers to offload to the GPU; `None` lets llama.cpp decide.
    pub gpu_layers: Option<i32>,
    engine: Arc<Engine>,
    server: Option<Server>,
    loaded: String,
    endpoint: String,
    key: String,
    local: Client,
}

impl Models {
    pub fn new(root: impl AsRef<Path>) -> Models {
        Models {
            root: root.as_ref().to_path_buf(),
            projector: String::new(),
            context: 8192,
            gpu_layers: None,
            engine: Arc::new(Engine {
                state: Mutex::new((EngineState::Idle, String::new())),
                console: Mutex::new(VecDeque::new()),
                changed: Mutex::new(None),
                current: AtomicU64::new(0),
            }),
            server: None,
            loaded: String::new(),
            endpoint: String::new(),
            key: String::new(),
            local: local(),
        }
    }

    /// The model build shown to the user: the active one (`updates.md` 5.1).
    pub fn runtime_build() -> String {
        runtimes::active()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Called from any thread when the engine state or console changes.
    pub fn on_changed(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.engine.changed.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(f));
    }

    pub fn state(&self) -> EngineState {
        self.engine.state.lock().unwrap_or_else(|e| e.into_inner()).0
    }

    pub fn loaded_model(&self) -> String {
        self.engine.state.lock().unwrap_or_else(|e| e.into_inner()).1.clone()
    }

    /// The server's last 400 output lines.
    pub fn console(&self) -> Vec<String> {
        self.engine.console.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }

    /// The backend models run on (see [`backend`]).
    pub fn backend(&self) -> String {
        backend()
    }

    /// `{root}/models`.
    pub fn library(&self) -> PathBuf {
        self.root.join("models")
    }

    fn bundled() -> PathBuf {
        let base = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_default();
        base.join("runtime").join(runtimes::SERVER)
    }

    fn installation(&self) -> PathBuf {
        self.root.join("runtime").join(runtimes::folder(Machine::current())).join(runtimes::SERVER)
    }

    pub fn runtime_installed(&self) -> bool {
        Models::bundled().is_file() || self.installation().is_file()
    }

    /// Bytes to download for this machine's runtime.
    pub fn runtime_bytes() -> i64 {
        runtimes::for_machine(Machine::current()).map(|p| p.iter().map(|x| x.bytes).sum()).unwrap_or(0)
    }

    // ---- What the last look found (models.md 2.6.9) ----------------------------------------

    /// Keeps the last look's models, so names and projectors resolve from a path alone.
    pub fn remember(models: &[LocalModel]) {
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        for m in models {
            known.insert(m.path.clone(), m.clone());
        }
    }

    /// Speech models found in the last look that are still on disk.
    pub fn speech_models() -> Vec<String> {
        let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let mut found: Vec<&LocalModel> = known.values().filter(|m| m.is_speech() && Path::new(&m.path).is_file()).collect();
        found.sort_by(|a, b| a.path.cmp(&b.path));
        found.into_iter().map(|m| m.path.clone()).collect()
    }

    /// A model's name for people: its store's name for it (Ollama's `qwen3:14b`), else the file name.
    pub fn name(path: &str) -> String {
        match KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(path) {
            Some(m) => m.title.clone(),
            None => LocalModel::clean(path),
        }
    }

    /// Projectors for a model: the ones its store names (an Ollama manifest), else the
    /// `*mmproj*.gguf` files beside it, sorted ordinal ignoring case.
    pub fn projectors_for(model: &str) -> Vec<String> {
        if let Some(m) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(model) {
            if !m.projectors.is_empty() {
                return m.projectors.clone();
            }
        }
        let Some(dir) = Path::new(model).parent().filter(|d| d.is_dir()) else { return Vec::new() };
        let mut found: Vec<String> = gguf_files(dir, false).into_iter().filter(|p| is_projector(p)).collect();
        found.sort_by(|a, b| text::cmp_ignore_case(a, b));
        found
    }

    /// Deletes a weight the app downloaded. Files outside the library are refused.
    pub fn delete(&mut self, model: &LocalModel) -> Result<()> {
        if !model.managed {
            return Err(Error::InvalidOperation("Only weights downloaded by the app can be deleted.".into()));
        }
        if self.loaded_model() == model.path {
            self.stop();
        }
        for shard in shards(&model.path) {
            match std::fs::remove_file(&shard) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }

    // ---- Hugging Face ----------------------------------------------------------------------

    /// GGUF repositories by downloads, at most 40 (`models.md` 2.1).
    pub fn search(term: &str, cancel: &Cancel) -> Result<Vec<HubRepo>> {
        let url = format!(
            "https://huggingface.co/api/models?filter=gguf&sort=downloads&direction=-1&limit=40&search={}",
            escape_data(term.trim())
        );
        let rows = get_json(url, cancel)?;
        let rows = rows.as_array().ok_or_else(|| Error::InvalidData("Hugging Face sent no list.".into()))?;
        let number = |v: &serde_json::Value| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).unwrap_or(0);
        Ok(rows
            .iter()
            .map(|r| HubRepo {
                id: node_text(&r["id"]),
                downloads: number(&r["downloads"]),
                likes: number(&r["likes"]),
                updated: r.get("lastModified").filter(|v| !v.is_null()).or(r.get("createdAt")).filter(|v| !v.is_null()).map(node_text).unwrap_or_default(),
                task: r.get("pipeline_tag").filter(|v| !v.is_null()).map(node_text).unwrap_or_default(),
            })
            .collect())
    }

    /// A repository id `owner/name`, or the error `Select a Hugging Face repository.`
    pub fn repo(repo: &str) -> Result<&str> {
        if re!(r"^[\w-][\w.-]*/[\w-][\w.-]*$").is_match(repo) {
            Ok(repo)
        } else {
            Err(Error::Argument("Select a Hugging Face repository.".into()))
        }
    }

    /// A repository's weights and projectors at its current revision (`models.md` 2.3).
    pub fn files(repo: &str, cancel: &Cancel) -> Result<HubFiles> {
        let info = get_json(format!("https://huggingface.co/api/models/{}?blobs=true", Models::repo(repo)?), cancel)?;
        let revision = info.get("sha").filter(|v| !v.is_null()).map(node_text).ok_or_else(|| Error::InvalidData("Hugging Face sent no revision.".into()))?;
        let siblings = info["siblings"].as_array().cloned().unwrap_or_default();
        let mut files: Vec<Part> = Vec::new();
        for r in &siblings {
            let name = node_text(&r["rfilename"]);
            let hash = r.get("lfs").and_then(|l| l.get("sha256")).filter(|v| !v.is_null());
            if !text::lower(&name).ends_with(".gguf") || hash.is_none() {
                continue;
            }
            files.push(Part { name, bytes: r["size"].as_i64().unwrap_or(0), hash: node_text(hash.unwrap()) });
        }
        // Group shards of one weight; drop incomplete split sets.
        let mut groups: Vec<(String, Vec<Part>)> = Vec::new();
        for p in files.iter().filter(|p| !is_projector(&p.name) && !is_helper(&p.name)) {
            let key = re!(r"(-\d{5}-of-\d{5})(\.gguf)$").replace(&p.name, "$2").into_owned();
            match groups.iter_mut().find(|g| g.0 == key) {
                Some(g) => g.1.push(p.clone()),
                None => groups.push((key, vec![p.clone()])),
            }
        }
        let mut weights: Vec<Weight> = groups
            .into_iter()
            .filter(|(_, parts)| match re!(r"-of-(\d{5})\.gguf$").captures(&parts[0].name) {
                Some(m) => m[1].parse::<usize>().ok() == Some(parts.len()),
                None => true,
            })
            .map(|(name, mut parts)| {
                parts.sort_by(|a, b| ordinal_culture(&a.name, &b.name));
                Weight { name, revision: revision.clone(), parts }
            })
            .collect();
        weights.sort_by_key(Weight::bytes);
        let mut projectors: Vec<Weight> = files
            .iter()
            .filter(|p| is_projector(&p.name))
            .map(|p| Weight { name: p.name.clone(), revision: revision.clone(), parts: vec![p.clone()] })
            .collect();
        projectors.sort_by_key(Weight::bytes);
        Ok(HubFiles { weights, projectors })
    }

    /// Downloads a weight into `{root}/models/{owner}_{repo}/{revision}/`, verified, and returns
    /// the first file's path (`models.md` 2.4).
    pub fn install(&self, repo: &str, w: &Weight, progress: &dyn Fn(Progress), cancel: &Cancel) -> Result<String> {
        let folder = self.library().join(Models::repo(repo)?.replace('/', "_")).join(&w.revision);
        let target = |p: &Part| folder.join(p.name.rsplit('/').next().unwrap_or(&p.name));
        let done = |p: &Part| std::fs::metadata(target(p)).map(|m| m.is_file() && m.len() as i64 == p.bytes).unwrap_or(false);
        let needed: i64 = w.parts.iter().filter(|p| !done(p)).map(|p| p.bytes).sum();
        let (free, mount) = free_space(&folder);
        if free < needed {
            return Err(Error::Io(std::io::Error::other(format!(
                "Not enough space on {mount} This needs {} GiB.",
                fixed(w.bytes() as f64 / 1_073_741_824.0, 1)
            ))));
        }
        let mut finished = 0i64;
        for part in &w.parts {
            let before = finished;
            if !done(part) {
                let url = format!(
                    "https://huggingface.co/{repo}/resolve/{}/{}",
                    w.revision,
                    part.name.split('/').map(escape_data).collect::<Vec<_>>().join("/")
                );
                download(&url, &target(part), &part.hash, part.bytes, &|d| progress(Progress { file: part.name.clone(), done: before + d, total: w.bytes() }), cancel)?;
            }
            finished += part.bytes;
        }
        Ok(target(&w.parts[0]).to_string_lossy().into_owned())
    }

    // ---- Runtime ---------------------------------------------------------------------------

    /// The llama-server executable, downloading and unpacking the runtime the first time.
    fn runtime(&self, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<PathBuf> {
        // An installed update wins over a runtime shipped beside the app.
        let exe = self.installation();
        if runtimes::active() != runtimes::BUILD && exe.is_file() {
            return Ok(exe);
        }
        let bundled = Models::bundled();
        if bundled.is_file() {
            return Ok(bundled);
        }
        if exe.is_file() {
            return Ok(exe);
        }
        // An update whose folder went missing falls back to the pinned build (updates.md 5.1).
        runtimes::set_active(runtimes::BUILD);
        let machine = Machine::current();
        let label = label(&machine.backend);
        let packages = runtimes::pinned(machine)?;
        runtimes::install(
            &self.root,
            runtimes::BUILD,
            &packages,
            &|done, total| {
                if done < 0 {
                    progress(&format!("Unpacking the {label} runtime"));
                } else {
                    progress(&format!("Downloading the {label} runtime · {}% of {} MB", done * 100 / total.max(1), n0(total / 1_000_000)));
                }
            },
            cancel,
        )
    }

    /// The runtime's own ids for the detected cards; empty when it does not support them.
    fn device_ids(exe: &Path, cancel: &Cancel) -> Result<Vec<String>> {
        let machine = Machine::current();
        Ok(Models::devices(exe, cancel)?
            .into_iter()
            .filter(|(_, name)| machine.gpus.iter().any(|g| text::upper(name).starts_with(&text::upper(&g.name))))
            .map(|(id, _)| id)
            .collect())
    }

    /// `llama-server --list-devices`: (id, description) pairs, or none on failure or after 60 s.
    pub fn devices(exe: &Path, cancel: &Cancel) -> Result<Vec<(String, String)>> {
        let mut command = runtime_command(exe);
        command.arg("--list-devices");
        let mut child = spawn(command)?;
        let read = |pipe: Option<Box<dyn Read + Send>>| {
            std::thread::spawn(move || {
                let mut s = Vec::new();
                if let Some(mut p) = pipe {
                    let _ = p.read_to_end(&mut s);
                }
                String::from_utf8_lossy(&s).into_owned()
            })
        };
        let out = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
        let _err = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
        let deadline = Instant::now() + Duration::from_secs(60);
        let status = loop {
            match child.try_wait()? {
                Some(s) => break s,
                None if cancel.is_cancelled() => {
                    kill_group(child.id() as i32);
                    let _ = child.wait();
                    return Err(Error::Cancelled);
                }
                None if Instant::now() > deadline => {
                    kill_group(child.id() as i32);
                    let _ = child.wait();
                    return Ok(Vec::new());
                }
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        let output = out.join().unwrap_or_default();
        if exit_code(status) != 0 {
            return Ok(Vec::new());
        }
        Ok(re!(r"(?m)^\s+(\w+\d+): (.+?)\r?$").captures_iter(&output).map(|m| (m[1].to_string(), m[2].to_string())).collect())
    }

    // ---- Loading ---------------------------------------------------------------------------

    fn alive(&self) -> bool {
        self.server.as_ref().is_some_and(|s| s.exited().is_none())
    }

    /// Makes sure `model` is loaded with the current settings, launching the server if needed.
    pub fn ready(&mut self, model: &str, progress: &dyn Fn(&str), cancel: &Cancel, embeddings: bool) -> Result<()> {
        let signature = format!(
            "{model}|{}|{}|{}|{}|{}",
            if embeddings { "True" } else { "False" },
            self.context,
            self.gpu_layers.map(|l| l.to_string()).unwrap_or_default(),
            self.projector,
            runtimes::active()
        );
        if self.alive() && self.loaded == signature {
            return Ok(());
        }
        self.stop();
        if !Path::new(model).is_file() || !text::lower(model).ends_with(".gguf") {
            return Err(Error::InvalidOperation("Choose a model on the Models page first.".into()));
        }
        self.engine.enter(EngineState::Loading, model);
        match self.launch(model, &signature, progress, cancel, embeddings) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.stop();
                self.engine.enter(EngineState::Idle, "");
                Err(e)
            }
        }
    }

    fn launch(&mut self, model: &str, signature: &str, progress: &dyn Fn(&str), cancel: &Cancel, embeddings: bool) -> Result<()> {
        let exe = self.runtime(progress, cancel)?;
        let machine = Machine::current();
        let mut device: Option<String> = None;
        if machine.backend != "cpu" {
            let ids = Models::device_ids(&exe, cancel)?;
            let problem = if ids.is_empty() {
                format!(
                    "{} is not usable by the {} runtime, so models run on the CPU. A graphics driver update may help.",
                    machine.gpu_names(),
                    label(&machine.backend)
                )
            } else {
                String::new()
            };
            *GPU_PROBLEM.lock().unwrap_or_else(|e| e.into_inner()) = problem.clone();
            if !problem.is_empty() {
                progress(&problem);
            }
            device = Some(if ids.is_empty() { "none".into() } else { ids.join(",") });
        }
        let layers = if backend() == "cpu" { None } else { self.gpu_layers };
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let key = random_key()?;
        let mut command = runtime_command(&exe);
        command.args(["-m", model, "--host", "127.0.0.1", "--port", &port.to_string(), "--ctx-size", &self.context.to_string()]);
        command.args(["--parallel", "1", "--alias", "newsroom", "--api-key", &key]);
        if let Some(d) = &device {
            command.args(["--device", d]);
        }
        if let Some(count) = layers {
            command.args(["--n-gpu-layers", &count.to_string()]);
        }
        if embeddings {
            command.arg("--embedding");
            // Respect the pooling the checkpoint was trained with; mean is only a fallback.
            if !gguf::read(model).is_some_and(|g| g.has_pooling) {
                command.args(["--pooling", "mean"]);
            }
        } else if !self.projector.is_empty() {
            if !Path::new(&self.projector).is_file() {
                return Err(Error::Io(std::io::Error::new(std::io::ErrorKind::NotFound, "The selected multimodal projector is missing.")));
            }
            command.args(["--mmproj", &self.projector]);
        }
        self.engine.console.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let mut child = spawn(command).map_err(|e| Error::Io(std::io::Error::other(format!("Could not start the model runtime. {e}"))))?;
        let id = NEXT_SERVER.fetch_add(1, Ordering::SeqCst);
        let server = Server {
            id,
            pid: child.id() as i32,
            exit: Arc::new((Mutex::new(None), Condvar::new())),
            readers: Arc::new((Mutex::new(0), Condvar::new())),
        };
        self.engine.current.store(id, Ordering::SeqCst);
        let pipes: Vec<Box<dyn Read + Send>> = [
            child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
            child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        .collect();
        for pipe in pipes {
            let engine = self.engine.clone();
            let readers = server.readers.clone();
            std::thread::spawn(move || {
                let mut reader = std::io::BufReader::new(pipe);
                let mut line = Vec::new();
                while reader.read_until(b'\n', &mut line).unwrap_or(0) > 0 {
                    let text_ = String::from_utf8_lossy(&line).trim_end_matches(['\n', '\r']).to_string();
                    engine.print(text_);
                    line.clear();
                }
                *readers.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                readers.1.notify_all();
            });
        }
        {
            let engine = self.engine.clone();
            let exit = server.exit.clone();
            std::thread::spawn(move || {
                let code = child.wait().map(exit_code).unwrap_or(-1);
                *exit.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(code);
                exit.1.notify_all();
                if engine.current.load(Ordering::SeqCst) == id && engine.state.lock().unwrap_or_else(|e| e.into_inner()).0 == EngineState::Ready {
                    engine.enter(EngineState::Idle, "");
                }
            });
        }
        self.server = Some(server);
        self.key = key;
        self.endpoint = format!("http://127.0.0.1:{port}");
        progress(&format!("Loading {}", Path::new(model).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        let deadline = Instant::now() + Duration::from_secs(300);
        let timed_out = || Error::Timeout("The model did not load within five minutes.".into());
        loop {
            let Some(server) = &self.server else { break };
            if server.exited().is_some() {
                break;
            }
            cancel.check()?;
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(timed_out());
            }
            let health = self.local.get(format!("{}/health", self.endpoint)).header("Authorization", format!("Bearer {}", self.key)).timeout(left).send();
            if let Ok(r) = health {
                if r.status().is_success() {
                    self.loaded = signature.to_string();
                    self.engine.enter(EngineState::Ready, model);
                    return Ok(());
                }
            }
            let pause = Duration::from_millis(300);
            if Instant::now() + pause > deadline {
                std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
                return Err(timed_out());
            }
            std::thread::sleep(pause);
        }
        // Let the output readers catch the last lines before looking for the reason.
        let code = match &self.server {
            Some(s) => {
                let (lock, cv) = &*s.readers;
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                let _ = cv.wait_timeout_while(guard, Duration::from_secs(1), |n| *n < 2);
                s.exited().unwrap_or(-1)
            }
            None => -1,
        };
        let lines = self.console();
        if let Some(need) = crate::support::from_console(&lines) {
            return Err(crate::updates::too_old(&need));
        }
        let reason = crate::support::reason(&lines);
        Err(Error::Io(std::io::Error::other(format!(
            "The runtime exited ({code}). {}",
            reason.unwrap_or_else(|| "Check model compatibility and available memory.".into())
        ))))
    }

    // ---- Requests --------------------------------------------------------------------------

    fn post(&self, path: &str, body: &Json, cancel: &Cancel) -> Result<std::result::Result<String, (u16, String, String)>> {
        let request = self
            .local
            .post(format!("{}{path}", self.endpoint))
            .header("Authorization", format!("Bearer {}", self.key))
            .header("Content-Type", "application/json; charset=utf-8")
            .body(dotnet_json::compact(body));
        cancellable(cancel, move || {
            let r = request.send().map_err(http_error)?;
            let status = r.status();
            if status.is_success() {
                Ok(Ok(r.text().map_err(http_error)?))
            } else {
                let reason = status.canonical_reason().unwrap_or("").to_string();
                Ok(Err((status.as_u16(), reason, r.text().unwrap_or_default())))
            }
        })
    }

    fn content(body: &str) -> Result<String> {
        let v: serde_json::Value = serde_json::from_str(body)?;
        let content = &v["choices"][0]["message"]["content"];
        if content.is_null() {
            return Err(Error::Other("Object reference not set to an instance of an object.".into()));
        }
        Ok(node_text(content))
    }

    /// One chat completion (`models.md` 1.7). `schema` makes the reply follow a JSON schema.
    pub fn chat(&self, system: &str, prompt: &str, cancel: &Cancel, schema: Option<&Json>, max_tokens: i32) -> Result<String> {
        let messages = Json::Array(vec![
            Json::object().with("role", "system").with("content", system),
            Json::object().with("role", "user").with("content", prompt),
        ]);
        let mut payload = Json::object()
            .with("model", "newsroom")
            .with("messages", messages)
            .with("temperature", 0.15)
            .with("max_tokens", max_tokens)
            .with("chat_template_kwargs", Json::object().with("enable_thinking", false));
        if let Some(schema) = schema {
            payload = payload.with(
                "response_format",
                Json::object().with("type", "json_schema").with("json_schema", Json::object().with("name", "newsroom").with("schema", schema.clone())),
            );
        }
        match self.post("/v1/chat/completions", &payload, cancel)? {
            Ok(body) => Models::content(&body),
            Err((_, _, body)) => Err(Error::Io(std::io::Error::other(format!("Inference failed: {body}")))),
        }
    }

    /// Streams a reply token by token (the model bench).
    pub fn stream(&self, system: &str, prompt: &str, temperature: f64, token: &dyn Fn(&str), cancel: &Cancel) -> Result<Reply> {
        let mut messages = Vec::new();
        if !system.trim().is_empty() {
            messages.push(Json::object().with("role", "system").with("content", system));
        }
        messages.push(Json::object().with("role", "user").with("content", prompt));
        let payload = Json::object()
            .with("model", "newsroom")
            .with("messages", Json::Array(messages))
            .with("temperature", temperature)
            .with("max_tokens", 1024)
            .with("stream", true);
        cancel.check()?;
        let reply = self
            .local
            .post(format!("{}/v1/chat/completions", self.endpoint))
            .header("Authorization", format!("Bearer {}", self.key))
            .header("Content-Type", "application/json; charset=utf-8")
            .body(dotnet_json::compact(&payload))
            .send()
            .map_err(http_error)?;
        if !reply.status().is_success() {
            return Err(Error::Io(std::io::Error::other(format!("Inference failed: {}", reply.text().unwrap_or_default()))));
        }
        let mut reader = std::io::BufReader::new(reply);
        let mut out = String::new();
        let mut started: Option<Instant> = None;
        let mut tokens: i32 = 0;
        let mut speed = 0.0f64;
        let mut raw = Vec::new();
        loop {
            cancel.check()?;
            raw.clear();
            if reader.read_until(b'\n', &mut raw)? == 0 {
                break;
            }
            let line = String::from_utf8_lossy(&raw).trim_end_matches(['\n', '\r']).to_string();
            if !line.starts_with("data: ") || line == "data: [DONE]" {
                continue;
            }
            let chunk: serde_json::Value = serde_json::from_str(&line[6..])?;
            if let Some(t) = chunk.get("timings").filter(|t| !t.is_null()) {
                speed = t.get("predicted_per_second").and_then(|v| v.as_f64()).unwrap_or(0.0);
                tokens = t.get("predicted_n").and_then(|v| v.as_i64()).map(|v| v as i32).unwrap_or(tokens);
            }
            let Some(choices) = chunk.get("choices").and_then(|c| c.as_array()).filter(|c| !c.is_empty()) else { continue };
            let delta = &choices[0]["delta"];
            let mut piece = delta.get("content").filter(|v| !v.is_null()).map(node_text).unwrap_or_default();
            if piece.is_empty() {
                piece = delta.get("reasoning_content").filter(|v| !v.is_null()).map(node_text).unwrap_or_default();
            }
            if piece.is_empty() {
                continue;
            }
            started.get_or_insert_with(Instant::now);
            if speed <= 0.0 {
                tokens += 1;
            }
            out.push_str(&piece);
            token(&piece);
        }
        let elapsed = started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
        if speed == 0.0 && elapsed > 0.0 {
            speed = tokens as f64 / elapsed;
        }
        Ok(Reply { text: out, tokens_per_second: speed, tokens })
    }

    /// Embeds several texts in one request, in order.
    pub fn embed(&self, inputs: &[String], cancel: &Cancel) -> Result<Vec<Vec<f32>>> {
        let payload = Json::object().with("model", "newsroom").with("input", Json::Array(inputs.iter().map(Json::from).collect()));
        let body = match self.post("/v1/embeddings", &payload, cancel)? {
            Ok(b) => b,
            Err((code, reason, _)) => return Err(status_error(code, &reason)),
        };
        let v: serde_json::Value = serde_json::from_str(&body)?;
        let mut rows: Vec<(i64, Vec<f32>)> = v["data"]
            .as_array()
            .ok_or_else(|| Error::InvalidData("The embedding reply has no data.".into()))?
            .iter()
            .map(|d| {
                let index = d.get("index").and_then(|i| i.as_i64()).unwrap_or(0);
                let vector = d["embedding"].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default();
                (index, vector)
            })
            .collect();
        rows.sort_by_key(|r| r.0);
        Ok(rows.into_iter().map(|r| r.1).collect())
    }

    /// Describes a picture or transcribes a WAV recording with the multimodal projector.
    pub fn describe(&self, media_type: &str, data: &[u8], cancel: &Cancel) -> Result<String> {
        if self.projector.is_empty() {
            return Err(Error::InvalidOperation("Select the matching multimodal projector on the Models page.".into()));
        }
        if data.len() > 16 * 1024 * 1024 {
            return Err(Error::Argument("Media input exceeds 16 MiB.".into()));
        }
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(data);
        let audio = media_type == "audio/wav";
        let media = if audio {
            Json::object().with("type", "input_audio").with("input_audio", Json::object().with("data", encoded).with("format", "wav"))
        } else {
            Json::object().with("type", "image_url").with("image_url", Json::object().with("url", format!("data:{media_type};base64,{encoded}")))
        };
        let words = if audio {
            "Transcribe audible speech. Mark uncertain words."
        } else {
            "Describe visible evidence and transcribe legible text. Identify uncertainties."
        };
        let parts = Json::Array(vec![Json::object().with("type", "text").with("text", words), media]);
        let payload = Json::object()
            .with("model", "newsroom")
            .with("messages", Json::Array(vec![Json::object().with("role", "user").with("content", parts)]))
            .with("max_tokens", 900);
        match self.post("/v1/chat/completions", &payload, cancel)? {
            Ok(body) => Models::content(&body),
            Err((code, reason, _)) => Err(status_error(code, &reason)),
        }
    }

    /// Stops the server (its whole process group) and waits up to five seconds for it.
    pub fn stop(&mut self) {
        let Some(server) = self.server.take() else { return };
        self.loaded.clear();
        self.engine.current.store(0, Ordering::SeqCst);
        if server.exited().is_none() {
            kill_group(server.pid);
            let (lock, cv) = &*server.exit;
            let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            let _ = cv.wait_timeout_while(guard, Duration::from_secs(5), |c| c.is_none());
        }
        let _ = server.id;
        self.engine.enter(EngineState::Idle, "");
    }
}

impl Drop for Models {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The projector for a chat model (`models.md` 9.3): the `projector:{model}` setting, where
/// `auto` (the default) means the first `mmproj` file beside the model and "" means none.
pub fn projector_setting(desk: &crate::desk::Desk, model: &str) -> Result<String> {
    let chosen = desk.setting_or(&format!("projector:{model}"), "auto")?;
    if chosen != "auto" {
        return Ok(chosen);
    }
    Ok(Models::projectors_for(model).into_iter().next().unwrap_or_default())
}

// ---- Files ------------------------------------------------------------------------------------

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// A projector: the file name contains `mmproj`.
pub fn is_projector(path: &str) -> bool {
    text::contains_ignore_case(file_name(path), "mmproj")
}

/// Quantization matrices and draft heads ship beside weights but cannot run alone.
pub fn is_helper(path: &str) -> bool {
    re!(r"(?i)^(imatrix|mtp)[-_.]").is_match(file_name(path))
}

/// Standalone weights and the first shard of split weights.
pub fn is_entry(path: &str) -> bool {
    if is_projector(path) || is_helper(path) {
        return false;
    }
    match re!(r"(?i)-(\d{5})-of-\d{5}\.gguf$").captures(path) {
        Some(m) => &m[1] == "00001",
        None => true,
    }
}

/// Every shard path of a split weight (`-00001-of-00003.gguf`), or just the path.
pub fn shards(path: &str) -> Vec<String> {
    match re!(r"(?i)^(.*)-00001-of-(\d{5})\.gguf$").captures(path) {
        Some(m) => {
            let n: usize = m[2].parse().unwrap_or(1);
            (1..=n).map(|i| format!("{}-{i:05}-of-{}.gguf", &m[1], &m[2])).collect()
        }
        None => vec![path.to_string()],
    }
}

/// `*.gguf` files (any case) under a folder, recursively or not. Folders that cannot be read
/// are skipped; symlinked files are listed, symlinked folders are not entered.
fn gguf_files(dir: &Path, recursive: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        let mut folders = Vec::new();
        for e in entries {
            let Ok(kind) = e.file_type() else { continue };
            let path = e.path();
            if kind.is_dir() {
                if recursive {
                    folders.push(path);
                }
                continue;
            }
            if text::lower(&e.file_name().to_string_lossy()).ends_with(".gguf") {
                out.push(path.to_string_lossy().into_owned());
            }
        }
        // Depth first, in name order, as the files come.
        for f in folders.into_iter().rev() {
            stack.push(f);
        }
    }
    out
}

/// Every file and symlink under a folder (not following symlinked folders).
pub(crate) fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(_) => out.push(e.path()),
                Err(_) => {}
            }
        }
    }
    out.sort();
    out
}

/// `Path.GetFullPath`: absolute and normalised, without resolving symlinks.
pub(crate) fn absolute(path: &Path) -> String {
    let base = if path.is_absolute() { PathBuf::new() } else { std::env::current_dir().unwrap_or_default() };
    let mut parts: Vec<String> = Vec::new();
    for c in base.join(path).components() {
        match c {
            std::path::Component::ParentDir => {
                parts.pop();
            }
            std::path::Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            _ => {}
        }
    }
    format!("/{}", parts.join("/"))
}

/// Sorting file names the way .NET `OrderBy` on strings does for ordinary ASCII names.
fn ordinal_culture(a: &str, b: &str) -> std::cmp::Ordering {
    text::lower(a).cmp(&text::lower(b)).then_with(|| b.cmp(a))
}

/// Free bytes for this user on the volume holding `path`, and that volume's mount point.
fn free_space(path: &Path) -> (i64, String) {
    let mut at = PathBuf::from(absolute(path));
    while !at.exists() {
        if !at.pop() {
            break;
        }
    }
    let free = std::ffi::CString::new(at.to_string_lossy().as_bytes())
        .ok()
        .and_then(|c| {
            let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
            // SAFETY: a valid path and an out-structure.
            (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0).then(|| s.f_bavail as i64 * s.f_frsize as i64)
        })
        .unwrap_or(i64::MAX);
    (free, mount_point(&at))
}

/// The mount point holding a path (the deepest `/proc/self/mountinfo` entry that contains it).
fn mount_point(path: &Path) -> String {
    let p = absolute(path);
    let mut best = "/".to_string();
    if let Ok(info) = std::fs::read_to_string("/proc/self/mountinfo") {
        for line in info.lines() {
            let Some(mount) = line.split(' ').nth(4) else { continue };
            let mount = mount.replace("\\040", " ");
            let inside = mount == "/" || p == mount || p.starts_with(&format!("{mount}/"));
            if inside && mount.len() > best.len() {
                best = mount;
            }
        }
    }
    best
}

/// 32 random bytes as upper-case hex (the server's API key).
fn random_key() -> Result<String> {
    let mut b = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(crate::hex_lower(&b).to_ascii_uppercase())
}

/// Unpacks a `.tar.gz` into a folder, keeping modes and symlinks. A damaged archive is
/// [`Error::InvalidData`].
pub(crate) fn untar(archive: &Path, into: &Path, cancel: &Cancel) -> Result<()> {
    cancel.check()?;
    std::fs::create_dir_all(into)?;
    let file = std::fs::File::open(archive)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(std::io::BufReader::new(file)));
    tar.set_preserve_permissions(true);
    tar.set_overwrite(true);
    tar.unpack(into).map_err(|e| {
        let damaged = matches!(e.kind(), std::io::ErrorKind::InvalidData | std::io::ErrorKind::InvalidInput | std::io::ErrorKind::UnexpectedEof)
            || e.to_string().contains("corrupt")
            || e.to_string().contains("invalid");
        if damaged { Error::InvalidData(e.to_string()) } else { Error::Io(e) }
    })
}

/// Resumable, verified download (`models.md` 2.5). An interrupted file keeps a `.part` that the
/// next attempt continues.
pub fn download(url: &str, target: &Path, hash: &str, length: i64, progress: &dyn Fn(i64), cancel: &Cancel) -> Result<()> {
    use sha2::Digest;
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = PathBuf::from(format!("{}.{}.part", target.display(), &hash[..hash.len().min(12)]));
    let verified;
    {
        let mut output = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&part)?;
        // FileShare.None: one download of a file at a time.
        use std::os::fd::AsRawFd;
        // SAFETY: an advisory lock on an open descriptor.
        if unsafe { libc::flock(output.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(Error::Io(std::io::Error::other(format!(
                "The process cannot access the file '{}' because it is being used by another process.",
                part.display()
            ))));
        }
        if output.metadata()?.len() as i64 > length {
            output.set_len(0)?;
        }
        let mut digest = sha2::Sha256::new();
        let mut buffer = vec![0u8; 1 << 18];
        let mut total: i64 = 0;
        loop {
            cancel.check()?;
            let n = output.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            digest.update(&buffer[..n]);
            total += n as i64;
        }
        progress(total);
        if total < length {
            let mut request = downloads()?.get(url);
            if total > 0 {
                request = request.header("Range", format!("bytes={total}-"));
            }
            let reply = cancellable(cancel, move || {
                let r = request.send().map_err(http_error)?;
                match r.status().as_u16() {
                    401 | 403 => Err(Error::Io(std::io::Error::other("This repository is gated and needs a Hugging Face login."))),
                    _ => success(r),
                }
            })?;
            if total > 0 && reply.status() != 206 {
                output.set_len(0)?;
                output.seek(SeekFrom::Start(0))?;
                digest = sha2::Sha256::new();
                total = 0;
            }
            let mut input = reply;
            let mut shown = Instant::now();
            loop {
                cancel.check()?;
                let n = match input.read(&mut buffer) {
                    Ok(n) => n,
                    Err(e)
                        if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock)
                            || e.get_ref().and_then(|x| x.downcast_ref::<reqwest::Error>()).is_some_and(|x| x.is_timeout()) =>
                    {
                        return Err(Error::Io(std::io::Error::other("The download stalled. Start it again to resume.")));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(Error::Io(e)),
                };
                if n == 0 {
                    break;
                }
                output.write_all(&buffer[..n])?;
                digest.update(&buffer[..n]);
                total += n as i64;
                if total > length {
                    break;
                }
                if shown.elapsed() > Duration::from_millis(150) {
                    shown = Instant::now();
                    progress(total);
                }
            }
        }
        if total < length {
            return Err(Error::Io(std::io::Error::other("The connection closed early. Start it again to resume.")));
        }
        output.flush()?;
        verified = total == length && crate::hex_lower(&digest.finalize()).eq_ignore_ascii_case(hash);
    }
    if !verified {
        let _ = std::fs::remove_file(&part);
        return Err(Error::InvalidData("Download failed the integrity check.".into()));
    }
    std::fs::rename(&part, target)?;
    progress(length);
    Ok(())
}

// ---- Search by meaning ------------------------------------------------------------------------

/// The embedding engine for [`crate::semantic`] (C# `Embedder`'s model side): its own
/// llama-server with context 2048, started with `--embedding`.
pub struct ModelsEmbedder {
    root: PathBuf,
    engine: Option<Models>,
}

impl ModelsEmbedder {
    /// An engine whose runtime and library live under `root` (the desk's data folder).
    pub fn new(root: impl AsRef<Path>) -> ModelsEmbedder {
        ModelsEmbedder { root: root.as_ref().to_path_buf(), engine: None }
    }
}

impl Embedder for ModelsEmbedder {
    fn install(&mut self, repo: &str, root: &Path, progress: &dyn Fn(u64, u64), cancel: &Cancel) -> Result<String> {
        let files = Models::files(repo, cancel)?;
        let weight = files.weights.first().ok_or_else(|| Error::InvalidOperation("Sequence contains no elements".into()))?;
        let library = Models::new(root);
        library.install(repo, weight, &|p| progress(p.done.max(0) as u64, p.total.max(0) as u64), cancel)
    }

    fn ready(&mut self, model: &str, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<()> {
        let root = self.root.clone();
        let engine = self.engine.get_or_insert_with(|| {
            let mut m = Models::new(&root);
            m.context = 2048;
            m
        });
        engine.ready(model, progress, cancel, true)
    }

    fn embed(&mut self, texts: &[String], cancel: &Cancel) -> Result<Vec<Vec<f32>>> {
        match &self.engine {
            Some(e) => e.embed(texts, cancel),
            None => Err(Error::InvalidOperation("The search model is not loaded.".into())),
        }
    }
}

/// Re-exported so callers can name the arch without the machine module.
pub use machine::arch;

#[allow(dead_code)]
fn _assert_send() {
    fn is_send<T: Send>() {}
    is_send::<Models>();
    is_send::<ModelsEmbedder>();
    let _: Option<Gguf> = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(fixed(0.25, 1), "0.3");
        assert_eq!(fixed(37.2, 1), "37.2");
        assert_eq!(fixed(1.0, 1), "1.0");
        assert_eq!(fixed(0.04, 1), "0.0");
        assert_eq!(fixed(0.05, 1), "0.1");
        assert_eq!(fixed(9.96, 1), "10.0");
        assert_eq!(fixed(2.5, 0), "3");
        assert_eq!(fixed(1234.5678, 0), "1235");
        assert_eq!(n0(1_234_567), "1,234,567");
        assert_eq!(n0(815), "815");
        assert_eq!(bytes(5 << 30), "5.0 GB");
        assert_eq!(bytes(36 << 20), "36 MB");
        assert_eq!(short(1_500_000), "1.5M");
        assert_eq!(short(2000), "2K");
    }

    /// A local server that honours `Range: bytes=N-` (206) unless `ranges` is false (200).
    fn serve(body: Vec<u8>, ranges: bool, requests: usize) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(requests) {
                let mut stream = stream.unwrap();
                let mut head = Vec::new();
                let mut b = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut b).unwrap() == 1 {
                    head.push(b[0]);
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let from = head.lines().find_map(|l| l.strip_prefix("range: bytes=")).and_then(|r| r.trim_end_matches('-').parse::<usize>().ok());
                let (status, part) = match from {
                    Some(f) if ranges => ("206 Partial Content", &body[f..]),
                    _ => ("200 OK", &body[..]),
                };
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", part.len());
                let _ = stream.write_all(part);
            }
        });
        format!("http://127.0.0.1:{port}/file")
    }

    #[test]
    fn downloads_resume_and_verify() {
        let body: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let hash = crate::sha256_hex(&body);
        let dir = std::env::temp_dir().join(format!("rsn-dl-{}", crate::guid_n()));
        let target = dir.join("w.gguf");
        let part = PathBuf::from(format!("{}.{}.part", target.display(), &hash[..12]));
        let cancel = Cancel::none();
        // Fresh.
        download(&serve(body.clone(), true, 1), &target, &hash, body.len() as i64, &|_| {}, &cancel).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), body);
        assert!(!part.exists());
        // Resumed with a range.
        std::fs::remove_file(&target).unwrap();
        std::fs::write(&part, &body[..4000]).unwrap();
        let first = std::sync::Mutex::new(None);
        download(&serve(body.clone(), true, 1), &target, &hash, body.len() as i64, &|d| { first.lock().unwrap().get_or_insert(d); }, &cancel).unwrap();
        assert_eq!(*first.lock().unwrap(), Some(4000));
        assert_eq!(std::fs::read(&target).unwrap(), body);
        // The server ignores the range: start again.
        std::fs::remove_file(&target).unwrap();
        std::fs::write(&part, &body[..4000]).unwrap();
        download(&serve(body.clone(), false, 1), &target, &hash, body.len() as i64, &|_| {}, &cancel).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), body);
        // A wrong hash fails the integrity check and leaves nothing.
        std::fs::remove_file(&target).unwrap();
        let bad = "0".repeat(64);
        let e = download(&serve(body.clone(), true, 1), &target, &bad, body.len() as i64, &|_| {}, &cancel).unwrap_err();
        assert_eq!(e.to_string(), "Download failed the integrity check.");
        assert!(!target.exists() && !PathBuf::from(format!("{}.000000000000.part", target.display())).exists());
        // A short body is a connection closed early, and the part stays for next time.
        let e = download(&serve(body[..500].to_vec(), true, 1), &target, &hash, body.len() as i64, &|_| {}, &cancel).unwrap_err();
        assert_eq!(e.to_string(), "The connection closed early. Start it again to resume.");
        assert!(part.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names() {
        assert!(is_entry("/a/Qwen3-32B-Q4_K_M-00001-of-00002.gguf"));
        assert!(!is_entry("/a/Qwen3-32B-Q4_K_M-00002-of-00002.gguf"));
        assert!(!is_entry("/a/mmproj-F16.gguf"));
        assert!(!is_entry("/a/imatrix_x.gguf"));
        assert_eq!(shards("/a/x-00001-of-00002.gguf"), vec!["/a/x-00001-of-00002.gguf", "/a/x-00002-of-00002.gguf"]);
        assert!(Models::repo("bartowski/Qwen3-8B-GGUF").is_ok());
        assert!(Models::repo("../etc").is_err());
        assert_eq!(escape_data("a b/ü"), "a%20b%2F%C3%BC");
        let m = Machine::new("cuda", "", "12.8", vec![], vec![]);
        assert_eq!(runtimes::folder(&m), "b12716-cuda-12.8");
        let m = Machine::new("cuda", "", "13.5", vec![], vec![]);
        assert_eq!(runtimes::folder(&m), "b12716-cuda");
    }
}
