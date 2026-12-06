//! The Sources tab of the source wire (sources.md §5, `windows/RedString/SourcesTab.cs`): one box
//! that takes anything, a wire proposed for the beat on first run, the sources followed and the
//! research sources built in.
//!
//! Lookups and proposals run on threads of their own; the desk is only read here, on the GTK
//! thread (a `DeskView` is taken before a lookup starts). The screen is repainted at most every
//! 150 ms while they run.

use super::*;
use super::scores;
use crate::core;
use crate::pane;
use crate::shell;
use crate::theme::*;
use gtk::glib;
use gtk::prelude::*;
use newsroom::atlas::{self, Area};
use newsroom::sources::{self as src, Candidate, Known, Lookup, PasteKind, Row};
use std::cell::RefCell;
use std::sync::{Arc, MutexGuard};

pub const RESEARCH_SOURCES: [(&str, &str); 18] = [
    ("Web search", "html.duckduckgo.com"),
    ("Worldwide news", "api.gdeltproject.org"),
    ("Federal spending", "api.usaspending.gov"),
    ("Campaign donations", "api.open.fec.gov"),
    ("Lobbying", "lda.gov"),
    ("Company registries", "search.gleif.org"),
    ("SEC filings", "efts.sec.gov"),
    ("Offshore leaks", "offshoreleaks.icij.org"),
    ("Sanctions lists", "sanctionslistservice.ofac.treas.gov"),
    ("Nonprofit filings", "projects.propublica.org"),
    ("Court opinions", "www.courtlistener.com"),
    ("Federal rules", "www.federalregister.gov"),
    ("DocumentCloud", "api.www.documentcloud.org"),
    ("Internet Archive", "archive.org"),
    ("Historic newspapers", "www.loc.gov"),
    ("Research papers", "eutils.ncbi.nlm.nih.gov"),
    ("LittleSis", "littlesis.org"),
    ("Wikidata", "www.wikidata.org"),
];

const TAN: &str = "#C98F5A";

#[derive(Default)]
struct State {
    tab: String,
    // The add box and its results (5.3), kept across redraws.
    add_text: String,
    lookup: Option<Arc<Lookup>>,
    lookup_stop: Option<newsroom::Cancel>,
    lookup_host: Option<gtk::Box>,
    // The first-run proposal (5.4).
    beat_open: bool,
    beat_loaded: bool,
    places: Vec<Area>,
    topics: Vec<String>,
    languages: Vec<String>,
    focus: String,
    proposal: Option<Arc<Lookup>>,
    known: Arc<Known>,
    proposal_stop: Option<newsroom::Cancel>,
    proposal_gen: u64,
    proposal_host: Option<gtk::Box>,
    beat_paste: Option<Arc<Lookup>>,
    beat_paste_stop: Option<newsroom::Cancel>,
    beat_paste_merged: bool,
    painting: bool,
    // Sources your sources cite (scores.md 5) and pages a case leaned on (6), as saved.
    cited_saved: String,
    cited_rows: Vec<Row>,
    case_saved: String,
    case_rows: Vec<Row>,
    case_id: i64,
    show_all: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn st<R>(f: impl FnOnce(&mut State) -> R) -> R {
    with(&STATE, f)
}

fn lock(r: &Row) -> MutexGuard<'_, Candidate> {
    r.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn part_color(part: &str) -> &'static str {
    match part {
        "local" => "red",
        "regional" => "amber",
        "national" => "soft",
        "wire" => "muted",
        "records" => "blue",
        _ => TAN,
    }
}

fn kind_tag(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "records" => ("Records", "blue"),
        "search" => ("Search", "blue"),
        "watch" => ("Watch", "amber"),
        "doc" => ("Doc", "soft"),
        "story" => ("Story", "green"),
        "place" => ("Place", "amber"),
        _ => ("Feed", "red"),
    }
}

// ---- The page ----------------------------------------------------------------------------

/// The tab to show. The first time: Sources while the first-run proposal has not been used.
pub fn tab(set_up: bool) -> String {
    let (tab, open) = st(|s| {
        if s.tab.is_empty() {
            s.tab = if set_up { "stories".into() } else { "sources".into() };
        }
        (s.tab.clone(), s.beat_open)
    });
    if tab == "sources" && !set_up && !open {
        open_beat("");
    }
    tab
}

/// Chooses a tab; true when it changed.
pub fn set_tab(key: &str) -> bool {
    st(|s| {
        if s.tab == key {
            false
        } else {
            s.tab = key.to_string();
            true
        }
    })
}

pub fn draw(feeds: &[core::Feed]) -> gtk::Widget {
    let board = scores::board();
    let page = vbox(18);
    // The add box, and the first two alerts to its right (scores.md 3.2).
    let top = hbox(16);
    let add = add_card(feeds);
    add.set_hexpand(true);
    top.append(&add);
    for a in board.alerts.iter().take(2) {
        let c = scores::alert_card(a, 250);
        c.set_valign(gtk::Align::Fill);
        top.append(&c);
    }
    page.append(&top);
    if st(|s| s.beat_open) {
        page.append(&beat_card());
    }
    if let Some(g) = case_group() {
        page.append(&g);
    }
    if let Some(g) = cited_group() {
        page.append(&g);
    }
    page.append(&your_sources(feeds, &board));
    page.append(&scores::research_shelf());
    page.upcast()
}

/// Looks `text` up in the add box on the Sources tab (the Stories tab's Add a source).
pub fn look_up(text: &str) {
    st(|s| s.add_text = text.to_string());
    set_tab("sources");
    shell::draw();
    look();
}

/// Rows saved in a setting, kept while the setting is unchanged so ticks survive a redraw.
fn saved_rows(json: &str) -> Vec<Row> {
    let value: serde_json::Value = serde_json::from_str(json).unwrap_or(serde_json::Value::Null);
    let rows = if value.is_array() { &value } else { &value["rows"] };
    newsroom::scores::read_rows(rows).into_iter().map(|c| Arc::new(std::sync::Mutex::new(c))).collect()
}

fn group_card(title: &str, rows: &[Row], button: gtk::Button, dismiss: Option<gtk::Button>) -> gtk::Widget {
    let list = vbox(0);
    let redraw: Rc<dyn Fn()> = Rc::new(shell::draw);
    for r in rows {
        list.append(&candidate_row(r, redraw.clone()));
    }
    let mut right: Vec<gtk::Widget> = Vec::new();
    if let Some(d) = dismiss {
        right.push(d.upcast());
    }
    right.push(button.upcast());
    let head_row = split(&head(title, 19.0, "ink"), &row(8, &right), 12);
    card(&column(8, &[head_row.upcast(), list.upcast()]), 16).upcast()
}

/// Your sources keep citing (5): when there are some and none is followed yet.
fn cited_group() -> Option<gtk::Widget> {
    let saved = core::setting("cited");
    let rows = st(|s| {
        if s.cited_saved != saved {
            s.cited_saved = saved.clone();
            s.cited_rows = saved_rows(&saved);
        }
        s.cited_rows.clone()
    });
    if rows.is_empty() || rows.iter().any(|r| core::is_yours(&lock(r).url)) {
        return None;
    }
    let on = rows.iter().filter(|r| lock(r).checked).count();
    let picked = rows.clone();
    let follow = act(&format!("Follow {on}"), true, None, move || {
        let rows: Vec<Candidate> = picked.iter().map(|r| lock(r).clone()).collect();
        shell::work(move |ctx| follow_rows(ctx, rows, false));
    });
    follow.set_sensitive(on > 0);
    Some(group_card("Your sources keep citing", &rows, follow, None))
}

/// RSN-{id} leaned on these pages (6), with Watch {n} and a dismiss.
fn case_group() -> Option<gtk::Widget> {
    let saved = core::setting("case-pages");
    let (rows, id) = st(|s| {
        if s.case_saved != saved {
            s.case_saved = saved.clone();
            s.case_rows = saved_rows(&saved);
            s.case_id = serde_json::from_str::<serde_json::Value>(&saved).ok().and_then(|v| v["case"].as_i64()).unwrap_or(0);
        }
        (s.case_rows.clone(), s.case_id)
    });
    let rows: Vec<Row> = rows.into_iter().filter(|r| !core::is_yours(&lock(r).url)).collect();
    if rows.is_empty() {
        return None;
    }
    let on = rows.iter().filter(|r| lock(r).checked).count();
    let picked = rows.clone();
    let watch = act(&format!("Watch {on}"), true, None, move || {
        let rows: Vec<Candidate> = picked.iter().map(|r| lock(r).clone()).collect();
        shell::work(move |ctx| follow_rows(ctx, rows, false));
    });
    watch.set_sensitive(on > 0);
    let dismiss = act("Not now", false, None, || {
        core::set_setting("case-pages", "");
        shell::draw();
    });
    Some(group_card(&format!("RSN-{id:03} leaned on these pages"), &rows, watch, Some(dismiss)))
}

// ---- The add box (5.2, 5.3) ----------------------------------------------------------------

fn link(title: &str, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    b.add_css_class("flat");
    add_dyn(&b, &format!("button& {{ color: {}; padding: 2px 4px; min-height: 0; background: none; box-shadow: none; border: none; font-size: 13.5px; }}", css("red")));
    set_name(&b, title);
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| action());
    b
}

fn add_card(feeds: &[core::Feed]) -> gtk::Widget {
    let (area, tv) = textarea("Paste a site, feed, article, PDF or a name", 44, "Add a source");
    tv.buffer().set_text(&st(|s| s.add_text.clone()));
    tv.buffer().connect_changed(|b| {
        let t = b.text(&b.start_iter(), &b.end_iter(), false).to_string();
        st(|s| s.add_text = t);
    });
    // Enter looks it up; Shift+Enter keeps a line break; Escape closes the results.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(|_, key, _, mods| match key {
        gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter if !mods.contains(gtk::gdk::ModifierType::SHIFT_MASK) => {
            look();
            glib::Propagation::Stop
        }
        gtk::gdk::Key::Escape if st(|s| s.lookup.is_some()) => {
            close_lookup();
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    tv.add_controller(keys);
    area.set_hexpand(true);
    let file = icon_button(G::OpenFile, "Choose a feed list (.opml) or a PDF", || spawn(choose_file()));
    let go = act("Look it up", true, None, look);
    file.set_valign(gtk::Align::Start);
    go.set_valign(gtk::Align::Start);
    file.set_margin_top(2);
    go.set_margin_top(2);
    let top = hbox(8);
    top.append(&area);
    top.append(&file);
    top.append(&go);

    let mix = src::mix(feeds);
    let thin = src::thin(&mix);
    let fill_text = if thin.is_empty() { "Fill a gap".to_string() } else { format!("Fill a gap: {}", &src::legend(&thin, 0)[2..]) };
    let fill = link(&fill_text, move || {
        open_beat(&thin);
        shell::draw();
    });
    fill.set_tooltip_text(Some("Propose sources for your beat again, for the thinnest part of the mix"));
    let bar = mix_bar(&mix, 220);
    let legend = legend(&mix);
    legend.set_hexpand(true);
    legend.set_valign(gtk::Align::Center);
    let mix_row = hbox(14);
    mix_row.append(&bar);
    mix_row.append(&legend);
    // The beat is always one click away, not only on first run (sources.md 5.1).
    let beat = link("Your beat", || {
        open_beat("");
        shell::draw();
    });
    beat.set_tooltip_text(Some("The topics and places you cover, and sources proposed for them"));
    let links = hbox(16);
    links.set_valign(gtk::Align::Center);
    links.append(&beat);
    links.append(&fill);
    mix_row.append(&links);
    // One row when there is room; the legend under the bar when it is narrow.
    let (row2, bar2, legend2, fill2) = (mix_row.clone(), bar.clone(), legend.clone(), links.clone());
    let stacked = Rc::new(std::cell::Cell::new(false));
    let mix_row: gtk::Widget = pane::watch(&mix_row, move |w| {
        let narrow = w < 640;
        if stacked.get() != narrow {
            stacked.set(narrow);
            let (r, b, l, f) = (row2.clone(), bar2.clone(), legend2.clone(), fill2.clone());
            glib::idle_add_local_once(move || {
                r.set_orientation(if narrow { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal });
                r.set_spacing(if narrow { 8 } else { 14 });
                b.set_halign(if narrow { gtk::Align::Fill } else { gtk::Align::Start });
                l.set_halign(gtk::Align::Start);
                f.set_halign(gtk::Align::Start);
            });
        }
    })
    .upcast();

    let host = vbox(0);
    st(|s| s.lookup_host = Some(host.clone()));
    paint_lookup();
    card(&column(12, &[top.upcast(), mix_row.upcast(), host.upcast()]), 16).upcast()
}

/// A bar split by the parts of the mix, each in its colour (2.10).
fn mix_bar(mix: &[(&str, usize)], width: i32) -> gtk::Widget {
    let total: usize = mix.iter().map(|m| m.1).sum();
    let segments: Vec<(f64, String)> =
        if total == 0 { Vec::new() } else { mix.iter().filter(|m| m.1 > 0).map(|(p, n)| (*n as f64 / total as f64, hex(part_color(p)))).collect() };
    let bar = segment_bar(8, 4.0, "edge", segments, None);
    bar.set_tooltip_text(Some(&mix.iter().filter(|m| m.1 > 0).map(|(p, n)| src::legend(p, *n)).collect::<Vec<_>>().join("\n")));
    bar.set_valign(gtk::Align::Center);
    if width > 0 {
        bar.set_hexpand(false);
        bar.set_size_request(width, 8);
    }
    bar.upcast()
}

fn legend(mix: &[(&str, usize)]) -> gtk::Widget {
    let items: Vec<gtk::Widget> = mix
        .iter()
        .filter(|m| m.1 > 0)
        .map(|(p, n)| {
            let sq = vbox(0);
            sq.set_size_request(8, 8);
            add_dyn(&sq, &format!("& {{ background-color: {}; border-radius: 1px; }}", css(part_color(p))));
            row(5, &[sq.upcast(), text(&src::legend(p, *n), 12.5, if *n == 0 { "muted" } else { "soft" }).upcast()]).upcast()
        })
        .collect();
    pane::flow(12, &items).upcast()
}

/// The wire is English-only for now (sources.md §1.4, §6).
fn english() -> Vec<String> {
    vec!["en".into()]
}

/// Starts a lookup on a thread of its own; returns the lookup and its stop token.
fn start_lookup(text: String, languages: Vec<String>) -> (Arc<Lookup>, newsroom::Cancel) {
    let l = Arc::new(Lookup::new());
    let stop = newsroom::Cancel::new();
    match core::sources_view() {
        Err(e) => {
            l.set_header(&format!("That lookup stopped: {e}"));
            l.set_done();
        }
        Ok(view) => {
            let (l2, stop2) = (l.clone(), stop.clone());
            std::thread::spawn(move || {
                let r = src::resolve(&view, &text, &l2, &languages, &stop2);
                match r {
                    Ok(()) => {}
                    Err(_) if stop2.is_cancelled() => {}
                    Err(e) => {
                        l2.set_header(&if e.is_rejection() { e.to_string() } else { format!("That lookup stopped: {e}") });
                        l2.set_done();
                        l2.say("");
                    }
                }
                l2.changed();
            });
        }
    }
    (l, stop)
}

fn look() {
    let text = st(|s| s.add_text.trim().to_string());
    if text.is_empty() {
        return;
    }
    let paste = match src::classify(&text) {
        Ok(p) => p,
        Err(e) => {
            shell::report(&e.to_string());
            return;
        }
    };
    if let Some(old) = st(|s| s.lookup_stop.take()) {
        old.cancel();
    }
    let (l, stop) = start_lookup(text, english());
    if l.header().is_empty() {
        l.set_header(&if paste.kind == PasteKind::Name { format!("Looking up “{}”…", paste.values[0]) } else { "Looking it up…".into() });
    }
    st(|s| {
        s.lookup = Some(l);
        s.lookup_stop = Some(stop);
    });
    paint_lookup();
    start_painting();
}

fn close_lookup() {
    if let Some(old) = st(|s| s.lookup_stop.take()) {
        old.cancel();
    }
    st(|s| s.lookup = None);
    paint_lookup();
}

fn start_painting() {
    if st(|s| std::mem::replace(&mut s.painting, true)) {
        return;
    }
    glib::timeout_add_local(std::time::Duration::from_millis(150), || {
        let (l, p, bp) = st(|s| (s.lookup.clone(), s.proposal.clone(), s.beat_paste.clone()));
        if l.as_ref().is_some_and(|l| l.take_dirty()) {
            paint_lookup();
        }
        let mut proposal_dirty = p.as_ref().is_some_and(|p| p.take_dirty());
        if bp.as_ref().is_some_and(|b| b.take_dirty()) {
            proposal_dirty = true;
        }
        if let Some(b) = &bp {
            if b.is_done() && !st(|s| std::mem::replace(&mut s.beat_paste_merged, true)) {
                merge_pasted_places(b);
                proposal_dirty = true;
            }
        }
        if proposal_dirty {
            paint_proposal();
        }
        let busy = [l, p, bp].iter().flatten().any(|x| !x.is_done());
        if busy {
            glib::ControlFlow::Continue
        } else {
            st(|s| s.painting = false);
            glib::ControlFlow::Break
        }
    });
}

fn paint_lookup() {
    let Some(host) = st(|s| s.lookup_host.clone()) else { return };
    clear_box(&host);
    let Some(l) = st(|s| s.lookup.clone()) else { return };
    let rows = l.rows();
    let snap: Vec<Candidate> = rows.iter().map(|r| lock(r).clone()).collect();
    let list = vbox(0);
    for r in &rows {
        list.append(&candidate_row(r, Rc::new(paint_lookup)));
    }
    let done = l.is_done();
    if rows.is_empty() && !done {
        list.append(&text("Nothing found yet.", 13.0, "muted"));
    }
    if rows.is_empty() && done {
        list.append(&text("Nothing to follow here. Try the site's address, or a name.", 13.0, "muted"));
    }
    let on = snap.iter().filter(|r| r.checked && r.state == "proposed").count();
    let left = snap.iter().filter(|r| r.state == "left").count();
    let l2 = l.clone();
    let follow = act(&if on == 1 { "Follow with 1 source".to_string() } else { format!("Follow with {on} sources") }, true, None, move || {
        let rows = l2.snapshot();
        shell::work(move |ctx| follow_rows(ctx, rows, true));
    });
    let stories = snap.iter().filter(|r| r.checked && r.kind == "story").count();
    if stories > 0 && on == stories {
        set_name(&follow, "Add the story");
    }
    follow.set_sensitive(on > 0);
    let help = if snap.len() > 6 { format!("{} found, {left} left out.", snap.len()) } else { "Track records start from the first refresh.".to_string() };
    let foot = split(&text(&help, 12.5, "muted"), &row(8, &[act("Close", false, None, close_lookup).upcast(), follow.upcast()]), 12);
    foot.set_margin_top(10);
    host.append(&divider());
    host.append(&header(&l));
    host.append(&list);
    host.append(&foot);
}

fn divider() -> gtk::Widget {
    let d = vbox(0);
    d.set_size_request(-1, 1);
    add_dyn(&d, &format!("& {{ background-color: {}; }}", css("edge")));
    d.set_margin_top(2);
    d.set_margin_bottom(10);
    d.upcast()
}

fn header(l: &Lookup) -> gtk::Widget {
    let head = text_in(&l.header(), Fam::Ui, 14.0, "ink", 600);
    let progress = text(&l.progress(), 12.0, "muted");
    let right: gtk::Widget = if l.is_done() { progress.upcast() } else { row(8, &[spinner(18).upcast(), progress.upcast()]).upcast() };
    let g = split(&head, &right, 12);
    g.set_margin_bottom(6);
    g.upcast()
}

fn escape(s: &str) -> String {
    glib::markup_escape_text(s).to_string()
}

/// One proposed row (5.5): checkbox, name · detail, metric, kind tag.
fn candidate_row(r: &Row, changed: Rc<dyn Fn()>) -> gtk::Widget {
    let c = lock(r).clone();
    let g = hbox(12);
    g.set_size_request(-1, 38);
    pad(&g, 0, 7, 0, 7);
    add_dyn(&g, &format!("& {{ border-bottom: 1px solid {}; }}", css("edge")));
    let muted = c.state == "left" || c.state == "yours";
    let lead: gtk::Widget = if c.state == "proposed" && c.kind != "place" {
        let b = gtk::CheckButton::new();
        b.set_active(c.checked);
        set_name(&b, &c.name);
        let (r, changed) = (r.clone(), changed.clone());
        b.connect_toggled(move |b| {
            lock(&r).checked = b.is_active();
            changed();
        });
        b.upcast()
    } else if c.state == "yours" {
        glyph(G::CheckMark, 13, Some("green")).upcast()
    } else if c.state == "checking" {
        spinner(18).upcast()
    } else if c.state == "needs" {
        glyph(G::Warning, 13, Some("amber")).upcast()
    } else if c.kind == "place" {
        glyph(G::MapPin, 14, Some("amber")).upcast()
    } else {
        empty_widget()
    };
    lead.set_halign(gtk::Align::Start);
    lead.set_valign(gtk::Align::Center);
    let lead_box = hbox(0);
    lead_box.set_size_request(28, -1);
    lead_box.append(&lead);
    g.append(&lead_box);

    let mut markup = String::new();
    if c.state == "left" {
        markup.push_str(&format!("<span foreground=\"{}\" size=\"96%\">Left out: </span>", hex("muted")));
    }
    let name = if c.name.is_empty() { &c.url } else { &c.name };
    markup.push_str(&format!("<span foreground=\"{}\">{}</span>", hex(if muted { "muted" } else { "ink" }), escape(name)));
    let mut detail = c.detail.clone();
    if !c.why.is_empty() && !detail.contains(&c.why) && c.metric != c.why && c.state == "proposed" {
        detail = src::join(&[&detail, &c.why]);
    }
    if !detail.is_empty() {
        markup.push_str(&format!("<span foreground=\"{}\" size=\"89%\"> · {}</span>", hex("muted"), escape(&detail)));
    }
    let line = text("", 14.0, "ink");
    line.set_markup(&markup);
    line.set_ellipsize(pango::EllipsizeMode::End);
    line.set_wrap(false);
    line.set_lines(1);
    line.set_xalign(0.0);
    line.set_hexpand(true);
    line.set_valign(gtk::Align::Center);
    let mut tip = if c.url.is_empty() { c.name.clone() } else { c.url.clone() };
    if let Some(copy) = c.copy.as_ref().filter(|x| x.considered > 0 && x.share > 0.0) {
        tip.push_str(&format!("\n{}% of its recent headlines repeat {}", (copy.share * 100.0).round(), copy.of));
    }
    line.set_tooltip_text(Some(&tip));
    g.append(&line);

    let metric: gtk::Widget = match (&c.place, c.kind.as_str(), c.state.as_str()) {
        (Some(place), "place", _) => {
            let place = place.clone();
            link("Build a wire", move || {
                st(|s| {
                    if !s.places.iter().any(|p| p.name == place.name && p.country == place.country) {
                        s.places.push(place.clone());
                    }
                });
                open_beat("");
                close_lookup();
                shell::draw();
            })
            .upcast()
        }
        (_, _, "needs") => link("Settings", || spawn(super::wire::wire_settings())).upcast(),
        _ => text(&c.metric, 12.5, match c.tone.as_str() {
            "good" => "green",
            "warn" => "amber",
            _ => "soft",
        })
        .nowrap()
        .upcast(),
    };
    metric.set_valign(gtk::Align::Center);
    g.append(&metric);
    let (tag, tone) = kind_tag(&c.kind);
    let tag_box = hbox(0);
    tag_box.set_size_request(70, -1);
    let ch = chip(tag, tone, false);
    ch.set_halign(gtk::Align::End);
    ch.set_hexpand(true);
    tag_box.append(&ch);
    g.append(&tag_box);
    if muted {
        g.set_opacity(0.78);
    }
    g.upcast()
}

/// Follows the checked rows, then fetches their last 30 days (4.4 Following, 4.6).
async fn follow_rows(ctx: shell::Ctx, rows: Vec<Candidate>, close: bool) -> Res<()> {
    let (ids, story) = core::sources_follow(&rows)?;
    if !ids.is_empty() {
        guide::did("source");
    }
    if close {
        close_lookup();
    }
    ctx.report(&format!(
        "{}{}",
        if ids.len() == 1 { "Following 1 new source.".to_string() } else { format!("Following {} new sources.", ids.len()) },
        if story { " Added the story." } else { "" }
    ));
    shell::draw();
    if ids.is_empty() {
        return Ok(());
    }
    let n = ctx.bg(move |c, r| core::sources_backfill(&ids, r, c)).await?;
    ctx.report(&if n == 1 { "1 story from the last 30 days.".to_string() } else { format!("{n} stories from the last 30 days.") });
    shell::draw();
    Ok(())
}

async fn choose_file() {
    let files = pick_files(vec![".opml".into(), ".xml".into(), ".pdf".into()], false).await;
    let Some(path) = files.into_iter().next() else { return };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        // A document of the reporter's own goes in through the usual import path.
        let p = path.to_string_lossy().into_owned();
        shell::work(move |ctx| async move {
            let results = ctx.bg(move |c, r| core::import_bring(&[p], false, r, c)).await?;
            ctx.report(&if results.iter().any(|r| r.added) { format!("Kept {name} as a primary document.") } else { format!("{name} was already kept.") });
            Ok(())
        });
        return;
    }
    let mut t = std::fs::read_to_string(&path).unwrap_or_default();
    if !t.trim_start().starts_with('<') {
        t.clear();
    }
    st(|s| s.add_text = t);
    shell::draw();
    look();
}

// ---- Your sources (5.6, scores.md 4.1) ------------------------------------------------------

fn failing(f: &core::Feed) -> bool {
    f.fails >= 3
}

fn your_sources(feeds: &[core::Feed], board: &scores::Board) -> gtk::Widget {
    let mut shown: Vec<&core::Feed> = feeds.iter().collect();
    // By track record, then the failing ones first and the paused ones last.
    let group = |f: &core::Feed| if !f.enabled { 2 } else if failing(f) { 0 } else { 1 };
    let rank = |f: &core::Feed| newsroom::scores::rank(&board.record(f.id));
    shown.sort_by(|a, b| {
        group(a)
            .cmp(&group(b))
            .then(rank(b).partial_cmp(&rank(a)).unwrap_or(std::cmp::Ordering::Equal))
            .then(newsroom::text::upper(&src::source_name(a)).cmp(&newsroom::text::upper(&src::source_name(b))))
    });
    let all = st(|s| s.show_all);
    let limit = if all || shown.len() <= 10 { shown.len() } else { 9 };
    let mut tiles: Vec<gtk::Widget> = shown.iter().take(limit).map(|f| source_tile(f, board)).collect();
    if limit < shown.len() {
        tiles.push(more_tile(shown.len() - limit));
    }
    let body: gtk::Widget = if tiles.is_empty() {
        text("You don't follow any sources yet. Paste one above, or let the wire propose them.", 13.5, "muted").upcast()
    } else {
        pane::flow(10, &tiles).upcast()
    };
    column(12, &[section_title(&format!("Feeds and watches · {}", feeds.len()), Some(text("Sorted by track record", 12.0, "muted").upcast())).upcast(), body]).upcast()
}

/// A one-line label that stays inside a 236-wide tile (ellipsized, with the whole text on hover).
pub fn narrow(l: gtk::Label, chars: i32) -> gtk::Widget {
    let l = l.lines(1);
    l.set_ellipsize(pango::EllipsizeMode::End);
    l.set_max_width_chars(chars);
    l.set_width_chars(1);
    l.set_tooltip_text(Some(&l.text()));
    l.upcast()
}

/// The dashed tile that shows every source.
fn more_tile(n: usize) -> gtk::Widget {
    let l = text(&format!("+ {n} more"), 12.5, "soft");
    l.set_halign(gtk::Align::Center);
    l.set_valign(gtk::Align::Center);
    let b = tile(&l, &format!("{n} more sources"), None, || {
        st(|s| s.show_all = true);
        shell::draw();
    });
    add_dyn(&b, &format!("button&.tile {{ border-style: dashed; border-color: {e}; }} button&.tile:hover {{ border-style: dashed; }}", e = css("edge")));
    tile_pad(&b, 12, 10, 12, 10);
    b.set_size_request(236, 72);
    b.set_hexpand(false);
    b.set_halign(gtk::Align::Start);
    b.upcast()
}

/// Where a feed moved: the path and query on its own host, else the whole address.
fn moved_to(f: &core::Feed) -> String {
    match (url::Url::parse(&f.moved), url::Url::parse(&f.url)) {
        (Ok(m), Ok(u)) if m.host_str() == u.host_str() => format!("{}{}", m.path(), m.query().map(|q| format!("?{q}")).unwrap_or_default()),
        _ => f.moved.clone(),
    }
}

/// One tile (scores.md 4.1): status dot · name; what it did lately; its track record; kind.
fn source_tile(f: &core::Feed, board: &scores::Board) -> gtk::Widget {
    let r = board.record(f.id);
    let doc = f.kind == "doc";
    let paused = !f.enabled;
    let dot_color = if paused {
        "muted"
    } else if failing(f) {
        "red"
    } else if board.raises(f.id, &["changed", "copies"]) || (1..3).contains(&f.fails) {
        "amber"
    } else {
        "green"
    };
    let (line1, line1_color) = if doc {
        ("Kept as a document".to_string(), "muted")
    } else if paused {
        ("Paused".to_string(), "muted")
    } else if !f.moved.is_empty() {
        (format!("Moved to {}", moved_to(f)), "red")
    } else if failing(f) {
        (f.status.clone(), "red")
    } else if board.raises(f.id, &["changed", "copies"]) {
        (format!("Own reporting {}% → {}%", (r.before.share * 100.0).round_ties_even(), (r.recent.share * 100.0).round_ties_even()), "amber")
    } else if f.kind == "watch" {
        (if f.status == "Ready" { "Waiting for the first refresh".to_string() } else { f.status.clone() }, "muted")
    } else {
        let mut l = format!("{} new", r.today);
        if r.first > 0 {
            l.push_str(&format!(" · first on {} stor{}", r.first, if r.first == 1 { "y" } else { "ies" }));
        }
        (l, "muted")
    };
    let line2: gtk::Widget = if !f.moved.is_empty() && !paused {
        let a = newsroom::scores::Alert { kind: "failing".into(), key: String::new(), feed: f.id, title: String::new(), detail: String::new(), action: "Follow the move".into() };
        let b = link("Follow the move", move || scores::act_on(&a));
        add_dyn(&b, "button& { font-size: 11.5px; padding: 0; font-weight: 600; }");
        b.set_halign(gtk::Align::Start);
        b.upcast()
    } else if r.first >= 3 {
        let good = r.held as f64 / r.first as f64 >= 0.8;
        narrow(text(&format!("Held up {} of {}", r.held, r.first), 11.5, if good { "green" } else { "soft" }), 17)
    } else if r.stories >= 10 {
        narrow(text(&format!("{}% own reporting", (r.own * 100.0).round_ties_even()), 11.5, "soft"), 17)
    } else {
        narrow(text(if doc { "Kept on this computer" } else { "Track record starts with its first stories" }, 11.5, "muted"), 17)
    };
    line2.set_hexpand(true);
    let name = narrow(text_in(&src::source_name(f), Fam::Ui, 13.0, "ink", 600), 24);
    let l1 = narrow(text(&line1, 11.5, line1_color), 26);
    l1.set_tooltip_text(Some(&line1));
    let (tag, tone) = kind_tag(&f.kind);
    let body = column(
        3,
        &[
            row(7, &[dot(dot_color, 7).upcast(), name.upcast()]).upcast(),
            l1.upcast(),
            split(&line2, &chip(tag, tone, false), 6).upcast(),
        ],
    );
    let feed = f.clone();
    let b = tile(&body, &src::source_name(f), None, move || spawn(scores::history(feed.clone())));
    // The tile's menu, on a right click.
    let (id, enabled, url, kind) = (f.id, f.enabled, f.url.clone(), f.kind.clone());
    let site = f.meta.get("site").cloned().unwrap_or_else(|| f.url.clone());
    let feed_for_menu = f.clone();
    let menu = gtk::GestureClick::new();
    menu.set_button(3);
    let b2 = b.clone();
    menu.connect_pressed(move |_, _, _, _| {
        let mut entries = Vec::new();
        let history_feed = feed_for_menu.clone();
        entries.push(menu_item("History", None, move || spawn(scores::history(history_feed.clone()))));
        if kind != "doc" {
            entries.push(menu_item(if enabled { "Pause" } else { "Resume" }, Some(if enabled { G::Stop } else { G::Play }), move || {
                core::feed_enabled(id, !enabled);
                scores::rebuild();
                shell::draw();
            }));
        }
        let site = site.clone();
        entries.push(menu_item("Open site", Some(G::Globe), move || shell::open_url(&site)));
        entries.push(MenuEntry::Separator);
        let url = url.clone();
        entries.push(menu_item("Remove", Some(G::Delete), move || {
            let url = url.clone();
            spawn(async move {
                if dialogs::confirm("Remove this source?", &format!("{url}\n\nStories already collected are kept."), "Remove").await {
                    core::remove_feed(id);
                    scores::rebuild();
                    shell::draw();
                }
            });
        }));
        let pop = menu_popover(entries);
        pop.set_parent(&b2);
        pop.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    });
    b.add_controller(menu);
    tile_pad(&b, 12, 10, 12, 10);
    b.set_size_request(236, -1);
    b.set_hexpand(false);
    b.set_halign(gtk::Align::Start);
    scores::tile_edge(&b, dot_color);
    if paused {
        b.set_opacity(0.6);
    }
    b.set_tooltip_text(Some(&format!("{}\nClick for its history; right-click for more.", f.url)));
    b.upcast()
}

// ---- First run: a wire built for the beat (5.4) --------------------------------------------

pub fn open_beat(focus: &str) {
    let load = st(|s| {
        s.beat_open = true;
        s.focus = focus.to_string();
        !std::mem::replace(&mut s.beat_loaded, true)
    });
    if load {
        load_beat();
    }
    propose(0);
}

fn load_beat() {
    let split_list = |v: String| -> Vec<String> { v.split(',').filter(|s| !s.is_empty()).map(String::from).collect() };
    let mut topics = split_list(core::setting("beat-topics"));
    if topics.is_empty() {
        topics = vec!["local-government".into(), "contracts".into()];
    }
    let mut places = st(|s| s.places.clone());
    if places.is_empty() {
        if let Ok(serde_json::Value::Array(a)) = serde_json::from_str::<serde_json::Value>(&core::setting_or("beat-places", "[]")) {
            for p in a {
                places.push(Area::new(p["Name"].as_str().unwrap_or(""), p["Country"].as_str().unwrap_or(""), p["Lat"].as_f64(), p["Lon"].as_f64()));
            }
        }
    }
    if places.is_empty() {
        if let Some(home) = atlas::home(&system_region()) {
            places.push(home);
        }
    }
    st(|s| {
        s.topics = topics;
        s.languages = english();
        s.places = places;
    });
}

/// The two-letter region of this system's locale (`en_US.UTF-8` → `US`).
fn system_region() -> String {
    for var in ["LC_ALL", "LC_ADDRESS", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(var) {
            if let Some((_, rest)) = v.split_once('_') {
                let r: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
                if r.len() == 2 {
                    return r.to_ascii_uppercase();
                }
            }
        }
    }
    String::new()
}

/// Re-runs the proposal after the answers have been still for a moment.
fn propose(delay_ms: u64) {
    let generation = st(|s| {
        s.proposal_gen += 1;
        s.proposal_gen
    });
    glib::timeout_add_local_once(std::time::Duration::from_millis(delay_ms.max(1)), move || {
        if st(|s| s.proposal_gen == generation && s.beat_open) {
            run_proposal();
        }
    });
}

fn run_proposal() {
    if let Some(old) = st(|s| s.proposal_stop.take()) {
        old.cancel();
    }
    let p = Arc::new(Lookup::new());
    let stop = newsroom::Cancel::new();
    let (places, topic_keys, languages, known) = st(|s| {
        s.proposal = Some(p.clone());
        s.proposal_stop = Some(stop.clone());
        (s.places.clone(), s.topics.clone(), s.languages.clone(), s.known.clone())
    });
    let beat = src::Beat { places, topics: core::all_topics().into_iter().filter(|t| topic_keys.contains(&t.key)).collect(), languages };
    paint_proposal();
    start_painting();
    let view = core::sources_view();
    std::thread::spawn(move || {
        if beat.places.is_empty() {
            p.set_done();
            p.say("Add a place to see what covers it.");
            return;
        }
        let r = view.map_err(newsroom::Error::Other).and_then(|view| src::propose(&view, &beat, &p, &known, &stop));
        match r {
            Ok(()) => {}
            Err(_) if stop.is_cancelled() => {}
            Err(e) => {
                p.set_done();
                p.say(&format!("The proposal stopped: {e}"));
            }
        }
        p.changed();
    });
}

fn beat_card() -> gtk::Widget {
    let host = vbox(0);
    st(|s| s.proposal_host = Some(host.clone()));
    paint_proposal();
    let questions = card(&questions(), 20);
    questions.set_size_request(380, -1);
    questions.set_valign(gtk::Align::Start);
    let answer = card(&host, 20);
    answer.set_hexpand(true);
    answer.set_valign(gtk::Align::Start);
    let g = hbox(20);
    g.append(&questions);
    g.append(&answer);
    // Side by side when there is room; stacked when there is not.
    let g2 = g.clone();
    let q2 = questions.clone();
    pane::watch(&g, move |w| {
        let narrow = w < 900;
        let want = if narrow { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal };
        if g2.orientation() != want {
            let (g3, q3) = (g2.clone(), q2.clone());
            glib::idle_add_local_once(move || {
                g3.set_orientation(want);
                g3.set_spacing(if narrow { 16 } else { 20 });
                q3.set_size_request(if narrow { -1 } else { 380 }, -1);
            });
        }
    })
    .upcast()
}

/// A chip that turns on and off, red-ringed when on.
fn toggle_chip(title: &str, on: bool, changed: impl Fn(bool) + 'static) -> gtk::ToggleButton {
    let b = gtk::ToggleButton::with_label(title);
    b.set_active(on);
    add_dyn(
        &b,
        &format!(
            "button& {{ border-radius: 16px; padding: 5px 12px 6px 12px; font-size: 13.5px; background-color: {s}; border: 1px solid {e}; color: {soft}; min-height: 0; }} \
             button&:hover {{ background-color: {r}; }} \
             button&:checked {{ background-color: {on}; border-color: {red}; color: {ink}; }}",
            s = css("surface"),
            e = css("edge"),
            soft = css("soft"),
            r = css("raised"),
            on = css_a("#C8302A", 40.0 / 255.0),
            red = css("red"),
            ink = css("ink"),
        ),
    );
    b.set_halign(gtk::Align::Start);
    b.connect_toggled(move |b| changed(b.is_active()));
    b
}

fn spaced(w: impl IsA<gtk::Widget>) -> gtk::Widget {
    w.set_margin_top(8);
    w.upcast()
}

/// Adds an editor's own topic (sources.md 3.3a): it is chosen, the card redrawn and the proposal
/// run again; a label that makes none says so.
fn add_topic(text: &str) {
    let Some(topic) = core::add_own_topic(text) else {
        if !core::topic_label(text).is_empty() {
            shell::notify("That topic is already there", "Pick it from the list above.", shell::Severity::Informational, None);
        }
        return;
    };
    st(|s| {
        if !s.topics.contains(&topic.key) {
            s.topics.push(topic.key.clone());
        }
    });
    guide::did("topic");
    shell::draw();
    propose(0);
}

/// The model is asked which topics the cases and the wire point to (sources.md 3.3b).
async fn suggest_topics(ctx: shell::Ctx) -> Res<()> {
    let said = topics_suggested(&ctx.bg(|c, r| core::topics_ask(r, c)).await?);
    ctx.report(if said.is_empty() { "No new topics to suggest." } else { &said });
    if shell::app().section.get() == shell::Section::Wire {
        shell::draw();
    }
    Ok(())
}

fn questions() -> gtk::Widget {
    let col = vbox(10);
    col.append(&head("What do you cover?", 21.0, "ink"));

    // Topics
    col.append(&label("Topics", "muted", 11.0));
    let chosen = st(|s| s.topics.clone());
    let topic_chips: Vec<gtk::Widget> = core::all_topics()
        .iter()
        .map(|t| {
            let key = t.key.clone();
            let chip = {
                let key = key.clone();
                toggle_chip(&t.label, chosen.contains(&key), move |on| {
                    st(|s| {
                        if on {
                            s.topics.push(key.clone());
                        } else {
                            s.topics.retain(|k| *k != key);
                        }
                    });
                    propose(600);
                })
            };
            if !key.starts_with("own-") {
                return chip.upcast();
            }
            // An editor's own topic can be taken away again (sources.md 3.3a).
            let drop = icon_button(G::Cancel, &format!("Remove the topic {}", t.label), move || {
                shell::try_(|| core::remove_own_topic(&key));
                st(|s| s.topics.retain(|k| *k != key));
                shell::draw();
                propose(0);
            });
            row(2, &[chip.upcast(), drop.upcast()]).upcast()
        })
        .collect();
    col.append(&pane::flow(8, &topic_chips));

    let own = entry("Add your own topic", "Add your own topic");
    own.set_max_length(40);
    {
        own.connect_activate(|e| add_topic(&e.text()));
    }
    let add_own = {
        let own = own.clone();
        icon_button(G::Add, "Add this topic", move || add_topic(&own.text()))
    };
    let own_row = hbox(6);
    own_row.append(&own);
    own_row.append(&add_own);
    col.append(&own_row);

    // What the newsroom's own cases are about, offered as topics: the model's ideas first, then
    // the industries its facts name. With a model chosen, it can be asked for more.
    let suggested = core::suggested_topics();
    let can_ask = model_file().is_some();
    if !suggested.is_empty() || can_ask {
        col.append(&label("Suggested by your cases", "muted", 11.0));
        let mut offers: Vec<gtk::Widget> = suggested
            .iter()
            .map(|t| {
                let text = t.label.clone();
                let offer = act(&t.label, false, Some(G::Add), move || add_topic(&text));
                set_name(&offer, &format!("Add the suggested topic {}", t.label));
                let why = core::topic_reason(&t.key);
                if !why.is_empty() {
                    offer.set_tooltip_text(Some(&why));
                }
                offer.upcast()
            })
            .collect();
        if can_ask {
            let ask = link("Suggest topics", || shell::work_as("Suggest topics", true, suggest_topics));
            ask.set_tooltip_text(Some("The model reads your case titles and the wire's headlines and suggests topics to follow"));
            offers.push(ask.upcast());
        }
        col.append(&pane::flow(8, &offers));
    }

    // Places
    col.append(&spaced(label("Places", "muted", 11.0)));
    let places_box = vbox(0);
    let fill_places: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    {
        let places_box = places_box.clone();
        let again = fill_places.clone();
        let fill: Rc<dyn Fn()> = Rc::new(move || {
            clear_box(&places_box);
            let chips: Vec<gtk::Widget> = st(|s| s.places.clone())
                .into_iter()
                .map(|p| {
                    let shown = atlas::show(&p);
                    let again = again.clone();
                    let c = toggle_chip(&format!("{shown}  ✕"), true, move |_| {
                        st(|s| s.places.retain(|x| !(x.name == p.name && x.country == p.country)));
                        let f = again.borrow().clone();
                        if let Some(f) = f {
                            glib::idle_add_local_once(move || f());
                        }
                        propose(600);
                    });
                    set_name(&c, &format!("Remove {shown}"));
                    c.upcast()
                })
                .collect();
            places_box.append(&pane::flow(8, &chips));
        });
        *fill_places.borrow_mut() = Some(fill.clone());
        fill();
    }
    col.append(&places_box);
    let find = entry("Add a town, region or country", "Add a place");
    find.set_secondary_icon_name(Some(icon_name(G::Add)));
    let suggestions = vbox(2);
    let add_place: Rc<dyn Fn(Area)> = {
        let (find, suggestions, fill_places) = (find.clone(), suggestions.clone(), fill_places.clone());
        Rc::new(move |p: Area| {
            st(|s| {
                if !s.places.iter().any(|x| x.name == p.name && x.country == p.country) {
                    s.places.push(p.clone());
                }
            });
            find.set_text("");
            clear_box(&suggestions);
            if let Some(f) = fill_places.borrow().clone() {
                f();
            }
            propose(600);
        })
    };
    {
        let (suggestions, add_place) = (suggestions.clone(), add_place.clone());
        find.connect_changed(move |e| {
            clear_box(&suggestions);
            for p in atlas::find_places(&e.text()) {
                let shown = if p.is_country() {
                    format!("{} · whole country", p.name)
                } else {
                    format!("{} · {} outlet{}", atlas::show(&p), p.outlets, if p.outlets == 1 { "" } else { "s" })
                };
                let add_place = add_place.clone();
                let b = small_button(&shown, false, None, move || add_place(p.clone()));
                suggestions.append(&b);
            }
        });
    }
    {
        let add_place = add_place.clone();
        find.connect_activate(move |e| {
            if let Some(first) = atlas::find_places(&e.text()).into_iter().next() {
                add_place(first);
            }
        });
    }
    col.append(&find);
    col.append(&suggestions);
    let region = atlas::home(&system_region());
    if let Some(region) = region {
        if st(|s| s.places.len() == 1 && s.places[0] == region) {
            col.append(&text("Guessed from this computer's region. Add your town for local outlets and its own pages.", 12.0, "muted"));
        }
    }

    // Or start from something you have
    col.append(&spaced(label("Or start from something you have", "muted", 11.0)));
    let paste = entry("Paste a site you trust, a story or a PDF", "Start from a site you trust");
    paste.connect_activate(|e| {
        let t = e.text().trim().to_string();
        if !t.is_empty() {
            start_from(t);
        }
    });
    col.append(&paste);
    col.append(&text("What it is, the site it comes from and its neighbours join the list on the right.", 12.0, "muted"));
    col.append(&spaced(text(
        "Places and topics stay on this computer to choose outlets from the atlas. Checking a source asks that source directly; looking up your places asks Wikidata, and searches ask GDELT.",
        12.0,
        "muted",
    )));
    col.upcast()
}

fn start_from(text: String) {
    if let Some(old) = st(|s| s.beat_paste_stop.take()) {
        old.cancel();
    }
    let languages = st(|s| s.languages.clone());
    let (l, stop) = start_lookup(text, languages);
    st(|s| {
        s.beat_paste = Some(l);
        s.beat_paste_stop = Some(stop);
        s.beat_paste_merged = false;
    });
    start_painting();
}

/// A place the pasted start found joins the beat.
fn merge_pasted_places(l: &Lookup) {
    for c in l.snapshot() {
        if c.kind != "place" {
            continue;
        }
        let Some(place) = c.place else { continue };
        let added = st(|s| {
            if s.places.iter().any(|p| p.name == place.name) {
                false
            } else {
                s.places.push(place.clone());
                true
            }
        });
        if added {
            propose(600);
        }
    }
}

/// Every row the proposal and the pasted start have, without places, once each.
fn proposal_rows() -> Vec<Row> {
    let (bp, p) = st(|s| (s.beat_paste.clone(), s.proposal.clone()));
    let mut out: Vec<Row> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for l in [bp, p].into_iter().flatten() {
        for r in l.rows() {
            let (kind, key) = {
                let c = lock(&r);
                (c.kind.clone(), if c.url.is_empty() { c.name.clone() } else { c.url.clone() })
            };
            if kind == "place" || seen.contains(&key) {
                continue;
            }
            seen.push(key);
            out.push(r);
        }
    }
    out
}

fn focus_rank(c: &Candidate, focus: &str) -> usize {
    if focus.is_empty() {
        return 0;
    }
    let mix = src::mix_rows(std::slice::from_ref(c));
    if mix.iter().find(|m| m.1 > 0).is_some_and(|m| m.0 == focus) { 0 } else { 1 }
}

fn paint_proposal() {
    let Some(host) = st(|s| if s.beat_open { s.proposal_host.clone() } else { None }) else { return };
    clear_box(&host);
    let rows = proposal_rows();
    let snap: Vec<Candidate> = rows.iter().map(|r| lock(r).clone()).collect();
    let on: Vec<Candidate> = snap.iter().filter(|r| r.checked && r.state == "proposed").cloned().collect();
    let mix = src::mix_rows(&snap);
    let (p, bp, focus) = st(|s| (s.proposal.clone(), s.beat_paste.clone(), s.focus.clone()));
    let working = p.as_ref().is_some_and(|p| !p.is_done()) || bp.as_ref().is_some_and(|b| !b.is_done());
    let progress_text = p.as_ref().map(|p| p.progress()).unwrap_or_default();
    let title = head(&format!("Proposed: {} source{}", on.len(), if on.len() == 1 { "" } else { "s" }), 21.0, "ink");
    let progress: gtk::Widget = if working {
        row(8, &[spinner(18).upcast(), text(&progress_text, 12.0, "muted").upcast()]).upcast()
    } else {
        text(&if progress_text.is_empty() { String::new() } else { format!("from the source atlas · {progress_text}") }, 12.0, "muted").upcast()
    };
    let col = vbox(10);
    col.append(&split(&title, &progress, 12));
    col.append(&mix_bar(&mix, 0));
    col.append(&legend(&mix));

    type Holds = fn(&Candidate) -> bool;
    let groups: [(&str, Holds); 5] = [
        ("Outlets", |r| r.state != "left" && r.kind == "feed" && matches!(r.meta.get("scope").map(String::as_str).unwrap_or(""), "local" | "regional" | "national" | "wire" | "")),
        ("Records and searches", |r| r.state != "left" && (r.kind == "records" || r.kind == "search")),
        ("Pages to watch", |r| r.state != "left" && r.kind == "watch"),
        ("Also from what you pasted", |r| r.state != "left" && (r.kind == "story" || r.kind == "doc")),
        ("Left out", |r| r.state == "left"),
    ];
    let mut placed = vec![false; rows.len()];
    let list = vbox(0);
    let repaint: Rc<dyn Fn()> = Rc::new(paint_proposal);
    for (name, holds) in groups {
        let mut members: Vec<usize> = (0..rows.len()).filter(|&i| !placed[i] && holds(&snap[i])).collect();
        if members.is_empty() {
            continue;
        }
        members.sort_by(|&a, &b| focus_rank(&snap[a], &focus).cmp(&focus_rank(&snap[b], &focus)).then(snap[a].order.cmp(&snap[b].order)));
        for &i in &members {
            placed[i] = true;
        }
        let on_count = members.iter().filter(|&&i| snap[i].checked && snap[i].state == "proposed").count();
        let head_text = if name == "Left out" { format!("LEFT OUT · {}", members.len()) } else { format!("{name} · {on_count} of {}", members.len()) };
        let h = label(&head_text, "muted", 11.0);
        h.set_margin_top(12);
        h.set_margin_bottom(4);
        list.append(&h);
        for &i in &members {
            list.append(&candidate_row(&rows[i], repaint.clone()));
        }
    }
    if rows.is_empty() {
        list.append(&text(if working { "Finding outlets near your places and the records that fit your topics…" } else { &progress_text }, 13.5, "muted"));
    }
    col.append(&list);
    let start_rows: Rc<Vec<Row>> = Rc::new(rows.clone());
    let start = act(&if on.len() == 1 { "Start with this one".to_string() } else { format!("Start with these {}", on.len()) }, true, None, move || {
        let picked: Vec<Candidate> = start_rows.iter().map(|r| lock(r).clone()).filter(|r| r.checked && r.state == "proposed").collect();
        shell::work(move |ctx| start_wire(ctx, picked));
    });
    start.set_sensitive(!on.is_empty());
    let later = act("Not now", false, None, || {
        close_beat();
        shell::draw();
    });
    let help = text(
        "Each one was checked live: it answers, it published this month, and it isn't a copy of another pick. History from the last 30 days comes in after Start.",
        12.5,
        "muted",
    );
    let foot = split(&help, &row(8, &[later.upcast(), start.upcast()]), 16);
    foot.set_margin_top(14);
    col.append(&foot);
    host.append(&col);
}

fn close_beat() {
    let (a, b) = st(|s| {
        s.beat_open = false;
        s.proposal_gen += 1;
        (s.proposal_stop.take(), s.beat_paste_stop.take())
    });
    for c in [a, b].into_iter().flatten() {
        c.cancel();
    }
    core::set_setting("sources-setup", "done");
    guide::did("beat");
}

async fn start_wire(ctx: shell::Ctx, rows: Vec<Candidate>) -> Res<()> {
    use newsroom::dotnet_json::Json;
    let (topics, places) = st(|s| (s.topics.clone(), s.places.clone()));
    let keys: Vec<String> = core::all_topics().into_iter().filter(|t| topics.contains(&t.key)).map(|t| t.key).collect();
    core::set_setting("beat-topics", &keys.join(","));
    let list: Vec<Json> = places.iter().map(|p| Json::object().with("Name", &p.name).with("Country", &p.country).with("Lat", p.lat).with("Lon", p.lon)).collect();
    core::set_setting("beat-places", &Json::from(list).to_compact());
    close_beat();
    follow_rows(ctx, rows, false).await
}
