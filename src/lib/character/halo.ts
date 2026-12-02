// Code-rendered halo behind Aura's head; color/behaviour follow her state (docs/CHARACTER.md: Halo).
import { Container, Graphics } from 'pixi.js';
import { HALO_RADIUS } from './layout';

export type HaloState = 'calm' | 'thinking' | 'speaking' | 'happy' | 'annoyed' | 'sleepy' | 'offline';

interface HaloStyle {
  color: number;
  /** Overall brightness 0..1. */
  intensity: number;
  /** Pulse cycles per second. */
  pulseHz: number;
  /** Sparkle orbit, revolutions per second. */
  spinHz: number;
  sparks: number;
  flicker?: boolean;
}

export const HALO_STYLES: Record<HaloState, HaloStyle> = {
  calm: { color: 0x9db8ff, intensity: 0.75, pulseHz: 0.25, spinHz: 0.02, sparks: 2 },
  thinking: { color: 0xa68bff, intensity: 0.9, pulseHz: 0.8, spinHz: 0.18, sparks: 4 },
  speaking: { color: 0xc9b8ff, intensity: 0.95, pulseHz: 0.5, spinHz: 0.05, sparks: 2 },
  happy: { color: 0xe0b8ff, intensity: 1, pulseHz: 0.4, spinHz: 0.08, sparks: 5 },
  annoyed: { color: 0x5a4fc8, intensity: 0.55, pulseHz: 1.6, spinHz: 0.01, sparks: 0 },
  sleepy: { color: 0x7f86b8, intensity: 0.35, pulseHz: 0.12, spinHz: 0.005, sparks: 1 },
  offline: { color: 0x8a8a99, intensity: 0.4, pulseHz: 0.1, spinHz: 0, sparks: 0, flicker: true },
};

const MAX_SPARKS = 5;
const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
function lerpColor(a: number, b: number, t: number): number {
  const r = lerp((a >> 16) & 255, (b >> 16) & 255, t);
  const g = lerp((a >> 8) & 255, (b >> 8) & 255, t);
  const bl = lerp(a & 255, b & 255, t);
  return (Math.round(r) << 16) | (Math.round(g) << 8) | Math.round(bl);
}

export class Halo {
  readonly view = new Container();
  private readonly ring = new Graphics();
  private readonly sparkLayer = new Container();
  private readonly sparks: Graphics[] = [];
  private state: HaloState = 'calm';
  private color = HALO_STYLES.calm.color;
  private intensity = HALO_STYLES.calm.intensity;
  private sparkAlpha: number[] = Array(MAX_SPARKS).fill(0);
  private flickerUntil = 0;

  constructor() {
    // Soft glow: wide faint strokes under a thin bright core. Drawn white once, colored via tint.
    const layers: Array<[number, number]> = [
      [16, 0.05],
      [10, 0.09],
      [6, 0.16],
      [3, 0.45],
      [1.4, 0.95],
    ];
    for (const [width, alpha] of layers) this.ring.circle(0, 0, HALO_RADIUS).stroke({ width, color: 0xffffff, alpha });
    this.ring.scale.y = 0.96;
    for (let i = 0; i < MAX_SPARKS; i++) {
      const s = new Graphics().circle(0, 0, 3.2).fill({ color: 0xffffff, alpha: 0.25 }).circle(0, 0, 1.3).fill(0xffffff);
      s.alpha = 0;
      this.sparks.push(s);
      this.sparkLayer.addChild(s);
    }
    this.view.addChild(this.ring, this.sparkLayer);
  }

  setState(state: HaloState): void {
    this.state = state;
  }

  getState(): HaloState {
    return this.state;
  }

  /** `dtMs` drives smooth color/intensity transitions (~400ms). */
  update(nowMs: number, dtMs: number): void {
    const st = HALO_STYLES[this.state];
    const k = 1 - Math.exp(-dtMs / 400);
    this.color = lerpColor(this.color, st.color, k);
    this.intensity = lerp(this.intensity, st.intensity, k);

    const pulse = 0.85 + 0.15 * Math.sin(2 * Math.PI * st.pulseHz * (nowMs / 1000));
    let alpha = this.intensity * pulse;
    if (st.flicker) {
      if (nowMs > this.flickerUntil && Math.random() < dtMs / 2500) this.flickerUntil = nowMs + 90 + Math.random() * 120;
      if (nowMs < this.flickerUntil) alpha *= 0.25;
    }
    this.ring.tint = this.color;
    this.ring.alpha = alpha;

    const turn = 2 * Math.PI * st.spinHz * (nowMs / 1000);
    for (let i = 0; i < MAX_SPARKS; i++) {
      const target = i < st.sparks ? 1 : 0;
      this.sparkAlpha[i] = lerp(this.sparkAlpha[i], target, k);
      const s = this.sparks[i];
      const a = turn + (i * 2 * Math.PI) / MAX_SPARKS;
      s.position.set(Math.cos(a) * HALO_RADIUS, Math.sin(a) * HALO_RADIUS * 0.96);
      s.tint = this.color;
      s.alpha = this.sparkAlpha[i] * alpha * (0.6 + 0.4 * Math.sin(nowMs / 300 + i * 1.7));
    }
  }
}
