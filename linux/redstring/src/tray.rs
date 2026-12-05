//! The notification-area icon: a StatusNotifierItem with a com.canonical.dbusmenu menu
//! (spec/ui.md 4.13). The icon exists only while the window is hidden in the tray.

use crate::shared::t;
use crate::shell;
use gtk::glib;
use ksni::blocking::TrayMethods;

struct Item {
    tooltip: String,
    running: bool,
}

fn on_ui(f: impl FnOnce() + Send + 'static) {
    glib::MainContext::default().invoke(f);
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        "redstringnews".into()
    }

    fn title(&self) -> String {
        t("app.title")
    }

    fn icon_name(&self) -> String {
        "redstringnews".into()
    }

    fn icon_theme_path(&self) -> String {
        crate::shared::asset("icons").to_string_lossy().to_string()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: self.tooltip.clone(), ..Default::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        on_ui(shell::show_from_tray);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let mut items: Vec<ksni::MenuItem<Self>> = vec![StandardItem {
            label: t("tray.menu.open"),
            activate: Box::new(|_: &mut Self| on_ui(shell::show_from_tray)),
            ..Default::default()
        }
        .into()];
        if self.running {
            items.push(
                StandardItem {
                    label: t("tray.menu.stop"),
                    activate: Box::new(|_: &mut Self| on_ui(shell::cancel_work)),
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: t("tray.menu.quit"),
                activate: Box::new(|_: &mut Self| on_ui(shell::quit)),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

pub struct Tray {
    handle: ksni::blocking::Handle<Item>,
}

impl Tray {
    /// Adds the icon. None when no StatusNotifierWatcher/host is present: the caller then
    /// minimizes or closes normally (never hide a window that cannot be brought back).
    pub fn show(tooltip: &str) -> Option<Tray> {
        let item = Item { tooltip: tooltip.to_string(), running: shell::busy() };
        match item.spawn() {
            Ok(handle) => Some(Tray { handle }),
            Err(_) => None,
        }
    }

    pub fn set_tooltip(&self, s: &str) {
        let s = s.to_string();
        let running = shell::busy();
        self.handle.update(move |i: &mut Item| {
            i.tooltip = s;
            i.running = running;
        });
    }

    pub fn remove(self) {
        let _ = self.handle.shutdown();
    }
}
