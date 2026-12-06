//! The window and shell (spec/ui.md section 4): title bar, sidebar rail, workspace, activity bar,
//! toasts, the work model, the lock overlay, navigation and redraw, tray hiding, the timer and
//! closing.

use crate::activity;
use crate::core::{self, Cancel, EngineState, Res};
use crate::fmt;
use crate::pane;
use crate::shared::{t, tf};
use crate::theme::*;
use crate::tray;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use newsroom::pieces::{Pieces, Step};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Desk,
    Wire,
    Memory,
    Cases,
    Archive,
    Models,
    Log,
    /// The Updates page (updates.md 4.2): not in the section list.
    Updates,
    /// Know your desk (guide.md 2.6): its own tile after the sections.
    Guide,
}

pub const SECTIONS: [(Section, &str, G); 7] = [
    (Section::Desk, "shell.section.desk", G::PreviewLink),
    (Section::Wire, "shell.section.wire", G::Megaphone),
    (Section::Memory, "shell.section.memory", G::Library),
    (Section::Cases, "shell.section.cases", G::Folder),
    (Section::Archive, "shell.section.archive", G::Package),
    (Section::Models, "shell.section.models", G::Processing),
    (Section::Log, "shell.section.log", G::Diagnostic),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Informational,
    Success,
    Warning,
    Error,
}

pub struct App {
    pub gapp: gtk::Application,
    pub window: gtk::ApplicationWindow,
    pub section: Cell<Section>,
    pub selected: Cell<i64>,
    workspace: gtk::Box,
    rail_list: gtk::Box,
    rail_scroll: gtk::ScrolledWindow,
    engine_slot: gtk::Box,
    pub rail_compact: Cell<bool>,
    status: RefCell<String>,
    toast_slot: gtk::Box,
    toast_timer: RefCell<Option<glib::SourceId>>,
    pub activity: RefCell<Vec<String>>,
    active: RefCell<Option<Cancel>>,
    /// The running work job's title (or its first status text), start and pieces (4.7).
    work_title: RefCell<String>,
    work_start: Cell<Option<Instant>>,
    work_pieces: RefCell<Option<Pieces>>,
    pub bench: RefCell<Option<Cancel>>,
    live: RefCell<Option<Rc<dyn Fn()>>>,
    page_scroller: RefCell<Option<gtk::ScrolledWindow>>,
    pub keep_scroll: Cell<bool>,
    body: gtk::Box,
    lock_layer: gtk::Box,
    pub locked: Cell<bool>,
    dialog_layer: gtk::Overlay,
    pub base: gtk::Box,
    pub closing: Cell<bool>,
    pub hidden: Cell<bool>,
    tray: RefCell<Option<tray::Tray>>,
    refresh_queued: Cell<bool>,
    pub width: Cell<i32>,
    unlock_asked: Cell<bool>,
    timer: RefCell<Option<glib::SourceId>>,
    /// The board alone fills the screen (ui.md 9.2), and what is hidden meanwhile.
    board_full: Cell<bool>,
    title_strip: gtk::WindowHandle,
    side_pane: gtk::ScrolledWindow,
    foot_strip: gtk::Widget,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

pub fn app() -> Rc<App> {
    APP.with(|a| a.borrow().clone().expect("app"))
}

pub fn try_app() -> Option<Rc<App>> {
    APP.with(|a| a.borrow().clone())
}

pub fn set_page_scroller(sw: &gtk::ScrolledWindow) {
    if let Some(a) = try_app() {
        *a.page_scroller.borrow_mut() = Some(sw.clone());
    }
}

/// Scrolls the page body to `y` (development aid for snapshots).
pub fn scroll_page(y: f64) {
    if let Some(sw) = app().page_scroller.borrow().as_ref() {
        sw.vadjustment().set_value(y);
    }
}

pub fn window() -> gtk::ApplicationWindow {
    app().window.clone()
}

// ---- building the shell ----------------------------------------------------------------

pub fn build(gapp: &gtk::Application) {
    let window = gtk::ApplicationWindow::new(gapp);
    window.set_title(Some(&t("app.title")));
    window.set_icon_name(Some("redstringnews"));
    window.add_css_class("rsn-root");

    // 4.1: min(1400, 0.95 × screen), min(920, 0.95 × screen); minimum 760 × 560.
    // Windows sizes the outer frame, which includes its invisible resize borders (about 7.5 px at
    // the left, right and bottom), so the window you see there is 1385 × 912. Use the same visible size.
    let (mut w, mut h) = (1385, 912);
    if let Some(display) = gdk::Display::default() {
        if let Some(m) = display.monitors().item(0).and_downcast::<gdk::Monitor>() {
            let g = m.geometry();
            w = w.min((g.width() as f64 * 0.95) as i32);
            h = h.min((g.height() as f64 * 0.95) as i32);
        }
    }
    window.set_default_size(w, h);

    // Title bar (4.2).
    let handle = gtk::WindowHandle::new();
    let strip = hbox(0);
    strip.add_css_class("titlebar-strip");
    strip.set_size_request(-1, 44);
    let pulse = dot(&hex("yarn"), 10);
    let brand = display(&t("app.title"), 19.0, "ink").nowrap();
    {
        let mut f = Font::new(Fam::Display, 19.0);
        f.weight = 700;
        f.spacing_em = 0.09;
        style(&brand, &f, Some("ink"));
        brand.set_text(&fmt::upper(&t("app.title")));
    }
    brand.set_margin_top(7);
    let brand_row = row(12, &[pulse.clone().upcast(), brand.upcast()]);
    let date = label(&fmt::title_date(), "muted", 11.0).nowrap();
    date.set_valign(gtk::Align::Center);
    // Padding [20, 0, 160, 0] as on Windows: 160 = 22 + three 46-wide caption buttons.
    let lead_pad = hbox(0);
    lead_pad.set_size_request(20, -1);
    strip.append(&lead_pad);
    brand_row.set_hexpand(true);
    strip.append(&brand_row);
    strip.append(&date);
    let trail_pad = hbox(0);
    trail_pad.set_size_request(160 - 3 * 46, -1);
    strip.append(&trail_pad);
    strip.append(&caption_buttons(&window));
    handle.set_child(Some(&strip));
    window.set_titlebar(Some(&handle));
    if animations_enabled() {
        pulse.add_tick_callback(|w, clock| {
            let ms = clock.frame_time() as f64 / 1000.0;
            let phase = (ms % 2400.0) / 1200.0;
            let tri = if phase <= 1.0 { phase } else { 2.0 - phase };
            w.set_opacity(1.0 - 0.65 * tri);
            glib::ControlFlow::Continue
        });
    }

    // Body: rail | workspace (with toasts), then the status bar. The lock covers both.
    let rail = vbox(0);
    rail.add_css_class("rail");
    // Padding [10, 14, 10, 12] inside the rail's background (margins would leave a gap).
    add_dyn(&rail, "& { padding: 14px 10px 12px 10px; }");
    let rail_list = vbox(2);
    let rail_scroll = gtk::ScrolledWindow::new();
    rail_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    rail_scroll.set_vscrollbar_policy(gtk::PolicyType::External);
    rail_scroll.set_vexpand(true);
    rail_scroll.set_child(Some(&rail_list));
    rail.append(&rail_scroll);
    let engine_slot = vbox(0);
    rail.append(&engine_slot);
    rail.set_size_request(212, -1);
    rail.set_hexpand(false);

    let workspace = vbox(0);
    workspace.add_css_class("workspace");
    workspace.set_hexpand(true);
    workspace.set_vexpand(true);
    let ws_overlay = gtk::Overlay::new();
    ws_overlay.set_child(Some(&workspace));
    // Toasts float over the workspace's top-right corner, above the activity drawer (4.5.2).
    let toast_slot = vbox(0);
    toast_slot.set_halign(gtk::Align::End);
    toast_slot.set_valign(gtk::Align::Start);
    toast_slot.set_margin_top(20);
    toast_slot.set_margin_end(20);
    toast_slot.set_margin_start(20);

    ws_overlay.set_hexpand(true);
    let columns = hbox(0);
    // The rail is exactly 212 (66) wide: a scroller that never scrolls keeps its children's
    // natural widths (a long engine line) from widening it.
    let rail_outer = gtk::ScrolledWindow::new();
    rail_outer.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Never);
    rail_outer.set_propagate_natural_width(false);
    rail_outer.set_child(Some(&rail));
    rail_outer.set_hexpand(false);
    columns.append(&rail_outer);
    columns.append(&ws_overlay);
    columns.set_vexpand(true);

    // The activity bar, and the drawer it opens over the sidebar and workspace (4.5).
    let (status_bar, layered) = activity::build(columns.upcast_ref(), toast_slot.upcast_ref());

    let body = vbox(0);
    body.append(&layered);
    body.append(&status_bar);
    body.set_vexpand(true);

    let lock_overlay = gtk::Overlay::new();
    lock_overlay.set_child(Some(&body));
    let lock_layer = vbox(0);
    lock_layer.add_css_class("lock-layer");
    lock_layer.set_visible(false);
    lock_overlay.add_overlay(&lock_layer);

    let base = vbox(0);
    let watched = pane::watch(&lock_overlay, |w| on_width(w));
    watched.set_vexpand(true);
    base.append(&watched);

    let dialog_layer = gtk::Overlay::new();
    dialog_layer.set_child(Some(&base));
    window.set_child(Some(&dialog_layer));
    // Minimum size 760 × 560 (the title bar is 44 of it).
    base.set_size_request(760, 560 - 44);

    let app = Rc::new(App {
        gapp: gapp.clone(),
        window: window.clone(),
        section: Cell::new(Section::Desk),
        selected: Cell::new(0),
        workspace,
        rail_list,
        rail_scroll,
        engine_slot,
        rail_compact: Cell::new(false),
        status: RefCell::new(t("shell.status.ready")),
        toast_slot,
        toast_timer: RefCell::new(None),
        activity: RefCell::new(Vec::new()),
        active: RefCell::new(None),
        work_title: RefCell::new(String::new()),
        work_start: Cell::new(None),
        work_pieces: RefCell::new(None),
        bench: RefCell::new(None),
        live: RefCell::new(None),
        page_scroller: RefCell::new(None),
        keep_scroll: Cell::new(false),
        body,
        lock_layer,
        locked: Cell::new(false),
        dialog_layer,
        base,
        closing: Cell::new(false),
        hidden: Cell::new(false),
        tray: RefCell::new(None),
        refresh_queued: Cell::new(false),
        width: Cell::new(w),
        unlock_asked: Cell::new(false),
        timer: RefCell::new(None),
        board_full: Cell::new(false),
        title_strip: handle,
        side_pane: rail_outer,
        foot_strip: status_bar,
    });
    APP.with(|a| *a.borrow_mut() = Some(app.clone()));
    activity::draw(true);

    build_lock();
    window_events();
}

pub fn dialog_layer() -> gtk::Overlay {
    app().dialog_layer.clone()
}

fn on_width(w: i32) {
    let a = app();
    a.width.set(w);
    let compact = w < 1020;
    if compact != a.rail_compact.get() {
        a.rail_compact.set(compact);
        draw_rail();
    }
}

// ---- rail (4.3) ------------------------------------------------------------------------

fn badge(s: Section) -> i64 {
    match s {
        Section::Cases => core::cases().iter().filter(|c| c.status == "Review").count() as i64,
        Section::Archive => core::cases().iter().filter(|c| c.status == "Published").count() as i64,
        Section::Models => crate::pages::models::running_downloads() as i64,
        _ => 0,
    }
}

pub fn draw_rail() {
    let a = app();
    let had_focus = a.rail_list.focus_child().is_some();
    let compact = a.rail_compact.get();
    let rail_widget = a.rail_scroll.parent().unwrap();
    rail_widget.set_size_request(if compact { 66 } else { 212 }, -1);
    if let Some(outer) = rail_widget.ancestor(gtk::ScrolledWindow::static_type()) {
        outer.set_size_request(if compact { 66 } else { 212 }, -1);
    }
    clear_box(&a.rail_list);
    let mut chosen_button = None;
    for (s, key, g) in SECTIONS {
        let name = t(key);
        let on = a.section.get() == s;
        let gl = glyph(g, 17, Some(if on { "red" } else { "muted" }));
        let label_ = if on {
            text_in(&name, Fam::Ui, 14.0, "ink", 600).lines(1)
        } else {
            text(&name, 14.0, "soft").lines(1)
        };
        let n = badge(s);
        let content: gtk::Widget = if compact {
            let r = row(12, &[gl.upcast()]);
            r.set_halign(gtk::Align::Center);
            r.upcast()
        } else {
            let left = row(12, &[gl.upcast(), label_.upcast()]);
            let b: gtk::Widget = if n > 0 {
                if on { chip(&n.to_string(), "red", true).upcast() } else { chip(&n.to_string(), "muted", false).upcast() }
            } else {
                empty_widget()
            };
            split(&left, &b, 4).upcast()
        };
        let colors = if on { SELECTED_SOFT } else { RAIL_OFF };
        let b = tile(&content, &name, Some(colors), move || go(s));
        tile_pad(&b, 12, 9, 10, 9);
        if compact {
            b.set_tooltip_text(Some(&name));
        }
        if on {
            chosen_button = Some(b.clone());
        }
        a.rail_list.append(&b);
    }
    let guide = crate::pages::guide::rail_tile(compact);
    if a.section.get() == Section::Guide {
        chosen_button = Some(guide.clone());
    }
    a.rail_list.append(&guide);
    draw_engine_card();
    if had_focus {
        if let Some(b) = chosen_button {
            b.grab_focus();
        }
    }
}

/// The engine card at the bottom of the rail.
pub fn draw_engine_card() {
    let a = app();
    clear_box(&a.engine_slot);
    if let Some(t) = crate::pages::updates::rail_tile(a.rail_compact.get()) {
        a.engine_slot.append(&t);
    }
    let model = core::setting("model");
    let exists = !model.is_empty() && std::path::Path::new(&model).exists();
    let st = core::engine_state();
    let (dot_color, word) = if st == EngineState::Ready {
        ("green", t("shell.engine.state.loaded"))
    } else if st == EngineState::Loading {
        ("amber", t("shell.engine.state.loading"))
    } else if !exists {
        ("red", t("shell.engine.state.noModel"))
    } else {
        ("muted", t("shell.engine.state.standby"))
    };
    let title = if exists { core::model_name(&model) } else { t("shell.engine.chooseModel") };
    let backend = t(&format!("backend.{}", core::backend().to_lowercase()));
    let state_line = tf("shell.engine.stateLine", &[("state", &word), ("backend", &backend)]);
    let d = dot(dot_color, 8);
    let content: gtk::Widget = if a.rail_compact.get() {
        let r = row(10, &[d.upcast()]);
        r.set_halign(gtk::Align::Center);
        r.upcast()
    } else {
        let tl = text(&title, 12.5, "ink").lines(1);
        let sl = label(&state_line, "muted", 11.0).lines(1);
        let col = column(2, &[max_w(&tl, 144), max_w(&sl, 144)]);
        row(10, &[d.upcast(), col.upcast()]).upcast()
    };
    let b = tile(&content, &tf("shell.engine.accessibleName", &[("title", &title), ("state", &word)]), None, || go(Section::Models));
    tile_pad(&b, 11, 10, 8, 10);
    b.set_tooltip_text(Some(&title));
    a.engine_slot.append(&b);
}

// ---- navigation and redraw (4.10) ------------------------------------------------------

/// Whether the board alone fills the screen (ui.md 9.2).
pub fn board_full() -> bool {
    app().board_full.get()
}

/// Full screen for the board (ui.md 9.2): the window takes the whole screen and shows only the
/// board; everything comes back as it was on leaving (GTK keeps a maximized window maximized).
pub fn set_board_full(on: bool, redraw: bool) {
    let a = app();
    if on == a.board_full.get() {
        return;
    }
    a.board_full.set(on);
    if on {
        crate::pages::guide::did("fullscreen");
    }
    a.title_strip.set_visible(!on);
    a.side_pane.set_visible(!on);
    a.foot_strip.set_visible(!on);
    if on {
        a.window.fullscreen();
    } else {
        a.window.unfullscreen();
    }
    if redraw {
        draw();
    }
}

pub fn go(s: Section) {
    let a = app();
    a.section.set(s);
    if s == Section::Archive {
        a.selected.set(0);
    }
    a.keep_scroll.set(false);
    draw();
}

pub fn open_case(id: i64) {
    let a = app();
    let published = core::case(id).map(|c| c.status == "Published").unwrap_or(false);
    a.section.set(if published { Section::Archive } else { Section::Cases });
    a.selected.set(id);
    a.keep_scroll.set(false);
    draw();
}

/// Rebuilds the rail and the current page, keeping the page's scroll offset.
pub fn draw() {
    let a = app();
    if a.closing.get() {
        return;
    }
    // Another page or case tab leaves full screen first (ui.md 9.2).
    if a.board_full.get() && !(a.section.get() == Section::Cases && crate::pages::cases::tab() == 0) {
        set_board_full(false, false);
    }
    let keep = a.keep_scroll.replace(true);
    let offset = if keep { a.page_scroller.borrow().as_ref().map(|s| s.vadjustment().value()).unwrap_or(0.0) } else { 0.0 };
    *a.page_scroller.borrow_mut() = None;
    *a.live.borrow_mut() = None;
    draw_rail();
    clear_box(&a.workspace);
    let page = crate::pages::draw(a.section.get());
    page.set_vexpand(true);
    page.set_hexpand(true);
    a.workspace.append(&page);
    if offset > 0.0 {
        if let Some(sw) = a.page_scroller.borrow().clone() {
            restore_scroll(&sw, offset);
        }
    }
}

fn restore_scroll(sw: &gtk::ScrolledWindow, offset: f64) {
    let adj = sw.vadjustment();
    let done = Rc::new(Cell::new(false));
    let id: Rc<RefCell<Option<glib::SignalHandlerId>>> = Rc::new(RefCell::new(None));
    let apply = {
        let done = done.clone();
        move |adj: &gtk::Adjustment| {
            if done.get() {
                return;
            }
            let max = adj.upper() - adj.page_size();
            if max >= offset - 0.5 {
                adj.set_value(offset);
                done.set(true);
            }
        }
    };
    apply(&adj);
    if !done.get() {
        let id2 = id.clone();
        let h = adj.connect_changed(move |adj| apply(adj));
        *id.borrow_mut() = Some(h);
        let adj2 = adj.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            if let Some(h) = id2.borrow_mut().take() {
                adj2.disconnect(h);
            }
        });
    }
}

/// Registers the refresher for the page's moving parts.
pub fn set_live(f: impl Fn() + 'static) {
    *app().live.borrow_mut() = Some(Rc::new(f));
}

pub fn live() {
    let a = app();
    if a.closing.get() {
        return;
    }
    let f = a.live.borrow().clone();
    if let Some(f) = f {
        f();
    }
}

/// Engine changes from any thread, coalesced: at most one pending refresh, 80 ms later.
pub fn queue_refresh() {
    glib::MainContext::default().invoke(|| {
        let Some(a) = try_app() else { return };
        if a.refresh_queued.replace(true) {
            return;
        }
        glib::timeout_add_local_once(std::time::Duration::from_millis(80), || {
            let a = app();
            a.refresh_queued.set(false);
            if a.closing.get() {
                return;
            }
            draw_engine_card();
            live();
        });
    });
}

// ---- toasts (4.6) ----------------------------------------------------------------------

pub type ToastAction = (String, Rc<dyn Fn()>);

pub fn notify(title: &str, message: &str, severity: Severity, action: Option<ToastAction>) {
    let a = app();
    if a.closing.get() {
        return;
    }
    close_toast();
    let sev_class = match severity {
        Severity::Informational => "informational",
        Severity::Success => "success",
        Severity::Warning => "warning",
        Severity::Error => "error",
    };
    let card_ = vbox(0);
    card_.add_css_class("toast");
    card_.add_css_class(sev_class);
    let icon_g = match severity {
        Severity::Informational => G::Info,
        Severity::Success => G::CheckMark,
        Severity::Warning => G::Warning,
        Severity::Error => G::Cancel,
    };
    let ic = glyph(icon_g, 10, Some("#000000"));
    let circle = vbox(0);
    circle.add_css_class("toast-icon");
    circle.set_size_request(16, 16);
    ic.set_halign(gtk::Align::Center);
    ic.set_valign(gtk::Align::Center);
    ic.set_vexpand(true);
    circle.append(&ic);
    circle.set_valign(gtk::Align::Start);
    circle.set_margin_top(2);
    let tl = text_in(title, Fam::Ui, 14.0, "ink", 600);
    let ml = text(message, 14.0, "ink");
    let texts = column(4, &[tl.upcast(), ml.upcast()]);
    if let Some((label_, f)) = action.clone() {
        let ab = act(&label_, false, None, move || f());
        texts.append(&ab);
    }
    texts.set_hexpand(true);
    let close = gtk::Button::new();
    close.set_child(Some(&glyph(G::Cancel, 12, None)));
    close.add_css_class("toast-close");
    close.set_valign(gtk::Align::Start);
    set_name(&close, &t("common.close"));
    close.connect_clicked(|_| close_toast());
    let r = hbox(12);
    r.append(&circle);
    r.append(&texts);
    r.append(&close);
    pad(&r, 15, 12, 8, 12);
    card_.append(&r);
    let clamp = pane::clamp(&card_, 480, false);
    clamp.set_halign(gtk::Align::End);
    a.toast_slot.append(&clamp);
    if severity != Severity::Error && action.is_none() {
        let id = glib::timeout_add_local_once(std::time::Duration::from_secs(7), || {
            app().toast_timer.borrow_mut().take();
            close_toast();
        });
        *a.toast_timer.borrow_mut() = Some(id);
    }
    if a.hidden.get() {
        system_notification(title, message, severity);
    }
}

pub fn close_toast() {
    let a = app();
    if let Some(id) = a.toast_timer.borrow_mut().take() {
        id.remove();
    }
    clear_box(&a.toast_slot);
}

pub fn toast(title: &str, message: &str) {
    notify(title, message, Severity::Success, None)
}

/// A system notification (shown while the window is hidden in the tray).
pub fn system_notification(title: &str, message: &str, severity: Severity) {
    let a = app();
    let n = gio::Notification::new(&cut(title, 63));
    n.set_body(Some(&cut(message, 255)));
    let icon = match severity {
        Severity::Informational => "dialog-information",
        Severity::Warning => "dialog-warning",
        Severity::Error => "dialog-error",
        Severity::Success => "redstringnews",
    };
    n.set_icon(&gio::ThemedIcon::new(icon));
    n.set_default_action("app.show-window");
    a.gapp.send_notification(None, &n);
}

/// Cut to max−1 characters + `…` when longer than max.
pub fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max - 1).collect::<String>()) }
}

// ---- work model (4.7) ------------------------------------------------------------------

/// The handle a running Work gets: report progress, check cancellation, run blocking parts.
#[derive(Clone)]
pub struct Ctx {
    pub cancel: Cancel,
    /// The job's pieces (ui.md 4.5.3), current on the thread that runs each blocking part.
    pub pieces: Pieces,
}

impl Ctx {
    pub fn report(&self, s: &str) {
        report(s)
    }

    /// A thread-safe reporter for background parts.
    pub fn reporter(&self) -> Arc<dyn Fn(&str) + Send + Sync> {
        Arc::new(|s: &str| {
            let s = s.to_string();
            glib::MainContext::default().invoke(move || report(&s));
        })
    }

    /// Runs `f` off the UI thread and returns its result. The job's pieces are current there.
    pub async fn bg<T: Send + 'static>(&self, f: impl FnOnce(&Cancel, core::Report) -> Res<T> + Send + 'static) -> Res<T> {
        let cancel = self.cancel.clone();
        let rep = self.reporter();
        let pieces = self.pieces.clone();
        let h = gio::spawn_blocking(move || {
            let r = rep.clone();
            let report = move |s: &str| r(s);
            Pieces::set_current(Some(pieces));
            let out = f(&cancel, &report);
            Pieces::set_current(None);
            out
        });
        match h.await {
            Ok(r) => r,
            Err(_) => Err("The operation stopped unexpectedly.".into()),
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

/// Runs a blocking function off the UI thread (not as a Work).
pub async fn background<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    gio::spawn_blocking(f).await.ok()
}

/// True while a Work runs (not a bench run).
pub fn working() -> bool {
    app().active.borrow().is_some()
}

/// True while a Work or a Try it test run holds the engine.
pub fn busy() -> bool {
    let a = app();
    a.active.borrow().is_some() || a.bench.borrow().is_some()
}

pub fn busy_toast() {
    notify(&t("shell.work.busy.title"), &t("shell.work.busy.body"), Severity::Informational, None);
}

/// Work(run) with no title: it takes the first reported text as its title.
pub fn work<F, Fut>(run: F)
where
    F: FnOnce(Ctx) -> Fut + 'static,
    Fut: Future<Output = Res<()>> + 'static,
{
    work_as("", true, run)
}

/// Work(run, title, wait) (4.7): one long operation at a time. Asked for while another runs (or
/// jobs wait), it joins the end of the line in the activity drawer and starts when it reaches the
/// front and nothing holds the engine; without `wait` (jobs that open a dialog) it is refused.
pub fn work_as<F, Fut>(title: &str, wait: bool, run: F)
where
    F: FnOnce(Ctx) -> Fut + 'static,
    Fut: Future<Output = Res<()>> + 'static,
{
    if busy() || !activity::line_empty() {
        if !wait {
            busy_toast();
            return;
        }
        let (turn, go) = activity::enqueue(title);
        let title = title.to_string();
        glib::MainContext::default().spawn_local(async move {
            let go = go.await.unwrap_or(false);
            // Taken out of line after its turn came: it never runs, and the next one goes.
            if !go || app().closing.get() || !activity::leave_line(&turn) {
                activity::next();
                return;
            }
            start_work(&title, run);
        });
        return;
    }
    start_work(title, run);
}

fn start_work<F, Fut>(title: &str, run: F)
where
    F: FnOnce(Ctx) -> Fut + 'static,
    Fut: Future<Output = Res<()>> + 'static,
{
    let a = app();
    a.activity.borrow_mut().clear();
    let cancel = Cancel::new();
    *a.active.borrow_mut() = Some(cancel.clone());
    *a.work_title.borrow_mut() = title.to_string();
    a.work_start.set(Some(Instant::now()));
    let pieces = Pieces::new();
    let watch = pieces.on_changed(activity::changed);
    *a.work_pieces.borrow_mut() = Some(pieces.clone());
    activity::draw(true);
    let ctx = Ctx { cancel: cancel.clone(), pieces: pieces.clone() };
    glib::MainContext::default().spawn_local(async move {
        let r = run(ctx).await;
        let a = app();
        let mut outcome = Step::Done;
        match r {
            Ok(()) => {}
            Err(e) if cancel.is_cancelled() || e == core::CANCELLED => {
                report(&t("shell.work.stopped"));
                outcome = Step::Stopped;
            }
            Err(e) => {
                fail(&e);
                outcome = Step::Failed;
            }
        }
        pieces.close();
        pieces.off_changed(watch);
        *a.work_pieces.borrow_mut() = None;
        *a.active.borrow_mut() = None;
        if a.closing.get() {
            core::close();
            return;
        }
        let status = status_text();
        if a.hidden.get() {
            system_notification(&t("shell.work.finishedBalloon.title"), &status, Severity::Success);
            tray_tooltip(&t("tray.tooltip"));
        }
        let parts = pieces.all();
        let failed = parts.iter().filter(|p| p.state() == Step::Failed).count();
        if outcome == Step::Done && failed > 0 {
            outcome = Step::Failed;
        }
        let title = a.work_title.borrow().clone();
        let note = if failed > 0 && outcome != Step::Stopped { format!("{status} · {failed} of {} need a look", parts.len()) } else { status };
        activity::remember(if title.is_empty() { "Job" } else { &title }, &note, outcome, parts);
        live();
        activity::next();
    });
}

/// The work job as the activity drawer lists it (4.5), if one runs.
pub fn work_entries() -> Vec<activity::Entry> {
    let a = app();
    let mut all = Vec::new();
    if a.active.borrow().is_some() {
        let parts = a.work_pieces.borrow().as_ref().map(|p| p.all()).unwrap_or_default();
        let share = (!parts.is_empty()).then(|| parts.iter().filter(|p| !p.live()).count() as f64 / parts.len() as f64);
        let title = a.work_title.borrow().clone();
        let since = a.work_start.get().map(activity::since).unwrap_or_else(|| "just started".into());
        all.push(activity::Entry {
            key: "work".into(),
            title: if title.is_empty() { "Working".into() } else { title },
            meta: format!("{} · {since}", status_text()),
            state: Step::Running,
            share,
            stop: Some(Rc::new(cancel_work)),
            parts,
        });
    }
    if a.bench.borrow().is_some() {
        all.push(activity::Entry {
            key: "bench".into(),
            title: "Test run".into(),
            meta: "Writing a reply with the model in use".into(),
            state: Step::Running,
            share: None,
            stop: Some(Rc::new(|| {
                if let Some(c) = app().bench.borrow().as_ref() {
                    c.cancel();
                }
            })),
            parts: vec![],
        });
    }
    all
}

/// A Job: an Act whose action runs through Work under its title; asked for while another runs,
/// it waits its turn.
pub fn job<F, Fut>(title: &str, primary: bool, icon: Option<G>, run: F) -> gtk::Button
where
    F: Fn(Ctx) -> Fut + 'static,
    Fut: Future<Output = Res<()>> + 'static,
{
    job_as(title, primary, icon, true, run)
}

/// A Job with `wait`: false for jobs that open a dialog (New investigation), refused while
/// something runs.
pub fn job_as<F, Fut>(title: &str, primary: bool, icon: Option<G>, wait: bool, run: F) -> gtk::Button
where
    F: Fn(Ctx) -> Fut + 'static,
    Fut: Future<Output = Res<()>> + 'static,
{
    let run = Rc::new(run);
    let name = title.to_string();
    act(title, primary, icon, move || {
        let run = run.clone();
        work_as(&name, wait, move |c| run(c));
    })
}

pub fn cancel_work() {
    if let Some(c) = app().active.borrow().as_ref() {
        c.cancel();
    }
    crate::dialogs::close_for_cancel();
}

pub fn report(s: &str) {
    let a = app();
    if a.closing.get() {
        return;
    }
    *a.status.borrow_mut() = s.to_string();
    if a.active.borrow().is_some() || a.bench.borrow().is_some() {
        tray_tooltip(&tf("tray.tooltipRunning", &[("status", s)]));
    }
    // A job with no title takes the first reported text as its title (4.7).
    if a.active.borrow().is_some() && a.work_title.borrow().is_empty() {
        *a.work_title.borrow_mut() = s.trim_end_matches(['.', '…']).to_string();
    }
    {
        let mut act_ = a.activity.borrow_mut();
        act_.push(s.to_string());
        let n = act_.len();
        if n > 200 {
            act_.drain(0..n - 200);
        }
    }
    live();
    activity::draw(false);
}

pub fn status_text() -> String {
    app().status.borrow().clone()
}

/// Fail(error): status = the message, toast "That didn't work" (stays until closed).
pub fn fail(e: &str) {
    let a = app();
    if a.closing.get() {
        return;
    }
    *a.status.borrow_mut() = e.to_string();
    activity::draw(false);
    // Needing a model is a step, not an error (guide.md 2.4).
    if e == "Choose a model on the Models page first." || e == t("common.chooseModelFirst") {
        notify(
            "Choose a model first",
            "Investigations, connections and the sceptic run on a model on this computer. Models lists the ones that fit it.",
            Severity::Informational,
            Some((
                "Open Models".into(),
                Rc::new(|| {
                    close_toast();
                    go(Section::Models);
                }),
            )),
        );
        return;
    }
    // A model llama.cpp is too old for gets the way to an update (updates.md 4.3).
    let action = newsroom::updates::too_old_need(e).map(|_| crate::pages::updates::too_old_action());
    notify(&t("shell.work.failed.title"), e, Severity::Error, action);
}

/// Try(action): runs an immediate action and routes errors to Fail.
pub fn try_(f: impl FnOnce() -> Res<()>) {
    if let Err(e) = f() {
        fail(&e);
    }
}

/// Open(url) in the default handler.
pub fn open_url(url: &str) {
    let l = gtk::UriLauncher::new(url);
    l.launch(Some(&window()), gio::Cancellable::NONE, |r| {
        if let Err(e) = r {
            fail(&e.to_string());
        }
    });
}

pub fn open_file(path: &str) {
    // The newsroom's files may be encrypted: other apps get a private decrypted copy.
    let path = match core::readable_copy(path) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let f = gio::File::for_path(path);
    let l = gtk::FileLauncher::new(Some(&f));
    l.launch(Some(&window()), gio::Cancellable::NONE, |r| {
        if let Err(e) = r {
            fail(&e.to_string());
        }
    });
}

/// A picture of one of the newsroom's files (pictures in `media/`), read through the core so
/// encrypted files show too. Empty when the file cannot be read.
pub fn media_picture(path: &str) -> gtk::Picture {
    let pic = gtk::Picture::new();
    if let Ok(bytes) = core::media_bytes(path) {
        if let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) {
            pic.set_paintable(Some(&tex));
        }
    }
    pic
}

pub fn show_in_folder(path: &str) {
    let f = gio::File::for_path(path);
    let l = gtk::FileLauncher::new(Some(&f));
    l.open_containing_folder(Some(&window()), gio::Cancellable::NONE, |r| {
        if let Err(e) = r {
            fail(&e.to_string());
        }
    });
}

pub fn copy_text(s: &str) {
    if let Some(d) = gdk::Display::default() {
        d.clipboard().set_text(s);
    }
}

// ---- caption buttons (4.2) ---------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Caption {
    Minimize,
    Maximize,
    Close,
}

/// Minimise, maximise/restore and close drawn like WinUI's caption buttons (46 wide, 10 px
/// glyphs with 1 px strokes), whatever the desktop's own button layout is.
fn caption_buttons(window: &gtk::ApplicationWindow) -> gtk::Box {
    let b = hbox(0);
    b.set_valign(gtk::Align::Start);
    for kind in [Caption::Minimize, Caption::Maximize, Caption::Close] {
        let button = gtk::Button::new();
        button.add_css_class("caption");
        button.set_focusable(false);
        button.set_can_focus(false);
        if kind == Caption::Close {
            button.add_css_class("close");
        }
        let (name, tip) = match kind {
            Caption::Minimize => ("Minimize", "Minimize"),
            Caption::Maximize => ("Maximize", "Maximize"),
            Caption::Close => ("Close", "Close"),
        };
        set_name(&button, name);
        button.set_tooltip_text(Some(tip));
        let area = gtk::DrawingArea::new();
        area.set_content_width(46);
        area.set_content_height(43);
        area.set_can_target(false);
        let w = window.clone();
        area.set_draw_func(move |a, cr, width, height| {
            let c = a.color();
            cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64);
            cr.set_line_width(1.0);
            // A 10 × 10 glyph box, centred on whole pixels so 1 px strokes stay crisp.
            let x0 = ((width - 10) / 2) as f64;
            let y0 = ((height - 10) / 2) as f64;
            match kind {
                Caption::Minimize => {
                    cr.move_to(x0, y0 + 5.5);
                    cr.line_to(x0 + 10.0, y0 + 5.5);
                }
                Caption::Maximize if w.is_maximized() => {
                    // Restore: the front window and the corner of the one behind it.
                    rounded(cr, x0 + 0.5, y0 + 2.5, 7.0, 7.0, 1.0);
                    cr.move_to(x0 + 2.5, y0 + 2.5);
                    cr.line_to(x0 + 2.5, y0 + 1.5);
                    cr.arc(x0 + 3.5, y0 + 1.5, 1.0, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
                    cr.line_to(x0 + 8.5, y0 + 0.5);
                    cr.arc(x0 + 8.5, y0 + 1.5, 1.0, 1.5 * std::f64::consts::PI, 0.0);
                    cr.line_to(x0 + 9.5, y0 + 7.5);
                    cr.line_to(x0 + 7.5, y0 + 7.5);
                }
                Caption::Maximize => rounded(cr, x0 + 0.5, y0 + 0.5, 9.0, 9.0, 1.0),
                Caption::Close => {
                    cr.move_to(x0, y0);
                    cr.line_to(x0 + 10.0, y0 + 10.0);
                    cr.move_to(x0 + 10.0, y0);
                    cr.line_to(x0, y0 + 10.0);
                }
            }
            let _ = cr.stroke();
        });
        button.set_child(Some(&area));
        let w = window.clone();
        match kind {
            Caption::Minimize => {
                button.connect_clicked(move |_| w.minimize());
            }
            Caption::Maximize => {
                button.connect_clicked(move |_| {
                    if w.is_maximized() {
                        w.unmaximize()
                    } else {
                        w.maximize()
                    }
                });
                let (a, bt) = (area.clone(), button.clone());
                window.connect_maximized_notify(move |w| {
                    let n = if w.is_maximized() { "Restore" } else { "Maximize" };
                    set_name(&bt, n);
                    bt.set_tooltip_text(Some(n));
                    a.queue_draw();
                });
            }
            Caption::Close => {
                // close-request decides between hiding to the tray and closing (4.15).
                button.connect_clicked(move |_| w.close());
            }
        }
        // The glyph colour follows the button state.
        let a = area.clone();
        button.connect_state_flags_changed(move |_, _| a.queue_draw());
        b.append(&button);
    }
    b
}

// ---- lock (4.9, 4.12) ------------------------------------------------------------------

/// The in-app password prompt that stands in for the Windows Hello dialog (Linux: PAM).
struct LockUi {
    unlock_button: gtk::Button,
    prompt: gtk::Box,
    entry: gtk::PasswordEntry,
    message: gtk::Label,
    info: gtk::Label,
    spinner: gtk::Spinner,
    ok: gtk::Button,
    cancel: gtk::Button,
    busy: Cell<bool>,
}

thread_local! {
    static LOCK_UI: RefCell<Option<Rc<LockUi>>> = const { RefCell::new(None) };
}

fn lock_ui() -> Rc<LockUi> {
    LOCK_UI.with(|l| l.borrow().clone().expect("lock ui"))
}

/// Shown under the password box when PAM refuses it (the Hello dialog's own error on Windows).
const WRONG_PASSWORD: &str = "That password is not right. Try again.";

fn build_lock() {
    let a = app();
    let col = vbox(14);
    col.set_halign(gtk::Align::Center);
    col.set_valign(gtk::Align::Center);
    col.set_vexpand(true);
    let g = glyph(G::Lock, 40, Some("red"));
    g.set_halign(gtk::Align::Center);
    col.append(&g);
    let d = display(&t("lock.title"), 40.0, "ink").centered();
    d.set_halign(gtk::Align::Center);
    col.append(&d);
    let n = text(&t("lock.note"), 14.0, "muted").centered();
    n.set_halign(gtk::Align::Center);
    col.append(&n);
    let b = act(&t("lock.unlock"), true, Some(G::Unlock), || unlock());
    b.set_halign(gtk::Align::Center);
    col.append(&b);

    // The prompt: a dialog-like card with the reason, a password box and Unlock / Cancel.
    let title = head(&t("lock.prompt"), 20.0, "ink");
    let entry = gtk::PasswordEntry::new();
    entry.set_show_peek_icon(true);
    entry.set_hexpand(true);
    set_name(&entry, &t("lock.prompt"));
    let message = text("", 13.0, "red");
    message.set_visible(false);
    let info = text("", 13.0, "muted");
    info.set_visible(false);
    let sp = spinner(16);
    sp.set_visible(false);
    let ok = act(&t("lock.unlock"), true, Some(G::Unlock), || submit_password());
    let cancel = act(&t("common.cancel"), false, None, || close_prompt());
    ok.set_hexpand(true);
    cancel.set_hexpand(true);
    ok.set_halign(gtk::Align::Fill);
    cancel.set_halign(gtk::Align::Fill);
    let buttons = hbox(8);
    buttons.set_homogeneous(true);
    buttons.append(&ok);
    buttons.append(&cancel);
    let inner = vbox(12);
    inner.append(&title);
    inner.append(&entry);
    let busy_row = row(8, &[sp.clone().upcast(), info.clone().upcast()]);
    busy_row.set_visible(false);
    inner.append(&busy_row);
    inner.append(&message);
    inner.append(&buttons);
    let prompt = card(&inner, 24);
    prompt.add_css_class("lock-prompt");
    prompt.set_size_request(380, -1);
    prompt.set_halign(gtk::Align::Center);
    prompt.set_margin_top(10);
    prompt.set_visible(false);
    col.append(&prompt);
    entry.connect_activate(|_| submit_password());
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|_, k, _, _| {
        if k == gdk::Key::Escape {
            close_prompt();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    entry.add_controller(keys);
    a.lock_layer.append(&col);
    let ui = Rc::new(LockUi { unlock_button: b, prompt, entry, message, info, spinner: sp, ok, cancel, busy: Cell::new(false) });
    LOCK_UI.with(|l| *l.borrow_mut() = Some(ui));
}

fn show_prompt() {
    let ui = lock_ui();
    ui.unlock_button.set_visible(false);
    ui.prompt.set_visible(true);
    ui.entry.grab_focus();
}

fn close_prompt() {
    let ui = lock_ui();
    if ui.busy.get() {
        return;
    }
    ui.entry.set_text("");
    ui.message.set_visible(false);
    ui.prompt.set_visible(false);
    ui.unlock_button.set_visible(true);
}

fn set_busy(ui: &LockUi, busy: bool) {
    ui.busy.set(busy);
    ui.entry.set_sensitive(!busy);
    ui.ok.set_sensitive(!busy);
    ui.cancel.set_sensitive(!busy);
    ui.spinner.set_visible(busy);
    ui.spinner.set_spinning(busy);
    // The spinner row takes no room (nor spacing) when idle.
    if let Some(r) = ui.spinner.parent() {
        r.set_visible(busy);
    }
}

/// Runs PAM off the UI thread. PAM's own messages (a fingerprint reader's prompt) are shown
/// while it works; a wrong password stays locked with a short error.
fn submit_password() {
    let ui = lock_ui();
    if ui.busy.get() {
        return;
    }
    let secret = crate::pam::Secret::new(ui.entry.text().to_string());
    ui.entry.set_text("");
    ui.message.set_visible(false);
    set_busy(&ui, true);
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    glib::timeout_add_local(std::time::Duration::from_millis(120), move || loop {
        match rx.try_recv() {
            Ok(m) => {
                let ui = lock_ui();
                if ui.busy.get() && !m.is_empty() {
                    ui.info.set_text(&m);
                    ui.info.set_visible(true);
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => return glib::ControlFlow::Break,
        }
    });
    glib::MainContext::default().spawn_local(async move {
        let r = background(move || {
            let mut info = |m: &str| {
                let _ = tx.send(m.to_string());
            };
            core::authenticate(secret, &mut info)
        })
        .await;
        let ui = lock_ui();
        set_busy(&ui, false);
        ui.info.set_visible(false);
        match r {
            Some(Ok(true)) => {
                close_prompt();
                finish_unlock();
            }
            Some(Ok(false)) => {
                ui.message.set_text(WRONG_PASSWORD);
                ui.message.set_visible(true);
                ui.entry.grab_focus();
            }
            Some(Err(e)) => {
                ui.message.set_visible(false);
                fail(&e);
                ui.entry.grab_focus();
            }
            None => {}
        }
    });
}

/// Development aid for snapshots: types `p` into the prompt and submits it.
pub fn debug_try_password(p: &str) {
    lock_ui().entry.set_text(p);
    submit_password();
}

pub fn lock_wanted() -> bool {
    core::setting("lock") == "on"
}

pub fn lock() {
    close_prompt();
    let a = app();
    a.locked.set(true);
    a.lock_layer.set_visible(true);
    a.workspace.set_visible(false);
}

pub fn unlock() {
    if !core::authenticator_available() {
        notify(&t("lock.notSetUp.title"), &t("lock.notSetUp.body"), Severity::Warning, None);
        core::set_setting("lock", "off");
        finish_unlock();
        return;
    }
    show_prompt();
}

fn finish_unlock() {
    let a = app();
    a.locked.set(false);
    a.lock_layer.set_visible(false);
    a.workspace.set_visible(true);
}

// ---- window events, tray, timer, closing (4.13–4.15) -----------------------------------

fn window_events() {
    let a = app();
    let w = a.window.clone();
    w.connect_close_request(|_| {
        let a = app();
        if a.closing.get() {
            return glib::Propagation::Proceed;
        }
        if core::setting("tray-close") == "on" && hide_to_tray() {
            return glib::Propagation::Stop;
        }
        begin_closing();
        glib::Propagation::Proceed
    });
    // GTK resets text layout options on a scale change; unround them again (theme.rs).
    w.connect_scale_factor_notify(|_| unround_all_later());
    w.connect_map(|_| unround_all_later());
    w.connect_realize(|w| {
        if let Some(clock) = w.frame_clock() {
            let win = w.clone();
            clock.connect_layout(move |_| unround_after_layout(win.upcast_ref()));
        }
        if let Some(top) = w.surface().and_downcast::<gdk::Toplevel>() {
            top.connect_state_notify(|top| {
                let a = app();
                if top.state().contains(gdk::ToplevelState::MINIMIZED) && !a.hidden.get() && core::setting("tray-minimize") != "off" {
                    hide_to_tray();
                }
            });
        }
    });
    w.connect_is_active_notify(|w| {
        let a = app();
        if w.is_active() && a.locked.get() && !a.unlock_asked.get() && lock_wanted() {
            a.unlock_asked.set(true);
            unlock();
        }
    });

    // F11 puts the open board on the whole screen and takes it back; Esc takes it back (4.11).
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|_, key, _, _| {
        let a = app();
        if a.locked.get() {
            return glib::Propagation::Proceed;
        }
        let full = a.board_full.get();
        if key == gdk::Key::F11 {
            if full || (a.section.get() == Section::Cases && crate::pages::cases::tab() == 0 && core::cases().iter().any(|c| c.status != "Published")) {
                set_board_full(!full, true);
                return glib::Propagation::Stop;
            }
        } else if key == gdk::Key::Escape && full {
            set_board_full(false, true);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    w.add_controller(keys);

    let show = gio::SimpleAction::new("show-window", None);
    show.connect_activate(|_, _| show_from_tray());
    a.gapp.add_action(&show);
}

/// Hides the window to the tray. False when no tray host can show the icon.
pub fn hide_to_tray() -> bool {
    let a = app();
    if a.hidden.get() {
        return true;
    }
    let tooltip = if busy() { tf("tray.tooltipRunning", &[("status", &status_text())]) } else { t("tray.tooltip") };
    match tray::Tray::show(&tooltip) {
        Some(tr) => {
            *a.tray.borrow_mut() = Some(tr);
        }
        None => return false,
    }
    a.hidden.set(true);
    a.window.set_visible(false);
    if lock_wanted() {
        lock();
    }
    if core::setting("tray-hint") != "shown" {
        core::set_setting("tray-hint", "shown");
        system_notification(&t("tray.hint.title"), &t("tray.hint.body"), Severity::Informational);
    }
    true
}

pub fn show_from_tray() {
    let a = app();
    a.window.set_visible(true);
    a.window.unminimize();
    a.window.present();
    a.hidden.set(false);
    if let Some(tr) = a.tray.borrow_mut().take() {
        tr.remove();
    }
    if a.locked.get() {
        unlock();
    }
}

pub fn tray_tooltip(s: &str) {
    let a = app();
    if let Some(tr) = a.tray.borrow().as_ref() {
        tr.set_tooltip(&cut(s, 127));
    }
}

/// Quit from the tray menu: really quits even if closing normally hides.
pub fn quit() {
    begin_closing();
    let a = app();
    if let Some(tr) = a.tray.borrow_mut().take() {
        tr.remove();
    }
    a.window.destroy();
    a.gapp.quit();
}

fn begin_closing() {
    let a = app();
    if a.closing.replace(true) {
        return;
    }
    if let Some(id) = a.timer.borrow_mut().take() {
        id.remove();
    }
    core::clear_models_changed();
    activity::close_line();
    if let Some(c) = a.active.borrow().as_ref() {
        c.cancel();
    }
    crate::pages::models::cancel_all();
    crate::pages::updates::stop_all();
    if let Some(c) = a.bench.borrow().as_ref() {
        c.cancel();
    }
    core::models_stop();
    if a.active.borrow().is_none() {
        core::close();
    }
}

/// The 30-minute timer (4.14).
pub fn start_timer() {
    let id = glib::timeout_add_seconds_local(30 * 60, || {
        let a = app();
        if a.active.borrow().is_none() && core::setting("automatic") == "yes" {
            work_as("Refresh wire", true, |ctx| async move {
                let n = ctx.bg(|c, r| core::wire_refresh(r, c)).await?;
                let _ = crate::pages::scores::after_refresh(&ctx).await;
                ctx.report(&tf("shell.timer.newArticles", &[("n", &n.to_string())]));
                crate::pages::harvest_wire(&ctx).await?;
                if core::setting("commission") == "yes" {
                    ctx.bg(|c, r| core::discovery_sweep(r, c)).await?;
                }
                let s = app().section.get();
                if s == Section::Desk || s == Section::Log {
                    draw();
                }
                Ok(())
            });
        }
        glib::ControlFlow::Continue
    });
    *app().timer.borrow_mut() = Some(id);
}

/// Startup steps 8–10 once the shell is built.
pub fn start(restored: String, note: String) {
    let a = app();
    if lock_wanted() {
        lock();
    }
    a.window.present();
    // A new newsroom opens on the fictional sample; one with work is caught up (guide.md 1,
    // 2.2). A database or file error here is ignored: the app opens on the Desk. Not for the
    // development snapshots, which show the newsroom as it is.
    let mut sample = None;
    if std::env::var_os("REDSTRING_SNAPSHOT").is_none() {
        if core::welcome().unwrap_or(false) {
            sample = core::sample_load().ok();
        }
        let _ = core::catch_up();
    }
    match sample {
        Some(id) => {
            crate::pages::cases::set_tab(0);
            a.section.set(Section::Cases);
            a.selected.set(id);
            a.keep_scroll.set(false);
            draw();
        }
        None => go(Section::Desk),
    }
    glib::idle_add_local_once(move || {
        if !restored.is_empty() {
            notify(
                &t("shell.startup.restored.title"),
                &tf("shell.startup.restored.body", &[("fileName", &fmt::file_name(&restored))]),
                Severity::Success,
                None,
            );
        }
        if !note.is_empty() {
            let sev = if note.contains("could not") { Severity::Warning } else { Severity::Success };
            notify(&t("shell.startup.encryption.title"), &note, sev, None);
        }
        // After the first frame: offers from the last check, then a check when due (updates.md 3.8).
        crate::pages::updates::start();
    });
    start_timer();
    core::on_models_changed(Box::new(queue_refresh));
}

pub fn base_widget() -> gtk::Box {
    app().base.clone()
}

pub fn body_widget() -> gtk::Box {
    app().body.clone()
}
