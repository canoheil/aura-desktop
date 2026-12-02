//! Pure window-geometry math (no Tauri types) so it can be unit-tested anywhere.
//! Keep in sync with src/lib/character/layout.ts.

/// Window size in logical px at scale 1.
pub const BASE_WIDTH: f64 = 640.0;
pub const BASE_HEIGHT: f64 = 520.0;
/// The character's body center, as a fraction of the window (feet at 150px from the right, ~240px up).
const CHARACTER_CENTER_X: f64 = 1.0 - 150.0 / BASE_WIDTH;
const CHARACTER_CENTER_Y: f64 = 1.0 - 240.0 / BASE_HEIGHT;

/// Axis-aligned rectangle in physical px.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub fn contains(&self, px: i64, py: i64) -> bool {
        let (x, y) = (i64::from(self.x), i64::from(self.y));
        (x..x + i64::from(self.w)).contains(&px) && (y..y + i64::from(self.h)).contains(&py)
    }
}

/// Window size in logical px for a user scale.
pub fn logical_size(scale: f64) -> (f64, f64) {
    (BASE_WIDTH * scale, BASE_HEIGHT * scale)
}

/// Window size in physical px for a user scale on a monitor with `scale_factor` (DPI).
pub fn physical_size(scale: f64, scale_factor: f64) -> (u32, u32) {
    let (w, h) = logical_size(scale);
    ((w * scale_factor).round() as u32, (h * scale_factor).round() as u32)
}

/// Bottom-right corner of the work area (above the taskbar): Aura stands on the taskbar.
pub fn default_position(work_area: Rect, size: (u32, u32)) -> (i32, i32) {
    let x = i64::from(work_area.x) + i64::from(work_area.w) - i64::from(size.0);
    let y = i64::from(work_area.y) + i64::from(work_area.h) - i64::from(size.1);
    (clamp_i32(x), clamp_i32(y))
}

/// New top-left so the bottom-right corner (and therefore Aura's feet) stays put when resizing.
pub fn anchor_bottom_right(pos: (i32, i32), old: (u32, u32), new: (u32, u32)) -> (i32, i32) {
    let x = i64::from(pos.0) + i64::from(old.0) - i64::from(new.0);
    let y = i64::from(pos.1) + i64::from(old.1) - i64::from(new.1);
    (clamp_i32(x), clamp_i32(y))
}

/// Is the character's body center on some monitor? (A saved position from a now-disconnected monitor is not.)
pub fn is_on_screen(pos: (i32, i32), size: (u32, u32), monitors: &[Rect]) -> bool {
    let cx = i64::from(pos.0) + (f64::from(size.0) * CHARACTER_CENTER_X) as i64;
    let cy = i64::from(pos.1) + (f64::from(size.1) * CHARACTER_CENTER_Y) as i64;
    monitors.iter().any(|m| m.contains(cx, cy))
}

fn clamp_i32(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    const FHD: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    // 1920×1080 with a 48px taskbar at the bottom.
    const FHD_WORK: Rect = Rect { x: 0, y: 0, w: 1920, h: 1032 };

    #[test]
    fn sizes_scale_with_user_scale_and_dpi() {
        assert_eq!(logical_size(1.0), (640.0, 520.0));
        assert_eq!(physical_size(1.0, 1.0), (640, 520));
        assert_eq!(physical_size(1.25, 1.5), (1200, 975));
        assert_eq!(physical_size(0.75, 1.25), (600, 488)); // 487.5 rounds up
    }

    #[test]
    fn default_position_sits_on_the_taskbar_bottom_right() {
        assert_eq!(default_position(FHD_WORK, (640, 520)), (1280, 512));
        // Secondary monitor left of the primary (negative coordinates).
        let left = Rect { x: -2560, y: 0, w: 2560, h: 1400 };
        assert_eq!(default_position(left, (640, 520)), (-640, 880));
    }

    #[test]
    fn resizing_keeps_the_feet_in_place() {
        let pos = (1280, 512);
        let new = anchor_bottom_right(pos, (640, 520), (960, 780));
        assert_eq!(new, (960, 252));
        assert_eq!(new.0 + 960, pos.0 + 640);
        assert_eq!(new.1 + 780, pos.1 + 520);
    }

    #[test]
    fn on_screen_check_uses_the_character_not_the_window_corner() {
        let size = (640, 520);
        assert!(is_on_screen((1280, 512), size, &[FHD]));
        // Window hangs off the left edge, but Aura (right part of the window) is still visible.
        assert!(is_on_screen((-400, 300), size, &[FHD]));
        // Aura herself is off-screen to the right.
        assert!(!is_on_screen((1500, 300), size, &[FHD]));
        // Saved on a monitor that is no longer connected.
        assert!(!is_on_screen((-1800, 300), size, &[FHD]));
        assert!(!is_on_screen((0, 0), size, &[]));
    }

    #[test]
    fn rect_contains_is_half_open() {
        assert!(FHD.contains(0, 0));
        assert!(FHD.contains(1919, 1079));
        assert!(!FHD.contains(1920, 0));
        assert!(!FHD.contains(0, -1));
    }

    #[test]
    fn extreme_values_do_not_overflow() {
        assert_eq!(anchor_bottom_right((i32::MIN, 0), (0, 0), (10, 0)).0, i32::MIN);
        assert_eq!(default_position(Rect { x: i32::MAX, y: 0, w: u32::MAX, h: 0 }, (0, 0)).0, i32::MAX);
    }
}
