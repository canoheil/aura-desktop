import { describe, expect, it } from 'vitest';
import type { ModelInfo, ProbeSample, ProbeStart } from '../ipc/settings';
import { ctxLabel, formatBytes, formatBytesLatin, formatEta, modelMeta, percent, probeStats, probeVerdict, RateMeter, sameValue, suggestModel, withCurrent, NUM_CTX_OPTIONS } from './format';

const GB = 1024 ** 3;

describe('numbers', () => {
  it('formats bytes in Persian', () => {
    expect(formatBytes(7.2 * GB)).toBe('۷٫۲ گیگابایت');
    expect(formatBytes(350 * 1024 * 1024)).toBe('۳۵۰ مگابایت');
    expect(formatBytes(0)).toBe('۰ بایت');
    expect(formatBytes(NaN)).toBe('۰ بایت');
  });

  it('model lines stay in Latin digits', () => {
    expect(formatBytesLatin(7.2 * GB)).toBe('7.2 GB');
    expect(formatBytesLatin(512 * 1024)).toBe('512 KB');
    expect(formatBytesLatin(0)).toBe('0 B');
    expect(modelMeta({ name: 'gemma4:e2b', size: 7.2 * GB, family: 'gemma4', parameterSize: '5.1B', quantization: 'Q4_K_M' })).toBe('5.1B · Q4_K_M · 7.2 GB');
    expect(modelMeta({ name: 'x', size: 0, family: null, parameterSize: null, quantization: null })).toBe('');
  });

  it('percent is null until the size is known, and clamped', () => {
    expect(percent(5, 0)).toBeNull();
    expect(percent(50, 200)).toBe(25);
    expect(percent(300, 200)).toBe(100);
  });

  it('formats time left', () => {
    expect(formatEta(0.2)).toBe('۱ ثانیه');
    expect(formatEta(35)).toBe('۳۵ ثانیه');
    expect(formatEta(240)).toBe('۴ دقیقه');
    expect(formatEta(3600 + 600)).toBe('۱ ساعت و ۱۰ دقیقه');
    expect(formatEta(7200)).toBe('۲ ساعت');
    expect(formatEta(-1)).toBe('');
  });

  it('labels context sizes', () => {
    expect(ctxLabel(8192)).toBe('8K');
    expect(ctxLabel(131072)).toBe('128K');
    expect(ctxLabel(5000)).toBe('5000');
  });
});

describe('RateMeter', () => {
  it('needs two samples far enough apart, then smooths', () => {
    const m = new RateMeter(0.5, 400);
    m.push(0, 0);
    expect(m.bytesPerSec).toBeNull();
    m.push(100, 100); // too close: ignored
    expect(m.bytesPerSec).toBeNull();
    m.push(1000, 1000);
    expect(m.bytesPerSec).toBe(1000);
    m.push(4000, 2000); // 3000 B/s now → halfway
    expect(m.bytesPerSec).toBe(2000);
    expect(m.eta(10_000)).toBe(5);
  });

  it('restarts when the byte count goes back', () => {
    const m = new RateMeter(0.5, 400);
    m.push(0, 0);
    m.push(1000, 1000);
    m.push(10, 1500);
    m.push(510, 2500);
    expect(m.bytesPerSec).toBe(750); // 1000 → 500 halfway
    m.reset();
    expect(m.bytesPerSec).toBeNull();
    expect(m.eta(100)).toBeNull();
  });
});

describe('options', () => {
  it('keeps a hand-edited value selectable', () => {
    expect(withCurrent(NUM_CTX_OPTIONS, 8192, ctxLabel)).toBe(NUM_CTX_OPTIONS);
    const opts = withCurrent(NUM_CTX_OPTIONS, 12000, ctxLabel);
    expect(opts.at(-1)).toEqual({ value: 12000, label: '12000' });
  });
});

describe('suggestModel (same order as pick_default_model in chat.rs)', () => {
  const m = (name: string): ModelInfo => ({ name, size: 1, family: null, parameterSize: null, quantization: null });

  it('prefers small Gemma 4, then any Gemma, then any chat model', () => {
    expect(suggestModel([m('llama3.2'), m('gemma4:e4b'), m('gemma4:e2b')])).toBe('gemma4:e2b');
    expect(suggestModel([m('llama3.2'), m('gemma4:26b')])).toBe('gemma4:26b');
    expect(suggestModel([m('gemma3:4b'), m('gemma3n:e2b')])).toBe('gemma3n:e2b');
    expect(suggestModel([m('nomic-embed-text'), m('qwen3:4b')])).toBe('qwen3:4b');
    expect(suggestModel([m('nomic-embed-text')])).toBeNull();
    expect(suggestModel([])).toBeNull();
  });
});

describe('probeVerdict', () => {
  const start: ProbeStart = { model: 'gemma4:e2b', numCtx: 8192, capsKnown: true, tools: true, thinking: true, vision: true, contextLength: 131072 };
  const sample = (over: Partial<ProbeSample> = {}): ProbeSample => ({
    lang: 'fa',
    prompt: 'سلام',
    reply: '[[emo:smile]] سلام!',
    firstTokenMs: 900,
    totalMs: 1500,
    tokens: 12,
    tokensPerSec: 25,
    end: 'stop',
    tag: 'exact',
    thought: false,
    ...over,
  });

  it('counts reply length and soft stops', () => {
    const s = probeStats([sample({ reply: '[[emo:smile]] سلام!' }), sample({ reply: 'One. Two. Three.', end: 'soft_stop' }), sample({ reply: 'abcd', end: 'length' })]);
    expect(s).toEqual({ avgChars: Math.round((5 + 16 + 4) / 3), softStops: 1, capped: 1, count: 3 });
    expect(probeStats([])).toEqual({ avgChars: 0, softStops: 0, capped: 0, count: 0 });
  });

  it('warns when most replies had to be cut', () => {
    const v = probeVerdict(start, [sample({ end: 'soft_stop' }), sample({ lang: 'en', end: 'soft_stop' }), sample()]);
    expect(v.level).toBe('warn');
    expect(v.issues[0]).toMatch(/بلنده/);
    expect(probeVerdict(start, [sample({ end: 'soft_stop' }), sample(), sample()]).level).toBe('good');
  });

  it('a good model has no issues', () => {
    expect(probeVerdict(start, [sample(), sample({ lang: 'en' })])).toEqual({ level: 'good', issues: [] });
  });

  it('a missing emotion tag is the worst problem', () => {
    const v = probeVerdict({ ...start, tools: false }, [sample(), sample({ lang: 'en', tag: 'missing' })]);
    expect(v.level).toBe('bad');
    expect(v.issues[0]).toMatch(/تگ احساس/);
    expect(v.issues.some((i) => /ابزار/.test(i))).toBe(true);
  });

  it('only the second sample counts for a slow start (the first one loads the model)', () => {
    expect(probeVerdict(start, [sample({ firstTokenMs: 20_000 }), sample({ lang: 'en' })]).level).toBe('good');
    const v = probeVerdict(start, [sample(), sample({ lang: 'en', firstTokenMs: 9000 })]);
    expect(v.level).toBe('warn');
    expect(v.issues[0]).toMatch(/کُنده/);
  });

  it('slow generation, sloppy tags and empty replies are reported', () => {
    expect(probeVerdict(start, [sample({ tokensPerSec: 3 }), sample({ lang: 'en' })]).issues[0]).toMatch(/سرعت/);
    expect(probeVerdict(start, [sample({ tag: 'loose' }), sample({ lang: 'en' })]).level).toBe('warn');
    expect(probeVerdict(start, [sample({ reply: '  ' }), sample({ lang: 'en' })]).level).toBe('bad');
  });

  it('unknown caps are not reported as missing tools', () => {
    expect(probeVerdict({ ...start, capsKnown: false, tools: false }, [sample(), sample({ lang: 'en' })]).level).toBe('good');
  });
});

describe('sameValue', () => {
  it('compares JSON-shaped values structurally', () => {
    expect(sameValue({ a: 1, b: { c: [1, 2] } }, { b: { c: [1, 2] }, a: 1 })).toBe(true);
    expect(sameValue({ a: 1 }, { a: 2 })).toBe(false);
    expect(sameValue({ a: 1 }, { a: 1, b: undefined })).toBe(false);
    expect(sameValue([1], { 0: 1 })).toBe(false);
    expect(sameValue(null, {})).toBe(false);
  });
});
