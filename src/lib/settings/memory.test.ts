import { describe, expect, it } from 'vitest';
import type { Fact } from '../ipc/memory';
import { filterFacts, looksPersian, memoryErrorText, sortFacts, timeAgo } from './memory';

const fact = (id: number, text: string, updatedAt: number): Fact => ({ id, text, category: 'other', importance: 3, source: 'pass', createdAt: updatedAt, updatedAt });

describe('memory tab helpers', () => {
  it('sorts newest first and filters by text', () => {
    const facts = [fact(1, 'Kano has a cat.', 10), fact(2, 'Kano likes tea.', 30), fact(3, 'Kano is 28.', 30)];
    expect(sortFacts(facts).map((f) => f.id)).toEqual([3, 2, 1]);
    expect(facts.map((f) => f.id)).toEqual([1, 2, 3]); // not in place
    expect(filterFacts(facts, '  TEA ').map((f) => f.id)).toEqual([2]);
    expect(filterFacts(facts, '')).toBe(facts);
  });

  it('says how long ago in Persian', () => {
    const now = 1_000_000_000_000;
    expect(timeAgo(now - 5_000, now)).toBe('همین الان');
    expect(timeAgo(now - 5 * 60_000, now)).toBe('۵ دقیقه پیش');
    expect(timeAgo(now - 3 * 3600_000, now)).toBe('۳ ساعت پیش');
    expect(timeAgo(now - 30 * 3600_000, now)).toBe('دیروز');
    expect(timeAgo(now - 4 * 86_400_000, now)).toBe('۴ روز پیش');
    expect(timeAgo(now + 9_000, now)).toBe('همین الان');
  });

  it('explains errors and spots Persian facts', () => {
    expect(memoryErrorText('duplicate')).toContain('از قبل');
    expect(memoryErrorText('boom')).toContain('boom');
    expect(looksPersian('کانو گربه داره')).toBe(true);
    expect(looksPersian('Kano (کانو) has a cat.')).toBe(false);
    expect(looksPersian('123')).toBe(false);
  });
});
