// Pure helpers for the settings window: numbers in Persian, option lists, model suggestions, download speed
// and the personality-test verdict. No Svelte, no IPC: unit-tested in format.test.ts.
import { stripTags } from '../chat/tags';
import type { ErrorKind } from '../ipc/chat';
import type { ModelInfo, ProbeSample, ProbeStart, PullPhase } from '../ipc/settings';

const nf = (digits: number) => new Intl.NumberFormat('fa-IR', { maximumFractionDigits: digits });

/** 1234.5 → "۱٬۲۳۴٫۵" */
export function faNum(n: number, digits = 0): string {
  return nf(digits).format(n);
}

const UNITS = ['بایت', 'کیلوبایت', 'مگابایت', 'گیگابایت', 'ترابایت'];

/** Bytes → "۷٫۲ گیگابایت" (one decimal from GB up, none below). */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return `${faNum(0)} ${UNITS[0]}`;
  let i = 0;
  let v = bytes;
  while (v >= 1024 && i < UNITS.length - 1) {
    v /= 1024;
    i++;
  }
  return `${faNum(v, i >= 3 ? 1 : 0)} ${UNITS[i]}`;
}

/** Bytes → "7.2 GB" in Latin digits, for technical lines next to model names (5.1B · Q4_K_M). */
export function formatBytesLatin(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  let v = bytes;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${i >= 3 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

/** 0–100, or null while the size is unknown. */
export function percent(completed: number, total: number): number | null {
  if (!(total > 0)) return null;
  return Math.max(0, Math.min(100, (completed / total) * 100));
}

/** Seconds → "۴ دقیقه" / "۳۵ ثانیه" / "۱ ساعت و ۱۰ دقیقه". */
export function formatEta(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return '';
  const s = Math.round(seconds);
  if (s < 60) return `${faNum(Math.max(1, s))} ثانیه`;
  const m = Math.round(s / 60);
  if (m < 60) return `${faNum(m)} دقیقه`;
  const h = Math.floor(m / 60);
  const rest = m % 60;
  return rest ? `${faNum(h)} ساعت و ${faNum(rest)} دقیقه` : `${faNum(h)} ساعت`;
}

/**
 * Download speed from successive (bytes, time) samples, smoothed so the number doesn't jump around.
 * Samples closer than `minGapMs` are merged into the next one.
 */
export class RateMeter {
  private last: { bytes: number; at: number } | null = null;
  private rate: number | null = null;

  constructor(
    private readonly smoothing = 0.3,
    private readonly minGapMs = 400,
  ) {}

  push(bytes: number, atMs: number): void {
    if (!this.last || bytes < this.last.bytes) {
      this.last = { bytes, at: atMs }; // first sample, or a restart
      return;
    }
    const dt = atMs - this.last.at;
    if (dt < this.minGapMs) return;
    const instant = ((bytes - this.last.bytes) * 1000) / dt;
    this.rate = this.rate == null ? instant : this.rate + this.smoothing * (instant - this.rate);
    this.last = { bytes, at: atMs };
  }

  /** Bytes per second, or null until two samples are far enough apart. */
  get bytesPerSec(): number | null {
    return this.rate;
  }

  /** Seconds left for `remaining` bytes, or null when the speed is unknown or ~0. */
  eta(remaining: number): number | null {
    return this.rate && this.rate > 1 ? remaining / this.rate : null;
  }

  reset(): void {
    this.last = null;
    this.rate = null;
  }
}

/** 8192 → "8K", 131072 → "128K", 1000 → "1000". */
export function ctxLabel(n: number): string {
  return n >= 1024 && n % 1024 === 0 ? `${n / 1024}K` : String(n);
}

export interface Option<T> {
  value: T;
  label: string;
}

export const NUM_CTX_OPTIONS: Option<number>[] = [
  { value: 2048, label: '2K · خیلی کم' },
  { value: 4096, label: '4K · کم (پرامپت فشرده)' },
  { value: 8192, label: '8K · پیشنهادی' },
  { value: 16384, label: '16K' },
  { value: 32768, label: '32K' },
  { value: 65536, label: '64K' },
  { value: 131072, label: '128K' },
];

export const KEEP_ALIVE_OPTIONS: Option<string>[] = [
  { value: '0', label: 'بلافاصله آزاد بشه' },
  { value: '5m', label: '۵ دقیقه' },
  { value: '30m', label: '۳۰ دقیقه · پیش‌فرض' },
  { value: '1h', label: '۱ ساعت' },
  { value: '4h', label: '۴ ساعت' },
  { value: '-1', label: 'همیشه بمونه' },
];

/** The list plus the current value if it isn't one of the presets (a hand-edited settings file). */
export function withCurrent<T>(options: Option<T>[], value: T, label: (v: T) => string): Option<T>[] {
  return options.some((o) => o.value === value) ? options : [...options, { value, label: label(value) }];
}

/** Models offered for download in the setup screen and the AI tab. */
export const SUGGESTED_MODELS: { name: string; note: string }[] = [
  { name: 'gemma4:e2b', note: 'پیشنهادی · برای کارت گرافیک کمتر از ۸ گیگ' },
  { name: 'gemma4:e4b', note: 'باهوش‌تر · حافظه گرافیکی بیشتری می‌خواد' },
];

/**
 * Same order as `pick_default_model` in src-tauri/src/chat.rs (keep in sync): small Gemma 4 first, then any
 * Gemma, then any chat model (embedders can't chat).
 */
export function suggestModel(models: ModelInfo[]): string | null {
  for (const p of ['gemma4:e2b', 'gemma4:e4b', 'gemma4:latest', 'gemma4']) {
    if (models.some((m) => m.name === p)) return p;
  }
  const usable = models.filter((m) => !m.name.toLowerCase().includes('embed'));
  for (const prefix of ['gemma4', 'gemma3n', 'gemma3']) {
    const m = usable.find((x) => x.name.startsWith(prefix));
    if (m) return m.name;
  }
  return usable[0]?.name ?? null;
}

/** "5.1B · Q4_K_M · 7.2 GB" (left-to-right, like the model name). */
export function modelMeta(m: ModelInfo): string {
  return [m.parameterSize, m.quantization, m.size > 0 ? formatBytesLatin(m.size) : null].filter(Boolean).join(' · ');
}

export function pullPhaseLabel(phase: PullPhase, status: string): string {
  switch (phase) {
    case 'manifest':
      return 'گرفتن مشخصات مدل…';
    case 'downloading':
      return 'در حال دانلود';
    case 'verifying':
      return 'بررسی سلامت فایل…';
    case 'writing':
      return 'نصب…';
    case 'success':
      return 'نصب شد';
    default:
      return status;
  }
}

/** One line for an AI error in the settings window. */
export function aiErrorText(kind: ErrorKind, message: string): string {
  switch (kind) {
    case 'unreachable':
      return 'به Ollama وصل نمی‌شم. روشنه و آدرسش درسته؟';
    case 'model_missing':
      return /no models/i.test(message) ? 'هیچ مدلی نصب نیست.' : 'این مدل پیدا نشد. اسمش رو چک کن (مثلاً gemma4:e2b).';
    case 'timeout':
      return 'Ollama جواب نداد (زمانش تموم شد).';
    case 'too_long':
      return 'پرامپت برای این num_ctx زیادی بلنده؛ num_ctx رو بیشتر کن.';
    case 'cancelled':
      return 'لغو شد.';
    default:
      return message ? `خطا: ${message}` : 'یه چیزی خراب شد.';
  }
}

/** First-token time above this feels like Aura isn't listening (model loading excluded: first sample). */
export const SLOW_FIRST_TOKEN_MS = 6000;
/** Below this, replies crawl. */
export const SLOW_TOKENS_PER_SEC = 6;

export type VerdictLevel = 'good' | 'warn' | 'bad';

export interface Verdict {
  level: VerdictLevel;
  /** Short Persian lines, most important first. Empty when everything is fine. */
  issues: string[];
}

/**
 * What the personality test means for Aura. The first sample's first-token time includes loading the model
 * into memory, so only the second sample counts for "slow to start".
 */
export interface ProbeStats {
  /** Visible characters (tags stripped), rounded. */
  avgChars: number;
  softStops: number;
  /** Replies that hit the token cap (cut mid-sentence). */
  capped: number;
  count: number;
}

/** Reply length statistics of a personality test: Aura should answer in 1–3 short sentences. */
export function probeStats(samples: ProbeSample[]): ProbeStats {
  const lengths = samples.map((s) => [...stripTags(s.reply).text.trim()].length);
  const avg = lengths.length ? lengths.reduce((a, b) => a + b, 0) / lengths.length : 0;
  return {
    avgChars: Math.round(avg),
    softStops: samples.filter((s) => s.end === 'soft_stop').length,
    capped: samples.filter((s) => s.end === 'length').length,
    count: samples.length,
  };
}

export function probeVerdict(start: ProbeStart, samples: ProbeSample[]): Verdict {
  const issues: { level: VerdictLevel; text: string }[] = [];
  const stats = probeStats(samples);
  if (stats.count >= 2 && stats.softStops + stats.capped > stats.count / 2) {
    issues.push({ level: 'warn', text: 'جواب‌هاش زیادی بلنده و Aura مجبور می‌شه قطعشون کنه؛ لحنش ممکنه بریده‌بریده به نظر بیاد.' });
  }
  if (samples.some((s) => s.tag === 'missing')) {
    issues.push({ level: 'bad', text: 'تگ احساس رو رعایت نمی‌کنه؛ چهره Aura با حرف‌هاش عوض نمی‌شه.' });
  } else if (samples.some((s) => s.tag === 'loose')) {
    issues.push({ level: 'warn', text: 'تگ احساس رو گاهی نامرتب می‌نویسه؛ کار می‌کنه ولی نه همیشه.' });
  }
  const warm = samples.slice(1);
  if (warm.some((s) => s.firstTokenMs != null && s.firstTokenMs > SLOW_FIRST_TOKEN_MS)) {
    issues.push({ level: 'warn', text: 'شروع جواب کُنده؛ مدل کوچیک‌تر یا num_ctx کمتر رو امتحان کن.' });
  }
  const speeds = samples.map((s) => s.tokensPerSec).filter((v): v is number => v != null);
  if (speeds.length && Math.min(...speeds) < SLOW_TOKENS_PER_SEC) {
    issues.push({ level: 'warn', text: 'سرعت تولید جواب پایینه؛ احتمالاً مدل برای این سیستم سنگینه.' });
  }
  if (start.capsKnown && !start.tools) {
    issues.push({ level: 'warn', text: 'از ابزارها (Tool Calling) پشتیبانی نمی‌کنه؛ بعداً یادآور و کارهای سیستمی کار نمی‌کنن.' });
  }
  if (samples.some((s) => s.reply.trim() === '')) {
    issues.push({ level: 'bad', text: 'جواب خالی داد.' });
  }
  const level: VerdictLevel = issues.some((i) => i.level === 'bad') ? 'bad' : issues.length ? 'warn' : 'good';
  const order: Record<VerdictLevel, number> = { bad: 0, warn: 1, good: 2 };
  return { level, issues: issues.sort((a, b) => order[a.level] - order[b.level]).map((i) => i.text) };
}

/** Plain structural equality for settings objects (JSON-shaped values only). */
export function sameValue(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const ka = Object.keys(a);
  const kb = Object.keys(b);
  if (ka.length !== kb.length) return false;
  return ka.every((k) => sameValue((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k]));
}
