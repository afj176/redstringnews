//! Modal dialogs drawn inside the window (WinUI ContentDialog look, spec/ui.md 4.8): smoke over
//! the whole window, a dialog card with title and content, and equal-width buttons with the
//! default one in the accent style. Enter = default button, Escape = close button.

use crate::pane;
use crate::shared::t;
use crate::shell;
use crate::theme::*;
use futures_channel::oneshot;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
pub enum Default {
    Primary,
    Close,
}

pub struct Dialog {
    smoke: gtk::Box,
    pub primary: Option<gtk::Button>,
    pub close_button: gtk::Button,
    default: Default,
    tx: RefCell<Option<oneshot::Sender<bool>>>,
    rx: RefCell<Option<oneshot::Receiver<bool>>>,
    pub close_on_cancel: Cell<bool>,
    /// Called before closing with the primary button; return false to keep the dialog open.
    pub on_primary: RefCell<Option<Box<dyn Fn() -> bool>>>,
}

thread_local! {
    static OPEN: RefCell<Vec<Rc<Dialog>>> = const { RefCell::new(Vec::new()) };
}

pub fn new(title: &str, content: &impl IsA<gtk::Widget>, primary: Option<&str>, close: &str, default: Default, max_width: i32) -> Rc<Dialog> {
    let smoke = vbox(0);
    smoke.add_css_class("smoke");
    smoke.set_hexpand(true);
    smoke.set_vexpand(true);

    let dlg = vbox(0);
    dlg.add_css_class("dialog");
    dlg.set_overflow(gtk::Overflow::Hidden);

    let top = vbox(12);
    top.add_css_class("dialog-content");
    pad(&top, 24, 24, 24, 24);
    let title_l = text_in(title, Fam::Ui, 20.0, &crate::shared::tok_str("/components/dialog/title/color", "#FFFFFF"), 600);
    top.append(&title_l);
    let sw = gtk::ScrolledWindow::new();
    sw.set_hscrollbar_policy(gtk::PolicyType::Never);
    sw.set_propagate_natural_height(true);
    let win_h = shell::window().height().max(560);
    sw.set_max_content_height((win_h - 220).max(160));
    sw.set_child(Some(content));
    top.append(&sw);
    dlg.append(&top);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_homogeneous(true);
    pad(&buttons, 24, 24, 24, 24);
    let primary_b = primary.map(|p| {
        let b = gtk::Button::with_label(p);
        set_name(&b, p);
        b.set_hexpand(true);
        buttons.append(&b);
        b
    });
    let close_b = gtk::Button::with_label(close);
    set_name(&close_b, close);
    close_b.set_hexpand(true);
    buttons.append(&close_b);
    match default {
        Default::Primary => {
            if let Some(b) = &primary_b {
                b.add_css_class("accent");
            }
        }
        Default::Close => close_b.add_css_class("accent"),
    }
    dlg.append(&buttons);

    let sized = pane::clamp_min(&dlg, 320, max_width);
    sized.set_halign(gtk::Align::Center);
    sized.set_valign(gtk::Align::Center);
    sized.set_margin_start(24);
    sized.set_margin_end(24);
    smoke.append(&sized);
    sized.set_vexpand(true);

    let (tx, rx) = oneshot::channel();
    let d = Rc::new(Dialog {
        smoke,
        primary: primary_b.clone(),
        close_button: close_b.clone(),
        default,
        tx: RefCell::new(Some(tx)),
        rx: RefCell::new(Some(rx)),
        close_on_cancel: Cell::new(false),
        on_primary: RefCell::new(None),
    });
    if let Some(b) = &primary_b {
        let w = Rc::downgrade(&d);
        b.connect_clicked(move |_| {
            if let Some(d) = w.upgrade() {
                d.press_primary();
            }
        });
    }
    {
        let w = Rc::downgrade(&d);
        close_b.connect_clicked(move |_| {
            if let Some(d) = w.upgrade() {
                d.finish(false);
            }
        });
    }
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let w = Rc::downgrade(&d);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(d) = w.upgrade() else { return glib::Propagation::Proceed };
            match key {
                gdk::Key::Escape => {
                    d.finish(false);
                    glib::Propagation::Stop
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    let focus = gtk::prelude::GtkWindowExt::focus(&shell::window());
                    let skip = focus.as_ref().map(|f| f.is::<gtk::TextView>() || f.is::<gtk::Button>() || f.ancestor(gtk::DropDown::static_type()).is_some()).unwrap_or(false);
                    if skip {
                        return glib::Propagation::Proceed;
                    }
                    d.press_default();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
    }
    d.smoke.add_controller(keys);
    d
}

impl Dialog {
    fn press_primary(self: &Rc<Self>) {
        if let Some(b) = &self.primary {
            if !b.is_sensitive() {
                return;
            }
        }
        let ok = self.on_primary.borrow().as_ref().map(|f| f()).unwrap_or(true);
        if ok {
            self.finish(true);
        }
    }

    fn press_default(self: &Rc<Self>) {
        match self.default {
            Default::Primary if self.primary.is_some() => self.press_primary(),
            _ => self.finish(false),
        }
    }

    /// Closes the dialog with the given result (true = primary).
    pub fn finish(&self, primary: bool) {
        let tx = self.tx.borrow_mut().take();
        let Some(tx) = tx else { return };
        let _ = tx.send(primary);
        let layer = shell::dialog_layer();
        layer.remove_overlay(&self.smoke);
        OPEN.with(|o| o.borrow_mut().retain(|d| !std::ptr::eq(d.as_ref(), self)));
        let none_left = OPEN.with(|o| o.borrow().is_empty());
        if none_left {
            let base = shell::base_widget();
            base.set_can_focus(true);
            base.set_can_target(true);
        }
    }

    /// Shows the dialog and waits for it to close. True only for the primary button.
    pub async fn run(self: &Rc<Self>) -> bool {
        let layer = shell::dialog_layer();
        let base = shell::base_widget();
        base.set_can_focus(false);
        base.set_can_target(false);
        layer.add_overlay(&self.smoke);
        OPEN.with(|o| o.borrow_mut().push(self.clone()));
        // Focus the first control in the content, else the default button.
        let me = self.clone();
        glib::idle_add_local_once(move || {
            let content_focused = me.smoke.child_focus(gtk::DirectionType::TabForward);
            let focus_is_button = gtk::prelude::GtkWindowExt::focus(&shell::window()).map(|f| f.is::<gtk::Button>()).unwrap_or(true);
            if !content_focused || focus_is_button {
                match me.default {
                    Default::Primary => {
                        if let Some(b) = &me.primary {
                            b.grab_focus();
                        }
                    }
                    Default::Close => {
                        me.close_button.grab_focus();
                    }
                }
            }
        });
        let rx = self.rx.borrow_mut().take();
        match rx {
            Some(rx) => rx.await.unwrap_or(false),
            None => false,
        }
    }
}

/// Closes dialogs opened by a Work when that Work is cancelled.
pub fn close_for_cancel() {
    let list: Vec<Rc<Dialog>> = OPEN.with(|o| o.borrow().iter().filter(|d| d.close_on_cancel.get()).cloned().collect());
    for d in list {
        d.finish(false);
    }
}

/// Confirm(title, body, yes): the default (accent, Enter) button is Keep. True only for `yes`.
pub async fn confirm(title: &str, body: &str, yes: &str) -> bool {
    let b = text(body, 14.0, "soft");
    let d = new(title, &b, Some(yes), &t("shell.confirm.keep"), Default::Close, 548);
    d.run().await
}

/// The dialog helper: title, content (scrolls), primary, close `Cancel`, default primary.
pub fn dialog(title: &str, content: &impl IsA<gtk::Widget>, primary: &str) -> Rc<Dialog> {
    new(title, content, Some(primary), &t("common.cancel"), Default::Primary, 548)
}

/// AskText(title, header, text): returns the trimmed text, or empty when cancelled.
pub async fn ask_text(title: &str, header: &str, initial: &str) -> String {
    let e = gtk::Entry::new();
    e.set_text(initial);
    e.set_size_request(360, -1);
    set_name(&e, header);
    let content = with_header(header, &e);
    let d = new(title, &content, Some(&t("factDialog.ask.save")), &t("common.cancel"), Default::Primary, 548);
    let e2 = e.clone();
    glib::idle_add_local_once(move || {
        e2.grab_focus();
        e2.select_region(0, -1);
    });
    if d.run().await { e.text().trim().to_string() } else { String::new() }
}
