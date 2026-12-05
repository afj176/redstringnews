//! Source wire (spec/ui.md 7).

use super::*;
use crate::core::{self, Article};
use crate::fmt;
use crate::pane;
use crate::shared::{t, tf};
use crate::shell::{self, job, Ctx};
use crate::theme::*;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

struct State {
    query: String,
    publisher: String,
    limit: usize,
}

impl Default for State {
    fn default() -> Self {
        State { query: String::new(), publisher: String::new(), limit: 30 }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn draw() -> gtk::Widget {
    let articles = Rc::new(core::articles());
    let mut counts: HashMap<String, i64> = HashMap::new();
    for a in articles.iter() {
        *counts.entry(a.domain()).or_default() += 1;
    }
    let mut publishers: Vec<(String, i64)> = counts.into_iter().collect();
    publishers.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    let title = page_title(
        &t("wire.title"),
        &tf("wire.subtitle", &[("stories", &fmt::n0(articles.len() as i64)), ("publishers", &publishers.len().to_string())]),
        &[job(&t("desk.refreshWire"), true, Some(G::Refresh), refresh_wire).upcast()],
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
    let main = column(12, &[split(&search, &combo_, 12).upcast(), list.clone().upcast()]);
    refill();

    let side = column(16, &[feeds_card(), while_open_card(), memory_card(), research_card(), add_story_card()]);
    let ms = pane::main_side(&main, &side, 340, false);
    sheet(&[title.upcast(), ms.upcast()]).upcast()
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
    col.append(&split(&label(&a.domain(), "amber", 11.0), &label(&fmt::ago(&a.date), "muted", 11.0), 12));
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

fn feeds_card() -> gtk::Widget {
    let feeds = core::feeds();
    let col = vbox(10);
    col.append(&section_title(&t("wire.feeds.title"), Some(count(feeds.iter().filter(|f| f.enabled).count() as i64).upcast())));
    for f in &feeds {
        let host = fmt::host(&f.url).replace("www.", "").replace("feeds.", "");
        let name = text(&host, 14.0, "ink").lines(1);
        name.set_tooltip_text(Some(&f.url));
        let ok = f.status == "Ready" || f.status.contains("new");
        let status = if ok { text(&f.status, 12.0, "muted") } else { text(&tf("wire.feeds.failed", &[("status", &f.status)]), 12.0, "red") }.lines(2);
        let id = f.id;
        let (tg, _) = toggle(None, f.enabled, None, &host, move |on| core::feed_enabled(id, on));
        let url = f.url.clone();
        let rm = icon_button(G::Delete, &tf("wire.feeds.remove.accessibleName", &[("host", &host)]), move || {
            let url = url.clone();
            spawn(async move {
                if dialogs::confirm(&t("wire.feeds.remove.confirm.title"), &tf("wire.feeds.remove.confirm.body", &[("url", &url)]), &t("wire.feeds.remove.confirm.yes")).await {
                    core::remove_feed(id);
                    shell::draw();
                }
            });
        });
        col.append(&split(&column(1, &[name.upcast(), status.upcast()]), &row(2, &[tg.upcast(), rm.upcast()]), 12));
    }
    let addr = entry(&t("wire.feeds.address.placeholder"), &t("wire.feeds.address.accessibleName"));
    let add = {
        let addr = addr.clone();
        move || {
            let url = addr.text().to_string();
            shell::try_(|| {
                core::add_feed(&url)?;
                shell::draw();
                shell::report(&t("wire.feeds.added"));
                Ok(())
            });
        }
    };
    let add = Rc::new(add);
    let add2 = add.clone();
    addr.connect_activate(move |_| add2());
    col.append(&split(&addr, &act(&t("wire.feeds.add"), false, None, move || add()), 8));
    card(&col, 16).upcast()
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
    card(&col, 16).upcast()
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
    card(&col, 16).upcast()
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
    card(&col, 16).upcast()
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

fn add_story_card() -> gtk::Widget {
    let col = vbox(10);
    col.append(&section_title(&t("wire.intake.title"), None));
    let url = entry(&t("wire.intake.url.placeholder"), &t("wire.intake.url.header"));
    let headline = entry("", &t("wire.intake.headline.header"));
    col.append(&with_header(&t("wire.intake.url.header"), &url));
    col.append(&with_header(&t("wire.intake.headline.header"), &headline));
    col.append(&job(&t("wire.intake.retrieve"), false, None, move |ctx| {
        let url = url.text().to_string();
        let title = headline.text().to_string();
        async move {
            if title.trim().is_empty() {
                return Err(t("wire.intake.error.noHeadline"));
            }
            ctx.report(&t("wire.intake.report.retrieving"));
            let u2 = url.clone();
            let body = ctx.bg(move |c, _| core::wire_extract(&u2, c)).await?;
            let added = core::add_article(&title, &url, &body, &fmt::now_iso())?;
            if shell::app().section.get() == shell::Section::Wire {
                shell::draw();
            }
            ctx.report(&t(if added { "wire.intake.report.added" } else { "wire.intake.report.duplicate" }));
            Ok(())
        }
    }));
    card(&col, 16).upcast()
}
