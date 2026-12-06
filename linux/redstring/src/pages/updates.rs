//! Updates (spec/updates.md 4-6): the Updates page, its rail tile, the update jobs behind them,
//! and the cards that block a model llama.cpp can't read (Models hero, Library, Discover).

use crate::core::{self, Cancel, Header, Latest, LocalModel, Offer, UpdateVerdict};
use crate::dialogs;
use crate::fmt;
use crate::pane;
use crate::shell::{self, Section, Severity};
use crate::theme::*;
use gtk::glib;
use gtk::prelude::*;
use newsroom::updates as up;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

const KINDS: [&str; 3] = ["app", "llama", "audio"];

/// One download or install, for the app or a runtime. Runs beside other work.
struct Job {
    offer: Offer,
    cancel: Cancel,
    clock: Instant,
    done: Cell<i64>,
    total: Cell<i64>,
    phase: RefCell<String>,
    shown: Cell<Option<Instant>>,
}

#[derive(Default)]
struct St {
    latest: Latest,
    checking: bool,
    jobs: HashMap<String, Rc<Job>>,
    errors: HashMap<String, String>,
    notes_open: HashSet<String>,
    /// Raised whenever a verdict or a runtime changes, so pages that show them redraw.
    stamp: u64,
    judging: HashSet<String>,
    /// Peeked headers of weights on Hugging Face by `repo|weight` (None: the peek failed).
    peeks: HashMap<String, Option<Header>>,
    /// Progress widgets drawn for a kind, updated in place.
    bars: Vec<(String, gtk::ProgressBar, gtk::Label, gtk::Button)>,
    timer: Option<glib::SourceId>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St::default());
}

fn st<R>(f: impl FnOnce(&mut St) -> R) -> R {
    ST.with(|s| f(&mut s.borrow_mut()))
}

fn product(kind: &str) -> &'static str {
    match kind {
        "app" => "Red String News",
        "llama" => "llama.cpp",
        _ => "audio.cpp",
    }
}

fn skipped(kind: &str) -> String {
    core::setting(&format!("updates-skip-{kind}"))
}

/// The offer for a kind when it should be shown: newer, not skipped, with a build for this PC.
fn pending(kind: &str) -> Option<Offer> {
    let o = st(|s| s.latest.of(kind).cloned())?;
    (o.fits() && up::offered(kind, &core::in_use(kind), &o.version, &o.build, &skipped(kind))).then_some(o)
}

fn pending_count() -> usize {
    KINDS.iter().filter(|k| pending(k).is_some()).count()
}

fn running(kind: &str) -> Option<Rc<Job>> {
    st(|s| s.jobs.get(kind).cloned())
}

/// A number that changes whenever a verdict, a runtime or a runtime job changes.
pub fn stamp() -> String {
    st(|s| format!("{}|{}", s.stamp, s.jobs.contains_key("llama")))
}

fn bump() {
    st(|s| s.stamp += 1);
}

// ---- Startup and checks (3.8) -----------------------------------------------------------

/// Reads the last check, then looks again when it is due; again every 6 hours.
pub fn start() {
    let latest = core::updates_load();
    st(|s| s.latest = latest);
    shell::draw_engine_card();
    let due = || core::setting("updates-check") != "off" && up::due(&core::setting("updates-checked"));
    if due() {
        check(true);
    }
    let id = glib::timeout_add_seconds_local(6 * 3600, move || {
        if due() {
            check(true);
        }
        glib::ControlFlow::Continue
    });
    st(|s| s.timer = Some(id));
}

/// Stops the timer and every update job (the app is closing).
pub fn stop_all() {
    st(|s| {
        if let Some(id) = s.timer.take() {
            id.remove();
        }
        for j in s.jobs.values() {
            j.cancel.cancel();
        }
    });
}

/// Cancel all (ui.md 4.5.2): pauses every running update.
pub fn cancel_jobs() {
    st(|s| {
        for j in s.jobs.values() {
            j.cancel.cancel();
        }
    });
}

/// Running updates as the activity drawer lists them (ui.md 4.5).
pub fn activity_entries() -> Vec<crate::activity::Entry> {
    let mut jobs: Vec<(String, Rc<Job>)> = st(|s| s.jobs.iter().map(|(k, j)| (k.clone(), j.clone())).collect());
    jobs.sort_by_key(|(k, _)| KINDS.iter().position(|x| x == k).unwrap_or(9));
    jobs.into_iter()
        .map(|(kind, j)| {
            let phase = j.phase.borrow().clone();
            let (done, total) = (j.done.get(), j.total.get());
            let meta = if !phase.is_empty() {
                phase.clone()
            } else if done >= 0 && total > 0 {
                format!("{} of {}", fmt::bytes(done), fmt::bytes(total))
            } else {
                "Starting".into()
            };
            let c = j.cancel.clone();
            crate::activity::Entry {
                key: format!("up:{kind}"),
                title: format!("Update {}", product(&kind)),
                meta,
                state: newsroom::pieces::Step::Running,
                share: (phase.is_empty() && done >= 0 && total > 0).then(|| (done as f64 / total as f64).clamp(0.0, 1.0)),
                stop: Some(Rc::new(move || c.cancel())),
                parts: vec![],
            }
        })
        .collect()
}

fn check(quiet: bool) {
    if st(|s| std::mem::replace(&mut s.checking, true)) {
        return;
    }
    refresh();
    let before = st(|s| s.latest.clone());
    let pending_before: HashSet<String> = KINDS.iter().filter_map(|k| pending(k)).map(|o| o.version).collect();
    crate::pages::spawn(async move {
        let b = before.clone();
        let r = shell::background(move || core::updates_check(&b, &Cancel::new())).await.unwrap_or_else(|| Err("The check stopped unexpectedly.".into()));
        st(|s| s.checking = false);
        if shell::app().closing.get() {
            return;
        }
        match r {
            Ok(latest) => {
                core::set_setting("updates-checked", &latest.checked);
                let failed = !latest.failed.is_empty();
                st(|s| s.latest = latest);
                newsroom::updates::forget();
                bump();
                let fresh: Vec<Offer> = KINDS.iter().filter_map(|k| pending(k)).filter(|o| !pending_before.contains(&o.version)).collect();
                if !fresh.is_empty() {
                    let body = if fresh.len() > 1 { format!("{} updates are available.", fresh.len()) } else { format!("{} {} is available.", product(&fresh[0].kind), fresh[0].version) };
                    shell::notify("Updates ready", &body, Severity::Informational, Some(("Review".into(), Rc::new(|| {
                        shell::close_toast();
                        shell::go(Section::Updates);
                    }))));
                } else if !quiet && !failed && pending_count() == 0 {
                    shell::report("Everything is up to date.");
                }
                judge_library(true);
            }
            Err(e) if !quiet => shell::fail(&e),
            Err(_) => {}
        }
        refresh();
    });
}

/// Redraws what shows update state: the rail tile and, if open, the Updates page.
fn refresh() {
    let a = shell::app();
    if a.closing.get() {
        return;
    }
    shell::draw_engine_card();
    match a.section.get() {
        Section::Updates | Section::Models => shell::draw(),
        _ => {}
    }
}

// ---- Rail tile (4.1) ----------------------------------------------------------------------

/// The Updates tile above the engine card, when there is something to review or a job runs.
pub fn rail_tile(compact: bool) -> Option<gtk::Widget> {
    let n = pending_count();
    let job = st(|s| s.jobs.values().next().cloned());
    if n == 0 && job.is_none() {
        return None;
    }
    let state = match &job {
        None => format!("{n} TO REVIEW"),
        Some(j) if j.done.get() < 0 || !j.phase.borrow().is_empty() => "INSTALLING".into(),
        Some(j) => format!("DOWNLOADING · {}%", if j.total.get() > 0 { j.done.get() * 100 / j.total.get() } else { 0 }),
    };
    let title = if n == 1 || (job.is_some() && n <= 1) { "Update ready" } else { "Updates ready" };
    let g = glyph(G::Refresh, 16, Some("yarn"));
    let content: gtk::Widget = if compact {
        let o = gtk::Overlay::new();
        o.set_child(Some(&g));
        let badge = dot("red", 7);
        badge.set_halign(gtk::Align::End);
        badge.set_valign(gtk::Align::Start);
        o.add_overlay(&badge);
        o.set_halign(gtk::Align::Center);
        o.upcast()
    } else {
        let col = column(2, &[text(title, 12.5, "ink").lines(1).upcast(), label(&state, "muted", 11.0).lines(1).upcast()]);
        row(10, &[g.upcast(), col.upcast()]).upcast()
    };
    let b = tile(&content, "Updates ready", Some(SELECTED_SOFT), || shell::go(Section::Updates));
    tile_pad(&b, 11, 10, 8, 10);
    b.set_tooltip_text(Some("Updates ready"));
    b.set_margin_bottom(8);
    Some(b.upcast())
}

// ---- Page (4.2) ---------------------------------------------------------------------------

pub fn draw() -> gtk::Widget {
    st(|s| s.bars.clear());
    let checking = st(|s| s.checking);
    let check_b = act(if checking { "Checking…" } else { "Check now" }, false, Some(G::Refresh), || check(false));
    check_b.set_sensitive(!checking);
    let latest = st(|s| s.latest.clone());
    let mut checked = if latest.checked.is_empty() { "Not checked yet".to_string() } else { format!("Checked {}", fmt::ago(&latest.checked)) };
    if !latest.failed.is_empty() {
        checked.push_str(&format!(" · couldn't reach GitHub for {}", latest.failed.iter().map(|k| product(k)).collect::<Vec<_>>().join(" and ")));
    }
    let cards = vbox(14);
    for k in KINDS {
        cards.append(&card_for(k));
    }
    let (auto, _) = toggle(Some("Look for updates automatically"), core::setting("updates-check") != "off", None, "", |on| {
        core::set_setting("updates-check", if on { "" } else { "off" });
    });
    let foot = column(4, &[auto.upcast(), text("The app asks GitHub once a day. It sends nothing about you or your newsroom.", 12.5, "muted").upcast()]);
    shell::set_live(tick);
    let title = page_title("Updates", "Red String News and the engines it runs on. Nothing installs until you say so.", &[check_b.upcast()]);
    sheet(&[title.upcast(), text(&checked, 13.0, "muted").upcast(), cards.upcast(), foot.upcast()]).upcast()
}

fn card_for(kind: &str) -> gtk::Widget {
    let offer = st(|s| s.latest.of(kind).cloned());
    let pend = pending(kind);
    let skip = skipped(kind);
    let job = running(kind);
    let in_use = core::in_use(kind);
    let ready = if kind == "app" { pend.as_ref().and_then(core::downloaded_app) } else { None };
    let was_skipped = offer.as_ref().is_some_and(|o| skip == o.version && up::offered(kind, &in_use, &o.version, &o.build, ""));
    let (word, tone, filled) = if let Some(j) = &job {
        (if j.done.get() < 0 || !j.phase.borrow().is_empty() { "Installing" } else { "Downloading" }, "amber", false)
    } else if ready.is_some() {
        ("Ready to install", "green", true)
    } else if pend.is_some() {
        ("Update available", "red", true)
    } else if was_skipped {
        ("Skipped", "muted", false)
    } else {
        ("Up to date", "green", false)
    };
    let stack = vbox(10);
    stack.append(&split(&head(product(kind), 22.0, "ink"), &chip(word, tone, filled), 12));
    let subtitle = match kind {
        "app" => "The newsroom app",
        "llama" => "Runs the investigation and search models",
        _ => "Turns recordings into text",
    };
    stack.append(&text(subtitle, 13.0, "soft"));
    let mut in_use_line = in_use.clone();
    if kind == "llama" {
        if let Some(o) = offer.as_ref().filter(|o| o.build == in_use) {
            in_use_line.push_str(&format!(" ({})", o.version));
        }
    }
    let facts = vbox(4);
    facts.append(&label(&format!("In use  {in_use_line}"), "soft", 12.0));
    if let Some(o) = pend.clone().or_else(|| job.as_ref().map(|j| j.offer.clone())) {
        let mut line = format!("Available  {}", o.version);
        if kind == "llama" {
            line.push_str(&format!(" · build {}", o.build));
        }
        line.push_str(&format!(" · {} download", fmt::bytes(o.bytes())));
        if !o.published.is_empty() {
            line.push_str(&format!(" · {}", fmt::ago(&o.published)));
        }
        facts.append(&label(&line, "ink", 12.0));
    }
    stack.append(&facts);
    if let Some(e) = st(|s| s.errors.get(kind).cloned()) {
        let k = kind.to_string();
        let again = act("Try again", false, None, move || {
            st(|s| s.errors.remove(&k));
            refresh();
        });
        stack.append(&row(10, &[text(&e, 13.0, "red").lines(3).upcast(), again.upcast()]));
    }
    if job.is_some() {
        stack.append(&job_progress(kind));
    } else if let Some(p) = pend.clone() {
        if !p.notes.is_empty() {
            stack.append(&notes(kind, &p));
        }
        let mut actions: Vec<gtk::Widget> = Vec::new();
        if kind == "app" && up::development() {
            let page = p.page.clone();
            actions.push(act("Open download page", true, Some(G::OpenInNewWindow), move || shell::open_url(&page)).upcast());
        } else if let Some(file) = ready {
            stack.append(&text("Verified against the release's checksum.", 13.0, "green"));
            let o = p.clone();
            actions.push(act("Restart and install", true, Some(G::UpdateRestore), move || install_app(o.clone(), file.clone())).upcast());
        } else {
            let o = p.clone();
            actions.push(act(if kind == "app" { "Download update" } else { "Update" }, true, Some(G::Download), move || run_update(o.clone())).upcast());
        }
        let (k, v) = (kind.to_string(), p.version.clone());
        actions.push(
            act("Skip this version", false, None, move || {
                core::set_setting(&format!("updates-skip-{k}"), &v);
                refresh();
            })
            .upcast(),
        );
        stack.append(&row(8, &actions));
    } else {
        let note = match &offer {
            Some(o) if !o.fits() && up::offered(kind, &in_use, &o.version, &o.build, "") => format!("{} has no build for this computer yet.", o.version),
            _ => "You have the latest version.".into(),
        };
        stack.append(&text(&note, 13.0, "muted"));
        if was_skipped {
            let k = kind.to_string();
            stack.append(&act("Undo", false, None, move || {
                core::set_setting(&format!("updates-skip-{k}"), "");
                refresh();
            }));
        }
    }
    if kind != "app" {
        let previous = core::previous_build(kind);
        if !previous.is_empty() && job.is_none() {
            let (k, p) = (kind.to_string(), previous.clone());
            stack.append(&act(&format!("Go back to {previous}"), false, Some(G::Undo), move || go_back(&k, &p)));
        }
        let pinned = core::pinned_build(kind);
        if in_use != pinned {
            stack.append(&text(&format!("The app was tested with {pinned}."), 12.0, "muted"));
        }
    }
    let c = card(&stack, 22);
    set_name(&c, &format!("{}: {word}", product(kind)));
    c.upcast()
}

/// The release notes as plain text, 8 lines unless opened (4.2).
fn notes(kind: &str, offer: &Offer) -> gtk::Widget {
    let lines: Vec<String> = offer.notes.split('\n').map(|l| l.trim_start().trim_start_matches(['#', '*', '`']).trim_start().to_string()).collect();
    let open = st(|s| s.notes_open.contains(kind));
    let shown: Vec<String> = if open { lines.clone() } else { lines.iter().take(8).cloned().collect() };
    let body = text(&shown.join("\n"), 13.5, "soft");
    body.set_selectable(true);
    let mut links: Vec<gtk::Widget> = Vec::new();
    if lines.len() > 8 {
        let k = kind.to_string();
        links.push(
            act(if open { "Show less" } else { "Show all" }, false, None, move || {
                st(|s| {
                    if !s.notes_open.remove(&k) {
                        s.notes_open.insert(k.clone());
                    }
                });
                refresh();
            })
            .upcast(),
        );
    }
    if !offer.page.is_empty() {
        let page = offer.page.clone();
        links.push(act("Release page", false, Some(G::OpenInNewWindow), move || shell::open_url(&page)).upcast());
    }
    column(6, &[label("What's new", "muted", 11.0).upcast(), body.upcast(), row(14, &links).upcast()]).upcast()
}

fn progress_text(j: &Job) -> String {
    let phase = j.phase.borrow().clone();
    if !phase.is_empty() {
        return phase;
    }
    if j.done.get() < 0 {
        return "Unpacking…".into();
    }
    let seconds = j.clock.elapsed().as_secs_f64();
    let speed = if seconds > 0.0 { j.done.get() as f64 / seconds } else { 0.0 };
    let mut s = format!("{} of {} · {:.1} MB/s", fmt::bytes(j.done.get()), fmt::bytes(j.total.get()), speed / 1_000_000.0);
    if seconds >= 2.0 && speed > 0.0 {
        let left = (j.total.get() - j.done.get()).max(0) as f64 / speed;
        s.push_str(&if left >= 60.0 { format!(" · about {} min", (left / 60.0).ceil()) } else { format!(" · about {} s", left.ceil()) });
    }
    s
}

/// Bar and "x of y · speed · time left" for a running job, updated in place (4.2).
fn job_progress(kind: &str) -> gtk::Widget {
    let bar = gtk::ProgressBar::new();
    bar.add_css_class("edge-track");
    bar.set_size_request(420, 6);
    bar.set_halign(gtk::Align::Start);
    let note = text("", 12.5, "soft");
    let k = kind.to_string();
    let pause = act("Pause", false, None, move || {
        if let Some(j) = running(&k) {
            j.cancel.cancel();
        }
    });
    st(|s| s.bars.push((kind.to_string(), bar.clone(), note.clone(), pause.clone())));
    show_bar(kind, &bar, &note, &pause);
    let c = pane::clamp(&bar, 560, false);
    c.set_halign(gtk::Align::Start);
    column(6, &[c.upcast(), split(&note, &pause, 12).upcast()]).upcast()
}

fn show_bars() {
    let bars = st(|s| {
        s.bars.retain(|(_, b, _, _)| b.root().is_some());
        s.bars.clone()
    });
    for (kind, bar, note, pause) in bars {
        show_bar(&kind, &bar, &note, &pause);
    }
}

fn show_bar(kind: &str, bar: &gtk::ProgressBar, note: &gtk::Label, pause: &gtk::Button) {
    {
        let Some(j) = running(kind) else { return };
        let installing = j.done.get() < 0 || !j.phase.borrow().is_empty();
        if installing {
            bar.pulse();
        } else {
            bar.set_fraction((j.done.get() as f64 / j.total.get().max(1) as f64).clamp(0.0, 1.0));
        }
        note.set_text(&progress_text(&j));
        pause.set_visible(!installing);
    }
}

/// The page's refresher: progress moves without rebuilding the page.
fn tick() {
    show_bars();
}

// ---- Jobs -----------------------------------------------------------------------------------

/// Downloads (and for runtimes, installs) an update beside whatever else runs.
pub fn run_update(offer: Offer) {
    let kind = offer.kind.clone();
    if running(&kind).is_some() {
        return;
    }
    let job = Rc::new(Job {
        total: Cell::new(offer.bytes()),
        offer: offer.clone(),
        cancel: Cancel::new(),
        clock: Instant::now(),
        done: Cell::new(0),
        phase: RefCell::new(String::new()),
        shown: Cell::new(None),
    });
    st(|s| {
        s.jobs.insert(kind.clone(), job.clone());
        s.errors.remove(&kind);
    });
    bump();
    refresh();
    crate::activity::changed();
    let k = kind.clone();
    let progress = move |done: i64, total: i64| {
        let k = k.clone();
        glib::MainContext::default().invoke(move || {
            let Some(j) = running(&k) else { return };
            j.done.set(done);
            j.total.set(total);
            let due = done < 0 || j.shown.get().is_none_or(|t| t.elapsed() > Duration::from_millis(250));
            if due {
                j.shown.set(Some(Instant::now()));
                show_bars();
                shell::draw_engine_card();
            }
        });
    };
    let k2 = kind.clone();
    let phase = move |p: &str| {
        let (k, p) = (k2.clone(), p.to_string());
        glib::MainContext::default().invoke(move || {
            if let Some(j) = running(&k) {
                *j.phase.borrow_mut() = p;
                show_bars();
                shell::draw_engine_card();
            }
        });
    };
    crate::pages::spawn(async move {
        let (o, c) = (offer.clone(), job.cancel.clone());
        let app = kind == "app";
        let r: Result<(), String> = shell::background(move || {
            if app {
                core::download_app(&o, &progress, &c).map(|_| ())
            } else {
                core::install_runtime(&o, &progress, &phase, &c)
            }
        })
        .await
        .unwrap_or_else(|| Err("The operation stopped unexpectedly.".into()));
        st(|s| s.jobs.remove(&kind));
        bump();
        if shell::app().closing.get() {
            return;
        }
        use newsroom::pieces::Step;
        let (outcome, note) = match &r {
            Ok(()) if app => (Step::Done, "Downloaded, ready to install".to_string()),
            Ok(()) => (Step::Done, format!("Now using {}", offer.build)),
            Err(e) if job.cancel.is_cancelled() || e == core::CANCELLED => (Step::Stopped, "Paused. It picks up where it stopped".to_string()),
            Err(e) => (Step::Failed, e.clone()),
        };
        crate::activity::remember(&format!("Update {}", product(&kind)), &note, outcome, vec![]);
        match r {
            Ok(()) if app => {
                if shell::app().section.get() != Section::Updates {
                    let o = offer.clone();
                    shell::notify(
                        "Update ready to install",
                        &format!("Red String News {} is downloaded and verified.", offer.version),
                        Severity::Success,
                        Some(("Restart and install".into(), Rc::new(move || {
                            shell::close_toast();
                            if let Some(file) = core::downloaded_app(&o) {
                                install_app(o.clone(), file);
                            }
                        }))),
                    );
                }
            }
            Ok(()) => switched(&kind, &offer.build),
            Err(e) if job.cancel.is_cancelled() || e == core::CANCELLED => shell::report("Update paused. It picks up where it stopped."),
            Err(e) => {
                st(|s| s.errors.insert(kind.clone(), e));
            }
        }
        refresh();
    });
}

/// The toast after a runtime switch (4.4).
fn switched(kind: &str, build: &str) {
    let previous = core::previous_build(kind);
    let action: Option<shell::ToastAction> = if previous.is_empty() {
        None
    } else {
        let k = kind.to_string();
        Some(("Go back".into(), Rc::new(move || {
            shell::close_toast();
            go_back(&k, &previous);
        })))
    };
    let body = if kind == "llama" { "Models load with it from now on." } else { "Recordings use it from now on." };
    shell::notify(&format!("Now using {} {build}", product(kind)), body, Severity::Success, action);
}

/// Go back to {previous} (5.3).
fn go_back(kind: &str, previous: &str) {
    if kind == "llama" && shell::busy() {
        shell::busy_toast();
        return;
    }
    let (k, p) = (kind.to_string(), previous.to_string());
    crate::pages::spawn(async move {
        let (k2, p2) = (k.clone(), p.clone());
        shell::background(move || core::switch_runtime(&k2, &p2)).await;
        bump();
        if shell::app().closing.get() {
            return;
        }
        let body = if k == "llama" { "Models load with it from now on." } else { "Recordings use it from now on." };
        shell::notify(&format!("Now using {} {p}", product(&k)), body, Severity::Success, None);
        refresh();
    });
}

/// Restart and install (6.2): confirm, start the installer, quit.
fn install_app(offer: Offer, package: String) {
    crate::pages::spawn(async move {
        let running_ = if shell::working() { format!("{} is still running. ", shell::status_text()) } else { String::new() };
        let yes = dialogs::confirm(
            &format!("Install Red String News {}?", offer.version),
            &format!("{running_}The app closes, installs the update and opens again. Anything running now stops; downloads resume later."),
            "Restart and install",
        )
        .await;
        if !yes {
            return;
        }
        let p = package.clone();
        match shell::background(move || core::start_install(&p)).await.unwrap_or_else(|| Err("The installer did not start.".into())) {
            Ok(()) => shell::quit(),
            Err(e) => {
                st(|s| s.errors.insert("app".into(), e));
                refresh();
            }
        }
    });
}

// ---- Models llama.cpp can't read (4.3) ------------------------------------------------------

/// The verdict cached for a header, if Judge has run.
pub fn known(h: &Header) -> Option<UpdateVerdict> {
    up::known(h)
}

fn latest() -> Latest {
    st(|s| s.latest.clone())
}

/// Judges a model in the background, then redraws what shows it.
pub fn start_judge(h: Header) {
    let key = h.to_string();
    if !st(|s| s.judging.insert(key.clone())) {
        return;
    }
    crate::pages::spawn(async move {
        let l = latest();
        let h2 = h.clone();
        let _ = shell::background(move || core::updates_judge(&h2, &l, &Cancel::new())).await;
        st(|s| s.judging.remove(&key));
        // Nothing known means the lookup stopped: no redraw, which would only ask again.
        if shell::app().closing.get() || known(&h).is_none() {
            return;
        }
        bump();
        if shell::app().section.get() == Section::Models {
            shell::draw();
        }
    });
}

/// Judges every chat or embedding model in the library, then redraws the Models page. With
/// `announce`, a model no release could read before that one can now gets a toast (4.4).
pub fn judge_library(announce: bool) {
    let models: Vec<LocalModel> = crate::pages::models::library_models().into_iter().filter(|m| core::header_of(m).is_some()).collect();
    if models.is_empty() {
        return;
    }
    let blocked_before: HashSet<String> = models
        .iter()
        .filter(|m| core::header_of(m).and_then(|h| known(&h)).is_some_and(|v| !v.ready() && v.offer.is_none()))
        .map(|m| m.path.clone())
        .collect();
    let mut headers: Vec<Header> = Vec::new();
    for m in &models {
        if let Some(h) = core::header_of(m) {
            if !headers.contains(&h) {
                headers.push(h);
            }
        }
    }
    crate::pages::spawn(async move {
        let mut changed = false;
        for h in headers {
            if shell::app().closing.get() {
                return;
            }
            let before = known(&h);
            let (l, h2) = (latest(), h.clone());
            let after = shell::background(move || core::updates_judge(&h2, &l, &Cancel::new())).await.and_then(|r| r.ok());
            changed |= before != after;
        }
        if !changed || shell::app().closing.get() {
            return;
        }
        bump();
        if shell::app().section.get() == Section::Models {
            shell::draw();
        }
        if !announce {
            return;
        }
        for m in models.iter().filter(|m| blocked_before.contains(&m.path)) {
            let Some(v) = core::header_of(m).and_then(|h| known(&h)) else { continue };
            if let (false, Some(offer)) = (v.ready(), v.offer.clone()) {
                let version = offer.version.clone();
                shell::notify(
                    &format!("{} can run now", m.title),
                    &format!("llama.cpp {version} can read it."),
                    Severity::Informational,
                    Some(("Update llama.cpp".into(), Rc::new(move || {
                        shell::close_toast();
                        run_update(offer.clone());
                    }))),
                );
                break;
            }
        }
    });
}

/// The card that blocks a model (or weights on Discover), or None when llama.cpp can read it.
pub fn blocked_card(name: &str, verdict: Option<&UpdateVerdict>, weights: bool, retry: impl Fn() + 'static) -> Option<gtk::Widget> {
    let v = verdict.filter(|v| !v.ready())?;
    let need = v.need.clone()?;
    if v.unsupported {
        let title = if weights { "No llama.cpp release can read these weights yet" } else { "No llama.cpp release can read this model yet" };
        let body = format!(
            "{name} uses the {} {}. Support usually arrives within days of a new model; the app will tell you when an update can read it.",
            need.name, need.kind
        );
        let col = column(8, &[head(title, 17.0, "ink").upcast(), text(&body, 13.5, "soft").upcast()]);
        return Some(spine(&col, "red").upcast());
    }
    let mut body = format!("{name} uses the {} {}, which llama.cpp {} can't read.", need.name, need.kind, core::in_use("llama"));
    let job = running("llama");
    let mut actions: Vec<gtk::Widget> = Vec::new();
    match v.offer.clone() {
        Some(offer) => {
            if up::build_number(&offer.version) >= 0 {
                body.push_str(&format!(" The newest llama.cpp build, {}, can. It is newer than the latest stable release.", offer.build));
            } else {
                body.push_str(&format!(" llama.cpp {} ({}) can.", offer.version, offer.build));
            }
            if job.is_none() {
                actions.push(act("Update llama.cpp", true, Some(G::Download), move || run_update(offer.clone())).upcast());
            }
            actions.push(act("See updates", false, None, || shell::go(Section::Updates)).upcast());
        }
        None => {
            body.push_str(" Couldn't reach GitHub to find an update.");
            actions.push(act("Try again", false, Some(G::Refresh), retry).upcast());
        }
    }
    let title = if weights { "These weights need a newer llama.cpp" } else { "This model needs a newer llama.cpp" };
    let col = column(8, &[head(title, 17.0, "ink").upcast(), text(&body, 13.5, "soft").upcast()]);
    if job.is_some() {
        col.append(&job_progress("llama"));
    }
    col.append(&row(8, &actions));
    Some(spine(&col, "amber").upcast())
}

/// The hero's card for the model in use, starting Judge when it has not run (4.3).
pub fn hero_card(m: &LocalModel) -> Option<gtk::Widget> {
    let h = core::header_of(m)?;
    let v = known(&h);
    if v.is_none() {
        start_judge(h.clone());
    }
    blocked_card(&m.title, v.as_ref(), false, move || {
        up::forget();
        start_judge(h.clone());
    })
}

/// The Library chip for a model whose verdict is not Ready (4.3).
pub fn library_chip(m: &LocalModel) -> Option<gtk::Widget> {
    let v = core::header_of(m).and_then(|h| known(&h)).filter(|v| !v.ready())?;
    Some(if v.unsupported { chip("Not supported yet", "red", false).upcast() } else { chip("Needs newer llama.cpp", "amber", false).upcast() })
}

/// Discover: whether the first weight of a repository is blocked, and the widget to show above
/// the weights (the checking line or the blocked card). A failed peek blocks nothing.
pub fn discover_check(repo: &str, weight: &core::Weight) -> (bool, Option<gtk::Widget>) {
    let key = format!("{repo}|{}", weight.name);
    let checking = || -> Option<gtk::Widget> { Some(text("Checking llama.cpp support…", 12.5, "muted").upcast()) };
    match st(|s| s.peeks.get(&key).cloned()) {
        None => {
            start_peek(key, repo.to_string(), weight.clone());
            (false, checking())
        }
        Some(None) => (false, None),
        Some(Some(h)) => match known(&h) {
            Some(v) => {
                let name = repo.rsplit('/').next().unwrap_or(repo).to_string();
                let k2 = key.clone();
                let card = blocked_card(&name, Some(&v), true, move || {
                    up::forget();
                    st(|s| s.peeks.remove(&k2));
                    redraw_models();
                });
                (card.is_some(), card)
            }
            None => {
                start_judge(h);
                (false, checking())
            }
        },
    }
}

fn start_peek(key: String, repo: String, weight: core::Weight) {
    if !st(|s| s.judging.insert(format!("peek|{key}"))) {
        return;
    }
    crate::pages::spawn(async move {
        let l = latest();
        let r = shell::background(move || -> Option<Header> {
            let h = core::peek_weight(&repo, &weight, &Cancel::new()).ok().flatten()?;
            let _ = core::updates_judge(&h, &l, &Cancel::new());
            Some(h)
        })
        .await
        .flatten();
        st(|s| {
            s.judging.remove(&format!("peek|{key}"));
            s.peeks.insert(key, r);
        });
        if shell::app().closing.get() {
            return;
        }
        bump();
        redraw_models();
    });
}

fn redraw_models() {
    if shell::app().section.get() == Section::Models {
        shell::draw();
    }
}

/// The toast for a load that failed because llama.cpp is too old (4.3): `That didn't work`
/// with **Find an update**.
pub fn too_old_action() -> shell::ToastAction {
    (
        "Find an update".into(),
        Rc::new(|| {
            shell::close_toast();
            up::forget();
            shell::go(Section::Models);
            judge_library(false);
        }),
    )
}
