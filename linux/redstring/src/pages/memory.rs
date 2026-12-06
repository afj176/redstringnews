//! Memory (spec/ui.md 8): search, reading pane, fact lines and dialogs, party file. The
//! Collections and Safekeeping tabs, the export panel and Bring in files are in `memory2`.

use super::*;
use crate::core::{self, Fact, Hit, Narrow};
use crate::dialogs;
use crate::fmt;
use crate::pages::memory2;
use crate::pane;
use crate::shared::{t, tf};
use crate::shell::{self, job, Section, Severity};
use crate::theme::*;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

pub struct St {
    pub tab: usize,
    pub query: String,
    pub mode: String,
    pub sort: usize,
    pub narrow: Narrow,
    pub limit: usize,
    pub picked: Option<Hit>,
    pub party: i64,
    pub party_filter: String,
    pub chosen: Vec<(String, i64)>,
    pub collection: i64,
    pub format: usize,
    pub options: core::ExportOptions,
    pub vector: Option<Vec<f32>>,
    pub vector_query: String,
    pub indexing: bool,
}

impl Default for St {
    fn default() -> Self {
        St {
            tab: 0,
            query: String::new(),
            mode: "everything".into(),
            sort: 0,
            narrow: Narrow::default(),
            limit: 40,
            picked: None,
            party: 0,
            party_filter: "all".into(),
            chosen: Vec::new(),
            collection: 0,
            format: 0,
            options: core::ExportOptions { source_text: true, trusted_only: false, confidential: false },
            vector: None,
            vector_query: String::new(),
            indexing: false,
        }
    }
}

thread_local! {
    pub static ST: RefCell<St> = RefCell::new(St::default());
}

pub fn st<R>(f: impl FnOnce(&mut St) -> R) -> R {
    ST.with(|s| f(&mut s.borrow_mut()))
}

fn redraw() {
    shell::draw();
}

pub fn draw() -> gtk::Widget {
    let party = st(|s| s.party);
    if party > 0 {
        if let Some(_p) = core::party(party) {
            return party_file(party);
        }
        st(|s| s.party = 0);
    }
    let bring = act(&t("memory.bringIn"), true, Some(G::Import), memory2::bring_in);
    let title = page_title(&t("memory.title"), &t("memory.subtitle"), &[bring.upcast()]);
    let tab = st(|s| s.tab);
    let tabs = selector(&[(t("memory.tab.search"), None), (t("memory.tab.collections"), None), (t("memory.tab.safekeeping"), None), (tx("memory.tab.packs", "Packs"), None)], tab, |i| {
        st(|s| s.tab = i);
        redraw();
    });
    let body: gtk::Widget = match tab {
        1 => memory2::collections_tab(),
        2 => memory2::safekeeping_tab(),
        3 => super::packs::tab(),
        _ => search_tab(),
    };
    sheet(&[title.upcast(), tabs.upcast(), body]).upcast()
}

// ---- search (8.1) ----------------------------------------------------------------------

/// RunMemorySearch(text).
pub fn run_search(text_: &str) {
    let q = text_.trim().to_string();
    st(|s| {
        s.query = q.clone();
        s.picked = None;
        s.limit = 40;
        if s.mode == "everything" && q.is_empty() {
            s.sort = 0;
        }
    });
    let wants_vector = !q.is_empty() && st(|s| s.vector_query != q) && core::can_search_vectors() && core::holdings().embedded > 0;
    if wants_vector {
        let q2 = q.clone();
        spawn(async move {
            let v = shell::background(move || core::vectors_query(&q2, 10)).await.and_then(|r| r.ok());
            st(|s| {
                s.vector = v;
                s.vector_query = q.clone();
            });
            redraw();
        });
    } else {
        if q.is_empty() {
            st(|s| {
                s.vector = None;
                s.vector_query.clear();
            });
        }
        redraw();
    }
}

fn filters_set(n: &Narrow, sort: usize) -> bool {
    *n != Narrow::default() || sort != 0
}

fn kind_label_singular(kind: &str) -> String {
    let l = t(&format!("sourceKind.{kind}"));
    l.strip_suffix('s').map(|s| s.to_string()).unwrap_or(l)
}

fn search_tab() -> gtk::Widget {
    let (query, mode, sort, narrow, limit, picked, chosen, vector) =
        st(|s| (s.query.clone(), s.mode.clone(), s.sort, s.narrow.clone(), s.limit, s.picked.clone(), s.chosen.clone(), s.vector.clone()));
    let h = core::holdings();
    let col = vbox(14);

    // Head.
    let search = search_box(&t("memory.search.placeholder"), &t("memory.search.accessibleName"), &query, |s| run_search(&s));
    let watch = act(&t("memory.watch"), false, Some(G::RedEye), move || {
        let q = st(|s| s.query.clone());
        if q.is_empty() {
            shell::notify(&t("memory.watch.needQuery.title"), &t("memory.watch.needQuery.body"), Severity::Informational, None);
            return;
        }
        shell::try_(|| {
            core::add_watch(&q)?;
            shell::toast(&t("memory.watch.added.title"), &tf("memory.watch.added.body", &[("query", &q)]));
            redraw();
            Ok(())
        });
    });
    col.append(&split(&search, &watch, 8));

    // Mode tiles.
    let modes = [
        ("everything", h.sources + h.facts + h.parties),
        ("sources", h.sources),
        ("passages", h.passages),
        ("facts", h.facts),
        ("parties", h.parties),
    ];
    let mut tiles: Vec<gtk::Widget> = Vec::new();
    for (key, n) in modes {
        let on = mode == key;
        let lbl = t(&format!("memory.mode.{key}"));
        let c = column(0, &[text(&fmt::n0(n), 20.0, if on { "ink" } else { "soft" }).upcast(), label(&lbl, if on { "red" } else { "muted" }, 11.5).upcast()]);
        let b = tile(&c, &tf("memory.mode.accessibleName", &[("label", &lbl), ("n", &fmt::n0(n))]), if on { Some(SELECTED_SOFT) } else { None }, move || {
            st(|s| {
                s.mode = key.to_string();
                s.picked = None;
                s.limit = 40;
            });
            redraw();
        });
        b.set_size_request(124, -1);
        b.set_hexpand(false);
        b.set_halign(gtk::Align::Start);
        tiles.push(b.upcast());
    }
    col.append(&pane::flow(8, &tiles));

    if !chosen.is_empty() {
        col.append(&tray(&chosen, &query));
    }

    // Results.
    let mut hits = core::search(&query, if st(|s| s.vector_query == query) { vector.as_deref() } else { None }, &mode, &narrow, 400);
    if !query.trim().is_empty() && !core::guide_done().iter().any(|d| d == "search") {
        gtk::glib::idle_add_local_once(|| guide::did("search"));
    }
    match sort {
        1 => hits.sort_by_key(|h| std::cmp::Reverse(fmt::sort_date(&h.date).unwrap_or(i64::MIN))),
        2 => hits.sort_by_key(|h| fmt::sort_date(&h.date).unwrap_or(i64::MAX)),
        _ => {}
    }
    let list = vbox(12);
    list.append(&filters(&narrow, sort));
    if let Some(chart) = year_chart(&mode, narrow.year) {
        list.append(&chart);
    }
    let results = vbox(8);
    if hits.is_empty() {
        if h.sources == 0 {
            results.append(&empty(G::Library, &t("memory.empty.nothing.title"), &t("memory.empty.nothing.body"), &[act(&t("memory.bringIn"), true, None, memory2::bring_in).upcast()]));
        } else {
            let body = if filters_set(&narrow, sort) { t("memory.empty.noMatch.filtered") } else { t("memory.empty.noMatch.plain") };
            results.append(&empty(G::Search, &t("memory.empty.noMatch.title"), &body, &[act(&t("memory.clearFilters"), false, None, clear_filters).upcast()]));
        }
    } else {
        for hit in hits.iter().take(limit) {
            results.append(&hit_row(hit, picked.as_ref(), &chosen));
        }
        if hits.len() > limit {
            let more = hits.len() - limit;
            let b = act(&tf("memory.showMore", &[("n", &fmt::n0(more as i64))]), false, None, || {
                st(|s| s.limit += 40);
                redraw();
            });
            b.set_halign(gtk::Align::Start);
            results.append(&b);
        }
        if !query.is_empty() && h.passages > h.embedded {
            results.append(&text(&tf("memory.notIndexed", &[("n", &fmt::n0(h.passages - h.embedded))]), 12.0, "muted"));
        }
    }
    list.append(&results);
    let side = match &picked {
        Some(p) => reading_pane(p),
        None => side_column(),
    };
    col.append(&pane::main_side(&list, &side, 430, picked.is_some()));
    quiet_indexing(&h);
    col.upcast()
}

fn clear_filters() {
    st(|s| {
        s.narrow = Narrow::default();
        s.sort = 0;
        s.picked = None;
    });
    redraw();
}

/// Quiet indexing: one catch-up at a time while idle.
fn quiet_indexing(h: &core::Holdings) {
    if h.passages <= h.embedded || shell::busy() || core::setting("auto-index") == "off" || st(|s| s.indexing) {
        return;
    }
    st(|s| s.indexing = true);
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1500), || {
        if shell::busy() {
            st(|s| s.indexing = false);
            return;
        }
        spawn(async {
            let _ = shell::background(|| core::vectors_catch_up(Some(600), &|_| {}, &core::Cancel::new())).await;
            st(|s| s.indexing = false);
        });
    });
}

// ---- filters (8.2) and year chart (8.3) ------------------------------------------------

const KINDS: [&str; 7] = ["wire", "web", "reference", "record", "document", "paper", "file"];

fn filters(narrow: &Narrow, sort: usize) -> gtk::Widget {
    let mut kids: Vec<gtk::Widget> = Vec::new();
    let mut kinds = vec![t("memory.filter.kind.all")];
    kinds.extend(KINDS.iter().map(|k| t(&format!("sourceKind.{k}"))));
    let cur = KINDS.iter().position(|k| *k == narrow.kind).map(|i| i + 1).unwrap_or(0);
    kids.push(
        combo(&kinds, cur, 130, &t("memory.filter.kind.accessibleName"), |i| {
            st(|s| {
                s.narrow.kind = if i == 0 { String::new() } else { KINDS[i - 1].to_string() };
                s.picked = None;
            });
            gtk::glib::idle_add_local_once(redraw);
        })
        .upcast(),
    );
    let mut years: Vec<i32> = core::articles().iter().map(|a| core::year_of_date(&a.date)).filter(|y| *y > 1800).collect();
    if narrow.year > 0 {
        years.push(narrow.year);
    }
    years.sort_unstable_by(|a, b| b.cmp(a));
    years.dedup();
    let mut items = vec![t("memory.filter.year.any")];
    items.extend(years.iter().map(|y| y.to_string()));
    let cur = years.iter().position(|y| *y == narrow.year).map(|i| i + 1).unwrap_or(0);
    kids.push(
        combo(&items, cur, 130, &t("memory.filter.year.accessibleName"), move |i| {
            let y = if i == 0 { 0 } else { years[i - 1] };
            st(|s| {
                s.narrow.year = y;
                s.picked = None;
            });
            gtk::glib::idle_add_local_once(redraw);
        })
        .upcast(),
    );
    let cases = core::cases();
    let mut items = vec![t("memory.filter.case.any")];
    items.extend(cases.iter().map(|c| tf("memory.filter.case.item", &[("id000", &fmt::id000(c.id)), ("title34", &fmt::clip(&c.draft.title, 34))])));
    let ids: Vec<i64> = cases.iter().map(|c| c.id).collect();
    let cur = ids.iter().position(|i| *i == narrow.case_id).map(|i| i + 1).unwrap_or(0);
    kids.push(
        combo(&items, cur, 130, &t("memory.filter.case.accessibleName"), move |i| {
            let id = if i == 0 { 0 } else { ids[i - 1] };
            st(|s| {
                s.narrow.case_id = id;
                s.picked = None;
            });
            gtk::glib::idle_add_local_once(redraw);
        })
        .upcast(),
    );
    let orders = vec![t("memory.filter.order.best"), t("memory.filter.order.newest"), t("memory.filter.order.oldest")];
    kids.push(
        combo(&orders, sort, 130, &t("memory.filter.order.accessibleName"), |i| {
            st(|s| {
                s.sort = i;
                s.picked = None;
            });
            gtk::glib::idle_add_local_once(redraw);
        })
        .upcast(),
    );
    kids.push(
        checkbox(&t("memory.filter.trusted"), narrow.trusted, |v| {
            st(|s| {
                s.narrow.trusted = v;
                s.picked = None;
            });
            gtk::glib::idle_add_local_once(redraw);
        })
        .upcast(),
    );
    kids.push(
        checkbox(&t("memory.filter.confidential"), narrow.confidential, |v| {
            st(|s| {
                s.narrow.confidential = v;
                s.picked = None;
            });
            gtk::glib::idle_add_local_once(redraw);
        })
        .upcast(),
    );
    if filters_set(narrow, sort) {
        kids.push(act(&t("memory.clearFilters"), false, None, clear_filters).upcast());
    }
    pane::flow(10, &kids).upcast()
}

fn year_chart(mode: &str, chosen: i32) -> Option<gtk::Widget> {
    let facts_mode = mode == "facts";
    let now = fmt::current_year();
    let years: Vec<i32> = if facts_mode {
        core::all_facts().iter().map(|f| core::year_of_date(&f.date)).collect()
    } else {
        core::articles().iter().map(|a| core::year_of_date(&a.date)).collect()
    };
    let years: Vec<i32> = years.into_iter().filter(|y| *y > 1800 && *y <= now + 1).collect();
    let mut distinct = years.clone();
    distinct.sort_unstable();
    distinct.dedup();
    if distinct.len() < 2 {
        return None;
    }
    let max = *distinct.last().unwrap();
    let min = (*distinct.first().unwrap()).max(max - 29);
    let counts: Vec<(i32, i64)> = (min..=max).map(|y| (y, years.iter().filter(|x| **x == y).count() as i64)).collect();
    let peak = counts.iter().map(|c| c.1).max().unwrap_or(1).max(1);
    let caption = label(&t(if facts_mode { "memory.years.captionFacts" } else { "memory.years.captionSources" }), "muted", 11.0);
    let hint = if chosen > 0 { label(&tf("memory.years.showing", &[("year", &chosen.to_string())]), "red", 11.0) } else { label(&t("memory.years.hint"), "muted", 11.0) };
    let bars = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    bars.set_homogeneous(true);
    bars.set_size_request(-1, 64);
    let what = t(if facts_mode { "memory.years.facts" } else { "memory.years.sources" });
    for (y, n) in &counts {
        let (y, n) = (*y, *n);
        let bar = vbox(0);
        let hgt = if n == 0 { 2 } else { (54 * n / peak).max(4) as i32 };
        bar.set_size_request(-1, hgt);
        bar.set_valign(gtk::Align::End);
        bar.set_vexpand(true);
        let color = if y == chosen { css("red") } else if n == 0 { css("edge") } else { "#7A5A40".into() };
        add_dyn(&bar, &format!("& {{ background-color: {color}; border-radius: 2px 2px 0 0; }}"));
        let b = gtk::Button::new();
        b.set_child(Some(&bar));
        add_dyn(&b, "button& { background: transparent; border: none; padding: 0; min-height: 64px; } button&:hover { background-color: #262019; }");
        let tip = tf("memory.years.bar", &[("year", &y.to_string()), ("n", &n.to_string()), ("what", &what)]);
        b.set_tooltip_text(Some(&tip));
        set_name(&b, &tip);
        b.set_sensitive(n > 0);
        b.connect_clicked(move |_| {
            st(|s| {
                s.narrow.year = if s.narrow.year == y { 0 } else { y };
                s.picked = None;
            });
            redraw();
        });
        bars.append(&b);
    }
    let axis = split(&label(&counts[0].0.to_string(), "muted", 11.0), &label(&counts[counts.len() - 1].0.to_string(), "muted", 11.0).nowrap(), 12);
    Some(card(&column(6, &[split(&caption, &hint, 12).upcast(), bars.upcast(), axis.upcast()]), 12).upcast())
}

// ---- hit row (8.4) and tray (8.5) ------------------------------------------------------

fn hit_kind(kind: &str) -> (String, &'static str) {
    match kind {
        "party" => (t("memory.hit.party"), "red"),
        "fact" => (t("memory.hit.fact"), "blue"),
        "passage" => (t("memory.hit.passage"), "soft"),
        _ => (t("memory.hit.source"), "green"),
    }
}

fn hit_row(h: &Hit, picked: Option<&Hit>, chosen: &[(String, i64)]) -> gtk::Widget {
    let (lbl, tone) = hit_kind(&h.kind);
    let mut chips: Vec<gtk::Widget> = vec![chip(&lbl, tone, false).upcast()];
    if h.source > 0 && core::is_confidential(h.source) {
        chips.push(chip(&t("memory.hit.confidential"), "amber", true).upcast());
    }
    let col = vbox(4);
    col.append(&row(6, &chips));
    col.append(&text(&h.title, 15.0, "ink").lines(2));
    if !h.text.is_empty() {
        let s = if h.kind == "fact" { format!("\u{201C}{}\u{201D}", h.text) } else { h.text.clone() };
        col.append(&text(&s, 13.0, "soft").lines(3));
    }
    let mut meta: Vec<String> = Vec::new();
    if h.source > 0 {
        if let Some(a) = core::article(h.source) {
            meta.push(a.domain());
        }
    }
    if !h.date.is_empty() {
        meta.push(fmt::ago(&h.date));
    }
    if h.kind == "source" {
        meta.push(kind_label_singular(&core::source_kind(h.id)));
    }
    if !meta.is_empty() {
        col.append(&text(&meta.join(" \u{00B7} "), 12.0, "muted").lines(1));
    }
    let open = picked.map(|p| p.kind == h.kind && p.id == h.id).unwrap_or(false);
    let hc = h.clone();
    let tl = tile(&col, &tf("memory.hit.accessibleName", &[("label", &lbl), ("title", &h.title)]), if open { Some(OPEN_HIT) } else { None }, move || {
        let hc = hc.clone();
        st(|s| {
            if hc.kind == "party" {
                s.party = hc.id;
                s.party_filter = "all".into();
            } else {
                s.picked = Some(hc);
            }
        });
        if st(|s| s.party > 0) {
            shell::app().keep_scroll.set(false);
        }
        redraw();
    });
    tl.set_hexpand(true);
    let key = (h.kind.clone(), h.id);
    let on = chosen.contains(&key);
    let cb = checkbox("", on, move |v| {
        let key = key.clone();
        st(|s| {
            s.chosen.retain(|k| *k != key);
            if v {
                s.chosen.push(key);
            }
        });
        gtk::glib::idle_add_local_once(redraw);
    });
    set_name(&cb, &tf("memory.hit.choose.accessibleName", &[("title", &h.title)]));
    cb.set_valign(gtk::Align::Start);
    cb.set_margin_top(12);
    let r = hbox(8);
    r.append(&cb);
    r.append(&tl);
    r.upcast()
}

/// "New collection…" flow: asks for a name (default `suggest`), creates it and returns the id.
pub async fn new_collection(suggest: &str) -> Option<(i64, String)> {
    let name = dialogs::ask_text(&t("collections.new.dialogTitle"), &t("collections.name.header"), suggest).await;
    if name.is_empty() {
        return None;
    }
    match core::create_collection(&name) {
        Ok(id) => Some((id, name)),
        Err(e) => {
            shell::fail(&e);
            None
        }
    }
}

fn add_chosen(id: i64, name: &str) {
    let chosen = st(|s| s.chosen.clone());
    match core::add_to_collection(id, &chosen) {
        Ok(n) => {
            st(|s| s.chosen.clear());
            shell::notify(
                &t("memory.added.title"),
                &tf("memory.added.body", &[("n", &n.to_string()), ("name", name)]),
                Severity::Success,
                Some((
                    t("memory.added.open"),
                    Rc::new(move || {
                        shell::close_toast();
                        st(|s| {
                            s.tab = 1;
                            s.collection = id;
                            s.party = 0;
                        });
                        shell::go(Section::Memory);
                    }),
                )),
            );
            redraw();
        }
        Err(e) => shell::fail(&e),
    }
}

/// The chosen tray (8.5); also used in the party file.
pub fn tray(chosen: &[(String, i64)], query: &str) -> gtk::Widget {
    let left = row(10, &[glyph(G::Checkbox, 16, Some("red")).upcast(), text(&tf("memory.tray.chosen", &[("n", &chosen.len().to_string())]), 14.0, "ink").nowrap().upcast()]);
    let q = query.to_string();
    let add_coll = drop_down_button(&t("memory.tray.addToCollection"), None, move || {
        let mut v: Vec<MenuEntry> = Vec::new();
        let cols = core::collections();
        for c in &cols {
            let (id, name) = (c.id, c.name.clone());
            v.push(menu_item(&tf("memory.tray.collectionItem", &[("name", &c.name), ("count", &c.count.to_string())]), None, move || add_chosen(id, &name)));
        }
        if !cols.is_empty() {
            v.push(MenuEntry::Separator);
        }
        let q = q.clone();
        v.push(menu_item(&t("memory.tray.newCollection"), None, move || {
            let q = q.clone();
            spawn(async move {
                if let Some((id, name)) = new_collection(&q).await {
                    add_chosen(id, &name);
                }
            });
        }));
        v
    });
    let open_cases: Vec<core::CaseFile> = core::cases().into_iter().filter(|c| c.status != "Published").collect();
    let any_case = !open_cases.is_empty();
    let add_case = drop_down_button(&t("memory.tray.addToCase"), None, move || {
        core::cases()
            .into_iter()
            .filter(|c| c.status != "Published")
            .map(|c| {
                let id = c.id;
                menu_item(&tf("memory.tray.caseItem", &[("id000", &fmt::id000(c.id)), ("title48", &fmt::clip(&c.draft.title, 48))]), None, move || {
                    let chosen = st(|s| s.chosen.clone());
                    let sources = core::sources_of(&chosen);
                    shell::try_(|| {
                        let n = core::add_case_sources(id, &sources)?;
                        shell::notify(
                            &t("memory.tray.addedToCase.title"),
                            &tf("memory.tray.addedToCase.body", &[("n", &n.to_string()), ("id000", &fmt::id000(id))]),
                            Severity::Success,
                            Some((
                                t("memory.tray.openCase"),
                                Rc::new(move || {
                                    shell::close_toast();
                                    shell::open_case(id);
                                }),
                            )),
                        );
                        Ok(())
                    });
                })
            })
            .collect()
    });
    add_case.set_sensitive(any_case);
    let title = if query.is_empty() { t("memory.tray.takeOutDefaultTitle") } else { query.to_string() };
    let take = act(&t("memory.tray.takeOut"), true, Some(G::Export), move || {
        let items = st(|s| s.chosen.clone());
        memory2::export_dialog(&title, items.into_iter().map(|(k, i)| (k, i, String::new())).collect());
    });
    let clear = act(&t("memory.tray.clear"), false, None, || {
        st(|s| s.chosen.clear());
        redraw();
    });
    let right = pane::flow(8, &[add_coll.upcast(), add_case.upcast(), take.upcast(), clear.upcast()]);
    card(&split(&left, &right, 12), 12).upcast()
}

// ---- side column (8.6) -----------------------------------------------------------------

fn side_column() -> gtk::Widget {
    let col = vbox(14);
    let back = vbox(8);
    back.append(&section_title(&t("memory.side.backInPlay"), None));
    back.append(&text(&t("memory.side.backInPlay.body"), 12.5, "muted"));
    let list = core::resurfaced(5);
    if list.is_empty() {
        back.append(&text(&t("memory.side.backInPlay.empty"), 13.0, "soft"));
    }
    for r in list {
        let (case_id, source) = (r.case_id, r.fact.source);
        let add = act(&t("memory.side.addToCase"), false, None, move || {
            shell::try_(|| {
                core::add_case_sources(case_id, &[source])?;
                shell::toast(&t("memory.tray.addedToCase.title"), &tf("memory.side.addedToCase.body", &[("id000", &fmt::id000(case_id))]));
                redraw();
                Ok(())
            })
        });
        let f = r.fact.clone();
        let read = act(&t("memory.side.readIt"), false, None, move || open_fact(&f));
        let c = column(
            6,
            &[
                label(&tf("memory.side.backInPlay.case", &[("id000", &fmt::id000(r.case_id)), ("title40", &fmt::clip(&r.case_title, 40))]), "red", 11.0).upcast(),
                text(&r.fact.sentence(), 14.0, "ink").upcast(),
                text(&format!("\u{201C}{}\u{201D}", r.fact.quote), 12.5, "soft").lines(3).upcast(),
                text(&r.domain, 12.0, "muted").upcast(),
                pane::flow(6, &[add.upcast(), read.upcast()]).upcast(),
            ],
        );
        back.append(&card(&c, 12));
    }
    col.append(&back);
    let w = vbox(8);
    w.append(&section_title(&t("memory.side.watches"), None));
    let watches = core::watches();
    if watches.is_empty() {
        w.append(&text(&t("memory.side.watches.empty"), 13.0, "soft"));
    }
    for (wt, n) in watches {
        let right: gtk::Widget = if n > 0 { chip(&tf("memory.side.watch.new", &[("n", &n.to_string())]), "red", true).upcast() } else { label(&t("memory.side.watch.nothing"), "muted", 11.0).nowrap().upcast() };
        let inner = split(&text(&wt.query, 14.0, "ink").lines(1), &right, 8);
        let (id, q) = (wt.id, wt.query.clone());
        let tl = tile(&inner, &tf("memory.side.watch.accessibleName", &[("query", &wt.query), ("n", &n.to_string())]), None, move || {
            core::seen_watch(id);
            run_search(&q);
        });
        let q2 = wt.query.clone();
        let stop = icon_button(G::Cancel, &tf("memory.side.watch.stop", &[("query", &q2)]), move || {
            core::drop_watch(id);
            redraw();
        });
        w.append(&split(&tl, &stop, 6));
    }
    col.append(&w);
    col.upcast()
}

/// Opens a fact in the reading pane (Search tab).
pub fn open_fact(f: &Fact) {
    let h = Hit { kind: "fact".into(), id: f.id, source: f.source, title: f.sentence(), text: f.quote.clone(), date: f.date.clone(), score: 0.0 };
    st(|s| {
        s.party = 0;
        s.tab = 0;
        s.picked = Some(h);
    });
    shell::go(Section::Memory);
}

/// Opens a source in the reading pane (Search tab).
pub fn open_source(id: i64) {
    let Some(a) = core::article(id) else { return };
    let h = Hit { kind: "source".into(), id, source: id, title: a.title.clone(), text: String::new(), date: a.date.clone(), score: 0.0 };
    st(|s| {
        s.party = 0;
        s.tab = 0;
        s.picked = Some(h);
    });
    shell::go(Section::Memory);
}

// ---- reading pane (8.7) ----------------------------------------------------------------

fn close_pane() {
    st(|s| s.picked = None);
    redraw();
}

fn reading_pane(h: &Hit) -> gtk::Widget {
    let Some(a) = core::article(h.source) else {
        let c = split(&text(&t("reading.gone"), 14.0, "soft"), &icon_button(G::Cancel, &t("reading.close"), close_pane), 12);
        return card(&c, 16).upcast();
    };
    let col = vbox(12);
    let (lbl, tone) = hit_kind(&h.kind);
    let chips = row(6, &[chip(&lbl, tone, false).upcast(), chip(&kind_label_singular(&core::source_kind(a.id)), "muted", false).upcast()]);
    col.append(&split(&chips, &icon_button(G::Cancel, &t("reading.close"), close_pane), 12));
    col.append(&head(&h.title, 22.0, "ink").sel());
    let origin = core::origin_of(a.id);
    let when = if a.date.is_empty() { t("reading.undated") } else { fmt::ago(&a.date) };
    let origin_part = if origin.is_empty() { String::new() } else { format!(" \u{00B7} {origin}") };
    col.append(&text(&tf("reading.meta", &[("domain", &a.domain()), ("when", &when), ("origin", &origin_part)]), 12.5, "muted"));
    let query = st(|s| s.query.clone());
    let longer = fmt::utf16_len(&h.text) > fmt::utf16_len(&h.title) + 20 || h.kind == "fact";
    let kind_ok = h.kind == "passage" || h.kind == "fact" || (h.kind == "source" && !query.is_empty());
    if longer && kind_ok {
        let s = if h.kind == "fact" { format!("\u{201C}{}\u{201D}", h.text) } else { h.text.clone() };
        col.append(&spine(&text(&s, 14.0, "ink").sel(), if h.kind == "fact" { "blue" } else { "amber" }));
    } else {
        let body = fmt::cut(&a.body, 900);
        col.append(&text(&body, 13.5, "soft").sel());
    }
    let facts = core::facts_of_source(a.id);
    let fc = vbox(6);
    fc.append(&label(&tf("reading.factsFrom", &[("n", &facts.len().to_string())]), "muted", 11.0));
    if facts.is_empty() {
        fc.append(&text(&t("reading.noFacts"), 13.0, "muted"));
    }
    for f in facts.iter().take(8) {
        fc.append(&fact_line(f, true));
    }
    col.append(&fc);
    let using = core::cases_using(a.id);
    if !using.is_empty() {
        let mut kids: Vec<gtk::Widget> = vec![label(&t("reading.usedIn"), "muted", 11.0).nowrap().upcast()];
        for c in using {
            let id = c.id;
            kids.push(act(&fmt::rsn(c.id), false, None, move || shell::open_case(id)).upcast());
        }
        col.append(&pane::flow(6, &kids));
    }
    let snaps = core::snapshots(a.id);
    if !snaps.is_empty() {
        let k = vbox(4);
        k.append(&label(&t("reading.keptCopies"), "muted", 11.0));
        for s in snaps.iter().take(3) {
            let archived = if s.archive.is_empty() { String::new() } else { t("reading.copyArchived") };
            let hash12: String = s.sha256.chars().take(12).collect();
            let l = text(&tf("reading.copy", &[("ago", &fmt::ago(&s.taken)), ("hash12", &hash12), ("archived", &archived)]), 12.5, "soft");
            let file = s.file.clone();
            let mut b: Vec<gtk::Widget> = vec![icon_button(G::OpenInNewWindow, &t("reading.openKept"), move || shell::open_file(&file)).upcast()];
            if !s.archive.is_empty() {
                let url = s.archive.clone();
                b.push(icon_button(G::Globe, &t("reading.openArchived"), move || shell::open_url(&url)).upcast());
            }
            k.append(&split(&l, &row(4, &b), 8));
        }
        col.append(&k);
    }
    // Actions.
    let hit = (h.kind.clone(), h.id);
    let add = drop_down_button(&t("reading.addToCollection"), None, move || {
        let mut v: Vec<MenuEntry> = Vec::new();
        let cols = core::collections();
        for c in &cols {
            let (id, name, hit) = (c.id, c.name.clone(), hit.clone());
            v.push(menu_item(&c.name, None, move || {
                shell::try_(|| {
                    core::add_to_collection(id, &[hit.clone()])?;
                    shell::toast(&t("memory.added.title"), &tf("memory.added.in", &[("name", &name)]));
                    Ok(())
                })
            }));
        }
        if !cols.is_empty() {
            v.push(MenuEntry::Separator);
        }
        let hit = hit.clone();
        v.push(menu_item(&t("memory.tray.newCollection"), None, move || {
            let hit = hit.clone();
            spawn(async move {
                if let Some((id, name)) = new_collection("").await {
                    shell::try_(|| {
                        core::add_to_collection(id, &[hit])?;
                        shell::toast(&t("memory.added.title"), &tf("memory.added.in", &[("name", &name)]));
                        Ok(())
                    });
                }
            });
        }));
        v
    });
    let mut acts: Vec<gtk::Widget> = vec![add.upcast()];
    let url = a.url.clone();
    if url.to_lowercase().starts_with("file:") {
        acts.push(act(&t("reading.openFile"), false, Some(G::OpenFile), move || shell::open_url(&url)).upcast());
    } else {
        acts.push(act(&t("reading.openOriginal"), false, Some(G::OpenInNewWindow), move || shell::open_url(&url)).upcast());
    }
    let id = a.id;
    if a.url.starts_with("http://") || a.url.starts_with("https://") {
        acts.push(
            job(&t("reading.keepCopy"), false, Some(G::Save), move |ctx| async move {
                let r = ctx.bg(move |c, _| core::snapshots_keep(id, c)).await?;
                match r {
                    None => ctx.report(&t("reading.keepCopy.nothing")),
                    Some(s) => ctx.report(&tf("reading.keepCopy.done", &[("hash12", &s.sha256.chars().take(12).collect::<String>())])),
                }
                redraw();
                Ok(())
            })
            .upcast(),
        );
    }
    acts.push(
        job(&t("reading.readForFacts"), false, Some(G::Characters), move |ctx| async move {
            let model = require_model()?;
            let m2 = model.clone();
            ctx.bg(move |c, r| core::models_ready(&m2, r, c).map(|_| ())).await?;
            let n = ctx.bg(move |c, _| core::facts_read(id, &model, c)).await?;
            ctx.report(&if n == 0 { t("reading.readForFacts.none") } else { tf("reading.readForFacts.some", &[("n", &n.to_string())]) });
            redraw();
            Ok(())
        })
        .upcast(),
    );
    let (title, aid) = (a.title.clone(), a.id);
    acts.push(act(&t("reading.addFact"), false, Some(G::Add), move || add_fact_dialog(aid, title.clone())).upcast());
    col.append(&pane::flow(8, &acts));
    let (tg, _) = toggle(
        Some(&t("reading.confidential.header")),
        core::is_confidential(a.id),
        Some((t("reading.confidential.on"), t("reading.confidential.off"))),
        &t("reading.confidential.header"),
        move |on| {
            shell::try_(|| core::set_confidential(id, on));
            gtk::glib::idle_add_local_once(redraw);
        },
    );
    col.append(&tg);
    let (title, nfacts) = (a.title.clone(), facts.len());
    let forget = act(&t("reading.forget"), false, Some(G::Delete), move || {
        let title = title.clone();
        spawn(async move {
            let body = tf("reading.forget.confirm.body", &[("title", &title), ("n", &nfacts.to_string())]);
            if dialogs::confirm(&t("reading.forget.confirm.title"), &body, &t("reading.forget.confirm.yes")).await {
                shell::try_(|| core::forget(id));
                close_pane();
            }
        });
    });
    forget.set_halign(gtk::Align::Start);
    col.append(&forget);
    card(&col, 18).upcast()
}

// ---- fact line and dialogs (8.8) -------------------------------------------------------

fn fact_tone(f: &Fact) -> (String, &'static str) {
    match f.status.as_str() {
        "accepted" => (t("fact.status.checked"), "green"),
        "record" => (t("fact.status.record"), "blue"),
        _ if f.origin == "editor" => (t("fact.status.yours"), "green"),
        _ => (t("fact.status.model"), "amber"),
    }
}

pub fn fact_line(f: &Fact, compact: bool) -> gtk::Widget {
    let (word, tone) = fact_tone(f);
    let col = vbox(4);
    col.append(&split(&text(&f.sentence(), 14.0, "ink").sel(), &chip(&word, tone, false), 8));
    col.append(&text(&format!("\u{201C}{}\u{201D}", f.quote), 12.5, "soft").sel().lines(if compact { 2 } else { 6 }));
    if compact {
        return col.upcast();
    }
    let id = f.id;
    let mut acts: Vec<gtk::Widget> = Vec::new();
    if f.status != "accepted" && f.status != "record" {
        acts.push(
            act(&t("fact.checked"), false, Some(G::CheckMark), move || {
                shell::try_(|| core::judge_fact(id, true));
                redraw();
            })
            .upcast(),
        );
    }
    let fc = f.clone();
    acts.push(act(&t("fact.edit"), false, Some(G::Edit), move || edit_fact_dialog(fc.clone())).upcast());
    acts.push(
        act(&t("fact.wrong"), false, Some(G::Cancel), move || {
            spawn(async move {
                if dialogs::confirm(&t("fact.wrong.confirm.title"), &t("fact.wrong.confirm.body"), &t("fact.wrong.confirm.yes")).await {
                    shell::try_(|| core::judge_fact(id, false));
                    redraw();
                }
            });
        })
        .upcast(),
    );
    let domain = core::article(f.source).map(|a| a.domain()).unwrap_or_default();
    let fc = f.clone();
    acts.push(act(&domain, false, Some(G::Document), move || open_fact(&fc)).upcast());
    let key = ("fact".to_string(), f.id);
    let on = st(|s| s.chosen.contains(&key));
    acts.push(
        checkbox(&t("fact.choose"), on, move |v| {
            let key = key.clone();
            st(|s| {
                s.chosen.retain(|k| *k != key);
                if v {
                    s.chosen.push(key);
                }
            });
        })
        .upcast(),
    );
    col.append(&pane::flow(6, &acts));
    spine(&col, tone).upcast()
}

const OBJECT_KINDS: [&str; 7] = ["person", "organization", "place", "thing", "event", "amount", "text"];

fn relation_combo(rels: &[String], selected: usize) -> (gtk::DropDown, Rc<std::cell::Cell<usize>>) {
    let items: Vec<String> = rels.iter().map(|r| core::relation_phrase(r)).collect();
    let cur = Rc::new(std::cell::Cell::new(selected));
    let c2 = cur.clone();
    (combo(&items, selected, 0, &t("factDialog.relation"), move |i| c2.set(i)), cur)
}

fn kind_combo(kinds: &[&'static str], selected: usize) -> (gtk::DropDown, Rc<std::cell::Cell<usize>>) {
    let items: Vec<String> = kinds.iter().map(|k| t(&format!("objectKind.{k}"))).collect();
    let cur = Rc::new(std::cell::Cell::new(selected));
    let c2 = cur.clone();
    (combo(&items, selected, 0, &t("factDialog.whichIsA"), move |i| c2.set(i)), cur)
}

fn edit_fact_dialog(f: Fact) {
    spawn(async move {
        let rels = core::relations(&f.relation);
        let (rel, rel_i) = relation_combo(&rels, rels.iter().position(|r| *r == f.relation).unwrap_or(0));
        let target = entry("", &t("factDialog.whomOrWhat"));
        target.set_text(if f.object > 0 { &f.object_name } else { &f.value });
        let kind_default = if f.object > 0 { OBJECT_KINDS.iter().position(|k| *k == f.object_kind).unwrap_or(6) } else { 6 };
        let (kind, kind_i) = kind_combo(&OBJECT_KINDS, kind_default);
        let when = entry(&t("factDialog.edit.when.placeholder"), &t("factDialog.edit.when"));
        when.set_text(&f.date);
        let col = column(
            10,
            &[
                text(&tf("factDialog.edit.subject", &[("subject", &f.subject_name)]), 15.0, "ink").upcast(),
                with_header(&t("factDialog.relation"), &rel).upcast(),
                with_header(&t("factDialog.whomOrWhat"), &target).upcast(),
                with_header(&t("factDialog.whichIsA"), &kind).upcast(),
                with_header(&t("factDialog.edit.when"), &when).upcast(),
                text(&t("factDialog.edit.note"), 12.0, "muted").upcast(),
                spine(&text(&format!("\u{201C}{}\u{201D}", f.quote), 12.5, "soft"), "blue").upcast(),
            ],
        );
        let d = dialogs::dialog(&t("factDialog.edit.title"), &col, &t("factDialog.edit.primary"));
        if d.run().await {
            let r = &rels[rel_i.get().min(rels.len() - 1)];
            shell::try_(|| core::edit_fact(f.id, r, target.text().trim(), OBJECT_KINDS[kind_i.get()], &core::facts_day(&when.text())));
            redraw();
        }
    });
}

fn add_fact_dialog(article: i64, title: String) {
    spawn(async move {
        let subject_kinds: [&'static str; 5] = ["person", "organization", "place", "thing", "event"];
        let who = entry(&t("factDialog.add.who.placeholder"), &t("factDialog.add.who"));
        let (who_kind, who_i) = kind_combo(&subject_kinds, 0);
        let rels = core::relations("");
        let (rel, rel_i) = relation_combo(&rels, 0);
        let whom = entry("", &t("factDialog.whomOrWhat"));
        let (whom_kind, whom_i) = kind_combo(&OBJECT_KINDS, 1);
        let when = entry(&t("factDialog.add.when.placeholder"), &t("factDialog.add.when"));
        let (quote_area, quote_tv) = textarea("", 80, &t("factDialog.add.quote"));
        let col = column(
            10,
            &[
                text(&tf("factDialog.add.from", &[("title", &title)]), 13.0, "muted").upcast(),
                split(&with_header(&t("factDialog.add.who"), &who), &with_header(&t("factDialog.whichIsA"), &who_kind), 8).upcast(),
                with_header(&t("factDialog.relation"), &rel).upcast(),
                split(&with_header(&t("factDialog.whomOrWhat"), &whom), &with_header(&t("factDialog.whichIsA"), &whom_kind), 8).upcast(),
                with_header(&t("factDialog.add.when"), &when).upcast(),
                with_header(&t("factDialog.add.quote"), &quote_area).upcast(),
                text(&t("factDialog.add.note"), 12.0, "muted").upcast(),
            ],
        );
        let d = dialogs::dialog(&t("factDialog.add.title"), &col, &t("factDialog.add.primary"));
        if d.run().await {
            let r = core::add_editor_fact(
                article,
                who.text().trim(),
                subject_kinds[who_i.get()],
                &rels[rel_i.get().min(rels.len() - 1)],
                whom.text().trim(),
                OBJECT_KINDS[whom_i.get()],
                &core::facts_day(&when.text()),
                buffer_text(&quote_tv).trim(),
            );
            match r {
                Ok(()) => {
                    shell::toast(&t("factDialog.added.title"), &t("factDialog.added.body"));
                    redraw();
                }
                Err(e) => shell::fail(&e),
            }
        }
    });
}

// ---- party file (8.9) ------------------------------------------------------------------

const FAMILIES: [&str; 12] = ["tie", "money", "favor", "power", "scrutiny", "warning", "denial", "statement", "contact", "harm", "place", "other"];

fn party_file(id: i64) -> gtk::Widget {
    let p = core::party(id).unwrap_or_default();
    let facts = core::party_facts(id);
    let sources = core::party_sources(id);
    let records = facts.iter().filter(|f| f.status == "record").count();
    let checked = facts.iter().filter(|f| f.status == "accepted").count();
    let cases: Vec<core::CaseFile> = {
        let mut v: Vec<core::CaseFile> = Vec::new();
        for s in &sources {
            for c in core::cases_using(*s) {
                if !v.iter().any(|x| x.id == c.id) {
                    v.push(c);
                }
            }
        }
        v
    };

    // Top.
    let back = act(&t("party.back"), false, Some(G::Back), || {
        st(|s| s.party = 0);
        redraw();
    });
    let name = p.name.clone();
    let take = act(&t("party.takeOut"), true, Some(G::Export), move || memory2::export_dialog(&name, vec![("party".into(), id, String::new())]));
    let (pn, pid) = (p.name.clone(), p.id);
    let merge = act(&t("party.merge"), false, Some(G::Link), move || merge_dialog(pid, pn.clone()));
    let top = split(&back, &pane::flow(8, &[take.upcast(), merge.upcast()]), 12);

    // Header.
    let key = core::name_key(&p.name);
    let face_fig = core::all_figures().into_iter().find(|f| core::name_key(&f.name) == key && f.has_picture());
    let face = gtk::Overlay::new();
    face.set_size_request(88, 88);
    face.set_halign(gtk::Align::Start);
    face.set_valign(gtk::Align::Start);
    face.set_overflow(gtk::Overflow::Hidden);
    add_dyn(&face, &format!("& {{ border-radius: 44px; border: 1px solid {}; background-color: {}; }}", css("edge"), css("raised")));
    match &face_fig {
        Some(f) => {
            let pic = shell::media_picture(&f.file);
            pic.set_content_fit(gtk::ContentFit::Cover);
            pic.set_can_shrink(true);
            set_name(&pic, &tf("party.picture.accessibleName", &[("name", &p.name)]));
            pic.set_tooltip_text(Some(&f.credit));
            face.set_child(Some(&pic));
        }
        None => {
            let l = display(&initials(&p.name), 30.0, "soft").centered().nowrap();
            l.set_valign(gtk::Align::Center);
            face.set_child(Some(&l));
        }
    }
    let summary = tf(
        "party.summary",
        &[
            ("facts", &facts.len().to_string()),
            ("sources", &sources.len().to_string()),
            ("sourceWord", &plural_key("party.word.source", sources.len() as i64)),
            ("records", &records.to_string()),
            ("checked", &checked.to_string()),
            ("cases", &cases.len().to_string()),
            ("caseWord", &plural_key("party.word.case", cases.len() as i64)),
        ],
    );
    let info = column(4, &[label(&p.kind, "red", 11.0).upcast(), display(&p.name, 34.0, "ink").sel().upcast(), text(&summary, 13.5, "muted").upcast()]);
    let header = row(18, &[face.upcast(), info.upcast()]);

    // Names on file.
    let names = vbox(6);
    names.append(&section_title(&t("party.names.title"), None));
    let aliases = core::party_aliases(id);
    let mut chips: Vec<gtk::Widget> = Vec::new();
    for a in &aliases {
        if core::name_key(a) == key || a == &key {
            chips.push(chip(a, "ink", true).upcast());
            continue;
        }
        let r = row(6, &[text(a, 13.0, "ink").nowrap().upcast(), glyph(G::Cut, 11, Some("muted")).upcast()]);
        let b = gtk::Button::new();
        b.set_child(Some(&r));
        add_dyn(&b, "button& { padding: 3px 8px 4px 8px; }");
        set_name(&b, &tf("party.split.accessibleName", &[("alias", a)]));
        b.set_tooltip_text(Some(&t("party.split.tooltip")));
        let (alias, pname) = (a.clone(), p.name.clone());
        b.connect_clicked(move |_| {
            let (alias, pname) = (alias.clone(), pname.clone());
            spawn(async move {
                let title = tf("party.split.confirm.title", &[("alias", &alias)]);
                let body = tf("party.split.confirm.body", &[("alias", &alias), ("name", &pname)]);
                if dialogs::confirm(&title, &body, &t("party.split.confirm.yes")).await {
                    match core::split_party(id, &alias) {
                        Ok(new_id) => {
                            shell::notify(
                                &t("party.split.done.title"),
                                &tf("party.split.done.body", &[("alias", &alias)]),
                                Severity::Success,
                                Some((
                                    t("party.split.done.open"),
                                    Rc::new(move || {
                                        shell::close_toast();
                                        st(|s| s.party = new_id);
                                        redraw();
                                    }),
                                )),
                            );
                            redraw();
                        }
                        Err(e) => shell::fail(&e),
                    }
                }
            });
        });
        chips.push(b.upcast());
    }
    names.append(&pane::flow(6, &chips));
    if aliases.len() > 1 {
        names.append(&text(&t("party.names.mergedNote"), 12.0, "muted"));
    }

    // What is on file.
    let filter = st(|s| s.party_filter.clone());
    let own: Vec<&Fact> = facts.iter().filter(|f| !(f.subject == id && f.object == id)).collect();
    let count_of = |k: &str| -> usize {
        own.iter()
            .filter(|f| match k {
                "record" => f.status == "record",
                "checked" => f.status == "accepted",
                "model" => f.status != "record" && f.status != "accepted" && f.origin != "editor",
                _ => true,
            })
            .count()
    };
    let mut toggles: Vec<gtk::Widget> = Vec::new();
    for k in ["all", "record", "checked", "model"] {
        let b = gtk::ToggleButton::with_label(&tf("party.filter.item", &[("label", &t(&format!("party.filter.{k}"))), ("n", &count_of(k).to_string())]));
        b.set_active(filter == k);
        b.add_css_class("toggle");
        b.connect_clicked(move |_| {
            st(|s| s.party_filter = k.to_string());
            redraw();
        });
        toggles.push(b.upcast());
    }
    let what = vbox(10);
    what.append(&section_title(&t("party.facts.title"), Some(pane::flow(6, &toggles).upcast())));
    let chosen = st(|s| s.chosen.clone());
    if !chosen.is_empty() {
        what.append(&tray(&chosen, &p.name));
    }
    let shown: Vec<&Fact> = own
        .into_iter()
        .filter(|f| match filter.as_str() {
            "record" => f.status == "record",
            "checked" => f.status == "accepted",
            "model" => f.status != "record" && f.status != "accepted" && f.origin != "editor",
            _ => true,
        })
        .collect();
    if shown.is_empty() {
        what.append(&text(&t("party.facts.none"), 13.0, "muted"));
    } else {
        let mut groups: Vec<(&str, Vec<&Fact>)> = FAMILIES.iter().map(|fam| (*fam, shown.iter().copied().filter(|f| core::relation_family(&f.relation) == *fam).collect::<Vec<_>>())).filter(|g| !g.1.is_empty()).collect();
        groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
        for (fam, mut list) in groups {
            list.sort_by(|a, b| match (a.date.is_empty(), b.date.is_empty()) {
                (false, true) => std::cmp::Ordering::Less,
                (true, false) => std::cmp::Ordering::Greater,
                _ => a.date.cmp(&b.date),
            });
            what.append(&label(&tf("party.family.header", &[("family", &t(&format!("party.family.{fam}"))), ("n", &list.len().to_string())]), "soft", 11.5));
            for f in list {
                what.append(&fact_line(f, false));
            }
        }
    }

    // Side.
    let side = vbox(16);
    let cs = vbox(6);
    cs.append(&section_title(&t("party.cases.title"), None));
    if cases.is_empty() {
        cs.append(&text(&t("party.cases.none"), 13.0, "muted"));
    }
    for c in &cases {
        let cid = c.id;
        let col = column(2, &[label(&tf("party.cases.item", &[("id000", &fmt::id000(c.id)), ("status", &status_word(&c.status))]), "amber", 11.0).upcast(), text(&c.draft.title, 14.0, "ink").lines(2).upcast()]);
        cs.append(&tile(&col, &c.draft.title, None, move || shell::open_case(cid)));
    }
    side.append(&cs);
    side.append(&gaps(&p, &sources));

    sheet(&[top.upcast(), header.upcast(), names.upcast(), pane::main_side(&what, &side, 360, false).upcast()]).upcast()
}

fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase()
}

/// Investigator.Registers: (tool, people, organizations, host), in order.
const REGISTERS: [(&str, bool, bool, &str); 8] = [
    ("spending", false, true, "usaspending.gov"),
    ("donations", true, true, "fec.gov"),
    ("lobbying", false, true, "lda.gov"),
    ("companies", false, true, "gleif.org"),
    ("nonprofits", false, true, "propublica.org"),
    ("filings", true, true, "sec.gov"),
    ("sanctions", true, true, "treas.gov"),
    ("offshore", true, true, "icij.org"),
];

fn gaps(p: &core::PartyRow, sources: &[i64]) -> gtk::Widget {
    let col = vbox(8);
    col.append(&section_title(&t("party.gaps.title"), None));
    col.append(&text(&t("party.gaps.body"), 12.5, "muted"));
    let hosts: Vec<String> = sources.iter().filter_map(|s| core::article(*s)).map(|a| fmt::host(&a.url).to_lowercase()).collect();
    let mut any = false;
    for (tool, people, orgs, host) in REGISTERS {
        if if p.kind == "person" { !people } else { !orgs } {
            continue;
        }
        if !core::setting(&format!("looked:{tool}:{}", p.id)).is_empty() {
            continue;
        }
        if hosts.iter().any(|h| h == host || h.ends_with(&format!(".{host}"))) {
            continue;
        }
        any = true;
        let (name, pid) = (p.name.clone(), p.id);
        let look = job(&t("party.gaps.lookUp"), false, None, move |ctx| {
            let name = name.clone();
            async move {
                let n2 = name.clone();
                let r = ctx.bg(move |c, rep| core::lookup(tool, &n2, rep, c)).await?;
                core::set_setting(&format!("looked:{tool}:{pid}"), &fmt::today());
                let first = r.lines().map(|l| l.trim()).find(|l| !l.is_empty()).map(|l| l.to_string()).unwrap_or_else(|| t("common.done"));
                ctx.report(&first);
                redraw();
                Ok(())
            }
        });
        col.append(&split(&text(&t(&format!("register.{tool}")), 13.5, "soft"), &look, 12));
    }
    if !any {
        col.append(&text(&t("party.gaps.done"), 13.0, "soft"));
    }
    col.upcast()
}

fn merge_dialog(id: i64, name: String) {
    spawn(async move {
        let e = entry(&t("merge.placeholder"), &tf("merge.header", &[("name", &name)]));
        e.set_size_request(380, -1);
        let picked: Rc<std::cell::Cell<i64>> = Rc::new(std::cell::Cell::new(0));
        let suggestions = vbox(2);
        {
            let (sg, picked) = (suggestions.clone(), picked.clone());
            e.connect_changed(move |e| {
                picked.set(0);
                clear_box(&sg);
                let txt = e.text().to_string();
                if txt.trim().is_empty() {
                    return;
                }
                for p in core::parties(&txt, 8).into_iter().filter(|p| p.id != id) {
                    let l = tf("merge.suggestion", &[("name", &p.name), ("kind", &p.kind), ("facts", &p.facts.to_string())]);
                    let b = gtk::Button::with_label(&l);
                    b.add_css_class("plain");
                    let (e2, picked, pname, pid) = (e.clone(), picked.clone(), p.name.clone(), p.id);
                    b.connect_clicked(move |_| {
                        e2.set_text(&pname);
                        picked.set(pid);
                    });
                    sg.append(&b);
                }
            });
        }
        let col = column(8, &[with_header(&tf("merge.header", &[("name", &name)]), &e).upcast(), suggestions.upcast(), text(&t("merge.note"), 12.5, "muted").upcast()]);
        let d = dialogs::dialog(&t("merge.title"), &col, &t("merge.primary"));
        if !d.run().await {
            return;
        }
        let mut other = picked.get();
        if other == 0 {
            other = core::parties(&e.text(), 8).into_iter().find(|p| p.id != id).map(|p| p.id).unwrap_or(0);
        }
        if other == 0 {
            shell::notify(&t("merge.none.title"), &t("merge.none.body"), Severity::Warning, None);
            return;
        }
        let other_name = core::party(other).map(|p| p.name).unwrap_or_default();
        match core::merge_parties(id, other) {
            Ok(()) => {
                shell::toast(&t("merge.done.title"), &tf("merge.done.body", &[("other", &other_name), ("name", &name)]));
                redraw();
            }
            Err(e) => shell::fail(&e),
        }
    });
}
