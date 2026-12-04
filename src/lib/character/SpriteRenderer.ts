// PixiJS v8 sprite renderer for Aura (docs/ARCHITECTURE.md: SpriteRenderer).
// Owns textures + alpha masks, draws the current frame with code-driven motion and the halo,
// and answers pixel hit tests for click-through. Timing decisions live in Director.
//
// Smoothness (docs/SPRITES.md "Rest rig" / "Transitions"):
//   - runs at the display refresh rate (no FPS cap: a capped ticker holds frames for uneven 1–3 vsyncs)
//   - every frame is drawn through ONE shared deformable mesh (rig.ts), so sway/swell never stop or jump
//   - clip changes are exact cross-dissolves: inside an isolated filter layer the old frame is drawn with
//     alpha 1−t and the new one ADDED with alpha t, i.e. (1−t)·A + t·B in premultiplied space. A plain
//     "old over new" fade would thicken every semi-transparent edge for the duration of the fade.

// Tauri's CSP forbids eval; this swaps Pixi's generated shader/uniform code for eval-free versions.
import 'pixi.js/unsafe-eval';
import { AlphaFilter, Application, Container, Mesh, MeshGeometry, Texture } from 'pixi.js';
import { ambientAt } from './ambient';
import { Director, type DirectorOutput } from './Director';
import { Halo, type HaloState } from './halo';
import { maskHit } from './hitmask';
import { loadFrame, type LoadedFrame } from './textures';
import {
  BODY_HEIGHT,
  FEET_FROM_BOTTOM,
  FEET_FROM_RIGHT,
  HALO_OFFSET,
  HEAD_FRACTION,
  MAX_SCALE,
  MIN_SCALE,
} from './layout';
import { loadManifest, REST_ACTION, type SpriteManifest } from './manifest';
import { Blinker, buildGrid, deformGrid, rigPoseAt, type Grid } from './rig';

export interface RendererOptions {
  manifestUrl: string;
  scale?: number;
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
  private readonly grid: Grid;
  private readonly geometry: MeshGeometry; // shared by all three meshes → identical deformation
  private readonly back: Mesh; // previous frame, fading out (only during a crossfade)
  private readonly front: Mesh; // current frame
  private readonly blink: Mesh; // closed-eyes overlay on the rest pose
  private readonly dissolve = new AlphaFilter({ alpha: 1, resolution: 'inherit', antialias: 'inherit' });
  private readonly anchor: [number, number];
  private readonly frames = new Map<string, LoadedFrame[]>(); // REST_ACTION → [rest base]
  private blinkTexture: Texture | null = null;
  private readonly blinker = new Blinker(performance.now());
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
    this.current = { action: REST_ACTION, frame: 0 };
    this.anchor = manifest.rest.anchor;
    const [w, h] = manifest.rest.canvas;
    this.grid = buildGrid(w, h, this.anchor);
    this.geometry = new MeshGeometry({ positions: this.grid.base.slice(), uvs: this.grid.uvs, indices: this.grid.indices });
    this.geometry.batchMode = 'batch'; // same batched shader path as sprites (premultiplied alpha, see textures.ts)
    const mesh = () => new Mesh({ geometry: this.geometry, texture: Texture.EMPTY });
    this.back = mesh();
    this.front = mesh();
    this.blink = mesh();
    this.back.visible = false;
    this.blink.visible = false;
    this.body.addChild(this.back, this.front, this.blink);
    this.root.addChild(this.halo.view, this.body);
    this.halo.view.position.set(HALO_OFFSET.x, HALO_OFFSET.y);
    app.stage.addChild(this.root);

    this.director = new Director(
      {
        actions: manifest.actions,
        rest: { action: REST_ACTION, frame: 0 },
        accentAction: 'idle',
        isReady: (a) => this.frames.has(a),
      },
      this,
    );
    app.ticker.maxFPS = 0; // uncapped = display refresh rate
    app.ticker.add(this.tick);
    this.layout();
  }

  /** Loads the manifest, the rest rig (blocking) and then every action in the background. */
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
    await r.loadRest();
    r.director.start(performance.now());
    void r.loadRemaining();
    return r;
  }

  // ─────────────────────────── DirectorOutput ───────────────────────────

  show(action: string, frame: number): void {
    if (action === REST_ACTION && this.current.action !== REST_ACTION) this.blinker.reset(performance.now());
    this.current = { action, frame };
    this.applyFrame(this.front, this.current);
  }

  crossfade(action: string, frame: number, ms: number): void {
    const now = performance.now();
    // Fading again mid-fade: keep whichever image is dominant on screen as the one fading out.
    const from = this.fading && (now - this.fading.startedAt) / this.fading.ms < 0.5 ? this.fading.from : { ...this.current };
    this.fading = { from, startedAt: now, ms: Math.max(1, ms) };
    this.applyFrame(this.back, from);
    this.show(action, frame);
    this.back.visible = true;
    this.front.blendMode = 'add';
    this.body.filters = [this.dissolve];
    this.blink.visible = false;
    this.setFade(0);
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

  /** Frames actually rendered per second. */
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
    return fy < this.anchor[1] - BODY_HEIGHT * (1 - HEAD_FRACTION) ? 'head' : 'body';
  }

  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    this.app.ticker.remove(this.tick);
    for (const list of this.frames.values()) for (const f of list) f.texture.destroy(true);
    this.frames.clear();
    this.blinkTexture?.destroy(true);
    this.blinkTexture = null;
    this.app.destroy(true, { children: true });
  }

  // ─────────────────────────── internals ───────────────────────────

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

    // Whole-body motion (same for every clip: the stabilized frames have no drawn body motion to fight).
    this.ambient = ambientAt(now);
    this.body.scale.y = this.ambient.breathScale;
    this.layout();

    // Hair sway + chest swell, written into the geometry all meshes share.
    deformGrid(this.grid, this.anchor, rigPoseAt(now), this.geometry.positions);
    this.geometry.attributes.aPosition.buffer.update();

    if (this.fading) {
      const t = (now - this.fading.startedAt) / this.fading.ms;
      if (t >= 1) this.endFade();
      else this.setFade(t);
    }

    // Blink only on the plain rest pose (action clips have their own eyes), never during a fade.
    const w = !this.fading && this.blinkTexture && this.current.action === REST_ACTION ? this.blinker.weightAt(now) : 0;
    this.blink.visible = w > 0;
    this.blink.alpha = w;

    this.halo.update(now, dt);
  };

  /** Smoothstep keeps the start and end of the dissolve soft (no visible "kick" at either end). */
  private setFade(t: number): void {
    const e = t * t * (3 - 2 * t);
    this.back.alpha = 1 - e;
    this.front.alpha = e;
  }

  private endFade(): void {
    this.fading = null;
    this.back.visible = false;
    this.front.alpha = 1;
    this.front.blendMode = 'normal';
    this.body.filters = null;
  }

  private layout(): void {
    const { width, height } = this.app.screen;
    this.root.scale.set(this.scale);
    this.root.position.set(width - FEET_FROM_RIGHT * this.scale, height - FEET_FROM_BOTTOM * this.scale + this.ambient.floatY * this.scale);
  }

  private applyFrame(mesh: Mesh, shown: Shown): void {
    const loaded = this.frames.get(shown.action)?.[shown.frame];
    if (loaded) mesh.texture = loaded.texture; // geometry is already anchor-relative (rig.buildGrid)
  }

  /** Frame-space Y of the hit (for head/body), or null if transparent. */
  private hitFrame(x: number, y: number): number | null {
    const lx = (x - this.root.x) / this.scale;
    const ly = (y - this.root.y) / this.scale / this.ambient.breathScale;
    const test = (s: Shown): number | null => {
      const loaded = this.frames.get(s.action)?.[s.frame];
      if (!loaded) return null;
      const fx = lx + this.anchor[0]; // the ≤2px rig deformation is ignored here
      const fy = ly + this.anchor[1];
      return maskHit(loaded.mask, fx, fy) ? fy : null;
    };
    const hit = test(this.current);
    if (hit !== null || !this.fading) return hit;
    return test(this.fading.from);
  }

  private async loadRest(): Promise<void> {
    const { base, blink } = this.manifest.rest;
    const [b, k] = await Promise.all([loadFrame(this.baseUrl + base), blink ? loadFrame(this.baseUrl + blink) : null]);
    if (this.destroyed) {
      b.texture.destroy(true);
      k?.texture.destroy(true);
      return;
    }
    this.frames.set(REST_ACTION, [b]);
    if (k) {
      this.blinkTexture = k.texture;
      this.blink.texture = k.texture;
    }
    if (this.current.action === REST_ACTION) this.applyFrame(this.front, this.current);
  }

  private async loadAction(action: string): Promise<void> {
    if (this.frames.has(action)) return;
    const def = this.manifest.actions[action];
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
