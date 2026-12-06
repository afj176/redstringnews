//! Models (spec/ui.md 11): hero, hardware strip, Try it, runtime output, download queue, and
//! the Recommended, Library and Discover tabs.

use super::*;
use crate::core::{self, Adapter, AdapterKind, Cancel, EngineState, HubFiles, HubRepo, LocalModel, Pick, Resolved, Setup, Verdict, Weight};
use crate::dialogs;
use crate::fmt;
use crate::pane;
use crate::shared::{t, tf};
use crate::shell::{self, job, Severity};
use crate::theme::*;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

mod places;
mod recordings;
use recordings::{recordings_runtime, recordings_setting, short_speech, use_for_recordings};

const CONTEXTS: [i64; 6] = [4096, 8192, 16384, 32768, 65536, 131072];

// ---- state -----------------------------------------------------------------------------

#[derive(Default)]
struct St {
    tab: usize,
    library: Option<Vec<LocalModel>>,
    library_error: String,
    filter: String,
    try_open: bool,
    console_open: bool,
    /// The runtime output shows audio.cpp's lines rather than llama.cpp's.
    console_speech: bool,
    // Finding models (ui.md 11.9).
    looking: Option<Cancel>,
    look_again: bool,
    look_now: Option<core::LookProgress>,
    look_clock: Option<Instant>,
    look_seconds: f64,
    looked_at: String,
    look_new: usize,
    new_paths: HashSet<String>,
    places: Vec<core::Place>,
    seen_folders: Vec<core::Suggestion>,
    reports: HashMap<String, core::PlaceReport>,
    patient: HashSet<String>,
    skipped_slow: HashSet<String>,
    open_groups: HashSet<String>,
    whole_groups: HashSet<String>,
    open_places: HashSet<String>,
    places_page: bool,
    kind: String,
    place_draft: String,
    system: Option<String>,
    prompt: Option<String>,
    temperature: Option<f64>,
    bench_text: String,
    bench_stats: String,
    bench_loading: bool,
    resolved: HashMap<String, Option<Resolved>>,
    resolving: HashSet<String>,
    hub_error: String,
    query: String,
    searched: bool,
    searching: bool,
    search_cancel: Option<Cancel>,
    results: Option<Result<Vec<HubRepo>, String>>,
    chosen: Option<String>,
    files: Option<Result<HubFiles, String>>,
    reading: bool,
    with_projector: bool,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St { with_projector: true, kind: "all".into(), ..Default::default() });
    static TRANSFERS: RefCell<Vec<Rc<Transfer>>> = const { RefCell::new(Vec::new()) };
    static UI: RefCell<Ui> = RefCell::new(Ui::default());
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

fn st<R>(f: impl FnOnce(&mut St) -> R) -> R {
    ST.with(|s| f(&mut s.borrow_mut()))
}

/// Widgets the live refresher updates in place.
#[derive(Default)]
struct Ui {
    hero: Option<gtk::Box>,
    hero_key: String,
    queue: Option<gtk::Box>,
    queue_key: String,
    reply: Option<gtk::Label>,
    stats: Option<gtk::Label>,
    run: Option<gtk::Button>,
    stop: Option<gtk::Button>,
    console: Option<(gtk::Label, gtk::ScrolledWindow)>,
    console_text: String,
    details_key: String,
    look: Option<(gtk::Label, gtk::Label, gtk::ProgressBar)>,
    look_key: String,
}

fn redraw() {
    if shell::app().section.get() == shell::Section::Models {
        shell::draw();
    }
}

fn model_setting() -> String {
    core::setting("model")
}

fn context() -> i64 {
    core::setting("context").parse().unwrap_or(8192)
}

fn library() -> Vec<LocalModel> {
    st(|s| s.library.clone()).unwrap_or_default()
}

/// The models of the last look (empty before the first).
pub fn library_models() -> Vec<LocalModel> {
    library()
}

/// What the hero shows depends on: the engine, the model, the work slot and update verdicts.
fn hero_key() -> String {
    format!("{:?}|{}|{}|{}|{}", core::engine_state(), model_setting(), shell::busy(), core::engine_model(), crate::pages::updates::stamp())
}

fn in_library(path: &str) -> Option<LocalModel> {
    library().into_iter().find(|m| m.path == path)
}

fn bench_running() -> bool {
    shell::app().bench.borrow().is_some()
}

// ---- verdicts --------------------------------------------------------------------------

fn verdict_text(v: Verdict) -> String {
    t(match v {
        Verdict::Gpu => "models.verdict.gpu",
        Verdict::Shared => "models.verdict.shared",
        Verdict::Cpu => "models.verdict.cpu",
        Verdict::TooLarge => "models.verdict.tooLarge",
    })
}

fn verdict_tone(v: Verdict) -> &'static str {
    match v {
        Verdict::Gpu => "green",
        Verdict::Shared => "amber",
        Verdict::Cpu => "blue",
        Verdict::TooLarge => "red",
    }
}

/// The fit chip: filled, with the estimate in its tooltip.
fn fit_chip(needed: i64) -> gtk::Widget {
    let v = core::judge(needed);
    let c = chip(&verdict_text(v), verdict_tone(v), true);
    c.set_tooltip_text(Some(&tf("models.fit.tooltip", &[("bytes", &fmt::bytes(needed)), ("context", &fmt::n0(context()))])));
    c.upcast()
}

/// A colour at an opacity, as `#RRGGBBAA`.
fn with_alpha(c: &str, a: f64) -> String {
    let (r, g, b, _) = rgba8(c);
    format!("#{r:02X}{g:02X}{b:02X}{:02X}", (a * 255.0).round() as u8)
}

fn usable() -> (bool, i64) {
    let m = core::machine();
    let ram = core::installed_ram().max(m.ram);
    let gpu_mode = m.is_gpu() && m.gpu_memory() > 0 && !m.shared_memory;
    (gpu_mode, if gpu_mode { m.gpu_memory() } else { ram })
}

// ---- page ------------------------------------------------------------------------------

/// Chooses a tab (development aid for snapshots).
pub fn set_tab(i: usize) {
    st(|s| s.tab = i);
}

pub fn draw() -> gtk::Widget {
    if st(|s| s.library.is_none() && s.looking.is_none()) {
        places::scan_library(false);
    }
    UI.with(|u| *u.borrow_mut() = Ui::default());
    let hero_slot = vbox(0);
    UI.with(|u| u.borrow_mut().hero = Some(hero_slot.clone()));
    fill_hero(&hero_slot);
    let queue_slot = vbox(10);
    UI.with(|u| u.borrow_mut().queue = Some(queue_slot.clone()));
    fill_queue(&queue_slot);
    let tab = st(|s| s.tab);
    let tabs = selector(
        &[(t("models.tab.recommended"), Some(G::FavoriteStar)), (t("models.tab.library"), Some(G::Library)), (t("models.tab.discover"), Some(G::Search))],
        tab,
        |i| {
            st(|s| s.tab = i);
            redraw();
        },
    );
    let body: gtk::Widget = match tab {
        1 => library_tab(),
        2 => discover_tab(),
        _ => recommended_tab(),
    };
    let tools = column(8, &[try_it(), runtime_output()]);
    tools.set_vexpand(false);
    shell::set_live(live);
    sheet(&[hero_slot.upcast(), hardware(), tools.upcast(), queue_slot.upcast(), tabs.upcast(), body]).upcast()
}

/// The page's refresher: the hero when its inputs changed; downloads, bench and console in
/// place; Discover details when downloads or the library changed.
fn live() {
    let key = hero_key();
    let hero = UI.with(|u| {
        let mut u = u.borrow_mut();
        if u.hero_key == key { None } else { u.hero_key = key.clone(); u.hero.clone() }
    });
    if let Some(h) = hero {
        fill_hero(&h);
    }
    let qkey = queue_key();
    let queue = UI.with(|u| {
        let mut u = u.borrow_mut();
        if u.queue_key == qkey { None } else { u.queue_key = qkey.clone(); u.queue.clone() }
    });
    if let Some(q) = queue {
        fill_queue(&q);
    }
    for tr in TRANSFERS.with(|t| t.borrow().clone()) {
        tr.show();
    }
    update_bench();
    update_console();
    places::live_look();
    if st(|s| s.tab) == 2 && st(|s| s.chosen.is_some()) {
        let dkey = format!("{}|{}|{}", running_downloads(), st(|s| s.library.as_ref().map(|l| l.len()).unwrap_or(0)), crate::pages::updates::stamp());
        let changed = UI.with(|u| {
            let mut u = u.borrow_mut();
            let c = !u.details_key.is_empty() && u.details_key != dkey;
            u.details_key = dkey;
            c
        });
        if changed {
            redraw();
        }
    }
}

/// Engine settings from the newsroom, applied at start and after a model change.
pub fn apply_settings() {
    core::set_context(context());
    let layers = core::setting("gpu-layers");
    core::set_gpu_layers(layers.parse().ok());
    let model = model_setting();
    core::set_projector(if model.is_empty() { None } else { Some(core::projector_for(&model)) });
}

// ---- hero (11.1) -----------------------------------------------------------------------

fn fill_hero(slot: &gtk::Box) {
    clear_box(slot);
    UI.with(|u| {
        u.borrow_mut().hero_key = hero_key()
    });
    slot.append(&hero());
}

fn hero() -> gtk::Widget {
    let model = model_setting();
    let exists = !model.is_empty() && std::path::Path::new(&model).exists();
    let state = core::engine_state();
    let ready = state == EngineState::Ready && core::engine_model() == model;
    let (tone, word) = if ready {
        ("green", t("models.hero.state.ready"))
    } else if state == EngineState::Loading {
        ("amber", t("models.hero.state.loading"))
    } else if exists {
        ("amber", t("models.hero.state.standby"))
    } else {
        ("red", t("models.hero.state.none"))
    };
    let state_row = row(8, &[dot(tone, 8).upcast(), label(&tf("models.hero.label", &[("state", &word)]), tone, 11.0).nowrap().upcast()]);
    let col = vbox(10);
    col.append(&state_row);
    let title = if exists { core::model_name(&model) } else { t("models.hero.pick") };
    col.append(&head(&title, 34.0, "ink").lines(2));
    if !exists {
        col.append(&max_w(&text(&t("models.hero.intro"), 14.0, "soft"), 400));
        let see = act(&t("models.hero.seePicks"), true, None, || {
            st(|s| s.tab = 0);
            redraw();
        });
        let choose = act(&t("models.hero.chooseFile"), false, None, import);
        col.append(&row(8, &[see.upcast(), choose.upcast()]));
        let c = pane::clamp(&col, 720, false);
        return banner("processor.png", &c, 200).upcast();
    }
    let mut blocked = false;
    match in_library(&model) {
        Some(lm) => {
            let info = lm.info.clone().unwrap_or_default();
            let mut chips: Vec<gtk::Widget> = Vec::new();
            let max_ctx = if info.context_length > 0 { tf("models.hero.maxContext", &[("n", &fmt::short(info.context_length))]) } else { String::new() };
            let vision = if core::projector().is_empty() { String::new() } else { t("models.hero.visionAudio") };
            for s in [info.architecture.clone(), info.size_label.clone(), lm.quant.clone(), fmt::bytes(lm.bytes), max_ctx, vision] {
                if !s.is_empty() {
                    chips.push(chip(&s, "soft", false).upcast());
                }
            }
            col.append(&pane::flow(6, &chips));
            col.append(&memory_meter(&lm));
            // A model the llama.cpp in use can't read (updates.md 4.3).
            if !lm.is_speech() {
                if let Some(card) = crate::pages::updates::hero_card(&lm) {
                    col.append(&card);
                    blocked = true;
                }
            }
            if lm.info.is_some() && !info.has_template {
                col.append(&text(&t("models.hero.noTemplate"), 13.0, "amber"));
            }
            if lm.is_embedding() {
                col.append(&text(&t("models.hero.embedding"), 13.0, "red"));
            }
            if let Some(note) = set_up_note(&lm) {
                col.append(&note);
            }
        }
        None => {
            let s = if st(|s| s.looking.is_some()) { t("models.hero.readingDetails") } else { model.clone() };
            col.append(&text(&s, 13.0, "muted"));
        }
    }
    col.append(&inference(&model));
    let problem = core::gpu_problem();
    if !problem.is_empty() {
        col.append(&text(&problem, 13.0, "amber"));
    }
    let primary: gtk::Button = if ready {
        act(&t("models.hero.unload"), false, Some(G::Stop), || {
            core::models_stop();
            shell::live();
        })
    } else {
        let loading = state == EngineState::Loading;
        let m = model.clone();
        job(&t(if loading { "models.hero.loading" } else { "models.hero.load" }), true, Some(G::Play), move |ctx| {
            let m = m.clone();
            async move {
                let secs = ctx.bg(move |c, r| core::models_ready(&m, r, c)).await?;
                ctx.report(&tf("models.hero.loaded", &[("seconds", &format!("{secs:.1}"))]));
                Ok(())
            }
        })
    };
    primary.set_sensitive(!shell::busy() && !(blocked && !ready));
    col.append(&primary);
    let c = pane::clamp(&col, 720, false);
    banner("processor.png", &c, 220).upcast()
}

// ---- memory meter (11.2) ---------------------------------------------------------------

fn memory_meter(lm: &LocalModel) -> gtk::Widget {
    let ctx = context();
    let reader = core::file_bytes(&core::projector_for(&lm.path));
    let needed = core::needed(Some(lm), lm.bytes, ctx, reader);
    let v = core::judge(needed);
    let tone = verdict_tone(v);
    let m = core::machine();
    let gpu = m.is_gpu();
    let total = if gpu { m.gpu_memory() } else { core::installed_ram().max(m.ram) }.max(1);
    let weights = (lm.bytes as f64 / total as f64).min(1.0);
    let working = (1.0 - weights).min((needed - lm.bytes - reader) as f64 / total as f64).max(0.0);
    let pictures = (1.0 - weights - working).min(reader as f64 / total as f64).max(0.0);
    let recordings = core::recordings_memory();
    let hearing = (1.0 - weights - working - pictures).min(recordings as f64 / total as f64).max(0.0);
    let bar = segment_bar(8, 4.0, "edge", vec![(weights, hex(tone)), (working, with_alpha(tone, 0.45)), (pictures, hex("blue")), (hearing, hex("amber"))], None);
    bar.set_size_request(460, -1);
    let place = t(if gpu { "models.meter.placeGpu" } else { "models.meter.placeRam" });
    let mut line = tf("models.meter.text", &[("needed", &fmt::bytes(needed)), ("total", &fmt::bytes(total)), ("place", &place), ("context", &fmt::n0(ctx))]);
    if reader > 0 {
        line.push_str(&t("models.meter.pictures"));
    }
    if recordings > 0 {
        line.push_str(&format!(", plus {} while transcribing", fmt::bytes(recordings)));
    }
    let line = text(&line, 12.5, "soft");
    let s = split(&line, &label(&verdict_text(v), tone, 11.0), 12);
    let col = column(5, &[bar.upcast(), s.upcast()]);
    let c = pane::clamp(&col, 560, false);
    c.set_halign(gtk::Align::Start);
    c.upcast()
}

// ---- inference settings (11.3) ---------------------------------------------------------

fn inference(model: &str) -> gtk::Widget {
    let lm = in_library(model);
    let max_ctx = lm.as_ref().and_then(|l| l.info.as_ref()).map(|i| i.context_length).unwrap_or(0);
    let ctx = context();
    let items: Vec<String> = CONTEXTS
        .iter()
        .map(|n| {
            let mut s = tf("inference.context.item", &[("n", &fmt::n0(*n))]);
            if max_ctx > 0 && *n > max_ctx {
                s.push_str(&t("inference.context.overLimit"));
            }
            s
        })
        .collect();
    let sel = CONTEXTS.iter().position(|n| *n == ctx).unwrap_or(1);
    let m1 = model.to_string();
    let cx = combo(&items, sel, 180, &t("inference.context.header"), move |i| {
        let n = CONTEXTS[i];
        retune_own(&m1, "context", &n.to_string(), move || core::set_context(n));
    });
    cx.set_tooltip_text(Some(&t("inference.context.tooltip")));

    let layers: [Option<i64>; 5] = [None, Some(999), Some(32), Some(16), Some(0)];
    let names: Vec<String> = ["auto", "all", "32", "16", "none"].iter().map(|k| t(&format!("inference.offload.{k}"))).collect();
    let current = core::setting("gpu-layers").parse::<i64>().ok();
    let lsel = layers.iter().position(|l| *l == current).unwrap_or(0);
    let m3 = model.to_string();
    let off = combo(&names, lsel, 150, &t("inference.offload.header"), move |i| {
        let v = layers[i];
        retune_own(&m3, "gpu-layers", &v.map(|n| n.to_string()).unwrap_or_default(), move || core::set_gpu_layers(v));
    });
    let m = core::machine();
    off.set_sensitive(m.is_gpu());

    let siblings = core::sibling_projectors(model);
    let key = format!("projector:{model}");
    let chosen = core::setting_or(&key, "auto");
    let mut values: Vec<String> = vec!["auto".into(), String::new()];
    let mut pitems = vec![
        match siblings.first() {
            Some(f) => tf("inference.projector.auto", &[("file", &fmt::file_name(f))]),
            None => t("inference.projector.autoNone"),
        },
        t("inference.projector.off"),
    ];
    for s in &siblings {
        values.push(s.clone());
        pitems.push(fmt::file_name(s));
    }
    if chosen != "auto" && !chosen.is_empty() && !siblings.contains(&chosen) {
        values.push(chosen.clone());
        pitems.push(chosen.clone());
    }
    pitems.push(t("inference.projector.browse"));
    let psel = values.iter().position(|v| *v == chosen).unwrap_or(0);
    let m2 = model.to_string();
    let pv = values.clone();
    let proj = combo(&pitems, psel, 180, &t("inference.projector.header"), move |i| {
        let model = m2.clone();
        let key = format!("projector:{model}");
        let apply = {
            let model = model.clone();
            move || core::set_projector(Some(core::projector_for(&model)))
        };
        if i >= pv.len() {
            open_files(&["gguf"], false, move |paths| match paths.first() {
                Some(p) => retune_own(&model, &key, &p.to_string_lossy(), apply),
                None => redraw(),
            });
        } else {
            retune_own(&model, &key, &pv[i], apply);
        }
    });
    proj.set_tooltip_text(Some(&t("inference.projector.tooltip")));
    let proj_w = pane::clamp_min(&proj, 180, 300);

    let cx_h = with_header(&t("inference.context.header"), &cx);
    let off_h = with_header(&t("inference.offload.header"), &off);
    let proj_h = with_header(&t("inference.projector.header"), &proj_w);
    let combos = match lm.as_ref().filter(|l| !l.is_embedding()) {
        None => pane::flow(12, &[cx_h.upcast(), off_h.upcast(), proj_h.upcast()]),
        Some(l) => {
            // Each setting says whether it is the recommended one, and offers it when it is not.
            let s = core::recommended(l);
            let tuned = format!("tuned:{model}");
            let mut kids: Vec<gtk::Widget> = Vec::new();
            let n = s.context as i64;
            let own = tuned.clone();
            let use_context = move || {
                if save("context", &n.to_string(), move || core::set_context(n)) {
                    core::set_setting(&own, "own");
                }
                redraw();
            };
            kids.push(column(6, &[cx_h.upcast(), mark(&cx, ctx == n, &tf("inference.context.item", &[("n", &fmt::n0(n))]), use_context)]).upcast());
            if !m.is_gpu() {
                kids.push(off_h.upcast());
            } else {
                let v = s.gpu_layers.map(i64::from);
                let name = layers.iter().position(|l| *l == v).map(|i| names[i].clone()).unwrap_or_default();
                let own = tuned.clone();
                let use_layers = move || {
                    if save("gpu-layers", &v.map(|n| n.to_string()).unwrap_or_default(), move || core::set_gpu_layers(v)) {
                        core::set_setting(&own, "own");
                    }
                    redraw();
                };
                kids.push(column(6, &[off_h.upcast(), mark(&off, current == v, &name, use_layers)]).upcast());
            }
            let wanted = recommended_projector(model, &s);
            let resolved = core::projector_for(model);
            if siblings.is_empty() && resolved.is_empty() {
                kids.push(column(6, &[proj_h.upcast(), text(&t("inference.projector.none"), 12.5, "muted").upcast()]).upcast());
            } else {
                let value = if s.pictures { tf("inference.projector.auto", &[("file", &fmt::file_name(&wanted))]) } else { t("inference.projector.off") };
                let model = model.to_string();
                let pictures = s.pictures;
                let use_projector = move || {
                    let m = model.clone();
                    if save(&format!("projector:{model}"), if pictures { "auto" } else { "" }, move || core::set_projector(Some(core::projector_for(&m)))) {
                        core::set_setting(&tuned, "own");
                    }
                    redraw();
                };
                kids.push(column(6, &[proj_h.upcast(), mark(&proj, resolved == wanted, &value, use_projector)]).upcast());
            }
            kids.push(recordings_setting());
            pane::flow(12, &kids)
        }
    };
    let mut line = if m.is_gpu() {
        tf("inference.runtime.gpu", &[("gpus", &core::runtime_gpu_names().join(", ")), ("backend", &core::backend())])
    } else {
        t("inference.runtime.cpu")
    };
    line.push_str(&tf("inference.runtime.build", &[("build", &core::runtime_build())]));
    let mb = core::runtime_download_mb();
    if mb > 0 {
        line.push_str(&tf("inference.runtime.download", &[("mb", &fmt::n0(mb))]));
    }
    line.push_str(&recordings_runtime());
    column(8, &[combos.upcast(), text(&line, 12.5, "muted").upcast()]).upcast()
}

/// Retune a model's setting by hand: once saved, the settings are the editor's own (ui.md 11.3).
fn retune_own(model: &str, key: &str, value: &str, apply: impl FnOnce()) {
    if save(key, value, apply) {
        core::set_setting(&format!("tuned:{model}"), "own");
    }
    redraw();
}

/// Retune without the redraw: false (after the busy toast) when work is running.
fn save(key: &str, value: &str, apply: impl FnOnce()) -> bool {
    if shell::busy() {
        shell::busy_toast();
        return false;
    }
    let was = core::engine_state() != EngineState::Idle;
    core::models_stop();
    core::set_setting(key, value);
    apply();
    shell::report(&t(if was { "models.retune.savedUnloaded" } else { "models.retune.saved" }));
    true
}

// ---- recommended settings (models.md 6.9, ui.md 11.3) ----------------------------------

/// The `gpu-layers` setting (None: automatic).
fn gpu_layers() -> Option<i64> {
    core::setting("gpu-layers").parse().ok()
}

/// The picture reader a recommendation turns on: the one beside the model, or none.
fn recommended_projector(model: &str, s: &Setup) -> String {
    if s.pictures { core::sibling_projectors(model).into_iter().next().unwrap_or_default() } else { String::new() }
}

/// The settings that differ from the recommendation, named as the summary line names them.
fn differences(lm: &LocalModel, s: &Setup) -> Vec<String> {
    let mut differ = Vec::new();
    if context() != s.context as i64 {
        differ.push(t("setup.field.context"));
    }
    if core::machine().is_gpu() && gpu_layers() != s.gpu_layers.map(i64::from) {
        differ.push(t("setup.field.offload"));
    }
    if core::projector_for(&lm.path) != recommended_projector(&lm.path, s) {
        differ.push(t("setup.field.projector"));
    }
    differ
}

/// Applies every recommended setting at once. The running model is stopped so they take effect.
fn use_recommended(lm: &LocalModel, s: &Setup) -> bool {
    if shell::busy() {
        shell::busy_toast();
        return false;
    }
    core::models_stop();
    core::set_setting("context", &s.context.to_string());
    core::set_context(s.context as i64);
    if core::machine().is_gpu() {
        let v = s.gpu_layers.map(i64::from);
        core::set_setting("gpu-layers", &v.map(|n| n.to_string()).unwrap_or_default());
        core::set_gpu_layers(v);
    }
    let auto = s.pictures || core::sibling_projectors(&lm.path).is_empty();
    core::set_setting(&format!("projector:{}", lm.path), if auto { "auto" } else { "" });
    core::set_projector(Some(core::projector_for(&lm.path)));
    core::set_setting(&format!("tuned:{}", lm.path), "recommended");
    shell::report(&t("setup.done"));
    true
}

/// The set-up note above the settings (ui.md 11.3.1): nothing when the settings are the
/// recommended ones; a banner offering them until the editor chooses their own; then a line
/// saying which settings are their own, with a way back.
fn set_up_note(lm: &LocalModel) -> Option<gtk::Widget> {
    if lm.is_embedding() {
        return None;
    }
    let s = core::recommended(lm);
    let differ = differences(lm, &s);
    if differ.is_empty() {
        return None;
    }
    if core::setting(&format!("tuned:{}", lm.path)) == "own" {
        let l = lm.clone();
        let back = act(&t("setup.back"), false, None, move || {
            if use_recommended(&l, &s) {
                redraw();
            }
        });
        let what = row(6, &[text(&t("setup.custom"), 13.5, "amber").upcast(), text(&tf("setup.changed", &[("fields", &differ.join(", "))]), 13.0, "muted").upcast()]);
        return Some(split(&what, &back, 12).upcast());
    }
    let gpu = core::machine().is_gpu();
    let offload = if !gpu {
        "setup.offload.cpu"
    } else if s.gpu_layers == Some(999) {
        "setup.offload.all"
    } else {
        "setup.offload.auto"
    };
    let mut chips: Vec<gtk::Widget> = vec![chip(&tf("setup.context", &[("n", &fmt::n0(s.context as i64))]), "soft", false).upcast(), chip(&t(offload), "soft", false).upcast()];
    if s.pictures {
        chips.push(chip(&t("setup.pictures"), "blue", false).upcast());
    }
    let (route, hears) = core::speech_route();
    if route == "audio.cpp" {
        chips.push(chip(&format!("Hears recordings · {}", short_speech(&hears)), "amber", false).upcast());
    }
    let recordings = core::recordings_memory();
    let reader = recommended_projector(&lm.path, &s);
    let need = core::needed(Some(lm), lm.bytes, s.context as i64, core::file_bytes(&reader));
    let m = core::machine();
    let total = if gpu { m.gpu_memory() } else { core::installed_ram().max(m.ram) }.max(1);
    let place = t(if gpu { "models.meter.placeGpu" } else { "models.meter.placeRam" });
    let mut pictures = if s.pictures { t("models.meter.pictures") } else { String::new() };
    if recordings > 0 {
        pictures.push_str(&format!(", and {} more while transcribing", fmt::bytes(recordings)));
    }
    let need_line = tf("setup.need", &[("needed", &fmt::bytes(need)), ("total", &fmt::bytes(total)), ("place", &place), ("pictures", &pictures)]);
    let left = column(
        8,
        &[
            row(8, &[glyph(G::FavoriteStarFill, 15, Some("amber")).upcast(), head(&t("setup.title"), 18.0, "ink").upcast()]).upcast(),
            pane::flow(6, &chips).upcast(),
            text(&need_line, 12.5, "soft").upcast(),
        ],
    );
    let l = lm.clone();
    let use_ = act(&t("setup.use"), true, Some(G::Play), move || {
        if !use_recommended(&l, &s) {
            return;
        }
        redraw();
        let m = l.path.clone();
        shell::work(move |ctx| async move {
            let secs = ctx.bg(move |c, r| core::models_ready(&m, r, c)).await?;
            ctx.report(&tf("models.hero.loaded", &[("seconds", &format!("{secs:.1}"))]));
            Ok(())
        });
    });
    let path = lm.path.clone();
    let own = act(&t("setup.own"), false, None, move || {
        core::set_setting(&format!("tuned:{path}"), "own");
        redraw();
    });
    use_.set_halign(gtk::Align::Fill);
    own.set_halign(gtk::Align::Fill);
    let actions = column(8, &[use_.upcast(), own.upcast()]);
    actions.set_size_request(200, -1);
    actions.set_hexpand(false);
    actions.set_valign(gtk::Align::Center);
    let b = split(&left, &actions, 20);
    add_dyn(&b, "& { background-color: #241C12; border: 1px solid #6B4A1E; border-radius: 8px; padding: 12px 16px; }");
    let c = pane::clamp(&b, 720, false);
    c.set_halign(gtk::Align::Start);
    Some(c.upcast())
}

/// The line under a setting: recommended, or what is recommended and a way to use it.
fn mark(combo: &gtk::DropDown, recommended: bool, value: &str, use_: impl Fn() + 'static) -> gtk::Widget {
    if recommended {
        return row(6, &[glyph(G::FavoriteStarFill, 12, Some("green")).upcast(), text(&t("inference.recommended"), 12.5, "green").upcast()]).upcast();
    }
    add_dyn(combo, &format!("dropdown& > button, dropdown& > button:hover {{ border-color: {}; }}", css("amber")));
    let link = gtk::Button::new();
    link.set_child(Some(&text(&t("inference.recommended.use"), 12.5, "red").nowrap()));
    add_dyn(&link, "button& { background: transparent; border: none; box-shadow: none; padding: 0; min-height: 0; min-width: 0; } button&:hover label { text-decoration: underline; }");
    set_name(&link, &t("inference.recommended.use"));
    link.set_valign(gtk::Align::Center);
    link.connect_clicked(move |_| use_());
    row(4, &[text(&tf("inference.recommended.other", &[("value", value)]), 12.5, "muted").upcast(), link.upcast()]).upcast()
}

// ---- hardware strip (11.4) -------------------------------------------------------------

#[derive(Clone)]
enum Probe {
    Cpu,
    Ram,
    Load(i64),
    Memory(i64, i64, bool),
    Nvml(i64),
}

struct Meter {
    probe: Probe,
    value: gtk::Label,
    bar: Option<gtk::ProgressBar>,
}

fn meter(name: &str, probe: Probe, meters: &mut Vec<Meter>) -> gtk::Widget {
    let value = label(&t("hardware.meter.pending"), "soft", 11.5).nowrap();
    let bar = progress(0.0, 1.0, true, name);
    bar.set_size_request(-1, 3);
    let s = split(&label(name, "muted", 11.0).nowrap(), &value, 8);
    meters.push(Meter { probe, value, bar: Some(bar.clone()) });
    column(3, &[s.upcast(), bar.upcast()]).upcast()
}

fn hw_tile(kind: &str, runs: bool, name: &str, details: &str, body: Vec<gtk::Widget>) -> gtk::Widget {
    let k = if runs { label(&tf("hardware.runsModels", &[("kind", kind)]), "green", 11.0) } else { label(kind, "muted", 11.0) };
    let n = text(name, 13.5, "ink").lines(1);
    let headc = column(2, &[k.upcast(), n.upcast()]);
    let mut kids = vec![headc.upcast()];
    kids.extend(body);
    let c = card(&column(8, &kids), 12);
    let mut tip = format!("{name}\n{details}");
    if runs {
        tip.push('\n');
        tip.push_str(&t("hardware.runsModels.tooltip"));
    }
    c.set_tooltip_text(Some(&tip));
    c.upcast()
}

fn hardware() -> gtk::Widget {
    let mut meters: Vec<Meter> = Vec::new();
    let mut tiles: Vec<gtk::Widget> = Vec::new();
    let m = core::machine();
    let cpu = core::processor();
    let cores = cpu.performance + cpu.efficient;
    let mut details = if cpu.efficient > 0 {
        tf("hardware.cpu.coresHybrid", &[("cores", &cores.to_string()), ("performance", &cpu.performance.to_string()), ("efficient", &cpu.efficient.to_string())])
    } else {
        tf("hardware.cpu.cores", &[("cores", &cores.to_string())])
    };
    details = tf("hardware.cpu.details", &[("cores", &details), ("threads", &cpu.threads.to_string())]);
    if cpu.cache > 0 {
        details.push('\n');
        details.push_str(&tf("hardware.cpu.cache", &[("bytes", &fmt::bytes(cpu.cache))]));
    }
    details.push('\n');
    details.push_str(&tf("hardware.cpu.arch", &[("arch", &cpu.arch), ("features", &cpu.features.join(", "))]));
    let usage = meter(&t("hardware.meter.usage"), Probe::Cpu, &mut meters);
    tiles.push(hw_tile(&t("hardware.kind.cpu"), !m.is_gpu(), &cpu.name, &details, vec![usage]));

    let ram = core::installed_ram().max(m.ram);
    let in_use = meter(&t("hardware.meter.inUse"), Probe::Ram, &mut meters);
    tiles.push(hw_tile(&t("hardware.kind.memory"), false, &tf("hardware.memory.name", &[("bytes", &fmt::bytes(ram))]), &t("hardware.memory.details"), vec![in_use]));

    let adapters = core::adapters();
    let used_names = core::runtime_gpu_names();
    for a in &adapters {
        let npu = a.kind == AdapterKind::Npu;
        let kind = t(if npu { "hardware.kind.npu" } else if a.integrated { "hardware.kind.integratedGpu" } else { "hardware.kind.gpu" });
        let runs = m.is_gpu() && !npu && used_names.iter().any(|n| *n == a.name);
        let mut lines = vec![t(if npu { "hardware.adapter.npu" } else if a.integrated { "hardware.adapter.integrated" } else { "hardware.adapter.card" })];
        if a.dedicated > 0 {
            lines.push(tf(if npu || a.integrated { "hardware.adapter.reservedMemory" } else { "hardware.adapter.dedicated" }, &[("bytes", &fmt::bytes(a.dedicated))]));
        }
        if a.shared > 0 {
            lines.push(tf("hardware.adapter.shared", &[("bytes", &fmt::bytes(a.shared))]));
        }
        if !a.driver.is_empty() {
            lines.push(tf("hardware.adapter.driver", &[("version", &a.driver)]));
        }
        if npu {
            lines.push(t("hardware.adapter.npuNote"));
        }
        let mut body = vec![meter(&t("hardware.meter.usage"), Probe::Load(a.id), &mut meters)];
        if a.dedicated > 0 {
            let key = if !npu && !a.integrated { "hardware.meter.vram" } else { "hardware.meter.reserved" };
            body.push(meter(&t(key), Probe::Memory(a.id, a.dedicated, true), &mut meters));
        } else if a.shared > 0 {
            body.push(meter(&t("hardware.meter.shared"), Probe::Memory(a.id, a.shared, false), &mut meters));
        }
        if a.name.to_uppercase().contains("NVIDIA") {
            let l = label("", "muted", 11.0).nowrap();
            l.set_visible(false);
            meters.push(Meter { probe: Probe::Nvml(a.id), value: l.clone(), bar: None });
            body.push(l.upcast());
        }
        tiles.push(hw_tile(&kind, runs, &a.name, &lines.join("\n"), body));
    }
    let n = tiles.len();
    let grid = pane::columns(move |w, _| (((w + 10) / 210).max(1) as usize).min(n), 10, 10, true, &tiles);
    sample(grid.upcast_ref(), Rc::new(meters), adapters);
    grid.upcast()
}

/// Reads sensors off the UI thread every second while the strip is on screen.
fn sample(w: &gtk::Widget, meters: Rc<Vec<Meter>>, adapters: Vec<Adapter>) {
    let timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    let adapters = Rc::new(adapters);
    let t2 = timer.clone();
    w.connect_map(move |_| {
        core::sensors_start();
        let inflight = Rc::new(Cell::new(false));
        let meters = meters.clone();
        let adapters = adapters.clone();
        let id = glib::timeout_add_local(Duration::from_millis(1000), move || {
            if inflight.replace(true) {
                return glib::ControlFlow::Continue;
            }
            let a = (*adapters).clone();
            let meters = meters.clone();
            let inflight = inflight.clone();
            spawn(async move {
                if let Some(r) = shell::background(move || core::sensors_read(&a)).await {
                    show_reading(&meters, &r);
                }
                inflight.set(false);
            });
            glib::ControlFlow::Continue
        });
        if let Some(old) = t2.borrow_mut().replace(id) {
            old.remove();
        }
    });
    w.connect_unmap(move |_| {
        if let Some(id) = timer.borrow_mut().take() {
            id.remove();
        }
        core::sensors_stop();
    });
}

fn show_reading(meters: &[Meter], r: &core::Reading) {
    let unknown = t("hardware.meter.unknown");
    for m in meters {
        let (text_, frac) = match &m.probe {
            Probe::Cpu => match r.cpu {
                Some(p) => (tf("hardware.meter.percent", &[("p", &format!("{p:.0}"))]), p / 100.0),
                None => (unknown.clone(), 0.0),
            },
            Probe::Ram if r.ram_total > 0 => (
                tf("hardware.meter.filled", &[("used", &fmt::bytes(r.ram_used)), ("total", &fmt::bytes(r.ram_total))]),
                r.ram_used as f64 / r.ram_total as f64,
            ),
            Probe::Ram => (unknown.clone(), 0.0),
            Probe::Load(id) => match r.adapters.get(id).and_then(|a| a.load) {
                Some(p) => (tf("hardware.meter.percent", &[("p", &format!("{p:.0}"))]), p / 100.0),
                None => (unknown.clone(), 0.0),
            },
            Probe::Memory(id, total, dedicated) => {
                let used = r.adapters.get(id).and_then(|a| if *dedicated { a.dedicated } else { a.shared });
                match used {
                    Some(u) => (tf("hardware.meter.filled", &[("used", &fmt::bytes(u)), ("total", &fmt::bytes(*total))]), u as f64 / (*total).max(1) as f64),
                    None => (unknown.clone(), 0.0),
                }
            }
            Probe::Nvml(id) => {
                let mut parts = Vec::new();
                if let Some(a) = r.adapters.get(id) {
                    if let Some(tc) = a.temperature {
                        parts.push(tf("hardware.nvml.temperature", &[("t", &format!("{tc:.0}"))]));
                    }
                    match (a.watts, a.watt_limit) {
                        (Some(w), Some(cap)) => parts.push(tf("hardware.nvml.wattsCap", &[("w", &format!("{w:.0}")), ("cap", &format!("{cap:.0}"))])),
                        (Some(w), None) => parts.push(tf("hardware.nvml.watts", &[("w", &format!("{w:.0}"))])),
                        _ => {}
                    }
                }
                m.value.set_visible(!parts.is_empty());
                (parts.join(" · "), 0.0)
            }
        };
        m.value.set_text(&text_);
        if let Some(b) = &m.bar {
            b.set_fraction(frac.clamp(0.0, 1.0));
        }
    }
}

// ---- Try it (11.5) ---------------------------------------------------------------------

fn try_it() -> gtk::Widget {
    let header = row(10, &[text(&t("tryIt.title"), 14.5, "ink").upcast(), text(&t("tryIt.hint"), 12.5, "muted").upcast()]);
    let stats = label("", "muted", 11.0).nowrap();
    let out = text("", 15.0, "ink").sel();
    let reply_col = column(12, &[section_title(&t("tryIt.reply.title"), Some(stats.clone().upcast())).upcast(), out.clone().upcast()]);
    let reply = card(&reply_col, 20);
    reply.set_size_request(-1, 220);

    let (sys0, prompt0, temp0) = st(|s| {
        (
            s.system.clone().unwrap_or_else(|| t("tryIt.system.default")),
            s.prompt.clone().unwrap_or_else(|| t("tryIt.prompt.default")),
            s.temperature.unwrap_or(0.3),
        )
    });
    let sys = entry("", &t("tryIt.system.header"));
    sys.set_text(&sys0);
    sys.connect_changed(|e| st(|s| s.system = Some(e.text().to_string())));
    let (pw, ptv) = textarea("", 90, &t("tryIt.prompt.header"));
    pw.set_size_request(-1, 90);
    ptv.buffer().set_text(&prompt0);
    ptv.buffer().connect_changed(|b| st(|s| s.prompt = Some(b.text(&b.start_iter(), &b.end_iter(), false).to_string())));
    let pscroll = gtk::ScrolledWindow::new();
    pscroll.set_child(Some(&pw));
    pscroll.set_propagate_natural_height(true);
    pscroll.set_max_content_height(220);
    pscroll.set_min_content_height(90);
    let temp = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.5, 0.05);
    temp.set_value(temp0);
    temp.set_draw_value(true);
    temp.set_digits(2);
    set_name(&temp, &t("tryIt.temperature.header"));
    temp.connect_value_changed(|s| st(|x| x.temperature = Some(s.value())));
    let run = act(&t("tryIt.run"), true, Some(G::Play), run_bench);
    let stop = act(&t("tryIt.stop"), false, Some(G::Stop), || {
        if let Some(c) = shell::app().bench.borrow().as_ref() {
            c.cancel();
        }
    });
    let form = column(
        14,
        &[
            with_header(&t("tryIt.system.header"), &sys).upcast(),
            with_header(&t("tryIt.prompt.header"), &pscroll).upcast(),
            with_header(&t("tryIt.temperature.header"), &temp).upcast(),
            row(8, &[run.clone().upcast(), stop.clone().upcast()]).upcast(),
        ],
    );
    UI.with(|u| {
        let mut u = u.borrow_mut();
        u.reply = Some(out);
        u.stats = Some(stats);
        u.run = Some(run);
        u.stop = Some(stop);
    });
    update_bench();
    let body = pane::main_side(&reply, &form, 360, false);
    pad(&body, 0, 12, 0, 4);
    let open = st(|s| s.try_open) || bench_running();
    let e = expander(&header, &body, open, &t("tryIt.title"), |o| st(|s| s.try_open = o));
    e.set_vexpand(false);
    e.upcast()
}

fn reply_font() -> Font {
    let mut f = Font::new(Fam::Ui, 15.0);
    f.line_px = 23.0;
    f
}

fn update_bench() {
    let (out, stats, run, stop) = UI.with(|u| {
        let u = u.borrow();
        (u.reply.clone(), u.stats.clone(), u.run.clone(), u.stop.clone())
    });
    let Some(out) = out else { return };
    let running = bench_running();
    let (text_, stats_text, loading) = st(|s| (s.bench_text.clone(), s.bench_stats.clone(), s.bench_loading));
    let has_model = model_file().is_some();
    if !text_.is_empty() {
        out.set_text(&text_);
        style(&out, &reply_font(), Some("ink"));
    } else {
        let msg = if running && !loading {
            t("tryIt.thinking")
        } else if running {
            t("tryIt.loading")
        } else if has_model {
            t("tryIt.idle")
        } else {
            t("tryIt.noModel")
        };
        out.set_text(&msg);
        style(&out, &reply_font(), Some("muted"));
    }
    if let Some(s) = stats {
        s.set_text(&fmt::upper(&stats_text));
    }
    if let Some(r) = run {
        r.set_sensitive(!shell::busy() && has_model);
    }
    if let Some(s) = stop {
        s.set_visible(running);
    }
}

fn run_bench() {
    if shell::busy() {
        shell::busy_toast();
        return;
    }
    let Some(model) = model_file() else { return };
    let cancel = Cancel::new();
    *shell::app().bench.borrow_mut() = Some(cancel.clone());
    crate::activity::changed();
    let (system, prompt, temp) = st(|s| {
        s.bench_text.clear();
        s.bench_stats.clear();
        s.bench_loading = core::engine_state() != EngineState::Ready || core::engine_model() != model;
        s.try_open = true;
        (
            s.system.clone().unwrap_or_else(|| t("tryIt.system.default")),
            s.prompt.clone().unwrap_or_else(|| t("tryIt.prompt.default")),
            s.temperature.unwrap_or(0.3),
        )
    });
    shell::live();
    spawn(async move {
        let c1 = cancel.clone();
        let m = model.clone();
        let loaded = shell::background(move || {
            let rep = |s: &str| {
                let s = s.to_string();
                glib::MainContext::default().invoke(move || shell::report(&s));
            };
            core::models_ready(&m, &rep, &c1)
        })
        .await
        .unwrap_or_else(|| Err("The operation stopped unexpectedly.".into()));
        let result = match loaded {
            Err(e) => Err(e),
            Ok(load) => {
                st(|s| s.bench_loading = false);
                shell::live();
                let c2 = cancel.clone();
                shell::background(move || {
                    let piece = |p: &str| {
                        let p = p.to_string();
                        glib::MainContext::default().invoke(move || {
                            st(|s| s.bench_text.push_str(&p));
                            update_bench();
                        });
                    };
                    core::models_stream(&system, &prompt, temp, &piece, &c2).map(|mut s| {
                        s.load_seconds = load;
                        s
                    })
                })
                .await
                .unwrap_or_else(|| Err("The operation stopped unexpectedly.".into()))
            }
        };
        *shell::app().bench.borrow_mut() = None;
        let outcome = match &result {
            Ok(_) => newsroom::pieces::Step::Done,
            Err(e) if cancel.is_cancelled() || e == core::CANCELLED => newsroom::pieces::Step::Stopped,
            Err(_) => newsroom::pieces::Step::Failed,
        };
        match result {
            Ok(s) => {
                let mut line = tf(
                    "tryIt.stats",
                    &[("tps", &format!("{:.1}", s.tokens_per_second)), ("tokens", &s.tokens.to_string()), ("ms", &format!("{:.0}", s.first_token_ms))],
                );
                if s.load_seconds > 1.0 {
                    line.push_str(&tf("tryIt.statsLoad", &[("seconds", &format!("{:.1}", s.load_seconds))]));
                }
                st(|x| x.bench_stats = line);
                shell::report(&t("tryIt.finished"));
            }
            Err(e) if cancel.is_cancelled() || e == core::CANCELLED => st(|x| x.bench_stats = t("tryIt.stopped")),
            Err(e) => shell::fail(&e),
        }
        st(|s| s.bench_loading = false);
        if shell::app().closing.get() {
            return;
        }
        shell::live();
        let note = match outcome {
            newsroom::pieces::Step::Done => st(|s| s.bench_stats.clone()),
            newsroom::pieces::Step::Stopped => "Stopped".to_string(),
            _ => shell::status_text(),
        };
        crate::activity::remember("Test run", &note, outcome, vec![]);
        crate::activity::next();
    });
}

// ---- runtime output (11.6) -------------------------------------------------------------

fn runtime_output() -> gtk::Widget {
    let header = row(10, &[text(&t("runtimeOutput.title"), 14.5, "ink").upcast(), text("What llama.cpp and audio.cpp printed while loading and running", 12.5, "muted").upcast()]);
    let l = text_in("", Fam::Mono, 12.0, "soft", 400).sel();
    l.set_valign(gtk::Align::Start);
    let sw = gtk::ScrolledWindow::new();
    sw.set_child(Some(&l));
    sw.set_size_request(-1, 260);
    sw.set_hscrollbar_policy(gtk::PolicyType::Never);
    pad(&l, 12, 12, 12, 12);
    add_dyn(&sw, &format!("& {{ background-color: {}; border-radius: 4px; }}", css("chrome")));
    UI.with(|u| {
        let mut u = u.borrow_mut();
        u.console = Some((l, sw.clone()));
        u.console_text = "\u{1}".into();
    });
    update_console();
    let body = vbox(8);
    let which = selector(&[("llama.cpp".to_string(), None), ("audio.cpp".to_string(), None)], usize::from(st(|s| s.console_speech)), |i| {
        st(|s| s.console_speech = i == 1);
        UI.with(|u| u.borrow_mut().console_text = "\u{1}".into());
        update_console();
    });
    pad(&which, 0, 12, 0, 0);
    body.append(&which);
    pad(&sw, 0, 12, 0, 4);
    body.append(&sw);
    let open = st(|s| s.console_open);
    let e = expander(&header, &body, open, &t("runtimeOutput.title"), |o| st(|s| s.console_open = o));
    e.set_vexpand(false);
    e.upcast()
}

fn update_console() {
    let Some((l, sw)) = UI.with(|u| u.borrow().console.clone()) else { return };
    let speech = st(|s| s.console_speech);
    let lines = if speech { core::hearing_console() } else { core::console_lines() };
    let n = lines.len();
    let s = if n > 0 {
        lines[n.saturating_sub(200)..].join("\n")
    } else if speech {
        "Nothing yet. audio.cpp's output appears here while a recording is written out.".to_string()
    } else {
        t("runtimeOutput.empty")
    };
    let changed = UI.with(|u| {
        let mut u = u.borrow_mut();
        if u.console_text == s { false } else { u.console_text = s.clone(); true }
    });
    if changed {
        l.set_text(&s);
        glib::idle_add_local_once(move || {
            let a = sw.vadjustment();
            a.set_value(a.upper() - a.page_size());
        });
    }
}

// ---- download queue (11.7) -------------------------------------------------------------

struct Transfer {
    id: u64,
    repo: String,
    bundle: Vec<Weight>,
    use_now: bool,
    name: String,
    running: Cell<bool>,
    /// In line behind another download; shows as waiting in the activity drawer.
    waits: Cell<bool>,
    done: Cell<i64>,
    total: Cell<i64>,
    note: RefCell<String>,
    cancel: RefCell<Cancel>,
    /// (when, bytes) of the last speed sample; the first report sets the baseline.
    sample: Cell<Option<(Instant, i64)>>,
    speed: Cell<f64>,
    widgets: RefCell<Option<(gtk::ProgressBar, gtk::Label)>>,
    /// Runs once when the download ends: true when it was installed.
    then: RefCell<Option<Box<dyn FnOnce(bool)>>>,
}

impl Transfer {
    fn show(&self) {
        if let Some((bar, note)) = self.widgets.borrow().as_ref() {
            let total = self.total.get().max(1);
            bar.set_fraction((self.done.get() as f64 / total as f64).clamp(0.0, 1.0));
            if self.running.get() { bar.remove_css_class("paused") } else { bar.add_css_class("paused") }
            note.set_text(&self.note.borrow());
        }
    }

    fn progress(&self, done: i64, total: i64) {
        self.done.set(done);
        self.total.set(total);
        let now = Instant::now();
        match self.sample.get() {
            None => self.sample.set(Some((now, done))),
            Some((at, bytes)) => {
                let dt = now.duration_since(at).as_secs_f64();
                if dt > 0.8 {
                    let inst = (done - bytes).max(0) as f64 / dt;
                    let old = self.speed.get();
                    self.speed.set(if old <= 0.0 { inst } else { 0.6 * old + 0.4 * inst });
                    self.sample.set(Some((now, done)));
                }
            }
        }
        let speed = self.speed.get();
        let note = if speed > 0.0 {
            let left = ((total - done).max(0) as f64 / speed) as i64;
            tf("transfer.progressSpeed", &[("done", &fmt::bytes(done)), ("total", &fmt::bytes(total)), ("speed", &fmt::bytes(speed as i64)), ("eta", &eta(left))])
        } else {
            tf("transfer.progress", &[("done", &fmt::bytes(done)), ("total", &fmt::bytes(total))])
        };
        *self.note.borrow_mut() = note;
        self.show();
    }
}

fn eta(s: i64) -> String {
    if s >= 3600 {
        tf("transfer.eta.hours", &[("h", &(s / 3600).to_string()), ("m", &((s % 3600) / 60).to_string())])
    } else if s >= 60 {
        tf("transfer.eta.minutes", &[("m", &(s / 60).to_string()), ("s", &(s % 60).to_string())])
    } else {
        tf("transfer.eta.seconds", &[("s", &s.to_string())])
    }
}

pub fn running_downloads() -> usize {
    TRANSFERS.with(|t| t.borrow().iter().filter(|x| x.running.get()).count())
}

pub fn cancel_all() {
    TRANSFERS.with(|t| {
        for x in t.borrow().iter() {
            x.cancel.borrow().cancel();
        }
    });
    // Downloads in line are dropped.
    let waiting = TRANSFERS.with(|t| t.borrow().iter().any(|x| x.waits.get()));
    if waiting {
        TRANSFERS.with(|t| t.borrow_mut().retain(|x| !x.waits.get()));
        shell::live();
    }
}

/// Downloads running or in line, as the activity drawer lists them (ui.md 4.5).
pub fn activity_entries() -> Vec<crate::activity::Entry> {
    use newsroom::pieces::Step;
    let list = TRANSFERS.with(|t| t.borrow().clone());
    list.into_iter()
        .filter(|x| x.running.get() || x.waits.get())
        .map(|x| {
            let running = x.running.get();
            let total = x.total.get();
            let share = (running && total > 0).then(|| (x.done.get() as f64 / total as f64).clamp(0.0, 1.0));
            let t2 = x.clone();
            crate::activity::Entry {
                key: format!("dl:{}/{}", x.repo, x.bundle[0].name),
                title: format!("Download {}", x.name),
                meta: x.note.borrow().clone(),
                state: if running { Step::Running } else { Step::Waiting },
                share,
                stop: Some(Rc::new(move || {
                    // Running: pause it. In line: drop it.
                    t2.cancel.borrow().cancel();
                    if t2.waits.get() {
                        let id = t2.id;
                        TRANSFERS.with(|t| t.borrow_mut().retain(|x| x.id != id));
                        shell::live();
                        crate::activity::changed();
                    }
                })),
                parts: vec![],
            }
        })
        .collect()
}

fn queue_key() -> String {
    TRANSFERS.with(|t| t.borrow().iter().map(|x| format!("{}:{}", x.id, x.running.get())).collect::<Vec<_>>().join(","))
}

fn fill_queue(slot: &gtk::Box) {
    clear_box(slot);
    UI.with(|u| u.borrow_mut().queue_key = queue_key());
    let list = TRANSFERS.with(|t| t.borrow().clone());
    slot.set_visible(!list.is_empty());
    for tr in list {
        let bar = progress(0.0, 1.0, true, &tr.name);
        let note = text("", 12.5, "muted");
        *tr.widgets.borrow_mut() = Some((bar.clone(), note.clone()));
        tr.show();
        let name: gtk::Widget = if tr.repo == core::speech_repo() {
            row(8, &[head(&tr.name, 15.0, "ink").lines(1).upcast(), chip("For recordings", "amber", false).upcast()]).upcast()
        } else {
            head(&tr.name, 15.0, "ink").lines(1).upcast()
        };
        let left = column(6, &[name, bar.upcast(), note.upcast()]);
        let buttons: Vec<gtk::Widget> = if tr.running.get() {
            let t2 = tr.clone();
            vec![act(&t("transfer.pause"), false, None, move || t2.cancel.borrow().cancel()).upcast()]
        } else {
            let t2 = tr.clone();
            let t3 = tr.clone();
            vec![
                act(&t("transfer.resume"), false, None, move || start(t2.clone())).upcast(),
                icon_button(G::Cancel, &t("transfer.dismiss"), move || {
                    let id = t3.id;
                    TRANSFERS.with(|t| t.borrow_mut().retain(|x| x.id != id));
                    shell::draw_rail();
                    shell::live();
                })
                .upcast(),
            ]
        };
        let r = row(8, &buttons);
        r.set_valign(gtk::Align::Center);
        slot.append(&card(&split(&left, &r, 18), 13));
    }
}

/// Fetch(repo, weight, projector?, useNow): the transfer, or None when it is already running.
fn fetch(repo: &str, weight: &Weight, projector: Option<Weight>, use_now: bool) -> Option<Rc<Transfer>> {
    let dup = TRANSFERS.with(|t| t.borrow().iter().any(|x| x.running.get() && x.repo == repo && x.bundle[0].name == weight.name));
    if dup {
        return None;
    }
    let mut bundle = vec![weight.clone()];
    bundle.extend(projector);
    let tr = new_transfer(repo, bundle, use_now);
    TRANSFERS.with(|t| t.borrow_mut().push(tr.clone()));
    start(tr.clone());
    Some(tr)
}

fn new_transfer(repo: &str, bundle: Vec<Weight>, use_now: bool) -> Rc<Transfer> {
    let id = NEXT.with(|n| {
        let v = n.get();
        n.set(v + 1);
        v
    });
    let name = fmt::clean_model_name(bundle[0].name.rsplit('/').next().unwrap_or(""));
    Rc::new(Transfer {
        id,
        repo: repo.to_string(),
        total: Cell::new(bundle.iter().map(|w| w.bytes()).sum()),
        bundle,
        use_now,
        name,
        running: Cell::new(false),
        waits: Cell::new(false),
        done: Cell::new(0),
        note: RefCell::new(t("transfer.starting")),
        cancel: RefCell::new(Cancel::new()),
        sample: Cell::new(None),
        speed: Cell::new(0.0),
        widgets: RefCell::new(None),
        then: RefCell::new(None),
    })
}

fn start(tr: Rc<Transfer>) {
    let cancel = Cancel::new();
    *tr.cancel.borrow_mut() = cancel.clone();
    tr.running.set(true);
    tr.sample.set(None);
    tr.speed.set(0.0);
    *tr.note.borrow_mut() = t("transfer.starting");
    shell::draw_rail();
    shell::live();
    crate::activity::changed();
    let (repo, bundle, id) = (tr.repo.clone(), tr.bundle.clone(), tr.id);
    spawn(async move {
        let c = cancel.clone();
        let r = shell::background(move || {
            let progress = move |done: i64, total: i64| {
                glib::MainContext::default().invoke(move || {
                    if let Some(tr) = TRANSFERS.with(|t| t.borrow().iter().find(|x| x.id == id).cloned()) {
                        tr.progress(done, total);
                    }
                });
            };
            core::install(&repo, &bundle, &progress, &c)
        })
        .await
        .unwrap_or_else(|| Err("The operation stopped unexpectedly.".into()));
        tr.running.set(false);
        let ok = r.is_ok();
        let title = format!("Download {}", tr.name);
        let outcome = match &r {
            Ok(_) => newsroom::pieces::Step::Done,
            Err(e) if cancel.is_cancelled() || e == core::CANCELLED => newsroom::pieces::Step::Stopped,
            Err(_) => newsroom::pieces::Step::Failed,
        };
        match r {
            Ok(path) if core::gguf_read(&path).is_some_and(|i| i.is_speech) => {
                TRANSFERS.with(|t| t.borrow_mut().retain(|x| x.id != tr.id));
                places::scan_library(false);
                if tr.use_now {
                    use_for_recordings(&path);
                } else {
                    let p = path.clone();
                    let action: shell::ToastAction = ("Use for recordings".to_string(), Rc::new(move || use_for_recordings(&p)));
                    shell::notify(&t("transfer.verified.title"), &core::speech_name(&path), Severity::Success, Some(action));
                }
            }
            Ok(path) => {
                TRANSFERS.with(|t| t.borrow_mut().retain(|x| x.id != tr.id));
                let embedding = core::gguf_read(&path).map(|i| i.is_embedding).unwrap_or(false);
                if tr.use_now && !embedding && !shell::busy() {
                    use_model(&path);
                } else {
                    let p = path.clone();
                    let action: shell::ToastAction = (
                        t("transfer.useNow"),
                        Rc::new(move || {
                            if embedding {
                                core::set_setting("embedding", &p);
                                redraw();
                            } else {
                                use_model(&p);
                            }
                        }),
                    );
                    shell::notify(&t("transfer.verified.title"), &core::model_name(&path), Severity::Success, Some(action));
                }
                places::scan_library(false);
            }
            Err(e) if cancel.is_cancelled() || e == core::CANCELLED => *tr.note.borrow_mut() = t("transfer.paused"),
            Err(e) => {
                *tr.note.borrow_mut() = e.clone();
                shell::fail(&e);
            }
        }
        if !shell::app().closing.get() {
            let note = if outcome == newsroom::pieces::Step::Done { "Downloaded and verified".to_string() } else { tr.note.borrow().clone() };
            crate::activity::remember(&title, &note, outcome, vec![]);
        }
        let then = tr.then.borrow_mut().take();
        if let Some(f) = then {
            f(ok);
        }
        shell::draw_rail();
        shell::live();
    });
}

// ---- library operations (11.9) ---------------------------------------------------------

/// UseModel(path).
fn use_model(path: &str) {
    if shell::busy() {
        shell::busy_toast();
        return;
    }
    core::models_stop();
    core::set_setting("model", path);
    crate::pages::guide::did("model");
    core::set_projector(Some(core::projector_for(path)));
    shell::notify(&t("models.used.title"), &core::model_name(path), Severity::Success, None);
    shell::draw_engine_card();
    redraw();
}

fn use_embedding(path: &str, title: &str) {
    core::set_setting("embedding", path);
    shell::notify(&t("library.semanticOn.title"), title, Severity::Success, None);
    redraw();
}

/// Add GGUF file… / Choose a GGUF file…
fn import() {
    open_files(&["gguf"], false, |paths| {
        let Some(p) = paths.first() else { return };
        let path = p.to_string_lossy().to_string();
        match core::gguf_read(&path) {
            Some(info) if info.readable => {
                let mut list = core::imports();
                if !list.contains(&path) {
                    list.push(path.clone());
                    core::set_imports(&list);
                }
                places::scan_library(false);
                if info.is_speech {
                    use_for_recordings(&path);
                } else if info.is_embedding {
                    use_embedding(&path, &fmt::file_name(&path));
                } else {
                    use_model(&path);
                }
            }
            _ => shell::fail(&t("library.import.notGguf")),
        }
    });
}

fn delete(m: LocalModel) {
    spawn(async move {
        let yes = dialogs::confirm(
            &tf("library.delete.confirm.title", &[("title", &m.title)]),
            &tf("library.delete.confirm.body", &[("bytes", &fmt::bytes(m.bytes))]),
            &t("library.delete.confirm.yes"),
        )
        .await;
        if !yes {
            return;
        }
        if shell::busy() && model_setting() == m.path {
            shell::busy_toast();
            return;
        }
        let path = m.path.clone();
        match shell::background(move || core::delete_model(&path)).await.unwrap_or_else(|| Err("The operation stopped unexpectedly.".into())) {
            Ok(freed) => {
                for k in ["model", "embedding", "speech"] {
                    if core::setting(k) == m.path {
                        core::set_setting(k, "");
                    }
                }
                shell::notify(&t("library.deleted.title"), &tf("library.deleted.body", &[("bytes", &fmt::bytes(freed))]), Severity::Success, None);
                shell::draw_engine_card();
                places::scan_library(false);
            }
            Err(e) => shell::fail(&e),
        }
    });
}

fn forget(m: &LocalModel) {
    if model_setting() == m.path {
        if shell::busy() {
            shell::busy_toast();
            return;
        }
        core::models_stop();
        core::set_setting("model", "");
        shell::draw_engine_card();
    }
    if core::setting("embedding") == m.path {
        core::set_setting("embedding", "");
    }
    let list: Vec<String> = core::imports().into_iter().filter(|p| *p != m.path).collect();
    core::set_imports(&list);
    places::scan_library(false);
}

// ---- Recommended (11.8) ----------------------------------------------------------------

fn tier_tone(key: &str) -> &'static str {
    match key {
        "quick" => "blue",
        "balanced" => "red",
        _ => "amber",
    }
}

fn start_resolving(p: &Pick) {
    if st(|s| s.resolved.contains_key(&p.search) || !s.resolving.insert(p.search.clone())) {
        return;
    }
    let cancel = Cancel::new();
    let c2 = cancel.clone();
    glib::timeout_add_local_once(Duration::from_secs(40), move || c2.cancel());
    let pick = p.clone();
    spawn(async move {
        let key = pick.search.clone();
        let r = shell::background(move || core::resolve_pick(&pick, &cancel)).await.unwrap_or(Ok(None));
        st(|s| {
            s.resolving.remove(&key);
            match r {
                Ok(v) => {
                    s.resolved.insert(key, v);
                }
                Err(e) => {
                    s.resolved.insert(key, None);
                    if e != core::CANCELLED {
                        s.hub_error = e;
                    }
                }
            }
        });
        if st(|s| s.tab) == 0 {
            redraw();
        }
    });
}

fn trial_for(path: &str) -> Option<core::TrialResult> {
    let name = fmt::file_name(path);
    core::trial_results().into_iter().find(|r| r.model == name)
}

fn recommended_tab() -> gtk::Widget {
    let m = core::machine();
    let ram = core::installed_ram().max(m.ram);
    let (gpu_mode, usable) = usable();
    let usable_f = usable.max(1) as f64;
    let ctx = context();
    let lib = library();
    let model = model_setting();
    let current = lib.iter().find(|l| l.path == model).cloned();
    let current_need = current.as_ref().map(|c| core::needed(Some(c), c.bytes, ctx, 0)).unwrap_or(0);
    let picks = core::picks();
    let balanced = picks.iter().find(|p| p.key == "balanced").cloned().unwrap_or_default();

    // 1. This PC
    let gpu_names = core::runtime_gpu_names();
    let title = if gpu_mode && !gpu_names.is_empty() { gpu_names.join(", ") } else { t("advisor.noGpu") };
    let sub = if gpu_mode {
        tf("advisor.gpuLine", &[("gpu", &fmt::bytes(m.gpu_memory())), ("ram", &fmt::bytes(ram)), ("backend", &core::backend())])
    } else {
        tf("advisor.cpuLine", &[("ram", &fmt::bytes(ram))])
    };
    let left = column(4, &[label(&t("advisor.thisPc"), "muted", 11.0).upcast(), text(&title, 16.0, "ink").upcast(), text(&sub, 13.0, "soft").upcast()]);
    let where_ = t(if gpu_mode { "advisor.capacity.graphics" } else { "advisor.capacity.system" });
    let bar = segment_bar(12, 6.0, "edge", vec![(balanced.estimate as f64 / usable_f, hex("yarn"))], Some((current_need as f64 / usable_f, "#8A7A68".into())));
    set_name(
        &bar,
        &tf("advisor.bar.accessibleName", &[("current", &fmt::bytes(current_need)), ("balanced", &fmt::bytes(balanced.estimate)), ("usable", &fmt::bytes(usable))]),
    );
    let in_use = match &current {
        Some(c) => tf("advisor.legend.inUse", &[("model", &core::model_name(&c.path)), ("bytes", &fmt::bytes(current_need))]),
        None => t("advisor.legend.none"),
    };
    let legend = pane::flow(
        16,
        &[
            row(6, &[dot("#8A7A68", 8).upcast(), text(&in_use, 12.0, "muted").upcast()]).upcast(),
            row(6, &[dot("yarn", 8).upcast(), text(&tf("advisor.legend.balanced", &[("bytes", &fmt::bytes(balanced.estimate))]), 12.0, "muted").upcast()]).upcast(),
        ],
    );
    let right = column(
        6,
        &[
            split(
                &text(&tf("advisor.usable", &[("where", &where_)]), 12.0, "soft"),
                &text(&tf("advisor.usableAbout", &[("bytes", &fmt::bytes((usable as f64 * 0.94) as i64))]), 12.0, "soft"),
                8,
            )
            .upcast(),
            bar.upcast(),
            legend.upcast(),
        ],
    );
    // WithWidth(…, 440): exactly 440 wide, whatever its texts would like.
    let right = crate::pane::clamp_min(&right, 440, 440);
    right.set_hexpand(false);
    let this_pc = card(&split(&left, &right, 16), 18);
    let mut kids: Vec<gtk::Widget> = vec![this_pc.upcast()];

    // 2. Caution
    if let Some(c) = &current {
        let caution = core::caution(c);
        let name = core::model_name(&c.path);
        let share = current_need as f64 / usable_f;
        let sentence = if !caution.is_empty() {
            tf("advisor.caution", &[("model", &name), ("caution", &caution)])
        } else if balanced.estimate as f64 > 1.6 * current_need as f64 && share < 0.45 {
            tf("advisor.larger", &[("model", &name), ("share", &format!("{:.0}", share * 100.0)), ("balanced", &balanced.family)])
        } else {
            String::new()
        };
        if !sentence.is_empty() {
            let p = c.path.clone();
            let test = job(&t("advisor.testIt"), false, Some(G::Diagnostic), move |ctx| run_trial(ctx, p.clone()));
            let b = split(&text(&sentence, 14.0, "ink"), &test, 12);
            add_dyn(&b, "& { background-color: #241C12; border: 1px solid #6B4A1E; border-radius: 8px; padding: 12px 16px; }");
            kids.push(b.upcast());
        }
    }

    // 3. Tier cards
    let mut cards: Vec<gtk::Widget> = Vec::new();
    for p in &picks {
        start_resolving(p);
        cards.push(tier_card(p, &lib, &model, usable_f, ctx));
    }
    kids.push(pane::columns(|w, _| if w < 860 { 1 } else { 3 }, 14, 14, true, &cards).upcast());

    // 4. Hub error, 5. footnote
    let hub_error = st(|s| s.hub_error.clone());
    if !hub_error.is_empty() {
        kids.push(text(&tf("advisor.hubError", &[("error", &hub_error)]), 12.5, "amber").upcast());
    }
    kids.push(text(&t("advisor.footnote"), 12.0, "muted").upcast());

    // 6. Test table and search by meaning
    kids.push(pane::main_side(&test_table(&lib, &model), &search_card(&lib), 360, false).upcast());
    column(16, &kids).upcast()
}

fn tier_card(p: &Pick, lib: &[LocalModel], model: &str, usable: f64, _ctx: i64) -> gtk::Widget {
    let balanced = p.key == "balanced";
    let tone = tier_tone(&p.key);
    let tier_key = if balanced { "advisor.tier.balanced.recommended".to_string() } else { format!("advisor.tier.{}.label", p.key) };
    let tier_label = t(&tier_key);
    let why = t(&format!("advisor.tier.{}.why", p.key));
    let resolved = st(|s| s.resolved.get(&p.search).cloned());
    let file_line = match &resolved {
        Some(Some(r)) => tf("advisor.file.found", &[("publisher", &r.publisher), ("quant", &r.weight.quant()), ("bytes", &fmt::bytes(r.weight.bytes()))]),
        Some(None) => t("advisor.file.none"),
        None => tf("advisor.file.estimate", &[("quant", &p.quant), ("bytes", &fmt::bytes(p.estimate - (900i64 << 20)))]),
    };
    let v = core::judge(p.estimate);
    let share = p.estimate as f64 / usable;
    let fit_key = match v {
        Verdict::Gpu if share > 0.85 => "advisor.fit.gpuTight",
        Verdict::Gpu => "advisor.fit.gpu",
        Verdict::Shared => "advisor.fit.shared",
        Verdict::Cpu => "advisor.fit.cpu",
        Verdict::TooLarge => "advisor.fit.tooLarge",
    };
    // The meter is drawn in the tier's tone (Quick blue, Balanced red, Best results amber).
    let meter_ = segment_bar(8, 4.0, "edge", vec![(share, hex(tone))], None);
    let strength = {
        let s = t(&format!("advisor.family.{}", p.search));
        if s.starts_with("advisor.family.") { p.strength.clone() } else { s }
    };
    let mut kids: Vec<gtk::Widget> = vec![
        label(&tier_label, tone, 11.0).upcast(),
        text(&why, 12.5, "muted").upcast(),
        head(&p.family, 26.0, "ink").upcast(),
        text(&file_line, 13.0, "soft").upcast(),
        meter_.upcast(),
        text(&t(fit_key), 12.0, "muted").upcast(),
        text(&strength, 14.0, "soft").upcast(),
    ];
    let installed: Vec<&LocalModel> = lib.iter().filter(|l| !l.is_embedding() && !l.is_speech() && core::pick_matches(&l.path, p)).collect();
    let chosen = installed.iter().find(|l| l.path == model).or(installed.first()).cloned();
    if let Some(r) = chosen.and_then(|l| trial_for(&l.path)) {
        let s = tf("advisor.testResult", &[("found", &r.found.to_string()), ("total", &r.total.to_string()), ("invented", &r.invented.to_string())]);
        kids.push(text(&s, 12.5, if r.invented == 0 { "green" } else { "amber" }).upcast());
    }

    // The speech model this pick works with (ui.md 11.8): one already found wins.
    let heard = core::speech_models().into_iter().next();
    let speech = core::setting("speech");
    let runs = core::speech_runs();
    let hearing_on = runs && speech != "off" && speech != "model";
    let pair = if hearing_on && heard.is_none() { Some(core::speech_pair(&p.key, if self::usable().0 { core::machine().gpu_memory() } else { 0 })) } else { None };
    if let (Some(h), true) = (&heard, hearing_on) {
        let where_ = in_library(h).map(|m| m.origin).unwrap_or_default();
        let detail = if where_.is_empty() { "on this computer".to_string() } else { format!("found in {}", recordings::origin_name(&where_)) };
        kids.push(recordings::pair_line("\u{2713}", "green", &core::speech_name(h), &detail));
    } else if let Some(pk) = pair {
        let qwen = core::speech_picks().get(1) == Some(pk);
        let detail = format!("{}{}", fmt::bytes(pk.bytes), if qwen { format!(" · {}", pk.languages) } else { String::new() });
        kids.push(recordings::pair_line("+", "amber", pk.name, &detail));
    }
    kids.push(spacer(2));
    let in_use = chosen.is_some_and(|l| l.path == model);
    let button: gtk::Button = match (chosen, &resolved) {
        (Some(_), _) if in_use => match pair {
            Some(pk) => act(&format!("Download {} · {}", pk.name, fmt::bytes(pk.bytes)), false, Some(G::Download), move || {
                let (repo, w) = core::speech_weight(pk);
                fetch(&repo, &w, None, true);
            }),
            None => act(&t("advisor.inUse"), false, None, || {}),
        },
        (Some(l), _) if heard.is_some() && runs => {
            let path = l.path.clone();
            let h = heard.clone().unwrap_or_default();
            act("Use both", balanced, Some(G::CheckMark), move || {
                use_model(&path);
                if core::setting("speech").is_empty() {
                    core::set_setting("speech", &h);
                }
            })
        }
        (Some(l), _) => {
            let path = l.path.clone();
            act(&t("advisor.useIt"), balanced, Some(G::CheckMark), move || use_model(&path))
        }
        (None, Some(Some(r))) if pair.is_some() => {
            let r = r.clone();
            let pk = pair.unwrap();
            act(&format!("Download both · {}", fmt::bytes(r.weight.bytes() + pk.bytes)), balanced, Some(G::Download), move || {
                recordings::fetch_both(&r.repo, &r.weight, pk, balanced)
            })
        }
        (None, Some(Some(r))) => {
            let r = r.clone();
            let title = t(if balanced { "advisor.downloadAndUse" } else { "advisor.download" });
            act(&title, balanced, Some(G::Download), move || {
                fetch(&r.repo, &r.weight, r.projector.clone(), balanced);
            })
        }
        _ => {
            let q = p.search.clone();
            act(&t("advisor.findOnDiscover"), false, None, move || {
                st(|s| s.tab = 2);
                hub_search(&q);
            })
        }
    };
    if v == Verdict::TooLarge || (in_use && pair.is_none()) {
        button.set_sensitive(false);
    }
    button.set_hexpand(true);
    button.set_halign(gtk::Align::Fill);
    kids.push(button.upcast());
    let c = card(&column(10, &kids), 18);
    if balanced {
        add_dyn(&c, "& { border-color: #7A2A24; }");
    }
    c.upcast()
}

fn test_table(lib: &[LocalModel], model: &str) -> gtk::Widget {
    let total = core::trial_total();
    let mut kids: Vec<gtk::Widget> = vec![
        section_title(&t("advisor.table.title"), None).upcast(),
        text(&tf("advisor.table.body", &[("n", &total.to_string())]), 13.0, "muted").upcast(),
    ];
    let mut chat: Vec<(LocalModel, Option<core::TrialResult>)> = lib.iter().filter(|l| !l.is_embedding()).map(|l| (l.clone(), trial_for(&l.path))).collect();
    if chat.is_empty() {
        kids.push(text(&t("advisor.table.empty"), 13.0, "muted").upcast());
        return card(&column(12, &kids), 18).upcast();
    }
    chat.sort_by(|a, b| match (&a.1, &b.1) {
        (Some(x), Some(y)) => y.found.cmp(&x.found).then(x.invented.cmp(&y.invented)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        _ => std::cmp::Ordering::Equal,
    });
    chat.truncate(8);
    let weights = [2.2, 1.0, 1.0, 1.0, 0.8, 1.0];
    let heads: Vec<gtk::Widget> = ["model", "found", "invented", "exact", "time"]
        .iter()
        .map(|k| label(&t(&format!("advisor.table.{k}")), "muted", 11.0).upcast())
        .chain(std::iter::once(empty_widget()))
        .collect();
    kids.push(pane::stars(&weights, 12, &heads).upcast());
    for (l, r) in chat {
        let mut name = core::model_name(&l.path);
        if l.path == model {
            name.push_str(&t("advisor.table.inUseSuffix"));
        }
        let p = l.path.clone();
        let cells: Vec<gtk::Widget> = match r {
            None => vec![
                text(&name, 13.5, "ink").lines(2).upcast(),
                text(&t("advisor.table.notTested"), 13.0, "muted").upcast(),
                empty_widget(),
                empty_widget(),
                empty_widget(),
                job(&t("advisor.table.test"), false, None, move |ctx| run_trial(ctx, p.clone())).upcast(),
            ],
            Some(r) => {
                let share = if r.total > 0 { r.found as f64 / r.total as f64 } else { 0.0 };
                let ftone = if share >= 0.75 { "green" } else if share >= 0.5 { "ink" } else { "amber" };
                let itone = if r.invented == 0 { "green" } else if r.invented <= 2 { "amber" } else { "red" };
                let exact = if r.facts > 0 { (100.0 * r.exact_quotes as f64 / r.facts as f64).round() as i64 } else { 0 };
                let again = icon_button(G::Refresh, &t("advisor.table.testAgain"), move || {
                    let p = p.clone();
                    shell::work(move |ctx| run_trial(ctx, p));
                });
                again.set_halign(gtk::Align::Start);
                vec![
                    text(&name, 13.5, "ink").lines(2).upcast(),
                    text(&tf("advisor.table.foundValue", &[("found", &r.found.to_string()), ("total", &r.total.to_string())]), 13.0, ftone).upcast(),
                    text(&r.invented.to_string(), 13.0, itone).upcast(),
                    text(&tf("advisor.table.exactValue", &[("n", &exact.to_string())]), 13.0, "ink").upcast(),
                    text(&tf("advisor.table.timeValue", &[("n", &format!("{:.0}", r.seconds))]), 13.0, "soft").upcast(),
                    again.upcast(),
                ]
            }
        };
        for c in &cells {
            c.set_margin_top(8);
            c.set_margin_bottom(8);
            c.set_valign(gtk::Align::Center);
        }
        let line = pane::stars(&weights, 12, &cells);
        let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
        kids.push(column(0, &[rule.upcast(), line.upcast()]).upcast());
    }
    card(&column(12, &kids), 18).upcast()
}

/// RunTrial(path) as a Work.
async fn run_trial(ctx: shell::Ctx, path: String) -> core::Res<()> {
    let lm = in_library(&path);
    if lm.as_ref().is_some_and(|l| l.is_embedding()) {
        return Err(t("advisor.trial.error.embedding"));
    }
    let name = core::model_name(&path);
    ctx.report(&tf("advisor.trial.loading", &[("model", &name)]));
    let old = core::projector();
    core::set_projector(None);
    let p1 = path.clone();
    let p2 = path.clone();
    let result = async {
        ctx.bg(move |c, r| core::models_ready(&p1, r, c)).await?;
        ctx.report(&t("advisor.trial.reading"));
        ctx.bg(move |c, _| core::trial_run(&p2, c)).await
    }
    .await;
    core::set_projector(if old.is_empty() { None } else { Some(old) });
    if path != model_setting() {
        core::models_stop();
    }
    let r = result?;
    let exact = if r.facts > 0 { (100.0 * r.exact_quotes as f64 / r.facts as f64).round() as i64 } else { 0 };
    ctx.report(&tf(
        "advisor.trial.result",
        &[
            ("model", &name),
            ("found", &r.found.to_string()),
            ("total", &r.total.to_string()),
            ("invented", &r.invented.to_string()),
            ("exact", &exact.to_string()),
            ("seconds", &format!("{:.0}", r.seconds)),
        ],
    ));
    redraw();
    Ok(())
}

fn search_card(lib: &[LocalModel]) -> gtk::Widget {
    let emb = core::setting("embedding");
    let installed = lib.iter().find(|l| l.path == emb && !emb.is_empty());
    let line = match installed {
        Some(l) => tf("advisor.search.installed", &[("name", &l.title), ("bytes", &fmt::bytes(l.bytes))]),
        None => tf("advisor.search.notInstalled", &[("name", &t("advisor.search.defaultName"))]),
    };
    let h = core::holdings();
    let body = tf("advisor.search.body", &[("embedded", &fmt::n0(h.embedded)), ("passages", &fmt::n0(h.passages))]);
    let see = act(&t("advisor.search.see"), false, None, || {
        st(|s| s.tab = 2);
        hub_search("bge-m3");
    });
    card(&column(10, &[label(&t("advisor.search.title"), "muted", 11.0).upcast(), text(&line, 15.0, "ink").upcast(), text(&body, 13.0, "soft").upcast(), see.upcast()]), 18)
        .upcast()
}

// ---- Library (11.9) --------------------------------------------------------------------

fn library_tab() -> gtk::Widget {
    places::library_tab()
}

fn model_row(l: &LocalModel) -> gtk::Widget {
    let embedding = l.is_embedding();
    let speech = l.is_speech();
    let current = core::setting(if speech { "speech" } else if embedding { "embedding" } else { "model" }) == l.path;
    let title = head(&l.title, 17.0, "ink").lines(2);
    title.set_tooltip_text(Some(&l.path));
    let mut chips: Vec<gtk::Widget> = Vec::new();
    if current {
        chips.push(chip(if speech { "For recordings".to_string() } else { t("library.chip.inUse") }.as_str(), "red", true).upcast());
    }
    if st(|s| s.new_paths.contains(&l.path)) {
        chips.push(chip("New", "green", true).upcast());
    }
    if speech {
        chips.push(chip("Speech · audio.cpp", "amber", false).upcast());
    } else if embedding {
        chips.push(chip("Search by meaning", "blue", false).upcast());
    }
    if let Some(i) = &l.info {
        for s in [if speech { &i.family } else { &i.architecture }, &i.size_label] {
            if !s.is_empty() {
                chips.push(chip(s, "soft", false).upcast());
            }
        }
    }
    if !l.quant.is_empty() {
        chips.push(chip(&l.quant, "soft", false).upcast());
    }
    if !speech {
        chips.extend(crate::pages::updates::library_chip(l));
    }
    if !l.projectors.is_empty() && !embedding {
        chips.push(chip(&t("library.chip.vision"), "blue", false).upcast());
    }
    match &l.info {
        None => chips.push(chip(&t("library.chip.unreadable"), "amber", false).upcast()),
        Some(i) if !i.has_template && !embedding && !speech => chips.push(chip(&t("library.chip.noTemplate"), "amber", false).upcast()),
        _ => {}
    }
    let origin = if l.publisher.is_empty() { l.origin.clone() } else { tf("library.origin", &[("publisher", &l.publisher), ("origin", &l.origin)]) };
    let origin = text(&origin, 12.5, "muted");
    let left = column(6, &[title.upcast(), pane::flow(6, &chips).upcast(), origin.upcast()]);

    let size = head(&fmt::bytes(l.bytes), 16.0, "ink");
    size.set_halign(gtk::Align::End);
    let need = if speech { core::speech_memory(l.bytes) } else { core::needed(Some(l), l.bytes, context(), core::file_bytes(&core::projector_for(&l.path))) };
    let fit = fit_chip(need);
    fit.set_halign(gtk::Align::End);
    let sizes = column(5, &[size.upcast(), fit]);
    sizes.set_size_request(118, -1);
    let path = l.path.clone();
    let t2 = l.title.clone();
    let button: gtk::Button = if speech {
        if current {
            act(&t("library.turnOff"), false, None, || {
                core::set_setting("speech", "off");
                redraw();
            })
        } else {
            let p = path.clone();
            let b = act("Use for recordings", false, None, move || use_for_recordings(&p));
            set_name(&b, &tf("library.use.accessibleName", &[("action", "Use for recordings"), ("title", &l.title)]));
            b
        }
    } else if current && embedding {
        act(&t("library.turnOff"), false, None, || {
            core::set_setting("embedding", "");
            redraw();
        })
    } else if current {
        let b = act(&t("library.selected"), false, None, || {});
        b.set_sensitive(false);
        b
    } else {
        let b = act(&t("library.use"), false, None, move || if embedding { use_embedding(&path, &t2) } else { use_model(&path) });
        set_name(&b, &tf("library.use.accessibleName", &[("action", &t("library.use")), ("title", &l.title)]));
        b
    };
    button.set_size_request(88, -1);
    let lm = l.clone();
    let mb = gtk::MenuButton::new();
    mb.set_icon_name(icon_name(G::More));
    mb.add_css_class("flat");
    mb.set_valign(gtk::Align::Center);
    set_name(&mb, &tf("library.more.accessibleName", &[("title", &l.title)]));
    mb.set_tooltip_text(Some(&tf("library.more.accessibleName", &[("title", &l.title)])));
    mb.set_create_popup_func(move |mb| {
        let (p1, p2) = (lm.path.clone(), lm.path.clone());
        let m3 = lm.clone();
        let mut entries = vec![
            menu_item(&t("library.menu.reveal"), Some(G::FolderOpen), move || shell::show_in_folder(&p1)),
            menu_item(&t("library.menu.copyPath"), Some(G::Copy), move || {
                shell::copy_text(&p2);
                shell::report(&t("library.pathCopied"));
            }),
        ];
        if m3.managed {
            entries.push(menu_item(&t("library.menu.delete"), Some(G::Delete), move || delete(m3.clone())));
        } else {
            entries.push(menu_item(&t("library.menu.forget"), Some(G::Cancel), move || forget(&m3)));
        }
        mb.set_popover(Some(&menu_popover(entries)));
    });
    let right = row(14, &[sizes.upcast(), button.upcast(), mb.upcast()]);
    right.set_valign(gtk::Align::Center);
    let c = card(&split(&left, &right, 16), 16);
    if current { spine(&c, "yarn").upcast() } else { c.upcast() }
}

// ---- Discover (11.10) ------------------------------------------------------------------

/// Searches Hugging Face; a new search cancels the previous one.
fn hub_search(q: &str) {
    let q = q.trim().to_string();
    let cancel = Cancel::new();
    st(|s| {
        if let Some(c) = s.search_cancel.replace(cancel.clone()) {
            c.cancel();
        }
        s.query = q.clone();
        s.searched = true;
        s.searching = true;
    });
    redraw();
    spawn(async move {
        let c2 = cancel.clone();
        let r = shell::background(move || core::hub_search(&q, &c2)).await.unwrap_or_else(|| Err("The search stopped unexpectedly.".into()));
        if cancel.is_cancelled() {
            return;
        }
        st(|s| {
            s.searching = false;
            s.results = Some(r);
        });
        redraw();
    });
}

fn inspect(repo: &str) {
    let repo = repo.to_string();
    st(|s| {
        s.chosen = Some(repo.clone());
        s.files = None;
        s.reading = true;
    });
    redraw();
    spawn(async move {
        let r2 = repo.clone();
        let r = shell::background(move || core::hub_files(&r2, &Cancel::new())).await.unwrap_or_else(|| Err("The operation stopped unexpectedly.".into()));
        if st(|s| s.chosen.as_deref() != Some(repo.as_str())) {
            return;
        }
        st(|s| {
            s.reading = false;
            s.files = Some(r);
        });
        redraw();
    });
}

fn discover_tab() -> gtk::Widget {
    if !st(|s| s.searched) {
        let q = st(|s| s.query.clone());
        glib::idle_add_local_once(move || hub_search(&q));
        st(|s| s.searched = true);
    }
    let (query, searching, results, chosen) = st(|s| (s.query.clone(), s.searching, s.results.clone(), s.chosen.clone()));
    let search = search_box(&t("discover.search.placeholder"), &t("discover.search.accessibleName"), &query, |q| hub_search(&q));
    let mut quick: Vec<gtk::Widget> = vec![label(&t("discover.try"), "muted", 11.0).nowrap().upcast()];
    for i in 0..6 {
        let term = t(&format!("discover.quick.{i}"));
        let t2 = term.clone();
        quick.push(small_button(&term, true, None, move || hub_search(&t2)).upcast());
    }
    let heading = if query.is_empty() {
        t("discover.heading.popular")
    } else {
        let n = results.as_ref().and_then(|r| r.as_ref().ok()).map(|v| v.len()).unwrap_or(0);
        tf("discover.heading.results", &[("n", &n.to_string()), ("term", &query)])
    };
    let ring: gtk::Widget = if searching { spinner(18).upcast() } else { empty_widget() };
    let left = vbox(10);
    left.append(&split(&head(&heading, 17.0, "ink"), &ring, 12));
    match results {
        Some(Err(e)) => {
            let q = query.clone();
            let again = act(&t("discover.tryAgain"), false, None, move || hub_search(&q));
            left.append(&card(&column(8, &[text(&tf("discover.error", &[("error", &e)]), 13.5, "red").upcast(), again.upcast()]), 16));
        }
        Some(Ok(hits)) if hits.is_empty() => left.append(&text(&t("discover.noResults"), 14.0, "muted")),
        Some(Ok(hits)) => {
            let list = vbox(8);
            for h in hits {
                let (owner, name) = h.id.split_once('/').unwrap_or(("", &h.id));
                let mut stats = tf("discover.hit.stats", &[("downloads", &fmt::short(h.downloads)), ("likes", &fmt::short(h.likes))]);
                if !h.updated.is_empty() {
                    stats.push_str(&tf("discover.hit.updated", &[("ago", &fmt::ago(&h.updated))]));
                }
                let content = column(3, &[text(owner, 12.0, "muted").upcast(), head(name, 15.0, "ink").lines(2).upcast(), text(&stats, 12.0, "muted").upcast()]);
                let colors = if chosen.as_deref() == Some(h.id.as_str()) { Some(TileColors { rest: "#2B1B17", hover: "#2B1B17", border: "yarn" }) } else { None };
                let id = h.id.clone();
                list.append(&tile(&content, &h.id, colors, move || inspect(&id)));
            }
            pad(&list, 0, 0, 14, 0);
            let sw = gtk::ScrolledWindow::new();
            sw.set_child(Some(&list));
            sw.set_hscrollbar_policy(gtk::PolicyType::Never);
            sw.set_propagate_natural_height(true);
            sw.set_max_content_height(620);
            left.append(&sw);
        }
        None => {}
    }
    let details = details();
    UI.with(|u| u.borrow_mut().details_key = format!("{}|{}|{}", running_downloads(), st(|s| s.library.as_ref().map(|l| l.len()).unwrap_or(0)), crate::pages::updates::stamp()));
    let ms = pane::main_side(&left, &details, 540, true);
    column(14, &[search.upcast(), pane::flow(6, &quick).upcast(), ms.upcast()]).upcast()
}

fn details() -> gtk::Widget {
    let (chosen, reading, files, with_projector) = st(|s| (s.chosen.clone(), s.reading, s.files.clone(), s.with_projector));
    let col = vbox(10);
    let Some(repo) = chosen else {
        col.append(&empty(G::Download, &t("discover.details.empty.title"), &t("discover.details.empty.body"), &[]));
        return col.upcast();
    };
    let (owner, name) = repo.split_once('/').unwrap_or(("", &repo));
    let url = format!("https://huggingface.co/{repo}");
    let open = icon_button(G::OpenInNewWindow, &t("discover.openOnHub"), move || shell::open_url(&url));
    col.append(&split(&column(2, &[label(owner, "muted", 11.0).upcast(), head(name, 21.0, "ink").upcast()]), &open, 12));
    if reading {
        col.append(&row(10, &[spinner(18).upcast(), text(&t("discover.readingWeights"), 14.0, "soft").upcast()]));
        return col.upcast();
    }
    let files = match files {
        Some(Ok(f)) => f,
        Some(Err(e)) => {
            col.append(&text(&tf("discover.error", &[("error", &e)]), 13.5, "red"));
            return col.upcast();
        }
        None => return col.upcast(),
    };
    if files.weights.is_empty() {
        col.append(&text(&t("discover.noWeights"), 14.0, "muted"));
        return col.upcast();
    }
    let projector = ["F16", "Q8_0", "BF16"]
        .iter()
        .find_map(|q| files.projectors.iter().find(|p| p.quant() == *q))
        .or(files.projectors.first())
        .cloned();
    if let Some(p) = &projector {
        col.append(&checkbox(&tf("discover.projector", &[("bytes", &fmt::bytes(p.bytes()))]), with_projector, |on| st(|s| s.with_projector = on)));
    }
    // Weights llama.cpp can't read are blocked until it is updated (updates.md 4.3).
    let (blocked, notice) = crate::pages::updates::discover_check(&repo, &files.weights[0]);
    if let Some(n) = notice {
        col.append(&n);
    }
    let ctx = context();
    let fits = |w: &Weight| core::judge(core::needed(None, w.bytes(), ctx, 0));
    let best = files
        .weights
        .iter()
        .filter(|w| fits(w) == Verdict::Gpu)
        .max_by_key(|w| w.bytes())
        .or_else(|| files.weights.iter().find(|w| w.quant() == "Q4_K_M"))
        .map(|w| w.name.clone());
    let installed: HashSet<String> = library().iter().map(|l| fmt::file_name(&l.path).to_lowercase()).collect();
    let downloading: HashSet<String> = TRANSFERS.with(|t| t.borrow().iter().filter(|x| x.running.get()).map(|x| x.bundle[0].name.clone()).collect());
    for w in &files.weights {
        let quant = w.quant();
        let title = if quant.is_empty() { fmt::clean_model_name(&w.name) } else { quant.clone() };
        let is_best = best.as_deref() == Some(w.name.as_str());
        let mut top: Vec<gtk::Widget> = vec![head(&title, 16.0, "ink").upcast()];
        if is_best {
            top.push(chip(&t("discover.bestFit"), "green", true).upcast());
        }
        if w.parts.len() > 1 {
            top.push(chip(&tf("discover.parts", &[("n", &w.parts.len().to_string())]), "soft", false).upcast());
        }
        let needed = core::needed(None, w.bytes(), ctx, 0);
        let left = column(5, &[row(8, &top).upcast(), row(8, &[text(&fmt::bytes(w.bytes()), 13.0, "soft").upcast(), fit_chip(needed)]).upcast()]);
        let first = w.parts.first().map(|p| fmt::file_name(&p.name).to_lowercase()).unwrap_or_default();
        let button = if installed.contains(&first) {
            let b = act(&t("discover.onThisPc"), false, Some(G::CheckMark), || {});
            b.set_sensitive(false);
            b
        } else if downloading.contains(&w.name) {
            let b = act(&t("discover.downloading"), false, None, || {});
            b.set_sensitive(false);
            b
        } else {
            let (r, w2, p) = (repo.clone(), w.clone(), projector.clone());
            let b = act(&t("discover.download"), is_best, Some(G::Download), move || {
                let p = if st(|s| s.with_projector) { p.clone() } else { None };
                fetch(&r, &w2, p, false);
            });
            b.set_sensitive(core::judge(needed) != Verdict::TooLarge && !blocked);
            if blocked {
                b.set_tooltip_text(Some("Update llama.cpp first"));
            }
            set_name(&b, &tf("discover.download.accessibleName", &[("quant", &title)]));
            b
        };
        button.set_valign(gtk::Align::Center);
        col.append(&card(&split(&left, &button, 12), 12));
    }
    col.upcast()
}
