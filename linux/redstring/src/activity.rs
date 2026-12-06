//! The activity bar and the drawer it opens (spec/ui.md 4.5; ActivityTray.cs on Windows): every
//! job that is running, waiting or just finished, each with its own stop, and the pieces of a job
//! (one per source in a wire refresh) with theirs. Also the line of work jobs waiting their turn
//! (4.7).

use crate::shell;
use crate::theme::*;
use futures_channel::oneshot;
use gtk::prelude::*;
use gtk::{gdk, glib, pango};
use newsroom::pieces::{Piece, Step};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// One line in the drawer, gathered from the live jobs on every tick.
#[derive(Clone)]
pub struct Entry {
    pub key: String,
    pub title: String,
    pub meta: String,
    pub state: Step,
    pub share: Option<f64>,
    pub stop: Option<Rc<dyn Fn()>>,
    pub parts: Vec<Piece>,
}

/// A job asked for while another runs; it starts when that one ends.
pub struct Queued {
    id: u64,
    pub title: String,
    turn: RefCell<Option<oneshot::Sender<bool>>>,
}

struct Ui {
    toggle: gtk::Button,
    cancel_all: gtk::Button,
    clear_finished: gtk::Button,
    edge: gtk::Box,
    list: gtk::Box,
    summary: gtk::Label,
    inner: gtk::Box,
    dim: gtk::Revealer,
    drawer: gtk::Revealer,
    layer: gtk::Overlay,
}

#[derive(Default)]
struct St {
    ui: Option<Rc<Ui>>,
    line: Vec<Rc<Queued>>,
    finished: Vec<Entry>,
    open: bool,
    trouble: bool,
    done_at: Option<Instant>,
    shape: String,
    bar_shape: String,
    bar_line: Option<gtk::Label>,
    updaters: HashMap<String, Rc<dyn Fn(&Entry)>>,
    timer: Option<glib::SourceId>,
    ids: u64,
    drawing: bool,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St::default());
}

fn st<R>(f: impl FnOnce(&mut St) -> R) -> R {
    ST.with(|s| f(&mut s.borrow_mut()))
}

fn ui() -> Option<Rc<Ui>> {
    st(|s| s.ui.clone())
}

const WAIT_INK: &str = "#5E5140";
const RUN_INK: &str = "#E8594F";

// ---- building ----------------------------------------------------------------------------------

/// Builds the bar (returned) and lays the dim and the drawer over `body` (the sidebar and
/// workspace row), with `toasts` kept above them. Returns (bar, the layered body).
pub fn build(body: &gtk::Widget, toasts: &gtk::Widget) -> (gtk::Widget, gtk::Widget) {
    // The bar (4.5.1).
    let toggle = gtk::Button::new();
    toggle.set_hexpand(true);
    toggle.set_size_request(-1, 30);
    add_dyn(
        &toggle,
        &format!(
            "& {{ background: transparent; border: none; padding: 4px 8px 4px 8px; }} &:hover, &:active {{ background: {}; border: none; }}",
            css("surface")
        ),
    );
    toggle.connect_clicked(|_| set_open(!st(|s| s.open)));
    let cancel_all = act("Cancel all", false, None, cancel_everything);
    cancel_all.add_css_class("cancel");
    add_dyn(
        &cancel_all,
        &format!("& {{ color: {red}; border-color: #6A2A25; }} &:hover {{ color: {red}; border-color: {red}; }}", red = css("red")),
    );
    cancel_all.set_visible(false);
    let row_ = split(&toggle, &cancel_all, 8);
    add_dyn(&row_, "& { padding: 3px 12px 3px 8px; }");
    let bar = gtk::Overlay::new();
    bar.set_child(Some(&row_));
    let edge = vbox(0);
    edge.set_size_request(-1, 2);
    edge.set_valign(gtk::Align::Start);
    edge.set_can_target(false);
    bar.add_overlay(&edge);
    bar.add_css_class("statusbar");
    add_dyn(&bar, "& { min-height: 35px; }");

    // The drawer (4.5.2).
    let summary = text("", 13.0, "soft").lines(1);
    let clear_finished = act("Clear finished", false, None, || {
        st(|s| s.finished.clear());
        draw(true);
    });
    let head = split(&row(12, &[label("Activity", "muted", 11.0).nowrap().upcast(), summary.clone().upcast()]), &row(8, &[clear_finished.clone().upcast()]), 12);
    add_dyn(&head, &format!("& {{ padding: 12px 16px 10px 20px; border-bottom: 1px solid {}; }}", css("edge")));
    let list = vbox(0);
    add_dyn(&list, "& { padding: 0 20px 12px 20px; }");
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    // A fixed height (4.5.2), not sized to its content: a content-sized scroller can loop.
    scroller.set_vexpand(true);
    scroller.set_child(Some(&list));
    let inner = vbox(0);
    inner.append(&head);
    inner.append(&scroller);
    add_dyn(&inner, &format!("& {{ background-color: {}; border-top: 1px solid {}; }}", css("chrome"), css("edge")));
    set_name(&inner, "Activity");
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|_, key, _, _| {
        if key == gdk::Key::Escape {
            set_open(false);
            if let Some(u) = ui() {
                u.toggle.grab_focus();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    inner.add_controller(keys);

    let speed = if animations_enabled() { 180 } else { 0 };
    let drawer = gtk::Revealer::new();
    drawer.set_transition_type(gtk::RevealerTransitionType::SlideUp);
    drawer.set_transition_duration(speed);
    drawer.set_valign(gtk::Align::End);
    drawer.set_child(Some(&inner));
    drawer.set_can_target(false);
    let shade = vbox(0);
    shade.set_hexpand(true);
    shade.set_vexpand(true);
    add_dyn(&shade, &format!("& {{ background-color: rgba(8,6,4,{:.4}); }}", 140.0 / 255.0));
    let click = gtk::GestureClick::new();
    click.connect_released(|_, _, _, _| set_open(false));
    shade.add_controller(click);
    let dim = gtk::Revealer::new();
    dim.set_transition_type(gtk::RevealerTransitionType::Crossfade);
    dim.set_transition_duration(speed);
    dim.set_child(Some(&shade));
    dim.set_can_target(false);

    let layer = gtk::Overlay::new();
    layer.set_child(Some(body));
    layer.add_overlay(&dim);
    layer.add_overlay(&drawer);
    // Toasts stay above the drawer.
    layer.add_overlay(toasts);
    layer.set_vexpand(true);

    let u = Rc::new(Ui { toggle, cancel_all, clear_finished, edge, list, summary, inner: inner.clone(), dim, drawer, layer: layer.clone() });
    st(|s| s.ui = Some(u));
    draw(true);
    (bar.upcast(), layer.upcast())
}

/// The drawer's height: min(460, 62% of the body height), fixed.
fn size_drawer(u: &Ui) {
    let h = u.layer.height();
    let want = if h > 0 { (460.0f64).min(h as f64 * 0.62) as i32 } else { 300 };
    if u.inner.height_request() != want {
        u.inner.set_size_request(-1, want);
    }
}

fn set_open(open: bool) {
    let Some(u) = ui() else { return };
    if st(|s| s.open) == open {
        return;
    }
    st(|s| {
        s.open = open;
        if open {
            s.trouble = false;
            s.done_at = None;
        }
    });
    if open {
        draw(true);
    }
    u.dim.set_can_target(open);
    u.drawer.set_can_target(open);
    u.dim.set_reveal_child(open);
    u.drawer.set_reveal_child(open);
    draw(true);
}

// ---- what is going on ----------------------------------------------------------------------------

fn gather() -> Vec<Entry> {
    let mut all = shell::work_entries();
    all.extend(crate::pages::models::activity_entries());
    all.extend(crate::pages::updates::activity_entries());
    let line = st(|s| s.line.clone());
    for q in line {
        let q2 = q.clone();
        all.push(Entry {
            key: format!("q:{}", q.id),
            title: if q.title.is_empty() { "Next job".into() } else { q.title.clone() },
            meta: "Starts when the job before it ends".into(),
            state: Step::Waiting,
            share: None,
            stop: Some(Rc::new(move || unqueue(&q2))),
            parts: vec![],
        });
    }
    all.extend(st(|s| s.finished.clone()));
    all
}

/// `just started` under a minute, `{m} min` under an hour, else `{h} h {m} min`.
pub fn since(start: Instant) -> String {
    let m = start.elapsed().as_secs() / 60;
    if m < 1 {
        "just started".into()
    } else if m < 60 {
        format!("{m} min")
    } else {
        format!("{} h {} min", m / 60, m % 60)
    }
}

fn live_now() -> bool {
    gather().iter().any(|e| matches!(e.state, Step::Running | Step::Waiting))
}

/// Redraws the bar, and the drawer when it is open. Rebuilds the drawer only when the shape changed.
pub fn draw(rebuild: bool) {
    let Some(u) = ui() else { return };
    if shell::try_app().is_none_or(|a| a.closing.get()) {
        return;
    }
    // A stop or a piece change can call back in while drawing.
    if st(|s| std::mem::replace(&mut s.drawing, true)) {
        return;
    }
    let all = gather();
    let live = all.iter().any(|e| matches!(e.state, Step::Running | Step::Waiting));
    let failed: usize = all.iter().filter(|e| e.state == Step::Running).map(|e| e.parts.iter().filter(|p| p.state() == Step::Failed).count()).sum();
    let open = st(|s| s.open);
    let ticking = st(|s| s.timer.is_some());
    if (live || open) && !ticking {
        let id = glib::timeout_add_local(Duration::from_millis(400), || {
            draw(false);
            glib::ControlFlow::Continue
        });
        st(|s| s.timer = Some(id));
    } else if !(live || open) && ticking {
        if let Some(id) = st(|s| s.timer.take()) {
            id.remove();
        }
    }
    st(|s| {
        if s.done_at.is_some_and(|t| t.elapsed() > Duration::from_secs(60)) {
            s.done_at = None;
        }
    });
    let (trouble, done) = st(|s| (s.trouble, s.done_at.is_some()));
    let status = shell::status_text();

    u.cancel_all.set_visible(live);
    u.clear_finished.set_visible(st(|s| !s.finished.is_empty()));
    let edge_colour = if trouble || failed > 0 {
        css("amber")
    } else if done && !live {
        css("green")
    } else {
        "transparent".into()
    };
    let edge_class = dyn_class(&format!("& {{ background-color: {edge_colour}; }}"));
    if !u.edge.has_css_class(&edge_class) {
        for c in u.edge.css_classes() {
            u.edge.remove_css_class(c.as_str());
        }
        u.edge.add_css_class(&edge_class);
    }
    bar_content(&u, &all, failed, open, trouble, done, &status);
    set_name(&u.toggle, &format!("{}{status}", if open { "Hide activity: " } else { "Show activity: " }));
    let running = all.iter().filter(|e| e.state == Step::Running).count();
    let waiting = all.iter().filter(|e| e.state == Step::Waiting).count();
    u.summary.set_text(&if running + waiting == 0 {
        "Nothing running".to_string()
    } else {
        [
            if running > 0 { format!("{running} running") } else { String::new() },
            if waiting > 0 { format!("{waiting} waiting") } else { String::new() },
            if failed > 0 { format!("{failed} need a look") } else { String::new() },
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
    });

    if open {
        size_drawer(&u);
        let now = all
            .iter()
            .map(|e| {
                format!(
                    "{}{:?}{}:{}",
                    e.key,
                    e.state,
                    e.stop.is_some(),
                    e.parts.iter().map(|p| format!("{}{}", p.state() as i32, if p.can_retry() { "r" } else { "" })).collect::<String>()
                )
            })
            .collect::<Vec<_>>()
            .join("|");
        if !rebuild && st(|s| s.shape == now) {
            let ups = st(|s| s.updaters.clone());
            for e in &all {
                if let Some(f) = ups.get(&e.key) {
                    f(e);
                }
            }
        } else {
            st(|s| {
                s.shape = now;
                s.updaters.clear();
            });
            clear_box(&u.list);
            if all.is_empty() {
                let empty = text("Nothing is running. Refreshes, downloads, updates and investigations show here while they work.", 13.5, "muted");
                empty.set_margin_top(18);
                empty.set_margin_bottom(18);
                u.list.append(&empty);
            } else {
                for e in &all {
                    u.list.append(&job_row(e));
                }
            }
        }
    }
    st(|s| s.drawing = false);
}

/// The closed bar: a strip per running job, the status line and counts (4.5.1).
fn bar_content(u: &Ui, all: &[Entry], failed: usize, open: bool, trouble: bool, done: bool, status: &str) {
    let running: Vec<&Entry> = all.iter().filter(|e| e.state == Step::Running).collect();
    let waiting = all.iter().filter(|e| e.state == Step::Waiting).count();
    let line_text = if running.is_empty() {
        status.to_string()
    } else {
        format!(
            "{}{}{status}",
            if running.len() > 3 { format!("+{} more · ", running.len() - 3) } else { String::new() },
            if waiting > 0 { format!("+{waiting} waiting · ") } else { String::new() }
        )
    };
    let quiet = running.is_empty() && !done;
    // Rebuild only when what the bar draws changed; the status line updates in place.
    let shape = format!(
        "{open}|{waiting}|{done}|{trouble}|{failed}|{quiet}|{}",
        running.iter().take(3).map(|e| format!("{}:{}:{}", e.title, strip_key(e), e.share.is_some())).collect::<Vec<_>>().join(",")
    );
    if st(|s| s.bar_shape == shape) {
        if let Some(l) = st(|s| s.bar_line.clone()) {
            if l.text() != line_text {
                l.set_text(&line_text);
            }
        }
        return;
    }
    let mut parts: Vec<gtk::Widget> = vec![glyph(if open { G::ChevronDown } else { G::ChevronUp }, 11, Some("soft")).upcast()];
    for e in running.iter().take(3) {
        let name = text(brief(&e.title), 12.0, "soft").lines(1);
        let name = max_w(&name, 160);
        parts.push(row(7, &[name, strip(e)]).upcast());
    }
    if running.is_empty() {
        parts.push(if done {
            glyph(G::CheckMark, 12, Some("green")).upcast()
        } else if waiting > 0 {
            glyph(G::Clock, 12, Some("muted")).upcast()
        } else {
            dot(WAIT_INK, 7).upcast()
        });
    }
    if failed > 0 || trouble {
        parts.push(row(4, &[glyph(G::Warning, 12, Some("amber")).upcast(), text(&if failed > 0 { failed.to_string() } else { String::new() }, 12.0, "amber").nowrap().upcast()]).upcast());
    }
    let line = text(&line_text, 12.5, if quiet { "muted" } else { "soft" }).lines(1);
    line.set_hexpand(true);
    line.set_valign(gtk::Align::Center);
    let left = row(14, &parts);
    let g = hbox(12);
    g.append(&left);
    g.append(&line);
    u.toggle.set_child(Some(&g));
    st(|s| {
        s.bar_shape = shape;
        s.bar_line = Some(line);
    });
}

fn strip_key(e: &Entry) -> String {
    if !e.parts.is_empty() {
        e.parts.iter().map(|p| (p.state() as i32).to_string()).collect()
    } else if let Some(s) = e.share {
        format!("{:.2}", s)
    } else {
        String::new()
    }
}

fn brief(title: &str) -> &str {
    title.strip_prefix("Download ").unwrap_or(title)
}

fn step_colour(s: Step) -> &'static str {
    match s {
        Step::Done => "green",
        Step::Running => RUN_INK,
        Step::Failed => "amber",
        Step::Stopped => "raised",
        Step::Waiting => "edge",
    }
}

/// A small progress strip (110 × 10): one block per piece, or a done/left share, or a spinner.
fn strip(e: &Entry) -> gtk::Widget {
    let mut blocks: Vec<(f64, &'static str)> = Vec::new();
    let states: Vec<Step> = e.parts.iter().map(|p| p.state()).collect();
    if !states.is_empty() && states.len() <= 40 {
        blocks = states.iter().map(|s| (1.0, step_colour(*s))).collect();
    } else if states.len() > 40 {
        for s in [Step::Done, Step::Failed, Step::Running, Step::Stopped, Step::Waiting] {
            let n = states.iter().filter(|x| **x == s).count();
            if n > 0 {
                blocks.push((n as f64, step_colour(s)));
            }
        }
    } else if let Some(share) = e.share {
        if share > 0.0 {
            blocks.push((share, "green"));
        }
        if share < 1.0 {
            blocks.push((1.0 - share, "edge"));
        }
    } else {
        return spinner(12).upcast();
    }
    let colours: Vec<(f64, gdk::RGBA)> = blocks.into_iter().map(|(w, c)| (w, gdk_rgba(c))).collect();
    let da = gtk::DrawingArea::new();
    da.set_content_width(110);
    da.set_content_height(10);
    da.set_valign(gtk::Align::Center);
    da.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let gaps = 2.0 * (colours.len().saturating_sub(1)) as f64;
        let total: f64 = colours.iter().map(|(x, _)| x).sum();
        if total <= 0.0 {
            return;
        }
        let mut x = 0.0;
        for (weight, c) in &colours {
            let bw = (w - gaps).max(0.0) * weight / total;
            rounded(cr, x, 0.0, bw, h, 2.0);
            cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64);
            cr.fill().ok();
            x += bw + 2.0;
        }
    });
    da.upcast()
}

fn step_icon(s: Step, size: i32) -> gtk::Widget {
    let w: gtk::Widget = match s {
        Step::Running => spinner(size).upcast(),
        Step::Done => glyph(G::CheckMark, size - 1, Some("green")).upcast(),
        Step::Failed => glyph(G::Warning, size - 1, Some("amber")).upcast(),
        Step::Stopped => glyph(G::Stop, size - 1, Some("muted")).upcast(),
        Step::Waiting => glyph(G::Clock, size - 1, Some("muted")).upcast(),
    };
    w.set_valign(gtk::Align::Center);
    w.set_halign(gtk::Align::Center);
    w
}

fn step_word(s: Step) -> (&'static str, &'static str) {
    match s {
        Step::Running => ("Running", "red"),
        Step::Waiting => ("Waiting", "muted"),
        Step::Done => ("Done", "green"),
        Step::Failed => ("Needs a look", "amber"),
        Step::Stopped => ("Stopped", "muted"),
    }
}

fn stop_button(what: &str, stop: Rc<dyn Fn()>, size: i32) -> gtk::Button {
    let b = gtk::Button::new();
    b.set_child(Some(&glyph(G::Cancel, size, None)));
    b.set_size_request(30, 28);
    add_dyn(
        &b,
        &format!(
            "& {{ padding: 7px; background: transparent; border-color: transparent; color: {muted}; }} &:hover {{ background: {raised}; border-color: {edge}; color: {ink}; }}",
            muted = css("muted"),
            raised = css("raised"),
            edge = css("edge"),
            ink = css("ink")
        ),
    );
    let name = format!("Stop {what}");
    b.set_tooltip_text(Some(&name));
    set_name(&b, &name);
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| stop());
    b
}

fn job_row(e: &Entry) -> gtk::Widget {
    let faded = matches!(e.state, Step::Done | Step::Stopped);
    let title = text_in(&e.title, Fam::Ui, 14.0, if faded { "muted" } else { "ink" }, 600).lines(1);
    let meta = text(&e.meta, 12.5, "muted").lines(1);
    let bar = progress(e.share.unwrap_or(0.0), 1.0, true, &e.title);
    bar.set_size_request(420, -1);
    add_dyn(&bar, "& > trough > progress { margin: 0; }");
    bar.set_halign(gtk::Align::Start);
    bar.set_margin_top(6);
    bar.set_visible(e.state == Step::Running && e.share.is_some());
    let (word, tone) = step_word(e.state);
    let state_word = label(word, tone, 10.5).nowrap();
    state_word.set_valign(gtk::Align::Center);
    let g = gtk::Grid::new();
    g.set_column_spacing(12);
    let icon_slot = vbox(0);
    icon_slot.set_size_request(20, -1);
    icon_slot.append(&step_icon(e.state, 16));
    icon_slot.set_valign(gtk::Align::Center);
    g.attach(&icon_slot, 0, 0, 1, 1);
    let texts = column(2, &[title.upcast(), meta.clone().upcast(), bar.clone().upcast()]);
    texts.set_hexpand(true);
    g.attach(&texts, 1, 0, 1, 1);
    g.attach(&state_word, 2, 0, 1, 1);
    let stop_slot = vbox(0);
    stop_slot.set_size_request(32, -1);
    stop_slot.set_valign(gtk::Align::Center);
    if let Some(stop) = &e.stop {
        if matches!(e.state, Step::Running | Step::Waiting) {
            stop_slot.append(&stop_button(&e.title, stop.clone(), 11));
        }
    }
    g.attach(&stop_slot, 3, 0, 1, 1);
    let col = column(8, &[g.upcast()]);
    let mut notes: Vec<(Piece, gtk::Label)> = Vec::new();
    let parts: Vec<Piece> = if e.state == Step::Running { e.parts.clone() } else { e.parts.iter().filter(|p| p.state() == Step::Failed).cloned().collect() };
    if !parts.is_empty() {
        let grid = gtk::Grid::new();
        grid.set_column_spacing(28);
        grid.set_column_homogeneous(true);
        grid.set_margin_start(32);
        add_dyn(&grid, &format!("& {{ padding-left: 14px; border-left: 1px solid {}; }}", css("edge")));
        for (i, p) in parts.iter().enumerate() {
            let (cell, note) = piece_row(p);
            grid.attach(&cell, (i % 2) as i32, (i / 2) as i32, 1, 1);
            notes.push((p.clone(), note));
        }
        // An odd count still splits the width in two.
        if parts.len() == 1 {
            grid.attach(&vbox(0), 1, 0, 1, 1);
        }
        col.append(&grid);
    }
    let up: Rc<dyn Fn(&Entry)> = Rc::new(move |now: &Entry| {
        if meta.text() != now.meta {
            meta.set_text(&now.meta);
        }
        bar.set_fraction(now.share.unwrap_or(0.0).clamp(0.0, 1.0));
        for (p, note) in &notes {
            let n = p.note();
            if note.text() != n {
                note.set_text(&n);
            }
        }
    });
    st(|s| s.updaters.insert(e.key.clone(), up));
    let wrap = vbox(0);
    wrap.append(&col);
    add_dyn(&wrap, &format!("& {{ padding: 10px 0 10px 0; border-bottom: 1px solid {}; }}", css("raised")));
    wrap.upcast()
}

fn piece_row(p: &Piece) -> (gtk::Widget, gtk::Label) {
    let state = p.state();
    let faded = matches!(state, Step::Done | Step::Stopped);
    let name = text(&p.name(), 13.0, if faded { "muted" } else { "ink" }).lines(1);
    let note = text(&p.note(), 12.0, "muted").lines(1);
    note.set_hexpand(true);
    note.set_ellipsize(pango::EllipsizeMode::End);
    let g = gtk::Grid::new();
    g.set_column_spacing(10);
    g.set_size_request(-1, 32);
    let icon_slot = vbox(0);
    icon_slot.set_size_request(14, -1);
    icon_slot.append(&step_icon(state, 13));
    icon_slot.set_valign(gtk::Align::Center);
    g.attach(&icon_slot, 0, 0, 1, 1);
    let name_w = max_w(&name, 220);
    name_w.set_valign(gtk::Align::Center);
    g.attach(&name_w, 1, 0, 1, 1);
    note.set_valign(gtk::Align::Center);
    g.attach(&note, 2, 0, 1, 1);
    let acts = hbox(4);
    acts.set_valign(gtk::Align::Center);
    if p.can_retry() {
        let retry = gtk::Button::with_label("Retry");
        add_dyn(&retry, &format!("& {{ background: transparent; border-color: transparent; padding: 2px 6px 2px 6px; color: {red}; }} &:hover {{ background: transparent; border-color: transparent; color: {red}; text-decoration: underline; }}", red = css("red")));
        let name = format!("Retry {}", p.name());
        set_name(&retry, &name);
        let p2 = p.clone();
        retry.connect_clicked(move |_| {
            p2.retry();
            draw(false);
        });
        acts.append(&retry);
    }
    if p.live() {
        let p2 = p.clone();
        acts.append(&stop_button(
            &p.name(),
            Rc::new(move || {
                p2.stop();
                draw(false);
            }),
            10,
        ));
    }
    g.attach(&acts, 3, 0, 1, 1);
    (g.upcast(), note)
}

// ---- starting, queueing and stopping -------------------------------------------------------------

/// Called (from any thread) when a job or piece starts, changes or ends.
pub fn changed() {
    glib::MainContext::default().invoke(|| {
        if shell::try_app().is_some() {
            draw(false);
        }
    });
}

/// Adds a finished job to the drawer (newest first, at most 8).
pub fn remember(title: &str, note: &str, state: Step, parts: Vec<Piece>) {
    let time = newsroom::research::short_time(chrono::Local::now());
    st(|s| {
        s.ids += 1;
        let key = format!("f:{}", s.ids);
        s.finished.insert(0, Entry { key, title: title.to_string(), meta: format!("{note} · {time}"), state, share: None, stop: None, parts });
        s.finished.truncate(8);
        if state == Step::Failed && !s.open {
            s.trouble = true;
        }
    });
    if !live_now() && !st(|s| s.trouble) {
        st(|s| s.done_at = Some(Instant::now()));
    }
    draw(true);
}

/// Puts a job in line; the receiver says whether it is its turn (false: taken out of line).
pub fn enqueue(title: &str) -> (Rc<Queued>, oneshot::Receiver<bool>) {
    let (tx, rx) = oneshot::channel();
    let id = st(|s| {
        s.ids += 1;
        s.ids
    });
    let q = Rc::new(Queued { id, title: title.to_string(), turn: RefCell::new(Some(tx)) });
    st(|s| s.line.push(q.clone()));
    draw(true);
    (q, rx)
}

pub fn line_empty() -> bool {
    st(|s| s.line.is_empty())
}

/// Takes a job out of line once its turn came; false when it was already taken out.
pub fn leave_line(q: &Rc<Queued>) -> bool {
    st(|s| {
        let before = s.line.len();
        s.line.retain(|x| !Rc::ptr_eq(x, q));
        s.line.len() != before
    })
}

/// Tells the first waiting job it is its turn once nothing else holds the engine. It stays in
/// line until it starts, so a job asked for meanwhile still queues behind it.
pub fn next() {
    let Some(a) = shell::try_app() else { return };
    if a.closing.get() || shell::busy() {
        return;
    }
    let first = st(|s| s.line.first().cloned());
    if let Some(q) = first {
        if let Some(tx) = q.turn.borrow_mut().take() {
            let _ = tx.send(true);
        }
    }
}

fn unqueue(q: &Rc<Queued>) {
    if leave_line(q) {
        if let Some(tx) = q.turn.borrow_mut().take() {
            let _ = tx.send(false);
        }
    }
    next();
    draw(true);
}

/// The window is closing: nothing in line runs.
pub fn close_line() {
    let line = st(|s| std::mem::take(&mut s.line));
    for q in line {
        if let Some(tx) = q.turn.borrow_mut().take() {
            let _ = tx.send(false);
        }
    }
    if let Some(id) = st(|s| s.timer.take()) {
        id.remove();
    }
}

/// Cancel all: takes everything out of line, cancels the work job, the test run, every download
/// (in line too) and every running update.
fn cancel_everything() {
    let line = st(|s| s.line.clone());
    for q in &line {
        unqueue(q);
    }
    shell::cancel_work();
    if let Some(c) = shell::app().bench.borrow().as_ref() {
        c.cancel();
    }
    crate::pages::models::cancel_all();
    crate::pages::updates::cancel_jobs();
    draw(true);
}

/// Development aid (`REDSTRING_SNAPSHOT_ACTIVITY=1`): a made-up refresh of five sources run as
/// pieces, one of them failing, a job waiting behind it, and the drawer open. Nothing is fetched.
pub fn debug_demo() {
    shell::work_as("Refresh wire", true, |ctx| async move {
        ctx.bg(|c, r| {
            let items: Vec<String> = ["npr.org", "apnews.com", "reuters.com", "propublica.org", "bbc.co.uk", "theguardian.com"].map(String::from).to_vec();
            newsroom::pieces::each(
                &items,
                |s| s.clone(),
                &c.0,
                |s, token| {
                    r(&format!("Reading {s}"));
                    for _ in 0..12 {
                        token.check()?;
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    if s == "reuters.com" { Err(newsroom::Error::http("Response status code does not indicate success: 403 (Forbidden).")) } else { Ok("4 new".into()) }
                },
                |_, e| e.to_string(),
                newsroom::pieces::any,
            )
            .map_err(|e| e.to_string())
        })
        .await
    });
    shell::work_as("Source history", true, |_| async move { Ok(()) });
    glib::timeout_add_local_once(Duration::from_millis(1500), || set_open(true));
}
