// Pure helpers for the memory tab: fact order, labels, "how long ago" and error texts. Unit-tested in
// memory.test.ts.
import type { Fact, FactCategory, MemoryError } from '../ipc/memory';
import { faNum } from './format';

export const CATEGORY_LABELS: Record<FactCategory, string> = {
  identity: 'خودت',
  preference: 'سلیقه',
  event: 'اتفاق',
  other: 'بقیه',
};

/** Newest (last written) first. */
export function sortFacts(facts: Fact[]): Fact[] {
  return [...facts].sort((a, b) => b.updatedAt - a.updatedAt || b.id - a.id);
}

/** Case-insensitive filter over the fact text. */
export function filterFacts(facts: Fact[], query: string): Fact[] {
  const q = query.trim().toLowerCase();
  return q ? facts.filter((f) => f.text.toLowerCase().includes(q)) : facts;
}

/** "همین الان" / "۵ دقیقه پیش" / "۳ ساعت پیش" / "دیروز" / "۴ روز پیش". */
export function timeAgo(ts: number, now = Date.now()): string {
  const s = Math.max(0, Math.round((now - ts) / 1000));
  if (s < 60) return 'همین الان';
  const m = Math.floor(s / 60);
  if (m < 60) return `${faNum(m)} دقیقه پیش`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${faNum(h)} ساعت پیش`;
  const d = Math.floor(h / 24);
  return d === 1 ? 'دیروز' : `${faNum(d)} روز پیش`;
}

export function memoryErrorText(e: MemoryError): string {
  switch (e) {
    case 'empty':
      return 'خالیه؛ یه جمله بنویس.';
    case 'duplicate':
      return 'اینو از قبل یادشه.';
    case 'not_found':
      return 'این مورد دیگه وجود نداره (شاید همین الان عوض شد).';
    default:
      return `نشد: ${e}`;
  }
}

/** Mostly Persian/Arabic letters: facts work best in English (the prompt is English). */
export function looksPersian(text: string): boolean {
  const letters = [...text].filter((c) => /\p{L}/u.test(c));
  if (!letters.length) return false;
  const persian = letters.filter((c) => /[\u0600-\u06FF\u0750-\u077F\u08A0-\u08FF\uFB50-\uFDFF\uFE70-\uFEFF]/u.test(c)).length;
  return persian * 2 > letters.length;
}
