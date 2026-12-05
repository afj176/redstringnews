//! Research log (spec/ui.md 12): runs and their traces.

use super::*;
use crate::core::{self, Run};
use crate::fmt;
use crate::pages::cases::TOOLS;
use crate::pane;
use crate::shared::{t, tf};
use crate::shell::{self, Section};
use crate::theme::*;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    static OPEN_RUN: Cell<i64> = const { Cell::new(0) };
}

fn tone(state: &str) -> &'static str {
    match state {
        "Completed" | "Graded" => "green",
        "Failed" => "red",
        "Working" => "amber",
        _ => "muted",
    }
}

pub fn draw() -> gtk::Widget {
    let runs = core::runs();
    let title = page_title(&t("log.title"), &t("log.subtitle"), &[]);
    if runs.is_empty() {
        return sheet(&[
            title.upcast(),
            empty(G::Diagnostic, &t("log.empty.title"), &t("log.empty.body"), &[act(&t("log.empty.action"), true, None, || shell::go(Section::Desk)).upcast()]).upcast(),
        ])
        .upcast();
    }
    let chosen = OPEN_RUN.with(|o| o.get());
    let run = runs.iter().find(|r| r.id == chosen).unwrap_or(&runs[0]).clone();
    let list = vbox(8);
    for r in &runs {
        let tn = tone(&r.state);
        let current = r.id == run.id;
        let top = split(
            &row(7, &[dot(tn, 8).upcast(), label(&r.state, tn, 11.0).nowrap().upcast()]),
            &label(&if r.date.is_empty() { String::new() } else { fmt::ago(&r.date) }, "muted", 11.0).nowrap(),
            12,
        );
        let col = column(5, &[top.upcast(), head(&r.topic, 15.0, "ink").lines(2).upcast()]);
        let id = r.id;
        let colors = if current { Some(TileColors { rest: "#2B1B17", hover: "#2B1B17", border: "#C8302A" }) } else { None };
        list.append(&tile(&col, &tf("log.run.accessibleName", &[("topic", &r.topic), ("state", &r.state)]), colors, move || {
            OPEN_RUN.with(|o| o.set(id));
            shell::draw();
        }));
    }
    let trace = vbox(10);
    let shown = Rc::new(Cell::new(usize::MAX));
    let fill = {
        let (trace, shown) = (trace.clone(), shown.clone());
        move || {
            let now = core::runs().into_iter().find(|r| r.id == run.id).unwrap_or_else(|| run.clone());
            if now.trace.len() == shown.get() {
                return;
            }
            shown.set(now.trace.len());
            fill_trace(&trace, &now);
        }
    };
    fill();
    shell::set_live(fill);
    sheet(&[title.upcast(), pane::main_side(&card(&trace, 20), &list, 330, false).upcast()]).upcast()
}

fn fill_trace(trace: &gtk::Box, now: &Run) {
    clear_box(trace);
    let tn = tone(&now.state);
    let chips = row(8, &[chip(&now.state, tn, true).upcast(), chip(&now.model, "muted", false).upcast()]);
    trace.append(&column(6, &[chips.upcast(), head(&now.topic, 24.0, "ink").upcast()]));
    for line in now.trace.split('\n').filter(|l| !l.is_empty()) {
        trace.append(&trace_line(line));
    }
}

fn json_text(v: Option<&serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn trace_line(line: &str) -> gtk::Widget {
    if line.starts_with('{') {
        // Excerpts are stored truncated, so the JSON may not parse.
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(line) {
            let col = column(
                3,
                &[
                    label(&tf("log.trace.excerptHeader", &[("source", &json_text(json.get("source"))), ("domain", &json_text(json.get("Domain")))]), "amber", 11.0).upcast(),
                    text(&json_text(json.get("Title")), 14.0, "ink").upcast(),
                    text(&json_text(json.get("excerpt")), 13.0, "muted").lines(3).upcast(),
                ],
            );
            let c = card(&col, 11);
            c.set_margin_start(20);
            return c.upcast();
        }
    }
    if let Some(dot) = line.find(" \u{00B7} ") {
        let tool = &line[..dot];
        if dot > 0 && (TOOLS.contains(&tool) || tool == "images") {
            return row(10, &[chip(tool, "blue", true).upcast(), text(&line[dot + " \u{00B7} ".len()..], 14.0, "ink").sel().upcast()]).upcast();
        }
    }
    let step = line.starts_with("Research ") || line.starts_with("Drafting") || line.starts_with("Correcting");
    let l = if step { text_in(line, Fam::Ui, 14.0, "ink", 600) } else { text(line, 13.0, "muted") }.sel();
    if !step {
        l.set_margin_start(20);
    }
    l.upcast()
}
