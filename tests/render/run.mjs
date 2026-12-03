// pnpm test:render — headless-Chrome check that sprite edges render without a light/dark fringe.
// Chrome: $CHROME_PATH, else common install paths. Extra flags: $CHROME_ARGS (space-separated).
import { existsSync } from 'node:fs';
import puppeteer from 'puppeteer-core';
import { createServer } from 'vite';

const MAX_MEAN_ABS = 3; // 0–255 per channel; the correct path measures ~0.3
const MAX_LUM_BIAS = 2;
const MIN_OLD_BIAS = 20; // the old bug measured ~+72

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
  console.log(`app loader : ${fmt(r.app)}`);
  console.log(`old (buggy): ${fmt(r.old)}`);
  if (r.app.meanAbs > MAX_MEAN_ABS || Math.abs(r.app.lumBias) > MAX_LUM_BIAS) {
    console.error(`FAIL: sprite edges deviate from the reference (limits: meanAbs ≤ ${MAX_MEAN_ABS}, |lumBias| ≤ ${MAX_LUM_BIAS})`);
    failed = true;
  }
  if (r.old.lumBias < MIN_OLD_BIAS) {
    console.error(`FAIL: test is not sensitive — the known-bad path should show lumBias ≥ ${MIN_OLD_BIAS}`);
    failed = true;
  }
  if (!failed) console.log('PASS: sprite edges match the reference');
} finally {
  await browser.close();
  await server.close();
}
process.exit(failed ? 1 : 0);
