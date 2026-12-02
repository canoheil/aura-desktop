// Sprite manifest (public/sprites/aura/manifest.json), produced by tools/import_sprites.py.
// Schema: docs/SPRITES.md. The code never hardcodes frame names; everything comes from here.

export const MANIFEST_SCHEMA = 'aura.sprites.v1';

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
}

export interface SpriteManifest {
  schema: typeof MANIFEST_SCHEMA;
  character: string;
  rest: { action: string; frame: number };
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

/** Validates untrusted JSON and returns a normalized manifest. Throws ManifestError with a precise reason. */
export function parseManifest(json: unknown): SpriteManifest {
  if (!isObj(json)) throw new ManifestError('not an object');
  if (json.schema !== MANIFEST_SCHEMA) throw new ManifestError(`unsupported schema "${String(json.schema)}"`);
  if (!isObj(json.actions) || Object.keys(json.actions).length === 0) throw new ManifestError('no actions');

  const actions: Record<string, ActionDef> = {};
  for (const [name, raw] of Object.entries(json.actions)) {
    if (!isObj(raw)) throw new ManifestError(`action "${name}" is not an object`);
    const { frames, durations_ms, loop, canvas, anchor } = raw;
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
    actions[name] = {
      frames: frames as string[],
      durations_ms: durations_ms as number[],
      total_ms: (durations_ms as number[]).reduce((a, b) => a + b, 0),
      loop,
      canvas,
      anchor,
    };
  }

  const rest = json.rest;
  if (!isObj(rest) || typeof rest.action !== 'string' || typeof rest.frame !== 'number')
    throw new ManifestError('rest must be { action, frame }');
  const restAction = actions[rest.action];
  if (!restAction) throw new ManifestError(`rest action "${rest.action}" does not exist`);
  if (!Number.isInteger(rest.frame) || rest.frame < 0 || rest.frame >= restAction.frames.length)
    throw new ManifestError(`rest frame ${rest.frame} out of range`);

  return {
    schema: MANIFEST_SCHEMA,
    character: typeof json.character === 'string' ? json.character : 'unknown',
    rest: { action: rest.action, frame: rest.frame },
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
