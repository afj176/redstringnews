//! Know your desk (spec/guide.md): the list of what the app can do, ticked as the editor does
//! each thing; the one next step; the tips shown once; and the banner on the fictional sample.

use super::*;
use crate::core::{self, GuideItem};
use crate::shell::{self, Section, Severity};
use crate::theme::*;
use gtk::prelude::*;

const NAME: &str = "Know your desk";

/// Records that the editor did a thing; the rail's count follows.
pub fn did(id: &str) {
    let Some(a) = shell::try_app() else { return };
    if a.closing.get() {
        return;
    }
    match core::guide_did(id) {
        Ok(true) => shell::draw_rail(),
        Ok(false) => {}
        Err(e) => shell::fail(&e),
    }
}

/// Shows a tip the first time its moment comes (guide.md 3).
pub fn tip(id: &str) {
    let Some(a) = shell::try_app() else { return };
    if a.closing.get() {
        return;
    }
    let Some(tip) = core::take_tip(id) else { return };
    shell::notify(
        &tip.title,
        &tip.text,
        Severity::Informational,
        Some((
            "No more tips".into(),
            Rc::new(|| {
                core::set_tips(false);
                shell::close_toast();
            }),
        )),
    );
}

/// Takes the editor to where a thing is done (guide.md 2.5).
pub fn show(item: &GuideItem) {
    match item.go.as_str() {
        "models" => shell::go(Section::Models),
        "wire" => {
            sources::set_tab("stories");
            shell::go(Section::Wire);
        }
        "sources" => {
            sources::set_tab("sources");
            shell::go(Section::Wire);
        }
        "beat" => {
            sources::set_tab("sources");
            sources::open_beat("");
            shell::go(Section::Wire);
        }
        "memory" | "collections" | "safekeeping" | "packs" => {
            let tab = ["memory", "collections", "safekeeping", "packs"].iter().position(|k| *k == item.go).unwrap_or(0);
            memory::st(|s| {
                s.tab = tab;
                s.party = 0;
            });
            shell::go(Section::Memory);
        }
        _ => shell::go(Section::Cases),
    }
}

/// The primary button of the next step.
fn step_act(step: &GuideItem) -> gtk::Button {
    let item = step.clone();
    let go = act(&step.title, true, None, move || show(&item));
    go.set_valign(gtk::Align::Center);
    go
}

/// The one next step of setting up, or `None` once set up (guide.md 2.4).
pub fn next_step_card() -> Option<gtk::Widget> {
    let step = core::next_step()?;
    let left = column(3, &[label("Next step", "amber", 11.0).upcast(), text(&step.title, 16.0, "ink").upcast(), text(&step.how, 13.0, "muted").upcast()]);
    Some(card(&split(&left, &step_act(&step), 12), 16).upcast())
}

/// Removes the sample after the confirmation of ui.md 6.x, as on the Desk.
pub fn remove_sample() {
    spawn(async {
        if dialogs::confirm(&t("desk.removeSample.confirm.title"), &t("desk.removeSample.confirm.body"), &t("desk.removeSample.confirm.yes")).await {
            shell::try_(|| {
                core::sample_remove()?;
                shell::draw();
                Ok(())
            });
        }
    })
}

/// What the sample is, on the sample case itself (guide.md 4).
pub fn sample_banner() -> gtk::Widget {
    let actions = hbox(8);
    if let Some(step) = core::next_step() {
        actions.append(&step_act(&step));
    }
    actions.append(&act("Remove sample", false, None, remove_sample));
    actions.set_valign(gtk::Align::Center);
    let left = column(
        3,
        &[
            label("Fictional sample", "amber", 11.0).upcast(),
            text("Northbrook is made up, for looking around. Nothing you do in it is kept, and it teaches the app nothing.", 13.5, "soft").upcast(),
        ],
    );
    let b = split(&left, &actions, 12);
    add_dyn(&b, "& { background-color: #221A10; border-bottom: 1px solid #4A3A1C; padding: 12px 24px 12px 24px; }");
    b.upcast()
}

fn counts() -> (usize, usize) {
    let all = core::proficiency();
    (all.iter().map(|g| g.count()).sum(), all.iter().map(|g| g.items.len()).sum())
}

/// The rail's entry: the name and how much has been done (guide.md 2.6).
pub fn rail_tile(compact: bool) -> gtk::Button {
    let (done, total) = counts();
    let on = shell::app().section.get() == Section::Guide;
    let gl = glyph(G::Guide, 17, Some(if on { "red" } else { "muted" }));
    let content: gtk::Widget = if compact {
        let r = row(12, &[gl.upcast()]);
        r.set_halign(gtk::Align::Center);
        r.upcast()
    } else {
        let name = if on { text_in(NAME, Fam::Ui, 14.0, "ink", 600).lines(1) } else { text(NAME, 14.0, "soft").lines(1) };
        let col = column(1, &[name.upcast(), label(&format!("{done} of {total} done"), "muted", 11.0).lines(1).upcast()]);
        row(12, &[gl.upcast(), col.upcast()]).upcast()
    };
    let b = tile(&content, &format!("{NAME}, {done} of {total} done"), Some(if on { SELECTED_SOFT } else { RAIL_OFF }), || shell::go(Section::Guide));
    tile_pad(&b, 12, 9, 10, 9);
    if compact {
        b.set_tooltip_text(Some(&format!("{NAME} · {done}/{total}")));
    }
    b
}

/// The Know your desk page (guide.md 2.6).
pub fn draw() -> gtk::Widget {
    if matches!(core::catch_up(), Ok(n) if n > 0) {
        // The rail's count follows once this draw is over.
        gtk::glib::idle_add_local_once(shell::draw_rail);
    }
    let all = core::proficiency();
    let (done, total) = counts();
    let page = vbox(22);
    if let Some(next) = next_step_card() {
        page.append(&next);
    }
    for g in &all {
        let group = vbox(8);
        group.append(&section_title(&g.group.name, Some(label(&format!("{} of {}", g.count(), g.items.len()), if g.complete() { "green" } else { "muted" }, 11.0).upcast())));
        if g.complete() {
            group.append(&text(&g.group.done, 13.0, "green"));
        }
        for (item, did) in &g.items {
            let trailing: gtk::Widget = if *did {
                label("Done", "green", 11.0).upcast()
            } else {
                let it = item.clone();
                let show_me = act("Show me", false, None, move || show(&it));
                set_name(&show_me, &format!("Show me: {}", item.title));
                show_me.upcast()
            };
            trailing.set_valign(gtk::Align::Center);
            let mark = glyph(if *did { G::CheckMark } else { G::CircleRing }, 15, Some(if *did { "green" } else { "muted" }));
            mark.set_valign(gtk::Align::Start);
            mark.set_margin_top(3);
            let words = column(3, &[text(&item.title, 14.5, if *did { "soft" } else { "ink" }).upcast(), text(&item.how, 13.0, "muted").upcast()]);
            let left = hbox(12);
            left.append(&mark);
            left.append(&words);
            group.append(&card(&split(&left, &trailing, 12), 12));
        }
        page.append(&group);
    }
    let header = "Show a tip the first time something becomes useful";
    let (tips, _) = toggle(Some(header), core::tips(), on_off(), header, core::set_tips);
    page.append(&tips);
    sheet(&[
        page_title(NAME, &format!("{done} of {total} done. This is not a test: it is what the desk can do, ticked the first time you do each thing."), &[]).upcast(),
        page.upcast(),
    ])
    .upcast()
}
