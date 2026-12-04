// Browser-only stand-in for the memory commands (vite dev / live preview): a few sample facts and a summary,
// edited in memory. `?mock=nomemory` starts empty.
import type { Fact, MemoryChanged, MemoryLearned, MemoryView } from './memory';

const empty = typeof location !== 'undefined' && /(^|[?&,=])nomemory\b/.test(location.search);
const DAY = 86_400_000;

function normalize(s: string): string {
  return s
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, ' ')
    .trim();
}

class MockMemory {
  private next = 10;
  private facts: Fact[] = empty
    ? []
    : [
        { id: 1, text: 'Kano is a programmer who often works late at night.', category: 'identity', importance: 4, source: 'pass', createdAt: Date.now() - 3 * DAY, updatedAt: Date.now() - 3 * DAY },
        { id: 2, text: 'Kano has a cat named Mochi.', category: 'identity', importance: 4, source: 'pass', createdAt: Date.now() - 2 * DAY, updatedAt: Date.now() - 2 * DAY },
        { id: 3, text: 'Kano prefers green tea over coffee.', category: 'preference', importance: 2, source: 'user', createdAt: Date.now() - DAY, updatedAt: Date.now() - DAY },
        { id: 4, text: "Kano's mother's birthday is on Nov 26.", category: 'event', importance: 4, source: 'pass', createdAt: Date.now() - 3600_000, updatedAt: Date.now() - 3600_000 },
      ];
  private summary = empty ? '' : 'On Nov 24 Kano talked about a bug in his Rust project and fixed it late at night; on Nov 25 he planned a hike for the weekend.';
  private messages = empty ? 0 : 86;
  private lastPassAt: number | null = empty ? null : Date.now() - 20 * 60_000;
  private changed = new Set<(e: MemoryChanged) => void>();
  private learned = new Set<(e: MemoryLearned) => void>();

  private view(): MemoryView {
    return { available: true, facts: this.facts.map((f) => ({ ...f })), summary: this.summary, messages: this.messages, lastPassAt: this.lastPassAt };
  }

  async get(): Promise<MemoryView> {
    return this.view();
  }

  async add(text: string): Promise<MemoryView> {
    const t = text.trim().replace(/\s+/g, ' ');
    if (!t) throw 'empty';
    if (this.facts.some((f) => normalize(f.text) === normalize(t))) throw 'duplicate';
    const now = Date.now();
    this.facts.push({ id: this.next++, text: t, category: 'other', importance: 3, source: 'user', createdAt: now, updatedAt: now });
    return this.view();
  }

  async update(id: number, text: string): Promise<MemoryView> {
    const t = text.trim().replace(/\s+/g, ' ');
    if (!t) throw 'empty';
    const f = this.facts.find((x) => x.id === id);
    if (!f) throw 'not_found';
    Object.assign(f, { text: t, source: 'user', updatedAt: Date.now() });
    return this.view();
  }

  async remove(id: number): Promise<MemoryView> {
    if (!this.facts.some((f) => f.id === id)) throw 'not_found';
    this.facts = this.facts.filter((f) => f.id !== id);
    return this.view();
  }

  async clear(): Promise<MemoryView> {
    this.facts = [];
    this.summary = '';
    this.messages = 0;
    this.lastPassAt = null;
    this.changed.forEach((cb) => cb({ conversationCleared: true }));
    return this.view();
  }

  onChanged(cb: (e: MemoryChanged) => void): () => void {
    this.changed.add(cb);
    return () => this.changed.delete(cb);
  }

  onLearned(cb: (e: MemoryLearned) => void): () => void {
    this.learned.add(cb);
    return () => this.learned.delete(cb);
  }

  /** chatMock: "یادت باشه…" / "remember…" → a fact is "learned" a moment after the reply. */
  learn(text: string): void {
    const now = Date.now();
    this.facts.push({ id: this.next++, text, category: 'other', importance: 3, source: 'pass', createdAt: now, updatedAt: now });
    this.lastPassAt = now;
    this.learned.forEach((cb) => cb({ facts: [text] }));
    this.changed.forEach((cb) => cb({ conversationCleared: false }));
  }
}

export const memoryMock = new MockMemory();
