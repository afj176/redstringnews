//! Where Ollama, LM Studio, Hugging Face and Unsloth keep their models, and how each lays them
//! out (Stores.cs, `shared/spec/models.md` 2.6). Files are read where they are; nothing here
//! writes, copies or moves a model.
//!
//! Paths are compared exactly on Linux (2.6.6); sorting is .NET `OrdinalIgnoreCase`
//! ([`text::cmp_ignore_case`]).

use crate::gguf::LocalModel;
use crate::models::{self, Models};
use crate::text::{self, re};
use crate::{Cancel, Result};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// Who keeps the models in a place. The order is the order places are shown and read in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PlaceKind {
    Ollama,
    LMStudio,
    HuggingFace,
    Unsloth,
    Library,
    Folder,
    Imported,
}

impl PlaceKind {
    /// The enum name, as .NET's `ToString()` writes it.
    pub fn key(self) -> &'static str {
        match self {
            PlaceKind::Ollama => "Ollama",
            PlaceKind::LMStudio => "LMStudio",
            PlaceKind::HuggingFace => "HuggingFace",
            PlaceKind::Unsloth => "Unsloth",
            PlaceKind::Library => "Library",
            PlaceKind::Folder => "Folder",
            PlaceKind::Imported => "Imported",
        }
    }

    /// `Enum.TryParse` (case-sensitive, as the Windows code calls it).
    pub fn parse(s: &str) -> Option<PlaceKind> {
        Some(match s {
            "Ollama" => PlaceKind::Ollama,
            "LMStudio" => PlaceKind::LMStudio,
            "HuggingFace" => PlaceKind::HuggingFace,
            "Unsloth" => PlaceKind::Unsloth,
            "Library" => PlaceKind::Library,
            "Folder" => PlaceKind::Folder,
            "Imported" => PlaceKind::Imported,
            _ => return None,
        })
    }

    /// The origin line under a model (ui.md 11.9).
    pub fn origin(self) -> &'static str {
        match self {
            PlaceKind::Ollama => "Ollama",
            PlaceKind::LMStudio => "LM Studio",
            PlaceKind::HuggingFace => "Hugging Face cache",
            PlaceKind::Unsloth => "Unsloth",
            PlaceKind::Library => "Downloaded",
            PlaceKind::Imported => "Imported",
            PlaceKind::Folder => "Added folder",
        }
    }
}

/// A folder that holds models. Auto places are found; the others were added by hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub kind: PlaceKind,
    pub path: String,
    pub auto: bool,
    pub why: String,
}

impl Place {
    pub fn new(kind: PlaceKind, path: impl Into<String>, auto: bool, why: impl Into<String>) -> Place {
        Place { kind, path: path.into(), auto, why: why.into() }
    }

    pub fn name(&self) -> String {
        match self.kind {
            PlaceKind::Ollama => "Ollama".into(),
            PlaceKind::LMStudio => "LM Studio".into(),
            PlaceKind::HuggingFace => "Hugging Face".into(),
            PlaceKind::Unsloth => "Unsloth".into(),
            PlaceKind::Library => "Red String".into(),
            PlaceKind::Imported => "Files you chose".into(),
            PlaceKind::Folder => self.path.clone(),
        }
    }

    /// The origin line under a model (ui.md 11.9).
    pub fn origin(&self) -> &'static str {
        self.kind.origin()
    }
}

/// A model file as a store lists it, before its header is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreFile {
    pub path: String,
    pub title: String,
    pub publisher: String,
    pub projectors: Vec<String>,
    pub kind: PlaceKind,
}

/// A folder with GGUF files that belongs to no app, seen while sweeping a drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub path: String,
    pub files: i32,
    pub bytes: i64,
}

/// A time limit for reading one place. `expired` is set when reading stopped early.
pub struct Budget {
    start: Instant,
    limit: Duration,
    expired: Cell<bool>,
}

impl Budget {
    pub fn new(limit: Duration) -> Budget {
        Budget { start: Instant::now(), limit, expired: Cell::new(false) }
    }

    pub fn over(&self) -> bool {
        if self.start.elapsed() > self.limit {
            self.expired.set(true);
        }
        self.expired.get()
    }

    pub fn expired(&self) -> bool {
        self.expired.get()
    }
}

/// What one sweep of a drive or home folder turned up.
#[derive(Clone, Debug, PartialEq)]
pub struct Swept {
    pub root: String,
    pub places: Vec<Place>,
    pub suggestions: Vec<Suggestion>,
    pub folders: i32,
    pub complete: bool,
}

pub const SWEEP_DEPTH: usize = 4;
pub const FOLDER_DEPTH: usize = 6;
pub const STORE_DEPTH: usize = 6;

/// Folder names a drive sweep never enters (compared ignoring case).
pub const SKIPPED: [&str; 34] = [
    "Windows", "Program Files", "Program Files (x86)", "ProgramData", "$Recycle.Bin",
    "$WinREAgent", "System Volume Information", "Recovery", "PerfLogs", "AppData",
    "node_modules", "__pycache__", "site-packages", "venv", "Library", "System",
    "Applications", "private", "proc", "sys", "dev", "run", "snap", "boot", "etc", "usr",
    "bin", "sbin", "lib", "lib32", "lib64", "var", "tmp", "lost+found",
];

/// Hidden folders a sweep still enters, because apps keep models in them.
pub const HIDDEN_ALLOWED: [&str; 7] = [".ollama", ".lmstudio", ".cache", ".unsloth", "huggingface", "hub", "lm-studio"];

/// Where Linux packages put Ollama's service user's models.
pub const SYSTEM_OLLAMA: [&str; 4] = ["/usr/share/ollama/.ollama/models", "/var/lib/ollama/.ollama/models", "/var/lib/ollama/models", "/var/lib/ollama"];

/// `Path.Combine`: a part that starts with `/` starts over.
pub fn join(a: &str, rest: &[&str]) -> String {
    let mut out = a.to_string();
    for r in rest {
        if r.starts_with('/') || out.is_empty() {
            out = r.to_string();
        } else if out.ends_with('/') {
            out.push_str(r);
        } else {
            out.push('/');
            out.push_str(r);
        }
    }
    out
}

/// The last path segment (`Path.GetFileName`).
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_dir(path: &str) -> bool {
    !path.is_empty() && Path::new(path).is_dir()
}

fn is_file(path: &str) -> bool {
    !path.is_empty() && Path::new(path).is_file()
}

fn env_value(env: &dyn Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    let v = env(name)?;
    let v = v.trim().trim_matches(['"', '\'']);
    if v.is_empty() { None } else { Some(v.to_string()) }
}

/// The places each app keeps models in by default, by environment variable, or by its own
/// settings, that exist on this computer. Order: Ollama, LM Studio, Hugging Face, Unsloth.
/// `system` is [`SYSTEM_OLLAMA`] in the app.
pub fn known(env: &dyn Fn(&str) -> Option<String>, home: &str, system: &[&str]) -> Vec<Place> {
    let mut all: Vec<Place> = Vec::new();
    if let Some(om) = env_value(env, "OLLAMA_MODELS") {
        all.push(Place::new(PlaceKind::Ollama, om, true, "OLLAMA_MODELS"));
    }
    all.push(Place::new(PlaceKind::Ollama, join(home, &[".ollama", "models"]), true, "default"));
    for s in system {
        all.push(Place::new(PlaceKind::Ollama, *s, true, "system"));
    }
    for lms in lm_studio_homes(home) {
        match lm_studio_downloads(&lms) {
            Some(custom) => all.push(Place::new(PlaceKind::LMStudio, custom, true, "LM Studio settings")),
            None => all.push(Place::new(PlaceKind::LMStudio, join(&lms, &["models"]), true, "default")),
        }
    }
    if let Some(v) = env_value(env, "HF_HUB_CACHE") {
        all.push(Place::new(PlaceKind::HuggingFace, v, true, "HF_HUB_CACHE"));
    }
    if let Some(v) = env_value(env, "HUGGINGFACE_HUB_CACHE") {
        all.push(Place::new(PlaceKind::HuggingFace, v, true, "HUGGINGFACE_HUB_CACHE"));
    }
    if let Some(v) = env_value(env, "HF_HOME") {
        all.push(Place::new(PlaceKind::HuggingFace, join(&v, &["hub"]), true, "HF_HOME"));
    }
    if let Some(v) = env_value(env, "XDG_CACHE_HOME") {
        all.push(Place::new(PlaceKind::HuggingFace, join(&v, &["huggingface", "hub"]), true, "XDG_CACHE_HOME"));
    }
    all.push(Place::new(PlaceKind::HuggingFace, join(home, &[".cache", "huggingface", "hub"]), true, "default"));
    if let Some(v) = env_value(env, "LLAMA_CACHE") {
        all.push(Place::new(PlaceKind::HuggingFace, v, true, "LLAMA_CACHE"));
    }
    let studio = env_value(env, "UNSLOTH_STUDIO_HOME")
        .or_else(|| env_value(env, "STUDIO_HOME"))
        .or_else(|| env_value(env, "UNSLOTH_HOME").map(|h| join(&h, &["studio"])))
        .unwrap_or_else(|| join(home, &[".unsloth", "studio"]));
    all.push(Place::new(PlaceKind::Unsloth, join(&studio, &["exports"]), true, "Unsloth Studio"));
    all.push(Place::new(PlaceKind::Unsloth, join(&studio, &["outputs"]), true, "Unsloth Studio"));
    all.push(Place::new(PlaceKind::Unsloth, join(&studio, &["cache", "huggingface", "hub"]), true, "Unsloth Studio"));
    distinct(all.into_iter().filter(|p| is_dir(&p.path) && (p.kind != PlaceKind::Ollama || is_ollama(&p.path))))
}

/// Places without repeats (2.6.6): a path listed twice keeps its first entry.
pub fn distinct(places: impl IntoIterator<Item = Place>) -> Vec<Place> {
    let mut seen = std::collections::HashSet::new();
    places.into_iter().filter(|p| seen.insert(norm(&p.path))).collect()
}

/// `Path.TrimEndingDirectorySeparator(Path.GetFullPath(path))`: absolute, `.` and `..` folded,
/// no trailing separator, links not resolved.
pub fn norm(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    models::absolute(Path::new(path))
}

/// `File.ReadAllText`: BOM-aware, `None` when unreadable.
fn read_text(path: &str) -> Option<String> {
    std::fs::read(path).ok().map(|b| crate::imports::decode_text(&b))
}

/// LM Studio's home folders: the one its pointer file names, then its old and new defaults.
pub fn lm_studio_homes(home: &str) -> Vec<String> {
    let mut homes = Vec::new();
    let pointer = join(home, &[".lmstudio-home-pointer"]);
    if is_file(&pointer) {
        if let Some(t) = read_text(&pointer) {
            let named = t.trim().trim_start_matches('\u{feff}').trim().to_string();
            if !named.is_empty() {
                homes.push(named);
            }
        }
    }
    homes.push(join(home, &[".cache", "lm-studio"]));
    homes.push(join(home, &[".lmstudio"]));
    let mut seen = std::collections::HashSet::new();
    homes.into_iter().filter(|h| is_dir(h)).filter(|h| seen.insert(h.clone())).collect()
}

/// The downloads folder LM Studio's settings name, if any.
pub fn lm_studio_downloads(lm_home: &str) -> Option<String> {
    let file = join(lm_home, &["settings.json"]);
    if !is_file(&file) {
        return None;
    }
    let t = read_text(&file)?;
    let v: serde_json::Value = serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()?;
    let folder = v.as_object()?.get("downloadsFolder")?.as_str()?.trim();
    if folder.is_empty() { None } else { Some(folder.to_string()) }
}

pub fn is_ollama(dir: &str) -> bool {
    is_dir(&join(dir, &["blobs"])) && (is_dir(&join(dir, &["manifests"])) || is_dir(&join(dir, &["manifests-v2"])))
}

fn is_hub(dir: &str) -> bool {
    children(dir).iter().any(|c| file_name(c).starts_with("models--"))
}

// ---- Reading a place ---------------------------------------------------------------------

/// The model files in a place, sorted by path (ordinal, ignoring case). Every folder walked is
/// added to `dirs` with its last-write time, so a later look can tell whether anything changed.
pub fn read(place: &Place, dirs: &mut HashMap<String, i64>, budget: Option<&Budget>) -> Vec<StoreFile> {
    if !is_dir(&place.path) {
        return Vec::new();
    }
    match place.kind {
        PlaceKind::Ollama => ollama(&place.path, dirs),
        PlaceKind::HuggingFace => hub(&place.path, dirs, false),
        PlaceKind::Unsloth if is_hub(&place.path) => hub(&place.path, dirs, true),
        PlaceKind::LMStudio | PlaceKind::Library => files(place, STORE_DEPTH, dirs, budget, true),
        PlaceKind::Unsloth => files(place, STORE_DEPTH, dirs, budget, false),
        _ => files(place, FOLDER_DEPTH, dirs, budget, false),
    }
}

fn unix_ms(t: std::time::SystemTime) -> i64 {
    match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(e) => -(e.duration().as_millis() as i64),
    }
}

/// A folder's last-write time in Unix milliseconds; 0 when it cannot be read.
pub fn stamp(path: &str) -> i64 {
    std::fs::metadata(path).and_then(|m| m.modified()).map(unix_ms).unwrap_or(0)
}

/// A file's last-write time in Unix milliseconds, following links.
pub fn file_stamp(path: &str) -> std::io::Result<i64> {
    Ok(unix_ms(std::fs::metadata(path)?.modified()?))
}

/// A file's size, following links.
pub fn file_size(path: &str) -> std::io::Result<i64> {
    Ok(std::fs::metadata(path)?.len() as i64)
}

/// Subfolders (links to folders included, as `Directory.EnumerateDirectories` lists them).
fn children(dir: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| match e.file_type() {
            Ok(t) if t.is_dir() => true,
            Ok(t) if t.is_symlink() => e.path().is_dir(),
            _ => false,
        })
        .map(|e| join(dir, &[&e.file_name().to_string_lossy()]))
        .collect()
}

/// `*.gguf` files (any case) in a folder, links to files included.
fn ggufs(dir: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| text::lower(&e.file_name().to_string_lossy()).ends_with(".gguf"))
        .filter(|e| match e.file_type() {
            Ok(t) if t.is_file() => true,
            Ok(t) if t.is_symlink() => e.path().is_file(),
            _ => false,
        })
        .map(|e| join(dir, &[&e.file_name().to_string_lossy()]))
        .collect()
}

/// Every `*.gguf` at most `depth` folders below `root`.
fn walk(root: &str, depth: usize, dirs: &mut HashMap<String, i64>, budget: Option<&Budget>) -> Vec<String> {
    fn visit(dir: &str, level: usize, depth: usize, dirs: &mut HashMap<String, i64>, budget: Option<&Budget>, files: &mut Vec<String>) {
        if budget.is_some_and(Budget::over) {
            return;
        }
        dirs.insert(dir.to_string(), stamp(dir));
        files.extend(ggufs(dir));
        if level >= depth {
            return;
        }
        for child in children(dir) {
            if text::upper(file_name(&child)).starts_with(".UNSLOTH_GGUF_CONVERT_") {
                continue;
            }
            visit(&child, level + 1, depth, dirs, budget, files);
        }
    }
    let mut files = Vec::new();
    visit(root, 0, depth, dirs, budget, &mut files);
    files
}

fn sort_ci(list: &mut [String]) {
    list.sort_by(|a, b| text::cmp_ignore_case(a, b));
}

fn files(place: &Place, depth: usize, dirs: &mut HashMap<String, i64>, budget: Option<&Budget>, publisher: bool) -> Vec<StoreFile> {
    let mut found: Vec<String> = walk(&place.path, depth, dirs, budget).into_iter().filter(|f| models::is_entry(f)).collect();
    sort_ci(&mut found);
    let root = place.path.trim_end_matches('/');
    found
        .into_iter()
        .map(|f| {
            let rel = f.strip_prefix(root).unwrap_or(&f).trim_start_matches('/');
            let parts: Vec<&str> = rel.split(['\\', '/']).collect();
            let mut who = if publisher && parts.len() > 1 { parts[0].to_string() } else { String::new() };
            if place.kind == PlaceKind::Library {
                who = who.split('_').next().unwrap_or("").to_string();
            }
            StoreFile { title: LocalModel::clean(&f), publisher: who, projectors: Models::projectors_for(&f), kind: place.kind, path: f }
        })
        .collect()
}

/// A Hugging Face hub cache: `models--{org}--{name}/snapshots/{rev}/…/*.gguf`.
pub fn hub(hub: &str, dirs: &mut HashMap<String, i64>, unsloth: bool) -> Vec<StoreFile> {
    let mut found = Vec::new();
    dirs.insert(hub.to_string(), stamp(hub));
    let mut repos = children(hub);
    sort_ci(&mut repos);
    for repo in repos {
        let Some(m) = re!(r"^models--([^\\/]+?)--(.+)$").captures(file_name(&repo)) else { continue };
        let org = m[1].to_string();
        let snapshots = join(&repo, &["snapshots"]);
        dirs.insert(repo.clone(), stamp(&repo));
        if !is_dir(&snapshots) {
            continue;
        }
        let mut list: Vec<String> = walk(&snapshots, 5, dirs, None).into_iter().filter(|f| models::is_entry(f)).collect();
        sort_ci(&mut list);
        for file in list {
            found.push(StoreFile {
                title: LocalModel::clean(&file),
                publisher: org.clone(),
                projectors: Models::projectors_for(&file),
                kind: if unsloth || text::eq_ignore_case(&org, "unsloth") { PlaceKind::Unsloth } else { PlaceKind::HuggingFace },
                path: file,
            });
        }
    }
    found
}

// ---- Ollama ------------------------------------------------------------------------------

const MODEL_LAYER: &str = "application/vnd.ollama.image.model";
const PROJECTOR_LAYER: &str = "application/vnd.ollama.image.projector";
const TENSOR_LAYER: &str = "application/vnd.ollama.image.tensor";
const LIST_TYPE: &str = "application/vnd.ollama.manifest.list.v2+json";

pub fn blob_path(models: &str, digest: &str) -> String {
    join(models, &["blobs", &digest.replace(':', "-")])
}

fn json(path: &str) -> Option<serde_json::Map<String, serde_json::Value>> {
    if !is_file(path) {
        return None;
    }
    match serde_json::from_str::<serde_json::Value>(&read_text(path)?).ok()? {
        serde_json::Value::Object(o) => Some(o),
        _ => None,
    }
}

fn str_of(v: Option<&serde_json::Value>) -> &str {
    v.and_then(|v| v.as_str()).unwrap_or("")
}

/// `Uri.UnescapeDataString`: `%XX` sequences decoded; what does not decode stays as it was.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(v) = hex {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// Models named by Ollama's manifests (both the `manifests` and `manifests-v2` trees), each
/// pointing at its GGUF weight blob. Safetensors models, cloud models and split weights are skipped.
pub fn ollama(models: &str, dirs: &mut HashMap<String, i64>) -> Vec<StoreFile> {
    let mut named: Vec<(String, String, String, Vec<String>)> = Vec::new();
    for tree in ["manifests-v2", "manifests"] {
        let top = join(models, &[tree]);
        if !is_dir(&top) {
            continue;
        }
        dirs.insert(top.clone(), stamp(&top));
        let mut hosts = children(&top);
        sort_ci(&mut hosts);
        for host in hosts {
            dirs.insert(host.clone(), stamp(&host));
            let mut spaces = children(&host);
            sort_ci(&mut spaces);
            for ns in spaces {
                dirs.insert(ns.clone(), stamp(&ns));
                let mut names = children(&ns);
                sort_ci(&mut names);
                for model in names {
                    dirs.insert(model.clone(), stamp(&model));
                    let Ok(entries) = std::fs::read_dir(&model) else { continue };
                    let mut tags: Vec<String> = entries
                        .flatten()
                        .filter(|e| e.path().is_file())
                        .map(|e| join(&model, &[&e.file_name().to_string_lossy()]))
                        .collect();
                    sort_ci(&mut tags);
                    for tag in tags {
                        let host_name = unescape(file_name(&host));
                        let space = file_name(&ns);
                        let name = format!(
                            "{}{}{}:{}",
                            if host_name == "registry.ollama.ai" || host_name == "ollama.com" { String::new() } else { format!("{host_name}/") },
                            if space == "library" { String::new() } else { format!("{space}/") },
                            file_name(&model),
                            file_name(&tag)
                        );
                        if let Some((blob, projectors)) = manifest(models, &tag) {
                            named.push((name, if space == "library" { String::new() } else { space.to_string() }, blob, projectors));
                        }
                    }
                }
            }
        }
    }
    named.sort_by(|a, b| text::cmp_ignore_case(&a.0, &b.0));
    let mut by_name = std::collections::HashSet::new();
    let mut by_blob = std::collections::HashSet::new();
    named
        .into_iter()
        .filter(|n| by_name.insert(n.0.clone()) && by_blob.insert(n.2.clone()))
        .map(|(name, publisher, blob, projectors)| StoreFile { path: blob, title: name, publisher, projectors, kind: PlaceKind::Ollama })
        .collect()
}

/// The GGUF weight and projectors a manifest points at, or `None` when it has no usable GGUF.
pub fn manifest(models: &str, file: &str) -> Option<(String, Vec<String>)> {
    let mut m = json(file)?;
    if str_of(m.get("mediaType")) == LIST_TYPE {
        let mut chosen = None;
        if let Some(list) = m.get("manifests").and_then(|v| v.as_array()) {
            for child in list {
                let Some(c) = child.as_object() else { continue };
                let format = str_of(c.get("format"));
                let runner = str_of(c.get("runner"));
                if format != "gguf" && runner != "llamacpp" && runner != "ggml" {
                    continue;
                }
                chosen = if c.get("layers").is_some_and(|l| l.is_array()) { Some(c.clone()) } else { json(&blob_path(models, str_of(c.get("digest")))) };
                if chosen.is_some() {
                    break;
                }
            }
        }
        m = chosen?;
    }
    if str_of(m.get("format")) == "safetensors" {
        return None;
    }
    let layers: Vec<&serde_json::Map<String, serde_json::Value>> =
        m.get("layers").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|l| l.as_object()).collect()).unwrap_or_default();
    if layers.iter().any(|l| str_of(l.get("mediaType")) == TENSOR_LAYER) {
        return None;
    }
    let weights: Vec<_> = layers.iter().filter(|l| str_of(l.get("mediaType")) == MODEL_LAYER).collect();
    if weights.len() != 1 {
        return None;
    }
    if let Some(config) = m.get("config").and_then(|c| c.as_object()) {
        if let Some(cfg) = json(&blob_path(models, str_of(config.get("digest")))) {
            if !str_of(cfg.get("remote_host")).is_empty() || !str_of(cfg.get("remote_model")).is_empty() {
                return None;
            }
            if str_of(cfg.get("model_format")) == "safetensors" {
                return None;
            }
        }
    }
    let digest = str_of(weights[0].get("digest")).replace(':', "-");
    if !re!(r"^sha256-[0-9a-f]{64}$").is_match(&digest) {
        return None;
    }
    let blob = blob_path(models, &digest);
    if !is_gguf(&blob) {
        return None;
    }
    let projectors = layers
        .iter()
        .filter(|l| str_of(l.get("mediaType")) == PROJECTOR_LAYER)
        .map(|l| blob_path(models, str_of(l.get("digest"))))
        .filter(|p| is_file(p))
        .collect();
    Some((blob, projectors))
}

pub fn is_gguf(path: &str) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && &magic == b"GGUF"
}

// ---- Sweeping a drive --------------------------------------------------------------------

/// The roots a sweep reads on Linux, in order: home, then the mount points under
/// `/media/{user}`, `/run/media/{user}` and `/mnt` (2.6.4). Drives the editor added come after.
pub fn sweep_roots(home: &str, user: &str, drives: &[String]) -> Vec<String> {
    let mut roots = vec![home.to_string()];
    for base in [format!("/media/{user}"), format!("/run/media/{user}"), "/mnt".to_string()] {
        let mut mounts: Vec<String> = children(&base).into_iter().filter(|c| std::fs::symlink_metadata(c).is_ok_and(|m| m.is_dir())).collect();
        sort_ci(&mut mounts);
        roots.extend(mounts);
    }
    roots.extend(drives.iter().map(|d| d.trim().to_string()).filter(|d| !d.is_empty()));
    let mut seen = std::collections::HashSet::new();
    roots.into_iter().filter(|r| !r.is_empty() && seen.insert(norm(r))).collect()
}

/// Looks through `root`, at most `depth` folders deep, for the folders apps keep models in, and
/// for folders of GGUF files that belong to no app. System, code and hidden folders are
/// skipped, and links are not followed. Stops early, with `complete` false, when the budget
/// runs out.
pub fn sweep(root: &str, depth: usize, cancel: &Cancel, budget: Option<&Budget>, folders: Option<&dyn Fn(i32)>) -> Result<Swept> {
    struct State<'a> {
        places: Vec<Place>,
        suggestions: Vec<Suggestion>,
        count: i32,
        complete: bool,
        why: String,
        depth: usize,
        cancel: &'a Cancel,
        budget: Option<&'a Budget>,
        folders: Option<&'a dyn Fn(i32)>,
    }
    fn visit(s: &mut State, dir: &str, level: usize) -> Result<()> {
        s.cancel.check()?;
        if s.budget.is_some_and(Budget::over) {
            s.complete = false;
            return Ok(());
        }
        s.count += 1;
        if s.count % 200 == 0 {
            if let Some(f) = s.folders {
                f(s.count);
            }
        }
        let name = file_name(dir.trim_end_matches('/')).to_string();
        if is_ollama(dir) {
            s.places.push(Place::new(PlaceKind::Ollama, dir, true, s.why.clone()));
            return Ok(());
        }
        if is_hub(dir) {
            s.places.push(Place::new(PlaceKind::HuggingFace, dir, true, s.why.clone()));
            return Ok(());
        }
        if text::eq_ignore_case(&name, ".unsloth") {
            for sub in ["exports", "outputs"] {
                let p = join(dir, &["studio", sub]);
                if is_dir(&p) {
                    s.places.push(Place::new(PlaceKind::Unsloth, p, true, s.why.clone()));
                }
            }
            return Ok(());
        }
        if matches!(name.as_str(), ".lmstudio" | "lm-studio" | "lmstudio" | "LM Studio") && is_dir(&join(dir, &["models"])) {
            let target = lm_studio_downloads(dir).unwrap_or_else(|| join(dir, &["models"]));
            s.places.push(Place::new(PlaceKind::LMStudio, target, true, s.why.clone()));
            return Ok(());
        }
        let found: Vec<String> = ggufs(dir).into_iter().filter(|g| models::is_entry(g)).collect();
        if !found.is_empty() && level > 0 {
            let bytes = found.iter().filter_map(|g| file_size(g).ok()).sum();
            s.suggestions.push(Suggestion { path: dir.to_string(), files: found.len() as i32, bytes });
            return Ok(());
        }
        if level >= s.depth {
            return Ok(());
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return Ok(()) };
        // Real folders only: links are not followed.
        let mut list: Vec<String> =
            entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| join(dir, &[&e.file_name().to_string_lossy()])).collect();
        sort_ci(&mut list);
        for child in list {
            let n = file_name(&child);
            if SKIPPED.iter().any(|k| text::eq_ignore_case(k, n)) {
                continue;
            }
            if n.starts_with('.') && !HIDDEN_ALLOWED.iter().any(|k| text::eq_ignore_case(k, n)) {
                continue;
            }
            visit(s, &child, level + 1)?;
        }
        Ok(())
    }
    let mut s = State {
        places: Vec::new(),
        suggestions: Vec::new(),
        count: 0,
        complete: true,
        why: format!("found in {root}"),
        depth,
        cancel,
        budget,
        folders,
    };
    visit(&mut s, root, 0)?;
    if let Some(f) = folders {
        f(s.count);
    }
    Ok(Swept { root: root.to_string(), places: s.places, suggestions: s.suggestions, folders: s.count, complete: s.complete })
}

/// The places to read, in the order they are shown: Ollama, LM Studio, Hugging Face, Unsloth
/// (known ones before swept ones), then Red String's downloads, then added folders in the order
/// they were added. A path listed twice keeps its first entry; hidden automatic places are left out.
pub fn plan(library: &str, known: &[Place], swept: &[Place], added: &[String], hidden: &[String]) -> Vec<Place> {
    let hide: std::collections::HashSet<String> = hidden.iter().map(|h| norm(h)).collect();
    let auto: Vec<&Place> = known.iter().chain(swept).filter(|p| !hide.contains(&norm(&p.path))).collect();
    let mut ordered: Vec<Place> = Vec::new();
    for kind in [PlaceKind::Ollama, PlaceKind::LMStudio, PlaceKind::HuggingFace, PlaceKind::Unsloth] {
        ordered.extend(auto.iter().filter(|p| p.kind == kind).map(|p| (*p).clone()));
    }
    ordered.push(Place::new(PlaceKind::Library, library, true, "Red String downloads"));
    ordered.extend(added.iter().filter(|a| !a.trim().is_empty()).map(|a| Place::new(PlaceKind::Folder, a.trim(), false, "added")));
    distinct(ordered.into_iter().map(|mut p| {
        p.path = norm(&p.path);
        p
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes() {
        assert_eq!(unescape("localhost%3A11434"), "localhost:11434");
        assert_eq!(unescape("a%"), "a%");
        assert_eq!(unescape("a%zz"), "a%zz");
    }

    #[test]
    fn sorts_like_dotnet() {
        let mut v = vec!["b_x".to_string(), "bA".to_string(), "Ba".to_string()];
        sort_ci(&mut v);
        assert_eq!(v, ["bA", "Ba", "b_x"]);
    }
}
