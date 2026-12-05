//! Archive (spec/ui.md 10): published cases as paper tiles; a selected one opens the case view.

use super::*;
use crate::core::{self, CaseFile};
use crate::fmt;
use crate::pages::cases::{case_view, cited};
use crate::pane;
use crate::shared::{t, tf};
use crate::shell::{self, Section};
use crate::theme::*;
use gtk::prelude::*;

pub fn draw() -> gtk::Widget {
    let a = shell::app();
    let published: Vec<CaseFile> = core::cases().into_iter().filter(|c| c.status == "Published").collect();
    if let Some(c) = published.iter().find(|c| c.id == a.selected.get()) {
        return case_view(c, true);
    }
    if published.is_empty() {
        return sheet(&[
            page_title(&t("archive.title"), &t("archive.subtitleEmpty"), &[]).upcast(),
            empty(G::Package, &t("archive.empty.title"), &t("archive.empty.body"), &[act(&t("archive.empty.action"), true, None, || shell::go(Section::Cases)).upcast()]).upcast(),
        ])
        .upcast();
    }
    let tiles: Vec<gtk::Widget> = published.iter().map(paper_tile).collect();
    let grid = pane::columns(|w, _| ((w / 330).max(1)) as usize, 0, 0, false, &tiles);
    sheet(&[page_title(&t("archive.title"), &pl("archive.subtitle", published.len() as i64), &[]).upcast(), grid.upcast()]).upcast()
}

fn paper_tile(c: &CaseFile) -> gtk::Widget {
    let top = column(
        8,
        &[
            split(&label(&fmt::rsn(c.id), "#9A2A20", 11.0), &label(&fmt::ago(&c.date), "#6B4F2A", 11.0), 12).upcast(),
            display(&c.draft.title, 23.0, "#1A1612").lines(3).upcast(),
            {
                let rule = vbox(0);
                add_dyn(&rule, "& { background-color: rgba(26,22,18,0.353); min-height: 1px; }");
                rule.upcast()
            },
            crate::pages::cases::styled(&c.draft.summary, Fam::Serif, 13.5, "#3B3225", 400, 0.0, false).lines(4).upcast(),
        ],
    );
    let foot = label(&tf("archive.tile.foot", &[("claims", &c.draft.claims.len().to_string()), ("sources", &cited(c).len().to_string())]), "#6B4F2A", 11.0);
    foot.set_valign(gtk::Align::End);
    foot.set_vexpand(true);
    let col = column(0, &[top.upcast(), foot.upcast()]);
    let id = c.id;
    let b = tile(&col, &c.draft.title, Some(TileColors { rest: "#F1E9D2", hover: "#FBF5E4", border: "#D9CBA4" }), move || shell::open_case(id));
    tile_pad(&b, 18, 18, 18, 18);
    add_dyn(&b, "button&.tile { border-radius: 2px; }");
    b.set_size_request(314, 252);
    b.set_margin_end(16);
    b.set_margin_bottom(16);
    b.set_halign(gtk::Align::Start);
    b.upcast()
}
