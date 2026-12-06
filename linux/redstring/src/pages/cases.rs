//! Case files (spec/ui.md 9, 9.1, 9.10–9.13). The case view is shared with the Archive.

use super::*;
use crate::core::{self, Article, CaseFile, Exhibit, Fact, Link};
use crate::fmt;
use crate::pane;
use crate::shared::{fill, plural_key, t, tf};
use std::collections::HashMap;
use crate::shell::{self, job, Ctx, Section};
use crate::theme::*;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type WhyState = (i64, i64, i64, Option<Vec<core::WhyPath>>);

thread_local! {
    /// The connections filter and the case it belongs to.
    static LINK_FILTER: RefCell<(i64, core::LinkFilter)> = RefCell::new((0, core::LinkFilter::default()));
    /// Why not?: the case, the two parties chosen and the answer.
    static WHY: RefCell<WhyState> = const { RefCell::new((0, 0, 0, None)) };
    /// The chosen tab, remembered across cases for the session.
    static TAB: Cell<usize> = const { Cell::new(0) };
    /// Copilot question and answer, kept for the case shown.
    static COPILOT: RefCell<(i64, String, String)> = const { RefCell::new((0, String::new(), String::new())) };
}

/// Chooses the case tab (0 Board, 1 Dossier, 2 Review, 3 Connections, 4 Hypotheses).
pub fn set_tab(i: usize) {
    TAB.with(|t| t.set(i.min(4)));
}

/// The chosen case tab.
pub fn tab() -> usize {
    TAB.with(|t| t.get())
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
    // Full screen (ui.md 9.2): the page is the board alone, with its frame and toolbar.
    if shell::board_full() {
        let b = crate::pages::board::draw(&sel, Some(true));
        b.set_vexpand(true);
        b.set_hexpand(true);
        return b;
    }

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
    // What the sample is, above the case (guide.md 4).
    if sel.model == core::sample_marker() {
        right.prepend(&guide::sample_banner());
    }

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
        (tx("caseView.tab.hypotheses", "Hypotheses"), Some(G::Lightbulb)),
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
        // Open cases can put the board on the whole screen; the Archive cannot.
        let b = crate::pages::board::draw(c, if archive { None } else { Some(false) });
        b.set_vexpand(true);
        grid.append(&b);
    } else {
        let content: gtk::Widget = match chosen {
            1 => dossier(c),
            2 => review(c),
            3 => connections(c),
            _ => crate::pages::hypotheses::tab(c),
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
                if !core::is_sample(id) {
                    guide::did("publish");
                }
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

/// The confidence steps of the filter bar.
const CONFIDENCE_STEPS: [(&str, &str, f64); 4] = [
    ("connections.filter.confidence.any", "Any confidence", 0.0),
    ("connections.filter.confidence.50", "At least 50%", 0.5),
    ("connections.filter.confidence.65", "At least 65%", 0.65),
    ("connections.filter.confidence.80", "At least 80%", 0.8),
];

/// The kinds in order; any other kind is "Other leads".
const LINK_KINDS: [&str; 6] = ["chain", "timing", "elsewhere", "similar", "brainstorm", ""];

fn kind_title(kind: &str) -> (String, String) {
    match kind {
        "brainstorm" => (
            tx("connections.kind.brainstorm.title", "Ideas the facts bear out"),
            tx("connections.kind.brainstorm.explain", "Imagined by the model, then found on the record. Check them like any other lead."),
        ),
        "" => (tx("connections.kind.other.title", "Other leads"), tx("connections.kind.other.explain", "Found by patterns from packs and from what the newsroom learned.")),
        k => (t(&format!("connections.kind.{k}.title")), t(&format!("connections.kind.{k}.explain"))),
    }
}

/// The filter, kept for the session and reset when another case is shown (ui.md 9.12).
fn link_filter(case: i64) -> core::LinkFilter {
    LINK_FILTER.with(|f| {
        let mut f = f.borrow_mut();
        if f.0 != case {
            *f = (case, core::LinkFilter::default());
            WHY.with(|w| *w.borrow_mut() = (case, 0, 0, None));
        }
        f.1.clone()
    })
}

fn set_link_filter(filter: core::LinkFilter) {
    let changed = LINK_FILTER.with(|f| {
        let mut f = f.borrow_mut();
        if f.1 == filter {
            return false;
        }
        f.1 = filter;
        true
    });
    if changed {
        shell::draw();
    }
}

/// Development aid: shows weak leads on the case's Connections tab.
pub fn debug_show_weak(case: i64) {
    let mut f = link_filter(case);
    f.weak = true;
    LINK_FILTER.with(|x| x.borrow_mut().1 = f);
}

/// The parties of facts: subjects and non-zero objects, each id once, by name ordinal.
fn parties_of<'a>(facts: impl Iterator<Item = &'a Fact>) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = Vec::new();
    for f in facts {
        let mut add = |name: &str, id: i64| {
            if !out.iter().any(|p| p.1 == id) {
                out.push((name.to_string(), id));
            }
        };
        add(&f.subject_name, f.subject);
        if f.object != 0 {
            add(&f.object_name, f.object);
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn connections(c: &CaseFile) -> gtk::Widget {
    let id = c.id;
    let filter = link_filter(id);
    let all_links = core::all_links(id);
    let ids: Vec<i64> = all_links.iter().flat_map(|l| l.facts.iter().copied()).collect();
    let link_facts: HashMap<i64, Fact> = core::facts_by_ids(&ids).into_iter().map(|f| (f.id, f)).collect();
    let links = core::filter_links(&filter, &all_links, &link_facts);
    let facts = core::case_facts(id);
    let follow = core::follow_ups(id);
    let open_n = follow.iter().filter(|f| !f.done).count() as i64;
    let root = vbox(18);

    let find = if all_links.is_empty() {
        job(&t("connections.find"), true, Some(G::Link), move |ctx| find_connections(ctx, id))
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
            &[job(&t("connections.find"), true, Some(G::Link), move |ctx| find_connections(ctx, id)).upcast()],
        ));
    }
    if !all_links.is_empty() {
        root.append(&filter_bar(&filter, &all_links, &link_facts, links.len()));
    }
    let asked: Vec<(String, String)> = follow.iter().map(|f| (f.tool.clone(), f.question.clone())).collect();
    for kind in LINK_KINDS {
        let of: Vec<&Link> = links.iter().filter(|l| if kind.is_empty() { !LINK_KINDS.contains(&l.kind.as_str()) } else { l.kind == kind }).collect();
        if of.is_empty() {
            continue;
        }
        let (title, explain) = kind_title(kind);
        let col = vbox(10);
        col.append(&section_title(&title, Some(count(of.len() as i64).upcast())));
        col.append(&text(&explain, 13.0, "muted"));
        for l in of {
            col.append(&link_card(id, l, &link_facts, &asked));
        }
        root.append(&col);
    }
    if !all_links.is_empty() {
        root.append(&why_not_panel(id, link_facts.values().chain(facts.iter())));
    }
    root.append(&follow_ups_panel(id, &follow, open_n));
    if !facts.is_empty() {
        root.append(&facts_panel(&facts));
    }
    root.upcast()
}

/// A filter combo: each item's label and value; choosing one redraws with the new filter.
fn filter_pick<T: Clone + PartialEq + 'static>(
    name: &str,
    items: Vec<(String, T)>,
    current: &T,
    width: i32,
    filter: &core::LinkFilter,
    with: impl Fn(&mut core::LinkFilter, T) + 'static,
) -> gtk::Widget {
    let labels: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
    let at = items.iter().position(|i| &i.1 == current).unwrap_or(0);
    let base = filter.clone();
    combo(&labels, at, width, name, move |i| {
        if let Some((_, v)) = items.get(i) {
            let mut f = base.clone();
            with(&mut f, v.clone());
            set_link_filter(f);
        }
    })
    .upcast()
}

/// A year box: applied on Enter or losing focus; a whole number 1700–2100, else empty.
fn filter_year(name: &str, value: i32, filter: &core::LinkFilter, with: fn(&mut core::LinkFilter, i32)) -> gtk::Widget {
    let e = entry(name, name);
    e.set_text(&if value == 0 { String::new() } else { value.to_string() });
    e.set_size_request(92, -1);
    e.set_width_chars(1);
    e.set_max_width_chars(1);
    e.set_hexpand(false);
    let base = filter.clone();
    let apply = Rc::new(move |e: &gtk::Entry| {
        let y = e.text().trim().parse::<i32>().ok().filter(|y| (1700..=2100).contains(y)).unwrap_or(0);
        let mut f = base.clone();
        with(&mut f, y);
        set_link_filter(f);
    });
    let a = apply.clone();
    e.connect_activate(move |e| a(e));
    let focus = gtk::EventControllerFocus::new();
    let e2 = e.clone();
    focus.connect_leave(move |_| {
        let (a, e) = (apply.clone(), e2.clone());
        gtk::glib::idle_add_local_once(move || a(&e));
    });
    e.add_controller(focus);
    e.upcast()
}

fn filter_tick(label_text: &str, value: bool, filter: &core::LinkFilter, with: fn(&mut core::LinkFilter, bool)) -> gtk::Widget {
    let base = filter.clone();
    checkbox(label_text, value, move |on| {
        let mut f = base.clone();
        with(&mut f, on);
        set_link_filter(f);
    })
    .upcast()
}

/// What the editor asks the list to show (board.md 2). Each change redraws.
fn filter_bar(f: &core::LinkFilter, all: &[Link], facts: &HashMap<i64, Fact>, shown: usize) -> gtk::Widget {
    let mut layers = vec![(tx("connections.filter.layer.all", "All layers"), String::new())];
    layers.extend(core::layers().into_iter().map(|l| (l.name, l.id)));
    let mut patterns: Vec<String> = all.iter().map(|l| l.pattern.clone()).filter(|p| !p.is_empty()).collect();
    patterns.sort();
    patterns.dedup();
    let mut pattern_items = vec![(tx("connections.filter.pattern.all", "All patterns"), String::new())];
    pattern_items.extend(patterns.into_iter().map(|p| (p.clone(), p)));
    let mut party_items = vec![(tx("connections.filter.party.any", "Anyone"), 0i64)];
    party_items.extend(parties_of(facts.values()));
    let confidence: Vec<(String, f64)> = CONFIDENCE_STEPS.iter().map(|(k, en, v)| (tx(k, en), *v)).collect();
    let bar = pane::flow(
        8,
        &[
            filter_pick(&tx("connections.filter.layer", "Layer"), layers, &f.layer, 150, f, |f, v| f.layer = v),
            filter_pick(&tx("connections.filter.pattern", "Pattern"), pattern_items, &f.pattern, 150, f, |f, v| f.pattern = v),
            filter_pick(&tx("connections.filter.party", "Party"), party_items, &f.party, 150, f, |f, v| f.party = v),
            filter_year(&tx("connections.filter.from", "From year"), f.from, f, |f, v| f.from = v),
            filter_year(&tx("connections.filter.to", "To year"), f.to, f, |f, v| f.to = v),
            filter_pick(&tx("connections.filter.confidence", "Confidence"), confidence, &f.confidence, 140, f, |f, v| f.confidence = v),
            filter_tick(&tx("connections.filter.weak", "Show weak leads"), f.weak, f, |f, v| f.weak = v),
            filter_tick(&tx("connections.filter.dismissed", "Show dismissed"), f.dismissed, f, |f, v| f.dismissed = v),
        ],
    );
    let hidden = all.len() - shown;
    let note = if hidden == 0 {
        fill(&tx("connections.filter.showingAll", "Showing all {total} connections"), &[("total", &all.len().to_string())])
    } else {
        fill(
            &tx("connections.filter.showingSome", "Showing {shown} of {total} connections · {hidden} hidden by the filters"),
            &[("shown", &shown.to_string()), ("total", &all.len().to_string()), ("hidden", &hidden.to_string())],
        )
    };
    column(8, &[bar.upcast(), label(&note, "muted", 11.5).upcast()]).upcast()
}

async fn find_connections(ctx: Ctx, id: i64) -> Res<()> {
    let model = require_model()?;
    let n = ctx.bg(move |c, r| core::connect(id, &model, r, c)).await?;
    guide::did("connections");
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

fn strength_word(score: f64) -> String {
    let strength = if score >= 1.0 { "strong" } else if score >= 0.5 { "moderate" } else { "weak" };
    t(&format!("connections.strength.{strength}"))
}

/// A FOR or AGAINST column: each line after its tab, or a note when there are none.
fn reasons_column(title: &str, lines: &str, tone: &str, none: &str) -> gtk::Widget {
    let col = vbox(4);
    col.append(&label(title, tone, 11.5));
    let mut any = false;
    for l in lines.split('\n').filter(|l| !l.is_empty()) {
        let r = l.split_once('\t').map_or(l, |(_, r)| r);
        col.append(&text(&format!("· {r}"), 13.0, "soft"));
        any = true;
    }
    if !any {
        col.append(&text(none, 13.0, "muted"));
    }
    col.upcast()
}

fn link_card(case: i64, l: &Link, known: &HashMap<i64, Fact>, asked: &[(String, String)]) -> gtk::Widget {
    let facts: Vec<Fact> = l.facts.iter().filter_map(|id| known.get(id).cloned()).collect();
    let layer = core::layer_of(&facts);
    let tone = layer.string.clone();
    let dismissed = l.status == "dismissed";
    let n = facts.len().to_string();
    let meta = if dismissed {
        let why = core::dismiss_reasons()
            .into_iter()
            .find(|(k, _)| *k == l.reason)
            .map(|(_, r)| fill(&t("connections.link.dismissedReason"), &[("reason", &r.to_lowercase())]))
            .unwrap_or_default();
        fill(&plural_key("connections.link.headerDismissed", facts.len() as i64), &[("n", &n), ("reason", &why)])
    } else {
        fill(
            &plural_key("connections.link.headerConfidence", facts.len() as i64),
            &[("n", &n), ("strength", &strength_word(l.score)), ("confidence", &format!("{:.0}", (l.confidence * 100.0).round_ties_even()))],
        )
    };
    let meta_label = label(&meta, if dismissed { "muted" } else { &tone }, 11.5).nowrap();
    meta_label.set_valign(gtk::Align::Center);
    // Where the link's pattern came from (learn.md 2.1): nothing for the app's own library.
    let origin = core::link_origin(&l.pattern);
    let mut chips: Vec<gtk::Widget> = vec![chip(&layer.name, &tone, false).upcast()];
    if !origin.is_empty() {
        chips.push(chip(&origin, "amber", false).upcast());
    }
    chips.push(meta_label.upcast());
    let header = column(4, &[text(&l.title, 15.0, if dismissed { "muted" } else { "ink" }).lines(2).upcast(), pane::flow(6, &chips).upcast()]);
    let body = vbox(6);
    if let Some(first) = l.detail.split('\n').next() {
        if !first.contains("[fact ") && !first.is_empty() {
            body.append(&text(first, 13.0, "muted"));
        }
    }
    for f in &facts {
        let (title, domain) = fact_meta(f);
        let record = if f.origin == "record" { t("connections.link.officialRecord") } else { String::new() };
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
    let sides = pane::stars(
        &[1.0, 1.0],
        16,
        &[
            reasons_column(&tx("connections.link.for", "FOR"), &l.support, "green", &tx("connections.link.forNone", "Nothing on record speaks for it beyond the facts.")),
            reasons_column(&tx("connections.link.against", "AGAINST"), &l.against, "red", &tx("connections.link.againstNone", "Nothing on record argues against it yet.")),
        ],
    );
    let settle = vbox(6);
    settle.append(&label(&tx("connections.link.settle", "WHAT WOULD SETTLE IT"), "amber", 11.5));
    let steps = core::settle(l, &facts);
    for step in &steps {
        let added = asked.iter().any(|(tool, q)| *tool == step.tool && *q == step.question);
        let (lid, q, tool, arg) = (l.id, step.question.clone(), step.tool.clone(), step.argument.clone());
        let add = act(
            &if added { tx("connections.link.added", "Added") } else { tx("connections.link.addFollowUp", "Add as follow-up") },
            false,
            Some(if added { G::CheckMark } else { G::Add }),
            move || {
                shell::try_(|| core::add_follow_up(case, lid, &q, &tool, &arg));
                shell::draw();
            },
        );
        add.set_sensitive(!added);
        let left = column(2, &[text(&step.question, 13.5, "ink").upcast(), label(&format!("{} · {}", step.tool, step.argument), "muted", 11.0).upcast()]);
        settle.append(&split(&left, &add, 12));
    }
    if steps.is_empty() {
        settle.append(&text(&tx("connections.link.settleNone", "No step is known for this kind of connection yet."), 13.0, "muted"));
    }
    let lid = l.id;
    let actions: Vec<gtk::Widget> = if dismissed {
        vec![act(&tx("connections.link.restore", "Restore"), false, Some(G::Undo), move || {
            shell::try_(|| core::judge_link(lid, "new"));
            shell::draw();
        })
        .upcast()]
    } else {
        let accepted = l.status == "accepted";
        let pursue = act(&t(if accepted { "connections.link.pursued" } else { "connections.link.pursue" }), accepted, Some(G::CheckMark), move || {
            let before = core::learned_patterns().len();
            shell::try_(|| core::judge_link(lid, if accepted { "new" } else { "accepted" }));
            guide::did("judge");
            // The sample teaches nothing, and says so once (guide.md 4).
            if !accepted && core::is_sample(case) {
                guide::tip("sample-judged");
            }
            // Learning is said out loud (learn.md 2.1).
            let learned = core::learned_patterns().len() > before;
            if learned {
                guide::did("learn");
            }
            shell::draw();
            if learned {
                shell::toast(
                    &tx("connections.link.learned.title", "Pattern learned"),
                    &tx("connections.link.learned.body", "Connections of this shape are now looked for on every case. See Memory, Packs."),
                );
            }
        });
        let dismiss = drop_down_button(&t("connections.link.dismiss"), Some(G::Cancel), move || {
            core::dismiss_reasons()
                .into_iter()
                .map(|(key, text_)| {
                    menu_item(&text_, None, move || {
                        shell::try_(|| core::judge_link_why(lid, "dismissed", &key));
                        guide::did("judge");
                        shell::draw();
                    })
                })
                .collect()
        });
        set_name(&dismiss, &tx("connections.link.dismissWithReason", "Dismiss, with a reason"));
        vec![pursue.upcast(), dismiss.upcast()]
    };
    let content = column(14, &[body.upcast(), sides.upcast(), settle.upcast(), row(6, &actions).upcast()]);
    let ex = expander(&header, &content, l.status == "accepted", &l.title, |_| {});
    spine(&ex, if dismissed { "edge" } else { &tone }).upcast()
}

/// Why are two parties not connected? (board.md 3): the nearest paths and what stopped each.
fn why_not_panel<'a>(case: i64, facts: impl Iterator<Item = &'a Fact>) -> gtk::Widget {
    let parties = Rc::new(parties_of(facts));
    let (why_case, why_a, why_b, paths) = WHY.with(|w| w.borrow().clone());
    let panel = vbox(10);
    panel.append(&section_title(&tx("connections.whyNot.title", "Why not?"), None));
    panel.append(&text(
        &tx("connections.whyNot.body", "Pick two parties to see the nearest chains of facts between them, and what kept each one off the list."),
        13.0,
        "muted",
    ));
    // The placeholder is the first item; choosing it chooses no one.
    let party = |name: String, current: i64| -> (gtk::DropDown, Rc<Cell<usize>>) {
        let mut items = vec![name.clone()];
        items.extend(parties.iter().map(|p| p.0.clone()));
        let at = parties.iter().position(|p| p.1 == current).map_or(0, |i| i + 1);
        let chosen = Rc::new(Cell::new(at));
        let c2 = chosen.clone();
        let d = combo(&items, at, 220, &name, move |i| c2.set(i));
        (d, chosen)
    };
    let (a, ai) = party(tx("connections.whyNot.first", "First party"), why_a);
    let (b, bi) = party(tx("connections.whyNot.second", "Second party"), why_b);
    let ps = parties.clone();
    let ask = act(&tx("connections.whyNot.ask", "Ask"), false, Some(G::Help), move || {
        let (x, y) = (ai.get(), bi.get());
        if x == 0 || y == 0 {
            return;
        }
        let (pa, pb) = (ps[x - 1].1, ps[y - 1].1);
        match core::why_not(case, pa, pb) {
            Ok(paths) => {
                WHY.with(|w| *w.borrow_mut() = (case, pa, pb, Some(paths)));
                guide::did("whynot");
                shell::draw();
            }
            Err(e) => shell::fail(&e),
        }
    });
    panel.append(&pane::flow(8, &[a.upcast(), b.upcast(), ask.upcast()]));
    if let (Some(paths), true) = (paths, why_case == case) {
        let ids: Vec<i64> = paths.iter().flat_map(|p| p.facts.iter().copied()).collect();
        let known: HashMap<i64, Fact> = core::facts_by_ids(&ids).into_iter().map(|f| (f.id, f)).collect();
        if paths.is_empty() {
            panel.append(&text(&tx("connections.whyNot.none", "No chain of four facts or fewer joins them on file."), 13.5, "soft"));
        }
        for p in &paths {
            let col = vbox(6);
            col.append(&label(
                &fill(
                    &plural_key("connections.whyNot.path", p.facts.len() as i64),
                    &[("n", &p.facts.len().to_string()), ("confidence", &format!("{:.0}", (p.confidence * 100.0).round_ties_even()))],
                ),
                "amber",
                11.5,
            ));
            for id in &p.facts {
                if let Some(f) = known.get(id) {
                    col.append(&text(&f.sentence(), 14.0, "ink"));
                }
            }
            for (i, line) in p.lines.iter().enumerate() {
                col.append(&text(&format!("· {line}"), 13.0, if i + 1 == p.lines.len() { "soft" } else { "muted" }));
            }
            panel.append(&card(&col, 12));
        }
    }
    panel.upcast()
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
            label(&pl("connections.facts.subtitle", facts.len() as i64), "muted", 11.5).upcast(),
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
