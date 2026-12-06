//! Every page of the app (spec/ui.md sections 5–12) and the helpers they share.

pub mod archive;
pub mod board;
pub mod cases;
pub mod desk;
pub mod guide;
pub mod hypotheses;
pub mod log;
pub mod memory;
pub mod memory2;
pub mod models;
pub mod packs;
pub mod scores;
pub mod sources;
pub mod subjects;
pub mod updates;
pub mod wire;

use crate::core::{self, CaseFile, Res};
use crate::dialogs;
use crate::fmt;
use crate::shared::{fill, plural_key, t, tf};
use crate::shell::{self, Ctx, Section};
use crate::theme::*;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

pub fn draw(s: Section) -> gtk::Widget {
    let w: gtk::Widget = match s {
        Section::Desk => desk::draw(),
        Section::Wire => wire::draw(),
        Section::Memory => memory::draw(),
        Section::Cases => cases::draw(false),
        Section::Archive => archive::draw(),
        Section::Models => models::draw(),
        Section::Log => log::draw(),
        Section::Updates => updates::draw(),
        Section::Guide => guide::draw(),
    };
    w.add_css_class("page");
    w
}

/// A `.one`/`.other` string with `{n}` in N0.
/// A visible string from en.json, or the given English when en.json has no such key yet.
pub fn tx(key: &str, english: &str) -> String {
    let v = t(key);
    if v == key { english.to_string() } else { v }
}

pub fn pl(key: &str, n: i64) -> String {
    fill(&plural_key(key, n), &[("n", &fmt::n0(n))])
}

/// The model file (setting `model`) if it exists.
pub fn model_file() -> Option<String> {
    let m = core::setting("model");
    if !m.is_empty() && std::path::Path::new(&m).exists() { Some(m) } else { None }
}

/// The model, or the error `Choose a model on the Models page first.`
pub fn require_model() -> Res<String> {
    model_file().ok_or_else(|| t("common.chooseModelFirst"))
}

pub fn status_word(status: &str) -> String {
    match status {
        "Review" => t("caseStatus.review"),
        "Published" => t("caseStatus.published"),
        "Shelved" => t("caseStatus.shelved"),
        other => other.to_string(),
    }
}

/// Case tile (Desk and the Case files list).
pub fn case_tile(c: &CaseFile) -> gtk::Button {
    let a = shell::app();
    let top = split(&label(&fmt::rsn(c.id), "amber", 11.0), &label(&fmt::ago(&c.date), "muted", 11.0).nowrap(), 12);
    let title = head(&c.draft.title, 16.0, "ink").lines(3);
    let status = if c.status == "Review" {
        tf(
            "caseTile.statusReview",
            &[("percent", &c.fact_check().to_string()), ("done", &(c.checks as u32).count_ones().to_string()), ("total", "7")],
        )
    } else {
        status_word(&c.status)
    };
    let st = text(&status, 12.5, "muted");
    let bar = progress(c.fact_check() as f64, 100.0, true, &t("caseTile.progress.accessibleName"));
    bar.set_margin_top(4);
    let col = column(5, &[top.upcast(), title.upcast(), st.upcast(), bar.upcast()]);
    let selected = a.selected.get() == c.id && a.section.get() == Section::Cases;
    let id = c.id;
    tile(&col, &c.draft.title, if selected { Some(TileColors { rest: "#2B1B17", hover: "#2B1B17", border: "#C8302A" }) } else { None }, move || shell::open_case(id))
}

/// Refresh(ct): pulls the wire and reports the count.
pub async fn refresh_wire(ctx: Ctx) -> Res<()> {
    let n = ctx.bg(|c, r| core::wire_refresh(r, c)).await?;
    // The scores again; once a day the sources your sources cite. Neither stops the refresh.
    let _ = scores::after_refresh(&ctx).await;
    ctx.report(&if n == 1 { t("wire.refresh.one") } else { tf("wire.refresh.other", &[("n", &n.to_string())]) });
    guide::did("refresh");
    let s = shell::app().section.get();
    if s == Section::Desk || s == Section::Wire {
        shell::draw();
    }
    // One tip at most: the topics the cases suggest, else that the wire can teach (guide.md 3).
    if !core::suggested_topics().is_empty() {
        guide::tip("suggested");
    } else if !core::follows_enforcement() {
        guide::tip("refreshed");
    }
    harvest_wire(&ctx).await
}

/// After every refresh, when a model is chosen: the enforcement records waiting on the wire are
/// read for the schemes they describe (harvest.md 7.2). It comes after the refresh has said what
/// it brought in, so what the reading says is what stays on the status line.
pub async fn harvest_wire(ctx: &Ctx) -> Res<()> {
    let read = core::harvest_waiting();
    if model_file().is_none() || read == 0 {
        return Ok(());
    }
    // `None`: the schemes could not be read, and the line saying so was reported.
    let Some(kept) = ctx.bg(|c, r| core::harvest_wire(r, c)).await? else { return Ok(()) };
    if kept > 0 {
        ctx.report(&format!("{kept} scheme{} harvested from the public record.", if kept == 1 { "" } else { "s" }));
        shell::toast(
            &if kept == 1 { "A scheme was harvested".to_string() } else { format!("{kept} schemes were harvested") },
            "Read from enforcement records on the wire. Every case is now checked for the same shape.",
        );
    } else {
        ctx.report(&format!("{read} enforcement record{} read. None described a new scheme.", if read == 1 { "" } else { "s" }));
    }
    Ok(())
}

/// Investigate(topic) (spec/ui.md 6).
pub async fn investigate(ctx: Ctx, topic: String) -> Res<()> {
    if topic.trim().is_empty() {
        return Err(t("investigation.error.noBrief"));
    }
    let model = require_model()?;
    ctx.report(&tf("investigation.report.opening", &[("topic", topic.trim())]));
    let topic2 = topic.clone();
    let id = ctx.bg(move |c, r| core::investigate(&topic2, &model, r, c)).await?;
    ctx.report(&t("investigation.report.draftReady"));
    guide::did("investigate");
    let s = shell::app().section.get();
    if s == Section::Desk || s == Section::Log {
        shell::draw();
    } else {
        shell::draw_rail();
    }
    let title = core::case(id).map(|c| c.draft.title).unwrap_or_default();
    shell::notify(
        &t("investigation.notify.title"),
        &title,
        shell::Severity::Success,
        Some((t("investigation.notify.action"), Rc::new(move || {
            shell::close_toast();
            shell::open_case(id);
        }))),
    );
    // While the model is still loaded, it says which topics the cases now point to
    // (sources.md 3.3b). A failure here never fails the investigation.
    let said = topics_suggested(&ctx.bg(|c, _| core::topics_ask_quietly(c)).await?);
    let ready = t("investigation.report.draftReady");
    ctx.report(&if said.is_empty() { ready } else { format!("{ready} {said}") });
    Ok(())
}

/// The line that says which topics were just suggested, or empty when none.
pub fn topics_suggested(fresh: &[String]) -> String {
    if fresh.is_empty() {
        return String::new();
    }
    format!("{} topic{} suggested for your beat: {}.", fresh.len(), if fresh.len() == 1 { "" } else { "s" }, fresh.join(", "))
}

/// The New investigation dialog (spec/ui.md 6), opened by its Job.
pub async fn new_investigation(ctx: Ctx) -> Res<()> {
    let (area, tv) = textarea(&t("investigation.dialog.placeholder"), 96, &t("investigation.dialog.header"));
    area.set_size_request(420, 96);
    let matchl = text("", 13.0, "muted");
    let content = column(10, &[with_header(&t("investigation.dialog.header"), &area).upcast(), matchl.clone().upcast()]);
    let d = dialogs::new(&t("investigation.dialog.title"), &content, Some(&t("investigation.dialog.primary")), &t("investigation.dialog.close"), dialogs::Default::Primary, 548);
    d.close_on_cancel.set(true);
    let primary = d.primary.clone().unwrap();
    primary.set_sensitive(false);
    let articles = Rc::new(core::articles());
    {
        let primary = primary.clone();
        tv.buffer().connect_changed(move |b| {
            let s = b.text(&b.start_iter(), &b.end_iter(), false).to_string();
            primary.set_sensitive(!s.trim().is_empty());
            if s.trim().is_empty() {
                matchl.set_text("");
                return;
            }
            let n = core::search_articles(&articles, &s, 50).len();
            matchl.set_text(&if n == 0 {
                t("investigation.dialog.matchNone")
            } else {
                tf(
                    "investigation.dialog.matchSome",
                    &[("n", &n.to_string()), ("plus", if n == 50 { "+" } else { "" })],
                )
            });
        });
    }
    if d.run().await {
        let topic = buffer_text(&tv);
        investigate(ctx, topic).await
    } else {
        ctx.report(&t("shell.status.ready"));
        Ok(())
    }
}

/// Load sample case (Desk and Case files).
pub fn load_sample() {
    shell::try_(|| {
        let id = core::sample_load()?;
        shell::open_case(id);
        shell::toast(&t("desk.sampleLoaded.title"), &t("desk.sampleLoaded.body"));
        Ok(())
    });
}

/// Runs an async UI flow (dialogs) outside the work model.
pub fn spawn(f: impl std::future::Future<Output = ()> + 'static) {
    gtk::glib::MainContext::default().spawn_local(f);
}

/// A page-state cell helper.
pub fn with<T: Default + 'static, R>(cell: &'static std::thread::LocalKey<RefCell<T>>, f: impl FnOnce(&mut T) -> R) -> R {
    cell.with(|c| f(&mut c.borrow_mut()))
}

/// The kind name (Person, Organization, …) of a board/figure kind.
pub fn kind_name(kind: &str) -> String {
    match kind {
        "person" => t("board.kind.person"),
        "organization" => t("board.kind.organization"),
        "place" => t("board.kind.place"),
        "event" => t("board.kind.event"),
        _ => t("board.kind.thing"),
    }
}

/// A Save dialog; calls back with the chosen path.
pub fn save_file(suggested: &str, type_name: &str, ext: &str, f: impl FnOnce(std::path::PathBuf) + 'static) {
    let d = gtk::FileDialog::new();
    d.set_initial_name(Some(&format!("{suggested}{ext}")));
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(type_name));
    filter.add_pattern(&format!("*{ext}"));
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    d.set_filters(Some(&filters));
    d.set_default_filter(Some(&filter));
    d.save(Some(&shell::window()), gtk::gio::Cancellable::NONE, move |r| {
        if let Ok(file) = r {
            if let Some(p) = file.path() {
                f(p);
            }
        }
    });
}

/// An Open dialog for files with the given extensions (multi when `many`).
pub fn open_files(exts: &[&str], many: bool, f: impl FnOnce(Vec<std::path::PathBuf>) + 'static) {
    let d = gtk::FileDialog::new();
    if !exts.is_empty() {
        let filter = gtk::FileFilter::new();
        for e in exts {
            filter.add_suffix(e.trim_start_matches('.'));
            filter.add_suffix(&e.trim_start_matches('.').to_uppercase());
        }
        let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        d.set_filters(Some(&filters));
        d.set_default_filter(Some(&filter));
    }
    let win = shell::window();
    if many {
        d.open_multiple(Some(&win), gtk::gio::Cancellable::NONE, move |r| {
            if let Ok(list) = r {
                let mut out = Vec::new();
                for i in 0..list.n_items() {
                    if let Some(p) = list.item(i).and_downcast::<gtk::gio::File>().and_then(|f| f.path()) {
                        out.push(p);
                    }
                }
                f(out);
            }
        });
    } else {
        d.open(Some(&win), gtk::gio::Cancellable::NONE, move |r| {
            if let Ok(file) = r {
                if let Some(p) = file.path() {
                    f(vec![p]);
                }
            }
        });
    }
}

pub fn open_folder(f: impl FnOnce(std::path::PathBuf) + 'static) {
    let d = gtk::FileDialog::new();
    d.select_folder(Some(&shell::window()), gtk::gio::Cancellable::NONE, move |r| {
        if let Ok(file) = r {
            if let Some(p) = file.path() {
                f(p);
            }
        }
    });
}

/// Async Open dialog: the chosen files, or empty when cancelled.
pub async fn pick_files(exts: Vec<String>, many: bool) -> Vec<std::path::PathBuf> {
    let (tx, rx) = futures_channel::oneshot::channel();
    let refs: Vec<&str> = exts.iter().map(|s| s.as_str()).collect();
    let tx = RefCell::new(Some(tx));
    open_files(&refs, many, move |v| {
        if let Some(tx) = tx.borrow_mut().take() {
            let _ = tx.send(v);
        }
    });
    rx.await.unwrap_or_default()
}

/// Async Save dialog.
pub async fn pick_save(suggested: String, type_name: String, ext: String) -> Option<std::path::PathBuf> {
    let (tx, rx) = futures_channel::oneshot::channel();
    save_file(&suggested, &type_name, &ext, move |p| {
        let _ = tx.send(p);
    });
    rx.await.ok()
}

/// Async folder picker.
pub async fn pick_folder() -> Option<std::path::PathBuf> {
    let (tx, rx) = futures_channel::oneshot::channel();
    open_folder(move |p| {
        let _ = tx.send(p);
    });
    rx.await.ok()
}
