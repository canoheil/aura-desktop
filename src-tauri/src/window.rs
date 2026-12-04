//! Placement and sizing of the character window.

use crate::geometry::{self, Rect};
use crate::settings::Settings;
use tauri::{LogicalSize, PhysicalPosition, PhysicalSize, WebviewWindow};

fn monitor_rects(win: &WebviewWindow) -> tauri::Result<Vec<Rect>> {
    Ok(win
        .available_monitors()?
        .iter()
        .map(|m| Rect { x: m.position().x, y: m.position().y, w: m.size().width, h: m.size().height })
        .collect())
}

/// Size + position before the window is first shown: the saved spot if still on a monitor, else the default corner.
pub fn apply_initial(win: &WebviewWindow, settings: &Settings) -> tauri::Result<()> {
    let (w, h) = geometry::logical_size(settings.scale);
    win.set_size(LogicalSize::new(w, h))?;
    win.set_always_on_top(settings.always_on_top)?;

    if let Some(p) = settings.position {
        let scale_factor = match win.monitor_from_point(f64::from(p.x), f64::from(p.y))? {
            Some(m) => m.scale_factor(),
            None => win.scale_factor()?,
        };
        let size = geometry::physical_size(settings.scale, scale_factor);
        if geometry::is_on_screen((p.x, p.y), size, &monitor_rects(win)?) {
            return win.set_position(PhysicalPosition::new(p.x, p.y));
        }
    }
    move_to_default(win, settings.scale)
}

/// Bottom-right of the primary monitor's work area, standing on the taskbar.
pub fn move_to_default(win: &WebviewWindow, scale: f64) -> tauri::Result<()> {
    let monitor = match win.primary_monitor()? {
        Some(m) => m,
        None => match win.current_monitor()? {
            Some(m) => m,
            None => return Ok(()), // headless / no monitor info: leave the OS default
        },
    };
    let wa = monitor.work_area();
    let work = Rect { x: wa.position.x, y: wa.position.y, w: wa.size.width, h: wa.size.height };
    let size = geometry::physical_size(scale, monitor.scale_factor());
    win.set_size(PhysicalSize::new(size.0, size.1))?;
    let (x, y) = geometry::default_position(work, size);
    win.set_position(PhysicalPosition::new(x, y))
}

/// Resize for a new user scale, keeping Aura's feet where they are.
pub fn resize_for_scale(win: &WebviewWindow, scale: f64) -> tauri::Result<()> {
    let pos = win.outer_position()?;
    let old = win.outer_size()?;
    let new = geometry::physical_size(scale, win.scale_factor()?);
    let (x, y) = geometry::anchor_bottom_right((pos.x, pos.y), (old.width, old.height), new);
    win.set_size(PhysicalSize::new(new.0, new.1))?;
    win.set_position(PhysicalPosition::new(x, y))
}
