// Rendering-correctness checks (see src/lib/character/textures.ts and SpriteRenderer.ts).
// 1. edges:    a real frame through the app's loader (Sprite and the renderer's rig Mesh) vs the browser's
//              2D-canvas composite of the same PNG — catches light/dark fringes (the "white line" bug).
// 2. dissolve: the renderer's crossfade technique (old at 1−t, new ADDED at t, inside an AlphaFilter
//              layer) vs the exact premultiplied lerp — and a frame dissolved with itself must not change.
import 'pixi.js/unsafe-eval';
import { AlphaFilter, Application, Container, ImageSource, Mesh, MeshGeometry, Sprite, Texture } from 'pixi.js';
import { buildGrid } from '../../src/lib/character/rig';
import { loadFrame } from '../../src/lib/character/textures';

const FRAME_URL = '/sprites/aura/idle/idle_00.png';
const OTHER_URL = '/sprites/aura/talk/talk_05.png'; // same canvas, different face
const BG = 0x202020;
const PAD = 16;

export interface EdgeStats {
  /** Mean |error| per channel over edge pixels (0–255). */
  meanAbs: number;
  /** Mean signed luminance error (+ = brighter than reference, i.e. a white fringe). */
  lumBias: number;
  edgePixels: number;
}

export interface DiffStats {
  /** Mean |error| per channel over pixels covered by either image. */
  meanAbs: number;
  /** Largest single-channel error. */
  maxAbs: number;
  pixels: number;
}

async function renderScene(build: (stage: Container) => void, w: number, h: number): Promise<Uint8ClampedArray> {
  const app = new Application();
  await app.init({ width: w, height: h, background: BG, resolution: 1, antialias: false, preference: 'webgl', preserveDrawingBuffer: true });
  build(app.stage);
  app.render();
  const c = new OffscreenCanvas(w, h);
  const ctx = c.getContext('2d')!;
  ctx.drawImage(app.canvas, 0, 0);
  const px = ctx.getImageData(0, 0, w, h).data;
  app.destroy({ removeView: true }, { children: true, texture: false });
  return px;
}

function render(texture: Texture, w: number, h: number): Promise<Uint8ClampedArray> {
  return renderScene((stage) => {
    const s = new Sprite(texture);
    s.position.set(PAD, PAD);
    stage.addChild(s);
  }, w, h);
}

/** Like SpriteRenderer: a batched mesh over the rig grid (undeformed here). */
function rigMesh(texture: Texture, fw: number, fh: number): Mesh {
  const g = buildGrid(fw, fh, [0, 0]);
  const geometry = new MeshGeometry({ positions: g.base.slice(), uvs: g.uvs, indices: g.indices });
  geometry.batchMode = 'batch';
  const m = new Mesh({ geometry, texture });
  m.position.set(PAD, PAD);
  return m;
}

/** The SpriteRenderer crossfade at eased weight e: from A to B. `exact=false` = naive "old over new". */
function dissolve(a: Texture, b: Texture, e: number, fw: number, fh: number, w: number, h: number, exact = true) {
  return renderScene((stage) => {
    const layer = new Container();
    const back = rigMesh(a, fw, fh);
    const front = rigMesh(b, fw, fh);
    if (exact) {
      back.alpha = 1 - e;
      front.alpha = e;
      front.blendMode = 'add';
      layer.addChild(back, front);
      layer.filters = [new AlphaFilter({ alpha: 1, resolution: 'inherit', antialias: 'inherit' })];
    } else {
      back.alpha = 1 - e; // old image on top, fading out
      layer.addChild(front, back);
    }
    stage.addChild(layer);
  }, w, h);
}

function diff(got: Uint8ClampedArray, ref: Uint8ClampedArray, cover: (i: number) => boolean): DiffStats {
  let abs = 0, max = 0, n = 0;
  for (let i = 0; i < got.length; i += 4) {
    if (!cover(i)) continue;
    for (let c = 0; c < 3; c++) {
      const d = Math.abs(got[i + c] - ref[i + c]);
      abs += d / 3;
      if (d > max) max = d;
    }
    n++;
  }
  return { meanAbs: abs / n, maxAbs: max, pixels: n };
}

/** Straight RGBA of a PNG (2D canvas, no premultiplication on read-back of opaque data). */
async function straightPixels(url: string): Promise<{ px: Uint8ClampedArray; w: number; h: number }> {
  const bmp = await createImageBitmap(await (await fetch(url)).blob(), { premultiplyAlpha: 'none', colorSpaceConversion: 'none' });
  const ctx = new OffscreenCanvas(bmp.width, bmp.height).getContext('2d')!;
  ctx.drawImage(bmp, 0, 0);
  return { px: ctx.getImageData(0, 0, bmp.width, bmp.height).data, w: bmp.width, h: bmp.height };
}

/** Expected screen: premultiplied lerp of A and B (weight e on B) composited over BG. */
function lerpReference(a: Uint8ClampedArray, b: Uint8ClampedArray, e: number, fw: number, fh: number, w: number, h: number) {
  const bg = [(BG >> 16) & 255, (BG >> 8) & 255, BG & 255];
  const out = new Uint8ClampedArray(w * h * 4);
  for (let i = 0; i < out.length; i += 4) out.set([bg[0], bg[1], bg[2], 255], i);
  for (let y = 0; y < fh; y++)
    for (let x = 0; x < fw; x++) {
      const s = (y * fw + x) * 4;
      const aa = a[s + 3] / 255, ab = b[s + 3] / 255;
      const alpha = (1 - e) * aa + e * ab;
      const d = ((y + PAD) * w + (x + PAD)) * 4;
      for (let c = 0; c < 3; c++) out[d + c] = Math.round((1 - e) * a[s + c] * aa + e * b[s + c] * ab + bg[c] * (1 - alpha));
    }
  return out;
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

  const texA = (await loadFrame(FRAME_URL)).texture;
  const texB = (await loadFrame(OTHER_URL)).texture;
  const app = compare(await render(texA, w, h), ref, alpha, fw, fh, w);
  const mesh = compare(await renderScene((st) => st.addChild(rigMesh(texA, fw, fh)), w, h), ref, alpha, fw, fh, w);
  // Sensitivity check: the old (buggy) path must be detected, otherwise this test proves nothing.
  const oldTex = new Texture({ source: new ImageSource({ resource: straight, alphaMode: 'premultiply-alpha-on-upload' }) });
  const old = compare(await render(oldTex, w, h), ref, alpha, fw, fh, w);

  // Dissolve: identity (A→A must equal A), exact lerp A→B, and the naive fade as a sensitivity check.
  const single = await renderScene((st) => st.addChild(rigMesh(texA, fw, fh)), w, h);
  const covered = (i: number) => {
    const x = ((i / 4) % w) - PAD, y = Math.floor(i / 4 / w) - PAD;
    return x >= 0 && y >= 0 && x < fw && y < fh && alpha[(y * fw + x) * 4 + 3] > 0;
  };
  const edge = (i: number) => {
    const x = ((i / 4) % w) - PAD, y = Math.floor(i / 4 / w) - PAD;
    if (x < 0 || y < 0 || x >= fw || y >= fh) return false;
    const a = alpha[(y * fw + x) * 4 + 3];
    return a > 0 && a < 255;
  };
  const selfDissolve = diff(await dissolve(texA, texA, 0.5, fw, fh, w, h), single, covered);
  const naiveSelf = diff(await dissolve(texA, texA, 0.5, fw, fh, w, h, false), single, edge);
  const A = await straightPixels(FRAME_URL), B = await straightPixels(OTHER_URL);
  const lerpRef = lerpReference(A.px, B.px, 0.5, fw, fh, w, h);
  const lerp = diff(await dissolve(texA, texB, 0.5, fw, fh, w, h), lerpRef, covered);
  (window as unknown as { __result: unknown }).__result = { app, mesh, old, selfDissolve, naiveSelf, lerp };
}

main().catch((e) => ((window as unknown as { __result: unknown }).__result = { error: String(e?.stack ?? e) }));
