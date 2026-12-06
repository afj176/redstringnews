//! Red String News for Linux: GTK 4 with the app's own CSS. Windows (windows/RedString) is the
//! reference; spec/ui.md describes every screen.

mod activity;
mod core;
mod dialogs;
mod fmt;
mod pages;
mod pam;
mod pane;
mod shared;
mod shell;
mod theme;
mod tray;

use gtk::prelude::*;
use gtk::{gio, glib};
use std::io::Write;

#[link(name = "fontconfig")]
unsafe extern "C" {
    fn FcConfigAppFontAddFile(config: *mut std::ffi::c_void, file: *const std::os::raw::c_char) -> i32;
}

/// Bundled fonts from linux/assets/fonts, registered for this process before GTK starts:
/// Barlow (Bahnschrift), Caveat (Ink Free), Cascadia Mono, Inter (Segoe UI Variable),
/// Gelasio (Georgia) and Liberation Mono (Courier New). Every .ttf in the folder is added.
fn load_fonts() {
    let dir = shared::asset("fonts");
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    let mut files: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf"))).collect();
    files.sort();
    for f in files {
        if let Ok(c) = std::ffi::CString::new(f.to_string_lossy().as_bytes()) {
            unsafe {
                FcConfigAppFontAddFile(std::ptr::null_mut(), c.as_ptr());
            }
        }
    }
}

/// Step 1: crash log first. Every panic appends `{local time}\n{text}\n\n` to crash.log.
fn crash_log(root: std::path::PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::create_dir_all(&root);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(root.join("crash.log")) {
            let bt = std::backtrace::Backtrace::force_capture();
            let _ = write!(f, "{}\n{}\n{}\n\n", fmt::now_local_iso(), info, bt);
        }
        previous(info);
    }));
}

fn main() -> glib::ExitCode {
    let root = core::newsroom_folder();
    crash_log(root.clone());
    let _ = std::fs::create_dir_all(&root);
    load_fonts();
    // Step 3: pending restore and encryption change, before anything opens the database.
    let restored = core::backup_apply_pending(&root);
    let mut note = core::protection_apply_pending(&root);
    core::clear_open_copies();
    if let Err(e) = core::open(&root) {
        eprintln!("{e}");
        // An encrypted memory whose key is not at hand stays closed and untouched; say why.
        if note.is_empty() && newsroom::protection::encrypted(&root) {
            note = e;
        }
    }
    core::set_sec_contact(&core::setting("sec-contact"));
    // The app's version for the update check, and the runtime builds the settings name.
    newsroom::updates::set_app_version(env!("CARGO_PKG_VERSION"));
    core::updates_activate();
    pages::models::apply_settings();

    let app = gtk::Application::builder()
        .application_id("com.redstringnews.app")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_startup(|_| theme::install());
    app.connect_activate(move |app| {
        if shell::try_app().is_some() {
            shell::show_from_tray();
            return;
        }
        shell::build(app);
        shell::start(restored.clone(), note.clone());
        debug_snapshot();
    });
    app.run_with_args::<&str>(&[])
}

/// Development aid: `REDSTRING_SNAPSHOT=out.png [REDSTRING_SNAPSHOT_SECTION=n]` renders the window
/// to a PNG after a moment and exits.
fn debug_snapshot() {
    let Ok(path) = std::env::var("REDSTRING_SNAPSHOT") else { return };
    if let Ok(n) = std::env::var("REDSTRING_SNAPSHOT_SECTION") {
        if n == "updates" {
            shell::go(shell::Section::Updates);
        }
        if let Ok(i) = n.parse::<usize>() {
            if let Some((s, _, _)) = shell::SECTIONS.get(i) {
                shell::go(*s);
            }
        }
    }
    // Development aid: REDSTRING_SNAPSHOT_SAMPLE=<tab> loads the fictional sample and opens it.
    if let Ok(tab) = std::env::var("REDSTRING_SNAPSHOT_SAMPLE") {
        if let Ok(id) = core::sample_load() {
            if let Ok(i) = tab.parse::<usize>() {
                pages::cases::set_tab(i);
                // REDSTRING_SNAPSHOT_WEAK=1 ticks "Show weak leads" on the Connections tab.
                if std::env::var("REDSTRING_SNAPSHOT_WEAK").is_ok_and(|v| v == "1") {
                    pages::cases::debug_show_weak(id);
                }
                shell::open_case(id);
            } else {
                shell::draw();
            }
        }
    }
    // REDSTRING_SNAPSHOT_MEMORY_TAB=<n> or search, collections, safekeeping, packs.
    if let Some(i) = std::env::var("REDSTRING_SNAPSHOT_MEMORY_TAB").ok().and_then(|v| {
        v.parse().ok().or_else(|| ["search", "collections", "safekeeping", "packs"].iter().position(|k| *k == v))
    }) {
        pages::memory::st(|s| s.tab = i);
        shell::draw();
    }
    // REDSTRING_SNAPSHOT_WIRE_TAB=stories or sources.
    if let Ok(tab) = std::env::var("REDSTRING_SNAPSHOT_WIRE_TAB") {
        pages::sources::set_tab(&tab);
        shell::draw();
    }
    // REDSTRING_SNAPSHOT_HISTORY=<feed id> opens that source's history.
    if let Some(id) = std::env::var("REDSTRING_SNAPSHOT_HISTORY").ok().and_then(|v| v.parse::<i64>().ok()) {
        if let Some(f) = core::feeds().into_iter().find(|f| f.id == id) {
            pages::spawn(pages::scores::history(f));
        }
    }
    if let Some(i) = std::env::var("REDSTRING_SNAPSHOT_MODELS_TAB").ok().and_then(|v| v.parse().ok()) {
        pages::models::set_tab(i);
        shell::draw();
    }
    // REDSTRING_SNAPSHOT_LOCK=1 shows the lock with its password prompt; =wrong also submits a
    // made-up password, to show the refusal.
    if let Ok(v) = std::env::var("REDSTRING_SNAPSHOT_LOCK") {
        shell::lock();
        shell::unlock();
        if v == "wrong" {
            shell::debug_try_password("not-the-password");
        }
    }
    // REDSTRING_SNAPSHOT_ACTIVITY=1 runs a made-up job of pieces and opens the activity drawer.
    if std::env::var("REDSTRING_SNAPSHOT_ACTIVITY").is_ok_and(|v| v == "1") {
        activity::debug_demo();
    }
    if let Some(y) = std::env::var("REDSTRING_SNAPSHOT_SCROLL").ok().and_then(|v| v.parse::<f64>().ok()) {
        glib::timeout_add_local_once(std::time::Duration::from_millis(1800), move || shell::scroll_page(y));
    }
    let delay = std::env::var("REDSTRING_SNAPSHOT_DELAY").ok().and_then(|d| d.parse().ok()).unwrap_or(2500);
    glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || {
        let w = shell::window();
        if let Ok(kind) = std::env::var("REDSTRING_SNAPSHOT_DUMP") {
            if let Some(st) = gtk::Settings::default() {
                eprintln!("hint-font-metrics={} scale={}", st.is_gtk_hint_font_metrics(), w.scale_factor());
            }
            dump(w.upcast_ref(), &kind, 0, false);
        }
        let paintable = gtk::WidgetPaintable::new(Some(&w));
        let snap = gtk::Snapshot::new();
        paintable.snapshot(&snap, w.width() as f64, w.height() as f64);
        if let (Some(node), Some(native)) = (snap.to_node(), w.native()) {
            if let Some(r) = native.renderer() {
                let tex = r.render_texture(&node, None);
                let _ = tex.save_to_png(&path);
            }
        }
        std::process::exit(0);
    });
}

/// Development aid: REDSTRING_SNAPSHOT_DUMP=<css name> prints the size of every widget with that
/// CSS name and of everything inside it.
fn dump(w: &gtk::Widget, kind: &str, depth: usize, inside: bool) {
    let hit = inside || w.css_name() == kind;
    if hit {
        let classes = w.css_classes().iter().map(|c| c.to_string()).collect::<Vec<_>>().join(".");
        let extra = match w.downcast_ref::<gtk::Label>() {
            Some(l) => format!(" round={} layout={:?} text={:.40}", l.pango_context().is_round_glyph_positions(), l.layout().size(), l.text()),
            None => String::new(),
        };
        eprintln!("{}{} .{} {}x{} visible={}{}", "  ".repeat(depth), w.css_name(), classes, w.width(), w.height(), w.is_visible(), extra);
    }
    let mut c = w.first_child();
    while let Some(ch) = c {
        dump(&ch, kind, if hit { depth + 1 } else { depth }, hit);
        c = ch.next_sibling();
    }
}
