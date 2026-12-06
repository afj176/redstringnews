//! The app's own dark newsroom look: GTK CSS generated from `shared/design/tokens.json`, and the
//! building blocks every page uses (Theme.cs in the Windows app).

use crate::fmt;
use crate::pane;
use crate::shared::{font_family, tok, tok_f, tok_str};
use gtk::prelude::*;
use gtk::{gdk, glib, pango};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

// ---- colours ---------------------------------------------------------------------------

/// A colour token name (`ink`, `muted`, …) or a hex string → `#RRGGBB[AA]`.
pub fn hex(c: &str) -> String {
    if c.starts_with('#') {
        return c.to_string();
    }
    let v = tok_str(&format!("/color/palette/{c}/hex"), "");
    if !v.is_empty() {
        return v;
    }
    match c {
        "selectedBg" | "selectedHoverBg" | "selectedBorder" | "tileHoverBorder" => tok_str(&format!("/color/selection/{c}/hex"), "#000000"),
        _ => "#FF00FF".into(),
    }
}

/// `#RRGGBB[AA]` → (r, g, b, a) bytes.
pub fn rgba8(c: &str) -> (u8, u8, u8, u8) {
    let h = hex(c);
    let h = h.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    let a = if h.len() >= 8 { p(6) } else { 255 };
    (p(0), p(2), p(4), a)
}

/// CSS `rgba()` text for a colour, optionally multiplied by an opacity.
pub fn css(c: &str) -> String {
    css_a(c, 1.0)
}

pub fn css_a(c: &str, opacity: f64) -> String {
    let (r, g, b, a) = rgba8(c);
    format!("rgba({r},{g},{b},{:.4})", a as f64 / 255.0 * opacity)
}

pub fn gdk_rgba(c: &str) -> gdk::RGBA {
    let (r, g, b, a) = rgba8(c);
    gdk::RGBA::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0)
}

fn tc(pointer: &str, fallback: &str) -> String {
    css(&tok_str(pointer, fallback))
}

// ---- fonts -----------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum Fam {
    Ui,
    Mono,
    Head,
    Display,
    Serif,
    Typewriter,
    Hand,
}

thread_local! {
    static FAMILIES: RefCell<HashMap<u8, String>> = RefCell::new(HashMap::new());
}

pub fn family(f: Fam) -> String {
    FAMILIES.with(|m| {
        m.borrow_mut()
            .entry(f as u8)
            .or_insert_with(|| {
                let list = match f {
                    // Bundled stand-ins first (linux/assets/fonts): Inter for Segoe UI Variable,
                    // Gelasio for Georgia, Liberation Mono for Courier New.
                    Fam::Ui => bundled_first("Inter", font_family("ui")),
                    Fam::Mono => font_family("mono"),
                    Fam::Head => {
                        let mut v = font_family("condensed");
                        v.retain(|x| x != "Barlow Condensed");
                        v
                    }
                    Fam::Display => {
                        let mut v = font_family("condensed");
                        // Display uses the Condensed cut first, then the Semi Condensed one.
                        v.retain(|x| x != "Barlow Condensed");
                        v.insert(0, "Barlow Condensed".into());
                        v
                    }
                    Fam::Serif => bundled_first("Gelasio", font_family("serif")),
                    Fam::Typewriter => bundled_first("Liberation Mono", font_family("typewriter")),
                    Fam::Hand => font_family("hand"),
                };
                if list.is_empty() { "sans-serif".into() } else { list.join(",") }
            })
            .clone()
    })
}

fn bundled_first(name: &str, mut v: Vec<String>) -> Vec<String> {
    v.retain(|x| x != name);
    v.insert(0, name.to_string());
    v
}

fn css_family(f: Fam) -> String {
    family(f).split(',').map(|s| format!("\"{}\"", s.trim())).collect::<Vec<_>>().join(", ")
}

pub struct Font {
    pub fam: Fam,
    pub size: f64,
    pub weight: i32,
    pub italic: bool,
    pub spacing_em: f64,
    pub line_px: f64,
}

impl Font {
    pub fn new(fam: Fam, size: f64) -> Self {
        Font { fam, size, weight: 400, italic: false, spacing_em: 0.0, line_px: 0.0 }
    }
}

/// Inter draws larger than Segoe UI Variable at the same size: DirectWrite sets Segoe's optical
/// size to the point size (0.75 × the DIP size), and small optical sizes are wider. Interface text
/// is drawn at this fraction of the WinUI size, so lines set the same width as on Windows (ratios
/// of set widths measured over interface strings, Segoe at opsz = 0.75 × size, Inter at opsz 14).
pub fn ui_scale(size: f64) -> f64 {
    const T: [(f64, f64); 6] = [(10.0, 0.960), (11.0, 0.946), (12.0, 0.933), (13.0, 0.926), (14.0, 0.918), (15.0, 0.911)];
    if size <= T[0].0 {
        return T[0].1;
    }
    for w in T.windows(2) {
        let ((s0, r0), (s1, r1)) = (w[0], w[1]);
        if size <= s1 {
            return r0 + (r1 - r0) * (size - s0) / (s1 - s0);
        }
    }
    T[T.len() - 1].1
}

/// The line height DirectWrite gives each family on Windows (win ascent + descent, or typo
/// metrics where the font asks for them), in em of the WinUI size: Segoe UI Variable 1.33,
/// Bahnschrift 1.2, Georgia 1.136, Courier New 1.133, Cascadia Mono 1.162, Ink Free 1.238.
pub fn windows_line(fam: Fam) -> f64 {
    match fam {
        Fam::Ui => 1.33,
        Fam::Head | Fam::Display => 1.2,
        Fam::Serif => 1.136,
        Fam::Typewriter => 1.133,
        Fam::Mono => 1.162,
        Fam::Hand => 1.238,
    }
}

/// Barlow is a little wider than Bahnschrift (Condensed Bold by 0.035 em a letter, SemiCondensed
/// SemiBold by 0.008 em): tighten the tracking by the difference.
fn tracking_fix(fam: Fam) -> f64 {
    match fam {
        Fam::Display => -0.035,
        Fam::Head => -0.008,
        _ => 0.0,
    }
}

/// Applies font, size, colour, spacing and line height as Pango attributes.
pub fn style(l: &gtk::Label, f: &Font, color: Option<&str>) {
    let attrs = pango::AttrList::new();
    let mut d = pango::FontDescription::new();
    d.set_family(&family(f.fam));
    let drawn = if f.fam == Fam::Ui { f.size * ui_scale(f.size) } else { f.size };
    d.set_absolute_size(drawn * pango::SCALE as f64);
    d.set_weight(match f.weight {
        w if w >= 700 => pango::Weight::Bold,
        w if w >= 600 => pango::Weight::Semibold,
        _ => pango::Weight::Normal,
    });
    if f.italic {
        d.set_style(pango::Style::Italic);
    }
    match f.fam {
        Fam::Head => d.set_stretch(pango::Stretch::SemiCondensed),
        Fam::Display => d.set_stretch(pango::Stretch::Condensed),
        _ => {}
    }
    attrs.insert(pango::AttrFontDesc::new(&d));
    let spacing = f.spacing_em + tracking_fix(f.fam);
    if spacing != 0.0 {
        attrs.insert(pango::AttrInt::new_letter_spacing((spacing * f.size * pango::SCALE as f64) as i32));
    }
    let line = if f.line_px > 0.0 { f.line_px } else { f.size * windows_line(f.fam) };
    attrs.insert(pango::AttrInt::new_line_height_absolute((line * pango::SCALE as f64).round() as i32));
    if let Some(c) = color {
        let (r, g, b, a) = rgba8(c);
        attrs.insert(pango::AttrColor::new_foreground(r as u16 * 257, g as u16 * 257, b as u16 * 257));
        if a < 255 {
            attrs.insert(pango::AttrInt::new_foreground_alpha(a as u16 * 257));
        }
    }
    l.set_attributes(Some(&attrs));
}

fn base_label(s: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(s));
    l.set_wrap(true);
    l.set_wrap_mode(pango::WrapMode::WordChar);
    l.set_xalign(0.0);
    l.set_halign(gtk::Align::Fill);
    l.set_natural_wrap_mode(gtk::NaturalWrapMode::None);
    l
}

/// Text(s, size = 14, colour = ink): wraps.
pub fn text(s: &str, size: f64, color: &str) -> gtk::Label {
    let l = base_label(s);
    style(&l, &Font::new(Fam::Ui, size), Some(color));
    l
}

/// Text in an explicit font.
pub fn text_in(s: &str, fam: Fam, size: f64, color: &str, weight: i32) -> gtk::Label {
    let l = base_label(s);
    let mut f = Font::new(fam, size);
    f.weight = weight;
    style(&l, &f, Some(color));
    l
}

/// Label(s, colour = muted, size = 11): mono, upper-case, letter-spacing 0.07em.
pub fn label(s: &str, color: &str, size: f64) -> gtk::Label {
    let l = base_label(&fmt::upper(s));
    let mut f = Font::new(Fam::Mono, size);
    f.spacing_em = 0.07;
    style(&l, &f, Some(color));
    l
}

/// Head(s, size = 20): condensed semibold.
pub fn head(s: &str, size: f64, color: &str) -> gtk::Label {
    let l = base_label(s);
    let mut f = Font::new(Fam::Head, size);
    f.weight = 600;
    style(&l, &f, Some(color));
    l
}

/// Display(s, size): condensed bold, upper-case, line height size × 1.08.
pub fn display(s: &str, size: f64, color: &str) -> gtk::Label {
    let l = base_label(&fmt::upper(s));
    let mut f = Font::new(Fam::Display, size);
    f.weight = 700;
    f.line_px = size * 1.08;
    style(&l, &f, Some(color));
    // WinUI draws Display with TextLineBounds.Tight: the box starts at the cap height of the
    // first line and keeps the full line height below it (measured on Windows: a one-line Display
    // is 1.08 em tall from its cap top). Barlow's ascent is 1.0 em and cap height 0.70 em; with a
    // 1.08 em line Pango puts the first cap top 0.24 em down, so move the text up by that much.
    let trim = (size * 0.24).round();
    add_dyn(&l, &format!("& {{ margin-top: -{trim}px; margin-bottom: {trim}px; }}"));
    l
}

pub trait LabelX {
    fn lines(self, lines: i32) -> Self;
    fn sel(self) -> Self;
    fn centered(self) -> Self;
    fn nowrap(self) -> Self;
}

impl LabelX for gtk::Label {
    fn lines(self, lines: i32) -> Self {
        self.set_lines(lines);
        self.set_ellipsize(pango::EllipsizeMode::End);
        if lines == 1 {
            self.set_wrap(false);
            self.set_single_line_mode(true);
        }
        self
    }
    fn sel(self) -> Self {
        self.set_selectable(true);
        self.set_can_focus(false);
        self
    }
    fn centered(self) -> Self {
        self.set_xalign(0.5);
        self.set_justify(gtk::Justification::Center);
        self
    }
    fn nowrap(self) -> Self {
        self.set_wrap(false);
        self
    }
}

// ---- dynamic CSS classes ---------------------------------------------------------------

thread_local! {
    static DYN: RefCell<(String, HashMap<String, String>, Option<gtk::CssProvider>)> = RefCell::new((String::new(), HashMap::new(), None));
}

/// Registers a rule set (with `&` standing for the selector) and returns its class name.
pub fn dyn_class(rules: &str) -> String {
    DYN.with(|d| {
        let mut d = d.borrow_mut();
        if let Some(c) = d.1.get(rules) {
            return c.clone();
        }
        let name = format!("d{:x}", fmt::fnv1a(rules));
        let block = rules.replace('&', &format!(".{name}"));
        d.0.push_str(&block);
        d.0.push('\n');
        d.1.insert(rules.to_string(), name.clone());
        if d.2.is_none() {
            let p = gtk::CssProvider::new();
            if let Some(display) = gdk::Display::default() {
                gtk::style_context_add_provider_for_display(&display, &p, gtk::STYLE_PROVIDER_PRIORITY_USER + 1);
            }
            d.2 = Some(p);
        }
        let all = d.0.clone();
        d.2.as_ref().unwrap().load_from_string(&all);
        name
    })
}

pub fn add_dyn(w: &impl IsA<gtk::Widget>, rules: &str) {
    w.add_css_class(&dyn_class(rules));
}

// ---- the stylesheet --------------------------------------------------------------------

/// GTK CSS for the whole app, generated from tokens.json.
pub fn stylesheet() -> String {
    let p = |name: &str| css(&hex(name));
    let b = "/components/button";
    let mut s = String::new();
    let ui = css_family(Fam::Ui);
    let mono = css_family(Fam::Mono);
    s += &format!(
        "window, .rsn-root {{ background-color: {bg}; color: {ink}; font-family: {ui}; font-size: 14px; }}
window.csd {{ box-shadow: 0 2px 12px rgba(0,0,0,0.6), 0 0 0 1px rgba(0,0,0,0.5); }}
label {{ color: inherit; }}
* {{ -gtk-secondary-caret-color: {ink}; }}
selection {{ background-color: {sel}; color: #FFFFFF; }}
*:focus-visible {{ outline: 2px solid {fo}; outline-offset: 1px; }}
.titlebar-strip {{ background-color: {chrome}; border-bottom: 1px solid {edge}; min-height: 43px; }}
.caption {{ background: {cbb}; color: {cbf}; border: none; border-radius: 0; min-height: 43px; min-width: 46px; padding: 0; box-shadow: none; margin: 0; outline: none; transition: background-color 83ms linear; }}
.caption:hover {{ background: {cbh}; color: {cbhf}; }}
.caption:active {{ background: #221D16; color: rgba(255,255,255,0.773); }}
.caption.close:hover {{ background: #C42B1C; color: #FFFFFF; }}
.caption.close:active {{ background: rgba(196,43,28,0.9); color: rgba(255,255,255,0.7); }}
window:backdrop .caption {{ color: {cbi}; }}
window:backdrop .caption:hover {{ color: {cbhf}; }}
.rail {{ background-color: {chrome}; border-right: 1px solid {edge}; }}
.statusbar {{ background-color: {chrome}; border-top: 1px solid {edge}; min-height: 33px; }}
.workspace, .page {{ background-color: {bg}; }}
.lock-layer {{ background-color: {bg}; }}
.card {{ background-color: {surface}; border: 1px solid {edge}; border-radius: 6px; }}
.section-title {{ border-bottom: 1px solid {edge}; padding-bottom: 8px; }}
.dot {{ border-radius: 9999px; }}
.spine {{ border-radius: 2px; }}
",
        bg = p("bg"),
        ink = p("ink"),
        chrome = p("chrome"),
        edge = p("edge"),
        surface = p("surface"),
        sel = css_a("#E8594F", 0.55),
        fo = tc("/color/winuiDefaultsUsed/focusRingOuter", "#FFFFFF"),
        cbb = tc("/color/titleBar/captionButtonBackground", "#00000000"),
        cbf = tc("/color/titleBar/captionButtonForeground", "#F0EADB"),
        cbh = tc("/color/titleBar/captionButtonHoverBackground", "#2A241C"),
        cbhf = tc("/color/titleBar/captionButtonHoverForeground", "#FFFFFF"),
        cbi = tc("/color/titleBar/captionButtonInactiveForeground", "#A1967F"),
    );

    // Buttons: normal, primary, accent (dialog default), icon, tiles.
    let state = |kind: &str, st: &str, k: &str, fb: &str| tc(&format!("{b}/{kind}/{st}/{k}"), fb);
    let bp = crate::shared::tok_pad("/components/button/padding", [12.0, 6.0, 12.0, 7.0]);
    s += &format!(
        "button {{ background-image: none; background-color: {nb}; color: {nf}; border: 1px solid {nbo}; border-radius: 4px; padding: {pt}px {pr}px {pb}px {pl}px; min-height: 0; min-width: 0; box-shadow: none; text-shadow: none; -gtk-icon-shadow: none; font-weight: normal; font-size: 14px; }}
button:hover {{ background-color: {hb}; color: {hf}; border-color: {hbo}; }}
button:active, button:checked:active {{ background-color: {pbg}; color: {pf}; border-color: {pbo}; }}
button:disabled {{ background-color: {db}; color: {df}; border-color: {dbo}; }}
button:disabled image, button:disabled label {{ color: {df}; }}
button.primary {{ background-color: {prb}; color: {prf}; border-color: {prbo}; }}
button.primary:hover {{ background-color: {prhb}; color: {prhf}; border-color: {prhbo}; }}
button.primary:active {{ background-color: {prpb}; color: {prpf}; border-color: {prpbo}; }}
button.primary:disabled {{ background-color: {db}; color: {df}; border-color: {dbo}; }}
button.accent {{ background-color: {acb}; color: {acf}; border-color: {acbo}; }}
button.accent:hover {{ background-color: {achb}; color: {achf}; border-color: {achbo}; }}
button.accent:active {{ background-color: {acpb}; color: {acpf}; border-color: {acpbo}; }}
button.accent:disabled {{ background-color: {db}; color: {df}; border-color: {dbo}; }}
button.icon-button {{ padding: 7px 8px 7px 8px; }}
button.cancel {{ padding: 2px 10px 3px 10px; }}
button.small-chip {{ padding: 3px 9px 4px 9px; font-size: 12.5px; }}
button.small-chip-tight {{ padding: 2px 8px 3px 8px; font-size: 12.5px; }}
button.alias {{ padding: 3px 8px 4px 8px; }}
button:focus-visible {{ box-shadow: 0 0 0 1px rgba(0,0,0,0.7); }}
button.toggle:checked {{ background-color: {tgb}; color: {tgf}; border-color: {tgb}; }}
button.toggle:checked:hover {{ background-color: {tgh}; border-color: {tgh}; }}
button.tile {{ padding: 12px 14px 12px 14px; border-radius: 6px; background-color: {tr}; border: 1px solid {tbo}; color: {nf}; }}
button.tile:hover {{ background-color: {th}; border-color: {thbo}; color: {hf}; }}
button.tile:active {{ background-color: {tr}; border-color: {tbo}; }}
button.plain {{ background: transparent; border-color: transparent; padding: 0; }}
button.plain:hover {{ background: transparent; border-color: transparent; }}
",
        nb = state("normal", "rest", "bg", "#2A241C"),
        nf = state("normal", "rest", "fg", "#F0EADB"),
        nbo = state("normal", "rest", "border", "#443A2D"),
        hb = state("normal", "hover", "bg", "#372F25"),
        hf = state("normal", "hover", "fg", "#FFFFFF"),
        hbo = state("normal", "hover", "border", "#5E5140"),
        pbg = state("normal", "pressed", "bg", "#221D16"),
        pf = state("normal", "pressed", "fg", "#FFFFFFC5"),
        pbo = state("normal", "pressed", "border", "#00000000"),
        db = state("normal", "disabled", "bg", "#FFFFFF0B"),
        df = state("normal", "disabled", "fg", "#FFFFFF5D"),
        dbo = state("normal", "disabled", "border", "#FFFFFF12"),
        prb = state("primary", "rest", "bg", "#C8302A"),
        prf = state("primary", "rest", "fg", "#FFFFFF"),
        prbo = state("primary", "rest", "border", "#DA463E"),
        prhb = state("primary", "hover", "bg", "#DA463E"),
        prhf = state("primary", "hover", "fg", "#FFFFFF"),
        prhbo = state("primary", "hover", "border", "#DA463E"),
        prpb = state("primary", "pressed", "bg", "#A82620"),
        prpf = state("primary", "pressed", "fg", "#FFFFFF"),
        prpbo = state("primary", "pressed", "border", "#DA463E"),
        acb = state("accent", "rest", "bg", "#C8302A"),
        acf = state("accent", "rest", "fg", "#FFFFFF"),
        acbo = state("accent", "rest", "border", "#D9453D"),
        achb = state("accent", "hover", "bg", "#D9453D"),
        achf = state("accent", "hover", "fg", "#FFFFFF"),
        achbo = state("accent", "hover", "border", "#E8594F"),
        acpb = state("accent", "pressed", "bg", "#A82620"),
        acpf = state("accent", "pressed", "fg", "#F4D6D3"),
        acpbo = state("accent", "pressed", "border", "#D9453D"),
        tgb = tc("/components/toggleButton/on/bg", "#E8594F"),
        tgf = tc("/components/toggleButton/on/fg", "#000000"),
        tgh = tc("/components/toggleButton/on/hover", "#D9453D"),
        tr = tc("/components/tile/default/rest/bg", "#1C1813"),
        tbo = tc("/components/tile/default/rest/border", "#3A3126"),
        th = tc("/components/tile/default/hover/bg", "#262019"),
        thbo = tc("/components/tile/default/hover/border", "#5E5140"),
        pl = bp[0],
        pt = bp[1],
        pr = bp[2],
        pb = bp[3],
    );

    // Text boxes, combo boxes, toggles, check boxes, radios, sliders, progress, spinner.
    let tb = "/components/textBox";
    s += &format!(
        "entry, .textarea {{ min-height: 19px; padding: 5px 6px 6px 10px; border-radius: 4px; border: 1px solid {eb}; background-color: {ebg}; color: {efg}; box-shadow: none; caret-color: {efg}; font-size: 14px; outline: none; }}
.textarea {{ padding: 0; min-height: 30px; }}
entry {{ padding-top: 3px; padding-bottom: 4px; min-height: 24px; }}
entry > text, entry > image {{ min-height: 0; padding: 0; margin: 0; }}
.textarea textview, .textarea textview > text {{ background-color: transparent; color: {efg}; caret-color: {efg}; }}
.textarea textview {{ padding: 5px 6px 6px 10px; }}
entry:hover, .textarea:hover {{ background-color: {ehv}; }}
entry:focus-within, .textarea:focus-within {{ background-color: {efc}; box-shadow: inset 0 -2px {acc}; outline: none; }}
entry:disabled {{ background-color: {edb}; color: {edf}; }}
entry > text > placeholder, .placeholder {{ color: {eph}; }}
entry image {{ color: {ink}; -gtk-icon-size: 12px; min-width: 12px; padding: 0 6px; }}
entry image:hover {{ color: #FFFFFF; }}
.field-header {{ font-size: 14px; color: {hdr}; }}
dropdown > button, button.combo {{ background-color: {cb}; border: 1px solid {cbo}; color: {cf}; border-radius: 4px; min-height: 30px; padding: 0 8px 0 11px; }}
dropdown > button:hover, button.combo:hover {{ background-color: {chv}; border-color: {cbo}; }}
dropdown > button:disabled {{ background-color: {edb}; color: {edf}; border-color: {dbo}; }}
dropdown > button > box {{ border-spacing: 8px; }}
dropdown arrow, dropdown > button image {{ -gtk-icon-size: 12px; color: {cf}; }}
dropdown arrow {{ -gtk-icon-source: -gtk-icontheme('rsn-chevron-down-symbolic'); -gtk-icon-size: 9px; min-width: 9px; min-height: 9px; margin: 0 3px; }}
popover > contents {{ background-color: {mb}; color: {ink}; border-radius: 8px; border: 1px solid {cbo}; padding: 4px; box-shadow: 0 8px 16px rgba(0,0,0,0.28); }}
popover > arrow {{ background: none; border: none; }}
popover listview, popover list {{ background: transparent; color: {ink}; }}
popover listview > row, popover list > row {{ padding: 8px 11px 9px 11px; border-radius: 4px; background: transparent; }}
popover listview > row:hover, popover list > row:hover {{ background-color: rgba(255,255,255,0.06); }}
popover listview > row:selected {{ background-color: rgba(255,255,255,0.08); color: {ink}; }}
popover button.menu-item {{ background: transparent; border: none; border-radius: 4px; padding: 8px 11px 9px 11px; color: {ink}; }}
popover button.menu-item:hover {{ background-color: rgba(255,255,255,0.06); }}
popover separator {{ background-color: {msep}; min-height: 1px; margin: 4px 0; }}
switch {{ background-image: none; background-color: {toff}; border: 1px solid {toffb}; border-radius: 10px; padding: 0 1px; min-height: 18px; box-shadow: none; outline-offset: 2px; }}
switch > slider {{ background-image: none; background-color: {toffk}; min-width: 12px; min-height: 12px; margin: 3px; border-radius: 9999px; box-shadow: none; border: none; }}
switch:hover > slider {{ min-width: 14px; min-height: 14px; margin: 2px; }}
switch:checked {{ background-color: {ton}; border-color: {tonb}; }}
switch:checked > slider {{ background-color: {tonk}; }}
switch:disabled {{ opacity: 0.4; }}
switch image {{ opacity: 0; }}
checkbutton {{ padding: 0; border-spacing: 8px; min-height: 32px; }}
checkbutton > check {{ min-width: 18px; min-height: 18px; border-radius: 4px; border: 1px solid {chu}; background-color: rgba(0,0,0,0.1); background-image: none; color: #000000; -gtk-icon-size: 12px; -gtk-icon-source: none; margin: 0; box-shadow: none; }}
checkbutton > check:hover {{ background-color: rgba(255,255,255,0.04); }}
checkbutton > check:checked {{ background-color: {chc}; background-image: none; border-color: {chc}; color: {chg}; -gtk-icon-source: -gtk-icontheme('rsn-check-symbolic'); }}
checkbutton > radio {{ background-image: none; }}
checkbutton > radio {{ min-width: 18px; min-height: 18px; border-radius: 9999px; border: 1px solid {rdo}; background-color: transparent; margin: 0; box-shadow: none; }}
checkbutton > radio:checked {{ background-color: {rdd}; border-color: {rdd}; color: #000000; }}
checkbutton:disabled {{ opacity: 0.45; }}
scale {{ padding: 8px 0; }}
scale > trough {{ background-color: {slt}; min-height: 4px; border-radius: 2px; }}
scale > trough > highlight {{ background-color: {slf}; border-radius: 2px; }}
scale > trough > slider {{ background-color: {slf}; border: 5px solid #454545; min-width: 10px; min-height: 10px; border-radius: 9999px; margin: -10px; box-shadow: none; }}
progressbar > trough {{ min-height: 3px; min-width: 20px; border-radius: 1.5px; background-color: transparent; background-image: linear-gradient({pdef},{pdef}); background-size: 100% 1px; background-position: center; background-repeat: no-repeat; border: none; box-shadow: none; }}
progressbar.edge-track > trough {{ background-image: none; background-color: {edge}; }}
progressbar > trough > progress {{ min-height: 3px; border-radius: 1.5px; background-color: {pf}; border: none; }}
progressbar.paused > trough > progress {{ background-color: {pp}; }}
progressbar.meter8 > trough, progressbar.meter8 > trough > progress {{ min-height: 8px; border-radius: 4px; }}
spinner {{ color: {ring}; }}
scrollbar {{ background: transparent; border: none; }}
scrollbar slider {{ background-color: {sbt}; border-radius: 9999px; min-width: 3px; min-height: 3px; border: none; }}
scrollbar:hover slider {{ min-width: 6px; min-height: 6px; }}
tooltip.background, tooltip {{ background-color: {ttb}; color: {ttf}; border-radius: 4px; border: 1px solid {ttbo}; box-shadow: 0 8px 16px rgba(0,0,0,0.28); }}
tooltip > box {{ padding: 6px 9px 8px 9px; }}
tooltip label {{ font-size: 12px; color: {ttf}; }}
.expander-header {{ background-color: {exh}; border: 1px solid {exhb}; border-radius: 4px; min-height: 46px; padding: 0 0 0 16px; color: {ink}; }}
.expander-header:hover {{ background-color: #2A241C; border-color: {exhb}; }}
.expander-header.open {{ border-bottom-left-radius: 0; border-bottom-right-radius: 0; }}
.expander-content {{ background-color: {exc}; border: 1px solid {excb}; border-top: none; border-radius: 0 0 4px 4px; }}
button.tab {{ background: transparent; border: none; padding: 11px 12px 2px 12px; color: {tabs}; border-radius: 4px; }}
button.tab:hover {{ background-color: rgba(255,255,255,0.04); color: {tabs}; }}
button.tab.on {{ color: {tabs}; }}
button.tab:disabled {{ color: {tabu}; }}
.tab-indicator {{ background-color: {tabi}; border-radius: 1.5px; min-height: 3px; min-width: 16px; }}
",
        eb = tc(&format!("{tb}/rest/border"), "#443A2D"),
        ebg = tc(&format!("{tb}/rest/bg"), "#100D0A"),
        efg = tc(&format!("{tb}/rest/fg"), "#FFFFFF"),
        ehv = tc(&format!("{tb}/hover/bg"), "#17130F"),
        efc = tc(&format!("{tb}/focused/bg"), "#0C0A07"),
        edb = tc(&format!("{tb}/disabled/bg"), "#FFFFFF0B"),
        edf = tc(&format!("{tb}/disabled/fg"), "#FFFFFF5D"),
        dbo = tc("/components/button/normal/disabled/border", "#FFFFFF12"),
        eph = tc(&format!("{tb}/placeholder"), "#8F8672"),
        hdr = tc(&format!("{tb}/header/color"), "#FFFFFF"),
        acc = tc("/color/accentRamp/accentFillDefault", "#E8594F"),
        ink = p("ink"),
        edge = p("edge"),
        cb = tc("/components/comboBox/rest/bg", "#2A241C"),
        cbo = tc("/components/comboBox/rest/border", "#443A2D"),
        cf = tc("/components/comboBox/rest/fg", "#F0EADB"),
        chv = tc("/components/comboBox/hover/bg", "#372F25"),
        mb = tc("/components/menuFlyout/bg", "#2A241C"),
        msep = tc("/components/menuFlyout/separator", "#FFFFFF15"),
        toff = tc("/components/toggle/off/track", "#00000000"),
        toffb = tc("/components/toggle/off/trackBorder", "#FFFFFF8B"),
        toffk = tc("/components/toggle/off/knob", "#FFFFFFC5"),
        ton = tc("/components/toggle/on/track", "#E8594F"),
        tonb = tc("/components/toggle/on/trackBorder", "#E8594F"),
        tonk = tc("/components/toggle/on/knob", "#000000"),
        chu = tc("/components/checkBox/unchecked/border", "#FFFFFF8B"),
        chc = tc("/components/checkBox/checked/bg", "#E8594F"),
        chg = tc("/components/checkBox/checked/glyph", "#000000"),
        rdo = tc("/components/radio/ringOff", "#FFFFFF8B"),
        rdd = tc("/components/radio/dot", "#E8594F"),
        slt = tc("/components/slider/track", "#FFFFFF8B"),
        slf = tc("/components/slider/fill", "#E8594F"),
        pdef = tc("/color/winuiDefaultsUsed/controlStrongStroke", "#FFFFFF8B"),
        pf = tc("/components/progressBar/fill", "#E8594F"),
        pp = tc("/components/progressBar/pausedFill", "#FCE100"),
        ring = tc("/components/progressRing/color", "#E8594F"),
        sbt = tc("/color/winuiDefaultsUsed/scrollbarThumb", "#FFFFFF8B"),
        ttb = tc("/components/toolTip/bg", "#2C2C2C"),
        ttf = tc("/components/toolTip/fg", "#FFFFFF"),
        ttbo = tc("/color/winuiDefaultsUsed/toolTipBorder", "#00000033"),
        exh = tc("/components/expander/headerBg", "#211C16"),
        exhb = tc("/components/expander/headerBorder", "#3A3126"),
        exc = tc("/components/expander/contentBg", "#1A1612"),
        excb = tc("/components/expander/contentBorder", "#3A3126"),
        tabu = tc("/components/selectorBar/unselectedText", "#FFFFFFC5"),
        tabs = tc("/components/selectorBar/selectedText", "#FFFFFF"),
        tabi = tc("/components/selectorBar/indicator/color", "#E8594F"),
    );

    // Toasts and dialogs.
    let sev = "/components/infoBar/severity";
    s += &format!(
        ".toast {{ border-radius: 4px; border: 1px solid {tbo}; box-shadow: 0 8px 16px rgba(0,0,0,0.28); color: {ink}; }}
.toast.informational {{ background-color: {ti}; }}
.toast.success {{ background-color: {ts}; }}
.toast.warning {{ background-color: {tw}; }}
.toast.error {{ background-color: {te}; }}
.toast-icon {{ border-radius: 9999px; min-width: 16px; min-height: 16px; color: #000000; }}
.toast.informational .toast-icon {{ background-color: {tii}; }}
.toast.success .toast-icon {{ background-color: {tsi}; }}
.toast.warning .toast-icon {{ background-color: {twi}; }}
.toast.error .toast-icon {{ background-color: {tei}; }}
button.toast-close {{ background: transparent; border-color: transparent; padding: 6px; color: {ink}; }}
button.toast-close:hover {{ background-color: rgba(255,255,255,0.06); }}
.smoke {{ background-color: {smoke}; }}
.dialog {{ background-color: {dbg}; border: 1px solid {dbo}; border-radius: 8px; box-shadow: 0 32px 64px rgba(0,0,0,0.376); }}
.dialog-content {{ background-color: {dcb}; border-bottom: 1px solid {dsep}; border-radius: 8px 8px 0 0; }}
.board-frame {{ border: 6px solid {bfr}; border-radius: 8px; background-color: {bvw}; }}
.board-toolbar {{ background-color: {btb}; border: 1px solid {edge}; border-radius: 6px; }}
.mono {{ font-family: {mono}; }}
",
        tbo = css("#00000019"),
        ink = p("ink"),
        edge = p("edge"),
        ti = tc(&format!("{sev}/informational/bg"), "#2C251C"),
        ts = tc(&format!("{sev}/success/bg"), "#21331F"),
        tw = tc(&format!("{sev}/warning/bg"), "#433519"),
        te = tc(&format!("{sev}/error/bg"), "#47201C"),
        tii = tc(&format!("{sev}/informational/icon"), "#E8594F"),
        tsi = tc(&format!("{sev}/success/icon"), "#6CCB5F"),
        twi = tc(&format!("{sev}/warning/icon"), "#FCE100"),
        tei = tc(&format!("{sev}/error/icon"), "#FF99A4"),
        smoke = tc("/components/dialog/smoke", "#0000004D"),
        dbg = tc("/components/dialog/bg", "#1A1612"),
        dbo = tc("/components/dialog/border", "#443A2D"),
        dcb = tc("/components/dialog/contentBg", "#211C16"),
        dsep = tc("/components/dialog/separator", "#3A3126"),
        bfr = tc("/color/board/frameBorder", "#4A3018"),
        bvw = tc("/color/board/viewerBg", "#2A1B0C"),
        btb = tc("/color/board/toolbarBg", "#0D0A07EB"),
        mono = mono,
    );
    // Interface text sizes are WinUI sizes: draw them at UI_SCALE with Segoe's line height.
    let re = regex::Regex::new(r"font-size: ([0-9.]+)px;").unwrap();
    s = re
        .replace_all(&s, |c: &regex::Captures| {
            let px: f64 = c[1].parse().unwrap_or(14.0);
            format!("font-size: {:.2}px; line-height: {:.2}px;", px * ui_scale(px), px * windows_line(Fam::Ui))
        })
        .into_owned();
    // A line height on an entry's text grows the box; Windows text boxes are 32 tall.
    s += "entry, entry > text, entry > text > placeholder { line-height: normal; }
";
    s
}

/// Segoe Fluent glyphs that Adwaita has no close match for, drawn for this app as symbolic SVGs
/// (16 × 16, filled outlines of 1.25-unit strokes so GTK can recolour them): E70D ChevronDown,
/// E70E ChevronUp, the check box tick, E71F/E8A3 zoom, E9A6 fit, E777 restore, EDE1 export,
/// E8B5 import, E718 pin, E71B link, E82F lightbulb, E897 help and E9CE unknown. Written to the user cache and added to the icon search path.
const RUNTIME_ICONS: &[(&str, &str)] = &[
    ("rsn-lightbulb-symbolic", "M5.375 12.6 L5.375 10.9 A5 5 0 1 1 10.625 10.9 L10.625 12.6 Z M9.375 11.35 L9.375 10.133 A3.75 3.75 0 1 0 6.625 10.133 L6.625 11.35 Z M6 13.6 L10 13.6 L10 14.85 L6 14.85 Z"),
    ("rsn-help-symbolic", "M4.6 5.2 A3.4 3.4 0 1 1 10.604 7.386 L8.625 9.2 L8.625 11.2 L7.375 11.2 L7.375 8.6 L9.647 6.582 A2.15 2.15 0 1 0 5.85 5.2 Z M7 13.9 A1 1 0 1 1 9 13.9 A1 1 0 1 1 7 13.9 Z"),
    ("rsn-unknown-symbolic", "M0.9 8 A7.1 7.1 0 1 1 15.1 8 A7.1 7.1 0 1 1 0.9 8 Z M2.15 8 A5.85 5.85 0 1 0 13.85 8 A5.85 5.85 0 1 0 2.15 8 Z M5.7 6.3 A2.3 2.3 0 1 1 9.762 7.778 L8.625 8.7 L8.625 10 L7.375 10 L7.375 8.2 L8.804 6.975 A1.05 1.05 0 1 0 6.95 6.3 Z M7.15 11.75 A0.85 0.85 0 1 1 8.85 11.75 A0.85 0.85 0 1 1 7.15 11.75 Z"),
    ("rsn-chevron-down-symbolic", "M2.27 5.77 L3.53 4.51 L8 8.99 L12.47 4.51 L13.73 5.77 L8 11.49 Z"),
    ("rsn-chevron-up-symbolic", "M2.27 10.23 L3.53 11.49 L8 7.01 L12.47 11.49 L13.73 10.23 L8 4.51 Z"),
    ("rsn-check-symbolic", "M2.73 8.89 L6.31 12.35 L13.28 5.27 L12.32 4.33 L6.29 10.45 L3.67 7.91 Z"),
    ("rsn-zoom-out-symbolic", "M11.11 6.66 L11.05 7.35 L10.89 8.03 L10.62 8.68 L10.26 9.27 L9.80 9.80 L9.27 10.26 L8.68 10.62 L8.03 10.89 L7.35 11.05 L6.66 11.11 L5.96 11.05 L5.28 10.89 L4.64 10.62 L4.04 10.26 L3.51 9.80 L3.06 9.27 L2.69 8.68 L2.42 8.03 L2.26 7.35 L2.21 6.66 L2.26 5.96 L2.42 5.28 L2.69 4.64 L3.06 4.04 L3.51 3.51 L4.04 3.06 L4.64 2.69 L5.28 2.42 L5.96 2.26 L6.66 2.21 L7.35 2.26 L8.03 2.42 L8.68 2.69 L9.27 3.06 L9.80 3.51 L10.26 4.04 L10.62 4.64 L10.89 5.28 L11.05 5.96 Z M12.44 5.74 L12.22 4.85 L11.87 4.00 L11.39 3.22 L10.80 2.52 L10.10 1.92 L9.31 1.44 L8.47 1.09 L7.57 0.87 L6.66 0.80 L5.74 0.87 L4.85 1.09 L4.00 1.44 L3.22 1.92 L2.52 2.52 L1.92 3.22 L1.44 4.00 L1.09 4.85 L0.87 5.74 L0.80 6.66 L0.87 7.57 L1.09 8.47 L1.44 9.31 L1.92 10.10 L2.52 10.80 L3.22 11.39 L4.00 11.87 L4.85 12.22 L5.74 12.44 L6.66 12.51 L7.57 12.44 L8.47 12.22 L9.31 11.87 L10.10 11.39 L10.80 10.80 L11.39 10.10 L11.87 9.31 L12.22 8.47 L12.44 7.57 L12.51 6.66 Z M9.67 10.81 L14.49 15.63 L15.63 14.49 L10.81 9.67 Z M4.19 7.36 L9.12 7.36 L9.12 5.96 L4.19 5.96 Z"),
    ("rsn-zoom-in-symbolic", "M11.11 6.66 L11.05 7.35 L10.89 8.03 L10.62 8.68 L10.26 9.27 L9.80 9.80 L9.27 10.26 L8.68 10.62 L8.03 10.89 L7.35 11.05 L6.66 11.11 L5.96 11.05 L5.28 10.89 L4.64 10.62 L4.04 10.26 L3.51 9.80 L3.06 9.27 L2.69 8.68 L2.42 8.03 L2.26 7.35 L2.21 6.66 L2.26 5.96 L2.42 5.28 L2.69 4.64 L3.06 4.04 L3.51 3.51 L4.04 3.06 L4.64 2.69 L5.28 2.42 L5.96 2.26 L6.66 2.21 L7.35 2.26 L8.03 2.42 L8.68 2.69 L9.27 3.06 L9.80 3.51 L10.26 4.04 L10.62 4.64 L10.89 5.28 L11.05 5.96 Z M12.44 5.74 L12.22 4.85 L11.87 4.00 L11.39 3.22 L10.80 2.52 L10.10 1.92 L9.31 1.44 L8.47 1.09 L7.57 0.87 L6.66 0.80 L5.74 0.87 L4.85 1.09 L4.00 1.44 L3.22 1.92 L2.52 2.52 L1.92 3.22 L1.44 4.00 L1.09 4.85 L0.87 5.74 L0.80 6.66 L0.87 7.57 L1.09 8.47 L1.44 9.31 L1.92 10.10 L2.52 10.80 L3.22 11.39 L4.00 11.87 L4.85 12.22 L5.74 12.44 L6.66 12.51 L7.57 12.44 L8.47 12.22 L9.31 11.87 L10.10 11.39 L10.80 10.80 L11.39 10.10 L11.87 9.31 L12.22 8.47 L12.44 7.57 L12.51 6.66 Z M9.67 10.81 L14.49 15.63 L15.63 14.49 L10.81 9.67 Z M4.19 7.36 L9.12 7.36 L9.12 5.96 L4.19 5.96 Z M5.96 4.19 L5.96 9.12 L7.36 9.12 L7.36 4.19 Z"),
    ("rsn-fit-symbolic", "M13.53 3.10 L13.97 3.19 L14.28 3.40 L14.49 3.71 L14.58 4.15 L14.58 11.85 L14.49 12.29 L14.28 12.60 L13.97 12.81 L13.53 12.90 L2.47 12.90 L2.03 12.81 L1.72 12.60 L1.51 12.29 L1.42 11.85 L1.42 4.15 L1.51 3.71 L1.72 3.40 L2.03 3.19 L2.47 3.10 Z M2.33 1.70 L1.48 1.87 L0.71 2.39 L0.19 3.16 L0.02 4.01 L0.02 11.99 L0.19 12.84 L0.71 13.61 L1.48 14.13 L2.33 14.30 L13.67 14.30 L14.52 14.13 L15.29 13.61 L15.81 12.84 L15.98 11.99 L15.98 4.01 L15.81 3.16 L15.29 2.39 L14.52 1.87 L13.67 1.70 Z M4.08 7.44 L4.08 5.76 L5.76 5.76 L5.76 4.64 L2.96 4.64 L2.96 7.44 Z M13.04 7.44 L13.04 4.64 L10.24 4.64 L10.24 5.76 L11.92 5.76 L11.92 7.44 Z M2.96 8.56 L2.96 11.36 L5.76 11.36 L5.76 10.24 L4.08 10.24 L4.08 8.56 Z M11.92 8.56 L11.92 10.24 L10.24 10.24 L10.24 11.36 L13.04 11.36 L13.04 8.56 Z"),
    ("rsn-restore-symbolic", "M3.13 5.74 L4.04 4.54 L5.15 3.67 L6.44 3.10 L7.84 2.88 L9.24 3.02 L10.57 3.51 L11.73 4.32 L12.65 5.39 L13.27 6.66 L13.55 8.04 L13.47 9.45 L13.04 10.80 L12.29 11.99 L11.26 12.96 L10.02 13.64 L8.65 13.98 L7.23 13.96 L5.87 13.59 L4.64 12.89 L3.63 11.90 L2.91 10.69 L2.50 9.33 L2.46 7.92 L2.79 6.46 L1.42 6.15 L1.05 7.79 L1.11 9.56 L1.61 11.26 L2.53 12.78 L3.79 14.01 L5.33 14.89 L7.04 15.36 L8.81 15.38 L10.53 14.95 L12.08 14.10 L13.38 12.89 L14.32 11.40 L14.86 9.71 L14.96 7.94 L14.61 6.21 L13.83 4.61 L12.68 3.27 L11.22 2.26 L9.56 1.65 L7.80 1.47 L6.05 1.75 L4.42 2.46 L3.03 3.55 L2.01 4.89 Z M1.87 1.50 L1.87 6.01 L6.38 6.01 L6.38 4.61 L3.27 4.61 L3.27 1.50 Z"),
    ("rsn-export-symbolic", "M0.58 2.40 L0.58 13.60 L1.98 13.60 L1.98 2.40 Z M1.95 8.70 L13.60 8.70 L13.60 7.30 L1.95 7.30 Z M8.85 4.24 L12.61 8.00 L8.85 11.76 L9.84 12.75 L14.59 8.00 L9.84 3.25 Z"),
    ("rsn-import-symbolic", "M14.02 2.40 L14.02 13.60 L15.42 13.60 L15.42 2.40 Z M1.28 8.70 L12.93 8.70 L12.93 7.30 L1.28 7.30 Z M8.18 4.24 L11.94 8.00 L8.18 11.76 L9.17 12.75 L13.92 8.00 L9.17 3.25 Z"),
    ("rsn-pin-symbolic", "M10.02 2.05 L13.95 5.98 L12.75 6.52 L10.01 9.26 L9.87 11.34 L4.66 6.13 L6.74 5.99 L9.48 3.25 Z M8.31 2.44 L6.12 4.63 L1.49 4.94 L11.06 14.51 L11.37 9.88 L13.56 7.69 L16.38 6.43 L9.57 -0.38 Z M6.27 8.74 L0.56 14.45 L1.55 15.44 L7.26 9.73 Z"),
    ("rsn-link-symbolic", "M6.66 3.83 L4.16 3.83 L3.38 3.90 L2.59 4.14 L1.87 4.53 L1.24 5.05 L0.72 5.68 L0.33 6.40 L0.10 7.19 L0.02 8.00 L0.10 8.81 L0.33 9.60 L0.72 10.32 L1.24 10.95 L1.87 11.47 L2.59 11.86 L3.38 12.10 L4.16 12.17 L6.66 12.17 L6.66 10.77 L4.23 10.77 L3.65 10.72 L3.13 10.56 L2.65 10.30 L2.23 9.96 L1.89 9.54 L1.63 9.06 L1.48 8.54 L1.42 8.00 L1.48 7.46 L1.63 6.94 L1.89 6.46 L2.23 6.04 L2.65 5.70 L3.13 5.44 L3.65 5.28 L4.23 5.23 L6.66 5.23 Z M9.34 5.23 L11.77 5.23 L12.35 5.28 L12.87 5.44 L13.35 5.70 L13.77 6.04 L14.11 6.46 L14.37 6.94 L14.52 7.46 L14.58 8.00 L14.52 8.54 L14.37 9.06 L14.11 9.54 L13.77 9.96 L13.35 10.30 L12.87 10.56 L12.35 10.72 L11.77 10.77 L9.34 10.77 L9.34 12.17 L11.84 12.17 L12.62 12.10 L13.41 11.86 L14.13 11.47 L14.76 10.95 L15.28 10.32 L15.67 9.60 L15.90 8.81 L15.98 8.00 L15.90 7.19 L15.67 6.40 L15.28 5.68 L14.76 5.05 L14.13 4.53 L13.41 4.14 L12.62 3.90 L11.84 3.83 L9.34 3.83 Z M5.09 8.70 L10.91 8.70 L10.91 7.30 L5.09 7.30 Z"),
    ("rsn-lock-symbolic", "M11.96 7.80 L12.36 7.88 L12.64 8.07 L12.82 8.35 L12.90 8.74 L12.90 13.53 L12.82 13.93 L12.64 14.20 L12.36 14.39 L11.96 14.47 L4.04 14.47 L3.64 14.39 L3.36 14.20 L3.18 13.93 L3.10 13.53 L3.10 8.74 L3.18 8.35 L3.36 8.07 L3.64 7.88 L4.04 7.80 Z M3.90 6.40 L3.09 6.56 L2.35 7.06 L1.86 7.80 L1.70 8.60 L1.70 13.67 L1.86 14.47 L2.35 15.21 L3.09 15.71 L3.90 15.87 L12.10 15.87 L12.91 15.71 L13.65 15.21 L14.14 14.47 L14.30 13.67 L14.30 8.60 L14.14 7.80 L13.65 7.06 L12.91 6.56 L12.10 6.40 Z M5.56 7.10 L5.56 4.69 L5.65 4.01 L5.90 3.43 L6.28 2.92 L6.79 2.54 L7.37 2.29 L8.00 2.21 L8.63 2.29 L9.21 2.54 L9.72 2.92 L10.10 3.43 L10.35 4.01 L10.44 4.69 L10.44 7.10 L11.84 7.10 L11.84 4.59 L11.71 3.65 L11.33 2.72 L10.72 1.92 L9.92 1.31 L8.99 0.93 L8.00 0.80 L7.01 0.93 L6.08 1.31 L5.28 1.92 L4.67 2.72 L4.29 3.65 L4.16 4.59 L4.16 7.10 Z M9.12 11.14 L8.97 11.70 L8.56 12.11 L8.00 12.26 L7.44 12.11 L7.03 11.70 L6.88 11.14 L7.03 10.58 L7.44 10.17 L8.00 10.02 L8.56 10.17 L8.97 10.58 Z"),
    ("rsn-unlock-symbolic", "M11.96 7.80 L12.36 7.88 L12.64 8.07 L12.82 8.35 L12.90 8.74 L12.90 13.53 L12.82 13.93 L12.64 14.20 L12.36 14.39 L11.96 14.47 L4.04 14.47 L3.64 14.39 L3.36 14.20 L3.18 13.93 L3.10 13.53 L3.10 8.74 L3.18 8.35 L3.36 8.07 L3.64 7.88 L4.04 7.80 Z M3.90 6.40 L3.09 6.56 L2.35 7.06 L1.86 7.80 L1.70 8.60 L1.70 13.67 L1.86 14.47 L2.35 15.21 L3.09 15.71 L3.90 15.87 L12.10 15.87 L12.91 15.71 L13.65 15.21 L14.14 14.47 L14.30 13.67 L14.30 8.60 L14.14 7.80 L13.65 7.06 L12.91 6.56 L12.10 6.40 Z M5.56 7.10 L5.56 4.01 L5.65 3.34 L5.90 2.75 L6.28 2.25 L6.79 1.86 L7.37 1.62 L8.00 1.54 L8.63 1.62 L9.21 1.86 L9.72 2.25 L10.10 2.75 L10.35 3.34 L10.44 4.01 L10.44 4.86 L11.84 4.86 L11.84 3.92 L11.71 2.97 L11.33 2.05 L10.72 1.25 L9.92 0.64 L8.99 0.26 L8.00 0.13 L7.01 0.26 L6.08 0.64 L5.28 1.25 L4.67 2.05 L4.29 2.97 L4.16 3.92 L4.16 7.10 Z M9.12 11.14 L8.97 11.70 L8.56 12.11 L8.00 12.26 L7.44 12.11 L7.03 11.70 L6.88 11.14 L7.03 10.58 L7.44 10.17 L8.00 10.02 L8.56 10.17 L8.97 10.58 Z"),
    ("rsn-search-symbolic", "M11.22 6.66 L11.16 7.37 L10.99 8.07 L10.72 8.73 L10.35 9.34 L9.88 9.88 L9.34 10.35 L8.73 10.72 L8.07 10.99 L7.37 11.16 L6.66 11.22 L5.94 11.16 L5.25 10.99 L4.58 10.72 L3.97 10.35 L3.43 9.88 L2.97 9.34 L2.59 8.73 L2.32 8.07 L2.15 7.37 L2.09 6.66 L2.15 5.94 L2.32 5.25 L2.59 4.58 L2.97 3.97 L3.43 3.43 L3.97 2.97 L4.58 2.59 L5.25 2.32 L5.94 2.15 L6.66 2.09 L7.37 2.15 L8.07 2.32 L8.73 2.59 L9.34 2.97 L9.88 3.43 L10.35 3.97 L10.72 4.58 L10.99 5.25 L11.16 5.94 Z M12.55 5.72 L12.33 4.81 L11.97 3.95 L11.48 3.15 L10.87 2.44 L10.16 1.83 L9.36 1.34 L8.50 0.98 L7.59 0.76 L6.66 0.69 L5.72 0.76 L4.81 0.98 L3.95 1.34 L3.15 1.83 L2.44 2.44 L1.83 3.15 L1.34 3.95 L0.98 4.81 L0.76 5.72 L0.69 6.66 L0.76 7.59 L0.98 8.50 L1.34 9.36 L1.83 10.16 L2.44 10.87 L3.15 11.48 L3.95 11.97 L4.81 12.33 L5.72 12.55 L6.66 12.62 L7.59 12.55 L8.50 12.33 L9.36 11.97 L10.16 11.48 L10.87 10.87 L11.48 10.16 L11.97 9.36 L12.33 8.50 L12.55 7.59 L12.62 6.66 Z M9.89 11.03 L14.37 15.51 L15.51 14.37 L11.03 9.89 Z"),
    ("rsn-refresh-symbolic", "M13.22 6.71 L13.48 7.67 L13.57 8.61 L13.50 9.54 L13.28 10.45 L12.90 11.32 L12.39 12.10 L11.75 12.79 L11.01 13.36 L10.18 13.80 L9.28 14.09 L8.36 14.23 L7.42 14.21 L6.50 14.03 L5.62 13.71 L4.81 13.23 L4.08 12.63 L3.48 11.92 L2.99 11.11 L2.66 10.24 L2.47 9.32 L2.44 8.38 L2.57 7.45 L2.85 6.56 L3.28 5.72 L3.84 4.97 L4.52 4.32 L5.30 3.80 L6.16 3.42 L7.06 3.18 L8.06 3.10 L7.94 1.70 L6.83 1.80 L5.69 2.09 L4.62 2.57 L3.64 3.23 L2.79 4.04 L2.09 4.98 L1.55 6.02 L1.20 7.14 L1.04 8.31 L1.07 9.48 L1.31 10.63 L1.73 11.73 L2.33 12.74 L3.10 13.63 L4.00 14.39 L5.02 14.98 L6.12 15.39 L7.27 15.61 L8.45 15.63 L9.61 15.46 L10.73 15.09 L11.76 14.54 L12.70 13.83 L13.50 12.97 L14.14 11.98 L14.61 10.90 L14.89 9.76 L14.97 8.59 L14.86 7.42 L14.57 6.34 Z M5.04 -0.24 L7.68 2.40 L5.04 5.04 L6.03 6.03 L9.66 2.40 L6.03 -1.23 Z"),
];

fn runtime_icons() -> Option<std::path::PathBuf> {
    let root = gtk::glib::user_cache_dir().join("redstringnews").join("icons");
    let dir = root.join("hicolor").join("scalable").join("actions");
    std::fs::create_dir_all(&dir).ok()?;
    for (name, path) in RUNTIME_ICONS {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\" viewBox=\"0 0 16 16\"><path fill=\"#bebebe\" d=\"{path}\"/></svg>
"
        );
        let f = dir.join(format!("{name}.svg"));
        if std::fs::read_to_string(&f).ok().as_deref() != Some(svg.as_str()) {
            std::fs::write(&f, svg).ok()?;
        }
    }
    Some(root)
}

/// At scale 1 GTK 4.14 rounds every glyph position to whole pixels whatever
/// `gtk-hint-font-metrics` says, which sets text about 2.5% wider than DirectWrite's fractional
/// layout on Windows. Every label and text field gets unrounded positions when it is mapped and
/// after a scale change (the two times GTK resets them for our text; colour changes do not).
unsafe extern "C" fn unround_on_map(
    _hint: *mut gtk::glib::gobject_ffi::GSignalInvocationHint,
    _n: u32,
    _values: *const gtk::glib::gobject_ffi::GValue,
    _data: gtk::glib::ffi::gpointer,
) -> gtk::glib::ffi::gboolean {
    // New text was mapped; its style (and with it GTK's rounding) is settled in the next frame
    // or two, so the frame-clock pass below looks again for a few frames.
    UNROUND_FRAMES.with(|f| f.set(3));
    1
}

thread_local! {
    static UNROUND_FRAMES: Cell<u8> = const { Cell::new(3) };
}

/// Called after GTK's own layout pass of each frame: when text was mapped or settings changed
/// lately, give every label and text field unrounded glyph positions again.
pub fn unround_after_layout(root: &gtk::Widget) {
    let n = UNROUND_FRAMES.with(|f| f.get());
    if n > 0 {
        UNROUND_FRAMES.with(|f| f.set(n - 1));
        unround(root);
    }
}

fn unround(w: &gtk::Widget) {
    if w.is::<gtk::Label>() || w.is::<gtk::Text>() || w.is::<gtk::TextView>() {
        let ctx = w.pango_context();
        if ctx.is_round_glyph_positions() {
            ctx.set_round_glyph_positions(false);
            w.queue_resize();
        }
    }
    let mut c = w.first_child();
    while let Some(ch) = c {
        unround(&ch);
        c = ch.next_sibling();
    }
}

pub fn unround_all_later() {
    UNROUND_FRAMES.with(|f| f.set(3));
    for w in gtk::Window::list_toplevels() {
        w.queue_draw();
    }
}

fn unround_glyph_positions() {
    use gtk::glib::translate::IntoGlib;
    // Signals exist once the class is initialised.
    let _ = gtk::Label::new(None);
    if let Some(id) = gtk::glib::subclass::SignalId::lookup("map", gtk::Widget::static_type()) {
        unsafe {
            gtk::glib::gobject_ffi::g_signal_add_emission_hook(id.into_glib(), 0, Some(unround_on_map), std::ptr::null_mut(), None);
        }
    }
    // System setting changes (font options arriving from the desktop) and scale changes update
    // every widget's context again: walk the windows afterwards.
    if let Some(settings) = gtk::Settings::default() {
        settings.connect_notify_local(None, |_, _| unround_all_later());
    }
}

/// Installs the generated stylesheet and pins the base theme so the system theme cannot leak in.
pub fn install() {
    let Some(display) = gdk::Display::default() else { return };
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_theme_name(Some("Default"));
        settings.set_gtk_icon_theme_name(Some("Adwaita"));
        settings.set_gtk_application_prefer_dark_theme(true);
        // DirectWrite lays text out with fractional advances; hinted metrics would round every
        // glyph to whole pixels and set lines wider than on Windows.
        settings.set_gtk_hint_font_metrics(false);
        unround_glyph_positions();
        settings.set_gtk_xft_hintstyle(Some("hintslight"));
        settings.set_gtk_font_name(Some(&format!("{} {:.2}", family(Fam::Ui).split(',').next().unwrap_or("sans-serif"), 10.5 * ui_scale(14.0))));
    }
    let provider = gtk::CssProvider::new();
    let sheet = stylesheet();
    if let Ok(p) = std::env::var("REDSTRING_DUMP_CSS") {
        let _ = std::fs::write(p, &sheet);
    }
    provider.connect_parsing_error(|_, section, error| eprintln!("css: {} at {}", error, section.to_str()));
    provider.load_from_string(&sheet);
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_USER);
    let theme = gtk::IconTheme::for_display(&display);
    theme.add_search_path(crate::shared::asset("icons"));
    if let Some(dir) = runtime_icons() {
        theme.add_search_path(dir);
    }
}

pub fn animations_enabled() -> bool {
    gtk::Settings::default().map(|s| s.is_gtk_enable_animations()).unwrap_or(true)
}

// ---- icons (spec/ui.md section 2) ------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum G {
    PreviewLink, Megaphone, Library, Folder, Package, Processing, Diagnostic, Add, Cancel, More,
    Video, Pin, Stop, Link, ZoomOut, Search, Attach, Back, Refresh, Lock, FavoriteStar, FavoriteStarFill, Checkbox,
    CheckMark, Delete, Save, Play, MapPin, Globe, UpdateRestore, Contact, Unlock, Calendar, RedEye,
    Bank, FolderOpen, Download, ZoomIn, Document, OpenInNewWindow, Rename, Import, Characters, Cut,
    Copy, Font, Audio, OpenFile, SyncFolder, FitPage, CheckList, ChevronDown, ChevronUp, Edit,
    Export, Info, Warning, ErrorBadge, Lightbulb, Undo, Help, Unknown,
    /// Clock U+E823: waiting (activity drawer, ui.md 4.5).
    Clock,
    /// FullScreen U+E740 and BackToWindow U+E73F: the board on the whole screen (ui.md 9.2).
    FullScreen, BackToWindow,
    /// U+E82D, the rail's Know your desk tile, and CircleRing U+EA3A, a thing not done yet (guide.md 2.6).
    Guide, CircleRing,
}

fn icon_names(g: G) -> &'static [&'static str] {
    use G::*;
    match g {
        PreviewLink => &["rsn-desk-symbolic", "x-office-document-symbolic"],
        Megaphone => &["rsn-megaphone-symbolic", "audio-volume-high-symbolic"],
        Library => &["library-symbolic", "accessories-dictionary-symbolic"],
        Folder => &["folder-symbolic"],
        Package => &["package-x-generic-symbolic"],
        Processing => &["rsn-chip-symbolic", "computer-chip-symbolic"],
        Diagnostic => &["utilities-system-monitor-symbolic"],
        Add => &["list-add-symbolic"],
        Cancel => &["window-close-symbolic"],
        More => &["view-more-symbolic"],
        Video => &["camera-video-symbolic"],
        Pin => &["rsn-pin-symbolic", "view-pin-symbolic"],
        Stop => &["media-playback-stop-symbolic"],
        Link => &["rsn-link-symbolic", "insert-link-symbolic"],
        ZoomOut => &["rsn-zoom-out-symbolic", "zoom-out-symbolic"],
        Search => &["rsn-search-symbolic", "system-search-symbolic"],
        Attach => &["mail-attachment-symbolic"],
        Back => &["go-previous-symbolic"],
        Refresh => &["rsn-refresh-symbolic", "view-refresh-symbolic"],
        Lock => &["rsn-lock-symbolic", "changes-prevent-symbolic"],
        FavoriteStar => &["non-starred-symbolic", "starred-symbolic"],
        FavoriteStarFill => &["starred-symbolic", "non-starred-symbolic"],
        Checkbox => &["checkbox-checked-symbolic"],
        CheckMark => &["object-select-symbolic"],
        Delete => &["user-trash-symbolic"],
        Save => &["document-save-symbolic"],
        Play => &["media-playback-start-symbolic"],
        MapPin => &["mark-location-symbolic"],
        Globe => &["globe-symbolic", "web-browser-symbolic"],
        UpdateRestore => &["rsn-restore-symbolic", "edit-undo-symbolic"],
        Contact => &["avatar-default-symbolic"],
        Unlock => &["rsn-unlock-symbolic", "changes-allow-symbolic"],
        Calendar => &["x-office-calendar-symbolic"],
        RedEye => &["view-reveal-symbolic"],
        Bank => &["rsn-bank-symbolic", "system-users-symbolic"],
        FolderOpen => &["folder-open-symbolic"],
        Download => &["folder-download-symbolic"],
        ZoomIn => &["rsn-zoom-in-symbolic", "zoom-in-symbolic"],
        Document => &["text-x-generic-symbolic"],
        OpenInNewWindow => &["adw-external-link-symbolic", "send-to-symbolic"],
        Rename => &["document-edit-symbolic"],
        Import => &["rsn-import-symbolic", "document-import-symbolic"],
        Characters => &["rsn-merge-symbolic", "format-text-plain-symbolic"],
        Cut => &["edit-cut-symbolic"],
        Copy => &["edit-copy-symbolic"],
        Font => &["font-x-generic-symbolic"],
        Audio => &["audio-x-generic-symbolic"],
        OpenFile => &["document-open-symbolic"],
        SyncFolder => &["folder-sync-symbolic", "drive-harddisk-symbolic"],
        FitPage => &["rsn-fit-symbolic", "zoom-fit-best-symbolic"],
        CheckList => &["rsn-checklist-symbolic", "view-list-bullet-symbolic"],
        ChevronDown => &["rsn-chevron-down-symbolic", "pan-down-symbolic"],
        ChevronUp => &["rsn-chevron-up-symbolic", "pan-up-symbolic"],
        Edit => &["document-edit-symbolic"],
        Export => &["rsn-export-symbolic", "document-send-symbolic"],
        Info => &["rsn-info-symbolic", "dialog-information-symbolic"],
        Warning => &["rsn-exclamation-symbolic", "dialog-warning-symbolic"],
        ErrorBadge => &["window-close-symbolic"],
        Lightbulb => &["rsn-lightbulb-symbolic", "dialog-information-symbolic"],
        Undo => &["edit-undo-symbolic"],
        Help => &["rsn-help-symbolic", "dialog-question-symbolic"],
        Unknown => &["rsn-unknown-symbolic", "dialog-question-symbolic"],
        Clock => &["rsn-clock-symbolic", "preferences-system-time-symbolic"],
        FullScreen => &["view-fullscreen-symbolic"],
        BackToWindow => &["view-restore-symbolic"],
        Guide => &["rsn-checklist-symbolic", "view-list-bullet-symbolic"],
        CircleRing => &["radio-symbolic", "media-record-symbolic"],
    }
}

pub fn icon_name(g: G) -> &'static str {
    let names = icon_names(g);
    if let Some(display) = gdk::Display::default() {
        let theme = gtk::IconTheme::for_display(&display);
        for n in names {
            if theme.has_icon(n) {
                return n;
            }
        }
    }
    names[0]
}

/// A glyph in the given colour (None = the parent's text colour).
pub fn glyph(g: G, size: i32, color: Option<&str>) -> gtk::Image {
    let img = gtk::Image::from_icon_name(icon_name(g));
    img.set_pixel_size(size);
    if let Some(c) = color {
        add_dyn(&img, &format!("& {{ color: {}; }}", css(c)));
    }
    img
}

// ---- layout ----------------------------------------------------------------------------

pub fn hbox(gap: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, gap)
}

pub fn vbox(gap: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, gap)
}

/// Row(gap, …): horizontal, every child vertically centred.
pub fn row(gap: i32, kids: &[gtk::Widget]) -> gtk::Box {
    let b = hbox(gap);
    for k in kids {
        k.set_valign(gtk::Align::Center);
        b.append(k);
    }
    b
}

/// Column(gap, …): vertical, children stretch to the column width.
pub fn column(gap: i32, kids: &[gtk::Widget]) -> gtk::Box {
    let b = vbox(gap);
    for k in kids {
        b.append(k);
    }
    b
}

fn is_texty(w: &gtk::Widget) -> bool {
    if w.is::<gtk::Label>() {
        return true;
    }
    if w.has_css_class("chip") {
        return true;
    }
    false
}

/// Split(left, right, gap = 12): left fills, right hugs.
pub fn split(left: &impl IsA<gtk::Widget>, right: &impl IsA<gtk::Widget>, gap: i32) -> gtk::Box {
    let b = hbox(gap);
    let (l, r) = (left.upcast_ref::<gtk::Widget>(), right.upcast_ref::<gtk::Widget>());
    l.set_hexpand(true);
    if is_texty(l) {
        l.set_valign(gtk::Align::Center);
    }
    if is_texty(r) {
        r.set_valign(gtk::Align::Center);
    }
    b.append(l);
    b.append(r);
    b
}

/// Margins in [left, top, right, bottom] order.
pub fn pad(w: &impl IsA<gtk::Widget>, l: i32, t: i32, r: i32, b: i32) {
    w.set_margin_start(l);
    w.set_margin_top(t);
    w.set_margin_end(r);
    w.set_margin_bottom(b);
}

pub fn spacer(h: i32) -> gtk::Widget {
    let b = vbox(0);
    b.set_size_request(-1, h);
    b.upcast()
}

pub fn empty_widget() -> gtk::Widget {
    vbox(0).upcast()
}

/// Text limited to a pixel width (WinUI MaxWidth), left-aligned.
pub fn max_w(w: &impl IsA<gtk::Widget>, max: i32) -> gtk::Widget {
    pane::clamp(w, max, false).upcast()
}

// ---- surfaces --------------------------------------------------------------------------

/// Card(child, padding = 16).
pub fn card(child: &impl IsA<gtk::Widget>, padding: i32) -> gtk::Box {
    let b = vbox(0);
    b.add_css_class("card");
    pad(child, padding, padding, padding, padding);
    b.append(child);
    b
}

/// Spine(child, colour): a card with a 3px bar on its left edge.
pub fn spine(child: &impl IsA<gtk::Widget>, color: &str) -> gtk::Overlay {
    let o = gtk::Overlay::new();
    o.set_child(Some(&card(child, 16)));
    let bar = vbox(0);
    bar.set_size_request(3, -1);
    bar.set_halign(gtk::Align::Start);
    bar.set_valign(gtk::Align::Fill);
    bar.set_margin_top(6);
    bar.set_margin_bottom(6);
    bar.add_css_class("spine");
    add_dyn(&bar, &format!("& {{ background-color: {}; }}", css(color)));
    bar.set_can_target(false);
    o.add_overlay(&bar);
    o
}

/// Chip(text, colour = muted, filled = false).
pub fn chip(s: &str, color: &str, filled: bool) -> gtk::Box {
    let l = label(s, color, 10.5).nowrap();
    pad(&l, 7, 2, 7, 3);
    let b = hbox(0);
    b.add_css_class("chip");
    add_dyn(
        &b,
        &format!(
            "& {{ border: 1px solid {}; background-color: {}; border-radius: 3px; }}",
            css_a(color, 0.45),
            css_a(color, if filled { 0.2 } else { 0.07 })
        ),
    );
    b.set_valign(gtk::Align::Center);
    b.set_halign(gtk::Align::Start);
    b.append(&l);
    b
}

/// Dot(colour, size = 8).
pub fn dot(color: &str, size: i32) -> gtk::Box {
    let b = vbox(0);
    b.add_css_class("dot");
    b.set_size_request(size, size);
    b.set_valign(gtk::Align::Center);
    b.set_halign(gtk::Align::Center);
    add_dyn(&b, &format!("& {{ background-color: {}; }}", css(color)));
    b
}

/// SectionTitle(title, trailing).
pub fn section_title(title: &str, trailing: Option<gtk::Widget>) -> gtk::Box {
    let h = head(title, 19.0, "ink");
    let t = trailing.unwrap_or_else(empty_widget);
    let s = split(&h, &t, 12);
    s.add_css_class("section-title");
    t.set_valign(gtk::Align::Center);
    s
}

/// Count(n): `00`, red, label style 13.
pub fn count(n: i64) -> gtk::Label {
    label(&fmt::nn(n), "red", 13.0).nowrap()
}

/// Empty(glyph, title, body, buttons…).
pub fn empty(g: G, title: &str, body: &str, buttons: &[gtk::Widget]) -> gtk::Box {
    let col = vbox(10);
    col.set_margin_top(22);
    col.set_margin_bottom(22);
    col.set_halign(gtk::Align::Center);
    let gl = glyph(g, 30, Some("red"));
    gl.set_halign(gtk::Align::Center);
    col.append(&gl);
    let h = head(title, 21.0, "ink").centered();
    h.set_halign(gtk::Align::Center);
    col.append(&h);
    let b = text(body, 14.0, "muted").centered();
    let bw = pane::clamp(&b, 440, true);
    col.append(&bw);
    if !buttons.is_empty() {
        let r = row(8, buttons);
        r.set_halign(gtk::Align::Center);
        col.append(&r);
    }
    card(&col, 16)
}

// ---- buttons ---------------------------------------------------------------------------

pub fn set_name(w: &impl IsA<gtk::Accessible>, name: &str) {
    w.update_property(&[gtk::accessible::Property::Label(name)]);
}

fn button_label(s: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(s));
    l
}

/// The content of a button: title, or Row(8) of glyph (13) and title.
pub fn button_content(title: &str, icon: Option<G>) -> gtk::Widget {
    match icon {
        None => button_label(title).upcast(),
        Some(g) => {
            let r = hbox(8);
            // WinUI centres a button's content when the button is stretched.
            r.set_halign(gtk::Align::Center);
            let i = glyph(g, 13, None);
            i.set_valign(gtk::Align::Center);
            r.append(&i);
            let l = button_label(title);
            l.set_valign(gtk::Align::Center);
            r.append(&l);
            r.upcast()
        }
    }
}

/// Act(title, action, primary, icon).
pub fn act(title: &str, primary: bool, icon: Option<G>, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    b.set_child(Some(&button_content(title, icon)));
    set_name(&b, title);
    if primary {
        b.add_css_class("primary");
    }
    b.set_halign(gtk::Align::Start);
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| action());
    b
}

/// IconButton(glyph, name, action): tooltip and accessible name are `name`.
pub fn icon_button(g: G, name: &str, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    b.set_child(Some(&glyph(g, 13, None)));
    b.add_css_class("icon-button");
    b.set_tooltip_text(Some(name));
    set_name(&b, name);
    b.set_halign(gtk::Align::Start);
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| action());
    b
}

/// A small text button (copilot prompts, Discover "Try", possible names).
pub fn small_button(title: &str, tight: bool, icon: Option<G>, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    let c = button_content(title, icon);
    b.set_child(Some(&c));
    b.add_css_class(if tight { "small-chip-tight" } else { "small-chip" });
    set_name(&b, title);
    b.set_halign(gtk::Align::Start);
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| action());
    b
}

#[derive(Clone, Copy)]
pub struct TileColors {
    pub rest: &'static str,
    pub hover: &'static str,
    pub border: &'static str,
}

pub const SELECTED_SOFT: TileColors = TileColors { rest: "#2B1B17", hover: "#33201B", border: "#6A2A25" };
pub const SELECTED_CARD: TileColors = TileColors { rest: "#2B1B17", hover: "#2B1B17", border: "#C8302A" };
pub const OPEN_HIT: TileColors = TileColors { rest: "#2B1B17", hover: "#262019", border: "#6A2A25" };
pub const RAIL_OFF: TileColors = TileColors { rest: "#00000000", hover: "#1C1813", border: "#00000000" };

/// Tile(content, name, action, colours?): a full-width button acting as a selectable card.
pub fn tile(content: &impl IsA<gtk::Widget>, name: &str, colors: Option<TileColors>, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("tile");
    content.set_hexpand(true);
    b.set_child(Some(content));
    set_name(&b, name);
    if let Some(c) = colors {
        add_dyn(
            &b,
            &format!(
                "button&.tile {{ background-color: {r}; border-color: {bo}; }} button&.tile:hover {{ background-color: {h}; border-color: {bo}; }} button&.tile:active {{ background-color: {r}; border-color: {bo}; }}",
                r = css(c.rest),
                h = css(c.hover),
                bo = css(c.border)
            ),
        );
    }
    b.connect_clicked(move |_| action());
    b
}

/// Padding of a tile (default [14, 12, 14, 12]).
pub fn tile_pad(b: &gtk::Button, l: i32, t: i32, r: i32, bo: i32) {
    add_dyn(b, &format!("button&.tile {{ padding: {t}px {r}px {bo}px {l}px; }}"));
}

// ---- page furniture --------------------------------------------------------------------

/// Banner(image, content, min height).
pub fn banner(image: &str, content: &impl IsA<gtk::Widget>, min_height: i32) -> gtk::Box {
    let path = crate::shared::asset(image);
    let uri = glib::filename_to_uri(&path, None).map(|s| s.to_string()).unwrap_or_default();
    let stops: Vec<String> = match tok("/color/misc/bannerFade/stops") {
        serde_json::Value::Array(a) => a
            .iter()
            .map(|s| format!("{} {}%", css(s["color"].as_str().unwrap_or("#120E0A00")), (s["offset"].as_f64().unwrap_or(0.0) * 100.0).round()))
            .collect(),
        _ => vec![],
    };
    let b = vbox(0);
    add_dyn(
        &b,
        &format!(
            "& {{ border: 1px solid {edge}; border-radius: 8px; background-color: {bg}; background-image: linear-gradient(to right, {stops}), url(\"{uri}\"); background-size: 100% 100%, cover; background-position: center, right center; background-repeat: no-repeat; }}",
            edge = css("edge"),
            bg = css("#120E0A"),
            stops = stops.join(", "),
        ),
    );
    b.set_overflow(gtk::Overflow::Hidden);
    b.set_size_request(-1, min_height);
    content.set_valign(gtk::Align::Center);
    content.set_vexpand(true);
    pad(content, 26, 22, 26, 22);
    b.append(content);
    b
}

/// PageTitle(title, subtitle, actions…).
pub fn page_title(title: &str, subtitle: &str, actions: &[gtk::Widget]) -> gtk::Box {
    let left = column(4, &[display(title, 38.0, "ink").upcast(), text(subtitle, 14.0, "muted").upcast()]);
    let right = row(8, actions);
    right.set_valign(gtk::Align::End);
    for a in actions {
        a.set_valign(gtk::Align::End);
    }
    split(&left, &right, 12)
}

/// Sheet(children…): the scrolling page body. Registers itself as the page scroller.
pub fn sheet(kids: &[gtk::Widget]) -> gtk::ScrolledWindow {
    let col = column(18, kids);
    pad(&col, 28, 24, 28, 36);
    let c = pane::clamp(&col, 1320, true);
    let sw = gtk::ScrolledWindow::new();
    sw.set_hscrollbar_policy(gtk::PolicyType::Never);
    sw.set_vexpand(true);
    sw.set_hexpand(true);
    sw.set_child(Some(&c));
    crate::shell::set_page_scroller(&sw);
    sw
}

// ---- controls --------------------------------------------------------------------------

/// A progress bar 0..=max.
pub fn progress(value: f64, max: f64, edge_track: bool, name: &str) -> gtk::ProgressBar {
    let p = gtk::ProgressBar::new();
    p.set_fraction(if max > 0.0 { (value / max).clamp(0.0, 1.0) } else { 0.0 });
    if edge_track {
        p.add_css_class("edge-track");
    }
    set_name(&p, name);
    p.set_valign(gtk::Align::Center);
    p
}

pub fn spinner(size: i32) -> gtk::Spinner {
    let s = gtk::Spinner::new();
    s.set_size_request(size, size);
    s.set_spinning(true);
    s.set_valign(gtk::Align::Center);
    s
}

/// A header label above a control (WinUI Header), 8 apart.
pub fn with_header(header: &str, w: &impl IsA<gtk::Widget>) -> gtk::Box {
    let b = vbox(8);
    let h = text(header, 14.0, &tok_str("/components/textBox/header/color", "#FFFFFF"));
    b.append(&h);
    b.append(w);
    b
}

pub fn entry(placeholder: &str, name: &str) -> gtk::Entry {
    let e = gtk::Entry::new();
    e.set_placeholder_text(Some(placeholder));
    if !name.is_empty() {
        set_name(&e, name);
    }
    e.set_hexpand(true);
    e
}

/// A search box with a magnifier query button; submits on Enter or the magnifier.
pub fn search_box(placeholder: &str, name: &str, initial: &str, on_submit: impl Fn(String) + 'static) -> gtk::Entry {
    let e = entry(placeholder, name);
    e.set_text(initial);
    e.set_secondary_icon_name(Some(icon_name(G::Search)));
    e.set_secondary_icon_activatable(true);
    let f = Rc::new(on_submit);
    let f2 = f.clone();
    e.connect_activate(move |e| f(e.text().to_string()));
    e.connect_icon_release(move |e, _| f2(e.text().to_string()));
    e
}

/// A multi-line text box: returns the framed widget and the TextView.
pub fn textarea(placeholder: &str, min_height: i32, name: &str) -> (gtk::Widget, gtk::TextView) {
    let tv = gtk::TextView::new();
    tv.set_wrap_mode(gtk::WrapMode::WordChar);
    tv.set_accepts_tab(false);
    if !name.is_empty() {
        set_name(&tv, name);
    }
    let o = gtk::Overlay::new();
    o.set_child(Some(&tv));
    let ph = text(placeholder, 14.0, &tok_str("/components/textBox/placeholder", "#8F8672"));
    ph.set_can_target(false);
    ph.set_valign(gtk::Align::Start);
    pad(&ph, 11, 5, 6, 6);
    o.add_overlay(&ph);
    let buf = tv.buffer();
    let ph2 = ph.clone();
    let update = move |b: &gtk::TextBuffer| ph2.set_visible(b.char_count() == 0);
    update(&buf);
    buf.connect_changed(update);
    let frame = vbox(0);
    frame.add_css_class("textarea");
    frame.set_size_request(-1, min_height);
    tv.set_vexpand(true);
    frame.append(&o);
    o.set_vexpand(true);
    (frame.upcast(), tv)
}

pub fn buffer_text(tv: &gtk::TextView) -> String {
    let b = tv.buffer();
    b.text(&b.start_iter(), &b.end_iter(), false).to_string()
}

/// A combo box (drop-down list) with an accessible name; `on_change` gets the new index.
pub fn combo(items: &[String], selected: usize, min_width: i32, name: &str, on_change: impl Fn(usize) + 'static) -> gtk::DropDown {
    let refs: Vec<&str> = items.iter().map(|s| s.as_str()).collect();
    let d = gtk::DropDown::from_strings(&refs);
    d.set_selected(selected.min(items.len().saturating_sub(1)) as u32);
    if min_width > 0 {
        d.set_size_request(min_width, -1);
    }
    if !name.is_empty() {
        set_name(&d, name);
    }
    d.set_halign(gtk::Align::Start);
    d.set_valign(gtk::Align::Center);
    d.connect_selected_notify(move |d| on_change(d.selected() as usize));
    d
}

/// ToggleSwitch: optional header above; the switch with state text to the right (`On`/`Off`
/// by default, custom texts, or none).
pub fn toggle(header: Option<&str>, on: bool, texts: Option<(String, String)>, name: &str, on_change: impl Fn(bool) + 'static) -> (gtk::Box, gtk::Switch) {
    let sw = gtk::Switch::new();
    sw.set_active(on);
    sw.set_valign(gtk::Align::Center);
    let r = hbox(12);
    // WinUI's ToggleSwitch is 32 tall (6 above and below the 20-tall track), and keeps the 12-wide
    // gap after the track even with no On/Off text.
    r.set_margin_top(6);
    r.set_margin_bottom(6);
    if texts.is_none() {
        r.set_margin_end(12);
    }
    r.append(&sw);
    let state = texts.map(|(a, b)| {
        let l = text(if on { &a } else { &b }, 14.0, "ink").nowrap();
        r.append(&l);
        (l, a, b)
    });
    if !name.is_empty() {
        set_name(&sw, name);
    } else if let Some(h) = header {
        set_name(&sw, h);
    }
    let state = Rc::new(state);
    sw.connect_active_notify(move |s| {
        if let Some((l, a, b)) = state.as_ref() {
            l.set_text(if s.is_active() { a } else { b });
        }
        on_change(s.is_active());
    });
    let out = match header {
        Some(h) => with_header(h, &r),
        None => {
            let b = vbox(0);
            b.append(&r);
            b
        }
    };
    out.set_halign(gtk::Align::Start);
    (out, sw)
}

pub fn on_off() -> Option<(String, String)> {
    Some((crate::shared::t("common.on"), crate::shared::t("common.off")))
}

pub fn checkbox(label_text: &str, checked: bool, on_change: impl Fn(bool) + 'static) -> gtk::CheckButton {
    let c = gtk::CheckButton::with_label(label_text);
    c.set_active(checked);
    c.set_halign(gtk::Align::Start);
    c.connect_toggled(move |c| on_change(c.is_active()));
    c
}

pub enum MenuEntry {
    Item(String, Option<G>, Rc<dyn Fn()>),
    Separator,
}

pub fn menu_item(title: &str, icon: Option<G>, f: impl Fn() + 'static) -> MenuEntry {
    MenuEntry::Item(title.to_string(), icon, Rc::new(f))
}

/// A popover menu of entries, attached to `parent`.
pub fn menu_popover(entries: Vec<MenuEntry>) -> gtk::Popover {
    let pop = gtk::Popover::new();
    pop.set_has_arrow(false);
    let col = vbox(0);
    for e in entries {
        match e {
            MenuEntry::Item(title, icon, f) => {
                let b = gtk::Button::new();
                b.add_css_class("menu-item");
                let c = hbox(12);
                if let Some(g) = icon {
                    c.append(&glyph(g, 16, None));
                }
                let l = gtk::Label::new(Some(&title));
                l.set_xalign(0.0);
                c.append(&l);
                b.set_child(Some(&c));
                set_name(&b, &title);
                let p = pop.clone();
                b.connect_clicked(move |_| {
                    p.popdown();
                    let f = f.clone();
                    glib::idle_add_local_once(move || f());
                });
                col.append(&b);
            }
            MenuEntry::Separator => col.append(&gtk::Separator::new(gtk::Orientation::Horizontal)),
        }
    }
    pop.set_child(Some(&col));
    pop
}

/// DropDownButton: a normal button with a small chevron that opens a menu.
pub fn drop_down_button(title: &str, icon: Option<G>, entries: impl Fn() -> Vec<MenuEntry> + 'static) -> gtk::MenuButton {
    let mb = gtk::MenuButton::new();
    let c = hbox(8);
    if let Some(g) = icon {
        c.append(&glyph(g, 13, None));
    }
    c.append(&gtk::Label::new(Some(title)));
    let chev = glyph(G::ChevronDown, 8, None);
    c.append(&chev);
    mb.set_child(Some(&c));
    set_name(&mb, title);
    mb.set_halign(gtk::Align::Start);
    mb.set_valign(gtk::Align::Center);
    let entries = Rc::new(entries);
    mb.set_create_popup_func(move |mb| {
        mb.set_popover(Some(&menu_popover(entries())));
    });
    mb
}

/// Expander (restyled): header with a chevron on the right, content below.
pub fn expander(header: &impl IsA<gtk::Widget>, content: &impl IsA<gtk::Widget>, expanded: bool, name: &str, on_toggle: impl Fn(bool) + 'static) -> gtk::Box {
    let outer = vbox(0);
    let hb = gtk::Button::new();
    hb.add_css_class("expander-header");
    let row_ = hbox(0);
    header.set_hexpand(true);
    header.set_valign(gtk::Align::Center);
    row_.append(header);
    let chev = gtk::Image::from_icon_name(icon_name(if expanded { G::ChevronUp } else { G::ChevronDown }));
    chev.set_pixel_size(12);
    chev.set_size_request(32, 32);
    chev.set_margin_end(8);
    row_.append(&chev);
    hb.set_child(Some(&row_));
    if !name.is_empty() {
        set_name(&hb, name);
    }
    let rev = gtk::Revealer::new();
    // A hidden revealer only collapses along its transition's direction, so slide with no time.
    rev.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    rev.set_transition_duration(0);
    let cb = vbox(0);
    cb.add_css_class("expander-content");
    pad(content, 16, 16, 16, 16);
    cb.append(content);
    rev.set_child(Some(&cb));
    rev.set_reveal_child(expanded);
    if expanded {
        hb.add_css_class("open");
    }
    outer.append(&hb);
    outer.append(&rev);
    let on_toggle = Rc::new(on_toggle);
    hb.connect_clicked(move |b| {
        let open = !rev.reveals_child();
        rev.set_reveal_child(open);
        chev.set_icon_name(Some(icon_name(if open { G::ChevronUp } else { G::ChevronDown })));
        if open {
            b.add_css_class("open");
        } else {
            b.remove_css_class("open");
        }
        on_toggle(open);
    });
    outer
}

/// SelectorBar: a row of tabs with the underline indicator under the chosen one.
pub fn selector(tabs: &[(String, Option<G>)], chosen: usize, on_select: impl Fn(usize) + 'static) -> gtk::Box {
    let r = hbox(0);
    let on_select = Rc::new(on_select);
    for (i, (title, icon)) in tabs.iter().enumerate() {
        let b = gtk::Button::new();
        b.add_css_class("tab");
        let col = vbox(8);
        let c = hbox(8);
        if let Some(g) = icon {
            c.append(&glyph(*g, 16, None));
        }
        c.append(&gtk::Label::new(Some(title)));
        col.append(&c);
        let ind = vbox(0);
        ind.add_css_class("tab-indicator");
        ind.set_size_request(16, 3);
        ind.set_halign(gtk::Align::Center);
        ind.set_opacity(if i == chosen { 1.0 } else { 0.0 });
        col.append(&ind);
        b.set_child(Some(&col));
        if i == chosen {
            b.add_css_class("on");
        }
        set_name(&b, title);
        let f = on_select.clone();
        b.connect_clicked(move |_| f(i));
        r.append(&b);
    }
    r
}

/// Rounded bar segments drawn in a DrawingArea: [(fraction, colour)] from the left.
pub fn segment_bar(height: i32, radius: f64, track: &str, segments: Vec<(f64, String)>, marker: Option<(f64, String)>) -> gtk::DrawingArea {
    let da = gtk::DrawingArea::new();
    da.set_content_height(height);
    da.set_hexpand(true);
    let track = gdk_rgba(track);
    da.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let rr = radius.min(h / 2.0);
        rounded(cr, 0.0, 0.0, w, h, rr);
        cr.clip();
        cr.set_source_rgba(track.red() as f64, track.green() as f64, track.blue() as f64, track.alpha() as f64);
        cr.paint().ok();
        let mut x = 0.0;
        for (f, c) in &segments {
            let c = gdk_rgba(c);
            let sw = (f.clamp(0.0, 1.0)) * w;
            cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64);
            cr.rectangle(x, 0.0, sw, h);
            cr.fill().ok();
            x += sw;
        }
        if let Some((f, c)) = &marker {
            let c = gdk_rgba(c);
            cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64);
            cr.rectangle(0.0, 0.0, f.clamp(0.0, 1.0) * w, h);
            cr.fill().ok();
        }
    });
    da
}

pub fn rounded(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::PI;
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

/// Removes every child of a box.
pub fn clear_box(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

pub fn token_f(pointer: &str, fallback: f64) -> f64 {
    tok_f(pointer, fallback)
}
