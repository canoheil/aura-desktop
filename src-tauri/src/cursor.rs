//! Cursor polling for pixel-accurate click-through.
//!
//! While the window ignores the mouse (`set_ignore_cursor_events(true)`), the webview gets no pointer
//! events at all, so it can't know when the cursor reaches Aura. This thread sends the cursor position
//! (relative to the window, logical px) ~30×/s while it is over the window; the frontend tests it against
//! the current frame's alpha mask and turns click-through off/on via `set_click_through`.

use crate::events::{CursorPayload, EVENT_CURSOR};
use crate::MAIN_WINDOW;
use std::{thread, time::Duration};
use tauri::{AppHandle, Emitter, Manager};

const INTERVAL: Duration = Duration::from_millis(33);
const HIDDEN_INTERVAL: Duration = Duration::from_millis(250);

pub fn spawn(app: AppHandle) {
    let spawned = thread::Builder::new().name("aura-cursor".into()).spawn(move || {
        let mut was_inside = false;
        loop {
            let Some(win) = app.get_webview_window(MAIN_WINDOW) else { return }; // window closed → app is exiting
            if !win.is_visible().unwrap_or(false) {
                was_inside = false;
                thread::sleep(HIDDEN_INTERVAL);
                continue;
            }
            if let (Ok(c), Ok(p), Ok(s), Ok(f)) =
                (app.cursor_position(), win.inner_position(), win.inner_size(), win.scale_factor())
            {
                let x = (c.x - f64::from(p.x)) / f;
                let y = (c.y - f64::from(p.y)) / f;
                let inside = (0.0..f64::from(s.width) / f).contains(&x) && (0.0..f64::from(s.height) / f).contains(&y);
                // Stream while inside; send exactly one `inside: false` on leaving.
                if inside || was_inside {
                    crate::log_err("cursor event", app.emit_to(MAIN_WINDOW, EVENT_CURSOR, CursorPayload { x, y, inside }));
                }
                was_inside = inside;
            }
            thread::sleep(INTERVAL);
        }
    });
    crate::log_err("spawn cursor thread", spawned);
}
