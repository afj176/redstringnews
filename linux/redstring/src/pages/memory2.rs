//! Memory, continued (spec/ui.md 8.10–8.13): Collections tab, export panel and dialog,
//! Safekeeping tab, Bring in files.

use super::*;
use crate::core::{self, Kept};
use crate::dialogs;
use crate::fmt;
use crate::pages::memory::{open_fact, open_source, st};
use crate::pane;
use crate::shared::{t, tf};
use crate::shell::{self, Section, Severity};
use crate::theme::*;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

fn redraw() {
    shell::draw();
}

// ---- Collections (8.10) ----------------------------------------------------------------

pub fn collections_tab() -> gtk::Widget {
    let cols = core::collections();
    let cases = core::cases();
    if cols.is_empty() && cases.is_empty() {
        return empty(G::Library, &t("collections.empty.title"), &t("collections.empty.body"), &[act(&t("collections.searchMemory"), true, None, search_tab).upcast()]).upcast();
    }
    let mut chosen = st(|s| s.collection);
    let exists = if chosen > 0 { cols.iter().any(|c| c.id == chosen) } else { cases.iter().any(|c| c.id == -chosen) };
    if !exists {
        chosen = 0;
    }
    if chosen == 0 {
        chosen = cols.first().map(|c| c.id).unwrap_or_else(|| -cases[0].id);
    }
    st(|s| s.collection = chosen);

    // Nav.
    let nav = vbox(6);
    nav.append(&label(&t("collections.yours"), "muted", 11.0));
    let mut picker_items: Vec<(i64, String)> = Vec::new();
    for c in &cols {
        nav.append(&coll_tile(c.id, &c.name, c.count, chosen));
        picker_items.push((c.id, c.name.clone()));
    }
    let new_b = act(&t("collections.new"), false, Some(G::Add), || {
        spawn(async {
            let name = dialogs::ask_text(&t("collections.new.dialogTitle"), &t("collections.name.header"), "").await;
            if name.is_empty() {
                return;
            }
            match core::create_collection(&name) {
                Ok(id) => {
                    st(|s| s.collection = id);
                    redraw();
                }
                Err(e) => shell::fail(&e),
            }
        });
    });
    new_b.set_halign(gtk::Align::Start);
    nav.append(&new_b);
    if !cases.is_empty() {
        nav.append(&spacer(8));
        nav.append(&label(&t("collections.perCase"), "muted", 11.0));
        for c in &cases {
            let name = tf("collections.caseItem", &[("id000", &fmt::id000(c.id)), ("title30", &fmt::clip(&c.draft.title, 30))]);
            nav.append(&coll_tile(-c.id, &name, core::case_sources(c.id).len() as i64, chosen));
            picker_items.push((-c.id, name));
        }
    }
    nav.set_size_request(250, -1);
    let nav_col = pane::clamp_min(&nav, 250, 250);
    nav_col.set_hexpand(false);

    // Main.
    let main = vbox(10);
    let mut export_items: Vec<(String, i64, String)> = Vec::new();
    let title;
    if chosen > 0 {
        let c = cols.iter().find(|c| c.id == chosen).unwrap();
        title = c.name.clone();
        let (id, name) = (c.id, c.name.clone());
        let rename = icon_button(G::Rename, &t("collections.rename"), move || {
            let name = name.clone();
            spawn(async move {
                let n = dialogs::ask_text(&t("collections.rename.dialogTitle"), &t("collections.name.header"), &name).await;
                if !n.is_empty() {
                    shell::try_(|| core::rename_collection(id, &n));
                    redraw();
                }
            });
        });
        let name = c.name.clone();
        let delete = icon_button(G::Delete, &t("collections.delete"), move || {
            let name = name.clone();
            spawn(async move {
                if dialogs::confirm(&tf("collections.delete.confirm.title", &[("title", &name)]), &t("collections.delete.confirm.body"), &t("collections.delete.confirm.yes")).await {
                    shell::try_(|| core::delete_collection(id));
                    st(|s| s.collection = 0);
                    redraw();
                }
            });
        });
        main.append(&section_title(&title, Some(row(6, &[rename.upcast(), delete.upcast()]).upcast())));
        let items = core::items(id);
        if items.is_empty() {
            main.append(&empty(G::Library, &t("collections.nothingHere.title"), &t("collections.nothingHere.body"), &[act(&t("collections.searchMemory"), false, None, search_tab).upcast()]));
        }
        let n = items.len();
        for (i, k) in items.iter().enumerate() {
            export_items.push((k.kind.clone(), k.reference, k.note.clone()));
            main.append(&item_card(k, Some((i == 0, i + 1 == n))));
        }
    } else {
        let case_id = -chosen;
        let c = cases.iter().find(|c| c.id == case_id).unwrap();
        title = tf("collections.caseTitle", &[("id000", &fmt::id000(c.id)), ("title", &c.draft.title)]);
        main.append(&section_title(&title, None));
        let sources = core::case_sources(case_id);
        let links: Vec<core::Link> = core::links(case_id).into_iter().filter(|l| l.status == "accepted").collect();
        if sources.is_empty() && links.is_empty() {
            main.append(&text(&t("collections.caseNoSources"), 13.0, "muted"));
        }
        for s in sources {
            let k = Kept { kind: "source".into(), reference: s, ..Default::default() };
            export_items.push(("source".into(), s, String::new()));
            main.append(&item_card(&k, None));
        }
        for l in links {
            let k = Kept { kind: "link".into(), reference: l.id, ..Default::default() };
            export_items.push(("link".into(), l.id, String::new()));
            main.append(&link_item(&l));
            let _ = k;
        }
    }
    let panel = export_panel(&title, export_items, None);
    let body = pane::main_side(&main, &panel, 360, false);
    body.set_hexpand(true);
    let grid = hbox(20);
    grid.append(&nav_col);
    grid.append(&body);
    // Narrow: a combo instead of the nav.
    let ids: Vec<i64> = picker_items.iter().map(|p| p.0).collect();
    let names: Vec<String> = picker_items.iter().map(|p| p.1.clone()).collect();
    let cur = ids.iter().position(|i| *i == chosen).unwrap_or(0);
    let picker = combo(&names, cur, 260, &t("collections.picker.header"), move |i| {
        if let Some(id) = ids.get(i) {
            let id = *id;
            st(|s| s.collection = id);
            gtk::glib::idle_add_local_once(redraw);
        }
    });
    let picker_box = with_header(&t("collections.picker.header"), &picker);
    picker_box.set_visible(false);
    let outer = vbox(12);
    outer.append(&picker_box);
    outer.append(&grid);
    let nav2 = nav_col.clone();
    pane::watch(&outer, move |w| {
        let narrow = w < 900;
        nav2.set_visible(!narrow);
        picker_box.set_visible(narrow);
    })
    .upcast()
}

fn search_tab() {
    st(|s| s.tab = 0);
    redraw();
}

fn coll_tile(id: i64, name: &str, count: i64, chosen: i64) -> gtk::Widget {
    let on = id == chosen;
    let inner = split(&text(name, 14.0, if on { "ink" } else { "soft" }).lines(1), &label(&count.to_string(), "muted", 11.0).nowrap(), 8);
    let b = tile(&inner, &tf("collections.tile.accessibleName", &[("name", name), ("count", &count.to_string())]), if on { Some(SELECTED_SOFT) } else { None }, move || {
        st(|s| s.collection = id);
        redraw();
    });
    tile_pad(&b, 12, 9, 12, 9);
    b.upcast()
}

/// OpenThing: Search tab; party → party file; source/passage/fact → reading pane.
fn open_thing(kind: &str, id: i64) {
    match kind {
        "party" => {
            st(|s| {
                s.tab = 0;
                s.party = id;
                s.party_filter = "all".into();
            });
            shell::go(Section::Memory);
        }
        "source" => open_source(id),
        "fact" => {
            if let Some(f) = core::fact(id) {
                open_fact(&f);
            }
        }
        "passage" => {
            if let Some((article, _, text_)) = core::passage(id) {
                let title = core::article(article).map(|a| a.title).unwrap_or_default();
                let h = core::Hit { kind: "passage".into(), id, source: article, title, text: text_, date: String::new(), score: 0.0 };
                st(|s| {
                    s.tab = 0;
                    s.party = 0;
                    s.picked = Some(h);
                });
                shell::go(Section::Memory);
            }
        }
        _ => {}
    }
}

/// (kind text, title, cite, tone) for an item, or None when it is gone.
fn describe(kind: &str, id: i64) -> Option<(String, String, String, &'static str)> {
    match kind {
        "source" => {
            let a = core::article(id)?;
            let kl = t(&format!("sourceKind.{}", core::source_kind(id)));
            let kl = kl.strip_suffix('s').map(|s| s.to_string()).unwrap_or(kl);
            let when = if a.date.is_empty() { t("reading.undated") } else { fmt::ago(&a.date) };
            Some((kl, a.title.clone(), tf("collections.cite.source", &[("domain", &a.domain()), ("when", &when)]), "green"))
        }
        "passage" => {
            let (article, n, text_) = core::passage(id)?;
            let a = core::article(article).unwrap_or_default();
            let collapsed = text_.split_whitespace().collect::<Vec<_>>().join(" ");
            Some((
                t("collections.kind.passage"),
                format!("\u{201C}{}\u{201D}", fmt::clip(&collapsed, 260)),
                tf("collections.cite.passage", &[("title", &a.title), ("domain", &a.domain()), ("n", &n.to_string())]),
                "soft",
            ))
        }
        "fact" => {
            let f = core::fact(id)?;
            let k = match f.status.as_str() {
                "record" => t("collections.kind.factRecord"),
                "accepted" => t("collections.kind.factChecked"),
                _ => t("collections.kind.fact"),
            };
            let domain = core::article(f.source).map(|a| a.domain()).unwrap_or_default();
            Some((k, f.sentence(), tf("collections.cite.fact", &[("quote160", &fmt::clip(&f.quote, 160)), ("domain", &domain)]), "blue"))
        }
        "party" => {
            let p = core::party(id)?;
            Some((t("collections.kind.party"), p.name.clone(), tf("collections.cite.party", &[("facts", &p.facts.to_string()), ("sources", &p.sources.to_string())]), "red"))
        }
        _ => None,
    }
}

/// Item card; `editable` = Some((first, last)) for the editor's collections.
fn item_card(k: &Kept, editable: Option<(bool, bool)>) -> gtk::Widget {
    let Some((kind_text, title, cite, tone)) = describe(&k.kind, k.reference) else {
        let id = k.id;
        let rm = act(&t("collections.remove"), false, None, move || {
            core::remove_item(id);
            redraw();
        });
        return card(&split(&text(&t("collections.itemGone"), 13.0, "muted"), &rm, 12), 12).upcast();
    };
    let col = vbox(5);
    col.append(&label(&kind_text, tone, 11.0));
    col.append(&text(&title, 15.0, "ink").sel());
    col.append(&text(&cite, 12.5, "muted").lines(2));
    let (kind, reference, id) = (k.kind.clone(), k.reference, k.id);
    let tools: gtk::Widget = match editable {
        Some((first, last)) => {
            let (area, tv) = textarea(&t("collections.item.notePlaceholder"), 0, &tf("collections.item.note.accessibleName", &[("title", &title)]));
            tv.buffer().set_text(&k.note);
            add_dyn(&tv, &format!("& text {{ color: {}; }}", css("amber")));
            let saved = Rc::new(RefCell::new(k.note.trim().to_string()));
            let focus = gtk::EventControllerFocus::new();
            let tv2 = tv.clone();
            focus.connect_leave(move |_| {
                let now = buffer_text(&tv2).trim().to_string();
                if *saved.borrow() != now {
                    core::note_item(id, &now);
                    *saved.borrow_mut() = now;
                }
            });
            tv.add_controller(focus);
            col.append(&area);
            let up = icon_button(G::ChevronUp, &t("collections.item.moveUp"), move || {
                core::move_item(id, -1);
                redraw();
            });
            up.set_sensitive(!first);
            let down = icon_button(G::ChevronDown, &t("collections.item.moveDown"), move || {
                core::move_item(id, 1);
                redraw();
            });
            down.set_sensitive(!last);
            let open = icon_button(G::OpenInNewWindow, &t("collections.item.open"), move || open_thing(&kind, reference));
            let rm = icon_button(G::Cancel, &t("collections.item.remove"), move || {
                core::remove_item(id);
                redraw();
            });
            row(4, &[up.upcast(), down.upcast(), open.upcast(), rm.upcast()]).upcast()
        }
        None => icon_button(G::OpenInNewWindow, &t("collections.item.open"), move || open_thing(&kind, reference)).upcast(),
    };
    tools.set_valign(gtk::Align::Start);
    spine(&split(&col, &tools, 12), tone).upcast()
}

fn link_item(l: &core::Link) -> gtk::Widget {
    let col = column(
        5,
        &[
            label(&t("collections.kind.link"), "amber", 11.0).upcast(),
            text(&l.title, 15.0, "ink").sel().upcast(),
            text(&l.detail, 12.5, "muted").lines(2).upcast(),
        ],
    );
    let case_id = l.case_id;
    let open = icon_button(G::OpenInNewWindow, &t("collections.item.open"), move || shell::open_case(case_id));
    open.set_valign(gtk::Align::Start);
    spine(&split(&col, &open, 12), "amber").upcast()
}

// ---- export panel and dialog (8.11) ----------------------------------------------------

/// The "Take it out as" panel. `on_saved` runs after a successful save.
pub fn export_panel(title: &str, items: Vec<(String, i64, String)>, on_saved: Option<Rc<dyn Fn()>>) -> gtk::Widget {
    let formats = core::export_formats();
    let col = vbox(12);
    col.append(&head(&t("export.heading"), 20.0, "ink"));
    let format = st(|s| s.format).min(formats.len().saturating_sub(1));
    let opts = st(|s| s.options.clone());
    let what = text("", 12.5, "soft");
    let counts = text("", 12.5, "muted");
    let preview = text("", 12.0, "soft").sel();
    let mut f = Font::new(Fam::Mono, 12.0);
    f.weight = 400;
    style(&preview, &f, Some("soft"));
    let save = act("", true, Some(G::Save), || {});
    let source_text = checkbox(&t("export.include.sourceText"), opts.source_text, |_| {});
    let trusted = checkbox(&t("export.include.trusted"), opts.trusted_only, |_| {});
    let confidential = checkbox(&t("export.include.confidential"), opts.confidential, |_| {});
    let bundle: Rc<RefCell<Option<core::Bundle>>> = Rc::new(RefCell::new(None));
    let (title, items) = (title.to_string(), Rc::new(items));
    let refresh: Rc<dyn Fn()> = {
        let (formats, what, counts, preview, save, bundle, title, items, source_text) =
            (formats.clone(), what.clone(), counts.clone(), preview.clone(), save.clone(), bundle.clone(), title.clone(), items.clone(), source_text.clone());
        Rc::new(move || {
            let (fi, o) = st(|s| (s.format, s.options.clone()));
            let (key, ext) = formats[fi.min(formats.len() - 1)].clone();
            what.set_text(&t(&format!("export.format.{key}.what")));
            source_text.set_sensitive(key == "pack");
            let name = t(&format!("export.format.{key}.name"));
            if let Some(l) = save.child().and_then(|c| c.last_child()).and_downcast::<gtk::Label>() {
                l.set_text(&tf("export.saveFormat", &[("nameLower", &name.to_lowercase()), ("extension", &ext)]));
            }
            match core::export_gather(&title, &items, &o) {
                Ok(b) => {
                    let mut c = tf("export.counts", &[("facts", &b.facts.to_string()), ("sources", &b.sources.to_string()), ("parties", &b.parties.to_string())]);
                    if b.left_out > 0 {
                        c.push_str(&tf("export.countsLeftOut", &[("n", &b.left_out.to_string())]));
                    }
                    counts.set_text(&c);
                    save.set_sensitive(b.facts + b.sources + b.parties > 0);
                    match core::export_preview(&b, &key) {
                        Ok(p) => {
                            // Windows: l[..110] + "…" (110 UTF-16 units, then one ellipsis), then TrimEnd.
                            let lines: Vec<String> = p.split('\n').take(10).map(|l| fmt::cut(l, 110)).collect();
                            preview.set_text(lines.join("\n").trim_end());
                        }
                        Err(e) => preview.set_text(&e),
                    }
                    *bundle.borrow_mut() = Some(b);
                }
                Err(e) => {
                    preview.set_text(&e);
                    save.set_sensitive(false);
                    *bundle.borrow_mut() = None;
                }
            }
        })
    };
    // Radio group: WinUI lays MaxColumns=2 out as one column at this width (screenshot col1).
    let mut radios: Vec<gtk::Widget> = Vec::new();
    let mut group: Option<gtk::CheckButton> = None;
    for (i, (key, ext)) in formats.iter().enumerate() {
        let r = gtk::CheckButton::with_label(&format!("{} ({ext})", t(&format!("export.format.{key}.name"))));
        if let Some(g) = &group {
            r.set_group(Some(g));
        } else {
            group = Some(r.clone());
        }
        r.set_active(i == format);
        let rf = refresh.clone();
        r.connect_toggled(move |r| {
            if r.is_active() {
                st(|s| s.format = i);
                rf();
            }
        });
        radios.push(r.upcast());
    }
    let radio_grid = pane::columns(|_, _| 1, 12, 8, true, &radios);
    set_name(&radio_grid, &t("export.format.accessibleName"));
    col.append(&radio_grid);
    col.append(&what);
    {
        let rf = refresh.clone();
        source_text.connect_toggled(move |c| {
            st(|s| s.options.source_text = c.is_active());
            rf();
        });
        let rf = refresh.clone();
        trusted.connect_toggled(move |c| {
            st(|s| s.options.trusted_only = c.is_active());
            rf();
        });
        let rf = refresh.clone();
        confidential.connect_toggled(move |c| {
            st(|s| s.options.confidential = c.is_active());
            rf();
        });
    }
    col.append(&column(6, &[label(&t("export.include"), "muted", 11.0).upcast(), source_text.upcast(), trusted.upcast(), confidential.upcast()]));
    col.append(&counts);
    let pv = vbox(0);
    pv.append(&preview);
    add_dyn(&pv, &format!("& {{ background-color: #110F0D; border: 1px solid {}; border-radius: 6px; padding: 12px; }}", css("edge")));
    col.append(&pv);
    save.set_halign(gtk::Align::Start);
    {
        let (bundle, formats, title) = (bundle.clone(), formats.clone(), title.clone());
        save.connect_clicked(move |_| {
            let Some(b) = bundle.borrow().clone() else { return };
            let fi = st(|s| s.format).min(formats.len() - 1);
            let (key, ext) = formats[fi].clone();
            let name = t(&format!("export.format.{key}.name"));
            let safe = core::safe_name(&title);
            let suggested = if key == "pack" { tf("export.suggestedNamePack", &[("title", &safe)]) } else { tf("export.suggestedName", &[("title", &safe)]) };
            let on_saved = on_saved.clone();
            spawn(async move {
                let Some(path) = pick_save(suggested, name.clone(), ext).await else { return };
                let o = st(|s| s.options.clone());
                shell::work(move |ctx| async move {
                    let p2 = path.clone();
                    ctx.bg(move |_, _| core::export_write(&b, &key, &p2, &o)).await?;
                    guide::did("export");
                    let shown = path.to_string_lossy().to_string();
                    shell::notify(
                        &t("export.saved.title"),
                        &tf("export.saved.body", &[("name", &name), ("path", &shown)]),
                        Severity::Success,
                        Some((
                            t("export.saved.show"),
                            Rc::new(move || {
                                shell::close_toast();
                                shell::show_in_folder(&shown);
                            }),
                        )),
                    );
                    if let Some(f) = on_saved {
                        f();
                    }
                    Ok(())
                });
            });
        });
    }
    col.append(&save);
    col.append(&text(&t("export.footnote"), 12.0, "muted"));
    refresh();
    card(&col, 18).upcast()
}

/// Export dialog (from the tray / party file).
pub fn export_dialog(title: &str, items: Vec<(String, i64, String)>) {
    let title = title.to_string();
    spawn(async move {
        let closer: Rc<RefCell<Option<Rc<dialogs::Dialog>>>> = Rc::new(RefCell::new(None));
        let c2 = closer.clone();
        let panel = export_panel(&title, items, Some(Rc::new(move || {
            if let Some(d) = c2.borrow().clone() {
                d.finish(false);
            }
        })));
        let d = dialogs::new(&tf("export.dialog.title", &[("title60", &fmt::clip(&title, 60))]), &panel, None, &t("export.dialog.close"), dialogs::Default::Close, 720);
        *closer.borrow_mut() = Some(d.clone());
        d.run().await;
        *closer.borrow_mut() = None;
    });
}

// ---- Safekeeping (8.12) ----------------------------------------------------------------

pub fn safekeeping_tab() -> gtk::Widget {
    // Lock.
    let lock = vbox(10);
    lock.append(&section_title(&t("safe.lock.title"), Some(act(&t("safe.lock.now"), false, Some(G::Lock), shell::lock).upcast())));
    lock.append(&text(&t("safe.lock.body"), 13.0, "muted"));
    let (tg, sw) = toggle(None, core::setting("lock") == "on", on_off(), &t("safe.lock.toggle"), |_| {});
    let lock_toggle = column(8, &[text(&t("safe.lock.toggle"), 14.0, "ink").upcast(), tg.upcast()]);
    sw.connect_active_notify(|s| {
        if s.is_active() && !core::authenticator_available() {
            shell::notify(&t("lock.notSetUp.title"), &t("lock.notSetUp.bodyToggle"), Severity::Warning, None);
            let s = s.clone();
            gtk::glib::idle_add_local_once(move || s.set_active(false));
            return;
        }
        core::set_setting("lock", if s.is_active() { "on" } else { "off" });
    });
    lock.append(&lock_toggle);

    // Encryption.
    let (encrypted, pending) = core::protection_state();
    let enc = vbox(10);
    enc.append(&section_title(&t("safe.encryption.title"), None));
    enc.append(&text(&t("safe.encryption.body"), 13.0, "muted"));
    let (msg, tone) = match pending {
        Some(true) => (t("safe.encryption.pendingOn"), "amber"),
        Some(false) => (t("safe.encryption.pendingOff"), "amber"),
        None if encrypted => (t("safe.encryption.on"), "green"),
        None => (t("safe.encryption.off"), "muted"),
    };
    enc.append(&row(8, &[dot(tone, 8).upcast(), text(&msg, 13.5, tone).upcast()]));
    let b = act(&t(if encrypted { "safe.encryption.turnOff" } else { "safe.encryption.turnOn" }), !encrypted && pending.is_none(), Some(G::Lock), move || {
        shell::try_(|| {
            core::protection_request(!encrypted)?;
            shell::toast(&t("safe.encryption.set.title"), &t("safe.encryption.set.body"));
            redraw();
            Ok(())
        })
    });
    let mut brow: Vec<gtk::Widget> = vec![b.upcast()];
    if pending.is_some() {
        brow.push(
            act(&t("safe.encryption.undo"), false, None, || {
                shell::try_(core::protection_cancel);
                redraw();
            })
            .upcast(),
        );
    }
    enc.append(&row(8, &brow));
    enc.append(&text(&t("safe.encryption.overwrite"), 12.0, "muted"));

    // Confidential.
    let conf = vbox(10);
    conf.append(&section_title(&t("safe.confidential.title"), None));
    conf.append(&text(&tf("safe.confidential.body", &[("n", &fmt::n0(core::holdings().confidential))]), 13.0, "muted"));

    // Backup.
    let backup = vbox(10);
    backup.append(&section_title(&t("safe.backup.title"), None));
    backup.append(&text(&t("safe.backup.body"), 13.0, "muted"));
    let create = act(&t("safe.backup.create"), true, Some(G::Download), || {
        let name = tf("safe.backup.suggestedName", &[("yyyy-MM-dd", &fmt::today())]);
        spawn(async move {
            let Some(path) = pick_save(name, t("safe.backup.fileType"), ".zip".into()).await else { return };
            shell::work(move |ctx| async move {
                let c = ctx.bg(move |cancel, r| core::backup_create(&path, r, cancel)).await?;
                core::set_setting("last-backup", &fmt::now_iso());
                guide::did("backup");
                ctx.report(&tf(
                    "safe.backup.done",
                    &[("sources", &fmt::n0(c.sources)), ("facts", &fmt::n0(c.facts)), ("cases", &c.cases.to_string()), ("bytes", &fmt::bytes(c.bytes))],
                ));
                redraw();
                Ok(())
            });
        });
    });
    let restore = act(&t("safe.backup.restore"), false, Some(G::UpdateRestore), || {
        spawn(async {
            let files = pick_files(vec![".zip".into()], false).await;
            let Some(path) = files.into_iter().next() else { return };
            let c = match core::backup_inspect(&path) {
                Ok(c) => c,
                Err(e) => {
                    shell::fail(&e);
                    return;
                }
            };
            let body = tf(
                "safe.backup.restore.confirm.body",
                &[("ago", &fmt::ago(&c.created)), ("sources", &fmt::n0(c.sources)), ("facts", &fmt::n0(c.facts)), ("cases", &c.cases.to_string())],
            );
            if dialogs::confirm(&t("safe.backup.restore.confirm.title"), &body, &t("safe.backup.restore.confirm.yes")).await {
                shell::try_(|| {
                    core::backup_stage(&path)?;
                    shell::toast(&t("safe.backup.restore.ready.title"), &t("safe.backup.restore.ready.body"));
                    redraw();
                    Ok(())
                });
            }
        });
    });
    backup.append(&pane::flow(8, &[create.upcast(), restore.upcast()]));
    let staged = core::backup_staged();
    let last = core::setting("last-backup");
    let note = if staged {
        text(&t("safe.backup.staged"), 12.5, "amber")
    } else if !last.is_empty() {
        text(&tf("safe.backup.last", &[("ago", &fmt::ago(&last))]), 12.5, "muted")
    } else {
        text(&t("safe.backup.none"), 12.5, "muted")
    };
    backup.append(&note);
    if staged {
        let b = act(&t("safe.backup.cancelRestore"), false, None, || {
            shell::try_(core::backup_unstage);
            redraw();
        });
        b.set_halign(gtk::Align::Start);
        backup.append(&b);
    }

    // Copies of cited pages.
    let copies = vbox(10);
    copies.append(&section_title(&t("safe.copies.title"), None));
    copies.append(&text(&t("safe.copies.body"), 13.0, "muted"));
    let (ctg, _) = toggle(Some(&t("safe.copies.toggle")), core::setting("keep-cited") != "off", on_off(), &t("safe.copies.toggle"), |on| {
        core::set_setting("keep-cited", if on { "on" } else { "off" });
    });
    copies.append(&ctg);

    let left = column(16, &[card(&lock, 16).upcast(), card(&enc, 16).upcast(), card(&conf, 16).upcast()]);
    let right = column(16, &[card(&backup, 16).upcast(), card(&copies, 16).upcast()]);
    pane::columns(|w, _| if w < 820 { 1 } else { 2 }, 16, 16, true, &[left.upcast(), right.upcast()]).upcast()
}

// ---- Bring in files (8.13) -------------------------------------------------------------

pub fn bring_in() {
    if shell::busy() {
        shell::busy_toast();
        return;
    }
    spawn(async {
        let paths: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let list = text(&t("bringIn.nothing"), 13.0, "muted");
        let show: Rc<dyn Fn()> = {
            let (paths, list) = (paths.clone(), list.clone());
            Rc::new(move || {
                let p = paths.borrow();
                if p.is_empty() {
                    list.set_text(&t("bringIn.nothing"));
                    return;
                }
                let mut s: Vec<String> = p.iter().take(8).map(|x| fmt::file_name(x)).collect::<Vec<_>>();
                let mut out = s.join("\n");
                if p.len() > 8 {
                    out.push_str(&tf("bringIn.more", &[("n", &(p.len() - 8).to_string())]));
                }
                s.clear();
                list.set_text(&out);
            })
        };
        let add_paths = {
            let (paths, show) = (paths.clone(), show.clone());
            Rc::new(move |v: Vec<std::path::PathBuf>| {
                {
                    let mut p = paths.borrow_mut();
                    for x in v {
                        let s = x.to_string_lossy().to_string();
                        if !p.contains(&s) {
                            p.push(s);
                        }
                    }
                }
                show();
            })
        };
        let ap = add_paths.clone();
        let files = act(&t("bringIn.chooseFiles"), false, Some(G::OpenFile), move || {
            let ap = ap.clone();
            spawn(async move {
                let v = pick_files(core::import_supported(), true).await;
                ap(v);
            });
        });
        let ap = add_paths.clone();
        let folder = act(&t("bringIn.chooseFolder"), false, Some(G::Folder), move || {
            let ap = ap.clone();
            spawn(async move {
                if let Some(p) = pick_folder().await {
                    ap(vec![p]);
                }
            });
        });
        let conf = checkbox(&t("bringIn.confidential"), true, |_| {});
        let col = column(
            12,
            &[
                text(&t("bringIn.body"), 13.5, "soft").upcast(),
                row(8, &[files.upcast(), folder.upcast()]).upcast(),
                list.upcast(),
                conf.clone().upcast(),
                text(&t("bringIn.formats"), 12.0, "muted").upcast(),
            ],
        );
        let d = dialogs::new(&t("bringIn.title"), &col, Some(&t("bringIn.primary")), &t("common.cancel"), dialogs::Default::Primary, 548);
        if !d.run().await {
            return;
        }
        let chosen = paths.borrow().clone();
        if chosen.is_empty() {
            return;
        }
        let confidential = conf.is_active();
        shell::work(move |ctx| async move {
            let total = chosen.len();
            let brought = ctx.bg(move |c, r| core::import_bring(&chosen, confidential, r, c)).await?;
            guide::did("files");
            let added = brought.iter().filter(|b| b.added).count();
            ctx.report(&tf("bringIn.report", &[("added", &added.to_string()), ("total", &total.to_string())]));
            st(|s| {
                s.tab = 0;
                s.query.clear();
                s.mode = "sources".into();
                s.picked = None;
            });
            if shell::app().section.get() == Section::Memory {
                redraw();
            }
            spawn(brought_dialog(brought));
            Ok(())
        });
    });
}

async fn brought_dialog(brought: Vec<core::Brought>) {
    let added = brought.iter().filter(|b| b.added).count();
    let col = vbox(8);
    col.append(&text(&tf("brought.summary", &[("added", &added.to_string()), ("notAdded", &(brought.len() - added).to_string())]), 14.0, "ink"));
    for b in brought.iter().take(60) {
        let tone = if b.added {
            "green"
        } else if b.source > 0 {
            "muted"
        } else {
            "amber"
        };
        let r = row(6, &[dot(tone, 8).upcast(), text(&fmt::file_name(&b.path), 13.5, "ink").lines(1).upcast()]);
        let mut kids: Vec<gtk::Widget> = vec![r.upcast()];
        if !b.note.is_empty() {
            kids.push(text(&b.note, 12.0, "muted").upcast());
        }
        col.append(&column(1, &kids));
    }
    let can_read = added > 0 && model_file().is_some();
    let d = if can_read {
        dialogs::new(&t("brought.title"), &col, Some(&t("brought.readFacts")), &t("brought.later"), dialogs::Default::Primary, 548)
    } else {
        dialogs::new(&t("brought.title"), &col, None, &t("brought.done"), dialogs::Default::Close, 548)
    };
    if d.run().await && can_read {
        let ids: Vec<i64> = brought.iter().filter(|b| b.added).map(|b| b.source).collect();
        shell::work(move |ctx| async move {
            let model = require_model()?;
            let m2 = model.clone();
            ctx.bg(move |c, r| core::models_ready(&m2, r, c).map(|_| ())).await?;
            let mut total = 0;
            let n = ids.len();
            for (i, id) in ids.into_iter().enumerate() {
                ctx.report(&tf("brought.reading", &[("i", &(i + 1).to_string()), ("n", &n.to_string())]));
                let m = model.clone();
                total += ctx.bg(move |c, _| core::facts_read(id, &m, c)).await?;
            }
            ctx.report(&tf("brought.result", &[("n", &total.to_string())]));
            redraw();
            Ok(())
        });
    }
}
