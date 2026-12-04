// Frame loading: GPU texture + CPU alpha mask from one PNG.
//
// Alpha correctness (this caused the white outline in the first build):
// WebGL IGNORES `UNPACK_PREMULTIPLY_ALPHA_WEBGL` for ImageBitmap sources, so Pixi's
// 'premultiply-alpha-on-upload' does nothing for them. A bitmap decoded with `premultiplyAlpha: 'none'`
// then reaches the GPU straight (unpremultiplied) while Pixi blends it as premultiplied, which
// over-brightens every semi-transparent edge pixel (+72 luminance on average at Aura's edge).
// Fix: let the browser premultiply during decode and tell Pixi the data is already premultiplied.
// Premultiplied data also makes linear filtering / mipmaps correct (no dark fringe from the
// black RGB stored under alpha = 0). Guarded by tests/render (pnpm test:render).

import { ImageSource, Texture } from 'pixi.js';
import { buildMask, type AlphaMask } from './hitmask';

export interface LoadedFrame {
  texture: Texture;
  mask: AlphaMask;
}

export const BITMAP_OPTIONS: ImageBitmapOptions = { premultiplyAlpha: 'premultiply', colorSpaceConversion: 'none' };

export async function loadFrame(url: string): Promise<LoadedFrame> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`HTTP ${res.status} loading ${url}`);
  const bitmap = await createImageBitmap(await res.blob(), BITMAP_OPTIONS);
  return { texture: textureFromBitmap(bitmap), mask: maskFromBitmap(bitmap) };
}

export function textureFromBitmap(bitmap: ImageBitmap): Texture {
  return new Texture({
    source: new ImageSource({
      resource: bitmap,
      alphaMode: 'premultiplied-alpha',
      autoGenerateMipmaps: true, // clean downscaling at 50–75% scale
      scaleMode: 'linear',
    }),
  });
}

/** Alpha is identical in premultiplied and straight form, so the mask is exact either way. */
export function maskFromBitmap(bitmap: ImageBitmap): AlphaMask {
  const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) throw new Error('2D canvas unavailable');
  ctx.drawImage(bitmap, 0, 0);
  return buildMask(ctx.getImageData(0, 0, bitmap.width, bitmap.height).data, bitmap.width, bitmap.height);
}
