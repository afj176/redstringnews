//! The Hypotheses tab of a case (spec/ui.md 9.14, stories.md): the case's connections grouped
//! into accounts, each argued both ways.

use super::*;
use crate::core::{CaseFile, Hypothesis};
use crate::pages::cases::source;
use crate::pane;
use crate::shell::job;
use std::collections::HashMap;

/// What the facts show, the innocent account, anyone else who gained, and what would settle it.
pub fn tab(c: &CaseFile) -> gtk::Widget {
    let id = c.id;
    let hypotheses = core::hypotheses(id);
    let sceptic = job(&tx("hypotheses.sceptic", "Ask the sceptic"), false, Some(G::Unknown), move |ctx| ask_sceptic(ctx, id));
    sceptic.set_sensitive(hypotheses.iter().any(|h| !core::doubted(id, &h.key)));
    let page = vbox(18);
    let intro = text(
        &tx(
            "hypotheses.intro",
            "Connections that share parties and fit in time, told as one account and argued both ways. A hypothesis is a question to settle, never a finding.",
        ),
        13.5,
        "muted",
    );
    page.append(&split(&intro, &row(8, &[sceptic.upcast()]), 12));
    if hypotheses.is_empty() {
        let open = act(&tx("hypotheses.empty.open", "Open connections"), false, None, || {
            crate::pages::cases::set_tab(3);
            shell::draw();
        });
        page.append(&empty(
            G::Lightbulb,
            &tx("hypotheses.empty.title", "No hypotheses yet"),
            &tx("hypotheses.empty.body", "A hypothesis needs at least two connections that share a party. Find connections first, then come back."),
            &[open.upcast()],
        ));
        return page.upcast();
    }
    let follow = core::follow_ups(id);
    let asked: Vec<(String, String)> = follow.iter().map(|f| (f.tool.clone(), f.question.clone())).collect();
    for (i, h) in hypotheses.iter().enumerate() {
        page.append(&hypothesis_card(id, h, i + 1, &asked));
    }
    page.upcast()
}

async fn ask_sceptic(ctx: Ctx, id: i64) -> Res<()> {
    let model = require_model()?;
    let added = ctx
        .bg(move |c, r| {
            core::models_ready(&model, r, c)?;
            core::doubt(id, c)
        })
        .await?;
    guide::did("sceptic");
    ctx.report(&if added == 0 {
        tx("hypotheses.sceptic.none", "The sceptic had nothing new to check.")
    } else {
        fill(
            &tx(if added == 1 { "hypotheses.sceptic.one" } else { "hypotheses.sceptic.other" }, if added == 1 { "{n} doubt about the hypotheses to check." } else { "{n} doubts about the hypotheses to check." }),
            &[("n", &added.to_string())],
        )
    });
    shell::draw();
    Ok(())
}

/// A muted upper-case heading over a column.
fn heading(s: &str, tone: &str) -> gtk::Widget {
    label(s, tone, 11.5).upcast()
}

fn hypothesis_card(case: i64, h: &Hypothesis, n: usize, asked: &[(String, String)]) -> gtk::Widget {
    let watched = core::watched(case, &h.key);
    let doubted = core::doubted(case, &h.key);
    let settled = h.settle.iter().all(|s| asked.iter().any(|(tool, q)| *tool == s.tool && *q == s.question));
    let key = h.key.clone();
    let watch = act(
        &if watched { tx("hypotheses.watching", "Watching ✓") } else { tx("hypotheses.watch", "Watch") },
        watched,
        Some(G::RedEye),
        move || {
            shell::try_(|| core::watch_hypothesis(case, &key, !watched));
            shell::draw();
        },
    );
    let key = h.key.clone();
    let steps = act(
        &if settled { tx("hypotheses.steps.added", "Steps added") } else { tx("hypotheses.steps.add", "Add these steps") },
        false,
        Some(if settled { G::CheckMark } else { G::Add }),
        move || {
            shell::try_(|| {
                let added = core::add_settle(case, &key)?;
                shell::report(&if added == 0 {
                    tx("hypotheses.steps.none", "Those steps are already follow-ups.")
                } else {
                    fill(
                        &tx(if added == 1 { "hypotheses.steps.one" } else { "hypotheses.steps.other" }, if added == 1 { "{n} follow-up added." } else { "{n} follow-ups added." }),
                        &[("n", &added.to_string())],
                    )
                });
                Ok(())
            });
            shell::draw();
        },
    );
    steps.set_sensitive(!settled && !h.settle.is_empty());
    let mut chips: Vec<gtk::Widget> = vec![
        chip(&fill(&tx("hypotheses.chip.number", "Hypothesis {nn}"), &[("nn", &format!("{n:02}"))]), "amber", false).upcast(),
        chip(&fill(&tx("hypotheses.chip.score", "score {score}"), &[("score", &format!("{:.3}", h.score))]), "muted", false).upcast(),
        chip(&fill(&tx("hypotheses.chip.links", "{n} connections"), &[("n", &h.links.len().to_string())]), "muted", false).upcast(),
    ];
    if watched {
        chips.push(chip(&tx("hypotheses.chip.watched", "Watched"), "green", false).upcast());
    }
    if doubted {
        chips.push(chip(&tx("hypotheses.chip.doubted", "Sceptic asked"), "blue", false).upcast());
    }
    let actions = row(6, &[watch.upcast(), steps.upcast()]);
    actions.set_valign(gtk::Align::Center);
    let head_ = split(&column(8, &[pane::flow(6, &chips).upcast(), head(&h.account, 18.0, "ink").sel().upcast()]), &actions, 12);

    let cast: Vec<gtk::Widget> = h
        .cast
        .iter()
        .enumerate()
        .map(|(i, m)| chip(&format!("{} · {} · {}", m.name, m.kind, m.links), if i < 2 { "red" } else { "soft" }, false).upcast())
        .collect();

    let timeline = vbox(4);
    for f in &h.timeline {
        let date = if f.date.is_empty() { tx("hypotheses.undated", "undated") } else { f.date.clone() };
        timeline.append(&column(1, &[text(&f.sentence(), 13.5, "ink").upcast(), label(&format!("{date} · {}", source(f.source).domain()), "muted", 11.0).upcast()]));
    }

    let by_id: HashMap<i64, &core::RawFact> = h.timeline.iter().map(|f| (f.id, f)).collect();
    let means = |title: String, ids: &[i64]| -> gtk::Widget {
        let col = vbox(3);
        col.append(&label(&title, if ids.is_empty() { "muted" } else { "amber" }, 11.0));
        for id in ids {
            if let Some(f) = by_id.get(id) {
                col.append(&text(&f.sentence(), 12.5, "soft"));
            }
        }
        if ids.is_empty() {
            col.append(&text(&tx("hypotheses.notShown", "The facts do not show it."), 12.5, "muted"));
        }
        card(&col, 10).upcast()
    };
    let four = pane::stars(
        &[1.0, 1.0, 1.0, 1.0],
        8,
        &[
            means(tx("hypotheses.money", "Money"), &h.money),
            means(tx("hypotheses.motive", "Motive"), &h.motive),
            means(tx("hypotheses.means", "Means"), &h.means),
            means(tx("hypotheses.opportunity", "Opportunity"), &h.opportunity),
        ],
    );

    let lines = |title: String, lines: &[String], tone: &str, none: String| -> gtk::Widget {
        let col = vbox(4);
        col.append(&label(&title, tone, 11.5));
        for l in lines {
            col.append(&text(&format!("· {l}"), 13.0, "soft"));
        }
        if lines.is_empty() {
            col.append(&text(&none, 13.0, "muted"));
        }
        col.upcast()
    };

    let settle = vbox(6);
    settle.append(&label(&tx("connections.link.settle", "WHAT WOULD SETTLE IT"), "amber", 11.5));
    for s in &h.settle {
        settle.append(&column(2, &[text(&s.question, 13.5, "ink").upcast(), label(&format!("{} · {}", s.tool, s.argument), "muted", 11.0).upcast()]));
    }
    if h.settle.is_empty() {
        settle.append(&text(&tx("hypotheses.settle.none", "No step is known for these connections yet."), 13.0, "muted"));
    }

    let mut titles: HashMap<i64, String> = HashMap::new();
    for f in &h.timeline {
        titles.entry(f.source).or_insert_with(|| source(f.source).title);
    }
    let brief_title = tx("hypotheses.brief", "Brief for the drafting desk");
    let brief = expander(&text(&brief_title, 14.0, "ink"), &text(&core::brief(h, &titles), 12.5, "soft").sel(), false, &brief_title, |_| {});

    let col = column(
        16,
        &[
            head_.upcast(),
            column(6, &[heading(&tx("hypotheses.cast", "CAST"), "muted"), pane::flow(6, &cast).upcast()]).upcast(),
            column(6, &[heading(&tx("hypotheses.timeline", "TIMELINE"), "muted"), timeline.upcast()]).upcast(),
            four.upcast(),
            lines(
                tx("hypotheses.innocent", "THE INNOCENT ACCOUNT"),
                &h.innocent,
                "green",
                tx("hypotheses.innocent.none", "No breaker found an innocent account on record yet."),
            ),
            lines(tx("hypotheses.rival", "SOMEONE ELSE GAINED"), &h.rival, "blue", tx("hypotheses.rival.none", "No one else is on record as gaining.")),
            column(6, &[heading(&tx("hypotheses.matrix", "EVIDENCE AGAINST EACH ACCOUNT"), "muted"), matrix(h, &by_id)]).upcast(),
            settle.upcast(),
            brief.upcast(),
        ],
    );
    spine(&col, "amber").upcast()
}

/// The competing-hypotheses matrix: facts down the side, accounts across.
fn matrix(h: &Hypothesis, facts: &HashMap<i64, &core::RawFact>) -> gtk::Widget {
    let g = gtk::Grid::new();
    g.set_column_spacing(12);
    g.set_row_spacing(6);
    let put = |w: &gtk::Widget, r: i32, c: i32| {
        if c > 0 {
            w.set_size_request(92, -1);
            w.set_halign(gtk::Align::Start);
            w.set_valign(gtk::Align::Center);
        } else {
            w.set_hexpand(true);
        }
        g.attach(w, c, r, 1, 1);
    };
    for (i, (k, en)) in [("hypotheses.matrix.fact", "Fact"), ("hypotheses.matrix.guilty", "Guilty"), ("hypotheses.matrix.innocent", "Innocent"), ("hypotheses.matrix.rival", "Someone else")]
        .iter()
        .enumerate()
    {
        let l = label(&tx(k, en), "muted", 11.0);
        l.set_xalign(0.0);
        put(&l.upcast(), 0, i as i32);
    }
    for (r, row_) in h.matrix.iter().enumerate() {
        let r = r as i32 + 1;
        let sentence = facts.get(&row_.fact).map(|f| f.sentence()).unwrap_or_default();
        put(&text(&sentence, 12.5, "soft").lines(2).upcast(), r, 0);
        for (c, v) in [&row_.guilty, &row_.innocent, &row_.rival].iter().enumerate() {
            let tone = match v.as_str() {
                "for" => "green",
                "against" => "red",
                _ => "muted",
            };
            // The chip keeps its own width inside the 92-wide column.
            let holder = hbox(0);
            holder.append(&chip(v, tone, false));
            put(&holder.upcast(), r, c as i32 + 1);
        }
    }
    g.upcast()
}
