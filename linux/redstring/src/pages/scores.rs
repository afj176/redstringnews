//! Track records, alerts and research tiles on the Source wire (`scores.md`;
//! `windows/RedString/SourcesTab.cs`): the scores cache, the alert cards, the research tiles, a
//! source's history and the once-a-day pass over the sources your sources cite.
//!
//! Scores are built on the GTK thread from what the desk holds and kept in memory: rebuilt after
//! each refresh and when the Sources or Stories tab opens and they are older than 10 minutes.

use super::*;
use crate::pane;
use chrono::{Duration, Utc};
use newsroom::desk::Feed;
use newsroom::scores::{self, Alert, Call, Record, ResearchTile};
use newsroom::sources as src;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// What the tabs show about the sources.
pub struct Board {
    built: Instant,
    pub feeds: Vec<Feed>,
    pub records: HashMap<i64, Record>,
    pub alerts: Vec<Alert>,
    pub research: Vec<ResearchTile>,
    pub calls: Vec<Call>,
}

impl Board {
    pub fn record(&self, feed: i64) -> Record {
        self.records.get(&feed).cloned().unwrap_or_else(|| Record::new(feed))
    }

    /// Alerts other than `right`.
    pub fn to_look_at(&self) -> usize {
        scores::to_look_at(&self.alerts)
    }

    /// The kinds of alert a feed raises.
    pub fn raises(&self, feed: i64, kinds: &[&str]) -> bool {
        self.alerts.iter().any(|a| a.feed == feed && kinds.contains(&a.kind.as_str()))
    }
}

thread_local! {
    static BOARD: RefCell<Option<Rc<Board>>> = const { RefCell::new(None) };
}

/// The local time's offset from UTC now.
pub fn offset() -> Duration {
    Duration::seconds(chrono::Local::now().offset().local_minus_utc() as i64)
}

fn dismissed() -> HashSet<String> {
    core::setting("dismissed-alerts").split('\n').filter(|k| !k.is_empty()).map(String::from).collect()
}

fn build() -> Board {
    let now = Utc::now();
    let feeds = core::feeds();
    let articles = core::desk_articles();
    let records = scores::records(&feeds, &articles, now);
    let alerts = scores::alerts(&feeds, &records, &articles, now, offset(), &dismissed());
    let calls = core::research_calls(now - Duration::days(400));
    let research = scores::research(&calls, &core::run_cases(), now, offset());
    Board { built: Instant::now(), feeds, records: records.into_iter().map(|r| (r.feed, r)).collect(), alerts, research, calls }
}

/// The scores, rebuilt when there are none yet or they are older than 10 minutes.
pub fn board() -> Rc<Board> {
    let fresh = BOARD.with(|b| b.borrow().as_ref().filter(|b| b.built.elapsed().as_secs() < 600).cloned());
    match fresh {
        Some(b) => b,
        None => rebuild(),
    }
}

/// Builds the scores again now.
pub fn rebuild() -> Rc<Board> {
    let b = Rc::new(build());
    BOARD.with(|c| *c.borrow_mut() = Some(b.clone()));
    b
}

/// `Sources · {n} to look at` when there is something to look at.
pub fn sources_label() -> String {
    let n = board().to_look_at();
    if n > 0 { format!("Sources · {n} to look at") } else { "Sources".into() }
}

// ---- After a refresh: scores again, and once a day the sources your sources cite (5) ----------

/// Rebuilds the scores; once a local day checks the hosts the sources keep citing.
pub async fn after_refresh(ctx: &Ctx) -> Res<()> {
    rebuild();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    if core::setting("cited-day") == today {
        return Ok(());
    }
    core::set_setting("cited-day", &today);
    let b = board();
    let found: Vec<scores::Cited> = scores::cited(&b.feeds, &core::desk_articles(), Utc::now()).into_iter().take(5).collect();
    if found.is_empty() {
        core::set_setting("cited", "[]");
        return Ok(());
    }
    let view = core::sources_view()?;
    let sites: Vec<String> = found.iter().map(|c| c.url.clone()).collect();
    let checked = ctx.bg(move |c, r| core::discover_feeds(&view, &sites, r, c)).await?;
    let mut rows = Vec::new();
    for (site, mut cand) in checked {
        let Some(c) = found.iter().find(|c| c.url == site) else { continue };
        cand.why = scores::cited_why(c);
        cand.checked = true;
        cand.meta.insert("site".into(), site.clone());
        if cand.name.trim().is_empty() {
            cand.name = c.host.clone();
        }
        rows.push(cand);
    }
    core::set_setting("cited", &scores::saved_rows(&rows).to_string());
    Ok(())
}

// ---- Alerts (3.2) ----------------------------------------------------------------------------

fn alert_color(kind: &str) -> &'static str {
    match kind {
        "changed" | "copies" => "amber",
        "right" => "green",
        _ => "red",
    }
}

/// Adds a key to the dismissed alerts (the last 200 kept) and shows the tabs again.
pub fn dismiss(key: &str) {
    let mut keys: Vec<String> = core::setting("dismissed-alerts").split('\n').filter(|k| !k.is_empty() && *k != key).map(String::from).collect();
    keys.push(key.to_string());
    let skip = keys.len().saturating_sub(200);
    core::set_setting("dismissed-alerts", &keys[skip..].join("\n"));
    rebuild();
    shell::draw();
}

/// What an alert's action does (3.2).
pub fn act_on(a: &Alert) {
    match a.action.as_str() {
        "Pause it" => {
            core::feed_enabled(a.feed, false);
            rebuild();
            shell::draw();
        }
        "Follow the move" => {
            let Some(f) = board().feeds.iter().find(|f| f.id == a.feed).cloned() else { return };
            let id = f.id;
            let moved = f.moved.clone();
            shell::work(move |ctx| async move {
                core::move_feed(id, &moved)?;
                shell::draw();
                let ids = vec![id];
                let n = ctx.bg(move |c, r| core::wire_refresh_only(&ids, r, c)).await?;
                ctx.report(&if n == 1 { "Followed the move: 1 new story.".to_string() } else { format!("Followed the move: {n} new stories.") });
                rebuild();
                shell::draw();
                Ok(())
            });
        }
        "Open as a lead" => {
            let term = a.key.split(':').nth(1).unwrap_or("").to_string();
            super::wire::search_stories(&term);
        }
        _ => {
            if let Some(f) = board().feeds.iter().find(|f| f.id == a.feed).cloned() {
                spawn(history(f));
            }
        }
    }
}

fn link_button(title: &str, color: &str, size: f64, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    b.add_css_class("flat");
    add_dyn(&b, &format!("button& {{ color: {}; padding: 0; min-height: 0; background: none; box-shadow: none; border: none; font-size: {size}px; font-weight: 600; }}", css(color)));
    set_name(&b, title);
    b.set_halign(gtk::Align::Start);
    b.connect_clicked(move |_| action());
    b
}

fn dismiss_button(key: &str) -> gtk::Button {
    let key = key.to_string();
    let b = gtk::Button::with_label("×");
    b.add_css_class("flat");
    add_dyn(&b, &format!("button& {{ color: {}; padding: 0 4px; min-height: 0; min-width: 0; background: none; box-shadow: none; border: none; font-size: 15px; }}", css("muted")));
    set_name(&b, "Dismiss");
    b.set_tooltip_text(Some("Dismiss"));
    b.set_valign(gtk::Align::Start);
    b.connect_clicked(move |_| dismiss(&key));
    b
}

/// A card for an alert (screen 3): its kind, what was noticed and what to do, with a dismiss.
pub fn alert_card(a: &Alert, width: i32) -> gtk::Widget {
    let head_row = split(&label(a.heading(), alert_color(&a.kind), 10.0), &dismiss_button(&a.key), 6);
    let title = text(&a.title, 13.0, "ink").lines(3);
    title.set_tooltip_text(Some(&a.detail));
    let a2 = a.clone();
    let action = link_button(&a.action, "red", 12.0, move || act_on(&a2));
    let col = column(4, &[head_row.upcast(), title.upcast(), text(&a.detail, 11.5, "muted").lines(2).upcast(), action.upcast()]);
    let c = card(&col, 12);
    c.set_size_request(width, -1);
    c.set_hexpand(false);
    c.upcast()
}

/// A line of the side column: the kind and what was noticed.
pub fn alert_line(a: &Alert) -> gtk::Widget {
    let a2 = a.clone();
    let title = link_button(&a.title, "ink", 13.0, move || act_on(&a2));
    add_dyn(&title, "button& { font-weight: 400; }");
    if let Some(l) = title.child().and_downcast::<gtk::Label>() {
        l.set_wrap(true);
        l.set_xalign(0.0);
    }
    column(3, &[label(a.heading(), alert_color(&a.kind), 10.0).upcast(), title.upcast()]).upcast()
}

// ---- Research tiles (4.2) --------------------------------------------------------------------

fn tile_shape(dot_color: &str, name: &str, line1: (&str, &str), line2: gtk::Widget, tag: (&str, &str)) -> gtk::Box {
    let n = super::sources::narrow(text_in(name, Fam::Ui, 13.0, "ink", 600), 24);
    let l1 = super::sources::narrow(text(line1.0, 11.5, line1.1), 26);
    line2.set_hexpand(true);
    column(3, &[row(7, &[dot(dot_color, 7).upcast(), n]).upcast(), l1, split(&line2, &chip(tag.0, tag.1, false), 6).upcast()])
}

/// The border of a tile that is failing (red) or worth a look (amber).
pub fn tile_edge(b: &gtk::Button, color: &str) {
    let edge = match color {
        "red" => "#5A2A24",
        "amber" => "#5A4A2A",
        _ => return,
    };
    add_dyn(b, &format!("button&.tile {{ border-color: {e}; }} button&.tile:hover {{ border-color: {e}; }}", e = css(edge)));
}

fn research_tile(t: &ResearchTile) -> gtk::Widget {
    let color = match t.dot.as_str() {
        "red" => "red",
        "amber" => "amber",
        _ => "muted",
    };
    let line2: gtk::Widget = if t.key {
        link_button(&t.line2, "red", 11.5, || spawn(super::wire::wire_settings())).upcast()
    } else {
        super::sources::narrow(text(&t.line2, 11.5, if t.line2.starts_with("In RSN") { "soft" } else { "muted" }), 17)
    };
    let body = tile_shape(&t.dot, &t.name, (&t.line1, color), line2, ("Records", "blue"));
    let name = t.name.clone();
    let b = tile(&body, &t.name, None, move || spawn(research_history(name.clone())));
    tile_pad(&b, 12, 10, 12, 10);
    b.set_size_request(236, -1);
    b.set_hexpand(false);
    b.set_halign(gtk::Align::Start);
    tile_edge(&b, &t.dot);
    if let Some((_, host)) = super::sources::RESEARCH_SOURCES.iter().find(|(n, _)| *n == t.name) {
        b.set_tooltip_text(Some(&if core::research_resting(host) {
            format!("{host} asked to slow down; investigators try it again later.")
        } else {
            format!("Investigators read {host} when a case needs it. Click for its history.")
        }));
    }
    b.upcast()
}

thread_local! {
    static SHOW_ALL_RESEARCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The 18 research sources: the first 5 as tiles, the rest named in one line with Show all.
pub fn research_shelf() -> gtk::Widget {
    let b = board();
    let all = SHOW_ALL_RESEARCH.with(|s| s.get());
    let shown = if all { b.research.len() } else { 5.min(b.research.len()) };
    let tiles: Vec<gtk::Widget> = b.research.iter().take(shown).map(research_tile).collect();
    let mut kids: Vec<gtk::Widget> = vec![
        section_title(
            &format!("Research sources · {}, built in, no account", b.research.len()),
            Some(text("Investigators use these on every case", 12.0, "muted").upcast()),
        )
        .upcast(),
        pane::flow(10, &tiles).upcast(),
    ];
    if shown < b.research.len() {
        let rest: Vec<String> = b.research[shown..].iter().map(|t| t.name.clone()).collect();
        let line = text(&format!("+ {} more working normally: {}", rest.len(), rest.join(", ")), 12.5, "soft").lines(2);
        line.set_hexpand(true);
        let more = link_button("Show all", "red", 12.5, || {
            SHOW_ALL_RESEARCH.with(|s| s.set(true));
            shell::draw();
        });
        more.set_valign(gtk::Align::Start);
        kids.push(split(&line, &more, 10).upcast());
    }
    column(12, &kids).upcast()
}

// ---- A source's history (4.3) ------------------------------------------------------------------

fn bucket_color(b: &str) -> &'static str {
    match b {
        "none" => "#2E2620",
        "little" => "#4A332A",
        "some" => "#8A4036",
        "most" => "#B94A3F",
        "nearly all" => "#C8302A",
        _ => "",
    }
}

fn month_strip(months: &[f64]) -> gtk::Widget {
    let now = chrono::Local::now();
    let cells: Vec<gtk::Widget> = months
        .iter()
        .enumerate()
        .map(|(i, &share)| {
            let back = 11 - i as i32;
            let (mut y, mut m) = (chrono::Datelike::year(&now), chrono::Datelike::month(&now) as i32 - back);
            while m < 1 {
                m += 12;
                y -= 1;
            }
            let name = chrono::NaiveDate::from_ymd_opt(y, m as u32, 1).map(|d| d.format("%b %Y").to_string()).unwrap_or_default();
            let bucket = scores::bucket(share);
            let cell = vbox(0);
            cell.set_size_request(30, 22);
            cell.set_hexpand(true);
            let style = if bucket == "empty" {
                format!("& {{ border: 1px solid {}; border-radius: 3px; }}", css("edge"))
            } else {
                format!("& {{ background-color: {}; border-radius: 3px; }}", css(bucket_color(bucket)))
            };
            add_dyn(&cell, &style);
            let tip = if share < 0.0 { format!("{name}: nothing") } else { format!("{name}: {}% own reporting ({bucket})", (share * 100.0).round_ties_even()) };
            cell.set_tooltip_text(Some(&tip));
            let month = label(&name[..3.min(name.len())], "muted", 9.5);
            column(3, &[cell.upcast(), month.upcast()]).upcast()
        })
        .collect();
    let strip = hbox(4);
    for c in cells {
        c.set_hexpand(true);
        strip.append(&c);
    }
    let legend: Vec<gtk::Widget> = std::iter::once(text("Share of its reports with own reporting:", 11.5, "muted").upcast())
        .chain(["none", "little", "some", "most", "nearly all"].iter().map(|b| {
            let sq = vbox(0);
            sq.set_size_request(14, 10);
            sq.set_valign(gtk::Align::Center);
            add_dyn(&sq, &format!("& {{ background-color: {}; border-radius: 2px; }}", css(bucket_color(b))));
            row(5, &[sq.upcast(), text(b, 11.5, "muted").upcast()]).upcast()
        }))
        .collect();
    column(8, &[strip.upcast(), pane::flow(12, &legend).upcast()]).upcast()
}

fn stat(n: &str, what: &str) -> gtk::Widget {
    column(0, &[text(n, 20.0, "ink").nowrap().upcast(), label(what, "muted", 10.5).nowrap().upcast()]).upcast()
}

fn kind_name(kind: &str) -> &'static str {
    match kind {
        "records" => "Records",
        "search" => "Search",
        "watch" => "Watched page",
        "doc" => "Document",
        _ => "Feed",
    }
}

/// A followed source's history: what it is, its 12 months, its numbers and its newest stories.
pub async fn history(f: Feed) {
    let b = board();
    let r = b.record(f.id);
    let col = vbox(14);
    let site = f.meta.get("site").cloned().unwrap_or_else(|| f.url.clone());
    let added = fmt::parse_utc(&f.added).map(|d| format!("added {}", fmt::day_month_year(&d))).unwrap_or_default();
    let status = if !f.enabled { "Paused".to_string() } else if f.status == "Ready" { "Waiting for the first refresh".to_string() } else { f.status.clone() };
    col.append(&text(&src::join(&[kind_name(&f.kind), &fmt::host(&site), &added, &status]), 13.0, "soft").lines(3));
    if f.kind != "doc" {
        col.append(&label("Track record, last 12 months", "muted", 11.0));
        col.append(&month_strip(&r.months));
        col.append(&pane::flow(
            24,
            &[
                stat(&fmt::n0(r.stories as i64), "Stories"),
                stat(&r.first.to_string(), "First on"),
                stat(&r.held.to_string(), "Held up"),
                stat(&if r.stories == 0 { "–".to_string() } else { format!("{}%", (r.own * 100.0).round_ties_even()) }, "Own reporting"),
            ],
        ));
    }
    let mut stories: Vec<core::Article> = core::articles().into_iter().filter(|a| a.feed == f.id).collect();
    stories.sort_by(|a, b| fmt::sort_date(&b.date).cmp(&fmt::sort_date(&a.date)).then(b.id.cmp(&a.id)));
    if !stories.is_empty() {
        col.append(&label("Newest stories", "muted", 11.0));
        let list = vbox(2);
        for a in stories.iter().take(10) {
            let url = a.url.clone();
            let title = link_button(&a.title, "ink", 13.0, move || shell::open_url(&url));
            add_dyn(&title, "button& { font-weight: 400; }");
            if let Some(l) = title.child().and_downcast::<gtk::Label>() {
                l.set_ellipsize(pango::EllipsizeMode::End);
                l.set_xalign(0.0);
            }
            title.set_hexpand(true);
            list.append(&split(&title, &text(&fmt::ago(&a.date), 12.0, "muted").nowrap(), 10));
        }
        col.append(&list);
    }
    // The tile's menu, here too.
    let (id, enabled, kind, url) = (f.id, f.enabled, f.kind.clone(), f.url.clone());
    let mut actions: Vec<gtk::Widget> = Vec::new();
    if kind != "doc" {
        actions.push(
            small_button(if enabled { "Pause" } else { "Resume" }, false, Some(if enabled { G::Stop } else { G::Play }), move || {
                core::feed_enabled(id, !enabled);
                rebuild();
                shell::draw();
            })
            .upcast(),
        );
    }
    if !f.moved.is_empty() {
        let a = Alert { kind: "failing".into(), key: String::new(), feed: id, title: String::new(), detail: String::new(), action: "Follow the move".into() };
        actions.push(small_button("Follow the move", false, None, move || act_on(&a)).upcast());
    }
    let site2 = site.clone();
    actions.push(small_button("Open site", false, Some(G::Globe), move || shell::open_url(&site2)).upcast());
    actions.push(
        small_button("Remove", false, Some(G::Delete), move || {
            let url = url.clone();
            spawn(async move {
                if dialogs::confirm("Remove this source?", &format!("{url}\n\nStories already collected are kept."), "Remove").await {
                    core::remove_feed(id);
                    rebuild();
                    shell::draw();
                }
            });
        })
        .upcast(),
    );
    col.append(&pane::flow(8, &actions));
    col.set_size_request(560, -1);
    let d = dialogs::new(&src::source_name(&f), &col, None, "Close", dialogs::Default::Close, 720);
    d.run().await;
}

/// A research source's history: how it answered in the last 30 days.
pub async fn research_history(name: String) {
    let b = board();
    let tools = scores::tools_of(&name);
    let now = Utc::now();
    let since = now - Duration::days(30);
    let mut calls: Vec<&Call> = b.calls.iter().filter(|c| tools.contains(&c.tool.as_str())).filter(|c| newsroom::wire::parse_when(&c.at).is_some_and(|d| d >= since)).collect();
    calls.reverse();
    let col = vbox(12);
    let tile = b.research.iter().find(|t| t.name == name);
    col.append(&text(&src::join(&["Records", "built in, no account", tile.map(|t| t.line1.as_str()).unwrap_or("")]), 13.0, "soft"));
    if let Some(t) = tile {
        if t.key {
            col.append(&link_button(&t.line2, "red", 13.0, || spawn(super::wire::wire_settings())));
        }
    }
    col.append(&label("Last 30 days", "muted", 11.0));
    if calls.is_empty() {
        col.append(&text("No questions in the last 30 days.", 13.0, "muted"));
    }
    let list = vbox(2);
    for c in calls.iter().take(200) {
        let when = newsroom::wire::parse_when(&c.at).map(|d| scores::when(d, now, offset())).unwrap_or_default();
        let what = if c.ok { "answered".to_string() } else { c.note.clone() };
        list.append(&text(&format!("{when} · {what}"), 13.0, if c.ok { "soft" } else if c.note == "down" { "red" } else { "amber" }));
    }
    col.append(&list);
    col.set_size_request(460, -1);
    let d = dialogs::new(&name, &col, None, "Close", dialogs::Default::Close, 620);
    d.run().await;
}
