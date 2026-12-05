//! A container widget with the WinUI layouts the pages need and GTK lacks: a wrapping row
//! (Flow), MainSide that stacks when narrow, a max-width clamp, equal columns that reflow,
//! weighted (star) columns, and a width watcher.

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub enum Kind {
    /// Wrapping row, children at natural size, `gap` apart both ways, centred in their line.
    Wrap { gap: i32 },
    /// [main, side]. Side column `side` wide, 20 apart; one column when narrower than side + 440.
    MainSide { side: i32, side_first: bool },
    /// One child, at most `max` wide (at least `min`), centred or left-aligned.
    Clamp { min: i32, max: i32, center: bool },
    /// Equal columns; `cols(width, count)` decides how many. Rows are as tall as the tallest child
    /// and children are stretched to that height when `stretch`.
    Columns { cols: Box<dyn Fn(i32, usize) -> usize>, hgap: i32, vgap: i32, stretch: bool },
    /// One row of weighted columns.
    Stars { weights: Vec<f64>, gap: i32 },
    /// One child, passes through; calls `on_width` after the width changes.
    Watch { on_width: Rc<dyn Fn(i32)> },
    /// One child of a fixed logical size, drawn scaled by `zoom` (the board canvas).
    Zoom { zoom: Rc<Cell<f64>>, size: Rc<Cell<(f64, f64)>> },
}

impl Default for Kind {
    fn default() -> Self {
        Kind::Wrap { gap: 0 }
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Pane {
        pub kind: RefCell<Kind>,
        pub last_width: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Pane {
        const NAME: &'static str = "RsnPane";
        type Type = super::Pane;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Pane {
        fn dispose(&self) {
            while let Some(c) = self.obj().first_child() {
                c.unparent();
            }
        }
    }

    impl WidgetImpl for Pane {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            if matches!(&*self.kind.borrow(), Kind::Zoom { .. }) {
                gtk::SizeRequestMode::ConstantSize
            } else {
                gtk::SizeRequestMode::HeightForWidth
            }
        }

        fn measure(&self, o: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let obj = self.obj();
            let kids = children(&*obj);
            let kind = self.kind.borrow();
            let (min, nat) = match &*kind {
                Kind::Wrap { gap } => {
                    if o == gtk::Orientation::Horizontal {
                        let mut min = 0;
                        let mut nat = 0;
                        for (i, c) in kids.iter().enumerate() {
                            let (m, n, _, _) = c.measure(o, -1);
                            min = min.max(m);
                            nat += n + if i > 0 { *gap } else { 0 };
                        }
                        (min, nat)
                    } else {
                        let w = if for_size < 0 { i32::MAX / 4 } else { for_size };
                        let h = wrap_lines(&kids, w, *gap).iter().map(|l| l.height).sum::<i32>();
                        let lines = wrap_lines(&kids, w, *gap).len() as i32;
                        let h = h + (lines - 1).max(0) * gap;
                        (h, h)
                    }
                }
                Kind::MainSide { side, .. } => {
                    let (main, sidew) = (kids.first(), kids.get(1));
                    if o == gtk::Orientation::Horizontal {
                        let mm = main.map(|c| c.measure(o, -1)).unwrap_or_default();
                        let sm = sidew.map(|c| c.measure(o, -1)).unwrap_or_default();
                        (mm.0.max(sm.0), mm.1 + side + 20)
                    } else {
                        let w = if for_size < 0 { i32::MAX / 4 } else { for_size };
                        let compact = w < side + 440;
                        let mh = |c: &gtk::Widget, w: i32| if c.should_layout() { c.measure(o, w.max(c.measure(gtk::Orientation::Horizontal, -1).0)).1 } else { 0 };
                        let h = if compact {
                            let a = main.map(|c| mh(c, w)).unwrap_or(0);
                            let b = sidew.map(|c| mh(c, w)).unwrap_or(0);
                            a + b + if a > 0 && b > 0 { 18 } else { 0 }
                        } else {
                            let a = main.map(|c| mh(c, (w - side - 20).max(0))).unwrap_or(0);
                            let b = sidew.map(|c| mh(c, *side)).unwrap_or(0);
                            a.max(b)
                        };
                        (h, h)
                    }
                }
                Kind::Clamp { min: lo, max, .. } => {
                    let Some(c) = kids.first() else { return (0, 0, -1, -1) };
                    if o == gtk::Orientation::Horizontal {
                        let (m, n, _, _) = c.measure(o, -1);
                        (m.max(0).min(*max).max(m), n.clamp(*lo, *max).max(m))
                    } else {
                        let w = if for_size < 0 { -1 } else { for_size.min(*max) };
                        let (m, n, _, _) = c.measure(o, w);
                        (m, n)
                    }
                }
                Kind::Columns { cols, hgap, vgap, .. } => {
                    if kids.is_empty() {
                        return (0, 0, -1, -1);
                    }
                    if o == gtk::Orientation::Horizontal {
                        let mut min = 0;
                        let mut nat = 0;
                        for c in &kids {
                            let (m, n, _, _) = c.measure(o, -1);
                            min = min.max(m);
                            nat = nat.max(n);
                        }
                        let n = cols(i32::MAX / 4, kids.len()).max(1) as i32;
                        (min, nat * n + hgap * (n - 1))
                    } else {
                        let w = if for_size < 0 { 1200 } else { for_size };
                        let (_, rows) = column_rows(&kids, w, cols(w, kids.len()).max(1), *hgap);
                        let h: i32 = rows.iter().sum::<i32>() + (rows.len() as i32 - 1).max(0) * vgap;
                        (h, h)
                    }
                }
                Kind::Stars { weights, gap } => {
                    if o == gtk::Orientation::Horizontal {
                        let mut min = 0;
                        let mut nat = 0;
                        for c in &kids {
                            let (m, n, _, _) = c.measure(o, -1);
                            min += m;
                            nat += n;
                        }
                        let g = gap * (kids.len() as i32 - 1).max(0);
                        (min + g, nat + g)
                    } else {
                        let w = if for_size < 0 { 800 } else { for_size };
                        let widths = star_widths(weights, kids.len(), w, *gap);
                        let h = kids.iter().zip(widths).map(|(c, cw)| c.measure(o, cw).1).max().unwrap_or(0);
                        (h, h)
                    }
                }
                Kind::Watch { .. } => {
                    let Some(c) = kids.first() else { return (0, 0, -1, -1) };
                    let (m, n, _, _) = c.measure(o, for_size);
                    (m, n)
                }
                Kind::Zoom { zoom, size } => {
                    let (w, h) = size.get();
                    let v = if o == gtk::Orientation::Horizontal { w } else { h } * zoom.get();
                    (v.ceil() as i32, v.ceil() as i32)
                }
            };
            (min, nat.max(min), -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let obj = self.obj();
            let kids = children(&*obj);
            let changed = self.last_width.replace(width) != width;
            let kind = self.kind.borrow();
            match &*kind {
                Kind::Wrap { gap } => {
                    let mut y = 0;
                    for line in wrap_lines(&kids, width, *gap) {
                        let mut x = 0;
                        for (c, w, h) in &line.items {
                            let cy = y + (line.height - h) / 2;
                            c.size_allocate(&gtk::Allocation::new(x, cy, *w, *h), -1);
                            x += w + gap;
                        }
                        y += line.height + gap;
                    }
                }
                Kind::MainSide { side, side_first } => {
                    let (main, sidew) = (kids.first(), kids.get(1));
                    let compact = width < side + 440;
                    let nat_h = |c: &gtk::Widget, w: i32| c.measure(gtk::Orientation::Vertical, w).1;
                    if compact {
                        let order: Vec<&gtk::Widget> = if *side_first {
                            sidew.into_iter().chain(main).collect()
                        } else {
                            main.into_iter().chain(sidew).collect()
                        };
                        let mut y = 0;
                        for c in order {
                            if !c.should_layout() {
                                continue;
                            }
                            let w = width.max(c.measure(gtk::Orientation::Horizontal, -1).0);
                            let h = nat_h(c, w);
                            c.size_allocate(&gtk::Allocation::new(0, y, w, h), -1);
                            y += h + 18;
                        }
                    } else {
                        let mw = (width - side - 20).max(0);
                        if let Some(c) = main {
                            if c.should_layout() {
                                let w = mw.max(c.measure(gtk::Orientation::Horizontal, -1).0);
                                c.size_allocate(&gtk::Allocation::new(0, 0, w, nat_h(c, w).max(0)), -1);
                            }
                        }
                        if let Some(c) = sidew {
                            if c.should_layout() {
                                let w = (*side).max(c.measure(gtk::Orientation::Horizontal, -1).0);
                                c.size_allocate(&gtk::Allocation::new(mw + 20, 0, w, nat_h(c, w)), -1);
                            }
                        }
                    }
                }
                Kind::Clamp { max, center, .. } => {
                    if let Some(c) = kids.first() {
                        let min_w = c.measure(gtk::Orientation::Horizontal, -1).0;
                        let w = width.min(*max).max(min_w);
                        let x = if *center { ((width - w) / 2).max(0) } else { 0 };
                        c.size_allocate(&gtk::Allocation::new(x, 0, w, height), -1);
                    }
                }
                Kind::Columns { cols, hgap, vgap, stretch } => {
                    let n = cols(width, kids.len()).max(1);
                    let (cw, rows) = column_rows(&kids, width, n, *hgap);
                    let mut y = 0;
                    for (r, rh) in rows.iter().enumerate() {
                        for (i, c) in kids.iter().skip(r * n).take(n).enumerate() {
                            let x = i as i32 * (cw + hgap);
                            let h = if *stretch { *rh } else { c.measure(gtk::Orientation::Vertical, cw).1 };
                            c.size_allocate(&gtk::Allocation::new(x, y, cw, h), -1);
                        }
                        y += rh + vgap;
                    }
                }
                Kind::Stars { weights, gap } => {
                    let widths = star_widths(weights, kids.len(), width, *gap);
                    let mut x = 0;
                    for (c, w) in kids.iter().zip(widths) {
                        c.size_allocate(&gtk::Allocation::new(x, 0, w, height), -1);
                        x += w + gap;
                    }
                }
                Kind::Zoom { zoom, size } => {
                    if let Some(c) = kids.first() {
                        let (w, h) = size.get();
                        let z = zoom.get() as f32;
                        let t = gtk::gsk::Transform::new().scale(z, z);
                        c.allocate(w as i32, h as i32, -1, Some(t));
                    }
                }
                Kind::Watch { on_width } => {
                    if let Some(c) = kids.first() {
                        c.size_allocate(&gtk::Allocation::new(0, 0, width, height), -1);
                    }
                    if changed {
                        let f = on_width.clone();
                        glib::idle_add_local_once(move || f(width));
                    }
                }
            }
        }
    }
}

glib::wrapper! {
    pub struct Pane(ObjectSubclass<imp::Pane>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Pane {
    pub fn new(kind: Kind) -> Self {
        let p: Pane = glib::Object::new();
        *p.imp().kind.borrow_mut() = kind;
        p
    }

    pub fn add(&self, w: &impl IsA<gtk::Widget>) {
        w.set_parent(self);
    }

    pub fn with(self, ws: &[gtk::Widget]) -> Self {
        for w in ws {
            self.add(w);
        }
        self
    }

    pub fn clear(&self) {
        while let Some(c) = self.first_child() {
            c.unparent();
        }
    }
}

fn children(w: &impl IsA<gtk::Widget>) -> Vec<gtk::Widget> {
    let mut v = Vec::new();
    let mut c = w.first_child();
    while let Some(x) = c {
        c = x.next_sibling();
        if x.should_layout() {
            v.push(x);
        }
    }
    v
}

struct Line {
    items: Vec<(gtk::Widget, i32, i32)>,
    height: i32,
}

fn wrap_lines(kids: &[gtk::Widget], width: i32, gap: i32) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut cur = Line { items: Vec::new(), height: 0 };
    let mut x = 0;
    for c in kids {
        let (min_w, nat_w, _, _) = c.measure(gtk::Orientation::Horizontal, -1);
        let w = nat_w.min(width).max(min_w);
        let h = c.measure(gtk::Orientation::Vertical, w).1;
        if !cur.items.is_empty() && x + gap + w > width {
            lines.push(std::mem::replace(&mut cur, Line { items: Vec::new(), height: 0 }));
            x = 0;
        }
        if !cur.items.is_empty() {
            x += gap;
        }
        x += w;
        cur.height = cur.height.max(h);
        cur.items.push((c.clone(), w, h));
    }
    if !cur.items.is_empty() {
        lines.push(cur);
    }
    lines
}

fn column_rows(kids: &[gtk::Widget], width: i32, n: usize, hgap: i32) -> (i32, Vec<i32>) {
    let n = n.max(1);
    let cw = ((width - hgap * (n as i32 - 1)) / n as i32).max(1);
    let mut rows = Vec::new();
    for chunk in kids.chunks(n) {
        rows.push(chunk.iter().map(|c| c.measure(gtk::Orientation::Vertical, cw.max(c.measure(gtk::Orientation::Horizontal, -1).0)).1).max().unwrap_or(0));
    }
    (cw, rows)
}

fn star_widths(weights: &[f64], n: usize, width: i32, gap: i32) -> Vec<i32> {
    let total: f64 = weights.iter().take(n).sum::<f64>().max(1e-9);
    let free = (width - gap * (n as i32 - 1).max(0)).max(0) as f64;
    let mut out: Vec<i32> = weights.iter().take(n).map(|w| (free * w / total).floor() as i32).collect();
    while out.len() < n {
        out.push(0);
    }
    out
}

// ---- constructors ----------------------------------------------------------------------

pub fn flow(gap: i32, kids: &[gtk::Widget]) -> Pane {
    Pane::new(Kind::Wrap { gap }).with(kids)
}

pub fn main_side(main: &impl IsA<gtk::Widget>, side: &impl IsA<gtk::Widget>, side_width: i32, side_first: bool) -> Pane {
    let p = Pane::new(Kind::MainSide { side: side_width, side_first });
    main.set_valign(gtk::Align::Start);
    side.set_valign(gtk::Align::Start);
    p.add(main);
    p.add(side);
    p
}

pub fn clamp(child: &impl IsA<gtk::Widget>, max: i32, center: bool) -> Pane {
    let p = Pane::new(Kind::Clamp { min: 0, max, center });
    p.add(child);
    p
}

pub fn clamp_min(child: &impl IsA<gtk::Widget>, min: i32, max: i32) -> Pane {
    let p = Pane::new(Kind::Clamp { min, max, center: false });
    p.add(child);
    p
}

pub fn columns(cols: impl Fn(i32, usize) -> usize + 'static, hgap: i32, vgap: i32, stretch: bool, kids: &[gtk::Widget]) -> Pane {
    Pane::new(Kind::Columns { cols: Box::new(cols), hgap, vgap, stretch }).with(kids)
}

pub fn stars(weights: &[f64], gap: i32, kids: &[gtk::Widget]) -> Pane {
    Pane::new(Kind::Stars { weights: weights.to_vec(), gap }).with(kids)
}

pub fn watch(child: &impl IsA<gtk::Widget>, on_width: impl Fn(i32) + 'static) -> Pane {
    let p = Pane::new(Kind::Watch { on_width: Rc::new(on_width) });
    p.add(child);
    p
}

pub fn zoom(child: &impl IsA<gtk::Widget>, zoom: Rc<Cell<f64>>, size: Rc<Cell<(f64, f64)>>) -> Pane {
    let p = Pane::new(Kind::Zoom { zoom, size });
    p.add(child);
    p
}
