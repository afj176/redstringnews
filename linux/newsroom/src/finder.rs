//! Finds the models on this computer and remembers what it found in `{root}/models-found.json`,
//! so the Library shows at once and a later look reads again only the places that changed
//! (Finder.cs, `shared/spec/models.md` 2.6.7 to 2.6.9).

use crate::gguf::{self, Gguf, LocalModel};
use crate::models::{self, Models};
use crate::stores::{self, Budget, Place, PlaceKind, StoreFile, Suggestion, Swept};
use crate::{Cancel, Result};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

/// How reading one place went. State: `ok`, `slow` (stopped early) or `missing` (not connected).
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceReport {
    pub place: Place,
    pub state: String,
    pub models: i32,
    pub new: i32,
    pub bytes: i64,
    pub reread: bool,
}

/// Where a look has got to (ui.md 11.9).
#[derive(Clone, Debug, PartialEq)]
pub struct LookProgress {
    pub current: String,
    pub done: i32,
    pub total: i32,
    pub folders: i32,
}

/// A look stops reading an added folder after this long (the place is then `slow`).
pub const SLOW_AFTER: Duration = Duration::from_secs(15);
/// A complete sweep is reused for this long.
pub const SWEEP_AGAIN: Duration = Duration::from_secs(24 * 3600);

#[derive(Clone, Debug)]
struct Entry {
    place: Place,
    state: String,
    checked: String,
    dirs: HashMap<String, i64>,
    files: Vec<StoreFile>,
}

#[derive(Clone, Debug)]
struct Header {
    size: i64,
    stamp: i64,
    info: Option<Gguf>,
}

#[derive(Default)]
struct Inner {
    /// Places in the order they were first read (the file keeps that order).
    order: Vec<String>,
    places: HashMap<String, Entry>,
    headers: HashMap<String, Header>,
    sweep_order: Vec<String>,
    sweeps: HashMap<String, Swept>,
    swept: HashMap<String, String>,
    loaded: bool,
}

impl Inner {
    fn put_place(&mut self, e: Entry) {
        if !self.places.contains_key(&e.place.path) {
            self.order.push(e.place.path.clone());
        }
        self.places.insert(e.place.path.clone(), e);
    }
    fn clear(&mut self) {
        self.order.clear();
        self.places.clear();
        self.headers.clear();
        self.sweep_order.clear();
        self.sweeps.clear();
        self.swept.clear();
    }
}

#[derive(Default)]
struct Last {
    places_read: i32,
    headers_read: i32,
    new: Vec<String>,
    reports: Vec<PlaceReport>,
}

/// The finder (C# `ModelFinder`). Safe to share between threads: a look holds the lock only
/// for short steps, so [`ModelFinder::remembered`] answers while a look runs.
pub struct ModelFinder {
    file: String,
    inner: Mutex<Inner>,
    last: Mutex<Last>,
}

fn save_gguf(g: &Gguf) -> Value {
    json!({
        "architecture": g.architecture,
        "name": g.name,
        "sizeLabel": g.size_label,
        "contextLength": g.context_length,
        "layers": g.layers,
        "embedding": g.embedding,
        "heads": g.heads,
        "kvHeads": g.kv_heads,
        "hasPooling": g.has_pooling,
        "hasChatTemplate": g.has_chat_template,
        "family": g.family,
        "tokenizer": g.tokenizer,
        "pretokenizer": g.pretokenizer,
    })
}

fn s(o: &Map<String, Value>, k: &str) -> String {
    o.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn n(o: &Map<String, Value>, k: &str, default: i64) -> i64 {
    o.get(k).and_then(|v| v.as_i64()).unwrap_or(default)
}

fn b(o: &Map<String, Value>, k: &str) -> bool {
    o.get(k).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn load_gguf(v: Option<&Value>) -> Option<Gguf> {
    let o = v?.as_object()?;
    Some(Gguf {
        architecture: s(o, "architecture"),
        name: s(o, "name"),
        size_label: s(o, "sizeLabel"),
        context_length: n(o, "contextLength", 0),
        layers: n(o, "layers", 0),
        embedding: n(o, "embedding", 0),
        heads: n(o, "heads", 0),
        kv_heads: n(o, "kvHeads", 0),
        has_pooling: b(o, "hasPooling"),
        has_chat_template: b(o, "hasChatTemplate"),
        family: s(o, "family"),
        tokenizer: s(o, "tokenizer"),
        pretokenizer: s(o, "pretokenizer"),
    })
}

fn save_place(p: &Place) -> Value {
    json!({"kind": p.kind.key(), "path": p.path, "auto": p.auto, "why": p.why})
}

fn load_place(o: &Map<String, Value>) -> Place {
    Place {
        kind: PlaceKind::parse(&s(o, "kind")).unwrap_or(PlaceKind::Folder),
        path: s(o, "path"),
        auto: b(o, "auto"),
        why: s(o, "why"),
    }
}

/// Imported paths, trimmed, normalised and without repeats.
fn imports_of(imports: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    imports.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).map(stores::norm).filter(|p| seen.insert(p.clone())).collect()
}

fn exists(path: &str) -> bool {
    Path::new(path).is_file()
}

/// Adds a model for a listed file, unless it is an audio model that is not speech or a split
/// weight with a missing shard.
fn add(models: &mut Vec<LocalModel>, place: &Place, f: &StoreFile, size: i64, info: Option<Gguf>) {
    if info.as_ref().is_some_and(|g| g.is_audio() && !g.is_speech()) {
        return;
    }
    let shards = models::shards(&f.path);
    let mut bytes = size;
    if shards.len() > 1 {
        if !shards.iter().all(|s| exists(s)) {
            return;
        }
        bytes = shards.iter().map(|s| stores::file_size(s).unwrap_or(0)).sum();
    }
    models.push(LocalModel {
        path: f.path.clone(),
        title: f.title.clone(),
        publisher: f.publisher.clone(),
        origin: f.kind.origin().to_string(),
        quant: gguf::quant(&f.title),
        bytes,
        managed: place.kind == PlaceKind::Library,
        info,
        projectors: f.projectors.clone(),
        place: place.path.clone(),
    });
}

fn chosen() -> Place {
    Place::new(PlaceKind::Imported, "", false, "chosen")
}

fn imported_file(path: &str) -> StoreFile {
    StoreFile { path: path.to_string(), title: LocalModel::clean(path), publisher: String::new(), projectors: Models::projectors_for(path), kind: PlaceKind::Imported }
}

impl ModelFinder {
    pub fn new(file: impl Into<String>) -> ModelFinder {
        ModelFinder { file: file.into(), inner: Mutex::new(Inner::default()), last: Mutex::new(Last::default()) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn last(&self) -> std::sync::MutexGuard<'_, Last> {
        self.last.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Places read again in the last look (for checks 3f).
    pub fn places_read(&self) -> i32 {
        self.last().places_read
    }

    /// Model headers opened in the last look.
    pub fn headers_read(&self) -> i32 {
        self.last().headers_read
    }

    /// Model paths seen for the first time in the last look.
    pub fn new_paths(&self) -> Vec<String> {
        self.last().new.clone()
    }

    pub fn reports(&self) -> Vec<PlaceReport> {
        self.last().reports.clone()
    }

    pub fn loaded(&self) -> bool {
        self.lock().loaded
    }

    /// The places earlier drive sweeps found, however old, to show before sweeping again.
    pub fn cached_places(&self) -> Vec<Place> {
        let g = self.lock();
        g.sweep_order.iter().filter_map(|r| g.sweeps.get(r)).flat_map(|s| s.places.clone()).collect()
    }

    /// The suggestions of earlier sweeps.
    pub fn cached_suggestions(&self) -> Vec<Suggestion> {
        let g = self.lock();
        g.sweep_order.iter().filter_map(|r| g.sweeps.get(r)).flat_map(|s| s.suggestions.clone()).collect()
    }

    /// The last report kept for a place: its state and when it was read.
    pub fn place_state(&self, path: &str) -> Option<(String, String, usize)> {
        let g = self.lock();
        g.places.get(path).map(|e| (e.state.clone(), e.checked.clone(), e.files.len()))
    }

    /// Reads what earlier looks found. A missing or unreadable file means nothing is known yet.
    pub fn load(&self) {
        let mut g = self.lock();
        g.loaded = true;
        g.clear();
        let Ok(bytes) = std::fs::read(&self.file) else { return };
        let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&crate::imports::decode_text(&bytes)) else { return };
        if root.get("version").and_then(|v| v.as_i64()) != Some(2) {
            return;
        }
        for p in root.get("places").and_then(|v| v.as_array()).into_iter().flatten() {
            let Some(o) = p.as_object() else { continue };
            let Some(po) = o.get("place").and_then(|v| v.as_object()) else { continue };
            let place = load_place(po);
            let mut e = Entry {
                state: o.get("state").and_then(|v| v.as_str()).unwrap_or("ok").to_string(),
                checked: s(o, "checked"),
                dirs: HashMap::new(),
                files: Vec::new(),
                place,
            };
            for (k, v) in o.get("dirs").and_then(|v| v.as_object()).into_iter().flatten() {
                e.dirs.insert(k.clone(), v.as_i64().unwrap_or(0));
            }
            for f in o.get("files").and_then(|v| v.as_array()).into_iter().flatten() {
                let Some(fo) = f.as_object() else { continue };
                e.files.push(StoreFile {
                    path: s(fo, "path"),
                    title: s(fo, "title"),
                    publisher: s(fo, "publisher"),
                    projectors: fo.get("projectors").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
                    kind: PlaceKind::parse(&s(fo, "kind")).unwrap_or(e.place.kind),
                });
            }
            g.put_place(e);
        }
        for (k, v) in root.get("headers").and_then(|v| v.as_object()).into_iter().flatten() {
            if let Some(h) = v.as_object() {
                g.headers.insert(k.clone(), Header { size: n(h, "size", -1), stamp: n(h, "stamp", -1), info: load_gguf(h.get("gguf")) });
            }
        }
        for sw in root.get("sweeps").and_then(|v| v.as_array()).into_iter().flatten() {
            let Some(so) = sw.as_object() else { continue };
            let r = s(so, "root");
            let swept = Swept {
                root: r.clone(),
                places: so.get("places").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_object()).map(load_place).collect()).unwrap_or_default(),
                suggestions: so
                    .get("suggestions")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_object()).map(|x| Suggestion { path: s(x, "path"), files: n(x, "files", 0) as i32, bytes: n(x, "bytes", 0) }).collect())
                    .unwrap_or_default(),
                folders: n(so, "folders", 0) as i32,
                complete: b(so, "complete"),
            };
            if !g.sweeps.contains_key(&r) {
                g.sweep_order.push(r.clone());
            }
            g.sweeps.insert(r.clone(), swept);
            g.swept.insert(r, s(so, "checked"));
        }
    }

    fn write(&self, g: &Inner) {
        let places: Vec<Value> = g
            .order
            .iter()
            .filter_map(|k| g.places.get(k))
            .map(|e| {
                let mut dirs: Vec<(&String, &i64)> = e.dirs.iter().collect();
                dirs.sort();
                json!({
                    "place": save_place(&e.place),
                    "state": e.state,
                    "checked": e.checked,
                    "dirs": dirs.into_iter().map(|(k, v)| (k.clone(), json!(v))).collect::<Map<String, Value>>(),
                    "files": e.files.iter().map(|f| json!({
                        "path": f.path,
                        "title": f.title,
                        "publisher": f.publisher,
                        "projectors": f.projectors,
                        "kind": f.kind.key(),
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        let mut headers: Vec<(&String, &Header)> = g.headers.iter().collect();
        headers.sort_by(|a, b| a.0.cmp(b.0));
        let headers: Map<String, Value> = headers
            .into_iter()
            .map(|(k, h)| (k.clone(), json!({"size": h.size, "stamp": h.stamp, "gguf": h.info.as_ref().map(save_gguf)})))
            .collect();
        let sweeps: Vec<Value> = g
            .sweep_order
            .iter()
            .filter_map(|r| g.sweeps.get(r))
            .map(|sw| {
                json!({
                    "root": sw.root,
                    "checked": g.swept.get(&sw.root).cloned().unwrap_or_default(),
                    "complete": sw.complete,
                    "folders": sw.folders,
                    "places": sw.places.iter().map(save_place).collect::<Vec<_>>(),
                    "suggestions": sw.suggestions.iter().map(|x| json!({"path": x.path, "files": x.files, "bytes": x.bytes})).collect::<Vec<_>>(),
                })
            })
            .collect();
        let root = json!({"version": 2, "places": places, "headers": headers, "sweeps": sweeps});
        let file = Path::new(&self.file);
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let temp = format!("{}.tmp", self.file);
        if std::fs::write(&temp, root.to_string()).is_ok() {
            let _ = std::fs::rename(&temp, file);
        }
    }

    // ---- Sweeping drives -----------------------------------------------------------------

    /// Sweeps each root that has not been swept completely in the last 24 hours (or every root
    /// when forced). Roots in `patient` get no time limit.
    pub fn sweeps(&self, roots: &[String], force: bool, patient: &HashSet<String>, progress: Option<&dyn Fn(LookProgress)>, cancel: &Cancel) -> Result<Vec<Swept>> {
        let mut result = Vec::new();
        for (i, r) in roots.iter().enumerate() {
            let (known, when) = {
                let g = self.lock();
                (g.sweeps.get(r).cloned(), g.swept.get(r).cloned().unwrap_or_default())
            };
            if let Some(k) = known.filter(|k| k.complete) {
                let fresh = chrono::DateTime::parse_from_rfc3339(&when)
                    .ok()
                    .is_some_and(|at| chrono::Utc::now().signed_duration_since(at).to_std().is_ok_and(|d| d < SWEEP_AGAIN) || chrono::Utc::now() < at);
                if !force && fresh {
                    result.push(k);
                    continue;
                }
            }
            if !Path::new(r).is_dir() {
                continue;
            }
            let budget = if patient.contains(r) { None } else { Some(Budget::new(SLOW_AFTER)) };
            let total = roots.len() as i32;
            let report = |count: i32| {
                if let Some(p) = progress {
                    p(LookProgress { current: r.clone(), done: i as i32, total, folders: count });
                }
            };
            let s = stores::sweep(r, stores::SWEEP_DEPTH, cancel, budget.as_ref(), Some(&report))?;
            {
                let mut g = self.lock();
                if !g.sweeps.contains_key(r) {
                    g.sweep_order.push(r.clone());
                }
                g.sweeps.insert(r.clone(), s.clone());
                g.swept.insert(r.clone(), crate::iso_now());
            }
            result.push(s);
        }
        let g = self.lock();
        self.write(&g);
        Ok(result)
    }

    // ---- Looking -------------------------------------------------------------------------

    fn unchanged(&self, e: &Entry) -> bool {
        if e.state != "ok" || e.dirs.is_empty() {
            return false;
        }
        if e.dirs.iter().any(|(dir, stamp)| stores::stamp(dir) != *stamp) {
            return false;
        }
        let g = self.lock();
        for f in &e.files {
            if !exists(&f.path) {
                return false;
            }
            let Some(h) = g.headers.get(&f.path) else { return false };
            match (stores::file_size(&f.path), stores::file_stamp(&f.path)) {
                (Ok(size), Ok(stamp)) if size == h.size && stamp == h.stamp => {}
                _ => return false,
            }
        }
        true
    }

    fn info(&self, path: &str, size: i64, stamp: i64) -> Option<Gguf> {
        {
            let g = self.lock();
            if let Some(h) = g.headers.get(path).filter(|h| h.size == size && h.stamp == stamp) {
                return h.info.clone();
            }
        }
        self.last().headers_read += 1;
        let info = gguf::read(path);
        self.lock().headers.insert(path.to_string(), Header { size, stamp, info: info.clone() });
        info
    }

    /// The models in what was found before, without touching the disk beyond checking that the
    /// files are still there. Used to show the Library at once while a look runs.
    pub fn remembered(&self, plan: &[Place], imports: &[String]) -> Vec<LocalModel> {
        let mut models = Vec::new();
        let mut seen = HashSet::new();
        {
            let g = self.lock();
            for place in plan {
                let Some(e) = g.places.get(&place.path) else { continue };
                for f in &e.files {
                    if !seen.insert(f.path.clone()) {
                        continue;
                    }
                    if let Some(h) = g.headers.get(&f.path).filter(|_| exists(&f.path)) {
                        add(&mut models, place, f, h.size, h.info.clone());
                    }
                }
            }
            for path in imports_of(imports) {
                if !seen.insert(path.clone()) {
                    continue;
                }
                if let Some(h) = g.headers.get(&path).filter(|_| exists(&path)) {
                    add(&mut models, &chosen(), &imported_file(&path), h.size, h.info.clone());
                }
            }
        }
        Models::remember(&models);
        models
    }

    /// Reads every place in the plan (models.md 2.6.7): a place whose folders and files have not
    /// changed since the last look is not read again. Then the files the editor chose one by
    /// one. A file found in two places stays with the first. Added folders, and places in
    /// `patient` excepted, stop after 15 seconds and are reported slow.
    pub fn look(
        &self,
        plan: &[Place],
        imports: &[String],
        patient: &HashSet<String>,
        progress: Option<&dyn Fn(LookProgress, Option<&PlaceReport>)>,
        cancel: &Cancel,
    ) -> Result<Vec<LocalModel>> {
        *self.last() = Last::default();
        let (before, first) = {
            let g = self.lock();
            let before: HashSet<String> = g.places.values().flat_map(|e| e.files.iter().map(|f| f.path.clone())).collect();
            let first = before.is_empty() && g.places.is_empty();
            (before, first)
        };
        let mut models: Vec<LocalModel> = Vec::new();
        let mut seen = HashSet::new();
        let mut reports = Vec::new();
        let mut new_paths = Vec::new();
        let imported = imports_of(imports);
        let total = plan.len() as i32 + if imported.is_empty() { 0 } else { 1 };
        let tell = |p: LookProgress, r: Option<&PlaceReport>| {
            if let Some(f) = progress {
                f(p, r);
            }
        };
        for (i, place) in plan.iter().enumerate() {
            cancel.check()?;
            tell(LookProgress { current: place.path.clone(), done: i as i32, total, folders: 0 }, None);
            let mut e = self.lock().places.get(&place.path).cloned();
            if !Path::new(&place.path).is_dir() {
                let r0 = PlaceReport { place: place.clone(), state: "missing".into(), models: 0, new: 0, bytes: 0, reread: false };
                tell(LookProgress { current: place.path.clone(), done: i as i32 + 1, total, folders: 0 }, Some(&r0));
                reports.push(r0);
                continue;
            }
            let mut reread = false;
            let stale = match &e {
                None => true,
                Some(x) => x.place.kind != place.kind || !self.unchanged(x),
            };
            if stale {
                reread = true;
                self.last().places_read += 1;
                let mut dirs = HashMap::new();
                let budget = if place.auto || patient.contains(&place.path) { None } else { Some(Budget::new(SLOW_AFTER)) };
                let files = stores::read(place, &mut dirs, budget.as_ref());
                let entry = Entry {
                    place: place.clone(),
                    state: if budget.as_ref().is_some_and(Budget::expired) { "slow" } else { "ok" }.into(),
                    checked: crate::iso_now(),
                    dirs,
                    files,
                };
                self.lock().put_place(entry.clone());
                e = Some(entry);
            }
            let e = e.expect("entry");
            let (mut count, mut fresh, mut bytes) = (0, 0, 0i64);
            for f in &e.files {
                if !seen.insert(f.path.clone()) {
                    continue;
                }
                if !exists(&f.path) {
                    continue;
                }
                let (Ok(size), Ok(stamp)) = (stores::file_size(&f.path), stores::file_stamp(&f.path)) else { continue };
                let info = self.info(&f.path, size, stamp);
                let before_count = models.len();
                add(&mut models, place, f, size, info);
                if models.len() > before_count {
                    count += 1;
                    bytes += models[models.len() - 1].bytes;
                    if !first && !before.contains(&f.path) {
                        fresh += 1;
                        new_paths.push(f.path.clone());
                    }
                }
            }
            let report = PlaceReport { place: place.clone(), state: e.state.clone(), models: count, new: fresh, bytes, reread };
            tell(LookProgress { current: place.path.clone(), done: i as i32 + 1, total, folders: 0 }, Some(&report));
            reports.push(report);
        }
        for path in &imported {
            if !seen.insert(path.clone()) || !exists(path) {
                continue;
            }
            let (Ok(size), Ok(stamp)) = (stores::file_size(path), stores::file_stamp(path)) else { continue };
            let info = self.info(path, size, stamp);
            add(&mut models, &chosen(), &imported_file(path), size, info);
        }
        {
            let mut g = self.lock();
            // Places no longer in the plan, and headers of files no longer listed anywhere, are forgotten.
            let planned: HashSet<&String> = plan.iter().map(|p| &p.path).collect();
            let gone: Vec<String> = g.places.keys().filter(|k| !planned.contains(k)).cloned().collect();
            for k in gone {
                g.places.remove(&k);
            }
            let places = std::mem::take(&mut g.places);
            g.order.retain(|k| places.contains_key(k));
            g.places = places;
            let listed: HashSet<String> = g.places.values().flat_map(|p| p.files.iter().map(|f| f.path.clone())).chain(imported.iter().cloned()).collect();
            g.headers.retain(|k, _| listed.contains(k));
            self.write(&g);
        }
        {
            let mut last = self.last();
            last.new = new_paths;
            last.reports = reports;
        }
        Models::remember(&models);
        Ok(models)
    }
}
