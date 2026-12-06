//! The one place the interface calls into the core crate (`newsroom`).
//!
//! Everything the pages need from the core goes through these functions, callable from any
//! thread. Where `newsroom::` already offers the call it is used; otherwise the function has
//! the signature the interface needs and a body that returns empty data or an "available
//! soon" error, marked `// CORE:` so it can be wired later.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use std::sync::{Arc, Mutex, OnceLock};

pub type Res<T> = Result<T, String>;

pub use newsroom::desk::{Person, Picture, Spot};
use newsroom::desk::{self as nd, Desk};

/// Cancellation token shared with background work.
#[derive(Clone, Default)]
pub struct Cancel(pub newsroom::Cancel);

impl Cancel {
    pub fn new() -> Self {
        Cancel(newsroom::Cancel::new())
    }
    pub fn cancel(&self) {
        self.0.cancel()
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
    /// Err("cancelled") once cancelled.
    pub fn check(&self) -> Res<()> {
        if self.is_cancelled() { Err(CANCELLED.into()) } else { Ok(()) }
    }
}

pub const CANCELLED: &str = "\u{0}cancelled";

pub type Report<'a> = &'a (dyn Fn(&str) + Send + Sync);

fn soon<T>() -> Res<T> {
    Err("Available soon.".into())
}

// ---- data types (mirroring windows/Newsroom records) ----------------------------------

#[derive(Clone, Debug, Default)]
pub struct Article {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub body: String,
    pub date: String,
    pub feed: i64,
    pub seen: String,
    pub links: String,
}

impl Article {
    pub fn domain(&self) -> String {
        crate::fmt::domain(&self.url)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Claim {
    pub text: String,
    pub source: i64,
    pub quote: String,
}

#[derive(Clone, Debug, Default)]
pub struct Subject {
    pub name: String,
    pub kind: String,
    pub role: String,
}

#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub title: String,
    pub summary: String,
    pub claims: Vec<Claim>,
    pub open_question: String,
    pub subjects: Vec<Subject>,
}

#[derive(Clone, Debug, Default)]
pub struct Figure {
    pub id: i64,
    pub case_id: i64,
    pub name: String,
    pub kind: String,
    pub role: String,
    pub file: String,
    pub credit: String,
    pub license: String,
    pub page: String,
    pub origin: String,
    pub confirmed: bool,
}

impl Figure {
    pub fn has_picture(&self) -> bool {
        !self.file.is_empty() && Path::new(&self.file).exists()
    }
}



#[derive(Clone, Debug, Default)]
pub struct CaseMeta {
    pub states: Vec<String>,
    pub people: Vec<Person>,
    pub layout: Vec<(String, Spot)>,
}

impl CaseMeta {
    pub fn state(&self, claim: usize) -> String {
        self.states.get(claim).cloned().unwrap_or_else(|| "unverified".into())
    }
    pub fn verified(&self, claims: usize) -> usize {
        (0..claims).filter(|i| self.state(*i) == "verified").count()
    }
}

#[derive(Clone, Debug, Default)]
pub struct CaseFile {
    pub id: i64,
    pub draft: Draft,
    pub status: String,
    pub notes: String,
    pub checks: i32,
    pub model: String,
    pub date: String,
    pub meta: CaseMeta,
}

impl CaseFile {
    pub fn fact_check(&self) -> i64 {
        let n = self.draft.claims.len();
        if n == 0 { 0 } else { (100 * self.meta.verified(n) / n) as i64 }
    }
    pub fn legal_clear(&self) -> bool {
        self.meta.people.iter().all(|p| p.legal == "cleared")
    }
}

/// A followed source (sources.md 1.1).
pub use newsroom::desk::Feed;

#[derive(Clone, Debug, Default)]
pub struct Run {
    pub id: i64,
    pub topic: String,
    pub model: String,
    pub state: String,
    pub trace: String,
    pub date: String,
}

#[derive(Clone, Debug, Default)]
pub struct Exhibit {
    pub id: i64,
    pub source: i64,
    pub file: String,
    pub description: String,
    pub model: String,
}

#[derive(Clone, Debug, Default)]
pub struct Lead {
    pub anchor: String,
    pub sources: Vec<Article>,
    pub score: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Holdings {
    pub sources: i64,
    pub passages: i64,
    pub embedded: i64,
    pub facts: i64,
    pub parties: i64,
    pub confidential: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Hit {
    pub kind: String,
    pub id: i64,
    pub source: i64,
    pub title: String,
    pub text: String,
    pub date: String,
    pub score: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Narrow {
    pub kind: String,
    pub year: i32,
    pub case_id: i64,
    pub trusted: bool,
    pub confidential: bool,
}

impl Default for Narrow {
    fn default() -> Self {
        Narrow { kind: String::new(), year: 0, case_id: 0, trusted: false, confidential: true }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub count: i64,
    pub created: String,
}

#[derive(Clone, Debug, Default)]
pub struct Kept {
    pub id: i64,
    pub collection: i64,
    pub kind: String,
    pub reference: i64,
    pub note: String,
    pub position: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Watch {
    pub id: i64,
    pub query: String,
    pub seen: i64,
    pub created: String,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub id: i64,
    pub article: i64,
    pub taken: String,
    pub sha256: String,
    pub file: String,
    pub archive: String,
}

#[derive(Clone, Debug, Default)]
pub struct PartyRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub facts: i64,
    pub sources: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Fact {
    pub id: i64,
    pub subject: i64,
    pub subject_name: String,
    pub subject_kind: String,
    pub relation: String,
    pub object: i64,
    pub object_name: String,
    pub object_kind: String,
    pub value: String,
    pub date: String,
    pub source: i64,
    pub quote: String,
    pub status: String,
    /// `model`, `record` or `editor`.
    pub origin: String,
    /// `stated`, `alleged`, `disputed`, `planned`, `reported` or `not` (did not happen).
    pub modality: String,
    /// The core's own fact, for the calls that take one.
    pub raw: Option<Arc<newsroom::memory::Fact>>,
}

impl Fact {
    /// "{subject} {phrase} {object}" with the date in brackets when known, and how sure the
    /// source is when it does not state it as plain fact (Fact.Sentence).
    pub fn sentence(&self) -> String {
        let phrase = relation_phrase(&self.relation);
        let obj = if self.object_name.is_empty() { &self.value } else { &self.object_name };
        let mut s = format!("{} {} {}", self.subject_name, phrase, obj);
        if !self.date.is_empty() {
            s.push_str(&format!(" ({})", self.date));
        }
        match self.modality.as_str() {
            "" | "stated" => {}
            "not" => s.push_str(" [did not happen]"),
            m => s.push_str(&format!(" [{m}]")),
        }
        s
    }
}

#[derive(Clone, Debug, Default)]
pub struct Link {
    pub id: i64,
    pub case_id: i64,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub score: f64,
    pub status: String,
    pub facts: Vec<i64>,
    /// `kind:a-b` (actor ids of the two ends for chains).
    pub signature: String,
    /// The pattern that made it.
    pub pattern: String,
    /// How well the evidence holds it up, 0-1.
    pub confidence: f64,
    /// The lines for it and against it (`{id}\t{text}`), joined by `\n`.
    pub support: String,
    pub against: String,
    /// A dismissal reason key, or "".
    pub reason: String,
    /// The core's own link, for the calls that take one.
    pub raw: Option<Arc<newsroom::memory::Link>>,
}

#[derive(Clone, Debug, Default)]
pub struct FollowUp {
    pub id: i64,
    pub case_id: i64,
    pub link: i64,
    pub question: String,
    pub tool: String,
    pub argument: String,
    pub result: String,
    pub done: bool,
}

/// A fact back in play (Desk.Resurfaced).
#[derive(Clone, Debug, Default)]
pub struct Resurfaced {
    pub case_id: i64,
    pub case_title: String,
    pub fact: Fact,
    pub domain: String,
}


#[derive(Clone, Debug, Default)]
pub struct Brought {
    pub path: String,
    pub source: i64,
    pub note: String,
    pub added: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BackupContents {
    pub created: String,
    pub machine: String,
    pub files: i64,
    pub bytes: i64,
    pub sources: i64,
    pub facts: i64,
    pub cases: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportOptions {
    pub source_text: bool,
    pub trusted_only: bool,
    pub confidential: bool,
}

/// What an export would contain (Exports.Gather).
#[derive(Clone, Debug, Default)]
pub struct Bundle {
    pub inner: Option<Arc<newsroom::exports::Bundle>>,
    pub title: String,
    pub facts: i64,
    pub sources: i64,
    pub parties: i64,
    pub left_out: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EngineState {
    #[default]
    Idle,
    Loading,
    Ready,
}

#[derive(Clone, Debug, Default)]
pub struct GgufInfo {
    pub architecture: String,
    pub size_label: String,
    pub context_length: i64,
    pub has_template: bool,
    pub is_embedding: bool,
    /// A speech model audio.cpp runs (models.md 1.11), and its family.
    pub is_speech: bool,
    pub family: String,
    pub readable: bool,
    /// The header itself, for the memory estimate and the recommended settings.
    pub gguf: newsroom::gguf::Gguf,
}

#[derive(Clone, Debug, Default)]
pub struct LocalModel {
    pub path: String,
    pub title: String,
    pub publisher: String,
    pub origin: String,
    pub quant: String,
    pub bytes: i64,
    pub managed: bool,
    pub info: Option<GgufInfo>,
    pub projectors: Vec<String>,
    /// The place it was found in ("" for files chosen one by one).
    pub place: String,
}

impl LocalModel {
    pub fn is_embedding(&self) -> bool {
        self.info.as_ref().map(|i| i.is_embedding).unwrap_or(false)
    }

    pub fn is_speech(&self) -> bool {
        self.info.as_ref().map(|i| i.is_speech).unwrap_or(false)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Gpu {
    pub name: String,
    pub memory: i64,
    pub integrated: bool,
}

/// The runtime's view of this machine (Machine.cs).
#[derive(Clone, Debug, Default)]
pub struct Machine {
    pub backend: String,
    pub gpus: Vec<Gpu>,
    pub ram: i64,
    pub shared_memory: bool,
}

impl Machine {
    pub fn gpu_memory(&self) -> i64 {
        self.gpus.iter().map(|g| g.memory).sum()
    }
    pub fn is_gpu(&self) -> bool {
        self.backend != "CPU" && !self.backend.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Processor {
    pub name: String,
    pub performance: i64,
    pub efficient: i64,
    pub threads: i64,
    pub cache: i64,
    pub arch: String,
    pub features: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum AdapterKind {
    #[default]
    Gpu,
    Npu,
}

#[derive(Clone, Debug, Default)]
pub struct Adapter {
    pub name: String,
    pub kind: AdapterKind,
    pub id: i64,
    pub dedicated: i64,
    pub shared: i64,
    pub integrated: bool,
    pub driver: String,
}

#[derive(Clone, Debug, Default)]
pub struct AdapterReading {
    pub load: Option<f64>,
    pub dedicated: Option<i64>,
    pub shared: Option<i64>,
    pub temperature: Option<f64>,
    pub watts: Option<f64>,
    pub watt_limit: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Reading {
    pub cpu: Option<f64>,
    pub ram_used: i64,
    pub ram_total: i64,
    pub adapters: HashMap<i64, AdapterReading>,
}

#[derive(Clone, Debug, Default)]
pub struct HubRepo {
    pub id: String,
    pub downloads: i64,
    pub likes: i64,
    pub updated: String,
    pub task: String,
}

#[derive(Clone, Debug, Default)]
pub struct Part {
    pub name: String,
    pub bytes: i64,
    pub hash: String,
}

#[derive(Clone, Debug, Default)]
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
        quant_of(&self.name)
    }
}

#[derive(Clone, Debug, Default)]
pub struct HubFiles {
    pub weights: Vec<Weight>,
    pub projectors: Vec<Weight>,
}

#[derive(Clone, Debug, Default)]
pub struct StreamStats {
    pub tokens_per_second: f64,
    pub tokens: i64,
    pub first_token_ms: f64,
    pub load_seconds: f64,
}

#[derive(Clone, Debug, Default)]
pub struct TrialResult {
    pub model: String,
    pub found: i64,
    pub total: i64,
    pub invented: i64,
    pub facts: i64,
    pub exact_quotes: i64,
    pub seconds: f64,
    pub when: String,
}

/// One advisor tier (Quick, Balanced, Best) for this machine.
#[derive(Clone, Debug, Default)]
pub struct Pick {
    pub key: String,
    pub family: String,
    pub search: String,
    pub quant: String,
    pub estimate: i64,
    pub strength: String,
}

/// A resolved download for a pick.
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    pub repo: String,
    pub publisher: String,
    pub weight: Weight,
    pub projector: Option<Weight>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Gpu,
    Shared,
    Cpu,
    TooLarge,
}

// ---- the session ----------------------------------------------------------------------

static DESK: Mutex<Option<Desk>> = Mutex::new(None);

/// Runs `f` with the open desk.
fn with_desk<T>(f: impl FnOnce(&Desk) -> newsroom::Result<T>) -> Res<T> {
    let g = DESK.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_ref() {
        Some(d) => f(d).map_err(|e| match e {
            newsroom::Error::Cancelled => CANCELLED.to_string(),
            e => e.to_string(),
        }),
        None => Err("The newsroom is not open.".into()),
    }
}

/// A read that shows nothing when it fails.
fn read<T: Default>(f: impl FnOnce(&Desk) -> newsroom::Result<T>) -> T {
    with_desk(f).unwrap_or_default()
}

fn art(a: nd::Article) -> Article {
    Article { id: a.id, title: a.title, url: a.url, body: a.body, date: a.date, feed: a.feed, seen: a.seen, links: a.links }
}

fn case_of(c: nd::CaseFile) -> CaseFile {
    CaseFile {
        id: c.id,
        draft: Draft {
            title: c.draft.title,
            summary: c.draft.summary,
            claims: c.draft.claims.into_iter().map(|k| Claim { text: k.text, source: k.source, quote: k.quote }).collect(),
            open_question: c.draft.open_question,
            subjects: c.draft.subjects.unwrap_or_default().into_iter().map(|s| Subject { name: s.name, kind: s.kind, role: s.role }).collect(),
        },
        status: c.status,
        notes: c.notes,
        checks: c.checks,
        model: c.model,
        date: c.date,
        meta: CaseMeta { states: c.meta.states, people: c.meta.people, layout: c.meta.layout },
    }
}

fn figure(f: nd::Figure) -> Figure {
    Figure {
        id: f.id,
        case_id: f.case,
        name: f.name,
        kind: f.kind,
        role: f.role,
        file: f.file,
        credit: f.credit,
        license: f.license,
        page: f.page,
        origin: f.origin,
        confirmed: f.confirmed,
    }
}

fn fact_of(f: newsroom::memory::Fact) -> Fact {
    let raw = Some(Arc::new(f.clone()));
    Fact {
        raw,
        id: f.id,
        subject: f.subject,
        subject_name: f.subject_name,
        subject_kind: f.subject_kind,
        relation: f.relation,
        object: f.object,
        object_name: f.object_name,
        object_kind: f.object_kind,
        value: f.value,
        date: f.date,
        source: f.source,
        quote: f.quote,
        status: f.status,
        origin: f.origin,
        modality: f.modality,
    }
}

fn party_row(p: newsroom::holdings::PartyRow) -> PartyRow {
    PartyRow { id: p.id, name: p.name, kind: p.kind, facts: p.facts as i64, sources: p.sources as i64 }
}

fn contents(c: newsroom::backup::Contents) -> BackupContents {
    BackupContents { created: c.created, machine: c.machine, files: c.files as i64, bytes: c.bytes, sources: c.sources as i64, facts: c.facts as i64, cases: c.cases as i64 }
}

struct State {
    root: PathBuf,
    settings: HashMap<String, String>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static CHANGED: OnceLock<Mutex<Vec<Box<dyn Fn() + Send + Sync>>>> = OnceLock::new();

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE
        .get_or_init(|| Mutex::new(State { root: PathBuf::new(), settings: HashMap::new() }))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// The newsroom folder: `REDSTRING_HOME` if set and not empty, else `$XDG_DATA_HOME/RedStringNews`.
pub fn newsroom_folder() -> PathBuf {
    if let Ok(h) = std::env::var("REDSTRING_HOME") {
        if !h.is_empty() {
            return PathBuf::from(h);
        }
    }
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local").join("share"));
    base.join("RedStringNews")
}

pub fn root() -> PathBuf {
    state().root.clone()
}

/// Backup.ApplyPending(root): the path of the kept previous data, or empty.
pub fn backup_apply_pending(root: &Path) -> String {
    newsroom::backup::apply_pending(root).unwrap_or_else(|e| format!("{e}"))
}

/// Protection.ApplyPending(root): a note, or empty.
pub fn protection_apply_pending(root: &Path) -> String {
    newsroom::protection::apply_pending(root)
}

/// Opens the desk and the models for this newsroom folder.
pub fn open(root: &Path) -> Res<()> {
    state().root = root.to_path_buf();
    let d = Desk::open(root).map_err(|e| e.to_string())?;
    // Settings changed before the desk opened go into it now.
    let early: Vec<(String, String)> = state().settings.drain().collect();
    for (k, v) in early {
        let _ = d.set(&k, &v);
    }
    d.set_embedder(Box::new(newsroom::models::ModelsEmbedder::new(root)));
    *DESK.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
    open_models(root);
    Ok(())
}

/// Disposes the desk and the models.
pub fn close() {
    *DESK.lock().unwrap_or_else(|e| e.into_inner()) = None;
    close_models();
}

pub fn setting(key: &str) -> String {
    match with_desk(|d| d.setting(key)) {
        Ok(v) => v,
        Err(_) => state().settings.get(key).cloned().unwrap_or_default(),
    }
}

/// A setting, or `fallback` when it was never set.
pub fn setting_or(key: &str, fallback: &str) -> String {
    match with_desk(|d| d.setting_or(key, fallback)) {
        Ok(v) => v,
        Err(_) => state().settings.get(key).cloned().unwrap_or_else(|| fallback.to_string()),
    }
}

pub fn set_setting(key: &str, value: &str) {
    if with_desk(|d| d.set(key, value)).is_err() {
        state().settings.insert(key.to_string(), value.to_string());
    }
}

/// Research.SecContact.
pub fn set_sec_contact(contact: &str) {
    newsroom::research::set_sec_contact(contact);
}

/// models.Changed: raised from any thread when the engine or downloads change.
pub fn on_models_changed(f: Box<dyn Fn() + Send + Sync>) {
    CHANGED.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap().push(f);
}

pub fn clear_models_changed() {
    if let Some(m) = CHANGED.get() {
        m.lock().unwrap().clear();
    }
}

fn raise_changed() {
    if let Some(m) = CHANGED.get() {
        for f in m.lock().unwrap().iter() {
            f();
        }
    }
}

// ---- desk: wire, cases, runs ----------------------------------------------------------

pub fn articles() -> Vec<Article> {
    read(|d| d.articles()).into_iter().map(art).collect()
}

pub fn article(id: i64) -> Option<Article> {
    read(|d| d.article_by_id(id)).map(art)
}

pub fn cases() -> Vec<CaseFile> {
    read(|d| d.cases()).into_iter().map(case_of).collect()
}

pub fn case(id: i64) -> Option<CaseFile> {
    cases().into_iter().find(|c| c.id == id)
}

/// Index.Leads(articles).
pub fn leads(articles: &[Article]) -> Vec<Lead> {
    let rows: Vec<nd::Article> = articles.iter().map(art_to).collect();
    newsroom::wire::leads(&rows).into_iter().map(|l| Lead { anchor: l.anchor, sources: l.sources.into_iter().map(art).collect(), score: l.score }).collect()
}

/// Index.Search(scope, query, limit).
pub fn search_articles(scope: &[Article], query: &str, limit: usize) -> Vec<Article> {
    let rows: Vec<nd::Article> = scope.iter().map(art_to).collect();
    newsroom::wire::search(&rows, query, limit).into_iter().map(art).collect()
}

pub fn feeds() -> Vec<Feed> {
    read(|d| d.feeds())
}

// ---- sources (sources.md) -------------------------------------------------------------

/// What a lookup needs from the desk (followed sources, recent titles), read here first.
pub fn sources_view() -> Res<newsroom::sources::DeskView> {
    with_desk(newsroom::sources::DeskView::of)
}

/// Sources.Follow: adds the checked rows; the new source ids and whether a story was added.
pub fn sources_follow(rows: &[newsroom::sources::Candidate]) -> Res<(Vec<i64>, bool)> {
    with_desk(|d| newsroom::sources::follow(d, rows))
}

/// Sources.Backfill on a desk of its own: refresh the new sources and read their last 30 days.
pub fn sources_backfill(ids: &[i64], report: Report, cancel: &Cancel) -> Res<i64> {
    cancel.check()?;
    let d = worker_desk()?;
    newsroom::sources::backfill(&d, ids, &|s| report(s), &cancel.0).map(|n| n as i64).map_err(err)
}

// ---- scores (scores.md) -----------------------------------------------------------------

/// Every source as the engine keeps it (with its feed, seen time and links), newest first.
pub fn desk_articles() -> Vec<nd::Article> {
    read(|d| d.articles())
}

/// The research calls since `since`, oldest first.
pub fn research_calls(since: chrono::DateTime<chrono::Utc>) -> Vec<newsroom::scores::Call> {
    read(|d| d.calls(since))
}

/// Run id → the case it saved.
pub fn run_cases() -> HashMap<i64, i64> {
    read(|d| d.run_cases())
}

/// Desk.MoveFeed(id, url).
pub fn move_feed(id: i64, url: &str) -> Res<()> {
    with_desk(|d| d.move_feed(id, url))
}

/// True when the desk already follows this address.
pub fn is_yours(url: &str) -> bool {
    read(|d| d.is_yours(url))
}

/// Wire.Refresh of some sources only, on a desk of its own.
pub fn wire_refresh_only(ids: &[i64], report: Report, cancel: &Cancel) -> Res<i64> {
    cancel.check()?;
    let d = worker_desk()?;
    newsroom::wire::refresh_only(&d, &|s| report(s), &cancel.0, Some(ids)).map(|n| n as i64).map_err(err)
}

/// Sources.Discover(site, others, no watch) for each of `sites`, off the interface thread:
/// the first proposed feed of each, with the site it was found on.
pub fn discover_feeds(view: &newsroom::sources::DeskView, sites: &[String], report: Report, cancel: &Cancel) -> Res<Vec<(String, newsroom::sources::Candidate)>> {
    let mut out = Vec::new();
    for site in sites {
        cancel.check()?;
        report(&format!("Checking {site}"));
        let host = url::Url::parse(site).ok().and_then(|u| u.host_str().map(str::to_string));
        let others = view.others(host.as_deref());
        match newsroom::sources::discover(site, &others, false, &|_| {}, &cancel.0, "") {
            Ok(found) => {
                if let Some(c) = found.into_iter().find(|c| c.state == "proposed" && c.checked) {
                    out.push((site.clone(), c));
                }
            }
            Err(_) if cancel.0.is_cancelled() => return Err(CANCELLED.to_string()),
            Err(_) => {}
        }
    }
    Ok(out)
}

/// Research.Resting(host).
pub fn research_resting(host: &str) -> bool {
    newsroom::research::resting(host)
}

pub fn feed_enabled(id: i64, on: bool) {
    let _ = with_desk(|d| d.feed_enabled(id, on));
}

pub fn remove_feed(id: i64) {
    let _ = with_desk(|d| d.remove_feed(id));
}

pub fn add_feed(url: &str) -> Res<()> {
    with_desk(|d| d.add_feed(url))
}

pub fn holdings() -> Holdings {
    let h = with_desk(|d| d.holdings()).ok();
    let conf = read(|d| d.confidential().map(|s| s.len() as i64));
    match h {
        Some(h) => Holdings {
            sources: h.sources as i64,
            passages: h.passages as i64,
            embedded: h.embedded as i64,
            facts: h.facts as i64,
            parties: h.actors as i64,
            confidential: conf,
        },
        None => Holdings::default(),
    }
}

/// desk.AddArticle → true when added, false when already on the wire.
pub fn add_article(title: &str, url: &str, body: &str, date: &str) -> Res<bool> {
    with_desk(|d| d.add_article(title, url, body, date))
}

/// Wire.Refresh → number of new articles.
pub fn wire_refresh(report: Report, cancel: &Cancel) -> Res<i64> {
    cancel.check()?;
    let d = worker_desk()?;
    newsroom::wire::refresh(&d, &|s| report(s), &cancel.0).map(|n| n as i64).map_err(err)
}

/// Wire.Extract(url) → body.
pub fn wire_extract(url: &str, cancel: &Cancel) -> Res<String> {
    newsroom::wire::extract(url, &cancel.0).map_err(err)
}

/// Discovery.Sweep.
pub fn discovery_sweep(report: Report, cancel: &Cancel) -> Res<()> {
    with_worker(|d, m| newsroom::discovery::sweep(d, m, &|s| report(s), &cancel.0))
}

pub fn runs() -> Vec<Run> {
    read(|d| d.runs())
        .into_iter()
        .map(|r| Run { id: r.id, topic: r.topic, model: r.model, state: r.state, trace: r.trace, date: r.date })
        .collect()
}

/// Investigator.Investigate → case id.
pub fn investigate(topic: &str, model: &str, report: Report, cancel: &Cancel) -> Res<i64> {
    with_worker(|d, m| newsroom::investigator::Investigator::new(d, m).investigate(topic, model, &|s| report(s), &cancel.0))
}

/// Investigator.ReadWire(n) → reports read.
pub fn read_wire(n: i64, model: &str, report: Report, cancel: &Cancel) -> Res<i64> {
    with_worker(|d, m| newsroom::investigator::Investigator::new(d, m).read_wire(n, model, &|s| report(s), &cancel.0)).map(|n| n as i64)
}

/// Sample.Load → case id.
pub fn sample_load() -> Res<i64> {
    with_desk(newsroom::sample::load)
}

pub fn sample_remove() -> Res<()> {
    with_desk(newsroom::sample::remove)
}

// ---- know your desk (guide.md) -------------------------------------------------------------

pub use newsroom::guide::{Item as GuideItem, Progress as GuideProgress, Tip as GuideTip};

/// desk.Welcome(): true once, for a newsroom with no work.
pub fn welcome() -> Res<bool> {
    with_desk(|d| d.welcome())
}

/// desk.CatchUp().
pub fn catch_up() -> Res<i64> {
    with_desk(|d| d.catch_up()).map(|n| n as i64)
}

/// desk.Did(id): true the first time.
pub fn guide_did(id: &str) -> Res<bool> {
    with_desk(|d| d.did(id))
}

/// desk.Done().
pub fn guide_done() -> Vec<String> {
    read(|d| d.done())
}

/// desk.Proficiency().
pub fn proficiency() -> Vec<GuideProgress> {
    read(|d| d.proficiency())
}

/// desk.NextStep().
pub fn next_step() -> Option<GuideItem> {
    read(|d| d.next_step())
}

/// desk.Tips().
pub fn tips() -> bool {
    with_desk(|d| d.tips()).unwrap_or(true)
}

/// desk.SetTips(on).
pub fn set_tips(on: bool) {
    let _ = with_desk(|d| d.set_tips(on));
}

/// desk.TakeTip(id).
pub fn take_tip(id: &str) -> Option<GuideTip> {
    read(|d| d.take_tip(id))
}

/// desk.IsSample(case).
pub fn is_sample(case: i64) -> bool {
    read(|d| d.is_sample(case))
}

/// The model marker the sample case carries.
pub fn sample_marker() -> String {
    newsroom::sample::MODEL.into()
}

pub fn transition(id: i64, status: &str) -> Res<()> {
    with_desk(|d| d.transition(id, status))
}

pub fn review(id: i64, notes: &str, mask: i32) -> Res<()> {
    with_desk(|d| d.review(id, notes, mask))
}

pub fn save_meta(id: i64, meta: &CaseMeta) -> Res<()> {
    let m = nd::CaseMeta { states: meta.states.clone(), people: meta.people.clone(), layout: meta.layout.clone() };
    with_desk(|d| d.save_meta(id, &m))
}

pub fn revise(id: i64, title: &str, summary: &str, question: &str, claims: &[String]) -> Res<()> {
    let refs: Vec<&str> = claims.iter().map(|s| s.as_str()).collect();
    with_desk(|d| {
        let Some(c) = d.cases()?.into_iter().find(|c| c.id == id) else { return Ok(()) };
        d.revise(&c, title, summary, question, &refs)
    })
}

pub fn figures(case: i64) -> Vec<Figure> {
    read(|d| d.figures(case)).into_iter().map(figure).collect()
}

pub fn all_figures() -> Vec<Figure> {
    let ids: Vec<i64> = read(|d| d.cases()).into_iter().map(|c| c.id).collect();
    ids.into_iter().flat_map(figures).collect()
}

pub fn add_figure(case: i64, name: &str, kind: &str, role: &str) -> Res<()> {
    with_desk(|d| d.add_figure(case, name, kind, role))
}

pub fn remove_figure(case: i64, name: &str) -> Res<()> {
    with_desk(|d| d.remove_figure(case, name))
}

pub fn set_picture(case: i64, name: &str, file: &str, picture: Option<&Picture>, confirmed: bool) -> Res<()> {
    with_desk(|d| d.set_picture(case, name, file, picture, confirmed))
}

pub fn confirm_figure(case: i64, name: &str) -> Res<()> {
    with_desk(|d| d.confirm_figure(case, name))
}

pub fn exhibits(article: i64) -> Vec<Exhibit> {
    read(|d| d.exhibits())
        .into_iter()
        .filter(|e| e.source == article)
        .map(|e| Exhibit { id: e.id, source: e.source, file: e.file, description: e.description, model: e.model })
        .collect()
}

/// desk.Exhibit(source, file, description, model) → true when new.
pub fn exhibit(source: i64, file: &str, description: &str, model: &str) -> Res<bool> {
    with_desk(|d| {
        let existed = d.exhibits()?.iter().any(|e| e.source == source && e.file == file);
        d.exhibit(source, file, description, model)?;
        Ok(!existed)
    })
}

/// Copies a picked file into `media/` named by its SHA-256 (via a `.part` temp file).
pub fn keep_media(path: &Path) -> Res<String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
    let media = root().join("media");
    std::fs::create_dir_all(&media).map_err(|e| e.to_string())?;
    let target = media.join(format!("{}{ext}", newsroom::sha256_hex(&bytes)));
    if !target.exists() {
        // Atomic (temp file + rename), encrypted when the newsroom's files are.
        newsroom::protection::write_file(&root(), &target, &bytes).map_err(err)?;
    }
    Ok(target.to_string_lossy().to_string())
}

/// The bytes of one of the newsroom's files (pictures, exhibits, kept copies), decrypted when
/// the newsroom's files are encrypted.
pub fn media_bytes(file: &str) -> Res<Vec<u8>> {
    newsroom::protection::read_file(&root(), Path::new(file)).map_err(err)
}

/// A path another app can open for one of the newsroom's files (a private decrypted copy when
/// the file is encrypted).
pub fn readable_copy(file: &str) -> Res<PathBuf> {
    newsroom::protection::readable_copy(&root(), Path::new(file)).map_err(err)
}

/// Removes decrypted copies opened in other apps during the last run.
pub fn clear_open_copies() {
    newsroom::protection::clear_open_copies();
}

/// Models.Describe for an exhibit file → the model's observation.
pub fn describe_exhibit(file: &str, model: &str, cancel: &Cancel) -> Res<String> {
    let data = media_bytes(file)?;
    let media = newsroom::research::sniff(&data).map(String::from).unwrap_or_else(|| media_type_of(file));
    with_models(|m| {
        m.ready(model, &|_| {}, &cancel.0, false)?;
        m.describe(&media, &data, &cancel.0)
    })
}

/// The copilot's answer for a case.
pub fn copilot(case: i64, question: &str, model: &str, cancel: &Cancel) -> Res<String> {
    let c = with_desk(|d| d.cases())?.into_iter().find(|c| c.id == case).ok_or("That case is gone.")?;
    let system = newsroom::shared::prompt("copilot-system.txt").map_err(err)?;
    let user = newsroom::shared::prompt("copilot-user.txt").map_err(err)?.replace("{{draftJson}}", &c.draft.to_json()).replace("{{question}}", question);
    with_models(|m| {
        m.ready(model, &|_| {}, &cancel.0, false)?;
        m.chat(system.trim_end(), user.trim_end(), &cancel.0, None, newsroom::llm::DEFAULT_MAX_TOKENS)
    })
}

/// Desk.NameKey.
pub fn name_key(name: &str) -> String {
    Desk::name_key(name)
}

// ---- memory ----------------------------------------------------------------------------

pub fn search(query: &str, vector: Option<&[f32]>, mode: &str, narrow: &Narrow, limit: usize) -> Vec<Hit> {
    let n = newsroom::holdings::Narrow { kind: narrow.kind.clone(), year: narrow.year, case: narrow.case_id, trusted: narrow.trusted, confidential: narrow.confidential };
    read(|d| d.search(query, vector, mode, &n, limit))
        .into_iter()
        .map(|h| Hit { kind: h.kind, id: h.id, source: h.source, title: h.title, text: h.text, date: h.date, score: h.score })
        .collect()
}

pub fn can_search_vectors() -> bool {
    with_desk(|d| Ok(d.can_search_vectors())).unwrap_or(false)
}

pub fn vectors_query(query: &str, timeout_secs: u64) -> Res<Vec<f32>> {
    let cancel = newsroom::Cancel::new();
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(timeout_secs));
        c2.cancel();
    });
    let d = worker_desk()?;
    let v = d.vectors().ok_or("Search by meaning is unavailable.")?;
    v.query(&d, query, &|_| {}, &cancel).map_err(err)?.ok_or_else(|| "Search by meaning is unavailable.".into())
}

/// desk.Vectors.CatchUp → items indexed.
pub fn vectors_catch_up(cap: Option<i64>, report: Report, cancel: &Cancel) -> Res<i64> {
    let d = worker_desk()?;
    let Some(v) = d.vectors() else { return Ok(0) };
    v.catch_up(&d, &|s| report(s), &cancel.0, cap.map(|c| c.max(0) as usize).unwrap_or(usize::MAX)).map(|n| n as i64).map_err(err)
}

pub fn add_watch(query: &str) -> Res<()> {
    with_desk(|d| d.add_watch(query))
}

/// Watches with the number of new sources since last seen.
pub fn watches() -> Vec<(Watch, i64)> {
    read(|d| {
        let mut out = Vec::new();
        for w in d.watches()? {
            let n = d.fresh(&w)? as i64;
            out.push((Watch { id: w.id, query: w.query, seen: w.seen, created: w.created }, n));
        }
        Ok(out)
    })
}

pub fn seen_watch(id: i64) {
    let _ = with_desk(|d| d.seen_watch(id));
}

pub fn drop_watch(id: i64) {
    let _ = with_desk(|d| d.drop_watch(id));
}

pub fn resurfaced(n: usize) -> Vec<Resurfaced> {
    let list = read(|d| d.resurfaced(n));
    list.into_iter()
        .map(|(c, f)| {
            let domain = article(f.source).map(|a| a.domain()).unwrap_or_default();
            Resurfaced { case_id: c.id, case_title: c.draft.title.clone(), fact: fact_of(f), domain }
        })
        .collect()
}

pub fn collections() -> Vec<Collection> {
    read(|d| d.collections()).into_iter().map(|c| Collection { id: c.id, name: c.name, count: c.count as i64, created: c.created }).collect()
}

pub fn create_collection(name: &str) -> Res<i64> {
    with_desk(|d| d.add_collection(name))
}

/// desk.AddToCollection(id, items) → new items added.
pub fn add_to_collection(id: i64, items: &[(String, i64)]) -> Res<i64> {
    let refs: Vec<(&str, i64)> = items.iter().map(|(k, i)| (k.as_str(), *i)).collect();
    with_desk(|d| d.add_to_collection(id, &refs).map(|n| n as i64))
}

pub fn rename_collection(id: i64, name: &str) -> Res<()> {
    with_desk(|d| d.rename_collection(id, name))
}

pub fn delete_collection(id: i64) -> Res<()> {
    with_desk(|d| d.delete_collection(id))
}

pub fn items(collection: i64) -> Vec<Kept> {
    read(|d| d.items(collection))
        .into_iter()
        .map(|k| Kept { id: k.id, collection: k.collection, kind: k.kind, reference: k.reference, note: k.note, position: k.position as i64 })
        .collect()
}

pub fn note_item(id: i64, note: &str) {
    let _ = with_desk(|d| d.note_item(id, note));
}

pub fn move_item(id: i64, delta: i64) {
    let _ = with_desk(|d| d.move_item(id, delta as i32));
}

pub fn remove_item(id: i64) {
    let _ = with_desk(|d| d.remove_item(id));
}

/// The sources of a case (its own collection).
pub fn case_sources(case: i64) -> Vec<i64> {
    read(|d| d.case_sources(case))
}

/// desk.AddCaseSources → sources added.
pub fn add_case_sources(case: i64, sources: &[i64]) -> Res<i64> {
    with_desk(|d| {
        let before = d.case_sources(case)?.len();
        d.add_case_sources(case, sources)?;
        Ok((d.case_sources(case)?.len() - before) as i64)
    })
}

/// The sources behind chosen items (sources; passages → article; facts → source; parties → their facts' sources).
pub fn sources_of(items: &[(String, i64)]) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for (kind, id) in items {
        let found: Vec<i64> = match kind.as_str() {
            "source" => vec![*id],
            "passage" => passage(*id).map(|p| vec![p.0]).unwrap_or_default(),
            "fact" => fact(*id).map(|f| vec![f.source]).unwrap_or_default(),
            "party" => party_sources(*id),
            _ => Vec::new(),
        };
        for s in found {
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

pub fn is_confidential(article: i64) -> bool {
    read(|d| d.is_confidential(article))
}

pub fn set_confidential(article: i64, on: bool) -> Res<()> {
    with_desk(|d| d.set_confidential(article, on))
}

/// The source kind of an article (wire, web, reference, record, document, paper, file).
pub fn source_kind(article: i64) -> String {
    read(|d| d.article_by_id(article)).map(|a| newsroom::holdings::source_kinds::of(&a).to_string()).unwrap_or_else(|| "web".into())
}

/// desk.OriginOf(article).
pub fn origin_of(article: i64) -> String {
    read(|d| d.origin_of(article))
}

pub fn facts_of_source(article: i64) -> Vec<Fact> {
    read(|d| d.facts_from(&[article])).into_iter().map(fact_of).collect()
}

pub fn fact(id: i64) -> Option<Fact> {
    read(|d| d.facts_by_ids(&[id])).into_iter().next().map(fact_of)
}

pub fn passage(id: i64) -> Option<(i64, i64, String)> {
    read(|d| d.passages_of(&[id])).into_iter().next().map(|p| (p.article, p.number as i64, p.text))
}

pub fn cases_using(article: i64) -> Vec<CaseFile> {
    let ids = read(|d| d.cases_by_source()).remove(&article).unwrap_or_default();
    cases().into_iter().filter(|c| ids.contains(&c.id)).collect()
}

pub fn snapshots(article: i64) -> Vec<Snapshot> {
    read(|d| d.snapshots(article))
        .into_iter()
        .map(|s| Snapshot { id: s.id, article: s.article, taken: s.taken, sha256: s.sha256, file: s.file, archive: s.archive })
        .collect()
}

/// Snapshots.Keep → the kept copy, or None when there is nothing to keep.
pub fn snapshots_keep(article: i64, cancel: &Cancel) -> Res<Option<Snapshot>> {
    let d = worker_desk()?;
    let a = d.article_by_id(article).map_err(err)?.ok_or("That source is gone.")?;
    let s = newsroom::snapshots::keep(&d, &a, &|u, c| newsroom::research::raw(u, c), &cancel.0).map_err(err)?;
    Ok(s.map(|s| Snapshot { id: s.id, article: s.article, taken: s.taken, sha256: s.sha256, file: s.file, archive: s.archive }))
}

/// Facts.Read → new facts.
pub fn facts_read(article: i64, model: &str, cancel: &Cancel) -> Res<i64> {
    with_worker(|d, m| {
        let a = d.article_by_id(article)?.ok_or_else(|| newsroom::Error::InvalidOperation("That source is gone.".into()))?;
        newsroom::llm::Chat::ready(m, model, &|_| {}, &cancel.0)?;
        newsroom::facts::read(d, m, &a, model, &cancel.0)
    })
    .map(|n| n as i64)
}

pub fn judge_fact(id: i64, ok: bool) -> Res<()> {
    with_desk(|d| d.judge_fact(id, ok))
}

pub fn edit_fact(id: i64, relation: &str, target: &str, kind: &str, date: &str) -> Res<()> {
    with_desk(|d| d.edit_fact(id, relation, target, kind, date))
}

/// Facts.Day: normalises a date the editor typed.
pub fn facts_day(s: &str) -> String {
    newsroom::facts::day(s)
}

#[allow(clippy::too_many_arguments)]
pub fn add_editor_fact(article: i64, subject: &str, subject_kind: &str, relation: &str, object: &str, object_kind: &str, date: &str, quote: &str) -> Res<()> {
    with_desk(|d| {
        let Some(a) = d.article_by_id(article)? else { return Ok(()) };
        d.add_editor_fact(subject, subject_kind, relation, object, object_kind, date, &a, quote).map(|_| ())
    })
}

/// Removes kept copy files, then desk.Forget(article).
pub fn forget(article: i64) -> Res<()> {
    for s in snapshots(article) {
        let _ = std::fs::remove_file(&s.file);
    }
    with_desk(|d| d.forget(article))
}

pub fn party(id: i64) -> Option<PartyRow> {
    read(|d| d.party(id)).map(party_row)
}

pub fn party_facts(id: i64) -> Vec<Fact> {
    read(|d| d.facts_about(id)).into_iter().map(fact_of).collect()
}

pub fn party_aliases(id: i64) -> Vec<String> {
    read(|d| d.aliases(id))
}

pub fn party_sources(id: i64) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for f in party_facts(id) {
        if !out.contains(&f.source) {
            out.push(f.source);
        }
    }
    out
}

/// desk.Parties(text, n).
pub fn parties(text: &str, n: usize) -> Vec<PartyRow> {
    read(|d| d.parties(text, n as i64)).into_iter().map(party_row).collect()
}

/// desk.Split(id, alias) → the new party.
pub fn split_party(id: i64, alias: &str) -> Res<i64> {
    with_desk(|d| d.split(id, alias))
}

pub fn merge_parties(id: i64, other: i64) -> Res<()> {
    with_desk(|d| d.merge(id, other))
}

/// desk.Known(name): actor ids for a name.
pub fn known(name: &str) -> Vec<i64> {
    read(|d| d.known(name)).map(|a| vec![a.id]).unwrap_or_default()
}

/// Investigator.Lookup(tool, name) → the result text.
pub fn lookup(tool: &str, name: &str, report: Report, cancel: &Cancel) -> Res<String> {
    with_worker(|d, m| newsroom::investigator::Investigator::new(d, m).lookup(tool, name, &|s| report(s), &cancel.0))
}

// ---- exports, safekeeping, imports ------------------------------------------------------

/// Exports.Gather(desk, title, items with notes, options).
pub fn export_gather(title: &str, items: &[(String, i64, String)], options: &ExportOptions) -> Res<Bundle> {
    let things: Vec<(&str, i64, &str)> = items.iter().map(|(k, i, n)| (k.as_str(), *i, n.as_str())).collect();
    let o = newsroom::exports::ExportOptions { source_text: options.source_text, trusted_only: options.trusted_only, confidential: options.confidential };
    let b = with_desk(|d| newsroom::exports::gather(d, title, &things, &o))?;
    Ok(Bundle {
        title: b.title.clone(),
        facts: b.facts.len() as i64,
        sources: b.sources.len() as i64,
        parties: b.parties.len() as i64,
        left_out: b.left_out as i64,
        inner: Some(Arc::new(b)),
    })
}

/// The text of a format for the preview (`dossier`, `facts`, `timeline`, `citations`, `json`, `graph`).
pub fn export_preview(bundle: &Bundle, format: &str) -> Res<String> {
    let Some(b) = bundle.inner.clone() else { return Ok(String::new()) };
    let f = if format == "pack" { "dossier" } else { format };
    with_desk(|d| newsroom::exports::render(d, &b, f))
}

pub fn export_write(bundle: &Bundle, format: &str, path: &Path, options: &ExportOptions) -> Res<()> {
    let Some(b) = bundle.inner.clone() else { return Err("Nothing to export.".into()) };
    let o = newsroom::exports::ExportOptions { source_text: options.source_text, trusted_only: options.trusted_only, confidential: options.confidential };
    with_desk(|d| newsroom::exports::write(d, &b, format, path, &o))
}

/// (encrypted, pending: Some(true) = encrypt next start, Some(false) = decrypt).
pub fn protection_state() -> (bool, Option<bool>) {
    let r = root();
    let pending = match newsroom::protection::pending(&r).as_str() {
        "encrypt" => Some(true),
        "decrypt" => Some(false),
        _ => None,
    };
    (newsroom::protection::encrypted(&r), pending)
}

pub fn protection_request(on: bool) -> Res<()> {
    newsroom::protection::request(&root(), on).map_err(|e| e.to_string())
}

pub fn protection_cancel() -> Res<()> {
    newsroom::protection::cancel(&root()).map_err(|e| e.to_string())
}

/// Backup.Create → what the backup holds.
pub fn backup_create(path: &Path, report: Report, cancel: &Cancel) -> Res<BackupContents> {
    with_desk(|d| newsroom::backup::create(d, path, &|s: &str| report(s), &cancel.0)).map(contents)
}

pub fn backup_inspect(path: &Path) -> Res<BackupContents> {
    newsroom::backup::inspect(path).map(contents).map_err(|e| e.to_string())
}

pub fn backup_stage(path: &Path) -> Res<()> {
    newsroom::backup::stage(&root(), path).map_err(|e| e.to_string())
}

pub fn backup_unstage() -> Res<()> {
    newsroom::backup::unstage(&root()).map_err(|e| e.to_string())
}

pub fn backup_staged() -> bool {
    newsroom::backup::staged(&root())
}

/// Imports.Supported: file extensions that can be brought in.
pub fn import_supported() -> Vec<String> {
    newsroom::imports::supported().into_iter().map(|s| s.to_string()).collect()
}

pub fn import_bring(paths: &[String], confidential: bool, report: Report, cancel: &Cancel) -> Res<Vec<Brought>> {
    let p: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    // Read before the newsroom is held: the reader runs while it is.
    let (model, speech, reader) = (setting("model"), setting("speech"), projector());
    let mut readers = newsroom::imports::LinuxReaders::new();
    readers.speech = Some(Box::new(move |path: &Path, progress: &dyn Fn(&str), cancel: &newsroom::Cancel| hear(&model, &speech, &reader, path, progress, cancel)));
    with_desk(|d| newsroom::imports::bring(d, &p, confidential, &readers, &|s: &str| report(s), &cancel.0))
        .map(|v| v.into_iter().map(|b| Brought { path: b.path, source: b.source, note: b.note, added: b.added }).collect())
}

// ---- connections -----------------------------------------------------------------------

fn link_of(l: newsroom::memory::Link) -> Link {
    let raw = Some(Arc::new(l.clone()));
    Link {
        id: l.id,
        case_id: l.case,
        kind: l.kind,
        title: l.title,
        detail: l.detail,
        score: l.score,
        status: l.status,
        facts: l.facts,
        signature: l.signature,
        pattern: l.pattern,
        confidence: l.confidence,
        support: l.support,
        against: l.against,
        reason: l.reason,
        raw,
    }
}

/// desk.Links(case): the links not dismissed.
pub fn links(case: i64) -> Vec<Link> {
    read(|d| d.links(case)).into_iter().map(link_of).collect()
}

/// desk.AllLinks(case): dismissed ones too (accepted first, dismissed last, then by score).
pub fn all_links(case: i64) -> Vec<Link> {
    read(|d| d.all_links(case)).into_iter().map(link_of).collect()
}

/// desk.FactsByIds(ids).
pub fn facts_by_ids(ids: &[i64]) -> Vec<Fact> {
    read(|d| d.facts_by_ids(ids)).into_iter().map(fact_of).collect()
}

/// desk.JudgeLink(id, status, reason).
pub fn judge_link_why(id: i64, status: &str, reason: &str) -> Res<()> {
    with_desk(|d| d.judge_link(id, status, reason))
}

/// Breakers.Reasons: the dismissal reasons, key and text, in file order.
pub fn dismiss_reasons() -> Vec<(String, String)> {
    newsroom::breakers::reasons().map(|r| r.to_vec()).unwrap_or_default()
}

// ---- views (board.md) ------------------------------------------------------------------

pub use newsroom::views::{LinkFilter, Path as WhyPath};

/// One layer strings are drawn in: id, name and string colour (`#RRGGBB`).
#[derive(Clone, Debug, Default)]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub string: String,
}

fn layer(l: &newsroom::views::Layer) -> Layer {
    Layer { id: l.id.clone(), name: l.name.clone(), string: l.string.clone() }
}

/// Layers.All.
pub fn layers() -> Vec<Layer> {
    newsroom::views::layers().map(|all| all.iter().map(layer).collect()).unwrap_or_default()
}

fn raw_facts(facts: &[Fact]) -> Vec<&newsroom::memory::Fact> {
    facts.iter().filter_map(|f| f.raw.as_deref()).collect()
}

/// Layers.Of(facts): the layer most of the facts are in.
pub fn layer_of(facts: &[Fact]) -> Layer {
    newsroom::views::layer_of_facts(&raw_facts(facts)).map(layer).unwrap_or_default()
}

/// Layers.Width(confidence): a string's width on the board.
pub fn layer_width(confidence: f64) -> f64 {
    newsroom::views::width(confidence)
}

/// filter.Apply(links, facts).
pub fn filter_links(filter: &LinkFilter, links: &[Link], facts: &HashMap<i64, Fact>) -> Vec<Link> {
    let mut kept = Vec::new();
    for l in links {
        let of: Vec<&newsroom::memory::Fact> = l.facts.iter().filter_map(|id| facts.get(id)).filter_map(|f| f.raw.as_deref()).collect();
        let Some(raw) = l.raw.as_deref() else { continue };
        if filter.keeps(raw, &of).unwrap_or(false) {
            kept.push(l.clone());
        }
    }
    kept
}

/// desk.WhyNotConnected(case, a, b).
pub fn why_not(case: i64, a: i64, b: i64) -> Res<Vec<WhyPath>> {
    with_desk(|d| d.why_not_connected(case, a, b))
}

// ---- stories (stories.md) --------------------------------------------------------------

pub use newsroom::memory::Fact as RawFact;
pub use newsroom::stories::{Hypothesis, Step};

/// Stories.Settle(link, facts): the steps that would settle a link.
pub fn settle(link: &Link, facts: &[Fact]) -> Vec<Step> {
    match link.raw.as_deref() {
        Some(l) => newsroom::stories::settle(l, &raw_facts(facts)),
        None => Vec::new(),
    }
}

pub fn hypotheses(case: i64) -> Vec<Hypothesis> {
    read(|d| d.hypotheses(case))
}

/// Stories.Brief(h, titles of its sources).
pub fn brief(h: &Hypothesis, titles: &HashMap<i64, String>) -> String {
    newsroom::stories::brief(h, titles)
}

pub fn watched(case: i64, key: &str) -> bool {
    read(|d| d.watched(case, key))
}

pub fn doubted(case: i64, key: &str) -> bool {
    read(|d| d.doubted(case, key))
}

pub fn watch_hypothesis(case: i64, key: &str, on: bool) -> Res<()> {
    with_desk(|d| if on { d.watch_hypothesis(case, key) } else { d.unwatch_hypothesis(case, key) })
}

/// desk.AddSettle(case, key) → follow-ups added.
pub fn add_settle(case: i64, key: &str) -> Res<i64> {
    with_desk(|d| d.add_settle(case, key)).map(|n| n as i64)
}

/// desk.Doubt(case, models) → follow-ups added (the model must be ready).
pub fn doubt(case: i64, cancel: &Cancel) -> Res<i64> {
    with_worker(|d, m| d.doubt(case, &*m, &cancel.0)).map(|n| n as i64)
}

// ---- packs (board.md 4) ----------------------------------------------------------------

/// A pack as the Packs tab shows it.
#[derive(Clone, Debug, Default)]
pub struct PackInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub about: String,
    pub patterns: i64,
    pub breakers: i64,
    pub lenses: i64,
    pub domains: i64,
    pub builtin: bool,
}

fn pack_info(p: &newsroom::packs::Pack, builtin: bool) -> PackInfo {
    PackInfo {
        id: p.id.clone(),
        name: p.name.clone(),
        version: p.version.clone(),
        author: p.author.clone(),
        about: p.about.clone(),
        patterns: p.sets.iter().map(|s| s.patterns.len() as i64).sum(),
        breakers: p.breakers.len() as i64,
        lenses: p.lenses.len() as i64,
        domains: p.domains.len() as i64,
        builtin,
    }
}

/// desk.AllPacks(): those that come with the app, then the imported ones.
pub fn all_packs() -> Vec<PackInfo> {
    let builtin: Vec<String> = newsroom::packs::builtin().map(|b| b.iter().map(|p| p.id.clone()).collect()).unwrap_or_default();
    read(|d| d.all_packs()).iter().map(|p| pack_info(p, builtin.contains(&p.id))).collect()
}

/// A learned or named pattern: its `why` and `id`.
pub fn named_patterns() -> Vec<(String, String)> {
    read(|d| d.named_patterns()).iter().map(pattern_line).collect()
}

pub fn learned_patterns() -> Vec<(String, String)> {
    read(|d| d.learned_patterns()).iter().map(pattern_line).collect()
}

fn pattern_line(p: &serde_json::Value) -> (String, String) {
    let s = |k: &str| match &p[k] {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.clone(),
        v => v.to_string(),
    };
    (s("why"), s("id"))
}

/// A harvested scheme: its first template's name and summary, case count and flags.
#[derive(Clone, Debug, Default)]
pub struct SchemeInfo {
    pub name: String,
    pub summary: String,
    pub count: i64,
    pub flags: Vec<String>,
}

pub fn harvest_library() -> Vec<SchemeInfo> {
    read(|d| d.harvest_library())
        .into_iter()
        .map(|s| SchemeInfo { name: s.first.name.clone(), summary: s.first.summary.clone(), count: s.count() as i64, flags: s.flags })
        .collect()
}

/// desk.FollowsEnforcement(): every feed of enforcement news is on the wire (harvest.md 7.1).
pub fn follows_enforcement() -> bool {
    read(|d| d.follows_enforcement())
}

/// desk.FollowEnforcement() → how many feeds were added.
pub fn follow_enforcement() -> Res<i64> {
    with_desk(|d| d.follow_enforcement()).map(|n| n as i64)
}

/// The names of Harvest.Feeds, in order.
pub fn enforcement_feed_names() -> Vec<String> {
    newsroom::harvest::feeds().map(|f| f.iter().map(|(name, _)| name.clone()).collect()).unwrap_or_default()
}

/// Harvest.Waiting(desk).Count: the enforcement records on the wire not read yet.
pub fn harvest_waiting() -> i64 {
    read(|d| newsroom::harvest::waiting(d, newsroom::harvest::EACH_REFRESH)).len() as i64
}

/// Harvest.Wire → how many templates were kept; `None` when the schemes could not be read
/// (the line `Schemes could not be read: <message>` was reported).
pub fn harvest_wire(report: Report, cancel: &Cancel) -> Res<Option<i64>> {
    use newsroom::Error as E;
    with_worker(|d, m| match newsroom::harvest::wire(d, m, &|s| report(s), &cancel.0) {
        Ok(kept) => Ok(Some(kept as i64)),
        Err(e @ (E::Http(..) | E::InvalidData(_) | E::InvalidOperation(_) | E::Io(_) | E::Other(_))) if !cancel.is_cancelled() => {
            report(&format!("Schemes could not be read: {e}"));
            Ok(None)
        }
        Err(e) => Err(e),
    })
}

/// Learned.Origin(pattern, desk.AllPacks()): where a link's pattern came from, or "".
pub fn link_origin(pattern: &str) -> String {
    read(|d| Ok(newsroom::learn::origin(pattern, d.all_packs()?.iter().map(|p| p.as_ref()))))
}

// ---- own and suggested topics (sources.md 3.3a) ----------------------------------------

pub use newsroom::atlas::Topic;

/// desk.AllTopics(): the app's topics, then the editor's own.
pub fn all_topics() -> Vec<Topic> {
    with_desk(|d| d.all_topics()).unwrap_or_else(|_| newsroom::atlas::topics().to_vec())
}

/// desk.AddOwnTopic(text): the topic, the one already there, or `None` when the label makes none.
pub fn add_own_topic(text: &str) -> Option<Topic> {
    read(|d| d.add_own_topic(text))
}

/// desk.RemoveOwnTopic(key).
pub fn remove_own_topic(key: &str) -> Res<()> {
    with_desk(|d| d.remove_own_topic(key))
}

/// desk.SuggestedTopics().
pub fn suggested_topics() -> Vec<Topic> {
    read(|d| d.suggested_topics())
}

/// desk.TopicReason(key): why a suggested topic was suggested, or "".
pub fn topic_reason(key: &str) -> String {
    read(|d| d.topic_reason(key))
}

/// Topics.Ask → the labels of the ideas that were not kept before (sources.md 3.3b).
pub fn topics_ask(report: Report, cancel: &Cancel) -> Res<Vec<String>> {
    with_worker(|d, m| newsroom::topics::ask(d, m, &|s| report(s), &cancel.0)).map(|fresh| fresh.into_iter().map(|i| i.topic.label).collect())
}

/// Topics.Ask said quietly, after an investigation: a model that cannot be reached gives none.
pub fn topics_ask_quietly(cancel: &Cancel) -> Res<Vec<String>> {
    use newsroom::Error as E;
    with_worker(|d, m| match newsroom::topics::ask(d, m, &|_| {}, &cancel.0) {
        Ok(fresh) => Ok(fresh.into_iter().map(|i| i.topic.label).collect()),
        Err(E::Http(..) | E::Io(_) | E::InvalidOperation(_) | E::InvalidData(_) | E::Other(_)) if !cancel.is_cancelled() => Ok(Vec::new()),
        Err(e) => Err(e),
    })
}

/// Topics.Label(text).
pub fn topic_label(text: &str) -> String {
    newsroom::topics::label(text)
}

/// desk.ImportPack(folder) → the pack's name.
pub fn import_pack(folder: &Path) -> Res<String> {
    with_desk(|d| d.import_pack(folder)).map(|p| p.name)
}

pub fn remove_pack(id: &str) -> Res<()> {
    with_desk(|d| d.remove_pack(id))
}

/// desk.ExportPack / desk.ExportHarvest → the pack's name.
pub fn export_pack(harvest: bool, folder: &Path, id: &str, name: &str, author: &str, about: &str) -> Res<String> {
    with_desk(|d| if harvest { d.export_harvest(folder, id, name, author, about) } else { d.export_pack(folder, id, name, author, about) }).map(|p| p.name)
}

pub fn judge_link(id: i64, status: &str) -> Res<()> {
    with_desk(|d| d.judge_link(id, status, ""))
}

pub fn follow_ups(case: i64) -> Vec<FollowUp> {
    read(|d| d.follow_ups(case))
        .into_iter()
        .map(|f| FollowUp { id: f.id, case_id: f.case, link: f.link, question: f.question, tool: f.tool, argument: f.argument, result: f.result, done: f.status != "open" })
        .collect()
}

pub fn add_follow_up(case: i64, link: i64, question: &str, tool: &str, argument: &str) -> Res<()> {
    with_desk(|d| d.add_follow_up(case, link, question, tool, argument))
}

pub fn drop_follow_up(id: i64) -> Res<()> {
    with_desk(|d| d.drop_follow_up(id))
}

/// Investigator.Connect → new possible connections.
pub fn connect(case: i64, model: &str, report: Report, cancel: &Cancel) -> Res<i64> {
    with_worker(|d, m| newsroom::investigator::Investigator::new(d, m).connect(case, model, &|s| report(s), &cancel.0)).map(|n| n as i64)
}

/// Investigator.FollowUp → new possible connections.
pub fn follow_up_run(case: i64, model: &str, report: Report, cancel: &Cancel) -> Res<i64> {
    with_worker(|d, m| newsroom::investigator::Investigator::new(d, m).follow_up(case, model, &|s| report(s), &cancel.0)).map(|n| n as i64)
}

pub fn case_facts(case: i64) -> Vec<Fact> {
    let mut sources = case_sources(case);
    if let Some(c) = self::case(case) {
        for cl in &c.draft.claims {
            if !sources.contains(&cl.source) {
                sources.push(cl.source);
            }
        }
    }
    read(|d| d.facts_from(&sources)).into_iter().map(fact_of).collect()
}

pub fn total_facts() -> i64 {
    holdings().facts
}

// ---- research: pictures ----------------------------------------------------------------

/// Research.Pictures → (pictures, problems).
pub fn pictures(query: &str, kind: &str, context: &str, cancel: &Cancel) -> Res<(Vec<Picture>, Vec<String>)> {
    let mut problems = Vec::new();
    let found = newsroom::research::pictures(query, kind, context, &cancel.0, Some(&mut problems)).map_err(err)?;
    Ok((found, problems))
}

pub fn lead_image(article: i64, cancel: &Cancel) -> Option<Picture> {
    let a = read(|d| d.article_by_id(article))?;
    newsroom::research::lead_image(&a, &cancel.0).ok().flatten()
}

pub fn download_picture(p: &Picture, cancel: &Cancel) -> Res<String> {
    newsroom::research::download(p, &root(), &cancel.0).map_err(err)
}

pub fn fetch_bytes(url: &str, cancel: &Cancel) -> Res<Vec<u8>> {
    newsroom::research::bytes(url, &cancel.0).map_err(err)
}

/// Saves a local picture into media/ by SHA-256 after sniffing it; Err when not a picture.
pub fn keep_picture(path: &Path) -> Res<String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    match newsroom::research::sniff(&bytes) {
        Some(m) if m.starts_with("image/") => keep_media(path),
        _ => Err("That file is not a picture.".into()),
    }
}

// ---- models ----------------------------------------------------------------------------

use newsroom::models::{self as nm, Models};
pub use newsroom::advisor::Setup;

/// The engine. Long calls (load, stream, trial) hold the lock, so reads from the interface
/// use `try_lock` and fall back to the last values seen.
static MODELS: Mutex<Option<Models>> = Mutex::new(None);
static SEEN: Mutex<(EngineState, String, Vec<String>)> = Mutex::new((EngineState::Idle, String::new(), Vec::new()));
/// The last library scan, with the full headers (for KV estimates and cautions).
static LIBRARY: Mutex<Vec<newsroom::gguf::LocalModel>> = Mutex::new(Vec::new());
static SENSORS: Mutex<Option<newsroom::sensors::Sensors>> = Mutex::new(None);

fn engine_of(s: nm::EngineState) -> EngineState {
    match s {
        nm::EngineState::Idle => EngineState::Idle,
        nm::EngineState::Loading => EngineState::Loading,
        nm::EngineState::Ready => EngineState::Ready,
    }
}

/// Refreshes SEEN from the engine when it is free.
fn peek() -> (EngineState, String, Vec<String>) {
    if let Ok(g) = MODELS.try_lock() {
        if let Some(m) = g.as_ref() {
            *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = (engine_of(m.state()), m.loaded_model(), m.console());
        }
    }
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn with_models<T>(f: impl FnOnce(&mut Models) -> newsroom::Result<T>) -> Res<T> {
    let mut g = MODELS.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_mut() {
        Some(m) => {
            let r = f(m).map_err(|e| match e {
                newsroom::Error::Cancelled => CANCELLED.to_string(),
                e => e.to_string(),
            });
            *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = (engine_of(m.state()), m.loaded_model(), m.console());
            r
        }
        None => Err("The models are not open.".into()),
    }
}

fn art_to(a: &Article) -> nd::Article {
    nd::Article { id: a.id, title: a.title.clone(), url: a.url.clone(), body: a.body.clone(), date: a.date.clone(), feed: a.feed, seen: a.seen.clone(), links: a.links.clone() }
}

/// A desk of its own for long work off the interface thread (SQLite allows several
/// connections), so the interface's reads are not held up meanwhile.
fn worker_desk() -> Res<Desk> {
    let d = Desk::open(root()).map_err(err)?;
    d.set_embedder(Box::new(nm::ModelsEmbedder::new(root())));
    Ok(d)
}

/// Long work that needs the newsroom and the engine.
fn with_worker<T>(f: impl FnOnce(&Desk, &mut Models) -> newsroom::Result<T>) -> Res<T> {
    let d = worker_desk()?;
    with_models(|m| f(&d, m))
}

fn media_type_of(file: &str) -> String {
    let ext = Path::new(file).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
    .into()
}

fn open_models(root: &Path) {
    let m = Models::new(root);
    m.on_changed(raise_changed);
    *MODELS.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
    let h = sp::Hearing::new(root);
    h.on_changed(raise_changed);
    *HEARING_VIEW.lock().unwrap_or_else(|e| e.into_inner()) = Some(h.view());
    *HEARING.lock().unwrap_or_else(|e| e.into_inner()) = Some(h);
    *FINDER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn close_models() {
    *MODELS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *HEARING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *HEARING_VIEW.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn engine_state() -> EngineState {
    peek().0
}

/// The model file the engine has loaded, if any.
pub fn engine_model() -> String {
    peek().1
}

pub fn machine() -> Machine {
    let m = newsroom::machine::Machine::current();
    Machine {
        backend: nm::label(&nm::backend()).to_string(),
        gpus: m.gpus.iter().map(|g| Gpu { name: g.name.clone(), memory: g.memory, integrated: g.integrated }).collect(),
        ram: m.ram,
        shared_memory: m.shared_memory(),
    }
}

/// `CPU`, `CUDA` or `Vulkan`.
pub fn backend() -> String {
    nm::label(&nm::backend()).to_string()
}

pub fn gpu_problem() -> String {
    nm::gpu_problem()
}

pub fn runtime_build() -> String {
    Models::runtime_build()
}

/// MB to download on first load, or 0 when the runtime is installed.
pub fn runtime_download_mb() -> i64 {
    let installed = match MODELS.try_lock() {
        Ok(g) => g.as_ref().map(|m| m.runtime_installed()).unwrap_or(true),
        Err(_) => true,
    };
    if installed { 0 } else { Models::runtime_bytes() / 1_000_000 }
}

pub fn processor() -> Processor {
    let p = newsroom::devices::cpu();
    Processor {
        name: p.name,
        performance: p.performance as i64,
        efficient: p.efficient as i64,
        threads: p.threads as i64,
        cache: p.cache,
        arch: newsroom::machine::arch().to_string(),
        features: p.features,
    }
}

pub fn adapters() -> Vec<Adapter> {
    newsroom::devices::adapters()
        .into_iter()
        .map(|a| Adapter {
            name: a.name,
            kind: if a.kind == newsroom::devices::DeviceKind::Npu { AdapterKind::Npu } else { AdapterKind::Gpu },
            id: a.luid,
            dedicated: a.dedicated,
            shared: a.shared,
            integrated: a.integrated,
            driver: a.driver,
        })
        .collect()
}

pub fn installed_ram() -> i64 {
    newsroom::devices::installed_ram()
}

fn reading_of(r: &newsroom::sensors::AdapterReading) -> AdapterReading {
    AdapterReading { load: r.load, dedicated: r.dedicated, shared: r.shared, temperature: r.temperature, watts: r.watts, watt_limit: r.watt_limit }
}

/// Starts sampling (the strip appeared); the first reading compares with this moment.
pub fn sensors_start() {
    *SENSORS.lock().unwrap_or_else(|e| e.into_inner()) = Some(newsroom::sensors::Sensors::new());
}

pub fn sensors_stop() {
    *SENSORS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// One sample. NVML readings are laid over the adapters of the same name, in order.
pub fn sensors_read(adapters: &[Adapter]) -> Reading {
    let r = {
        let mut g = SENSORS.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(newsroom::sensors::Sensors::new).read()
    };
    let mut out = Reading {
        cpu: r.cpu,
        ram_used: r.ram_used,
        ram_total: r.ram_total,
        adapters: r.adapters.iter().map(|(k, v)| (*k, reading_of(v))).collect(),
    };
    let mut taken: HashMap<String, usize> = HashMap::new();
    for a in adapters {
        let Some((_, list)) = r.nvidia.iter().find(|(n, _)| *n == a.name) else { continue };
        let i = taken.entry(a.name.clone()).or_default();
        if let Some(nv) = list.get(*i) {
            let e = out.adapters.entry(a.id).or_default();
            e.load = nv.load.or(e.load);
            e.dedicated = nv.dedicated.or(e.dedicated);
            e.temperature = nv.temperature;
            e.watts = nv.watts;
            e.watt_limit = nv.watt_limit;
        }
        *i += 1;
    }
    out
}

/// The names of GPUs the runtime uses.
pub fn runtime_gpu_names() -> Vec<String> {
    if nm::backend() == "cpu" {
        return Vec::new();
    }
    newsroom::machine::Machine::current().gpus.iter().map(|g| g.name.clone()).collect()
}

fn info_of(g: &newsroom::gguf::Gguf) -> GgufInfo {
    GgufInfo {
        architecture: g.architecture.clone(),
        size_label: g.size_label.clone(),
        context_length: g.context_length,
        has_template: g.has_chat_template,
        is_embedding: g.is_embedding(),
        is_speech: g.is_speech(),
        family: g.family.clone(),
        readable: true,
        gguf: g.clone(),
    }
}

fn local_of(m: &newsroom::gguf::LocalModel) -> LocalModel {
    LocalModel {
        path: m.path.clone(),
        title: m.title.clone(),
        publisher: m.publisher.clone(),
        origin: m.origin.clone(),
        quant: m.quant.clone(),
        bytes: m.bytes,
        managed: m.managed,
        info: m.info.as_ref().map(info_of),
        projectors: m.projectors.clone(),
        place: m.place.clone(),
    }
}

/// The `imports` setting: one path per line.
pub fn imports() -> Vec<String> {
    setting("imports").lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}

pub fn set_imports(list: &[String]) {
    set_setting("imports", &list.join("\n"));
}

// ---- finding models (models.md 2.6, ui.md 11.9) ------------------------------------------

pub use newsroom::finder::{LookProgress, PlaceReport};
pub use newsroom::stores::{Place, PlaceKind, Suggestion};

static FINDER: Mutex<Option<Arc<newsroom::finder::ModelFinder>>> = Mutex::new(None);

/// The finder and its `models-found.json`.
fn finder() -> Arc<newsroom::finder::ModelFinder> {
    let mut g = FINDER.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(|| Arc::new(newsroom::finder::ModelFinder::new(root().join("models-found.json").to_string_lossy().to_string()))).clone()
}

/// A setting's lines, trimmed, empty ones left out.
pub fn lines(key: &str) -> Vec<String> {
    setting(key).split('\n').map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}

/// Saves lines, each once.
pub fn set_lines(key: &str, list: &[String]) {
    let mut seen = HashSet::new();
    let v: Vec<String> = list.iter().filter(|l| seen.insert(l.to_string())).cloned().collect();
    set_setting(key, &v.join("\n"));
}

/// The files chosen one by one, with the models in use.
pub fn model_imports() -> Vec<String> {
    let mut v = lines("imports");
    for k in ["model", "embedding", "speech"] {
        v.push(setting(k));
    }
    v.into_iter().filter(|p| !p.is_empty() && p != "off" && p != "model").collect()
}

/// The home folder.
pub fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn user() -> String {
    std::env::var("USER").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| Path::new(&home()).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Stores.Known for this computer, with the system-wide Ollama folders.
pub fn known_places() -> Vec<Place> {
    newsroom::stores::known(&env, &home(), &newsroom::stores::SYSTEM_OLLAMA)
}

/// The places to read: the library, known places, swept places, added folders; less hidden ones.
pub fn plan_places(swept: &[Place]) -> Vec<Place> {
    let library = root().join("models").to_string_lossy().to_string();
    newsroom::stores::plan(&library, &known_places(), swept, &lines("places"), &lines("places-hidden"))
}

/// Home, then the mounted drives, then the drives the editor added (models.md 2.6.4).
pub fn sweep_roots() -> Vec<String> {
    newsroom::stores::sweep_roots(&home(), &user(), &lines("places-drives"))
}

/// The roots swept without being added.
pub fn automatic_roots() -> Vec<String> {
    newsroom::stores::sweep_roots(&home(), &user(), &[])
}

/// Stores.Norm.
pub fn norm_path(path: &str) -> String {
    newsroom::stores::norm(path)
}

/// Whether `path` is `folder` or inside it.
pub fn inside(path: &str, folder: &str) -> bool {
    let p = path.trim_end_matches('/');
    let f = folder.trim_end_matches('/');
    p == f || p.starts_with(&format!("{f}/"))
}

/// The models found before, shown at once while a look runs (step 1 of 11.9.1).
pub fn library_remembered() -> (Vec<Place>, Vec<LocalModel>) {
    let f = finder();
    if !f.loaded() {
        f.load();
    }
    let plan = plan_places(&f.cached_places());
    let found = f.remembered(&plan, &model_imports());
    let out = found.iter().map(local_of).collect();
    *LIBRARY.lock().unwrap_or_else(|e| e.into_inner()) = found;
    (plan, out)
}

/// What one look found.
pub struct Look {
    pub plan: Vec<Place>,
    pub suggestions: Vec<Suggestion>,
    pub slow_roots: Vec<String>,
    pub models: Vec<LocalModel>,
    pub new_paths: Vec<String>,
}

/// Steps 2 to 4 of 11.9.1: sweeps the roots, plans, and reads every place. `planned` runs once
/// the plan is known; `progress` after each place. Reads the disk: call it off the interface
/// thread.
pub fn library_look(
    force: bool,
    patient: &HashSet<String>,
    sweeping: &dyn Fn(LookProgress),
    planned: &dyn Fn(&[Place], &[Suggestion], &[String]),
    progress: &dyn Fn(LookProgress, Option<PlaceReport>),
    cancel: &Cancel,
) -> Res<Look> {
    let f = finder();
    if !f.loaded() {
        f.load();
    }
    let imports = model_imports();
    let sweeps = f.sweeps(&sweep_roots(), force, patient, Some(&|p| sweeping(p)), &cancel.0).map_err(err)?;
    let swept: Vec<Place> = sweeps.iter().flat_map(|s| s.places.iter().cloned()).collect();
    let plan = plan_places(&swept);
    let dismissed = lines("places-dismissed");
    let suggestions: Vec<Suggestion> = sweeps
        .iter()
        .flat_map(|s| s.suggestions.iter().cloned())
        .filter(|x| !plan.iter().any(|p| inside(&x.path, &p.path)))
        .filter(|x| !dismissed.contains(&x.path))
        .collect();
    let slow_roots: Vec<String> = sweeps.iter().filter(|s| !s.complete).map(|s| s.root.clone()).collect();
    planned(&plan, &suggestions, &slow_roots);
    let found = f.look(&plan, &imports, patient, Some(&|p, r: Option<&PlaceReport>| progress(p, r.cloned())), &cancel.0).map_err(err)?;
    let models = found.iter().map(local_of).collect();
    *LIBRARY.lock().unwrap_or_else(|e| e.into_inner()) = found;
    Ok(Look { plan, suggestions, slow_roots, models, new_paths: f.new_paths() })
}

/// Models.Name: a model's name for people (its store title, else its cleaned file name).
pub fn model_name(path: &str) -> String {
    Models::name(path)
}

// ---- recordings (models.md 1.11, 2.7; data.md 14.5) -------------------------------------

use newsroom::speech as sp;

static HEARING: Mutex<Option<sp::Hearing>> = Mutex::new(None);
static HEARING_VIEW: Mutex<Option<sp::HearingView>> = Mutex::new(None);

pub use newsroom::speech::SpeechPick;

/// The speech models found, as Automatic tries them.
pub fn speech_models() -> Vec<String> {
    sp::rank(&Models::speech_models())
}

/// Whether audio.cpp has a build for this computer.
pub fn speech_runs() -> bool {
    sp::current().is_some()
}

/// How recordings are read now: ("audio.cpp" | "model" | "none", speech model path).
pub fn speech_route() -> (String, String) {
    let model = setting("model");
    let hears = !model.is_empty() && Path::new(&model).is_file() && !projector().is_empty();
    sp::choose(&setting("speech"), &Models::speech_models(), speech_runs(), hears)
}

/// Memory the speech model takes while a recording is written out, or 0.
pub fn recordings_memory() -> i64 {
    match speech_route() {
        (r, p) if r == "audio.cpp" => std::fs::metadata(&p).ok().filter(|m| m.is_file()).map(|m| sp::memory(m.len() as i64)).unwrap_or(0),
        _ => 0,
    }
}

/// Speech.Memory: what a speech model of this size takes while transcribing.
pub fn speech_memory(bytes: i64) -> i64 {
    sp::memory(bytes)
}

/// Speech.Name.
pub fn speech_name(path: &str) -> String {
    sp::name(path)
}

/// The audio.cpp build for this computer: (version, label, download bytes, installed).
pub fn speech_build() -> Option<(String, String, i64, bool)> {
    let b = sp::current()?;
    let installed = HEARING_VIEW.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|v| v.runtime_installed()).unwrap_or(false);
    Some((sp::active(), b.label().to_string(), b.bytes, installed))
}

/// Stops the speech server, unless a recording is being written out right now.
pub fn hearing_stop() {
    if let Ok(mut g) = HEARING.try_lock() {
        if let Some(h) = g.as_mut() {
            h.stop();
        }
    }
}

/// audio.cpp's last output lines.
pub fn hearing_console() -> Vec<String> {
    HEARING_VIEW.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|v| v.console()).unwrap_or_default()
}

/// The speech model a Recommended tier pairs with.
pub fn speech_pair(tier: &str, gpu_memory: i64) -> &'static SpeechPick {
    sp::pair(tier, gpu_memory)
}

pub fn speech_picks() -> &'static [SpeechPick] {
    &sp::PICKS
}

pub fn speech_pick_for(path: &str) -> Option<&'static SpeechPick> {
    sp::pick_for(path)
}

/// Speech.Repo and a pick's weight, for the download queue.
pub fn speech_weight(p: &SpeechPick) -> (String, Weight) {
    (sp::REPO.to_string(), weight_of(p.weight()))
}

pub fn speech_repo() -> String {
    sp::REPO.to_string()
}

/// Transcribes a recording (data.md 14.5): with the speech model on audio.cpp when there is one,
/// else with the investigation model when its projector hears audio.
fn hear(model: &str, setting_: &str, projector_: &str, path: &Path, progress: &dyn Fn(&str), cancel: &newsroom::Cancel) -> newsroom::Result<String> {
    use newsroom::Error::InvalidOperation;
    let hears = !model.is_empty() && Path::new(model).is_file() && !projector_.is_empty();
    let (route, speech) = sp::choose(setting_, &Models::speech_models(), speech_runs(), hears);
    if route == "none" {
        if setting_ == "off" {
            return Err(InvalidOperation("Recordings are turned off. Choose a speech model under Recordings on the Models page.".into()));
        }
        if model.is_empty() || !Path::new(model).is_file() {
            return Err(InvalidOperation("Transcribing needs a model. Choose one on the Models page.".into()));
        }
        return Err(InvalidOperation("Transcribing needs a model that hears audio, with its projector. Choose one on the Models page; recordings can be brought in again afterwards.".into()));
    }
    if route == "audio.cpp" && !Path::new(&speech).is_file() {
        return Err(InvalidOperation("The speech model for recordings is missing. Choose another under Recordings on the Models page.".into()));
    }
    if route == "audio.cpp" {
        let mut g = HEARING.lock().unwrap_or_else(|e| e.into_inner());
        let Some(h) = g.as_mut() else { return Err(InvalidOperation("The models are not open.".into())) };
        let cell = std::cell::RefCell::new(h);
        let r = newsroom::imports::transcribe(
            path,
            &mut |p, c| cell.borrow_mut().ready(&speech, p, c),
            &mut |wav, c| cell.borrow().transcribe(wav, c),
            progress,
            cancel,
        );
        // The speech model gives its memory back as soon as the recording is written out.
        cell.borrow_mut().stop();
        r
    } else {
        let mut g = MODELS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(m) = g.as_mut() else { return Err(InvalidOperation("The models are not open.".into())) };
        let cell = std::cell::RefCell::new(m);
        let r = newsroom::imports::transcribe(
            path,
            &mut |p, c| cell.borrow_mut().ready(model, p, c, false),
            &mut |wav, c| cell.borrow().describe("audio/wav", wav, c),
            progress,
            cancel,
        );
        let m = cell.into_inner();
        *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = (engine_of(m.state()), m.loaded_model(), m.console());
        r
    }
}

/// Reads a GGUF header; None when unreadable.
pub fn gguf_read(path: &str) -> Option<GgufInfo> {
    newsroom::gguf::read(path).as_ref().map(info_of)
}

pub fn set_context(n: i64) {
    let _ = with_models(|m| {
        m.context = n as i32;
        Ok(())
    });
}

pub fn set_gpu_layers(n: Option<i64>) {
    let _ = with_models(|m| {
        m.gpu_layers = n.map(|v| v as i32);
        Ok(())
    });
}

static PROJECTOR: Mutex<String> = Mutex::new(String::new());

pub fn set_projector(path: Option<String>) {
    let p = path.unwrap_or_default();
    *PROJECTOR.lock().unwrap_or_else(|e| e.into_inner()) = p.clone();
    let _ = with_models(|m| {
        m.projector = p;
        Ok(())
    });
}

/// models.Projector: the vision/audio projector in use ("" when none).
pub fn projector() -> String {
    PROJECTOR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The projector for a chat model from its `projector:{model}` setting (auto = first beside it).
pub fn projector_for(model: &str) -> String {
    read(|d| nm::projector_setting(d, model))
}

/// The projector files that sit beside a model.
pub fn sibling_projectors(model: &str) -> Vec<String> {
    Models::projectors_for(model)
}

/// models.Ready(model) → seconds taken to load.
pub fn models_ready(model: &str, report: Report, cancel: &Cancel) -> Res<f64> {
    let clock = std::time::Instant::now();
    {
        let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if s.1 != model || s.0 != EngineState::Ready {
            s.0 = EngineState::Loading;
        }
    }
    raise_changed();
    let r = with_models(|m| m.ready(model, &|s| report(s), &cancel.0, false));
    raise_changed();
    r.map(|_| clock.elapsed().as_secs_f64())
}

pub fn models_stop() {
    let _ = with_models(|m| {
        m.stop();
        Ok(())
    });
    raise_changed();
}

pub fn models_stream(system: &str, prompt: &str, temperature: f64, on_piece: &(dyn Fn(&str) + Send + Sync), cancel: &Cancel) -> Res<StreamStats> {
    let clock = std::time::Instant::now();
    let first: Mutex<Option<f64>> = Mutex::new(None);
    let reply = with_models(|m| {
        m.stream(system, prompt, temperature, &|piece| {
            let mut f = first.lock().unwrap_or_else(|e| e.into_inner());
            if f.is_none() {
                *f = Some(clock.elapsed().as_secs_f64() * 1000.0);
            }
            drop(f);
            on_piece(piece)
        }, &cancel.0)
    })?;
    let first_token_ms = first.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or(0.0);
    Ok(StreamStats { tokens_per_second: reply.tokens_per_second, tokens: reply.tokens as i64, first_token_ms, load_seconds: 0.0 })
}

pub fn console_lines() -> Vec<String> {
    peek().2
}

fn weight_of(w: nm::Weight) -> Weight {
    Weight { name: w.name, revision: w.revision, parts: w.parts.into_iter().map(|p| Part { name: p.name, bytes: p.bytes, hash: p.hash }).collect() }
}

fn weight_to(w: &Weight) -> nm::Weight {
    nm::Weight {
        name: w.name.clone(),
        revision: w.revision.clone(),
        parts: w.parts.iter().map(|p| nm::Part { name: p.name.clone(), bytes: p.bytes, hash: p.hash.clone() }).collect(),
    }
}

fn err(e: newsroom::Error) -> String {
    match e {
        newsroom::Error::Cancelled => CANCELLED.to_string(),
        e => e.to_string(),
    }
}

pub fn hub_search(query: &str, cancel: &Cancel) -> Res<Vec<HubRepo>> {
    Models::search(query, &cancel.0)
        .map(|v| v.into_iter().map(|r| HubRepo { id: r.id, downloads: r.downloads, likes: r.likes, updated: r.updated, task: r.task }).collect())
        .map_err(err)
}

pub fn hub_files(repo: &str, cancel: &Cancel) -> Res<HubFiles> {
    Models::files(repo, &cancel.0)
        .map(|f| HubFiles { weights: f.weights.into_iter().map(weight_of).collect(), projectors: f.projectors.into_iter().map(weight_of).collect() })
        .map_err(err)
}

/// models.Install(repo, weight [, projector]) with progress (done, total) → installed path.
/// Downloads use an engine-free instance so a loaded model keeps answering meanwhile.
pub fn install(repo: &str, bundle: &[Weight], progress: &(dyn Fn(i64, i64) + Send + Sync), cancel: &Cancel) -> Res<String> {
    let models = Models::new(root());
    let total: i64 = bundle.iter().map(|w| w.bytes()).sum();
    let mut before = 0i64;
    let mut first = String::new();
    for w in bundle {
        let path = models.install(repo, &weight_to(w), &|p: nm::Progress| progress(before + p.done, total), &cancel.0).map_err(err)?;
        if first.is_empty() {
            first = path;
        }
        before += w.bytes();
    }
    Ok(first)
}

/// models.Delete → bytes freed.
pub fn delete_model(path: &str) -> Res<i64> {
    let lm = LIBRARY.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|m| m.path == path).cloned();
    let Some(lm) = lm else { return Err("That model is no longer in the library.".into()) };
    with_models(|m| m.delete(&lm))?;
    Ok(lm.bytes)
}

/// Memory a model needs at a context, with its picture reader when `projector` (the reader's
/// size in bytes) is above 0 (Advisor.Needed).
pub fn needed(model: Option<&LocalModel>, size: i64, context: i64, projector: i64) -> i64 {
    newsroom::advisor::needed(size, model.and_then(|m| m.info.as_ref()).map(|i| &i.gguf), context as i32, projector)
}

/// The size of a file in bytes, or 0 when the path is empty or missing.
pub fn file_bytes(path: &str) -> i64 {
    if path.is_empty() {
        return 0;
    }
    std::fs::metadata(path).map(|m| if m.is_file() { m.len() as i64 } else { 0 }).unwrap_or(0)
}

/// Whether models run on a graphics card with memory of its own.
pub fn on_graphics_card() -> bool {
    let m = newsroom::machine::Machine::current();
    nm::backend() != "cpu" && m.gpu_memory() > 0 && !m.shared_memory()
}

/// The settings recommended for a model on this computer (Advisor.Tune, `models.md` 6.9).
pub fn recommended(model: &LocalModel) -> newsroom::advisor::Setup {
    let m = newsroom::machine::Machine::current();
    let reader = file_bytes(Models::projectors_for(&model.path).first().map(String::as_str).unwrap_or(""));
    newsroom::advisor::tune(model.bytes, model.info.as_ref().map(|i| &i.gguf), reader, on_graphics_card(), m.gpu_memory(), m.ram)
}

/// Hardware.Judge(needed).
pub fn judge(needed: i64) -> Verdict {
    match newsroom::advisor::judge(needed, &nm::backend()) {
        newsroom::advisor::Fit::Gpu => Verdict::Gpu,
        newsroom::advisor::Fit::Shared => Verdict::Shared,
        newsroom::advisor::Fit::Cpu => Verdict::Cpu,
        newsroom::advisor::Fit::TooLarge => Verdict::TooLarge,
    }
}

fn family(search: &str) -> Option<&'static newsroom::advisor::Family> {
    newsroom::advisor::FAMILIES.iter().find(|f| f.search == search)
}

/// Advisor picks for this machine: Quick, Balanced, Best.
pub fn picks() -> Vec<Pick> {
    let m = newsroom::machine::Machine::current();
    let gpu = nm::backend() != "cpu" && !m.shared_memory();
    let p = newsroom::advisor::pick(m.gpu_memory(), m.ram, gpu);
    ["quick", "balanced", "best"]
        .iter()
        .map(|k| {
            let f = p.get(k);
            Pick {
                key: k.to_string(),
                family: f.name.into(),
                search: f.search.into(),
                quant: newsroom::advisor::quant_for(f.billions).into(),
                estimate: newsroom::advisor::estimate(f),
                strength: f.strength.into(),
            }
        })
        .collect()
}

/// The `why` line of an advisor tier.
pub fn tier_why(key: &str) -> String {
    newsroom::advisor::TIERS.iter().find(|t| t.key == key).map(|t| t.why.to_string()).unwrap_or_default()
}

/// Whether a library file belongs to a pick's family.
pub fn pick_matches(path: &str, pick: &Pick) -> bool {
    family(&pick.search).is_some_and(|f| newsroom::advisor::matches(path, f))
}

/// Resolves a pick to a trusted download (40 s timeout in the caller).
pub fn resolve_pick(pick: &Pick, cancel: &Cancel) -> Res<Option<Resolved>> {
    let Some(f) = family(&pick.search) else { return Ok(None) };
    let found = newsroom::advisor::resolve(f, &cancel.0).map_err(err)?;
    Ok(found.map(|(repo, w)| Resolved { publisher: repo.split('/').next().unwrap_or("").to_string(), repo, weight: weight_of(w), projector: None }))
}

/// Advisor.Caution for a model in use (empty when none).
pub fn caution(model: &LocalModel) -> String {
    let info = LIBRARY.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|m| m.path == model.path).and_then(|m| m.info.clone());
    newsroom::advisor::caution(&model.path, info.as_ref())
}

fn trial_of(r: newsroom::trial::TrialResult) -> TrialResult {
    TrialResult {
        model: r.model,
        found: r.found as i64,
        total: r.total as i64,
        invented: r.invented as i64,
        facts: r.facts as i64,
        exact_quotes: r.exact_quotes as i64,
        seconds: r.seconds,
        when: r.when,
    }
}

/// Stored test-story results for the models in the last scan (`model` = file name).
pub fn trial_results() -> Vec<TrialResult> {
    let paths: Vec<String> = LIBRARY.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|m| m.path.clone()).collect();
    paths.iter().filter_map(|p| read(|d| newsroom::trial::stored(d, p).map(|o| o.map(trial_of)))).collect()
}

/// The test story's fact count.
pub fn trial_total() -> i64 {
    newsroom::trial::story().map(|s| s.keys.len() as i64).unwrap_or(0)
}

/// Runs the loaded model on the test story and saves the result.
pub fn trial_run(model: &str, cancel: &Cancel) -> Res<TrialResult> {
    let r = with_models(|m| newsroom::trial::run(m, model, &cancel.0))?;
    with_desk(|d| newsroom::trial::save(d, &r))?;
    Ok(trial_of(r))
}

/// Gguf.Quant(name).
pub fn quant_of(name: &str) -> String {
    newsroom::gguf::quant(name)
}

// ---- lock -----------------------------------------------------------------------------

/// Whether system authentication can confirm the user: PAM can start a transaction for them.
pub fn authenticator_available() -> bool {
    crate::pam::available()
}

/// Checks the current user's password through PAM (Ok(false): wrong). `info` gets PAM's own
/// messages, e.g. a fingerprint reader's prompt. The password is zeroed after use.
pub fn authenticate(password: crate::pam::Secret, info: &mut dyn FnMut(&str)) -> Res<bool> {
    crate::pam::authenticate(password, info)
}

/// Facts.Family(relation): tie, money, favor, …
pub fn relation_family(relation: &str) -> String {
    newsroom::facts::family(relation).to_string()
}

/// The relation keys the fact dialogs list (Facts.Picker): the 30 everyday relations, plus
/// `current` (the fact's own relation) when it is not among them.
pub fn relations(current: &str) -> Vec<String> {
    newsroom::facts::picker(current).into_iter().map(|r| r.0).collect()
}

/// How a relation reads: its visible string (`relation.{key}`) when there is one, else the
/// phrase from the relation tree (Facts.Phrase).
pub fn relation_phrase(relation: &str) -> String {
    let key = format!("relation.{relation}");
    let s = crate::shared::t(&key);
    if s == key { newsroom::facts::phrase(relation) } else { s }
}

/// SourceKinds.Year(date) (0 when unknown).
pub fn year_of_date(date: &str) -> i32 {
    newsroom::holdings::source_kinds::year(date)
}

/// SafeName(title) for exported files.
pub fn safe_name(title: &str) -> String {
    newsroom::exports::safe_name(title)
}

/// The export formats: (key, extension).
pub fn export_formats() -> Vec<(String, String)> {
    newsroom::exports::FORMATS.iter().map(|f| (f.key.to_string(), f.extension.to_string())).collect()
}

/// Every fact on file (for the year chart).
pub fn all_facts() -> Vec<Fact> {
    read(|d| d.all_facts()).into_iter().map(fact_of).collect()
}

// ---- updates (updates.md) ----------------------------------------------------------------

pub use newsroom::support::Header;
pub use newsroom::updates::{Latest, Offer, Verdict as UpdateVerdict};
use newsroom::updates as up;

/// The settings the update engine reads and writes, through the open desk.
struct DeskSettings;

impl up::Settings for DeskSettings {
    fn get(&self, key: &str) -> String {
        setting(key)
    }
    fn put(&self, key: &str, value: &str) {
        set_setting(key, value)
    }
}

/// Updates.Activate: use the builds the settings name, when their folders are there (5.1).
pub fn updates_activate() {
    up::activate(&root(), &DeskSettings);
}

/// What the last check found (`updates.json`).
pub fn updates_load() -> Latest {
    up::load(&root())
}

/// Updates.Check: asks GitHub (blocking).
pub fn updates_check(previous: &Latest, cancel: &Cancel) -> Res<Latest> {
    up::check(&root(), previous, &cancel.0).map_err(err)
}

/// Updates.Judge (blocking).
pub fn updates_judge(header: &Header, latest: &Latest, cancel: &Cancel) -> Res<UpdateVerdict> {
    up::judge(&root(), header, latest, &cancel.0).map_err(err)
}

/// The header of a model in the library, for the compatibility check.
pub fn header_of(m: &LocalModel) -> Option<Header> {
    m.info.as_ref().filter(|i| !i.is_speech).map(|i| Header::of(&i.gguf))
}

/// Gguf.Peek(url) for the first part of a weight on Hugging Face (blocking).
pub fn peek_weight(repo: &str, w: &Weight, cancel: &Cancel) -> Res<Option<Header>> {
    let part = w.parts.first().map(|p| p.name.clone()).unwrap_or_default();
    let url = format!("https://huggingface.co/{repo}/resolve/{}/{}", w.revision, part.split('/').map(nm::escape_data).collect::<Vec<_>>().join("/"));
    newsroom::gguf::peek_url(&url, &cancel.0).map_err(err)
}

/// The build or version in use: the app's version, or the active llama.cpp / audio.cpp build.
pub fn in_use(kind: &str) -> String {
    match kind {
        "app" => up::app_version(),
        "llama" => nm::runtimes::active(),
        _ => sp::active(),
    }
}

/// The pinned build of a runtime.
pub fn pinned_build(kind: &str) -> String {
    if kind == "llama" { nm::runtimes::BUILD.to_string() } else { sp::VERSION.to_string() }
}

/// Updates.Previous.
pub fn previous_build(kind: &str) -> String {
    up::previous(&root(), &DeskSettings, kind)
}

/// Stops the engine a runtime switch affects; it reloads with the new build when next needed.
fn stop_engine(kind: &str) {
    if kind == "llama" {
        models_stop();
    } else {
        hearing_stop();
    }
}

/// Updates.InstallRuntime, then stops the engine that uses it (blocking).
pub fn install_runtime(offer: &Offer, progress: &(dyn Fn(i64, i64) + Send + Sync), phase: &(dyn Fn(&str) + Send + Sync), cancel: &Cancel) -> Res<()> {
    up::install_runtime(&root(), &DeskSettings, offer, &|d, t| progress(d, t), &|p| phase(p), &cancel.0).map_err(err)?;
    stop_engine(&offer.kind);
    Ok(())
}

/// Go back to the previous build (5.3; blocking: it waits for a load in progress).
pub fn switch_runtime(kind: &str, build: &str) {
    up::switch(&root(), &DeskSettings, kind, build);
    stop_engine(kind);
}

/// Updates.DownloadApp (blocking).
pub fn download_app(offer: &Offer, progress: &(dyn Fn(i64, i64) + Send + Sync), cancel: &Cancel) -> Res<String> {
    up::download_app(&root(), offer, &|d, t| progress(d, t), &cancel.0).map(|p| p.to_string_lossy().into_owned()).map_err(err)
}

/// Updates.Downloaded.
pub fn downloaded_app(offer: &Offer) -> Option<String> {
    up::downloaded(&root(), offer).map(|p| p.to_string_lossy().into_owned())
}

/// Updates.StartInstall (blocking: the .deb waits for the package manager).
pub fn start_install(package: &str) -> Res<()> {
    up::start_install(&root(), Path::new(package)).map_err(err)
}
