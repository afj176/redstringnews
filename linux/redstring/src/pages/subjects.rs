//! Evidence dialog (spec/ui.md 9.8), subject panel with the picture finder and the Add to the
//! board dialog (9.9).

use super::*;
use crate::core::{self, Cancel, Figure, Picture};
use crate::dialogs;
use crate::pages::cases::{cited, exhibit_card, quote, ruling_combo, source};
use crate::pane;
use crate::shared::{t, tf};
use crate::shell::{self, Section};
use crate::theme::*;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::Cell;
use std::rc::Rc;

/// Opens the evidence dialog for a board node id (`c0`, `s12`, `e3`, `pName`, `fName`, `q`).
pub fn evidence(case_id: i64, node: String) {
    spawn(async move {
        let Some(c) = core::case(case_id) else { return };
        let changed = Rc::new(Cell::new(false));
        let col = vbox(14);
        col.set_size_request(420, -1);
        col.set_margin_end(14);
        let mut link = String::new();
        let mut wide = false;
        let closer: Rc<std::cell::RefCell<Option<Rc<dialogs::Dialog>>>> = Rc::new(std::cell::RefCell::new(None));
        let rest = node.get(1..).unwrap_or("").to_string();
        let title = match node.chars().next() {
            Some('c') => {
                let i: usize = rest.parse().unwrap_or(0);
                let Some(cl) = c.draft.claims.get(i) else { return };
                let a = source(cl.source);
                link = a.url.clone();
                col.append(&head(&cl.text, 19.0, "ink"));
                col.append(&quote(&cl.quote));
                col.append(&text(&a.title, 13.5, "muted"));
                if c.status == "Review" {
                    let ch = changed.clone();
                    col.append(&ruling_combo(&c, i, move || ch.set(true)));
                }
                tf("evidence.claim.title", &[("nn", &crate::fmt::nn(i as i64 + 1))])
            }
            Some('s') => {
                let id: i64 = rest.parse().unwrap_or(0);
                let a = source(id);
                link = a.url.clone();
                col.append(&head(&a.title, 19.0, "ink"));
                if !a.body.is_empty() {
                    col.append(&text(&crate::fmt::clip(&a.body, 1400), 14.0, "soft").sel());
                }
                col.append(&crate::pages::cases::media_controls(id));
                a.domain()
            }
            Some('e') => {
                let id: i64 = rest.parse().unwrap_or(0);
                for s in cited(&c) {
                    for e in core::exhibits(s).into_iter().filter(|e| e.id == id) {
                        col.append(&exhibit_card(&e));
                    }
                }
                col.append(&text(&t("evidence.exhibit.warning"), 13.0, "amber"));
                t("evidence.exhibit.title")
            }
            Some('p') => {
                wide = true;
                let legal = c.meta.people.iter().find(|p| p.name == rest).map(|p| p.legal.clone()).unwrap_or_else(|| "pending".into());
                let tone = match legal.as_str() {
                    "cleared" => "green",
                    "flagged" => "red",
                    _ => "amber",
                };
                let word = t(&format!("legal.{legal}"));
                col.append(&chip(&tf("evidence.person.legal", &[("state", &word)]), tone, false));
                let role = c.meta.people.iter().find(|p| p.name == rest).map(|p| p.role.clone()).unwrap_or_default();
                col.append(&subject_panel(case_id, &rest, "person", &role, changed.clone(), closer.clone()));
                rest.clone()
            }
            Some('f') => {
                wide = true;
                let fig = core::figures(case_id).into_iter().find(|f| f.name == rest).unwrap_or_default();
                col.append(&chip(&kind_name(&fig.kind), "blue", false));
                col.append(&subject_panel(case_id, &rest, &fig.kind, &fig.role, changed.clone(), closer.clone()));
                rest.clone()
            }
            _ => {
                col.append(&head(&c.draft.open_question, 19.0, "ink"));
                t("evidence.question.title")
            }
        };
        let primary = if link.is_empty() { None } else { Some(t("evidence.openSource")) };
        let d = dialogs::new(&title, &col, primary.as_deref(), &t("evidence.close"), if primary.is_some() { dialogs::Default::Primary } else { dialogs::Default::Close }, if wide { 820 } else { 548 });
        *closer.borrow_mut() = Some(d.clone());
        let ok = d.run().await;
        *closer.borrow_mut() = None;
        if ok && !link.is_empty() {
            shell::open_url(&link);
        }
        let a = shell::app();
        if changed.get() && a.selected.get() == case_id && (a.section.get() == Section::Cases || a.section.get() == Section::Archive) {
            shell::draw();
        }
    });
}

fn noun(kind: &str) -> String {
    kind_name(kind).to_lowercase()
}

/// The subject panel (9.9).
fn subject_panel(case_id: i64, name: &str, kind: &str, role: &str, changed: Rc<Cell<bool>>, closer: Rc<std::cell::RefCell<Option<Rc<dialogs::Dialog>>>>) -> gtk::Widget {
    let col = vbox(14);
    if !role.is_empty() {
        col.append(&text(role, 15.0, "soft"));
    }
    let picture_area = vbox(10);
    col.append(&picture_area);
    let (name, kind, role) = (name.to_string(), kind.to_string(), role.to_string());
    let fill: Rc<dyn Fn()> = {
        let (area, name, kind, changed) = (picture_area.clone(), name.clone(), kind.clone(), changed.clone());
        Rc::new(move || fill_picture(&area, case_id, &name, &kind, changed.clone()))
    };
    // fill_picture needs to call itself again after changes; it takes the area and redraws.
    fill();

    // Finder.
    let finder = vbox(10);
    finder.append(&section_title(&t("subject.finder.title"), None));
    let query = entry("", &t("subject.search.accessibleName"));
    query.set_text(&name);
    query.set_size_request(260, -1);
    let note = text("", 13.0, "muted");
    note.set_visible(false);
    let results = pane::flow(8, &[]);
    let busy = Rc::new(Cell::new(false));
    let c = core::case(case_id).unwrap_or_default();
    let context = format!("{} {} {}", c.draft.title, c.draft.summary, role);
    let search: Rc<dyn Fn()> = {
        let (query, note, results, busy, kind, name, role, fill, changed) =
            (query.clone(), note.clone(), results.clone(), busy.clone(), kind.clone(), name.clone(), role.clone(), fill.clone(), changed.clone());
        Rc::new(move || {
            if busy.get() {
                return;
            }
            busy.set(true);
            results.clear();
            let openverse = if kind == "person" { String::new() } else { t("subject.search.openversePart") };
            note.set_text(&tf("subject.search.searching", &[("openverse", &openverse)]));
            note.set_visible(true);
            let q = query.text().to_string();
            let (kind2, ctx2) = (kind.clone(), context.clone());
            let low = name.to_lowercase();
            let mentioning: Vec<i64> = cited(&c)
                .into_iter()
                .filter(|s| {
                    let a = source(*s);
                    format!("{} {}", a.title, a.body).to_lowercase().contains(&low)
                })
                .take(3)
                .collect();
            let (note, results, busy, name, kind, role, fill, changed) = (note.clone(), results.clone(), busy.clone(), name.clone(), kind.clone(), role.clone(), fill.clone(), changed.clone());
            spawn(async move {
                let r = shell::background(move || {
                    let cancel = Cancel::new();
                    let (mut pics, problems) = core::pictures(&q, &kind2, &ctx2, &cancel)?;
                    for s in mentioning {
                        if let Some(p) = core::lead_image(s, &cancel) {
                            pics.push(p);
                        }
                    }
                    Ok::<_, String>((pics, problems))
                })
                .await
                .unwrap_or_else(|| Err("stopped".into()));
                busy.set(false);
                match r {
                    Ok((pics, problems)) => {
                        if pics.is_empty() {
                            note.set_text(&match problems.first() {
                                Some(p) => tf("subject.search.busy", &[("problem", p)]),
                                None => t("subject.search.nothing"),
                            });
                        } else {
                            note.set_text(&t("subject.search.found"));
                            for p in pics {
                                results.add(&thumbnail(&p, case_id, &name, &kind, &role, note.clone(), fill.clone(), changed.clone()));
                            }
                        }
                    }
                    Err(e) => note.set_text(&tf("subject.search.failed", &[("error", &e)])),
                }
            });
        })
    };
    {
        let s = search.clone();
        query.connect_activate(move |_| s());
    }
    let s2 = search.clone();
    let choose = {
        let (note, name, kind, role, fill, changed) = (note.clone(), name.clone(), kind.clone(), role.clone(), fill.clone(), changed.clone());
        act(&t("subject.chooseFile"), false, Some(G::OpenFile), move || {
            let (note, name, kind, role, fill, changed) = (note.clone(), name.clone(), kind.clone(), role.clone(), fill.clone(), changed.clone());
            spawn(async move {
                let files = pick_files([".png", ".jpg", ".jpeg", ".gif", ".webp"].iter().map(|s| s.to_string()).collect(), false).await;
                let Some(path) = files.into_iter().next() else { return };
                let bytes = std::fs::read(&path).unwrap_or_default();
                if !is_picture(&bytes) {
                    note.set_text(&t("subject.notAPicture"));
                    note.set_visible(true);
                    return;
                }
                let r = (|| {
                    let kept = core::keep_picture(&path)?;
                    ensure_figure(case_id, &name, &kind, &role)?;
                    let p = Picture { credit: t("subject.addedByEditor"), ..Default::default() };
                    core::set_picture(case_id, &name, &kept, Some(&p), true)
                })();
                match r {
                    Ok(()) => {
                        note.set_text(&t("subject.pinned"));
                        changed.set(true);
                        fill();
                    }
                    Err(e) => note.set_text(&tf("subject.saveFailed", &[("error", &e)])),
                }
                note.set_visible(true);
            });
        })
    };
    let buttons = row(8, &[act(&t("subject.search"), true, Some(G::Search), move || s2()).upcast(), choose.upcast()]);
    finder.append(&split(&query, &buttons, 8));
    finder.append(&note);
    finder.append(&results);
    col.append(&finder);

    if kind != "person" {
        let (name2, changed2) = (name.clone(), changed.clone());
        let rm = act(&t("subject.removeFromBoard"), false, Some(G::Delete), move || {
            shell::try_(|| core::remove_figure(case_id, &name2));
            changed2.set(true);
            if let Some(d) = closer.borrow().clone() {
                d.finish(false);
            }
        });
        rm.set_halign(gtk::Align::Start);
        col.append(&rm);
    }
    let has_picture = core::figures(case_id).iter().any(|f| f.name == name && f.has_picture());
    if !has_picture {
        glib::idle_add_local_once(move || search());
    }
    col.upcast()
}

fn ensure_figure(case_id: i64, name: &str, kind: &str, role: &str) -> Res<()> {
    if !core::figures(case_id).iter().any(|f| f.name == name) {
        core::add_figure(case_id, name, kind, role)?;
    }
    Ok(())
}

fn is_picture(b: &[u8]) -> bool {
    b.starts_with(&[0x89, b'P', b'N', b'G'])
        || b.starts_with(&[0xFF, 0xD8, 0xFF])
        || b.starts_with(b"GIF8")
        || (b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP")
}

fn fill_picture(area: &gtk::Box, case_id: i64, name: &str, kind: &str, changed: Rc<Cell<bool>>) {
    clear_box(area);
    let fig: Option<Figure> = core::figures(case_id).into_iter().find(|f| f.name == name);
    match fig.filter(|f| f.has_picture()) {
        Some(f) => {
            let pic = shell::media_picture(&f.file);
            pic.set_content_fit(gtk::ContentFit::Contain);
            pic.set_can_shrink(true);
            pic.set_halign(gtk::Align::Start);
            pic.set_size_request(-1, 320);
            set_name(&pic, &tf("subject.picture.accessibleName", &[("name", name)]));
            area.append(&pic);
            let credit: Vec<&str> = [f.credit.as_str(), f.license.as_str(), f.origin.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
            area.append(&text(&credit.join(" \u{00B7} "), 12.5, "soft").sel());
            if f.page.starts_with("http://") || f.page.starts_with("https://") {
                let page = f.page.clone();
                let b = act(&t("subject.imageSource"), false, Some(G::OpenInNewWindow), move || shell::open_url(&page));
                b.set_halign(gtk::Align::Start);
                area.append(&b);
            }
            let rf = {
                let (area, name, kind, changed) = (area.clone(), name.to_string(), kind.to_string(), changed.clone());
                move || fill_picture(&area, case_id, &name, &kind, changed.clone())
            };
            let rf = Rc::new(rf);
            let mut buttons: Vec<gtk::Widget> = Vec::new();
            if !f.confirmed {
                area.append(&text(&tf("subject.unconfirmed", &[("noun", &noun(kind))]), 13.0, "amber"));
                let (n, ch, rf) = (name.to_string(), changed.clone(), rf.clone());
                buttons.push(
                    act(&tf("subject.confirm", &[("noun", &noun(kind))]), true, Some(G::CheckMark), move || {
                        shell::try_(|| core::confirm_figure(case_id, &n));
                        ch.set(true);
                        rf();
                    })
                    .upcast(),
                );
            }
            let (n, ch) = (name.to_string(), changed.clone());
            buttons.push(
                act(&t("subject.removePicture"), false, Some(G::Delete), move || {
                    shell::try_(|| core::set_picture(case_id, &n, "", None, false));
                    ch.set(true);
                    rf();
                })
                .upcast(),
            );
            area.append(&row(8, &buttons));
        }
        None => area.append(&text(&t("subject.noPicture"), 14.0, "muted")),
    }
}

#[allow(clippy::too_many_arguments)]
fn thumbnail(p: &Picture, case_id: i64, name: &str, kind: &str, role: &str, note: gtk::Label, fill: Rc<dyn Fn()>, changed: Rc<Cell<bool>>) -> gtk::Widget {
    let img = gtk::Picture::new();
    img.set_content_fit(gtk::ContentFit::Cover);
    img.set_can_shrink(true);
    img.set_size_request(132, 98);
    let reference = p.license.to_lowercase().contains("rights reserved");
    let tag = if reference { text(&t("subject.referenceOnly"), 9.5, "amber") } else { text(&p.license, 9.5, "soft") }.lines(1);
    tag.set_max_width_chars(1);
    tag.set_size_request(132, -1);
    let col = column(4, &[img.clone().upcast(), tag.upcast()]);
    let b = gtk::Button::new();
    b.set_child(Some(&col));
    b.add_css_class("plain");
    add_dyn(&b, "& { padding: 3px; background-color: #17130F; border-radius: 4px; }");
    let credit_part = if p.credit.is_empty() { String::new() } else { tf("subject.thumb.tooltipCredit", &[("credit", &p.credit)]) };
    b.set_tooltip_text(Some(&tf("subject.thumb.tooltip", &[("title", &p.title), ("license", &p.license), ("creditPart", &credit_part), ("origin", &p.origin)])));
    set_name(&b, &tf("subject.usePicture.accessibleName", &[("title", &p.title)]));
    // Load the thumbnail.
    let url = if p.thumb.is_empty() { p.url.clone() } else { p.thumb.clone() };
    spawn(async move {
        let bytes = shell::background(move || core::fetch_bytes(&url, &Cancel::new())).await;
        if let Some(Ok(bytes)) = bytes {
            if let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) {
                img.set_paintable(Some(&tex));
            }
        }
    });
    let (p, name, kind, role) = (p.clone(), name.to_string(), kind.to_string(), role.to_string());
    b.connect_clicked(move |_| {
        let (p, name, kind, role, note, fill, changed) = (p.clone(), name.clone(), kind.clone(), role.clone(), note.clone(), fill.clone(), changed.clone());
        note.set_text(&t("subject.saving"));
        spawn(async move {
            let p2 = p.clone();
            let r = shell::background(move || core::download_picture(&p2, &Cancel::new())).await.unwrap_or_else(|| Err("stopped".into()));
            let r = r.and_then(|path| {
                ensure_figure(case_id, &name, &kind, &role)?;
                core::set_picture(case_id, &name, &path, Some(&p), true)
            });
            match r {
                Ok(()) => {
                    note.set_text(&t("subject.pinned"));
                    changed.set(true);
                    fill();
                }
                Err(e) => note.set_text(&tf("subject.saveFailed", &[("error", &e)])),
            }
        });
    });
    b.upcast()
}

/// The Add to the board dialog (toolbar Add subject).
pub fn add_subject(case_id: i64) {
    spawn(async move {
        let name = entry(&t("addSubject.name.placeholder"), &t("addSubject.name.header"));
        let kinds = ["person", "organization", "place", "thing", "event"];
        let items: Vec<String> = kinds.iter().map(|k| kind_name(k)).collect();
        let pick = Rc::new(Cell::new(0usize));
        let p2 = pick.clone();
        let kind = combo(&items, 0, 200, &t("addSubject.kind.header"), move |i| p2.set(i));
        let role = entry(&t("addSubject.role.placeholder"), &t("addSubject.role.header"));
        let col = column(
            12,
            &[
                with_header(&t("addSubject.name.header"), &name).upcast(),
                with_header(&t("addSubject.kind.header"), &kind).upcast(),
                with_header(&t("addSubject.role.header"), &role).upcast(),
            ],
        );
        let d = dialogs::new(&t("addSubject.title"), &col, Some(&t("addSubject.primary")), &t("addSubject.close"), dialogs::Default::Primary, 548);
        if !d.run().await {
            return;
        }
        let n = name.text().trim().to_string();
        if n.is_empty() {
            return;
        }
        let k = kinds[pick.get()];
        let r = role.text().trim().to_string();
        let ok = (|| {
            core::add_figure(case_id, &n, k, &r)?;
            if k == "person" {
                if let Some(c) = core::case(case_id) {
                    if !c.meta.people.iter().any(|p| p.name.to_lowercase() == n.to_lowercase()) {
                        let mut meta = c.meta.clone();
                        meta.people.push(core::Person { name: n.clone(), role: r.clone(), legal: "pending".into() });
                        core::save_meta(case_id, &meta)?;
                    }
                }
            }
            Ok::<_, String>(())
        })();
        match ok {
            Ok(()) => {
                shell::draw();
                evidence(case_id, format!("{}{}", if k == "person" { "p" } else { "f" }, n));
            }
            Err(e) => shell::fail(&e),
        }
    });
}
