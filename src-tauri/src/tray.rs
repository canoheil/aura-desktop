//! System-tray icon and menu. Aura has no taskbar button, so the tray is the app's control surface.

use crate::settings::{Settings, SCALES};
use tauri::{
    menu::{CheckMenuItem, MenuBuilder, MenuItem, SubmenuBuilder},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Wry,
};

pub const ID_TOGGLE: &str = "toggle";
pub const ID_CHAT: &str = "chat";
pub const ID_SETTINGS: &str = "settings";
pub const ID_ON_TOP: &str = "on_top";
pub const ID_RESET: &str = "reset_position";
pub const ID_QUIT: &str = "quit";
pub const SIZE_PREFIX: &str = "size:";

/// Handles kept so menu labels/checks can be updated later.
pub struct Tray {
    _icon: TrayIcon<Wry>,
    toggle: MenuItem<Wry>,
    sizes: Vec<CheckMenuItem<Wry>>,
    on_top: CheckMenuItem<Wry>,
}

fn size_label(scale: f64) -> String {
    let name = match scale {
        s if s < 0.9 => "Small",
        s if s < 1.1 => "Normal",
        s if s < 1.4 => "Large",
        _ => "Extra large",
    };
    format!("{name} ({}%)", (scale * 100.0).round())
}

/// Index into `SCALES` for a menu id like `size:2`.
pub fn parse_size_id(id: &str) -> Option<usize> {
    id.strip_prefix(SIZE_PREFIX)?.parse::<usize>().ok().filter(|&i| i < SCALES.len())
}

pub fn create(app: &AppHandle, settings: &Settings) -> tauri::Result<Tray> {
    let toggle = MenuItem::with_id(app, ID_TOGGLE, "Hide Aura", true, None::<&str>)?;
    let chat = MenuItem::with_id(app, ID_CHAT, format!("Chat ({})", crate::CHAT_SHORTCUT), true, None::<&str>)?;
    let settings_item = MenuItem::with_id(app, ID_SETTINGS, "Settings…", true, None::<&str>)?;
    let sizes = SCALES
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let checked = (settings.scale - s).abs() < 1e-6;
            CheckMenuItem::with_id(app, format!("{SIZE_PREFIX}{i}"), size_label(s), true, checked, None::<&str>)
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let mut size_menu = SubmenuBuilder::new(app, "Size");
    for item in &sizes {
        size_menu = size_menu.item(item);
    }
    let size_menu = size_menu.build()?;
    let on_top = CheckMenuItem::with_id(app, ID_ON_TOP, "Always on top", true, settings.always_on_top, None::<&str>)?;
    let reset = MenuItem::with_id(app, ID_RESET, "Reset position", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, ID_QUIT, "Quit Aura", true, None::<&str>)?;

    let menu = MenuBuilder::new(app)
        .item(&toggle)
        .item(&chat)
        .item(&settings_item)
        .separator()
        .item(&size_menu)
        .item(&on_top)
        .item(&reset)
        .separator()
        .item(&quit)
        .build()?;

    let mut builder = TrayIconBuilder::<Wry>::with_id("aura")
        .menu(&menu)
        .tooltip("Aura")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| crate::on_menu_event(app, event.id().0.as_str()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                crate::toggle_visibility(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let icon = builder.build(app)?;

    Ok(Tray { _icon: icon, toggle, sizes, on_top })
}

impl Tray {
    pub fn set_visible(&self, visible: bool) {
        crate::log_err("tray label", self.toggle.set_text(if visible { "Hide Aura" } else { "Show Aura" }));
    }

    /// Radio behaviour: exactly the matching size is checked (the OS toggles the clicked item on its own).
    pub fn set_scale(&self, scale: f64) {
        for (item, &s) in self.sizes.iter().zip(SCALES.iter()) {
            crate::log_err("tray size check", item.set_checked((scale - s).abs() < 1e-6));
        }
    }

    pub fn set_always_on_top(&self, on: bool) {
        crate::log_err("tray on-top check", self.on_top.set_checked(on));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_ids_roundtrip_and_reject_garbage() {
        assert_eq!(parse_size_id("size:0"), Some(0));
        assert_eq!(parse_size_id(&format!("{SIZE_PREFIX}{}", SCALES.len() - 1)), Some(SCALES.len() - 1));
        assert_eq!(parse_size_id(&format!("{SIZE_PREFIX}{}", SCALES.len())), None);
        assert_eq!(parse_size_id("size:-1"), None);
        assert_eq!(parse_size_id("size:"), None);
        assert_eq!(parse_size_id("quit"), None);
    }

    #[test]
    fn size_labels() {
        assert_eq!(size_label(0.75), "Small (75%)");
        assert_eq!(size_label(1.0), "Normal (100%)");
        assert_eq!(size_label(1.25), "Large (125%)");
        assert_eq!(size_label(1.5), "Extra large (150%)");
    }
}
