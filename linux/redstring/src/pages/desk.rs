//! Desk (spec/ui.md 5).

use super::*;
use crate::core::{self, Lead};
use crate::fmt;
use crate::pane;
use crate::shared::{t, tf};
use crate::shell::{self, job};
use crate::theme::*;
use gtk::prelude::*;
use std::collections::BTreeSet;

pub fn draw() -> gtk::Widget {
    let articles = core::articles();
    let cases = core::cases();
    let leads = core::leads(&articles);
    let review: Vec<_> = cases.iter().filter(|c| c.status == "Review").cloned().collect();
    let published: Vec<_> = cases.iter().filter(|c| c.status == "Published").cloned().collect();

    // Banner.
    let intro = if articles.is_empty() {
        t("desk.banner.introEmpty")
    } else {
        let publishers: BTreeSet<String> = articles.iter().map(|a| a.domain()).collect();
        tf(
            "desk.banner.intro",
            &[
                ("leads", &pl("desk.plural.lead", leads.len() as i64)),
                ("publishers", &pl("desk.plural.publisher", publishers.len() as i64)),
                ("drafts", &pl("desk.plural.draft", review.len() as i64)),
            ],
        )
    };
    let buttons = row(
        8,
        &[
            shell::job_as(&t("desk.newInvestigation"), true, Some(G::Add), false, new_investigation).upcast(),
            job(&t("desk.refreshWire"), false, Some(G::Refresh), refresh_wire).upcast(),
        ],
    );
    buttons.set_halign(gtk::Align::Start);
    let content = column(
        10,
        &[
            label(&t("desk.banner.label"), "red", 11.0).upcast(),
            display(&t("desk.banner.title"), 46.0, "ink").upcast(),
            max_w(&text(&intro, 15.0, "soft"), 480),
            buttons.upcast(),
        ],
    );
    let banner_ = banner("darkroom.png", &content, 220);

    // Main column: cross-source leads.
    let main = vbox(12);
    main.append(&section_title(&t("desk.leads.title"), Some(count(leads.len() as i64).upcast())));
    if leads.is_empty() && articles.is_empty() {
        main.append(&empty(
            G::Link,
            &t("desk.leads.emptyNoCoverage.title"),
            &t("desk.leads.emptyNoCoverage.body"),
            &[
                job(&t("desk.refreshWire"), true, None, refresh_wire).upcast(),
                act(&t("desk.loadSample"), false, None, load_sample).upcast(),
            ],
        ));
    } else if leads.is_empty() {
        main.append(&empty(
            G::Link,
            &t("desk.leads.emptyNoLeads.title"),
            &t("desk.leads.emptyNoLeads.body"),
            &[job(&t("desk.refreshWire"), true, None, refresh_wire).upcast()],
        ));
    } else {
        let strongest = leads[0].score;
        for l in &leads {
            main.append(&lead_card(l, strongest));
        }
    }

    // Side column.
    let side = vbox(22);
    let live_slot = vbox(0);
    side.append(&live_slot);
    let rq = vbox(8);
    rq.append(&section_title(&t("desk.reviewQueue.title"), Some(count(review.len() as i64).upcast())));
    if review.is_empty() {
        rq.append(&text(&t("desk.reviewQueue.empty"), 14.0, "muted"));
    }
    for c in review.iter().take(6) {
        rq.append(&case_tile(c));
    }
    side.append(&rq);
    if !published.is_empty() {
        let rp = vbox(8);
        rp.append(&section_title(&t("desk.recentlyPublished.title"), None));
        for c in published.iter().take(3) {
            rp.append(&case_tile(c));
        }
        side.append(&rp);
    }
    let marker = core::sample_marker();
    if cases.iter().any(|c| c.model == marker) {
        side.append(&act(&t("desk.removeSample"), false, None, || {
            spawn(async {
                if dialogs::confirm(&t("desk.removeSample.confirm.title"), &t("desk.removeSample.confirm.body"), &t("desk.removeSample.confirm.yes")).await {
                    shell::try_(|| {
                        core::sample_remove()?;
                        shell::draw();
                        Ok(())
                    });
                }
            })
        }));
    }

    let fill_live = {
        let live_slot = live_slot.clone();
        move || {
            clear_box(&live_slot);
            if !shell::working() {
                live_slot.set_visible(false);
                return;
            }
            live_slot.set_visible(true);
            let lines = vbox(4);
            let act_ = shell::app().activity.borrow().clone();
            if act_.is_empty() {
                lines.append(&text(&t("desk.liveRun.warmingUp"), 13.0, "muted"));
            }
            for l in act_.iter().rev().take(8).rev() {
                lines.append(&text_in(l, Fam::Mono, 12.5, "soft", 400).lines(2));
            }
            let head_row = row(8, &[dot("red", 8).upcast(), label(&t("desk.liveRun.title"), "red", 11.0).upcast()]);
            let col = column(10, &[head_row.upcast(), lines.upcast()]);
            live_slot.append(&spine(&col, "yarn"));
        }
    };
    fill_live();
    shell::set_live(fill_live);

    let ms = pane::main_side(&main, &side, 350, false);
    sheet(&[banner_.upcast(), ms.upcast()]).upcast()
}

fn lead_card(l: &Lead, strongest: f64) -> gtk::Widget {
    let mut domains: Vec<String> = Vec::new();
    for a in &l.sources {
        let d = a.domain();
        if !domains.contains(&d) {
            domains.push(d);
        }
    }
    let chips: Vec<gtk::Widget> = domains.iter().take(4).map(|d| chip(d, "amber", false).upcast()).collect();
    let bar = progress(if strongest > 0.0 { 100.0 * l.score / strongest } else { 0.0 }, 100.0, false, &t("lead.strength.accessibleName"));
    bar.set_size_request(90, -1);
    let strength = row(8, &[label(&tf("lead.stories", &[("n", &l.sources.len().to_string())]), "muted", 11.0).nowrap().upcast(), bar.upcast()]);
    let top = split(&pane::flow(6, &chips), &strength, 12);
    let first = l.sources.first().map(|a| a.title.clone()).unwrap_or_default();
    let others = vbox(3);
    for a in l.sources.iter().skip(1).take(2) {
        others.append(&text(&tf("lead.otherStory", &[("title", &a.title)]), 13.0, "muted").lines(1));
    }
    let anchor = l.anchor.clone();
    let words = l.anchor.replace(' ', ", ");
    let bottom = split(
        &text(&tf("lead.shared", &[("words", &words)]), 13.0, "soft"),
        &job(&t("common.investigate"), false, Some(G::Search), move |c| investigate(c, anchor.clone())),
        12,
    );
    let col = column(10, &[top.upcast(), head(&first, 20.0, "ink").lines(3).upcast(), others.upcast(), bottom.upcast()]);
    card(&col, 16).upcast()
}

#[allow(dead_code)]
fn _unused() {
    let _ = fmt::n0(0);
}
