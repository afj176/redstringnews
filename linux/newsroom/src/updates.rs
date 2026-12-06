//! Finding, downloading and installing updates for the app and its two runtimes (Updates.cs,
//! `shared/spec/updates.md`).
//!
//! Everything blocks; network calls take a [`Cancel`] token. Linux specifics: the app's package
//! follows how this copy was installed (AppImage, .deb or tarball, 3.5), and installing it
//! follows the Linux bullets of 6.2.

use crate::dotnet_json::{self, Json};
use crate::machine::Machine;
use crate::models::{self, runtimes};
use crate::speech;
use crate::support::{self, Header, Need};
use crate::text::re;
use crate::{Cancel, Error, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const APP_REPO: &str = "afj176/redstringnews";
pub const LLAMA_REPO: &str = "ggml-org/llama.cpp";
pub const AUDIO_REPO: &str = "0xShug0/audio.cpp";

/// One file of an update: where it comes from, its size and its SHA-256.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub bytes: i64,
    pub sha: String,
}

/// The newest release of the app (`app`), llama.cpp (`llama`) or audio.cpp (`audio`) (3.7).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Offer {
    pub kind: String,
    pub version: String,
    pub build: String,
    pub notes: String,
    pub page: String,
    pub published: String,
    pub packages: Vec<Asset>,
}

impl Offer {
    pub fn bytes(&self) -> i64 {
        self.packages.iter().map(|p| p.bytes).sum()
    }

    /// False when the release has no build for this computer.
    pub fn fits(&self) -> bool {
        !self.packages.is_empty()
    }
}

/// What the last check found, kept in `updates.json`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Latest {
    pub checked: String,
    pub offers: Vec<Offer>,
    pub failed: Vec<String>,
}

impl Latest {
    pub fn of(&self, kind: &str) -> Option<&Offer> {
        self.offers.iter().find(|o| o.kind == kind)
    }
}

/// Whether the llama.cpp in use can read a model, and the update that can (2.5).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Verdict {
    pub need: Option<Need>,
    pub offer: Option<Offer>,
    pub unsupported: bool,
    pub offline: bool,
}

impl Verdict {
    pub fn ready(&self) -> bool {
        self.need.is_none()
    }
}

/// The error a load raises when llama.cpp is too old for the model (4.3, `RuntimeTooOld`).
pub fn too_old(need: &Need) -> Error {
    Error::Io(std::io::Error::other(format!("llama.cpp {} can't read this model: it uses the {} {}.", runtimes::active(), need.name, need.kind)))
}

/// The Need in a `RuntimeTooOld` message, or `None` for any other error message.
pub fn too_old_need(message: &str) -> Option<Need> {
    let m = re!(r"^llama\.cpp \S+ can't read this model: it uses the (.*) (architecture|tokenizer|pre-tokenizer)\.$").captures(message)?;
    Some(Need { kind: m[2].to_string(), name: m[1].to_string() })
}

// ---- Versions (1) -----------------------------------------------------------------------------

/// `^b(\d+)$` → the number, else -1.
pub fn build_number(tag: &str) -> i64 {
    match re!(r"^b(\d+)$").captures(tag) {
        Some(m) => m[1].parse::<i32>().map(i64::from).unwrap_or(-1),
        None => -1,
    }
}

/// A release version as three integers (1.2), or `None`.
pub fn version(text: &str) -> Option<(i32, i32, i32)> {
    let mut t = text.trim();
    if t.starts_with('v') || t.starts_with('V') {
        t = &t[1..];
    }
    if let Some(cut) = t.find(['-', '+']) {
        t = &t[..cut];
    }
    let parts: Vec<&str> = t.split('.').collect();
    if parts.len() > 3 {
        return None;
    }
    let mut n = [0i32; 3];
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        n[i] = p.parse().ok()?;
    }
    Some((n[0], n[1], n[2]))
}

/// Both parse and `a` is newer than `b`.
pub fn newer(a: &str, b: &str) -> bool {
    matches!((version(a), version(b)), (Some(x), Some(y)) if x > y)
}

/// Whether an offer is shown (3.7).
pub fn offered(kind: &str, current: &str, version_: &str, build: &str, skipped: &str) -> bool {
    (if kind == "llama" { build_number(build) > build_number(current) } else { newer(version_, current) }) && version_ != skipped
}

static APP_VERSION: OnceLock<String> = OnceLock::new();

/// Tells the engine the app's own version (the `redstring` crate's `CARGO_PKG_VERSION`, which
/// `build.sh` sets). Call once at startup.
pub fn set_app_version(v: &str) {
    let _ = APP_VERSION.set(v.split('+').next().unwrap_or(v).to_string());
}

/// The app's own version, without build metadata.
pub fn app_version() -> String {
    APP_VERSION.get().cloned().unwrap_or_else(|| "0.0.0".into())
}

/// A build that was not packaged by the release workflow: it never installs over itself.
pub fn development() -> bool {
    matches!(version(&app_version()), Some((0, 0, 0)) | None)
}

/// How this copy was installed: `appimage`, `deb` or `tarball` (3.5).
pub fn installed_from() -> &'static str {
    if std::env::var("APPIMAGE").is_ok_and(|v| !v.is_empty()) {
        return "appimage";
    }
    let exe = std::env::current_exe().unwrap_or_default();
    if exe.starts_with("/usr/") { "deb" } else { "tarball" }
}

/// The release asset this copy updates from.
pub fn app_asset() -> &'static str {
    match installed_from() {
        "appimage" => "RedStringNews-linux-x86_64.AppImage",
        "deb" => "RedStringNews-linux-amd64.deb",
        _ => "RedStringNews-linux-x86_64.tar.gz",
    }
}

// ---- Release data (3) ---------------------------------------------------------------------

fn field(v: &Value, key: &str) -> String {
    v.get(key).filter(|x| !x.is_null()).map(models::node_text).unwrap_or_default()
}

fn assets(release: &Value) -> &[Value] {
    release.get("assets").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// The pinned packages renamed for a release, or `None` when one is missing or has no digest.
pub fn packages<S: AsRef<str>>(pinned: &[S], pinned_tag: &str, release: &Value) -> Option<Vec<Asset>> {
    let tag = field(release, "tag_name");
    let list = assets(release);
    let mut found = Vec::new();
    for name in pinned {
        let name = name.as_ref();
        let wanted = if pinned_tag.is_empty() { name.to_string() } else { name.replace(pinned_tag, &tag) };
        let a = list.iter().find(|x| x.get("name").is_some_and(|n| models::node_text(n) == wanted))?;
        let digest = field(a, "digest");
        if !digest.starts_with("sha256:") {
            return None;
        }
        found.push(Asset { url: field(a, "browser_download_url"), bytes: a["size"].as_i64().unwrap_or(0), sha: digest["sha256:".len()..].to_lowercase(), name: wanted });
    }
    Some(found)
}

/// `SHA256SUMS.txt`: file name → lower-case hash; later lines win (3.6).
pub fn sums(text: &str) -> HashMap<String, String> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut out = HashMap::new();
    for raw in text.split('\n') {
        if let Some(m) = re!(r"^([0-9a-fA-F]{64})\s+\*?(.+)$").captures(raw.trim()) {
            out.insert(m[2].trim().to_string(), m[1].to_lowercase());
        }
    }
    out
}

/// GETs `https://api.github.com/repos/{path}` as JSON (30 s).
fn api(path: &str, cancel: &Cancel) -> Result<Value> {
    let url = format!("https://api.github.com/repos/{path}");
    models::cancellable(cancel, move || {
        let reply = models::web()?.get(&url).header("Accept", "application/vnd.github+json").timeout(Duration::from_secs(30)).send().map_err(models::http_error)?;
        let body = models::success(reply)?.text().map_err(models::http_error)?;
        Ok(serde_json::from_str(&body)?)
    })
}

/// GETs text (30 s).
pub(crate) fn text(url: &str, cancel: &Cancel) -> Result<String> {
    let url = url.to_string();
    models::cancellable(cancel, move || {
        let reply = models::web()?.get(&url).timeout(Duration::from_secs(30)).send().map_err(models::http_error)?;
        models::success(reply)?.text().map_err(models::http_error)
    })
}

fn notes(release: &Value) -> String {
    let body = field(release, "body").replace("\r\n", "\n");
    let body = body.trim();
    if crate::text::len16(body) > 4000 { format!("{}…", crate::text::left16(body, 4000)) } else { body.to_string() }
}

fn make(kind: &str, version_: &str, build: &str, release: &Value, packages: Option<Vec<Asset>>) -> Offer {
    Offer {
        kind: kind.into(),
        version: version_.into(),
        build: build.into(),
        notes: notes(release),
        page: field(release, "html_url"),
        published: field(release, "published_at"),
        packages: packages.unwrap_or_default(),
    }
}

fn asset_of(release: &Value, name: &str) -> Option<Asset> {
    let a = assets(release).iter().find(|x| x.get("name").is_some_and(|n| models::node_text(n) == name))?;
    Some(Asset { name: name.into(), url: field(a, "browser_download_url"), bytes: a["size"].as_i64().unwrap_or(0), sha: field(a, "digest").replace("sha256:", "").to_lowercase() })
}

fn tag_of(release: &Value) -> Result<String> {
    release.get("tag_name").filter(|v| !v.is_null()).map(models::node_text).ok_or_else(|| Error::InvalidData("The release has no tag.".into()))
}

fn llama_packages(build_release: &Value) -> Option<Vec<Asset>> {
    let names: Vec<&str> = runtimes::for_machine(Machine::current()).ok()?.iter().map(|p| p.name).collect();
    packages(&names, runtimes::BUILD, build_release)
}

/// The latest stable llama.cpp release and the build it points to (3.2).
pub fn llama(cancel: &Cancel) -> Result<Option<Offer>> {
    let stable = api(&format!("{LLAMA_REPO}/releases/latest"), cancel)?;
    let Some(pointer) = asset_of(&stable, "nightly-tag.txt") else { return Ok(None) };
    let build = text(&pointer.url, cancel)?.trim().to_string();
    if build_number(&build) < 0 {
        return Ok(None);
    }
    let release = api(&format!("{LLAMA_REPO}/releases/tags/{build}"), cancel)?;
    Ok(Some(make("llama", &tag_of(&stable)?, &build, &stable, llama_packages(&release))))
}

/// The newest llama.cpp build, stable or not (3.3). Only for blocked models.
pub fn newest_llama(cancel: &Cancel) -> Result<Option<Offer>> {
    let list = api(&format!("{LLAMA_REPO}/releases?per_page=20"), cancel)?;
    let Some(release) = list.as_array().and_then(|a| a.iter().find(|r| build_number(&field(r, "tag_name")) >= 0)) else { return Ok(None) };
    let build = field(release, "tag_name");
    Ok(Some(make("llama", &build, &build, release, llama_packages(release))))
}

pub fn audio(cancel: &Cancel) -> Result<Option<Offer>> {
    let release = api(&format!("{AUDIO_REPO}/releases/latest"), cancel)?;
    let tag = tag_of(&release)?;
    let packages = speech::pinned().and_then(|b| packages(&[b.asset.as_str()], speech::VERSION, &release));
    Ok(Some(make("audio", &tag, &tag, &release, packages)))
}

pub fn app(cancel: &Cancel) -> Result<Option<Offer>> {
    let release = api(&format!("{APP_REPO}/releases/latest"), cancel)?;
    let tag = tag_of(&release)?;
    let mut packages = None;
    if let (Some(file), Some(sums_file)) = (asset_of(&release, app_asset()), asset_of(&release, "SHA256SUMS.txt")) {
        let sums = sums(&text(&sums_file.url, cancel)?);
        if let Some(sha) = sums.get(&file.name) {
            if file.sha.is_empty() || file.sha == *sha {
                packages = Some(vec![Asset { sha: sha.clone(), ..file }]);
            }
        }
    }
    Ok(Some(make("app", &tag, &tag, &release, packages)))
}

// ---- Checking (3.8) -------------------------------------------------------------------------

fn asset_json(a: &Asset) -> Json {
    Json::Object(vec![("name".into(), Json::Str(a.name.clone())), ("url".into(), Json::Str(a.url.clone())), ("bytes".into(), Json::Int(a.bytes)), ("sha".into(), Json::Str(a.sha.clone()))])
}

fn offer_json(o: &Offer) -> Json {
    Json::Object(vec![
        ("kind".into(), Json::Str(o.kind.clone())),
        ("version".into(), Json::Str(o.version.clone())),
        ("build".into(), Json::Str(o.build.clone())),
        ("notes".into(), Json::Str(o.notes.clone())),
        ("page".into(), Json::Str(o.page.clone())),
        ("published".into(), Json::Str(o.published.clone())),
        ("packages".into(), Json::Array(o.packages.iter().map(asset_json).collect())),
        ("bytes".into(), Json::Int(o.bytes())),
        ("fits".into(), Json::Bool(o.fits())),
    ])
}

/// `updates.json` as Windows writes it (System.Text.Json, camel case, indented).
pub fn to_json(l: &Latest) -> String {
    dotnet_json::indented(&Json::Object(vec![
        ("checked".into(), Json::Str(l.checked.clone())),
        ("offers".into(), Json::Array(l.offers.iter().map(offer_json).collect())),
        ("failed".into(), Json::Array(l.failed.iter().map(|f| Json::Str(f.clone())).collect())),
    ]))
}

fn parse_latest(v: &Value) -> Latest {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let list = |v: &Value, k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    Latest {
        checked: s(v, "checked"),
        offers: list(v, "offers")
            .iter()
            .map(|o| Offer {
                kind: s(o, "kind"),
                version: s(o, "version"),
                build: s(o, "build"),
                notes: s(o, "notes"),
                page: s(o, "page"),
                published: s(o, "published"),
                packages: list(o, "packages").iter().map(|a| Asset { name: s(a, "name"), url: s(a, "url"), bytes: a["bytes"].as_i64().unwrap_or(0), sha: s(a, "sha") }).collect(),
            })
            .collect(),
        failed: list(v, "failed").iter().filter_map(|f| f.as_str().map(String::from)).collect(),
    }
}

/// What the last check found (`{root}/updates.json`), or nothing.
pub fn load(root: &Path) -> Latest {
    std::fs::read_to_string(root.join("updates.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| parse_latest(&v)).unwrap_or_default()
}

/// Asks GitHub for all three in parallel. A part that fails keeps what the last check found.
/// Writes `updates.json`.
pub fn check(root: &Path, previous: &Latest, cancel: &Cancel) -> Result<Latest> {
    type Ask = fn(&Cancel) -> Result<Option<Offer>>;
    let parts: [(&str, Ask); 3] = [("app", app), ("llama", llama), ("audio", audio)];
    let results: Vec<(String, Result<Option<Offer>>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = parts.iter().map(|(kind, ask)| (kind.to_string(), scope.spawn(move || ask(cancel)))).collect();
        handles.into_iter().map(|(k, h)| (k, h.join().unwrap_or_else(|_| Err(Error::Other("The check stopped.".into()))))).collect()
    });
    cancel.check()?;
    let mut found = Latest { checked: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(), ..Default::default() };
    for (kind, r) in results {
        match r {
            Ok(o) => found.offers.extend(o),
            Err(_) => {
                found.offers.extend(previous.of(&kind).cloned());
                found.failed.push(kind);
            }
        }
    }
    let path = root.join("updates.json");
    let tmp = root.join("updates.json.tmp");
    std::fs::write(&tmp, to_json(&found))?;
    std::fs::rename(&tmp, &path)?;
    Ok(found)
}

/// When a time read from settings was, in UTC.
pub fn parse_time(at: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let at = at.trim();
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(at) {
        return Some(t.with_timezone(&chrono::Utc));
    }
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M"] {
        if let Ok(t) = chrono::NaiveDateTime::parse_from_str(at, f) {
            return Some(t.and_utc());
        }
    }
    chrono::NaiveDate::parse_from_str(at, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)).map(|t| t.and_utc())
}

/// True when the last check is missing, unreadable or at least 20 hours old.
pub fn due(checked_at: &str) -> bool {
    match parse_time(checked_at) {
        Some(t) => chrono::Utc::now() - t >= chrono::Duration::hours(20),
        None => true,
    }
}

// ---- Models llama.cpp can't read (2.5) --------------------------------------------------------

static VERDICTS: LazyLock<Mutex<HashMap<String, Verdict>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static STABLE: Mutex<Option<(Instant, Option<Offer>)>> = Mutex::new(None);

fn key(header: &Header) -> String {
    format!("{header}|{}", runtimes::active())
}

/// The verdict cached for this header and build, if Judge has run.
pub fn known(header: &Header) -> Option<Verdict> {
    VERDICTS.lock().unwrap_or_else(|e| e.into_inner()).get(&key(header)).cloned()
}

pub fn forget() {
    VERDICTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Whether the active llama.cpp can read a model, and which update can (cached per header and
/// build; offline answers are asked again).
pub fn judge(root: &Path, header: &Header, latest: &Latest, cancel: &Cancel) -> Result<Verdict> {
    let k = key(header);
    if let Some(v) = VERDICTS.lock().unwrap_or_else(|e| e.into_inner()).get(&k) {
        if !v.offline {
            return Ok(v.clone());
        }
    }
    let v = decide(root, header, latest, cancel)?;
    VERDICTS.lock().unwrap_or_else(|e| e.into_inner()).insert(k, v.clone());
    Ok(v)
}

fn decide(root: &Path, header: &Header, latest: &Latest, cancel: &Cancel) -> Result<Verdict> {
    let active = runtimes::active();
    let Some(need) = support::check(Some(header), support::for_tag(root, &active, cancel)?.as_ref()) else { return Ok(Verdict::default()) };
    let reads = |o: &Option<Offer>| -> Result<bool> {
        let Some(o) = o.as_ref().filter(|o| o.fits() && build_number(&o.build) > build_number(&active)) else { return Ok(false) };
        Ok(support::for_tag(root, &o.build, cancel)?.is_some_and(|s| support::check(Some(header), Some(&s)).is_none()))
    };
    let attempt = || -> Result<Verdict> {
        let mut stable = latest.of("llama").cloned();
        let stale = STABLE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(3600));
        if stable.is_none() || stale {
            stable = llama(cancel)?.or(stable);
            *STABLE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), stable.clone()));
        }
        if reads(&stable)? {
            return Ok(Verdict { need: Some(need.clone()), offer: stable, unsupported: false, offline: false });
        }
        let newest = newest_llama(cancel)?;
        if reads(&newest)? {
            return Ok(Verdict { need: Some(need.clone()), offer: newest, unsupported: false, offline: false });
        }
        Ok(Verdict { need: Some(need.clone()), offer: None, unsupported: true, offline: false })
    };
    match attempt() {
        Ok(v) => Ok(v),
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Err(_) => Ok(Verdict { need: Some(need), offer: None, unsupported: false, offline: true }),
    }
}

// ---- Installing a runtime (5) -----------------------------------------------------------------

/// The settings the runtime switches read and write (a desk, or anything that stores settings).
pub trait Settings {
    fn get(&self, key: &str) -> String;
    fn put(&self, key: &str, value: &str);
}

impl Settings for crate::desk::Desk {
    fn get(&self, key: &str) -> String {
        self.setting(key).unwrap_or_default()
    }
    fn put(&self, key: &str, value: &str) {
        let _ = self.set(key, value);
    }
}

fn audio_folder(tag: &str) -> Option<String> {
    speech::pinned().map(|b| speech::AudioBuild { tag: tag.to_string(), ..b }.folder())
}

/// Uses the builds the settings name, when their folders are there (5.1).
pub fn activate(root: &Path, settings: &dyn Settings) {
    let llama = settings.get("llama-build");
    let has_llama = !llama.is_empty() && root.join("runtime").join(runtimes::folder_of(Machine::current(), &llama)).join(runtimes::SERVER).is_file();
    runtimes::set_active(if has_llama { &llama } else { runtimes::BUILD });
    let audio = settings.get("audio-build");
    let has_audio = !audio.is_empty() && audio_folder(&audio).is_some_and(|f| root.join("runtime").join(f).join(speech::SERVER).is_file());
    speech::set_active(if has_audio { &audio } else { speech::VERSION });
}

fn active_of(kind: &str) -> String {
    if kind == "llama" { runtimes::active() } else { speech::active() }
}

/// Downloads, unpacks and tests a runtime build, then switches to it (5.2). `progress(done,
/// total)` (`done < 0` while unpacking); `phase` gets the install lines of 4.2.
pub fn install_runtime(root: &Path, settings: &dyn Settings, offer: &Offer, progress: &dyn Fn(i64, i64), phase: &dyn Fn(&str), cancel: &Cancel) -> Result<()> {
    if !offer.fits() {
        return Err(Error::InvalidOperation(format!("{} has no build for this computer.", offer.version)));
    }
    let llama = offer.kind == "llama";
    let exe = if llama {
        runtimes::install(root, &offer.build, &offer.packages, progress, cancel)?
    } else {
        let pinned = speech::pinned().ok_or_else(|| Error::InvalidOperation(format!("{} has no build for this computer.", offer.version)))?;
        let p = &offer.packages[0];
        let build = speech::AudioBuild { tag: offer.build.clone(), asset: p.name.clone(), bytes: p.bytes, sha: p.sha.clone(), ..pinned };
        speech::install(root, &build, &p.url, progress, cancel)?
    };
    phase("Checking the new build…");
    if !starts(&exe, if llama { "--version" } else { "--help" }, cancel)? {
        if let Some(dir) = exe.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
        let name = if llama { "llama.cpp" } else { "audio.cpp" };
        return Err(Error::Io(std::io::Error::other(format!("{name} {} did not start on this computer, so the app kept {}.", offer.build, active_of(&offer.kind)))));
    }
    phase(&format!("Switching to {}…", offer.build));
    switch(root, settings, &offer.kind, &offer.build);
    Ok(())
}

/// Makes a build the active one and keeps the one before it (5.2 steps 4-5). The caller stops
/// the engine that uses it.
pub fn switch(root: &Path, settings: &dyn Settings, kind: &str, build: &str) {
    let active = active_of(kind);
    settings.put(&format!("{kind}-previous"), &active);
    settings.put(&format!("{kind}-build"), build);
    if kind == "llama" {
        runtimes::set_active(build);
    } else {
        speech::set_active(build);
    }
    forget();
    tidy(root, kind, &[build.to_string(), active]);
}

/// The previous build, when its folder is still there ("" otherwise).
pub fn previous(root: &Path, settings: &dyn Settings, kind: &str) -> String {
    let previous = settings.get(&format!("{kind}-previous"));
    if previous.is_empty() || previous == active_of(kind) {
        return String::new();
    }
    let folder = if kind == "llama" { Some(runtimes::folder_of(Machine::current(), &previous)) } else { audio_folder(&previous) };
    match folder {
        Some(f) if root.join("runtime").join(&f).is_dir() => previous,
        _ => String::new(),
    }
}

fn dirs(path: &Path) -> Vec<String> {
    std::fs::read_dir(path)
        .map(|r| r.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default()
}

fn tidy(root: &Path, kind: &str, keep: &[String]) {
    let runtime = root.join("runtime");
    if kind == "llama" {
        let m = Machine::current();
        let kept: Vec<String> = keep.iter().map(String::as_str).chain([runtimes::BUILD]).map(|b| runtimes::folder_of(m, b).to_lowercase()).collect();
        let suffix = runtimes::folder_of(m, "");
        let own = regex::Regex::new(&format!("^b\\d+{}$", regex::escape(&suffix))).expect("pattern");
        for name in dirs(&runtime) {
            // Only this machine's flavour (b{n}-cuda, b{n}-vulkan…) of other builds is removed.
            if own.is_match(&name) && !kept.contains(&name.to_lowercase()) {
                let _ = std::fs::remove_dir_all(runtime.join(&name));
            }
        }
        let folders: Vec<String> = dirs(&runtime).into_iter().filter(|n| n.starts_with('b')).collect();
        if let Ok(files) = std::fs::read_dir(runtime.join("support")) {
            for f in files.flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                let Some(tag) = name.strip_suffix(".json") else { continue };
                if tag != runtimes::BUILD && !folders.iter().any(|d| d.starts_with(&format!("{tag}-"))) {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
    } else if let Some(b) = speech::pinned() {
        let kept: Vec<String> = keep.iter().map(String::as_str).chain([speech::VERSION]).filter_map(|t| audio_folder(t)).map(|f| f.to_lowercase()).collect();
        for name in dirs(&runtime) {
            if name.starts_with("audio-") && name.ends_with(&format!("-{}", b.kind)) && !kept.contains(&name.to_lowercase()) {
                let _ = std::fs::remove_dir_all(runtime.join(&name));
            }
        }
    }
}

/// Runs the server with one argument in its folder; true when it exits with 0 within 60 s.
fn starts(exe: &Path, arg: &str, cancel: &Cancel) -> Result<bool> {
    let mut command = models::runtime_command(exe);
    command.arg(arg).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let Ok(mut child) = models::spawn(command) else { return Ok(false) };
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(models::exit_code(status) == 0),
            Ok(None) if cancel.is_cancelled() => {
                models::kill_group(child.id() as i32);
                let _ = child.wait();
                return Err(Error::Cancelled);
            }
            Ok(None) if Instant::now() > deadline => {
                models::kill_group(child.id() as i32);
                let _ = child.wait();
                return Ok(false);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return Ok(false),
        }
    }
}

// ---- Installing the app (6) -------------------------------------------------------------------

/// Downloads the app's package to `{root}/updates` and verifies it. Returns its path.
pub fn download_app(root: &Path, offer: &Offer, progress: &dyn Fn(i64, i64), cancel: &Cancel) -> Result<PathBuf> {
    if !offer.fits() {
        return Err(Error::InvalidOperation("This release has no download for this computer.".into()));
    }
    let file = &offer.packages[0];
    let folder = root.join("updates");
    let target = folder.join(&file.name);
    std::fs::create_dir_all(&folder)?;
    for entry in std::fs::read_dir(&folder)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !crate::text::lower(&name).starts_with(&crate::text::lower(&file.name)) {
            let p = entry.path();
            let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        }
    }
    if std::fs::metadata(&target).is_ok_and(|m| m.len() as i64 == file.bytes) && crate::sha256_file(&target, cancel)? == file.sha {
        progress(file.bytes, file.bytes);
        return Ok(target);
    }
    let _ = std::fs::remove_file(&target);
    models::download(&file.url, &target, &file.sha, file.bytes, &|d| progress(d, file.bytes), cancel)?;
    Ok(target)
}

/// The downloaded package, when it is there.
pub fn downloaded(root: &Path, offer: &Offer) -> Option<PathBuf> {
    let p = offer.packages.first()?;
    let target = root.join("updates").join(&p.name);
    std::fs::metadata(&target).is_ok_and(|m| m.is_file() && m.len() as i64 == p.bytes).then_some(target)
}

/// Starts a program that outlives the app (its own session, no parent-death signal).
fn detached(program: &Path, args: &[&str]) -> Result<()> {
    use std::os::unix::process::CommandExt;
    let mut c = std::process::Command::new(program);
    c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    c.spawn().map_err(|e| Error::Io(std::io::Error::other(format!("Could not start the installer. {e}"))))?;
    Ok(())
}

fn quote(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', "'\\''"))
}

/// Starts installing the downloaded package (6.2, Linux). On `Ok` the caller quits the app;
/// on `Err` the app stays open and shows the message.
pub fn start_install(root: &Path, package: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    match installed_from() {
        "appimage" => {
            let image = PathBuf::from(std::env::var("APPIMAGE").unwrap_or_default());
            std::fs::set_permissions(package, std::fs::Permissions::from_mode(0o755))?;
            if std::fs::rename(package, &image).is_err() {
                // Another file system: copy beside the image first, then rename over it.
                let beside = image.with_file_name(format!(".{}.update", image.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                std::fs::copy(package, &beside)?;
                std::fs::set_permissions(&beside, std::fs::Permissions::from_mode(0o755))?;
                std::fs::rename(&beside, &image)?;
                let _ = std::fs::remove_file(package);
            }
            detached(&image, &[])
        }
        "deb" => {
            let status = std::process::Command::new("pkexec")
                .args(["apt-get", "install", "-y"])
                .arg(package)
                .stdin(std::process::Stdio::null())
                .status();
            match status {
                Ok(s) if s.success() => detached(Path::new("redstringnews"), &[]),
                _ => Err(Error::Other(format!("The package manager said no. The update is in {}.", package.display()))),
            }
        }
        _ => {
            // The tarball: RedStringNews/usr/bin/redstringnews. Unpack beside the app folder,
            // then swap it in once this process has ended.
            let exe = std::env::current_exe()?;
            let app = exe.ancestors().nth(3).map(Path::to_path_buf).ok_or_else(|| Error::Other("The app folder was not found.".into()))?;
            let parent = app.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/"));
            let stage = parent.join(format!(".{}.update-{}", app.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), crate::guid_n()));
            models::untar(package, &stage, &Cancel::none())?;
            let top = models::walk(&stage)
                .into_iter()
                .find(|p| p.ends_with("usr/bin/redstringnews"))
                .and_then(|p| p.ancestors().nth(3).map(Path::to_path_buf))
                .ok_or_else(|| Error::InvalidData("The download has no redstringnews in it.".into()))?;
            let pid = std::process::id();
            let script = root.join("updates").join("swap.sh");
            let new_exe = app.join("usr").join("bin").join("redstringnews");
            std::fs::write(
                &script,
                format!(
                    "#!/bin/sh\nwhile kill -0 {pid} 2>/dev/null; do sleep 1; done\ncp -a {}/. {}/\nrm -rf {}\nexec {}\n",
                    quote(&top),
                    quote(&app),
                    quote(&stage),
                    quote(&new_exe)
                ),
            )?;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
            detached(Path::new("/bin/sh"), &[&script.to_string_lossy()])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_old_round_trips() {
        let n = Need { kind: "pre-tokenizer".into(), name: "qwen4".into() };
        let e = too_old(&n).to_string();
        assert_eq!(too_old_need(&e), Some(n));
        assert_eq!(too_old_need("The runtime exited (1)."), None);
    }

    #[test]
    fn dues() {
        assert!(due(""));
        assert!(due("nonsense"));
        assert!(!due(&chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()));
        assert!(due("2020-01-01T00:00:00Z"));
    }
}
