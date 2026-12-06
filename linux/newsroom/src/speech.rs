//! Speech models for audio.cpp and how recordings are routed (Speech.cs, `shared/spec/models.md`
//! 1.11 and 2.7): the 41 speech-to-text families, the three picks, `choose`/`pair`/`rank`, the
//! pinned audio.cpp builds for every system, and [`Hearing`], the audio.cpp server run as a child
//! process on a loopback port and killed with the app.

use crate::gguf;
use crate::machine::{self, Machine};
use crate::models::{self, Models, Part, Weight};
use crate::stores::file_name;
use crate::text;
use crate::{Cancel, Error, Result};
use std::collections::VecDeque;
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const REPO: &str = "audio-cpp/audio.cpp-gguf";
pub const REVISION: &str = "680397a54fcb7164b8bbcbb6c124b15f225f0806";

/// GPU memory at which Best results pairs the larger speech model.
pub const ROOMY_GPU: i64 = 12 << 30;

/// audio.cpp families that turn speech into text.
pub const FAMILIES: [&str; 41] = [
    "audio8_asr", "audio_flamingo", "canary_asr", "citrinet_asr", "cohere_asr",
    "confucius4_r2t2", "crisperwhisper", "edda_asr", "firered_audio", "fluid_speech",
    "fun_asr_nano", "gigaam_asr", "granite5asr", "granite_speech5", "haas_asr",
    "higgs_audio_stt", "hviske_asr", "hviske_asr_v6", "index_echo", "kroko_asr",
    "lfm2_audio", "lfm3_audio", "ming3_audio", "moonshine_asr", "moss_transcribe_diarize",
    "nemo_conformer_ctc", "nemotron_asr", "nemotron_transcribe", "niagara_asr", "owsm",
    "owsm_ctc", "parakeet_tdt", "phonon2_asr", "qwen3_asr", "sense_asr",
    "underdog_bark3", "vibeasr", "vibevoice_asr", "vibevoice_asr_streaming",
    "voxtral_realtime", "whistle_asr",
];

/// A speech model the app offers to download (models.md 2.7).
#[derive(Clone, Debug, PartialEq)]
pub struct SpeechPick {
    pub name: &'static str,
    pub file: &'static str,
    pub bytes: i64,
    pub sha: &'static str,
    pub family: &'static str,
    pub languages: &'static str,
    pub licence: &'static str,
}

impl SpeechPick {
    /// The weight to install from [`REPO`] at [`REVISION`].
    pub fn weight(&self) -> Weight {
        Weight { name: self.file.into(), revision: REVISION.into(), parts: vec![Part { name: self.file.into(), bytes: self.bytes, hash: self.sha.into() }] }
    }
}

pub const PARAKEET: SpeechPick = SpeechPick {
    name: "Parakeet TDT 0.6B v3",
    file: "Parakeet-TDT-0.6B-v3-GGUF/parakeet-tdt-0.6b-v3-q8_0.gguf",
    bytes: 915735472,
    sha: "50d4acd0c99b71cd16a8521c3ffc14aa95fc7363b85df8e7cb5dae0c6c5c1b06",
    family: "parakeet_tdt",
    languages: "25 European languages",
    licence: "CC-BY-4.0",
};

pub const QWEN3_ASR: SpeechPick = SpeechPick {
    name: "Qwen3-ASR 1.7B",
    file: "Qwen3-ASR-1.7B-GGUF/qwen3-asr-1.7b-q8_0.gguf",
    bytes: 2473017600,
    sha: "3bc2462eca3a3a8f56abcd860d0943ffdc0546547dde55a9d08589607d6f3936",
    family: "qwen3_asr",
    languages: "52 languages",
    licence: "Apache-2.0",
};

pub const MOONSHINE: SpeechPick = SpeechPick {
    name: "Moonshine Tiny",
    file: "Moonshine-Streaming-GGUF/moonshine-streaming-tiny-q8_0.gguf",
    bytes: 60409088,
    sha: "0f795f14924dbfe40d2ee0e220382c9b23cd9e89064c6ffb97e236d81f1d7020",
    family: "moonshine_asr",
    languages: "English",
    licence: "MIT",
};

pub const PICKS: [SpeechPick; 3] = [PARAKEET, QWEN3_ASR, MOONSHINE];

/// The pick a file is, by its file name.
pub fn pick_for(path: &str) -> Option<&'static SpeechPick> {
    PICKS.iter().find(|p| text::eq_ignore_case(file_name(p.file), file_name(path)))
}

/// A speech model's name for people: the pick's name, else the store's.
pub fn name(path: &str) -> String {
    match pick_for(path) {
        Some(p) => p.name.to_string(),
        None => Models::name(path),
    }
}

/// .NET `StringComparer.Ordinal`: UTF-16 code units.
fn ordinal(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Speech models in the order Automatic tries them: picks first, then by file name.
pub fn rank(paths: &[String]) -> Vec<String> {
    let index = |p: &str| pick_for(p).and_then(|k| PICKS.iter().position(|x| x == k)).unwrap_or(PICKS.len());
    let mut out = paths.to_vec();
    out.sort_by(|a, b| index(a).cmp(&index(b)).then_with(|| text::cmp_ignore_case(file_name(a), file_name(b))).then_with(|| ordinal(a, b)));
    out
}

/// How recordings are read (data.md 14.5). The setting is "" for Automatic, "model" for the
/// investigation model's own audio projector, "off", or the path of a speech model. Route is
/// "audio.cpp", "model" or "none"; the path is the speech model for audio.cpp.
pub fn choose(setting: &str, speech_models: &[String], runtime_available: bool, hearing: bool) -> (String, String) {
    let fallback = if hearing { ("model".to_string(), String::new()) } else { ("none".to_string(), String::new()) };
    match setting {
        "off" => ("none".into(), String::new()),
        "model" => fallback,
        "" if runtime_available && !speech_models.is_empty() => ("audio.cpp".into(), rank(speech_models).remove(0)),
        "" => fallback,
        _ if runtime_available => ("audio.cpp".into(), setting.to_string()),
        _ => fallback,
    }
}

/// The speech model a Recommended tier downloads beside its chat model (ui.md 11.8).
pub fn pair(tier: &str, gpu_memory: i64) -> &'static SpeechPick {
    if tier == "best" && gpu_memory >= ROOMY_GPU { &PICKS[1] } else { &PICKS[0] }
}

/// Memory the speech model takes while transcribing: its file plus a quarter for work buffers.
pub fn memory(file_bytes: i64) -> i64 {
    file_bytes + file_bytes / 4
}

// ---- Builds -------------------------------------------------------------------------------

/// A pinned audio.cpp build for one system, processor and backend; `tag` is the release it
/// comes from (an installed update keeps the pinned build's kind, `updates.md` 5.1).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioBuild {
    pub asset: String,
    pub bytes: i64,
    pub sha: String,
    pub kind: &'static str,
    pub backend: &'static str,
    pub tag: String,
}

impl AudioBuild {
    pub fn url(&self) -> String {
        format!("https://github.com/0xShug0/audio.cpp/releases/download/{}/{}", self.tag, self.asset)
    }

    /// Folder under `{root}/runtime/`.
    pub fn folder(&self) -> String {
        format!("audio-{}-{}", self.tag, self.kind)
    }

    /// `CPU`, `Vulkan` or `Metal`.
    pub fn label(&self) -> &'static str {
        match self.kind {
            "vulkan" => "Vulkan",
            "metal" => "Metal",
            _ => "CPU",
        }
    }
}

pub const VERSION: &str = "v0.9.7";

/// The audio.cpp server's file name on Linux.
pub const SERVER: &str = "audiocpp_server";

fn build(asset: &str, bytes: i64, sha: &str, kind: &'static str, backend: &'static str) -> AudioBuild {
    AudioBuild { asset: asset.into(), bytes, sha: sha.into(), kind, backend, tag: VERSION.into() }
}

/// The build for a system (`windows`, `linux`, `macos`), processor (`x64`, `arm64`) and the
/// llama.cpp backend in use. CUDA machines take the Vulkan build. `None` where audio.cpp has no
/// build: recordings then go to the investigation model. The whole table is kept on every
/// system (checks.md 61.6 reads all of it).
pub fn pick(os: &str, arch: &str, llama_backend: &str) -> Option<AudioBuild> {
    let gpu = llama_backend == "cuda" || llama_backend == "vulkan";
    match (os, arch) {
        ("windows", "x64") if gpu => Some(build("audio-v0.9.7-bin-windows-x64-vulkan-portable.zip", 55515226, "8adbafdc9156f6ed5b5e2d15c9e4ece773f5b21a532ff3e28f106b5e5222ae36", "vulkan", "vulkan")),
        ("windows", "x64") => Some(build("audio-v0.9.7-bin-windows-x64-cpu-portable.zip", 38205663, "d6eb194ad9e009d962ac0274825bb042e12d9db82976ca992d6c27cbc6bd078f", "cpu", "cpu")),
        ("linux", "x64") if gpu => Some(build("audio-v0.9.7-bin-ubuntu-x64-vulkan-portable.tar.gz", 87567326, "31b238ae41289fd72829fd0bf83c0813eef9e4ba99dcb407baf64161875eb91a", "vulkan", "vulkan")),
        ("linux", "x64") => Some(build("audio-v0.9.7-bin-ubuntu-x64-cpu-portable.tar.gz", 73750946, "32b0e038296de3ebc4aff83d8b24d8cea4f620c9a7420cfacf1914895d7027f5", "cpu", "cpu")),
        ("macos", "arm64") => Some(build("audio-v0.9.7-bin-macos-arm64-metal.tar.gz", 42090031, "10a56675e169c68a3c61fbf87d9243e3cb549352e74babc919cdf93ab86f215f", "metal", "metal")),
        ("macos", "x64") => Some(build("audio-v0.9.7-bin-macos-x64-metal.tar.gz", 44567786, "0f9a802e43ac100f62704e50858c2d1373b4e7d4803c0f1f7cbdc3485ae3779c", "metal", "cpu")),
        _ => None,
    }
}

/// The pinned build for this computer.
pub fn pinned() -> Option<AudioBuild> {
    let backend = if models::gpu_problem().is_empty() { Machine::current().backend.clone() } else { "cpu".into() };
    pick("linux", machine::arch(), &backend)
}

static ACTIVE: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

/// The audio.cpp tag in use: the pinned one, or an update the user installed (`updates.md` 5.1).
pub fn active() -> String {
    let a = ACTIVE.read().unwrap_or_else(|e| e.into_inner());
    if a.is_empty() { VERSION.to_string() } else { a.clone() }
}

pub fn set_active(tag: &str) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = tag.to_string();
}

/// The build in use for this computer.
pub fn current() -> Option<AudioBuild> {
    let b = pinned()?;
    let active = active();
    Some(if active != VERSION { AudioBuild { asset: b.asset.replace(VERSION, &active), tag: active, ..b } } else { b })
}

/// Downloads and unpacks a build into `runtime/{folder}`. `progress(done, total)`, `done < 0`
/// while unpacking. Returns the server path.
pub fn install(root: &Path, build: &AudioBuild, url: &str, progress: &dyn Fn(i64, i64), cancel: &Cancel) -> Result<PathBuf> {
    let exe = root.join("runtime").join(build.folder()).join(SERVER);
    if exe.is_file() {
        return Ok(exe);
    }
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let archive = root.join("runtime").join("downloads").join(&build.asset);
    if !archive.exists() {
        models::download(url, &archive, &build.sha, build.bytes, &|d| progress(d, build.bytes), cancel)?;
    }
    progress(-1, build.bytes);
    let stage = PathBuf::from(format!("{}-{}", dir.display(), uuid::Uuid::new_v4().hyphenated()));
    std::fs::create_dir_all(&stage)?;
    let unpacked = (|| -> Result<()> {
        if archive.to_string_lossy().ends_with(".zip") {
            let file = std::fs::File::open(&archive)?;
            zip::ZipArchive::new(file)?.extract(&stage)?;
        } else {
            models::untar(&archive, &stage, cancel)?;
        }
        let servers: Vec<PathBuf> = models::walk(&stage).into_iter().filter(|p| p.file_name().is_some_and(|n| n == SERVER)).collect();
        let server = match servers.len() {
            1 => &servers[0],
            0 => return Err(Error::InvalidOperation("Sequence contains no elements".into())),
            _ => return Err(Error::InvalidOperation("Sequence contains more than one element".into())),
        };
        let home = server.parent().map(Path::to_path_buf).unwrap_or_default();
        if !dir.exists() {
            std::fs::rename(&home, &dir)?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&stage);
    if let Err(e) = unpacked {
        if matches!(e, Error::InvalidData(_)) {
            let _ = std::fs::remove_file(&archive);
        }
        return Err(e);
    }
    let _ = std::fs::remove_file(&archive);
    Ok(exe)
}

/// Arguments that start the server with one speech model (models.md 1.11).
pub fn args(build: &AudioBuild, port: u16, model: &str, family: &str) -> Vec<String> {
    [
        "--host", "127.0.0.1", "--port", &port.to_string(), "--backend", build.backend, "--no-ui", "--model", model, "--family", family, "--model-id", "speech",
        "--task", "asr", "--mode", "offline", "--max-loaded-models", "1",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

// ---- The server ---------------------------------------------------------------------------

type Exit = Arc<(Mutex<Option<i32>>, Condvar)>;

struct Server {
    pid: i32,
    exit: Exit,
    readers: Arc<(Mutex<usize>, Condvar)>,
}

impl Server {
    fn exited(&self) -> Option<i32> {
        *self.exit.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct Shared {
    state: Mutex<(models::EngineState, String)>,
    console: Mutex<VecDeque<String>>,
    changed: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    current: AtomicU64,
}

impl Shared {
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
    fn enter(&self, state: models::EngineState, model: &str) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = (state, model.to_string());
        self.raise();
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// The audio.cpp server, started for an import that has recordings and stopped when it ends.
/// It keeps its own console beside the llama.cpp one (ui.md 11.10).
pub struct Hearing {
    root: PathBuf,
    shared: Arc<Shared>,
    server: Option<Server>,
    loaded: String,
    endpoint: String,
    local: reqwest::blocking::Client,
}

impl Hearing {
    pub fn new(root: impl AsRef<Path>) -> Hearing {
        Hearing {
            root: root.as_ref().to_path_buf(),
            shared: Arc::new(Shared {
                state: Mutex::new((models::EngineState::Idle, String::new())),
                console: Mutex::new(VecDeque::new()),
                changed: Mutex::new(None),
                current: AtomicU64::new(0),
            }),
            server: None,
            loaded: String::new(),
            endpoint: String::new(),
            local: models::local(),
        }
    }

    /// Called from any thread when the state or console changes.
    pub fn on_changed(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.shared.changed.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(f));
    }

    pub fn state(&self) -> models::EngineState {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).0
    }

    pub fn loaded_model(&self) -> String {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).1.clone()
    }

    /// The server's last 400 output lines.
    pub fn console(&self) -> Vec<String> {
        self.shared.console.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }

    fn installation(&self, build: &AudioBuild) -> PathBuf {
        self.root.join("runtime").join(build.folder()).join(SERVER)
    }

    /// Whether this computer's audio.cpp build is already unpacked.
    pub fn runtime_installed(&self) -> bool {
        current().is_some_and(|b| self.installation(&b).is_file())
    }

    /// A handle that reads the state and console while a transcription holds the server.
    pub fn view(&self) -> HearingView {
        HearingView { root: self.root.clone(), shared: self.shared.clone() }
    }

    /// The server executable, downloading and unpacking audio.cpp the first time.
    fn runtime(&self, build: &AudioBuild, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<PathBuf> {
        let exe = self.installation(build);
        if exe.is_file() {
            return Ok(exe);
        }
        // An update whose folder went missing falls back to the pinned build (updates.md 5.1).
        set_active(VERSION);
        let Some(pinned) = pinned() else {
            return Err(Error::InvalidOperation(format!("audio.cpp has no build for Linux {}.", machine::arch())));
        };
        install(
            &self.root,
            &pinned,
            &pinned.url(),
            &|done, total| {
                if done < 0 {
                    progress("Unpacking audio.cpp");
                } else {
                    progress(&format!("Downloading audio.cpp · {}% of {} MB", done * 100 / total.max(1), models::n0(total / 1_000_000)));
                }
            },
            cancel,
        )
    }

    fn alive(&self) -> bool {
        self.server.as_ref().is_some_and(|s| s.exited().is_none())
    }

    /// Starts the server with this speech model, downloading audio.cpp the first time.
    pub fn ready(&mut self, model: &str, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<()> {
        if self.alive() && self.loaded == format!("{model}|{}", active()) {
            return Ok(());
        }
        self.stop();
        let Some(build) = current() else {
            return Err(Error::InvalidOperation(format!("audio.cpp has no build for Linux {}.", machine::arch())));
        };
        let family = match gguf::read(model) {
            Some(g) if g.is_speech() => g.family,
            _ => return Err(Error::InvalidOperation("This file is not a speech model audio.cpp can run.".into())),
        };
        self.shared.enter(models::EngineState::Loading, model);
        match self.launch(&build, model, &family, progress, cancel) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.stop();
                self.shared.enter(models::EngineState::Idle, "");
                Err(e)
            }
        }
    }

    fn launch(&mut self, build: &AudioBuild, model: &str, family: &str, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<()> {
        let exe = self.runtime(build, progress, cancel)?;
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let mut command = models::runtime_command(&exe);
        command.args(args(build, port, model, family));
        self.shared.console.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let mut child = models::spawn(command).map_err(|e| Error::Io(std::io::Error::other(format!("Could not start audio.cpp. {e}"))))?;
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let server = Server { pid: child.id() as i32, exit: Arc::new((Mutex::new(None), Condvar::new())), readers: Arc::new((Mutex::new(0), Condvar::new())) };
        self.shared.current.store(id, Ordering::SeqCst);
        let pipes: Vec<Box<dyn Read + Send>> = [
            child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
            child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        .collect();
        for pipe in pipes {
            let shared = self.shared.clone();
            let readers = server.readers.clone();
            std::thread::spawn(move || {
                let mut reader = std::io::BufReader::new(pipe);
                let mut line = Vec::new();
                while reader.read_until(b'\n', &mut line).unwrap_or(0) > 0 {
                    shared.print(String::from_utf8_lossy(&line).trim_end_matches(['\n', '\r']).to_string());
                    line.clear();
                }
                *readers.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                readers.1.notify_all();
            });
        }
        {
            let shared = self.shared.clone();
            let exit = server.exit.clone();
            std::thread::spawn(move || {
                let code = child.wait().map(models::exit_code).unwrap_or(-1);
                *exit.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(code);
                exit.1.notify_all();
                if shared.current.load(Ordering::SeqCst) == id && shared.state.lock().unwrap_or_else(|e| e.into_inner()).0 == models::EngineState::Ready {
                    shared.enter(models::EngineState::Idle, "");
                }
            });
        }
        self.server = Some(server);
        self.endpoint = format!("http://127.0.0.1:{port}");
        progress(&format!("Loading {}", name(model)));
        let deadline = Instant::now() + Duration::from_secs(300);
        let timed_out = || Error::Timeout("The speech model did not load within five minutes.".into());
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
            if let Ok(r) = self.local.get(format!("{}/health", self.endpoint)).timeout(left).send() {
                if r.status().is_success() {
                    self.loaded = format!("{model}|{}", active());
                    self.shared.enter(models::EngineState::Ready, model);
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
        let code = match &self.server {
            Some(s) => {
                let (lock, cv) = &*s.readers;
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                let _ = cv.wait_timeout_while(guard, Duration::from_secs(1), |n| *n < 2);
                s.exited().unwrap_or(-1)
            }
            None => -1,
        };
        let reason = self.console().into_iter().rev().find(|l| text::contains_ignore_case(l, "error"));
        Err(Error::Io(std::io::Error::other(format!(
            "audio.cpp exited ({code}). {}",
            reason.unwrap_or_else(|| "Check the speech model and available memory.".into())
        ))))
    }

    /// Writes out one 16 kHz mono WAV piece.
    pub fn transcribe(&self, wav: &[u8], cancel: &Cancel) -> Result<String> {
        if self.state() != models::EngineState::Ready {
            return Err(Error::InvalidOperation("The speech model is not loaded.".into()));
        }
        cancel.check()?;
        let boundary = format!("----rsn{}", crate::guid_n());
        let mut body: Vec<u8> = Vec::new();
        body.extend(format!("--{boundary}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Disposition: form-data; name=model\r\n\r\nspeech\r\n").as_bytes());
        body.extend(format!("--{boundary}\r\nContent-Type: audio/wav\r\nContent-Disposition: form-data; name=file; filename=piece.wav; filename*=utf-8''piece.wav\r\n\r\n").as_bytes());
        body.extend(wav);
        body.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
        let reply = self
            .local
            .post(format!("{}/v1/audio/transcriptions", self.endpoint))
            .header("Content-Type", format!("multipart/form-data; boundary=\"{boundary}\""))
            .body(body)
            .send()
            .map_err(|e| Error::http(e.to_string()))?;
        let ok = reply.status().is_success();
        let text_ = reply.text().map_err(|e| Error::http(e.to_string()))?;
        if !ok {
            return Err(Error::Io(std::io::Error::other(format!("Transcription failed: {text_}"))));
        }
        let v: serde_json::Value = serde_json::from_str(&text_)?;
        Ok(match v.get("text") {
            Some(serde_json::Value::String(s)) => s.trim().to_string(),
            Some(serde_json::Value::Null) | None => String::new(),
            Some(other) => other.to_string().trim().to_string(),
        })
    }

    /// Stops the server (its whole process group) and waits up to five seconds for it.
    pub fn stop(&mut self) {
        let server = self.server.take();
        self.loaded.clear();
        if let Some(server) = server {
            self.shared.current.store(0, Ordering::SeqCst);
            if server.exited().is_none() {
                models::kill_group(server.pid);
                let (lock, cv) = &*server.exit;
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                let _ = cv.wait_timeout_while(guard, Duration::from_secs(5), |c| c.is_none());
            }
        }
        if self.state() != models::EngineState::Idle {
            self.shared.enter(models::EngineState::Idle, "");
        }
    }
}

/// What the interface reads of a [`Hearing`] without waiting for it.
#[derive(Clone)]
pub struct HearingView {
    root: PathBuf,
    shared: Arc<Shared>,
}

impl HearingView {
    pub fn state(&self) -> models::EngineState {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).0
    }

    pub fn console(&self) -> Vec<String> {
        self.shared.console.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }

    pub fn runtime_installed(&self) -> bool {
        current().is_some_and(|b| self.root.join("runtime").join(b.folder()).join(SERVER).is_file())
    }
}

impl Drop for Hearing {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks() {
        let r = rank(&["x/zeta.gguf".into(), "y/moonshine-streaming-tiny-q8_0.gguf".into(), "w/Alpha.gguf".into(), "z/parakeet-tdt-0.6b-v3-q8_0.gguf".into()]);
        assert_eq!(r.join(" "), "z/parakeet-tdt-0.6b-v3-q8_0.gguf y/moonshine-streaming-tiny-q8_0.gguf w/Alpha.gguf x/zeta.gguf");
    }
}
