// Window layout in logical px at scale 1. Keep in sync with src-tauri/src/window.rs (BASE_WIDTH/BASE_HEIGHT).
//
//   ┌──────────────── BASE_WIDTH ────────────────┐
//   │  bubble area (phase 2)   │   character box  │ BASE_HEIGHT
//   │                          │        ◯ halo    │
//   │                          │       /|\        │
//   │                          │        ●  feet   │
//   └──────────────────────────┴──────────────────┘

export const BASE_WIDTH = 640;
export const BASE_HEIGHT = 520;

/** Feet point measured from the window's bottom-right corner. */
export const FEET_FROM_RIGHT = 150;
export const FEET_FROM_BOTTOM = 14;

/** Halo center relative to the feet anchor, in sprite px (head center of idle f0 ≈ (137, 34); anchor (140, 451)). */
export const HALO_OFFSET = { x: -3, y: -417 } as const;
export const HALO_RADIUS = 46;

/** Visible body height in sprite px (feet 451 → hair top ≈ 5). The top 18% counts as "head" for clicks. */
export const BODY_HEIGHT = 446;
export const HEAD_FRACTION = 0.18;

export const MIN_SCALE = 0.5;
export const MAX_SCALE = 2;
