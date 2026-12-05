//! Case files (spec/ui.md 9, 9.1, 9.10–9.13). The case view is shared with the Archive.

use super::*;
use crate::core::{self, Article, CaseFile, Exhibit, Fact, Link};
use crate::fmt;
use crate::pane;
use crate::shared::{t, tf};
use crate::shell::{self, job, Ctx, Section};
use crate::theme::*;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    /// The chosen tab, remembered across cases for the session.
    static TAB: Cell<usize> = const { Cell::new(0) };
    /// Copilot question and answer, kept for the case shown.
    static COPILOT: RefCell<(i64, String, String)> = const { RefCell::new((0, String::new(), String::new())) };
}

/// Chooses the case tab (0 Board, 1 Dossier, 2 Review, 3 Connections).
pub fn set_tab(i: usize) {
    TAB.with(|t| t.set(i.min(3)));
}

/// The article for a source id, or the "no longer on the wire" stand-in.
pub fn source(id: i64) -> Article {
    core::article(id).unwrap_or_else(|| Article {
        id,
        title: t("cases.missingSource.title"),
        url: "https://unavailable.invalid/".into(),
        ..Default::default()
    })
}

/// Distinct cited sources in claim order.
pub fn cited(c: &CaseFile) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for cl in &c.draft.claims {
        if !out.contains(&cl.source) {
            out.push(cl.source);
        }
    }
    out
}

pub fn state_word(state: &str) -> String {
    match state {
        "verified" => t("ruling.verified"),
        "disputed" => t("ruling.disputed"),
        _ => t("ruling.unverified"),
    }
}

pub fn state_tone(state: &str) -> &'static str {
    match state {
        "verified" => "green",
        "disputed" => "red",
        _ => "amber",
    }
}

/// A label with explicit font, colour, weight, line height and italics.
pub fn styled(s: &str, fam: Fam, size: f64, color: &str, weight: i32, line: f64, italic: bool) -> gtk::Label {
    let l = text(s, size, color);
    let mut f = Font::new(fam, size);
    f.weight = weight;
    f.line_px = line;
    f.italic = italic;
    style(&l, &f, Some(color));
    l
}

/// Quote block: Serif italic 15.5 soft, 3px yarn left border.
pub fn quote(q: &str) -> gtk::Widget {
    let l = styled(&format!("\u{201C}{q}\u{201D}"), Fam::Serif, 15.5, "soft", 400, 0.0, true).sel();
    let b = vbox(0);
    pad(&l, 14, 2, 0, 2);
    b.append(&l);
    add_dyn(&b, &format!("& {{ border-left: 3px solid {}; }}", css("yarn")));
    b.upcast()
}

/// Ruling combo for claim `i`; saves into the case meta, then calls `after`.
pub fn ruling_combo(c: &CaseFile, i: usize, after: impl Fn() + 'static) -> gtk::DropDown {
    let states = ["unverified", "verified", "disputed"];
    let items: Vec<String> = states.iter().map(|s| state_word(s)).collect();
    let cur = states.iter().position(|s| *s == c.meta.state(i)).unwrap_or(0);
    let id = c.id;
    combo(&items, cur, 130, &tf("ruling.accessibleName", &[("n", &(i + 1).to_string())]), move |k| {
        shell::try_(|| {
            let Some(c) = core::case(id) else { return Ok(()) };
            let mut meta = c.meta.clone();
            while meta.states.len() < c.draft.claims.len().max(i + 1) {
                meta.states.push("unverified".into());
            }
            meta.states[i] = states[k].to_string();
            core::save_meta(id, &meta)
        });
        after();
    })
}

// ---- the page --------------------------------------------------------------------------

pub fn draw(_archive: bool) -> gtk::Widget {
    let a = shell::app();
    let cases: Vec<CaseFile> = core::cases().into_iter().filter(|c| c.status != "Published").collect();
    if cases.is_empty() {
        return sheet(&[
            page_title(&t("cases.title"), &t("cases.subtitle"), &[]).upcast(),
            empty(
                G::Folder,
                &t("cases.empty.title"),
                &t("cases.empty.body"),
                &[
                    act(&t("cases.empty.openDesk"), true, None, || shell::go(Section::Desk)).upcast(),
                    act(&t("cases.empty.loadSample"), false, None, load_sample).upcast(),
                ],
            )
            .upcast(),
        ])
        .upcast();
    }
    let sel = cases.iter().find(|c| c.id == a.selected.get()).cloned().unwrap_or_else(|| cases[0].clone());
    a.selected.set(sel.id);

    // Left list.
    let listcol = vbox(8);
    listcol.append(&section_title(&t("cases.title"), Some(count(cases.len() as i64).upcast())));
    for c in &cases {
        listcol.append(&case_tile(c));
    }
    pad(&listcol, 16, 18, 16, 18);
    let list = gtk::ScrolledWindow::new();
    list.set_hscrollbar_policy(gtk::PolicyType::Never);
    list.set_child(Some(&listcol));
    list.set_size_request(270, -1);
    list.set_hexpand(false);
    add_dyn(&list, &format!("& {{ background-color: #110E0A; border-right: 1px solid {}; }}", css("edge")));

    // Right: optional picker (narrow windows) and the case view.
    let right = vbox(0);
    right.set_hexpand(true);
    let picker: Option<gtk::DropDown> = if cases.len() > 1 {
        let items: Vec<String> = cases.iter().map(|c| tf("cases.picker.item", &[("id000", &fmt::id000(c.id)), ("title", &c.draft.title)])).collect();
        let ids: Vec<i64> = cases.iter().map(|c| c.id).collect();
        let idx = ids.iter().position(|i| *i == sel.id).unwrap_or(0);
        let p = combo(&items, idx, 0, &t("cases.picker.accessibleName"), move |i| {
            if let Some(id) = ids.get(i) {
                let id = *id;
                gtk::glib::idle_add_local_once(move || shell::open_case(id));
            }
        });
        p.set_halign(gtk::Align::Fill);
        p.set_hexpand(true);
        pad(&p, 24, 12, 24, 0);
        p.set_visible(false);
        right.append(&p);
        Some(p)
    } else {
        None
    };
    let view = case_view(&sel, false);
    view.set_vexpand(true);
    right.append(&view);

    let body = hbox(0);
    body.append(&list);
    body.append(&right);
    let list2 = list.clone();
    let w = pane::watch(&body, move |w| {
        let narrow = w < 940;
        list2.set_visible(!narrow);
        if let Some(p) = &picker {
            p.set_visible(narrow);
        }
    });
    w.upcast()
}

/// The case view (9.1): header, tabs, body. `archive` adds the Archive back button.
pub fn case_view(c: &CaseFile, archive: bool) -> gtk::Widget {
    let grid = vbox(12);
    pad(&grid, 24, 18, 24, 18);
    grid.set_hexpand(true);
    grid.set_vexpand(true);

    // Chips.
    let mut chips: Vec<gtk::Widget> = Vec::new();
    chips.push(chip(&fmt::rsn(c.id), "amber", false).upcast());
    let st_tone = match c.status.as_str() {
        "Published" => "green",
        "Review" => "red",
        _ => "muted",
    };
    chips.push(chip(&status_word(&c.status), st_tone, true).upcast());
    let fc = c.fact_check();
    chips.push(chip(&tf("caseView.verified", &[("percent", &fc.to_string())]), if fc >= 80 { "green" } else if fc >= 50 { "amber" } else { "muted" }, false).upcast());
    let (legal, tone) = if c.meta.people.iter().any(|p| p.legal == "flagged") {
        (t("caseView.legal.flagged"), "red")
    } else if c.legal_clear() {
        if c.meta.people.is_empty() { (t("caseView.legal.noOne"), "muted") } else { (t("caseView.legal.cleared"), "green") }
    } else {
        (t("caseView.legal.pending"), "amber")
    };
    chips.push(chip(&legal, tone, false).upcast());
    chips.push(
        chip(
            &tf("caseView.claimsSources", &[("claims", &c.draft.claims.len().to_string()), ("sources", &cited(c).len().to_string())]),
            "muted",
            false,
        )
        .upcast(),
    );
    if !c.model.is_empty() {
        chips.push(chip(&fmt::clean_model_name(&c.model), "muted", false).upcast());
    }
    let chip_flow = pane::flow(6, &chips);
    let title = display(&c.draft.title, 32.0, "ink").lines(2);
    let left = column(8, &[chip_flow.upcast(), title.upcast()]);

    let actions = hbox(8);
    actions.set_valign(gtk::Align::Start);
    if archive {
        actions.append(&act(&t("archive.back"), false, Some(G::Back), || {
            shell::app().selected.set(0);
            shell::go(Section::Archive);
        }));
    }
    let id = c.id;
    actions.append(&icon_button(G::Export, &t("caseView.export"), move || export_case(id)));
    if c.status != "Review" {
        actions.append(&act(&t("caseView.reopen"), false, None, move || {
            shell::try_(|| {
                core::transition(id, "Review")?;
                shell::open_case(id);
                Ok(())
            })
        }));
    }
    grid.append(&split(&left, &actions, 12));

    // Tabs.
    let tabs = [
        (t("caseView.tab.board"), Some(G::Pin)),
        (t("caseView.tab.dossier"), Some(G::Document)),
        (t("caseView.tab.review"), Some(G::CheckList)),
        (t("caseView.tab.connections"), Some(G::Link)),
    ];
    let chosen = TAB.with(|t| t.get());
    // The case tabs sit 10 to the left (ui.md 9.3: margin left −10).
    let tabs_bar = selector(&tabs, chosen, |i| {
        TAB.with(|t| t.set(i));
        shell::app().keep_scroll.set(false);
        shell::draw();
    });
    tabs_bar.set_margin_start(-10);
    grid.append(&tabs_bar);

    // Body.
    if chosen == 0 {
        let b = crate::pages::board::draw(c);
        b.set_vexpand(true);
        grid.append(&b);
    } else {
        let content: gtk::Widget = match chosen {
            1 => dossier(c),
            2 => review(c),
            _ => connections(c),
        };
        pad(&content, 0, 4, 14, 20);
        let sw = gtk::ScrolledWindow::new();
        sw.set_hscrollbar_policy(gtk::PolicyType::Never);
        sw.set_vexpand(true);
        sw.set_child(Some(&content));
        shell::set_page_scroller(&sw);
        grid.append(&sw);
    }
    grid.upcast()
}

// ---- Dossier (9.10) ----------------------------------------------------------------------

fn dossier(c: &CaseFile) -> gtk::Widget {
    let main = vbox(16);
    main.append(&styled(&c.draft.summary, Fam::Serif, 18.0, "ink", 400, 28.0, false).sel());
    main.append(&section_title(&t("dossier.claims"), Some(count(c.draft.claims.len() as i64).upcast())));
    for (i, cl) in c.draft.claims.iter().enumerate() {
        let state = c.meta.state(i);
        let tone = state_tone(&state);
        let ruling: gtk::Widget = if c.status == "Review" {
            ruling_combo(c, i, shell::draw).upcast()
        } else {
            chip(&state_word(&state), tone, true).upcast()
        };
        let top = split(&label(&tf("dossier.claim", &[("nn", &fmt::nn(i as i64 + 1))]), tone, 11.0), &ruling, 12);
        let src = source(cl.source);
        let url = src.url.clone();
        let open = act(&src.domain(), false, Some(G::OpenInNewWindow), move || shell::open_url(&url));
        open.set_halign(gtk::Align::Start);
        let col = column(10, &[top.upcast(), head(&cl.text, 18.0, "ink").sel().upcast(), quote(&cl.quote), open.upcast()]);
        main.append(&spine(&col, tone));
    }
    if !c.draft.open_question.trim().is_empty() {
        let col = column(6, &[label(&t("dossier.openQuestion"), "red", 11.0).upcast(), head(&c.draft.open_question, 18.0, "ink").upcast()]);
        main.append(&card(&col, 16));
    }
    let with_media: Vec<i64> = cited(c).into_iter().filter(|s| !core::exhibits(*s).is_empty()).collect();
    if !with_media.is_empty() {
        main.append(&section_title(&t("dossier.media"), None));
        for s in with_media {
            main.append(&media_controls(s));
        }
    }
    pane::main_side(&main, &copilot_card(c), 340, false).upcast()
}

fn copilot_card(c: &CaseFile) -> gtk::Widget {
    let (q, ans) = COPILOT.with(|s| {
        let mut s = s.borrow_mut();
        if s.0 != c.id {
            *s = (c.id, String::new(), String::new());
        }
        (s.1.clone(), s.2.clone())
    });
    let (area, tv) = textarea(&t("copilot.placeholder"), 76, &t("copilot.accessibleName"));
    tv.buffer().set_text(&q);
    tv.buffer().connect_changed(|b| {
        let s = b.text(&b.start_iter(), &b.end_iter(), false).to_string();
        COPILOT.with(|c| c.borrow_mut().1 = s);
    });
    let answer = styled(&ans, Fam::Ui, 14.0, "soft", 400, 21.0, false).sel();
    let id = c.id;
    let prompts = ["copilot.prompt.weakest", "copilot.prompt.skeptic", "copilot.prompt.reply"]
        .iter()
        .map(|k| {
            let p = t(k);
            let tv = tv.clone();
            let answer = answer.clone();
            small_button(&p.clone(), false, None, move || {
                tv.buffer().set_text(&p);
                let tv = tv.clone();
                let answer = answer.clone();
                shell::work(move |ctx| ask_copilot(ctx, id, tv, answer));
            })
            .upcast::<gtk::Widget>()
        })
        .collect::<Vec<_>>();
    let ask = {
        let tv = tv.clone();
        let answer = answer.clone();
        job(&t("copilot.ask"), true, None, move |ctx| ask_copilot(ctx, id, tv.clone(), answer.clone()))
    };
    ask.set_halign(gtk::Align::Start);
    let col = column(
        12,
        &[section_title(&t("copilot.title"), None).upcast(), pane::flow(6, &prompts).upcast(), area, ask.upcast(), answer.upcast()],
    );
    card(&col, 16).upcast()
}

async fn ask_copilot(ctx: Ctx, id: i64, tv: gtk::TextView, answer: gtk::Label) -> Res<()> {
    let question = buffer_text(&tv);
    if question.trim().is_empty() {
        return Err(t("copilot.error.empty"));
    }
    answer.set_text(&t("copilot.reading"));
    let model = require_model()?;
    let m2 = model.clone();
    ctx.bg(move |c, r| core::models_ready(&m2, r, c).map(|_| ())).await?;
    let q = question.clone();
    let reply = ctx.bg(move |c, _| core::copilot(id, &q, &model, c)).await?;
    answer.set_text(&reply);
    COPILOT.with(|s| {
        let mut s = s.borrow_mut();
        if s.0 == id {
            s.1 = question;
            s.2 = reply;
        }
    });
    ctx.report(&t("copilot.answered"));
    Ok(())
}

/// Media controls for an article's exhibits (9.10).
pub fn media_controls(article: i64) -> gtk::Widget {
    let col = vbox(8);
    for e in core::exhibits(article) {
        col.append(&exhibit_card(&e));
    }
    col.upcast()
}

/// One exhibit's card: type chip, model, Open / Analyze, description.
pub fn exhibit_card(e: &Exhibit) -> gtk::Widget {
    let ext = std::path::Path::new(&e.file).extension().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    let left = row(8, &[chip(&ext, "blue", false).upcast(), text(&fmt::clean_model_name(&e.model), 12.0, "muted").upcast()]);
    let file = e.file.clone();
    let open = job(&t("exhibit.open"), false, None, move |_| {
        let f = file.clone();
        async move {
            shell::open_file(&f);
            Ok(())
        }
    });
    let ex = e.clone();
    let analyze = job(&t("exhibit.analyze"), false, None, move |ctx| analyze(ctx, ex.clone()));
    let desc = if e.description.is_empty() { t("exhibit.awaiting") } else { e.description.clone() };
    let inner = column(8, &[split(&left, &row(8, &[open.upcast(), analyze.upcast()]), 12).upcast(), text(&desc, 13.5, "soft").upcast()]);
    card(&inner, 12).upcast()
}

async fn analyze(ctx: Ctx, e: Exhibit) -> Res<()> {
    let model = require_model()?;
    if core::projector().is_empty() {
        return Err(t("exhibit.error.noProjector"));
    }
    if e.file.to_lowercase().ends_with(".wav") {
        let len = std::fs::metadata(&e.file).map(|m| m.len()).unwrap_or(0);
        if len > 16 * 1024 * 1024 {
            return Err(t("exhibit.error.wavTooBig"));
        }
    }
    let m2 = model.clone();
    ctx.bg(move |c, r| core::models_ready(&m2, r, c).map(|_| ())).await?;
    let file = e.file.clone();
    let m3 = model.clone();
    let description = ctx.bg(move |c, _| core::describe_exhibit(&file, &m3, c)).await?;
    let name = fmt::file_name(&model);
    let (src, file) = (e.source, e.file.clone());
    ctx.bg(move |_, _| core::exhibit(src, &file, &description, &name).map(|_| ())).await?;
    shell::draw();
    ctx.report(&t("exhibit.saved"));
    Ok(())
}

// ---- Review (9.11) -----------------------------------------------------------------------

fn review(c: &CaseFile) -> gtk::Widget {
    if c.status != "Review" {
        let note = if c.status == "Published" { t("review.publishedNote") } else { t("review.shelvedNote") };
        let notes = if c.notes.trim().is_empty() { t("review.notes.none") } else { c.notes.clone() };
        let inner = column(8, &[section_title(&t("review.notes.title"), None).upcast(), text(&notes, 14.0, "soft").upcast()]);
        return column(12, &[text(&note, 15.0, "soft").upcast(), card(&inner, 16).upcast()]).upcast();
    }
    let id = c.id;
    let state = Rc::new(RefCell::new((c.notes.clone(), c.checks)));
    let not_cleared = c.meta.people.iter().filter(|p| p.legal != "cleared").count();

    let tally = label("", "muted", 11.0).nowrap();
    let bar = progress(0.0, 7.0, true, &t("review.checklist.accessibleName"));
    let blockers = text("", 13.0, "amber");
    let publish = act(&t("review.publish"), true, Some(G::Megaphone), {
        let state = state.clone();
        move || {
            let (notes, mask) = state.borrow().clone();
            shell::try_(|| {
                core::review(id, &notes, mask)?;
                core::transition(id, "Published")?;
                let title = core::case(id).map(|c| c.draft.title).unwrap_or_default();
                shell::open_case(id);
                shell::toast(&t("review.published.title"), &tf("review.published.body", &[("title", &title)]));
                Ok(())
            })
        }
    });
    let refresh: Rc<dyn Fn()> = {
        let (state, tally, bar, blockers, publish) = (state.clone(), tally.clone(), bar.clone(), blockers.clone(), publish.clone());
        Rc::new(move || {
            let mask = state.borrow().1;
            let done = (mask as u32 & 0x7F).count_ones() as i64;
            tally.set_text(&fmt::upper(&tf("review.checklist.tally", &[("done", &done.to_string()), ("total", "7")])));
            bar.set_fraction(done as f64 / 7.0);
            let mut parts = Vec::new();
            if done < 7 {
                parts.push(tf("review.blocker.checksLeft", &[("n", &(7 - done).to_string())]));
            }
            if not_cleared > 0 {
                parts.push(tf("review.blocker.peopleNotCleared", &[("n", &not_cleared.to_string())]));
            }
            blockers.set_text(&parts.join(" \u{00B7} "));
            blockers.set_visible(!parts.is_empty());
            publish.set_sensitive(parts.is_empty());
        })
    };
    refresh();
    let save: Rc<dyn Fn()> = {
        let state = state.clone();
        let refresh = refresh.clone();
        Rc::new(move || {
            let (notes, mask) = state.borrow().clone();
            shell::try_(|| core::review(id, &notes, mask));
            refresh();
        })
    };

    // Checklist.
    let ck = vbox(4);
    ck.append(&section_title(&t("review.checklist.title"), Some(tally.clone().upcast())));
    ck.append(&bar);
    for i in 0..7 {
        let on = c.checks & (1 << i) != 0;
        let (state, save) = (state.clone(), save.clone());
        let cb = checkbox(&t(&format!("review.checklist.{i}")), on, move |v| {
            {
                let mut s = state.borrow_mut();
                if v {
                    s.1 |= 1 << i;
                } else {
                    s.1 &= !(1 << i);
                }
            }
            save();
        });
        ck.append(&cb);
    }
    let left = column(16, &[card(&ck, 16).upcast(), people_card(c), copy_editor(c)]);

    // Decision.
    let shelve = act(&t("review.shelve"), false, None, {
        let state = state.clone();
        move || {
            let (notes, mask) = state.borrow().clone();
            shell::try_(|| {
                core::review(id, &notes, mask)?;
                core::transition(id, "Shelved")?;
                shell::draw();
                shell::toast(&t("review.shelved.title"), &t("review.shelved.body"));
                Ok(())
            })
        }
    });
    let decision = column(12, &[section_title(&t("review.decision.title"), None).upcast(), blockers.upcast(), row(8, &[publish.upcast(), shelve.upcast()]).upcast()]);
    let (area, tv) = textarea(&t("review.notes.placeholder"), 120, &t("review.notes.accessibleName"));
    tv.buffer().set_text(&c.notes);
    {
        let (state, save) = (state.clone(), save.clone());
        tv.buffer().connect_changed(move |b| {
            state.borrow_mut().0 = b.text(&b.start_iter(), &b.end_iter(), false).to_string();
            save();
        });
    }
    let notes = column(10, &[section_title(&t("review.notes.title"), None).upcast(), area]);
    let right = column(16, &[card(&decision, 16).upcast(), card(&notes, 16).upcast()]);
    pane::main_side(&left, &right, 330, false).upcast()
}

fn save_people(id: i64, f: impl FnOnce(&mut Vec<core::Person>)) {
    shell::try_(|| {
        let Some(c) = core::case(id) else { return Ok(()) };
        let mut meta = c.meta.clone();
        f(&mut meta.people);
        core::save_meta(id, &meta)
    });
}

fn people_card(c: &CaseFile) -> gtk::Widget {
    let id = c.id;
    let col = vbox(10);
    col.append(&section_title(&t("people.title"), Some(count(c.meta.people.len() as i64).upcast())));
    let legal = ["pending", "cleared", "flagged"];
    let items: Vec<String> = legal.iter().map(|l| t(&format!("people.legal.{l}"))).collect();
    for p in &c.meta.people {
        let who = column(1, &[head(&p.name, 16.0, "ink").upcast(), text(&p.role, 13.0, "muted").upcast()]);
        let cur = legal.iter().position(|l| *l == p.legal).unwrap_or(0);
        let name = p.name.clone();
        let cb = combo(&items, cur, 120, &tf("people.legal.accessibleName", &[("name", &p.name)]), move |k| {
            let name = name.clone();
            save_people(id, |people| {
                for q in people.iter_mut().filter(|q| q.name == name) {
                    q.legal = legal[k].to_string();
                }
            });
            gtk::glib::idle_add_local_once(shell::draw);
        });
        let name = p.name.clone();
        let rm = icon_button(G::Cancel, &tf("people.remove.accessibleName", &[("name", &p.name)]), move || {
            let _ = core::remove_figure(id, &name);
            let name = name.clone();
            save_people(id, |people| people.retain(|q| q.name != name));
            shell::draw();
        });
        col.append(&split(&who, &row(8, &[cb.upcast(), rm.upcast()]), 12));
    }
    let name_e = entry(&t("people.name.placeholder"), &t("people.name.placeholder"));
    let role_e = entry(&t("people.role.placeholder"), &t("people.role.placeholder"));
    let add_person = move |name: String, role: String| {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let Some(c) = core::case(id) else { return };
        if c.meta.people.iter().any(|p| p.name.to_lowercase() == name.to_lowercase()) {
            return;
        }
        save_people(id, |people| people.push(core::Person { name, role: role.trim().to_string(), legal: "pending".into() }));
        shell::draw();
    };
    let add_person = Rc::new(add_person);
    let boxes = pane::stars(&[1.0, 1.0], 8, &[name_e.clone().upcast(), role_e.clone().upcast()]);
    let ap = add_person.clone();
    let add = act(&t("people.add"), false, None, move || ap(name_e.text().to_string(), role_e.text().to_string()));
    col.append(&split(&boxes, &add, 8));

    // Possible names.
    let known: Vec<String> = c.meta.people.iter().map(|p| p.name.to_lowercase()).collect();
    let mut hay = c.draft.summary.clone();
    for cl in &c.draft.claims {
        hay.push(' ');
        hay.push_str(&cl.text);
        hay.push(' ');
        hay.push_str(&cl.quote);
    }
    let re = regex::Regex::new(r"\b\p{Lu}\p{Ll}+(?: \p{Lu}\p{Ll}+){1,2}\b").unwrap();
    let mut found: Vec<String> = Vec::new();
    for m in re.find_iter(&hay) {
        let s = m.as_str().to_string();
        let low = s.to_lowercase();
        if known.iter().any(|k| low.contains(k.as_str())) || found.contains(&s) {
            continue;
        }
        found.push(s);
    }
    let found: Vec<String> = found.iter().filter(|s| !found.iter().any(|o| o != *s && s.contains(o.as_str()))).cloned().collect();
    if !found.is_empty() {
        let mut kids: Vec<gtk::Widget> = vec![text(&t("people.possibleNames"), 13.0, "muted").nowrap().upcast()];
        for n in found.into_iter().take(6) {
            let ap = add_person.clone();
            let n2 = n.clone();
            kids.push(small_button(&n, true, Some(G::Add), move || ap(n2.clone(), String::new())).upcast());
        }
        col.append(&pane::flow(6, &kids));
    }
    card(&col, 16).upcast()
}

fn copy_editor(c: &CaseFile) -> gtk::Widget {
    let id = c.id;
    let col = vbox(12);
    let field = |header: &str, value: &str| -> gtk::TextView {
        let (area, tv) = textarea("", 0, header);
        tv.buffer().set_text(value);
        col.append(&with_header(header, &area));
        tv
    };
    let title = field(&t("copyEditor.headline"), &c.draft.title);
    let summary = field(&t("copyEditor.summary"), &c.draft.summary);
    let question = field(&t("copyEditor.openQuestion"), &c.draft.open_question);
    let claims: Vec<gtk::TextView> = c.draft.claims.iter().enumerate().map(|(i, cl)| field(&tf("copyEditor.claim", &[("n", &(i + 1).to_string())]), &cl.text)).collect();
    col.append(&text(&t("copyEditor.warning"), 13.0, "amber"));
    let save = act(&t("copyEditor.save"), true, None, move || {
        let texts: Vec<String> = claims.iter().map(buffer_text).collect();
        shell::try_(|| {
            core::revise(id, &buffer_text(&title), &buffer_text(&summary), &buffer_text(&question), &texts)?;
            shell::draw();
            shell::toast(&t("copyEditor.saved.title"), &t("copyEditor.saved.body"));
            Ok(())
        })
    });
    save.set_halign(gtk::Align::Start);
    col.append(&save);
    let header = text(&t("copyEditor.title"), 15.0, "ink");
    expander(&header, &col, false, &t("copyEditor.title"), |_| {}).upcast()
}

// ---- Connections (9.12) ------------------------------------------------------------------

pub const TOOLS: [&str; 37] = [
    "web", "news", "open", "fetch", "archive", "search", "known", "read", "related", "timeline", "quotes", "statements", "mentions", "figures", "compare",
    "leads", "coverage", "media", "courts", "spending", "donations", "lobbying", "companies", "filings", "offshore", "sanctions", "nonprofits", "rules",
    "government", "documents", "history", "ties", "wiki", "profile", "domain", "place", "papers",
];

fn connections(c: &CaseFile) -> gtk::Widget {
    let id = c.id;
    let links: Vec<Link> = core::links(id).into_iter().filter(|l| l.status != "dismissed").collect();
    let all_links = core::links(id);
    let facts = core::case_facts(id);
    let follow = core::follow_ups(id);
    let open_n = follow.iter().filter(|f| !f.done).count() as i64;
    let root = vbox(18);

    let find = if all_links.is_empty() {
        job(&t("connections.find"), true, None, move |ctx| find_connections(ctx, id))
    } else {
        job(&t("connections.lookAgain"), false, Some(G::Link), move |ctx| find_connections(ctx, id))
    };
    let run = job(&pl("connections.run", open_n), !all_links.is_empty(), Some(G::Play), move |ctx| run_follow_ups(ctx, id));
    run.set_sensitive(open_n > 0);
    let stats = tf(
        "connections.stats",
        &[("facts", &fmt::n0(facts.len() as i64)), ("sources", &cited(c).len().to_string()), ("total", &fmt::n0(core::total_facts()))],
    );
    let intro = column(4, &[text(&t("connections.intro"), 13.5, "muted").upcast(), label(&stats, "soft", 12.0).upcast()]);
    root.append(&split(&intro, &row(8, &[find.upcast(), run.upcast()]), 12));

    if all_links.is_empty() && facts.is_empty() {
        root.append(&empty(
            G::Link,
            &t("connections.empty.title"),
            &t("connections.empty.body"),
            &[job(&t("connections.find"), true, None, move |ctx| find_connections(ctx, id)).upcast()],
        ));
    }
    for (kind, tone) in [("chain", "red"), ("timing", "amber"), ("elsewhere", "blue"), ("similar", "green")] {
        let of: Vec<&Link> = links.iter().filter(|l| l.kind == kind).collect();
        if of.is_empty() {
            continue;
        }
        let col = vbox(10);
        col.append(&section_title(&t(&format!("connections.kind.{kind}.title")), Some(count(of.len() as i64).upcast())));
        col.append(&text(&t(&format!("connections.kind.{kind}.explain")), 13.0, "muted"));
        for l in of {
            col.append(&link_card(l, tone));
        }
        root.append(&col);
    }
    root.append(&follow_ups_panel(id, &follow, open_n));
    if !facts.is_empty() {
        root.append(&facts_panel(&facts));
    }
    root.upcast()
}

async fn find_connections(ctx: Ctx, id: i64) -> Res<()> {
    let model = require_model()?;
    let n = ctx.bg(move |c, r| core::connect(id, &model, r, c)).await?;
    ctx.report(&if n == 0 { t("connections.found.none") } else { tf("connections.found.some", &[("n", &n.to_string())]) });
    shell::draw();
    Ok(())
}

async fn run_follow_ups(ctx: Ctx, id: i64) -> Res<()> {
    let model = require_model()?;
    let n = ctx.bg(move |c, r| core::follow_up_run(id, &model, r, c)).await?;
    ctx.report(&if n == 0 { t("connections.followUps.none") } else { tf("connections.followUps.some", &[("n", &n.to_string())]) });
    shell::draw();
    Ok(())
}

fn fact_meta(f: &Fact) -> (String, String) {
    let a = source(f.source);
    (a.title.clone(), a.domain())
}

fn link_card(l: &Link, tone: &str) -> gtk::Widget {
    let strength = if l.score >= 1.0 { "strong" } else if l.score >= 0.5 { "moderate" } else { "weak" };
    let header = column(
        4,
        &[
            text(&l.title, 15.0, "ink").lines(2).upcast(),
            label(
                &tf("connections.link.header", &[("n", &l.facts.len().to_string()), ("strength", &t(&format!("connections.strength.{strength}")))]),
                tone,
                11.5,
            )
            .upcast(),
        ],
    );
    let body = vbox(6);
    if let Some(first) = l.detail.lines().next() {
        if !first.contains("[fact ") && !first.trim().is_empty() {
            body.append(&text(first, 13.0, "muted"));
        }
    }
    for fid in &l.facts {
        let Some(f) = core::fact(*fid) else { continue };
        let (title, domain) = fact_meta(&f);
        let record = if f.status == "record" { t("connections.link.officialRecord") } else { String::new() };
        let left = column(
            2,
            &[
                text(&f.sentence(), 14.0, "ink").upcast(),
                text(&format!("\u{201C}{}\u{201D}", f.quote), 13.0, "soft").sel().upcast(),
                label(&tf("connections.link.factMeta", &[("title", &title), ("domain", &domain), ("record", &record)]), "muted", 11.5).upcast(),
            ],
        );
        let url = source(f.source).url;
        body.append(&split(&left, &icon_button(G::OpenInNewWindow, &t("common.openSource"), move || shell::open_url(&url)), 12));
    }
    let accepted = l.status == "accepted";
    let lid = l.id;
    let pursue = act(&t(if accepted { "connections.link.pursued" } else { "connections.link.pursue" }), accepted, Some(G::CheckMark), move || {
        shell::try_(|| core::judge_link(lid, if accepted { "new" } else { "accepted" }));
        shell::draw();
    });
    let dismiss = act(&t("connections.link.dismiss"), false, Some(G::Cancel), move || {
        shell::try_(|| core::judge_link(lid, "dismissed"));
        shell::draw();
    });
    let content = column(10, &[body.upcast(), row(6, &[pursue.upcast(), dismiss.upcast()]).upcast()]);
    let ex = expander(&header, &content, accepted, &l.title, |_| {});
    // Spine of an expander: a bar on the left edge.
    let o = gtk::Overlay::new();
    o.set_child(Some(&ex));
    let bar = vbox(0);
    bar.set_size_request(3, -1);
    bar.set_halign(gtk::Align::Start);
    bar.set_margin_top(6);
    bar.set_margin_bottom(6);
    bar.set_can_target(false);
    bar.add_css_class("spine");
    add_dyn(&bar, &format!("& {{ background-color: {}; }}", css(tone)));
    o.add_overlay(&bar);
    o.upcast()
}

fn follow_ups_panel(id: i64, follow: &[core::FollowUp], open_n: i64) -> gtk::Widget {
    let col = vbox(10);
    col.append(&section_title(&t("connections.followUps.title"), Some(count(open_n).upcast())));
    col.append(&text(&t("connections.followUps.body"), 13.0, "muted"));
    for f in follow {
        let mut kids: Vec<gtk::Widget> = vec![
            text(&f.question, 14.0, if f.done { "muted" } else { "ink" }).upcast(),
            label(
                &tf(
                    "connections.followUps.meta",
                    &[
                        ("tool", &f.tool),
                        ("argument", &f.argument),
                        ("done", &if f.done { t("connections.followUps.doneSuffix") } else { String::new() }),
                    ],
                ),
                if f.done { "muted" } else { "amber" },
                11.5,
            )
            .upcast(),
        ];
        if !f.result.trim().is_empty() {
            let r = fmt::cut(&f.result, 300);
            kids.push(text(&r, 12.0, "muted").lines(4).upcast());
        }
        let fid = f.id;
        let rm = icon_button(G::Delete, &t("connections.followUps.remove"), move || {
            shell::try_(|| core::drop_follow_up(fid));
            shell::draw();
        });
        col.append(&card(&split(&column(3, &kids), &rm, 12), 12));
    }
    let q = entry(&t("connections.followUps.question.placeholder"), &t("connections.followUps.question.accessibleName"));
    q.set_size_request(260, -1);
    let tools: Vec<String> = TOOLS.iter().map(|k| t(&format!("tool.{k}"))).collect();
    let tool_idx = Rc::new(Cell::new(TOOLS.iter().position(|k| *k == "donations").unwrap_or(0)));
    let ti = tool_idx.clone();
    let tool = combo(&tools, tool_idx.get(), 140, &t("connections.followUps.tool.accessibleName"), move |i| ti.set(i));
    let arg = entry(&t("connections.followUps.argument.placeholder"), &t("connections.followUps.argument.accessibleName"));
    arg.set_size_request(200, -1);
    let (q2, a2) = (q.clone(), arg.clone());
    let add = act(&t("connections.followUps.add"), false, Some(G::Add), move || {
        let argument = a2.text().trim().to_string();
        if argument.is_empty() {
            return;
        }
        let key = TOOLS[tool_idx.get()];
        let mut question = q2.text().trim().to_string();
        if question.is_empty() {
            question = tf("connections.followUps.defaultQuestion", &[("tool", key), ("argument", &argument)]);
        }
        shell::try_(|| core::add_follow_up(id, 0, &question, key, &argument));
        shell::draw();
    });
    q.set_hexpand(false);
    arg.set_hexpand(false);
    col.append(&pane::flow(8, &[q.upcast(), tool.upcast(), arg.upcast(), add.upcast()]));
    col.upcast()
}

fn facts_panel(facts: &[Fact]) -> gtk::Widget {
    let mut list: Vec<&Fact> = facts.iter().collect();
    list.sort_by(|a, b| match (a.date.is_empty(), b.date.is_empty()) {
        (false, true) => std::cmp::Ordering::Less,
        (true, false) => std::cmp::Ordering::Greater,
        _ => a.date.cmp(&b.date),
    });
    let header = column(
        2,
        &[
            text(&t("connections.facts.title"), 15.0, "ink").upcast(),
            label(&tf("connections.facts.subtitle", &[("n", &fmt::n0(facts.len() as i64))]), "muted", 11.5).upcast(),
        ],
    );
    let col = vbox(6);
    for f in list.into_iter().take(80) {
        let (st, tone) = match f.status.as_str() {
            "checked" => ("checked", "green"),
            "record" => ("record", "blue"),
            _ => ("model", "muted"),
        };
        let a = source(f.source);
        let left = column(
            2,
            &[
                text(&f.sentence(), 13.5, "ink").upcast(),
                text(&format!("\u{201C}{}\u{201D}", f.quote), 12.5, "soft").lines(3).upcast(),
                label(&tf("connections.facts.meta", &[("domain", &a.domain()), ("status", &t(&format!("connections.facts.status.{st}")))]), tone, 11.0).upcast(),
            ],
        );
        let id = f.id;
        let url = a.url.clone();
        let buttons = row(
            4,
            &[
                icon_button(G::CheckMark, &t("connections.facts.says"), move || {
                    shell::try_(|| core::judge_fact(id, true));
                    shell::draw();
                })
                .upcast(),
                icon_button(G::Cancel, &t("connections.facts.doesNotSay"), move || {
                    shell::try_(|| core::judge_fact(id, false));
                    shell::draw();
                })
                .upcast(),
                icon_button(G::OpenInNewWindow, &t("common.openSource"), move || shell::open_url(&url)).upcast(),
            ],
        );
        col.append(&card(&split(&left, &buttons, 12), 10));
    }
    expander(&header, &col, false, &t("connections.facts.title"), |_| {}).upcast()
}

// ---- Export as Markdown (9.13) -----------------------------------------------------------

fn export_case(id: i64) {
    spawn(async move {
        let Some(c) = core::case(id) else { return };
        let Some(path) = pick_save(tf("caseExport.suggestedName", &[("id000", &fmt::id000(c.id))]), t("caseExport.fileType"), ".md".into()).await else {
            return;
        };
        let mut md = String::new();
        let mut line = |s: &str| {
            md.push_str(s);
            md.push('\n');
        };
        line(&tf("caseExport.md.title", &[("title", &c.draft.title)]));
        line("");
        line(&tf("caseExport.md.line", &[("status", &c.status), ("date", &c.date), ("model", &c.model)]));
        line("");
        line(&c.draft.summary);
        for (i, cl) in c.draft.claims.iter().enumerate() {
            line("");
            line(&tf("caseExport.md.claim", &[("text", &cl.text)]));
            line("");
            line(&tf("caseExport.md.ruling", &[("state", &c.meta.state(i))]));
            line("");
            line(&tf("caseExport.md.quote", &[("quote", &cl.quote)]));
            line("");
            line(&source(cl.source).url);
        }
        line("");
        line(&t("caseExport.md.openQuestion"));
        line(&c.draft.open_question);
        let pictured: Vec<_> = core::figures(c.id).into_iter().filter(|f| f.has_picture()).collect();
        if !pictured.is_empty() {
            line("");
            line(&t("caseExport.md.imageCredits"));
            line("");
            for f in pictured {
                let parts: Vec<&str> = [f.credit.as_str(), f.license.as_str(), f.origin.as_str(), f.page.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
                let mut s = tf("caseExport.md.credit", &[("name", &f.name), ("parts", &parts.join(", "))]);
                if !f.confirmed {
                    s.push_str(&t("caseExport.md.unconfirmed"));
                }
                line(&s);
            }
        }
        match std::fs::write(&path, md) {
            Ok(()) => shell::toast(&t("caseExport.done.title"), &path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
            Err(e) => shell::fail(&e.to_string()),
        }
    });
}
