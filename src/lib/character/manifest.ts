// Sprite manifest (public/sprites/aura/manifest.json), produced by tools/stabilize_sprites.py from the raw
// frames in assets/sprites/aura. Schema: docs/SPRITES.md. The code never hardcodes frame names.
//
// v2 = stabilized: every frame (and the rest rig) shares ONE canvas and anchor, so the renderer can draw
// them all through the same deformable mesh and crossfade between any two of them pixel-exactly.

export const MANIFEST_SCHEMA = 'aura.sprites.v2';

/** Pseudo-action name the Director uses for the rest pose (rest/base.png). Never a real action. */
export const REST_ACTION = '@rest';

export type ActionMode = 'face' | 'motion';

export interface ActionDef {
  /** Frame paths relative to the manifest's directory. */
  frames: string[];
  /** Per-frame display time. Same length as `frames`. */
  durations_ms: number[];
  /** Sum of durations (recomputed on parse; the file value is informational). */
  total_ms: number;
  /** True if the last frame flows back into frame 0 (seamless cycle). */
  loop: boolean;
  /** Frame canvas size [w, h] in px. */
  canvas: [number, number];
  /** Feet anchor [x, y] in frame px. Frames of different actions are aligned on this point. */
  anchor: [number, number];
  /** 'face': only the face changes between frames; 'motion': a body part moves too (wave). Informational. */
  mode: ActionMode;
  /** Cross-dissolve between consecutive frames of this clip, in ms. 0 (default) = plain frame steps. Used by
   *  slow face loops (listening, thinking), where a hard step every ~0.6 s reads as a twitch. */
  blend_ms: number;
}

export interface RestDef {
  /** Clean rest pose; the renderer animates it in code (breath, sway, blink). */
  base: string;
  /** Closed-eyes overlay, same canvas, transparent outside the eyes. null = no blinking. */
  blink: string | null;
  canvas: [number, number];
  anchor: [number, number];
}

export interface SpriteManifest {
  schema: typeof MANIFEST_SCHEMA;
  character: string;
  rest: RestDef;
  actions: Record<string, ActionDef>;
}

export class ManifestError extends Error {
  constructor(message: string) {
    super(`sprite manifest: ${message}`);
    this.name = 'ManifestError';
  }
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const isPair = (v: unknown): v is [number, number] =>
  Array.isArray(v) && v.length === 2 && v.every((n) => typeof n === 'number' && Number.isFinite(n));
const samePair = (a: [number, number], b: [number, number]) => a[0] === b[0] && a[1] === b[1];
const isPath = (v: unknown): v is string => typeof v === 'string' && v.length > 0;

/** Validates untrusted JSON and returns a normalized manifest. Throws ManifestError with a precise reason. */
export function parseManifest(json: unknown): SpriteManifest {
  if (!isObj(json)) throw new ManifestError('not an object');
  if (json.schema !== MANIFEST_SCHEMA) throw new ManifestError(`unsupported schema "${String(json.schema)}"`);
  if (!isObj(json.actions) || Object.keys(json.actions).length === 0) throw new ManifestError('no actions');

  const rest = json.rest;
  if (!isObj(rest)) throw new ManifestError('rest must be an object');
  if (!isPath(rest.base)) throw new ManifestError('rest.base must be a path');
  if (rest.blink !== undefined && rest.blink !== null && !isPath(rest.blink)) throw new ManifestError('rest.blink must be a path or null');
  if (!isPair(rest.canvas) || rest.canvas[0] <= 0 || rest.canvas[1] <= 0) throw new ManifestError('rest: bad canvas');
  if (!isPair(rest.anchor)) throw new ManifestError('rest: bad anchor');
  const restDef: RestDef = { base: rest.base, blink: isPath(rest.blink) ? rest.blink : null, canvas: rest.canvas, anchor: rest.anchor };

  const actions: Record<string, ActionDef> = {};
  for (const [name, raw] of Object.entries(json.actions)) {
    if (!isObj(raw)) throw new ManifestError(`action "${name}" is not an object`);
    if (name === REST_ACTION) throw new ManifestError(`action name "${name}" is reserved`);
    const { frames, durations_ms, loop, canvas, anchor, mode, blend_ms } = raw;
    if (!Array.isArray(frames) || frames.length === 0 || !frames.every((f) => typeof f === 'string' && f.length > 0))
      throw new ManifestError(`action "${name}": frames must be a non-empty string array`);
    if (
      !Array.isArray(durations_ms) ||
      durations_ms.length !== frames.length ||
      !durations_ms.every((d) => typeof d === 'number' && Number.isFinite(d) && d > 0)
    )
      throw new ManifestError(`action "${name}": durations_ms must have one positive number per frame`);
    if (typeof loop !== 'boolean') throw new ManifestError(`action "${name}": loop must be boolean`);
    if (!isPair(canvas) || canvas[0] <= 0 || canvas[1] <= 0) throw new ManifestError(`action "${name}": bad canvas`);
    if (!isPair(anchor)) throw new ManifestError(`action "${name}": bad anchor`);
    // The renderer draws everything through one shared mesh: a mismatch would shift or stretch the frame.
    if (!samePair(canvas, restDef.canvas) || !samePair(anchor, restDef.anchor))
      throw new ManifestError(`action "${name}": canvas/anchor differ from rest (re-run tools/stabilize_sprites.py)`);
    if (mode !== undefined && mode !== 'face' && mode !== 'motion') throw new ManifestError(`action "${name}": bad mode`);
    if (blend_ms !== undefined && !(typeof blend_ms === 'number' && Number.isFinite(blend_ms) && blend_ms >= 0))
      throw new ManifestError(`action "${name}": blend_ms must be a non-negative number`);
    actions[name] = {
      frames: frames as string[],
      durations_ms: durations_ms as number[],
      total_ms: (durations_ms as number[]).reduce((a, b) => a + b, 0),
      loop,
      canvas,
      anchor,
      mode: mode === 'motion' ? 'motion' : 'face',
      blend_ms: (blend_ms as number | undefined) ?? 0,
    };
  }

  return {
    schema: MANIFEST_SCHEMA,
    character: typeof json.character === 'string' ? json.character : 'unknown',
    rest: restDef,
    actions,
  };
}

export interface FramePosition {
  /** Frame index to display. */
  frame: number;
  /** How many full cycles have completed (loop playback). */
  cycle: number;
  /** One-shot playback only: true once the last frame's time has elapsed. */
  done: boolean;
}

/**
 * Which frame is visible `elapsedMs` after playback started.
 * loop=true wraps forever; loop=false stops on the last frame and reports done.
 */
export function frameAt(def: Pick<ActionDef, 'durations_ms' | 'total_ms'>, elapsedMs: number, loop: boolean): FramePosition {
  const total = def.total_ms;
  const last = def.durations_ms.length - 1;
  const t = Math.max(0, elapsedMs);
  if (!loop && t >= total) return { frame: last, cycle: 1, done: true };
  const cycle = Math.floor(t / total);
  let rem = t - cycle * total;
  for (let i = 0; i <= last; i++) {
    rem -= def.durations_ms[i];
    if (rem < 0) return { frame: i, cycle, done: false };
  }
  return { frame: last, cycle, done: false }; // float edge case
}

/** Fetches and validates a manifest. Returns it with the base URL frames are relative to. */
export async function loadManifest(url: string): Promise<{ manifest: SpriteManifest; baseUrl: string }> {
  const res = await fetch(url);
  if (!res.ok) throw new ManifestError(`HTTP ${res.status} loading ${url}`);
  const manifest = parseManifest(await res.json());
  const baseUrl = url.slice(0, url.lastIndexOf('/') + 1);
  return { manifest, baseUrl };
}
