// pnpm test:render — headless-Chrome checks: sprite edges render without a light/dark fringe (Sprite and the
// renderer's rig Mesh), and the renderer's crossfade is an exact premultiplied dissolve.
// Chrome: $CHROME_PATH, else common install paths. Extra flags: $CHROME_ARGS (space-separated).
import { existsSync } from 'node:fs';
import puppeteer from 'puppeteer-core';
import { createServer } from 'vite';

const MAX_MEAN_ABS = 3; // 0–255 per channel; the correct path measures ~0.3
const MAX_LUM_BIAS = 2;
const MIN_OLD_BIAS = 20; // the old bug measured ~+72
const MAX_DISSOLVE_MEAN = 1; // exact dissolve: only 8-bit rounding
const MAX_SELF_DISSOLVE_MAX = 3; // A→A at t=0.5 may differ from A by rounding only
const MIN_NAIVE_EDGE = 3; // the naive "old over new" fade must visibly change edge pixels (sensitivity)

const candidates = [
  process.env.CHROME_PATH,
  '/usr/bin/google-chrome',
  '/usr/bin/google-chrome-stable',
  '/usr/bin/chromium',
  '/usr/bin/chromium-browser',
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
].filter(Boolean);
const executablePath = candidates.find((p) => existsSync(p));
if (!executablePath) {
  console.error('No Chrome/Chromium found. Set CHROME_PATH.');
  process.exit(2);
}

const server = await createServer({ server: { port: 0, strictPort: false, host: '127.0.0.1' }, logLevel: 'error' });
await server.listen();
const base = server.resolvedUrls.local[0];
const browser = await puppeteer.launch({
  executablePath,
  headless: true,
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist', ...(process.env.CHROME_ARGS?.split(' ').filter(Boolean) ?? [])],
});

let failed = false;
try {
  const page = await browser.newPage();
  page.on('pageerror', (e) => console.error('page error:', e.message));
  await page.goto(new URL('tests/render/index.html', base).href);
  await page.waitForFunction('window.__result !== undefined', { timeout: 60_000 });
  const r = await page.evaluate('window.__result');
  if (r.error) throw new Error(r.error);
  const fmt = (s) => `meanAbs=${s.meanAbs.toFixed(2)} lumBias=${s.lumBias >= 0 ? '+' : ''}${s.lumBias.toFixed(2)} (${s.edgePixels} edge px)`;
  const fmtD = (s) => `meanAbs=${s.meanAbs.toFixed(2)} maxAbs=${s.maxAbs} (${s.pixels} px)`;
  console.log(`app loader : ${fmt(r.app)}`);
  console.log(`rig mesh   : ${fmt(r.mesh)}`);
  console.log(`old (buggy): ${fmt(r.old)}`);
  console.log(`dissolve A→A vs A       : ${fmtD(r.selfDissolve)}`);
  console.log(`dissolve A→B vs lerp    : ${fmtD(r.lerp)}`);
  console.log(`naive fade A→A, edges   : ${fmtD(r.naiveSelf)}`);
  for (const [name, s] of [['sprite', r.app], ['rig mesh', r.mesh]]) {
    if (s.meanAbs > MAX_MEAN_ABS || Math.abs(s.lumBias) > MAX_LUM_BIAS) {
      console.error(`FAIL: ${name} edges deviate from the reference (limits: meanAbs ≤ ${MAX_MEAN_ABS}, |lumBias| ≤ ${MAX_LUM_BIAS})`);
      failed = true;
    }
  }
  if (r.selfDissolve.maxAbs > MAX_SELF_DISSOLVE_MAX || r.selfDissolve.meanAbs > MAX_DISSOLVE_MEAN) {
    console.error(`FAIL: crossfading a frame with itself changes it (limits: maxAbs ≤ ${MAX_SELF_DISSOLVE_MAX}, meanAbs ≤ ${MAX_DISSOLVE_MEAN})`);
    failed = true;
  }
  if (r.lerp.meanAbs > MAX_DISSOLVE_MEAN) {
    console.error(`FAIL: crossfade is not the premultiplied lerp (limit: meanAbs ≤ ${MAX_DISSOLVE_MEAN})`);
    failed = true;
  }
  if (r.naiveSelf.meanAbs < MIN_NAIVE_EDGE) {
    console.error(`FAIL: dissolve test is not sensitive — the naive fade should change edges by ≥ ${MIN_NAIVE_EDGE}`);
    failed = true;
  }
  if (r.old.lumBias < MIN_OLD_BIAS) {
    console.error(`FAIL: test is not sensitive — the known-bad path should show lumBias ≥ ${MIN_OLD_BIAS}`);
    failed = true;
  }
  if (!failed) console.log('PASS: sprite edges match the reference; crossfade is an exact dissolve');
} finally {
  await browser.close();
  await server.close();
}
process.exit(failed ? 1 : 0);
