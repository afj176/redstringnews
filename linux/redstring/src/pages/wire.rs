//! Source wire (spec/ui.md 7).

use super::*;
use crate::core::{self, Article};
use crate::fmt;
use crate::pane;
use crate::shared::{t, tf};
use crate::shell::{self, job, Ctx};
use crate::theme::*;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

struct State {
    query: String,
    publisher: String,
    limit: usize,
    /// The followed sources by id, for each story's source line.
    names: Rc<HashMap<i64, core::Feed>>,
    board: Option<Rc<scores::Board>>,
}

impl Default for State {
    fn default() -> Self {
        State { query: String::new(), publisher: String::new(), limit: 30, names: Rc::new(HashMap::new()), board: None }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// The page: title, the Stories | Sources tabs, and the chosen tab (ui.md 7).
pub fn draw() -> gtk::Widget {
    let feeds = core::feeds();
    let set_up = core::setting("sources-setup") == "done";
    let tab = sources::tab(set_up);
    let following = feeds.iter().filter(|f| f.kind != "doc").count();
    let subtitle = if tab == "sources" {
        format!("{following} source{} you follow · {} research sources built in", if following == 1 { "" } else { "s" }, sources::RESEARCH_SOURCES.len())
    } else {
        stories_subtitle(&feeds, following)
    };
    let title = page_title(
        &t("wire.title"),
        &subtitle,
        &[
            act("Settings", false, None, || spawn(wire_settings())).upcast(),
            job(&t("desk.refreshWire"), true, Some(G::Refresh), refresh_wire).upcast(),
        ],
    );
    let tabs = selector(&[("Stories".to_string(), None), (scores::sources_label(), None)], if tab == "sources" { 1 } else { 0 }, |i| {
        let key = if i == 1 { "sources" } else { "stories" };
        if sources::set_tab(key) {
            shell::draw();
        }
    });
    let body = if tab == "sources" { sources::draw(&feeds) } else { stories_tab(&feeds) };
    sheet(&[title.upcast(), tabs.upcast(), body]).upcast()
}

/// `{n} stories today from {m} sources · checked {ago}` (scores.md 7).
fn stories_subtitle(feeds: &[core::Feed], following: usize) -> String {
    let now = chrono::Utc::now();
    let latest = feeds.iter().filter_map(|f| newsroom::wire::parse_when(&f.ok).filter(|_| !f.ok.is_empty())).max();
    let Some(latest) = latest else {
        return format!("{following} source{} you follow · not checked yet", if following == 1 { "" } else { "s" });
    };
    let day = now - chrono::Duration::days(1);
    let today = core::desk_articles().iter().filter(|a| !a.seen.is_empty() && newsroom::wire::parse_when(&a.seen).is_some_and(|d| d >= day)).count();
    let enabled = feeds.iter().filter(|f| f.enabled).count();
    format!(
        "{} stor{} today from {enabled} source{} · checked {}",
        fmt::n0(today as i64),
        if today == 1 { "y" } else { "ies" },
        if enabled == 1 { "" } else { "s" },
        newsroom::sources::ago(latest, now)
    )
}

/// Opens the Stories tab searching `term` (an alert's "Open as a lead").
pub fn search_stories(term: &str) {
    with(&STATE, |s| {
        s.query = term.to_string();
        s.publisher.clear();
        s.limit = 30;
    });
    sources::set_tab("stories");
    if shell::app().section.get() == shell::Section::Wire {
        shell::draw();
    } else {
        shell::go(shell::Section::Wire);
    }
}

/// The Wire settings dialog: the parts that were the page's side cards.
pub async fn wire_settings() {
    let body = column(20, &[while_open_card(), research_card(), memory_card()]);
    body.set_size_request(520, -1);
    let d = dialogs::new("Wire settings", &body, Some("Done"), "", dialogs::Default::Primary, 760);
    d.close_button.set_visible(false);
    d.run().await;
    shell::draw();
}

/// The Stories tab: what the sources brought in, and a side column about the sources.
fn stories_tab(feeds: &[core::Feed]) -> gtk::Widget {
    let board = scores::board();
    let names: Rc<HashMap<i64, core::Feed>> = Rc::new(feeds.iter().map(|f| (f.id, f.clone())).collect());
    with(&STATE, |s| {
        s.names = names.clone();
        s.board = Some(board.clone());
    });
    let articles = Rc::new(core::articles());
    let mut counts: HashMap<String, i64> = HashMap::new();
    for a in articles.iter() {
        *counts.entry(a.domain()).or_default() += 1;
    }
    let mut publishers: Vec<(String, i64)> = counts.into_iter().collect();
    publishers.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let count_line = text(
        &tf("wire.subtitle", &[("stories", &fmt::n0(articles.len() as i64)), ("publishers", &publishers.len().to_string())]),
        13.0,
        "muted",
    );

    let list = vbox(8);
    let refill: Rc<dyn Fn()> = {
        let list = list.clone();
        let articles = articles.clone();
        Rc::new(move || fill_list(&list, &articles))
    };
    let (query, publisher) = with(&STATE, |s| (s.query.clone(), s.publisher.clone()));
    let search = entry(&t("wire.search.placeholder"), &t("wire.search.accessibleName"));
    search.set_text(&query);
    search.set_secondary_icon_name(Some(icon_name(G::Search)));
    {
        let refill = refill.clone();
        search.connect_changed(move |e| {
            with(&STATE, |s| {
                s.query = e.text().to_string();
                s.limit = 30;
            });
            refill();
        });
    }
    let mut items = vec![t("wire.publisher.all")];
    items.extend(publishers.iter().map(|(d, c)| tf("wire.publisher.item", &[("domain", d), ("count", &c.to_string())])));
    let sel = publishers.iter().position(|(d, _)| *d == publisher).map(|i| i + 1).unwrap_or(0);
    let pubs: Vec<String> = publishers.iter().map(|(d, _)| d.clone()).collect();
    let combo_ = {
        let refill = refill.clone();
        combo(&items, sel, 210, &t("wire.publisher.accessibleName"), move |i| {
            with(&STATE, |s| {
                s.publisher = if i == 0 { String::new() } else { pubs.get(i - 1).cloned().unwrap_or_default() };
                s.limit = 30;
            });
            refill();
        })
    };
    let main = column(12, &[count_line.upcast(), split(&search, &combo_, 12).upcast(), list.clone().upcast()]);
    main.set_hexpand(true);
    refill();
    let side = side_column(feeds, &board);
    side.set_size_request(340, -1);
    side.set_valign(gtk::Align::Start);
    side.set_hexpand(false);
    let g = hbox(22);
    g.append(&main);
    g.append(&side);
    // Side by side when there is room; the side column under the list below 900.
    let (g2, s2) = (g.clone(), side.clone());
    pane::watch(&g, move |w| {
        let narrow = w < 900;
        let want = if narrow { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal };
        if g2.orientation() != want {
            let (g3, s3) = (g2.clone(), s2.clone());
            glib::idle_add_local_once(move || {
                g3.set_orientation(want);
                g3.set_spacing(if narrow { 18 } else { 22 });
                s3.set_size_request(if narrow { -1 } else { 340 }, -1);
            });
        }
    })
    .upcast()
}

/// Add a source, Noticed about your sources, Your mix (scores.md 7).
fn side_column(feeds: &[core::Feed], board: &scores::Board) -> gtk::Box {
    let col = vbox(12);
    // Add a source: Enter switches to Sources and looks the text up there.
    let add = entry("Paste a site, article, PDF or a name", "Add a source");
    add.connect_activate(|e| {
        let t = e.text().trim().to_string();
        if !t.is_empty() {
            sources::look_up(&t);
        }
    });
    col.append(&card(&column(10, &[head("Add a source", 18.0, "ink").upcast(), add.upcast(), text("The same box as on Sources. Results open there.", 12.0, "muted").upcast()]), 16));
    // Noticed about your sources.
    let noticed = vbox(10);
    noticed.append(&head("Noticed about your sources", 18.0, "ink"));
    if board.alerts.is_empty() {
        noticed.append(&text("Nothing unusual. Track records grow with every refresh.", 12.5, "muted"));
    }
    for a in board.alerts.iter().take(3) {
        noticed.append(&scores::alert_line(a));
    }
    let open = act("Open Sources", false, None, || {
        sources::set_tab("sources");
        shell::draw();
    });
    open.set_halign(gtk::Align::Start);
    noticed.append(&open);
    col.append(&card(&noticed, 16));
    // Your mix.
    let mix = newsroom::sources::mix(feeds);
    let thin = newsroom::sources::thin(&mix);
    let total: usize = mix.iter().map(|m| m.1).sum();
    let segments: Vec<(f64, String)> =
        if total == 0 { Vec::new() } else { mix.iter().filter(|m| m.1 > 0).map(|(p, n)| (*n as f64 / total as f64, hex(sources::part_color(p)))).collect() };
    let bar = segment_bar(8, 4.0, "edge", segments, None);
    bar.set_tooltip_text(Some(&mix.iter().filter(|m| m.1 > 0).map(|(p, n)| newsroom::sources::legend(p, *n)).collect::<Vec<_>>().join("\n")));
    let words = if thin.is_empty() { "Balanced.".to_string() } else { format!("Thin on {}.", &newsroom::sources::legend(&thin, 0)[2..]) };
    col.append(&card(&column(8, &[head("Your mix", 18.0, "ink").upcast(), bar.upcast(), text(&words, 12.5, "muted").upcast()]), 16));
    col
}

fn fill_list(list: &gtk::Box, articles: &Rc<Vec<Article>>) {
    clear_box(list);
    let (query, publisher, limit) = with(&STATE, |s| (s.query.clone(), s.publisher.clone(), s.limit));
    let scope: Vec<Article> = if publisher.is_empty() { articles.as_ref().clone() } else { articles.iter().filter(|a| a.domain() == publisher).cloned().collect() };
    let found = core::search_articles(&scope, &query, limit + 1);
    if found.is_empty() {
        if articles.is_empty() {
            list.append(&empty(
                G::Megaphone,
                &t("wire.empty.title"),
                &t("wire.empty.body"),
                &[job(&t("desk.refreshWire"), true, None, refresh_wire).upcast()],
            ));
        } else {
            list.append(&text(&t("wire.noMatch"), 14.0, "muted"));
        }
        return;
    }
    for a in found.iter().take(limit) {
        list.append(&story_card(a));
    }
    if found.len() > limit {
        let l2 = list.clone();
        let arts = articles.clone();
        list.append(&act(&t("wire.showMore"), false, None, move || {
            with(&STATE, |s| s.limit += 30);
            fill_list(&l2, &arts);
        }));
    }
}

fn story_card(a: &Article) -> gtk::Widget {
    let col = vbox(6);
    col.append(&split(&source_line(a), &label(&fmt::ago(&a.date), "muted", 11.0).nowrap(), 12));
    col.append(&head(&a.title, 18.0, "ink").lines(3));
    if !a.body.is_empty() {
        col.append(&text(&fmt::take(&a.body, 420), 13.5, "muted").lines(2));
    }
    let title = a.title.clone();
    let url = a.url.clone();
    let art = a.clone();
    col.append(&row(
        8,
        &[
            job(&t("common.investigate"), false, Some(G::Search), move |c| investigate(c, title.clone())).upcast(),
            act(&t("common.openSource"), false, Some(G::OpenInNewWindow), move || shell::open_url(&url)).upcast(),
            icon_button(G::Attach, &t("wire.story.attach.tooltip"), move || {
                let art = art.clone();
                shell::work(move |c| attach(c, art));
            })
            .upcast(),
        ],
    ));
    if !core::exhibits(a.id).is_empty() {
        col.append(&cases::media_controls(a.id));
    }
    card(&col, 14).upcast()
}

/// Who a story came from: its source's name (or the domain), how its scoops held up, and a
/// Watch tag for a watched page's change (scores.md 7).
fn source_line(a: &Article) -> gtk::Widget {
    let (names, board) = with(&STATE, |s| (s.names.clone(), s.board.clone()));
    let feed = if a.feed != 0 { names.get(&a.feed) } else { None };
    let name = feed.map(newsroom::sources::source_name).unwrap_or_else(|| a.domain());
    let mut kids: Vec<gtk::Widget> = vec![label(&name, "amber", 11.0).nowrap().upcast()];
    if let Some(f) = feed {
        if let Some(r) = board.as_ref().map(|b| b.record(f.id)).filter(|r| r.first >= 3) {
            kids.push(text(&format!("· scoops hold up {} of {}", r.held, r.first), 12.0, "green").nowrap().upcast());
        }
        if f.kind == "watch" {
            kids.push(chip("Watch", "amber", false).upcast());
        }
    }
    row(8, &kids).upcast()
}

/// Attach (9.11): copy a picture, video or recording into media/ and pin it to the story.
pub async fn attach(ctx: Ctx, a: Article) -> Res<()> {
    let exts: Vec<String> = [".png", ".jpg", ".jpeg", ".wav", ".mp4", ".mov"].iter().map(|s| s.to_string()).collect();
    let files = pick_files(exts, false).await;
    let Some(path) = files.into_iter().next() else { return Ok(()) };
    let id = a.id;
    ctx.bg(move |_, _| {
        let kept = core::keep_media(&path)?;
        core::exhibit(id, &kept, "", "")?;
        Ok(())
    })
    .await?;
    ctx.report(&tf("exhibit.attached", &[("title", &a.title)]));
    shell::draw();
    Ok(())
}


fn while_open_card() -> gtk::Widget {
    let col = vbox(10);
    col.append(&section_title(&t("wire.whileOpen.title"), None));
    let (auto, auto_sw) = toggle(Some(&t("wire.whileOpen.automatic")), core::setting("automatic") == "yes", on_off(), "", |_| {});
    let (comm, comm_sw) = toggle(Some(&t("wire.whileOpen.commission")), core::setting("commission") == "yes", on_off(), "", |_| {});
    {
        let c2 = comm_sw.clone();
        auto_sw.connect_active_notify(move |s| {
            core::set_setting("automatic", if s.is_active() { "yes" } else { "no" });
            if !s.is_active() && c2.is_active() {
                c2.set_active(false);
            }
        });
        let a2 = auto_sw.clone();
        comm_sw.connect_active_notify(move |s| {
            core::set_setting("commission", if s.is_active() { "yes" } else { "no" });
            if s.is_active() && !a2.is_active() {
                a2.set_active(true);
            }
        });
    }
    col.append(&auto);
    col.append(&comm);
    let (mini, _) = toggle(Some(&t("tray.settings.minimize")), core::setting("tray-minimize") != "off", on_off(), "", |on| core::set_setting("tray-minimize", if on { "on" } else { "off" }));
    let (close, _) = toggle(Some(&t("tray.settings.close")), core::setting("tray-close") == "on", on_off(), "", |on| core::set_setting("tray-close", if on { "on" } else { "off" }));
    col.append(&column(6, &[mini.upcast(), close.upcast(), text(&t("tray.settings.help"), 12.0, "muted").upcast()]));
    col.upcast()
}

fn memory_card() -> gtk::Widget {
    let h = core::holdings();
    let col = vbox(10);
    col.append(&section_title(&t("memorySettings.title"), None));
    col.append(&text(&t("memorySettings.body"), 13.0, "muted"));
    let stat = |n: i64, key: &str| -> gtk::Widget { column(0, &[text(&fmt::n0(n), 20.0, "ink").upcast(), label(&t(key), "muted", 11.5).upcast()]).upcast() };
    col.append(&pane::flow(
        18,
        &[
            stat(h.sources, "memorySettings.stat.sources"),
            stat(h.passages, "memorySettings.stat.passages"),
            stat(h.embedded, "memorySettings.stat.embedded"),
            stat(h.facts, "memorySettings.stat.facts"),
            stat(h.parties, "memorySettings.stat.parties"),
        ],
    ));
    col.append(&pane::flow(
        8,
        &[
            act(&t("memorySettings.openMemory"), true, Some(G::Library), || shell::go(shell::Section::Memory)).upcast(),
            job(&t("memorySettings.index"), h.passages > h.embedded, Some(G::Search), |ctx| async move {
                let n = ctx.bg(|c, r| core::vectors_catch_up(None, r, c)).await?;
                ctx.report(&if n == 0 { t("memorySettings.index.upToDate") } else { tf("memorySettings.index.done", &[("n", &n.to_string())]) });
                shell::draw();
                Ok(())
            })
            .upcast(),
            job(&t("memorySettings.readWire"), false, Some(G::Library), |ctx| async move {
                let model = require_model()?;
                let n = ctx.bg(move |c, r| core::read_wire(25, &model, r, c)).await?;
                ctx.report(&tf("memorySettings.readWire.done", &[("n", &n.to_string()), ("facts", &fmt::n0(core::holdings().facts))]));
                shell::draw();
                Ok(())
            })
            .upcast(),
        ],
    ));
    col.append(&text(&t("memorySettings.footnote"), 12.0, "muted"));
    col.upcast()
}

fn research_card() -> gtk::Widget {
    let col = vbox(10);
    col.append(&section_title(&t("research.title"), None));
    col.append(&text(&t("research.body"), 13.0, "muted"));
    let steps = [6, 12, 20, 30];
    let current: i64 = core::setting("research-steps").parse().unwrap_or(12);
    let sel = steps.iter().position(|s| *s == current).unwrap_or(0);
    let items: Vec<String> = steps.iter().map(|s| t(&format!("research.depth.{s}"))).collect();
    let c = combo(&items, sel, 0, &t("research.depth.header"), move |i| core::set_setting("research-steps", &steps[i].to_string()));
    c.set_halign(gtk::Align::Fill);
    col.append(&with_header(&t("research.depth.header"), &c));
    col.append(&label(&t("research.optional"), "soft", 12.0));
    col.append(&key_field("brave-key", "research.brave", true));
    col.append(&key_field("data-gov-key", "research.dataGov", true));
    col.append(&key_field("sec-contact", "research.sec", false));
    col.upcast()
}

/// KeyField(setting, header, placeholder, help, secret).
fn key_field(setting: &'static str, key: &str, secret: bool) -> gtk::Widget {
    let header = t(&format!("{key}.header"));
    let placeholder = t(&format!("{key}.placeholder"));
    let help = t(&format!("{key}.help"));
    let stored = core::setting(setting);
    let (boxw, get): (gtk::Widget, Rc<dyn Fn() -> String>) = if secret {
        let p = gtk::PasswordEntry::new();
        p.set_show_peek_icon(true);
        p.set_placeholder_text(Some(&if stored.is_empty() { placeholder.clone() } else { t("keyField.savedPlaceholder") }));
        p.set_hexpand(true);
        set_name(&p, &header);
        let p2 = p.clone();
        (p.upcast(), Rc::new(move || p2.text().to_string()))
    } else {
        let e = entry(if stored.is_empty() { &placeholder } else { &stored }, &header);
        let e2 = e.clone();
        (e.upcast(), Rc::new(move || e2.text().to_string()))
    };
    let apply = move || {
        if setting == "sec-contact" {
            core::set_sec_contact(&core::setting("sec-contact"));
        }
    };
    let save = {
        let get = get.clone();
        let header = header.clone();
        move || {
            let v = get().trim().to_string();
            core::set_setting(setting, &v);
            apply();
            shell::draw();
            shell::report(&tf(if v.is_empty() { "keyField.report.cleared" } else { "keyField.report.saved" }, &[("header", &header)]));
        }
    };
    let actions: gtk::Widget = if stored.is_empty() {
        act(&t("keyField.save"), false, None, save).upcast()
    } else {
        row(
            8,
            &[
                act(&t("keyField.replace"), false, None, save).upcast(),
                act(&t("keyField.remove"), false, None, move || {
                    core::set_setting(setting, "");
                    apply();
                    shell::draw();
                })
                .upcast(),
            ],
        )
        .upcast()
    };
    actions.set_valign(gtk::Align::End);
    let s = split(&with_header(&header, &boxw), &actions, 8);
    column(4, &[s.upcast(), text(&help, 12.0, "muted").upcast()]).upcast()
}

