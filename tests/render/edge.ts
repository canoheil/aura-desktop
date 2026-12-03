// Edge-quality check for sprite rendering (see src/lib/character/textures.ts).
// Renders a real frame with the app's loader through Pixi/WebGL over a dark background and compares
// every semi-transparent edge pixel with the browser's 2D-canvas composite of the same PNG (reference).
import 'pixi.js/unsafe-eval';
import { Application, ImageSource, Sprite, Texture } from 'pixi.js';
import { loadFrame } from '../../src/lib/character/textures';

const FRAME_URL = '/sprites/aura/idle/idle_00.png';
const BG = 0x202020;
const PAD = 16;

export interface EdgeStats {
  /** Mean |error| per channel over edge pixels (0–255). */
  meanAbs: number;
  /** Mean signed luminance error (+ = brighter than reference, i.e. a white fringe). */
  lumBias: number;
  edgePixels: number;
}

async function render(texture: Texture, w: number, h: number): Promise<Uint8ClampedArray> {
  const app = new Application();
  await app.init({ width: w, height: h, background: BG, resolution: 1, antialias: false, preference: 'webgl', preserveDrawingBuffer: true });
  const s = new Sprite(texture);
  s.position.set(PAD, PAD);
  app.stage.addChild(s);
  app.render();
  const c = new OffscreenCanvas(w, h);
  const ctx = c.getContext('2d')!;
  ctx.drawImage(app.canvas, 0, 0);
  const px = ctx.getImageData(0, 0, w, h).data;
  app.destroy(true);
  return px;
}

function compare(got: Uint8ClampedArray, ref: Uint8ClampedArray, alpha: Uint8ClampedArray, fw: number, fh: number, w: number): EdgeStats {
  let abs = 0, lum = 0, n = 0;
  for (let y = 0; y < fh; y++) {
    for (let x = 0; x < fw; x++) {
      const a = alpha[(y * fw + x) * 4 + 3];
      if (a === 0 || a === 255) continue;
      const i = ((y + PAD) * w + (x + PAD)) * 4;
      const dr = got[i] - ref[i], dg = got[i + 1] - ref[i + 1], db = got[i + 2] - ref[i + 2];
      abs += (Math.abs(dr) + Math.abs(dg) + Math.abs(db)) / 3;
      lum += 0.299 * dr + 0.587 * dg + 0.114 * db;
      n++;
    }
  }
  return { meanAbs: abs / n, lumBias: lum / n, edgePixels: n };
}

async function main() {
  const blob = await (await fetch(FRAME_URL)).blob();
  const straight = await createImageBitmap(blob, { premultiplyAlpha: 'none', colorSpaceConversion: 'none' });
  const fw = straight.width, fh = straight.height, w = fw + PAD * 2, h = fh + PAD * 2;

  const a = new OffscreenCanvas(fw, fh).getContext('2d')!;
  a.drawImage(straight, 0, 0);
  const alpha = a.getImageData(0, 0, fw, fh).data;

  const refCtx = new OffscreenCanvas(w, h).getContext('2d')!;
  refCtx.fillStyle = '#202020';
  refCtx.fillRect(0, 0, w, h);
  refCtx.drawImage(await createImageBitmap(blob), PAD, PAD);
  const ref = refCtx.getImageData(0, 0, w, h).data;

  const app = compare(await render((await loadFrame(FRAME_URL)).texture, w, h), ref, alpha, fw, fh, w);
  // Sensitivity check: the old (buggy) path must be detected, otherwise this test proves nothing.
  const oldTex = new Texture({ source: new ImageSource({ resource: straight, alphaMode: 'premultiply-alpha-on-upload' }) });
  const old = compare(await render(oldTex, w, h), ref, alpha, fw, fh, w);
  (window as unknown as { __result: unknown }).__result = { app, old };
}

main().catch((e) => ((window as unknown as { __result: unknown }).__result = { error: String(e?.stack ?? e) }));
