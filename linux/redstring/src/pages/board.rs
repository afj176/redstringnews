//! The case board (spec/ui.md 9.2–9.7): cork, papers, sagging red yarn, pins, drag, zoom.
//!
//! Structure: frame → ScrolledWindow → zoom Pane (scales its child) → Fixed canvas 1210 × H
//! holding, bottom to top: the cork picture, the papers (each placed with a transform:
//! translate to its top-centre, rotate by its tilt), one DrawingArea for all strings and one for
//! all pin heads. Strings and pins do not take pointer input.

use super::*;
use crate::core::{self, CaseFile, Figure, Spot};
use crate::fmt;
use crate::pages::cases::{cited, source, state_word, styled};
use crate::pane;
use crate::shared::{design, t, tf};
use crate::shell;
use crate::theme::*;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib, graphene, gsk};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

const W: f64 = 1210.0;
const PAPER_INK: &str = "#1F1A14";

struct Node {
    id: String,
    kind: &'static str,
    width: f64,
    pin: &'static str,
    view: gtk::Box,
    x: Cell<f64>,
    y: Cell<f64>,
    tilt: f64,
    /// The source node a claim or exhibit hangs from.
    src: Option<usize>,
}

/// A connection drawn between two subjects (board.md 1): its layer's colour, its width by
/// confidence, and whether an editor accepted it.
#[derive(Clone)]
struct Lead {
    a: String,
    b: String,
    color: String,
    width: f64,
    accepted: bool,
}

struct Yarn {
    a: usize,
    b: usize,
    lead: Option<Lead>,
}

struct Board {
    case_id: i64,
    nodes: RefCell<Vec<Node>>,
    strings: RefCell<Vec<Yarn>>,
    canvas: gtk::Fixed,
    cork: gtk::Picture,
    yarn_da: gtk::DrawingArea,
    pin_da: gtk::DrawingArea,
    h: Cell<f64>,
    zoom: Rc<Cell<f64>>,
    size: Rc<Cell<(f64, f64)>>,
    zpane: pane::Pane,
    sw: gtk::ScrolledWindow,
    zoom_label: gtk::Label,
    hot: Cell<Option<usize>>,
    z: Cell<i32>,
    fitted: Cell<bool>,
    last: Cell<(i32, i32)>,
    filter: Cell<usize>,
    /// The board alone fills the screen (ui.md 9.2): Fit and Cover may zoom further.
    full: bool,
}

fn tilt_of(id: &str) -> f64 {
    (fmt::fnv1a(&format!("{id}tilt")) % 70) as f64 / 10.0 - 3.5
}

/// A case's board. `full_screen` is whether the board fills the screen, for an open case (it
/// gets the full-screen button); `None` in the Archive.
pub fn draw(c: &CaseFile, full_screen: Option<bool>) -> gtk::Widget {
    let full = full_screen == Some(true);
    let canvas = gtk::Fixed::new();
    let cork = gtk::Picture::for_filename(design("cork.png"));
    cork.set_content_fit(gtk::ContentFit::Cover);
    cork.set_can_shrink(true);
    cork.set_can_target(false);
    cork.set_size_request(W as i32, 820);
    canvas.put(&cork, 0.0, 0.0);
    let yarn_da = gtk::DrawingArea::new();
    yarn_da.set_can_target(false);
    let pin_da = gtk::DrawingArea::new();
    pin_da.set_can_target(false);

    let zoom = Rc::new(Cell::new(1.0));
    let size = Rc::new(Cell::new((W, 820.0)));
    let zpane = pane::zoom(&canvas, zoom.clone(), size.clone());
    zpane.set_halign(gtk::Align::Start);
    zpane.set_valign(gtk::Align::Start);
    let sw = gtk::ScrolledWindow::new();
    sw.set_child(Some(&zpane));
    sw.set_hexpand(true);
    sw.set_vexpand(true);
    add_dyn(&sw, "& { background-color: #2A1B0C; }");
    let zoom_label = text("100%", 14.0, "soft").nowrap().centered();
    zoom_label.set_size_request(42, -1);

    let b = Rc::new(Board {
        case_id: c.id,
        nodes: RefCell::new(Vec::new()),
        strings: RefCell::new(Vec::new()),
        canvas: canvas.clone(),
        cork,
        yarn_da: yarn_da.clone(),
        pin_da: pin_da.clone(),
        h: Cell::new(820.0),
        zoom,
        size,
        zpane,
        sw: sw.clone(),
        zoom_label: zoom_label.clone(),
        hot: Cell::new(None),
        z: Cell::new(10),
        fitted: Cell::new(false),
        last: Cell::new((0, 0)),
        filter: Cell::new(0),
        full,
    });
    build(&b, c);
    canvas.put(&yarn_da, 0.0, 0.0);
    canvas.put(&pin_da, 0.0, 0.0);
    {
        let w = Rc::downgrade(&b);
        yarn_da.set_draw_func(move |_, cr, _, _| {
            if let Some(b) = w.upgrade() {
                draw_strings(&b, cr);
            }
        });
        let w = Rc::downgrade(&b);
        pin_da.set_draw_func(move |_, cr, _, _| {
            if let Some(b) = w.upgrade() {
                draw_pins(&b, cr);
            }
        });
    }
    let saved = c.meta.layout.clone();
    arrange(&b, &saved);
    place_all(&b);
    interactions(&b);

    // Fit once the viewer has a size; afterwards only cover.
    {
        let w = Rc::downgrade(&b);
        sw.add_tick_callback(move |sw, _| {
            let Some(b) = w.upgrade() else { return glib::ControlFlow::Break };
            let s = (sw.width(), sw.height());
            if s.0 > 0 && s.1 > 0 && s != b.last.get() {
                b.last.set(s);
                if !b.fitted.get() {
                    b.fitted.set(true);
                    fit(&b);
                } else {
                    cover(&b);
                }
            }
            glib::ControlFlow::Continue
        });
    }

    // Toolbar.
    let id = c.id;
    let add = act(&t("board.addSubject"), false, Some(G::Add), move || crate::pages::subjects::add_subject(id));
    set_name(&add, &t("board.addSubject.accessibleName"));
    let filters = ["board.filter.everything", "board.filter.claims", "board.filter.clippings", "board.filter.exhibits", "board.filter.people", "board.filter.placesThings"];
    let items: Vec<String> = filters.iter().map(|k| t(k)).collect();
    let wf = Rc::downgrade(&b);
    let filter = combo(&items, 0, 120, &t("board.filter.accessibleName"), move |i| {
        if let Some(b) = wf.upgrade() {
            b.filter.set(i);
            apply_filter(&b);
        }
    });
    let (w1, w2, w3, w4) = (Rc::downgrade(&b), Rc::downgrade(&b), Rc::downgrade(&b), Rc::downgrade(&b));
    let tools = row(
        6,
        &[
            add.upcast(),
            filter.upcast(),
            icon_button(G::ZoomOut, &t("board.zoomOut"), move || {
                if let Some(b) = w1.upgrade() {
                    set_zoom(&b, b.zoom.get() - 0.1);
                }
            })
            .upcast(),
            zoom_label.upcast(),
            icon_button(G::ZoomIn, &t("board.zoomIn"), move || {
                if let Some(b) = w2.upgrade() {
                    set_zoom(&b, b.zoom.get() + 0.1);
                }
            })
            .upcast(),
            icon_button(G::FitPage, &t("board.fit"), move || {
                if let Some(b) = w3.upgrade() {
                    fit(&b);
                }
            })
            .upcast(),
            icon_button(G::UpdateRestore, &t("board.reset"), move || {
                if let Some(b) = w4.upgrade() {
                    arrange(&b, &[]);
                    cover(&b);
                    place_all(&b);
                    save_layout(&b, true);
                }
            })
            .upcast(),
        ],
    );
    // Full screen (ui.md 9.2): the board alone fills the screen; F11 and Esc do the same.
    if full_screen.is_some() {
        tools.append(&if full {
            icon_button(G::BackToWindow, &tx("board.leaveFullScreen", "Leave full screen (Esc)"), || shell::set_board_full(false, true))
        } else {
            icon_button(G::FullScreen, &tx("board.fullScreen", "Full screen (F11)"), || shell::set_board_full(true, true))
        });
    }
    let bar = vbox(0);
    bar.add_css_class("board-toolbar");
    pad(&tools, 8, 8, 8, 8);
    bar.append(&tools);
    bar.set_halign(gtk::Align::End);
    bar.set_valign(gtk::Align::End);
    bar.set_margin_end(14);
    bar.set_margin_bottom(14);

    let ov = gtk::Overlay::new();
    ov.set_child(Some(&sw));
    ov.add_overlay(&bar);
    let frame = vbox(0);
    frame.add_css_class("board-frame");
    frame.set_overflow(gtk::Overflow::Hidden);
    frame.append(&ov);
    ov.set_vexpand(true);
    // Keep the board alive as long as its frame.
    unsafe {
        frame.set_data("board", b);
    }
    frame.upcast()
}

// ---- building ---------------------------------------------------------------------------

fn add_node(b: &Rc<Board>, id: String, kind: &'static str, paper: gtk::Box, name: &str, width: f64, pin: &'static str, src: Option<usize>) -> usize {
    paper.set_size_request(width as i32, -1);
    paper.set_margin_top(9);
    paper.set_focusable(true);
    paper.set_can_focus(true);
    paper.add_css_class("board-paper");
    add_dyn(&paper, "& { box-shadow: 0 8px 22px rgba(0,0,0,0.35); } &:focus-visible { outline: 2px solid #FFFFFF; outline-offset: 2px; }");
    set_name(&paper, name);
    b.canvas.put(&paper, 0.0, 0.0);
    let tilt = tilt_of(&id);
    let mut nodes = b.nodes.borrow_mut();
    nodes.push(Node { id, kind, width, pin, view: paper, x: Cell::new(0.0), y: Cell::new(0.0), tilt, src });
    nodes.len() - 1
}

fn tie(b: &Board, a: usize, c: usize) {
    b.strings.borrow_mut().push(Yarn { a, b: c, lead: None });
}

fn build(b: &Rc<Board>, c: &CaseFile) {
    let sources = cited(c);
    let mut src_node: HashMap<i64, usize> = HashMap::new();
    for s in &sources {
        let a = source(*s);
        let k = add_node(b, format!("s{s}"), "source", clipping(&a), &tf("board.clipping.accessibleName", &[("domain", &a.domain()), ("title", &a.title)]), 278.0, "#2A55A8", None);
        src_node.insert(*s, k);
    }
    let mut claim_nodes = Vec::new();
    for (i, cl) in c.draft.claims.iter().enumerate() {
        let state = c.meta.state(i);
        let name = tf("board.claim.accessibleName", &[("n", &(i + 1).to_string()), ("state", &state_word(&state)), ("text", &cl.text)]);
        let s = src_node.get(&cl.source).copied();
        let k = add_node(b, format!("c{i}"), "claim", claim_note(i, &cl.text, &state), &name, 248.0, "#C8302A", s);
        if let Some(s) = s {
            tie(b, k, s);
        }
        claim_nodes.push(k);
    }
    let q = c.draft.open_question.trim();
    if !q.is_empty() {
        add_node(b, "q".into(), "question", sticky(q), &tf("board.sticky.accessibleName", &[("question", q)]), 224.0, "#E8C63A", None);
    }
    let figures = core::figures(c.id);
    let articles: Vec<core::Article> = sources.iter().map(|s| source(*s)).collect();
    let connect = |k: usize, name: &str| {
        let low = name.to_lowercase();
        let mut any = false;
        for (i, cl) in c.draft.claims.iter().enumerate() {
            if format!("{} {}", cl.text, cl.quote).to_lowercase().contains(&low) {
                tie(b, k, claim_nodes[i]);
                any = true;
            }
        }
        if !any {
            if let Some(a) = articles.iter().find(|a| format!("{} {}", a.title, a.body).to_lowercase().contains(&low)) {
                if let Some(s) = src_node.get(&a.id) {
                    tie(b, k, *s);
                }
            }
        }
    };
    let mut named: Vec<String> = Vec::new();
    for p in &c.meta.people {
        named.push(p.name.clone());
        let fig = figures.iter().find(|f| f.name.to_lowercase() == p.name.to_lowercase());
        let pictured = fig.map(|f| f.has_picture()).unwrap_or(false);
        let (paper, name) = portrait(&p.name, "person", &p.role, fig, Some(&p.legal));
        let k = add_node(b, format!("p{}", p.name), "person", paper, &name, if pictured { 232.0 } else { 224.0 }, "#F0EADB", None);
        connect(k, &p.name);
    }
    for f in figures.iter().filter(|f| f.kind != "person" && !named.contains(&f.name)) {
        let (paper, name) = portrait(&f.name, &f.kind, &f.role, Some(f), None);
        let k = add_node(b, format!("f{}", f.name), "subject", paper, &name, if f.has_picture() { 232.0 } else { 224.0 }, "#2A55A8", None);
        connect(k, &f.name);
    }
    for s in &sources {
        for e in core::exhibits(*s) {
            let caption = if e.description.is_empty() { t("board.polaroid.awaiting") } else { e.description.clone() };
            let sn = src_node.get(s).copied();
            let k = add_node(b, format!("e{}", e.id), "exhibit", polaroid(&e.file, &caption), &tf("board.polaroid.accessibleName", &[("caption", &caption)]), 206.0, "#2F7A3A", sn);
            if let Some(sn) = sn {
                tie(b, k, sn);
            }
        }
    }
    // Leads: connections whose ends are both on the board.
    let subject = |name: &str| -> Option<usize> {
        let key = core::name_key(name);
        b.nodes.borrow().iter().position(|n| (n.kind == "person" || n.kind == "subject") && core::name_key(&n.id[1..]) == key)
    };
    for lead in board_leads(c, &figures) {
        if let (Some(from), Some(to)) = (subject(&lead.a), subject(&lead.b)) {
            if from == to {
                continue;
            }
            let dup = b.strings.borrow().iter().any(|s| s.lead.is_some() && ((s.a == from && s.b == to) || (s.a == to && s.b == from)));
            if !dup {
                b.strings.borrow_mut().push(Yarn { a: from, b: to, lead: Some(lead) });
            }
        }
    }
}

/// Links the editor has not dismissed whose ends are both on the board, by card name, with the
/// colour of their layer and the weight of their confidence (board.md 1).
fn board_leads(c: &CaseFile, figures: &[Figure]) -> Vec<Lead> {
    let mut on_board: HashMap<i64, String> = HashMap::new();
    for name in figures.iter().map(|f| f.name.clone()).chain(c.meta.people.iter().map(|p| p.name.clone())) {
        if let Some(actor) = core::known(&name).first() {
            on_board.entry(*actor).or_insert(name);
        }
    }
    let links = core::links(c.id);
    let ids: Vec<i64> = links.iter().flat_map(|l| l.facts.iter().copied()).collect();
    let facts: HashMap<i64, core::Fact> = core::facts_by_ids(&ids).into_iter().map(|f| (f.id, f)).collect();
    let mut out = Vec::new();
    for l in &links {
        let mine: Vec<core::Fact> = l.facts.iter().filter_map(|id| facts.get(id).cloned()).collect();
        let mut ends: Vec<i64> = Vec::new();
        for id in mine.iter().flat_map(|f| [f.subject, f.object]) {
            if on_board.contains_key(&id) && !ends.contains(&id) {
                ends.push(id);
            }
        }
        if ends.len() < 2 {
            continue;
        }
        let layer = core::layer_of(&mine);
        out.push(Lead {
            a: on_board[&ends[0]].clone(),
            b: on_board[&ends[ends.len() - 1]].clone(),
            color: layer.string,
            width: core::layer_width(l.confidence),
            accepted: l.status == "accepted",
        });
    }
    out
}

// ---- papers (9.3) -----------------------------------------------------------------------

fn paper(bg: &str, l: i32, t_: i32, r: i32, bo: i32, gap: i32, extra: &str) -> gtk::Box {
    let b = vbox(gap);
    add_dyn(&b, &format!("& {{ background-color: {}; padding: {t_}px {r}px {bo}px {l}px; {extra} }}", css(bg)));
    b
}

fn plabel(s: &str, color: &str, size: f64) -> gtk::Label {
    label(s, color, size)
}

fn stamp(state: &str) -> gtk::Widget {
    let (word, tone) = match state {
        "verified" => (t("board.stamp.verified"), "#2F7A3A"),
        "disputed" => (t("board.stamp.disputed"), "#B3261E"),
        _ => (t("board.stamp.unverified"), "#7A6335"),
    };
    let l = display(&word, 13.0, tone).nowrap();
    let mut f = Font::new(Fam::Display, 13.0);
    f.weight = 700;
    f.spacing_em = 0.06;
    style(&l, &f, Some(tone));
    let bx = vbox(0);
    pad(&l, 7, 2, 7, 2);
    bx.append(&l);
    add_dyn(&bx, &format!("& {{ border: 2px solid {}; }}", css(tone)));
    bx.set_opacity(0.85);
    let (_, nw, _, _) = bx.measure(gtk::Orientation::Horizontal, -1);
    let (_, nh, _, _) = bx.measure(gtk::Orientation::Vertical, nw);
    let fx = gtk::Fixed::new();
    fx.put(&bx, 0.0, 0.0);
    let (w, h) = (nw as f32, nh as f32);
    let tr = gsk::Transform::new()
        .translate(&graphene::Point::new(w / 2.0, h / 2.0))
        .rotate(-5.0)
        .translate(&graphene::Point::new(-w / 2.0, -h / 2.0));
    fx.set_child_transform(&bx, Some(&tr));
    fx.set_halign(gtk::Align::End);
    fx.upcast()
}

fn claim_note(i: usize, text_: &str, state: &str) -> gtk::Box {
    let p = paper("#F5E29A", 18, 18, 16, 14, 9, "");
    p.append(&plabel(&tf("board.claim.label", &[("nn", &fmt::nn(i as i64 + 1))]), "#9A2A20", 11.0));
    p.append(&styled(text_, Fam::Typewriter, 15.0, PAPER_INK, 700, 20.0, false).lines(6));
    p.append(&stamp(state));
    p
}

fn clipping(a: &core::Article) -> gtk::Box {
    let p = paper("#F1E9D2", 18, 18, 18, 18, 7, "");
    let date10: String = a.date.chars().take(10).collect();
    p.append(&plabel(&tf("board.clipping.meta", &[("domain", &a.domain()), ("date10", &date10)]), "#6B4F2A", 10.0));
    p.append(&display(&a.title, 21.0, "#1A1612").lines(4));
    let rule = vbox(0);
    rule.set_size_request(-1, 1);
    add_dyn(&rule, "& { background-color: rgba(26,22,18,0.353); min-height: 1px; }");
    p.append(&rule);
    if !a.body.is_empty() {
        p.append(&styled(&fmt::take(&a.body, 600), Fam::Serif, 12.5, "#3B3225", 400, 17.0, false).lines(5));
    }
    p
}

fn sticky(q: &str) -> gtk::Box {
    let p = paper("#F4A8C4", 18, 18, 18, 18, 8, "min-height: 124px;");
    p.append(&plabel(&t("board.sticky.label"), "#7A2450", 11.0));
    p.append(&styled(q, Fam::Hand, 20.0, PAPER_INK, 700, 0.0, false).lines(6));
    p
}

fn kind_glyph(kind: &str) -> G {
    match kind {
        "person" => G::Contact,
        "organization" => G::Bank,
        "place" => G::MapPin,
        "event" => G::Calendar,
        _ => G::Package,
    }
}

fn legal_word(legal: &str) -> String {
    match legal {
        "cleared" => t("legal.cleared"),
        "flagged" => t("legal.flagged"),
        _ => t("legal.pending"),
    }
}

/// Cover-fitted image of fixed height.
pub fn cover_image(path: &str, height: i32) -> gtk::Picture {
    let pic = shell::media_picture(path);
    pic.set_content_fit(gtk::ContentFit::Cover);
    pic.set_can_shrink(true);
    pic.set_size_request(-1, height);
    pic.set_hexpand(true);
    pic
}

fn portrait(name: &str, kind: &str, role: &str, fig: Option<&Figure>, legal: Option<&str>) -> (gtk::Box, String) {
    let kind_name_ = kind_name(kind);
    let mut spoken = tf("board.portrait.spoken", &[("kind", &kind_name_), ("name", name)]);
    if !role.is_empty() {
        spoken.push_str(&tf("board.portrait.spokenRole", &[("role", role)]));
    }
    if let Some(l) = legal {
        spoken.push_str(&tf("board.portrait.spokenLegal", &[("legal", &legal_word(l))]));
    }
    let legal_label = |dark: bool| -> Option<gtk::Label> {
        legal.map(|l| {
            let tone = match (l, dark) {
                ("cleared", false) => "#2F7A3A",
                ("flagged", false) => "#B3261E",
                (_, false) => "#8A6A1F",
                ("cleared", true) => "green",
                ("flagged", true) => "red",
                _ => "amber",
            };
            plabel(&tf("board.portrait.legal", &[("legal", &legal_word(l))]), tone, 10.0)
        })
    };
    match fig.filter(|f| f.has_picture()) {
        Some(f) => {
            let p = paper("#F6EFDE", 10, 10, 10, 12, 4, "");
            let well = gtk::Overlay::new();
            let bg = vbox(0);
            add_dyn(&bg, "& { background-color: #2A221A; }");
            bg.set_size_request(-1, 196);
            bg.append(&cover_image(&f.file, 196));
            well.set_child(Some(&bg));
            if !f.confirmed {
                let badge = vbox(0);
                let bl = plabel(&t("board.portrait.unconfirmed"), "#1A1612", 10.0).nowrap();
                pad(&bl, 6, 2, 6, 2);
                badge.append(&bl);
                add_dyn(&badge, "& { background-color: #E8C63A; }");
                badge.set_halign(gtk::Align::Start);
                badge.set_valign(gtk::Align::End);
                badge.set_margin_start(6);
                badge.set_margin_bottom(6);
                well.add_overlay(&badge);
            }
            p.append(&well);
            let r = hbox(6);
            r.set_margin_top(6);
            r.append(&plabel(&kind_name_, "#9A2A20", 10.0).nowrap());
            if let Some(l) = legal_label(false) {
                r.append(&l.nowrap());
            }
            p.append(&r);
            p.append(&display(name, 20.0, PAPER_INK).lines(2));
            if !role.is_empty() {
                p.append(&styled(role, Fam::Serif, 13.0, "#3B3225", 400, 0.0, false).lines(2));
            }
            let credit: Vec<&str> = [f.credit.as_str(), f.license.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
            if !credit.is_empty() {
                p.append(&plabel(&tf("board.portrait.credit", &[("credit", &credit.join(" \u{00B7} "))]), "#7A6A52", 9.0).lines(1));
            }
            spoken.push_str(&t(if f.confirmed { "board.portrait.spokenWithPhoto" } else { "board.portrait.spokenUnconfirmedPhoto" }));
            (p, spoken)
        }
        None => {
            let p = paper("#1F1A14", 14, 14, 14, 14, 5, "border: 1px solid #3B3225;");
            let well = vbox(0);
            well.set_size_request(-1, 74);
            add_dyn(&well, "& { background-color: #2A231B; border-radius: 3px; }");
            let g = glyph(kind_glyph(kind), 30, Some("#6E6250"));
            g.set_vexpand(true);
            g.set_valign(gtk::Align::Center);
            g.set_halign(gtk::Align::Center);
            well.append(&g);
            p.append(&well);
            let r = hbox(6);
            r.append(&plabel(&kind_name_, "red", 10.0).nowrap());
            if let Some(l) = legal_label(true) {
                r.append(&l.nowrap());
            }
            p.append(&r);
            p.append(&display(name, 21.0, "ink").lines(2));
            if !role.is_empty() {
                p.append(&text(role, 13.0, "soft").lines(3));
            }
            p.append(&plabel(&t("board.portrait.noPicture"), "muted", 10.0));
            spoken.push_str(&t("board.portrait.spokenNoPicture"));
            (p, spoken)
        }
    }
}

fn polaroid(file: &str, caption: &str) -> gtk::Box {
    let p = paper("#F6EFDE", 12, 14, 12, 12, 8, "");
    let low = file.to_lowercase();
    let frame = vbox(0);
    frame.set_size_request(-1, 160);
    let is_image = [".png", ".jpg", ".jpeg"].iter().any(|e| low.ends_with(e)) && std::path::Path::new(file).exists();
    if is_image {
        frame.append(&cover_image(file, 160));
    } else {
        add_dyn(&frame, "& { background-color: #3A3027; }");
        let g = glyph(if low.ends_with(".wav") { G::Audio } else { G::Video }, 34, Some("soft"));
        g.set_vexpand(true);
        g.set_valign(gtk::Align::Center);
        frame.append(&g);
    }
    p.append(&frame);
    p.append(&styled(caption, Fam::Hand, 15.0, PAPER_INK, 700, 0.0, false).centered().lines(2));
    p
}

// ---- layout (9.5) -----------------------------------------------------------------------

fn arrange(b: &Board, saved: &[(String, Spot)]) {
    let lanes = [22.0, 306.0, 616.0, 928.0];
    let mut floor = [44.0f64, 70.0, 44.0, 70.0];
    let nodes = b.nodes.borrow();
    let put = |n: &Node, lane: usize, height: f64, floor: &mut [f64; 4]| {
        n.x.set(lanes[lane] + (fmt::fnv1a(&n.id) % 13) as f64);
        n.y.set(floor[lane]);
        floor[lane] += height + 26.0;
    };
    let mut side: HashMap<usize, usize> = HashMap::new();
    let mut i = 0;
    for (k, n) in nodes.iter().enumerate().filter(|(_, n)| n.kind == "source") {
        side.insert(k, i % 2);
        put(n, 1 + i % 2, 250.0, &mut floor);
        i += 1;
    }
    for n in nodes.iter().filter(|n| n.kind == "claim") {
        let s = n.src.and_then(|s| side.get(&s).copied()).unwrap_or(0);
        let mut lane = if s == 0 { 0 } else { 3 };
        if floor[lane] > floor[3 - lane] + 300.0 {
            lane = 3 - lane;
        }
        put(n, lane, 218.0, &mut floor);
    }
    for n in nodes.iter().filter(|n| n.kind != "source" && n.kind != "claim") {
        let mut lane = 0;
        for l in 1..4 {
            if floor[l] < floor[lane] {
                lane = l;
            }
        }
        let height = match n.kind {
            "exhibit" => 250.0,
            "question" => 220.0,
            _ if n.width == 232.0 => 390.0,
            _ => 270.0,
        };
        put(n, lane, height, &mut floor);
    }
    for n in nodes.iter() {
        if let Some((_, s)) = saved.iter().find(|(k, _)| *k == n.id) {
            n.x.set(s.x.clamp(4.0, W - n.width - 4.0));
            n.y.set(s.y.max(4.0));
        }
    }
    let max_floor = floor.iter().cloned().fold(0.0, f64::max);
    let mut h = (820.0f64).max(max_floor + 120.0);
    if let Some(my) = nodes.iter().map(|n| n.y.get()).reduce(f64::max) {
        h = h.max(my + 320.0);
    }
    drop(nodes);
    set_height(b, h);
}

fn set_height(b: &Board, h: f64) {
    b.h.set(h);
    b.size.set((W, h));
    b.cork.set_size_request(W as i32, h as i32);
    b.yarn_da.set_size_request(W as i32, h as i32);
    b.pin_da.set_size_request(W as i32, h as i32);
    b.zpane.queue_resize();
}

fn place(b: &Board, n: &Node) {
    let tr = gsk::Transform::new()
        .translate(&graphene::Point::new((n.x.get() + n.width / 2.0) as f32, n.y.get() as f32))
        .rotate(n.tilt as f32)
        .translate(&graphene::Point::new((-n.width / 2.0) as f32, 0.0));
    b.canvas.set_child_transform(&n.view, Some(&tr));
}

fn place_all(b: &Board) {
    for n in b.nodes.borrow().iter() {
        place(b, n);
    }
    b.yarn_da.queue_draw();
    b.pin_da.queue_draw();
}

fn save_layout(b: &Board, empty_: bool) {
    // A card was moved: the board is arranged, and it can fill the screen (guide.md 2.3, 3).
    if !empty_ && !b.nodes.borrow().is_empty() {
        crate::pages::guide::did("board");
        crate::pages::guide::tip("board");
    }
    shell::try_(|| {
        let Some(c) = core::case(b.case_id) else { return Ok(()) };
        let mut meta = c.meta.clone();
        meta.layout.clear();
        if !empty_ {
            for n in b.nodes.borrow().iter() {
                meta.layout.push((n.id.clone(), Spot { x: n.x.get(), y: n.y.get() }));
            }
        }
        core::save_meta(b.case_id, &meta)
    });
}

fn base_zoom(b: &Board) -> f64 {
    (b.sw.width() as f64 / W).clamp(0.35, if b.full { 1.6 } else { 1.15 })
}

fn cover(b: &Board) {
    let vh = b.sw.height() as f64;
    if vh <= 0.0 {
        return;
    }
    let need = vh / base_zoom(b);
    if need > b.h.get() {
        set_height(b, need);
        b.yarn_da.queue_draw();
        b.pin_da.queue_draw();
    }
}

fn fit(b: &Board) {
    set_zoom(b, base_zoom(b));
    cover(b);
    let sw = b.sw.clone();
    glib::idle_add_local_once(move || {
        sw.hadjustment().set_value(0.0);
        sw.vadjustment().set_value(0.0);
    });
}

fn set_zoom(b: &Board, z: f64) {
    let z = z.clamp(0.35, 1.6);
    b.zoom.set(z);
    b.zpane.queue_resize();
    b.zoom_label.set_text(&tf("board.zoom", &[("percent", &((z * 100.0).round() as i64).to_string())]));
}

fn apply_filter(b: &Board) {
    let kinds = ["", "claim", "source", "exhibit", "person", "subject"];
    let want = kinds[b.filter.get().min(5)];
    for n in b.nodes.borrow().iter() {
        n.view.set_opacity(if want.is_empty() || n.kind == want { 1.0 } else { 0.25 });
    }
}

fn base_opacity(b: &Board, n: &Node) -> f64 {
    let kinds = ["", "claim", "source", "exhibit", "person", "subject"];
    let want = kinds[b.filter.get().min(5)];
    if want.is_empty() || n.kind == want { 1.0 } else { 0.25 }
}

// ---- interaction (9.4) ------------------------------------------------------------------

fn node_at(b: &Board, x: f64, y: f64) -> Option<usize> {
    let w = b.canvas.pick(x, y, gtk::PickFlags::DEFAULT)?;
    b.nodes.borrow().iter().position(|n| w == *n.view.upcast_ref::<gtk::Widget>() || w.is_ancestor(&n.view))
}

fn raise(b: &Board, i: usize) {
    let nodes = b.nodes.borrow();
    let n = &nodes[i];
    n.view.insert_before(&b.canvas, Some(&b.yarn_da));
    b.z.set(b.z.get() + 1);
    place(b, n);
}

fn move_to(b: &Board, i: usize, x: f64, y: f64) {
    let nodes = b.nodes.borrow();
    let n = &nodes[i];
    n.x.set(x.clamp(4.0, W - n.width - 4.0));
    n.y.set(y.clamp(4.0, b.h.get() - 80.0));
    place(b, n);
    b.yarn_da.queue_draw();
    b.pin_da.queue_draw();
}

fn open_evidence(b: &Board, i: usize) {
    let id = b.nodes.borrow()[i].id.clone();
    crate::pages::subjects::evidence(b.case_id, id);
}

fn interactions(b: &Rc<Board>) {
    // Drag (and click) on the canvas.
    let drag = gtk::GestureDrag::new();
    let state: Rc<Cell<(Option<usize>, f64, f64, bool)>> = Rc::new(Cell::new((None, 0.0, 0.0, false)));
    {
        let (w, st) = (Rc::downgrade(b), state.clone());
        drag.connect_drag_begin(move |g, x, y| {
            let Some(b) = w.upgrade() else { return };
            match node_at(&b, x, y) {
                Some(i) => {
                    let (nx, ny) = {
                        let n = &b.nodes.borrow()[i];
                        (n.x.get(), n.y.get())
                    };
                    st.set((Some(i), nx, ny, false));
                    g.set_state(gtk::EventSequenceState::Claimed);
                }
                None => {
                    st.set((None, 0.0, 0.0, false));
                    g.set_state(gtk::EventSequenceState::Denied);
                }
            }
        });
    }
    {
        let (w, st) = (Rc::downgrade(b), state.clone());
        drag.connect_drag_update(move |_, dx, dy| {
            let Some(b) = w.upgrade() else { return };
            let (i, x0, y0, mut moved) = st.get();
            let Some(i) = i else { return };
            if !moved && dx.abs() + dy.abs() > 4.0 {
                moved = true;
                raise(&b, i);
                b.nodes.borrow()[i].view.set_opacity(0.94);
                st.set((Some(i), x0, y0, true));
            }
            if moved {
                move_to(&b, i, x0 + dx, y0 + dy);
            }
        });
    }
    {
        let (w, st) = (Rc::downgrade(b), state.clone());
        drag.connect_drag_end(move |_, _, _| {
            let Some(b) = w.upgrade() else { return };
            let (i, _, _, moved) = st.get();
            st.set((None, 0.0, 0.0, false));
            let Some(i) = i else { return };
            if moved {
                {
                    let nodes = b.nodes.borrow();
                    nodes[i].view.set_opacity(base_opacity(&b, &nodes[i]));
                }
                save_layout(&b, false);
            } else {
                open_evidence(&b, i);
            }
        });
    }
    b.canvas.add_controller(drag);

    // Hover, focus and keys per paper.
    let count_ = b.nodes.borrow().len();
    for i in 0..count_ {
        let view = b.nodes.borrow()[i].view.clone();
        let motion = gtk::EventControllerMotion::new();
        let w = Rc::downgrade(b);
        motion.connect_enter(move |_, _, _| highlight(&w, Some(i)));
        let w = Rc::downgrade(b);
        motion.connect_leave(move |_| highlight(&w, None));
        view.add_controller(motion);
        let focus = gtk::EventControllerFocus::new();
        let w = Rc::downgrade(b);
        focus.connect_enter(move |_| highlight(&w, Some(i)));
        let w = Rc::downgrade(b);
        focus.connect_leave(move |_| highlight(&w, None));
        view.add_controller(focus);
        let keys = gtk::EventControllerKey::new();
        let w = Rc::downgrade(b);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(b) = w.upgrade() else { return glib::Propagation::Proceed };
            let (x, y) = {
                let n = &b.nodes.borrow()[i];
                (n.x.get(), n.y.get())
            };
            let (dx, dy) = match key {
                gdk::Key::Left => (-16.0, 0.0),
                gdk::Key::Right => (16.0, 0.0),
                gdk::Key::Up => (0.0, -16.0),
                gdk::Key::Down => (0.0, 16.0),
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::space => {
                    open_evidence(&b, i);
                    return glib::Propagation::Stop;
                }
                _ => return glib::Propagation::Proceed,
            };
            move_to(&b, i, x + dx, y + dy);
            save_layout(&b, false);
            glib::Propagation::Stop
        });
        view.add_controller(keys);
    }

    // Ctrl+wheel and pinch zoom.
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    scroll.set_propagation_phase(gtk::PropagationPhase::Capture);
    let w = Rc::downgrade(b);
    scroll.connect_scroll(move |c, _, dy| {
        let Some(b) = w.upgrade() else { return glib::Propagation::Proceed };
        if !c.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) {
            return glib::Propagation::Proceed;
        }
        set_zoom(&b, b.zoom.get() - dy.signum() * 0.1);
        glib::Propagation::Stop
    });
    b.sw.add_controller(scroll);
    let pinch = gtk::GestureZoom::new();
    let z0 = Rc::new(Cell::new(1.0));
    let (w, z) = (Rc::downgrade(b), z0.clone());
    pinch.connect_begin(move |_, _| {
        if let Some(b) = w.upgrade() {
            z.set(b.zoom.get());
        }
    });
    let w = Rc::downgrade(b);
    pinch.connect_scale_changed(move |_, s| {
        if let Some(b) = w.upgrade() {
            set_zoom(&b, z0.get() * s);
        }
    });
    b.sw.add_controller(pinch);
}

fn highlight(w: &Weak<Board>, i: Option<usize>) {
    if let Some(b) = w.upgrade() {
        b.hot.set(i);
        b.yarn_da.queue_draw();
    }
}

// ---- strings and pins (9.6) -------------------------------------------------------------

fn pin_centre(n: &Node) -> (f64, f64) {
    (n.x.get() + n.width / 2.0, n.y.get() + 9.0)
}

fn set_rgba(cr: &cairo::Context, c: &str, alpha: f64) {
    let (r, g, b, _) = rgba8(c);
    cr.set_source_rgba(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, alpha);
}

fn curve(cr: &cairo::Context, a: (f64, f64), b: (f64, f64), off: (f64, f64)) {
    let d = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let sag = (0.1 * d).clamp(10.0, 46.0);
    let q = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0 + sag);
    let (a, b, q) = ((a.0 + off.0, a.1 + off.1), (b.0 + off.0, b.1 + off.1), (q.0 + off.0, q.1 + off.1));
    let c1 = (a.0 + 2.0 / 3.0 * (q.0 - a.0), a.1 + 2.0 / 3.0 * (q.1 - a.1));
    let c2 = (b.0 + 2.0 / 3.0 * (q.0 - b.0), b.1 + 2.0 / 3.0 * (q.1 - b.1));
    cr.move_to(a.0, a.1);
    cr.curve_to(c1.0, c1.1, c2.0, c2.1, b.0, b.1);
}

fn draw_strings(b: &Board, cr: &cairo::Context) {
    let nodes = b.nodes.borrow();
    let hot = b.hot.get();
    cr.set_line_cap(cairo::LineCap::Round);
    for s in b.strings.borrow().iter() {
        let (Some(na), Some(nb)) = (nodes.get(s.a), nodes.get(s.b)) else { continue };
        let (pa, pb) = (pin_centre(na), pin_centre(nb));
        let touching = hot.map(|h| h == s.a || h == s.b);
        let dim = if touching == Some(false) { 0.16 } else { 1.0 };
        let is_hot = touching == Some(true);
        if let Some(l) = &s.lead {
            // A connection: its layer's colour and its confidence's weight, dashed (4 on, 3 off,
            // in stroke widths) until an editor accepts it; hot = opaque and 1 wider.
            let shadow = l.width + 1.0;
            set_rgba(cr, "#000000", 120.0 / 255.0 * dim);
            cr.set_line_width(shadow);
            let dash = [4.0 * shadow, 3.0 * shadow];
            cr.set_dash(if l.accepted { &[] } else { &dash }, 0.0);
            curve(cr, pa, pb, (2.0, 5.0));
            let _ = cr.stroke();
            let main = l.width + if is_hot { 1.0 } else { 0.0 };
            set_rgba(cr, &l.color, if is_hot { 1.0 } else { 230.0 / 255.0 * dim });
            cr.set_line_width(main);
            let dash = [4.0 * main, 3.0 * main];
            cr.set_dash(if l.accepted { &[] } else { &dash }, 0.0);
            curve(cr, pa, pb, (0.0, 0.0));
            let _ = cr.stroke();
            continue;
        }
        // Shadow.
        set_rgba(cr, "#000000", 120.0 / 255.0 * dim);
        cr.set_line_width(4.2);
        cr.set_dash(&[], 0.0);
        curve(cr, pa, pb, (2.0, 5.0));
        let _ = cr.stroke();
        // Main.
        if is_hot {
            set_rgba(cr, "#FF4A3D", 1.0);
        } else {
            set_rgba(cr, "#C8302A", 215.0 / 255.0 * dim);
        }
        cr.set_line_width(2.6);
        curve(cr, pa, pb, (0.0, 0.0));
        let _ = cr.stroke();
        // Fiber.
        set_rgba(cr, "#EE857C", 150.0 / 255.0 * dim);
        cr.set_line_width(1.1);
        curve(cr, pa, pb, (-0.4, -0.9));
        let _ = cr.stroke();
    }
}

fn draw_pins(b: &Board, cr: &cairo::Context) {
    for n in b.nodes.borrow().iter() {
        let (cx, cy) = pin_centre(n);
        let (left, top) = (cx - 9.0, cy - 9.0);
        let (gx, gy) = (left + 0.36 * 18.0, top + 0.30 * 18.0);
        let g = cairo::RadialGradient::new(gx, gy, 0.0, gx, gy, 0.75 * 18.0);
        let (r, gg, bb, _) = rgba8(n.pin);
        g.add_color_stop_rgb(0.0, 1.0, 1.0, 1.0);
        g.add_color_stop_rgb(0.38, r as f64 / 255.0, gg as f64 / 255.0, bb as f64 / 255.0);
        let d = |v: u8| (v as u32 * 2 / 5) as f64 / 255.0;
        g.add_color_stop_rgb(1.0, d(r), d(gg), d(bb));
        let _ = cr.set_source(&g);
        cr.arc(cx, cy, 9.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    }
}
