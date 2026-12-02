// PixiJS v8 sprite renderer for Aura (docs/ARCHITECTURE.md: SpriteRenderer).
// Owns textures + alpha masks, draws the current frame with code-driven ambient motion and the halo,
// and answers pixel hit tests for click-through. Timing decisions live in Director.

// Tauri's CSP forbids eval; this swaps Pixi's generated shader/uniform code for eval-free versions.
import 'pixi.js/unsafe-eval';
import { Application, Container, ImageSource, Sprite, Texture } from 'pixi.js';
import { ambientAt } from './ambient';
import { Director, type DirectorOutput } from './Director';
import { Halo, type HaloState } from './halo';
import { buildMask, maskHit, type AlphaMask } from './hitmask';
import {
  BODY_HEIGHT,
  FEET_FROM_BOTTOM,
  FEET_FROM_RIGHT,
  HALO_OFFSET,
  HEAD_FRACTION,
  MAX_SCALE,
  MIN_SCALE,
} from './layout';
import { loadManifest, type ActionDef, type SpriteManifest } from './manifest';

export interface RendererOptions {
  manifestUrl: string;
  scale?: number;
  /** Frame-rate cap. Sprites run at ≤12 fps, so 30 is plenty for smooth breathing/crossfades. */
  maxFps?: number;
}

interface LoadedFrame {
  texture: Texture;
  mask: AlphaMask;
}

interface Shown {
  action: string;
  frame: number;
}

export class SpriteRenderer implements DirectorOutput {
  readonly director: Director;
  readonly halo = new Halo();

  private readonly root = new Container(); // at the feet point; floats; scaled by user scale
  private readonly body = new Container(); // breath scale, pivot = feet
  private readonly front = new Sprite(); // current frame
  private readonly back = new Sprite(); // previous frame, fading out on crossfade
  private readonly frames = new Map<string, LoadedFrame[]>();
  private current: Shown;
  private fading: { from: Shown; startedAt: number; ms: number } | null = null;
  private scale: number;
  private ambient = { breathScale: 1, floatY: 0 };
  private lastTick = performance.now();
  private destroyed = false;
  private fpsWindowStart = performance.now();
  private fpsFrames = 0;
  private measuredFps = 0;

  private constructor(
    private readonly app: Application,
    private readonly manifest: SpriteManifest,
    private readonly baseUrl: string,
    opts: RendererOptions,
  ) {
    this.scale = clampScale(opts.scale ?? 1);
    this.current = { ...manifest.rest };
    this.body.addChild(this.front, this.back);
    this.root.addChild(this.halo.view, this.body);
    this.halo.view.position.set(HALO_OFFSET.x, HALO_OFFSET.y);
    app.stage.addChild(this.root);

    this.director = new Director(
      {
        actions: manifest.actions,
        rest: manifest.rest,
        isReady: (a) => this.frames.has(a),
      },
      this,
    );
    app.ticker.maxFPS = opts.maxFps ?? 30;
    app.ticker.add(this.tick);
    this.layout();
  }

  /** Loads the manifest, the rest action (blocking) and then every other action in the background. */
  static async create(parent: HTMLElement, opts: RendererOptions): Promise<SpriteRenderer> {
    const { manifest, baseUrl } = await loadManifest(opts.manifestUrl);
    const app = new Application();
    await app.init({
      resizeTo: parent,
      backgroundAlpha: 0,
      antialias: true,
      autoDensity: true,
      resolution: window.devicePixelRatio || 1,
      preference: 'webgl',
      powerPreference: 'low-power',
    });
    app.canvas.style.display = 'block';
    parent.appendChild(app.canvas);

    const r = new SpriteRenderer(app, manifest, baseUrl, opts);
    await r.loadAction(manifest.rest.action);
    r.director.start(performance.now());
    void r.loadRemaining();
    return r;
  }

  // ─────────────────────────── DirectorOutput ───────────────────────────

  show(action: string, frame: number): void {
    this.current = { action, frame };
    this.applyFrame(this.front, this.current);
  }

  crossfade(action: string, frame: number, ms: number): void {
    // Old image on top fading out over the new one: no opacity dip mid-fade.
    this.fading = { from: { ...this.current }, startedAt: performance.now(), ms };
    this.applyFrame(this.back, this.fading.from);
    this.back.alpha = 1;
    this.back.visible = true;
    this.show(action, frame);
  }

  // ─────────────────────────── public API ───────────────────────────

  get actions(): string[] {
    return Object.keys(this.manifest.actions);
  }

  isLoaded(action: string): boolean {
    return this.frames.has(action);
  }

  setHalo(state: HaloState): void {
    this.halo.setState(state);
  }

  setScale(scale: number): void {
    this.scale = clampScale(scale);
    this.layout();
  }

  getScale(): number {
    return this.scale;
  }

  setFrameRate(fps: number): void {
    this.app.ticker.maxFPS = fps;
  }

  /** Frames actually rendered per second (Pixi's `ticker.FPS` reports the rAF rate and ignores `maxFPS`). */
  get fps(): number {
    return this.measuredFps;
  }

  /** Stops rendering entirely (window hidden) and freezes the Director. */
  setPaused(paused: boolean): void {
    const now = performance.now();
    this.director.setPaused(paused, now);
    if (paused) this.app.ticker.stop();
    else {
      this.lastTick = now;
      this.app.ticker.start();
    }
  }

  /** Is the character opaque at this point (CSS px relative to the canvas)? */
  isOpaqueAt(x: number, y: number): boolean {
    return this.hitFrame(x, y) !== null;
  }

  hitRegion(x: number, y: number): 'head' | 'body' | null {
    const fy = this.hitFrame(x, y);
    if (fy === null) return null;
    const anchorY = this.def(this.current.action).anchor[1];
    return fy < anchorY - BODY_HEIGHT * (1 - HEAD_FRACTION) ? 'head' : 'body';
  }

  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    this.app.ticker.remove(this.tick);
    for (const list of this.frames.values()) for (const f of list) f.texture.destroy(true);
    this.frames.clear();
    this.app.destroy(true, { children: true });
  }

  // ─────────────────────────── internals ───────────────────────────

  private def(action: string): ActionDef {
    return this.manifest.actions[action];
  }

  private tick = (): void => {
    const now = performance.now();
    const dt = Math.min(100, now - this.lastTick);
    this.lastTick = now;
    this.fpsFrames++;
    if (now - this.fpsWindowStart >= 1000) {
      this.measuredFps = (this.fpsFrames * 1000) / (now - this.fpsWindowStart);
      this.fpsFrames = 0;
      this.fpsWindowStart = now;
    }

    this.director.update(now);

    const resting = this.director.snapshot(now).kind === 'rest';
    this.ambient = ambientAt(now, resting ? 1 : 0.5);
    this.body.scale.y = this.ambient.breathScale;
    this.layout();

    if (this.fading) {
      const t = (now - this.fading.startedAt) / this.fading.ms;
      if (t >= 1) {
        this.fading = null;
        this.back.visible = false;
      } else {
        this.back.alpha = 1 - t;
      }
    }
    this.halo.update(now, dt);
  };

  private layout(): void {
    const { width, height } = this.app.screen;
    this.root.scale.set(this.scale);
    this.root.position.set(width - FEET_FROM_RIGHT * this.scale, height - FEET_FROM_BOTTOM * this.scale + this.ambient.floatY * this.scale);
  }

  private applyFrame(sprite: Sprite, shown: Shown): void {
    const loaded = this.frames.get(shown.action)?.[shown.frame];
    if (!loaded) return;
    const [ax, ay] = this.def(shown.action).anchor;
    sprite.texture = loaded.texture;
    sprite.position.set(-ax, -ay); // align every action on its feet anchor
  }

  /** Frame-space Y of the hit (for head/body), or null if transparent. */
  private hitFrame(x: number, y: number): number | null {
    const lx = (x - this.root.x) / this.scale;
    const ly = (y - this.root.y) / this.scale / this.ambient.breathScale;
    const test = (s: Shown): number | null => {
      const loaded = this.frames.get(s.action)?.[s.frame];
      if (!loaded) return null;
      const [ax, ay] = this.def(s.action).anchor;
      const fx = lx + ax;
      const fy = ly + ay;
      return maskHit(loaded.mask, fx, fy) ? fy : null;
    };
    const hit = test(this.current);
    if (hit !== null || !this.fading) return hit;
    return test(this.fading.from);
  }

  private async loadAction(action: string): Promise<void> {
    if (this.frames.has(action)) return;
    const def = this.def(action);
    const loaded = await Promise.all(def.frames.map((f) => loadFrame(this.baseUrl + f)));
    if (this.destroyed) {
      for (const l of loaded) l.texture.destroy(true);
      return;
    }
    this.frames.set(action, loaded);
    if (action === this.current.action) this.applyFrame(this.front, this.current);
  }

  /** Sequential so the first frames on screen aren't starved by 80 parallel decodes. */
  private async loadRemaining(): Promise<void> {
    for (const action of this.actions) {
      if (this.destroyed) return;
      try {
        await this.loadAction(action);
      } catch (e) {
        console.error(`[aura] failed to load action "${action}"`, e);
      }
    }
  }
}

function clampScale(s: number): number {
  return Number.isFinite(s) ? Math.min(MAX_SCALE, Math.max(MIN_SCALE, s)) : 1;
}

async function loadFrame(url: string): Promise<LoadedFrame> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`HTTP ${res.status} loading ${url}`);
  // Straight (non-premultiplied) pixels: exact alpha for the mask; Pixi premultiplies on upload.
  const bitmap = await createImageBitmap(await res.blob(), { premultiplyAlpha: 'none', colorSpaceConversion: 'none' });
  const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) throw new Error('2D canvas unavailable');
  ctx.drawImage(bitmap, 0, 0);
  const mask = buildMask(ctx.getImageData(0, 0, bitmap.width, bitmap.height).data, bitmap.width, bitmap.height);
  const texture = new Texture({
    source: new ImageSource({
      resource: bitmap,
      alphaMode: 'premultiply-alpha-on-upload',
      autoGenerateMipmaps: true, // clean downscaling at 50–75% scale
      scaleMode: 'linear',
    }),
  });
  return { texture, mask };
}
