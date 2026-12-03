// Browser-only stand-in for the Rust chat service (vite dev / live preview). Streams canned replies with the
// same event sequence as the real thing. Magic words to try the edge cases:
//   /offline  → Ollama unreachable        /missing → model not installed
//   /slow     → 9 s before the first word ("waking up")
//   /cut      → stream ends without done   /think   → reasoning tokens first
import type { AiStatus, ChatEvent, HistoryEntry } from './chat';

const FA = [
  '[[emo:neutral]] بد نیستم. تو چی، باز تا دیروقت بیدار موندی؟',
  '[[emo:smirk]] جالبه. [[emo:smile]] بیشتر بگو.',
  '[[emo:thinking]] بذار فکر کنم… آره، منطقیه.',
  '[[act:wave]] [[emo:happy]] سلام! دلم برات تنگ شده بود.',
];
const EN = [
  '[[emo:neutral]] Not bad. You, though — up late again?',
  '[[emo:smirk]] Took you long enough. [[emo:smile]] Nice work, though.',
  '[[emo:sad]] That sounds rough. Want to talk about it?',
  '[[act:wave]] [[emo:happy]] Hey. Good to see you.',
];

const sleep = (ms: number, signal: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const t = setTimeout(resolve, ms);
    signal.addEventListener('abort', () => {
      clearTimeout(t);
      reject(new DOMException('cancelled', 'AbortError'));
    });
  });

class MockChat {
  private entries: HistoryEntry[] = [];
  private abort: AbortController | null = null;
  private offline = false;
  private n = 0;

  async send(text: string, emit: (e: ChatEvent) => void): Promise<void> {
    this.abort?.abort();
    const ctl = new AbortController();
    this.abort = ctl;
    const t = text.trim();
    this.entries.push({ id: `u${++this.n}`, role: 'user', text: t, ts: Date.now(), partial: false });
    void this.run(t, ctl, emit);
  }

  private async run(t: string, ctl: AbortController, emit: (e: ChatEvent) => void): Promise<void> {
    if (t === '/offline') this.offline = !this.offline;
    if (this.offline) return emit({ type: 'error', kind: 'unreachable', message: 'mock: connection refused' });
    if (t === '/missing') return emit({ type: 'error', kind: 'model_missing', message: 'model "gemma4:e2b" not found' });
    const id = `a${++this.n}`;
    emit({ type: 'start', messageId: id, model: 'mock' });
    let reply = '';
    try {
      await sleep(t === '/slow' ? 9000 : 700, ctl.signal);
      if (t === '/think') {
        emit({ type: 'thinking' });
        await sleep(1500, ctl.signal);
      }
      const persian = /[\u0600-\u06FF]/.test(t);
      const pool = persian ? FA : EN;
      const full = pool[this.n % pool.length];
      // Uneven chunks, splitting tags too, like a real token stream.
      for (let i = 0; i < full.length; ) {
        const step = 2 + Math.floor(Math.random() * 6);
        const chunk = full.slice(i, i + step);
        i += step;
        reply += chunk;
        emit({ type: 'delta', text: chunk });
        await sleep(40 + Math.random() * 60, ctl.signal);
        if (t === '/cut' && i > full.length / 2) break;
      }
      this.entries.push({ id, role: 'assistant', text: reply, ts: Date.now(), partial: t === '/cut' });
      emit({ type: 'done', reason: t === '/cut' ? 'incomplete' : 'stop', usage: { prompt: 420, completion: 30 } });
    } catch {
      if (reply) this.entries.push({ id, role: 'assistant', text: reply, ts: Date.now(), partial: true });
      emit({ type: 'error', kind: 'cancelled', message: 'cancelled' });
    }
  }

  cancel(): void {
    this.abort?.abort();
    this.abort = null;
  }

  history(): HistoryEntry[] {
    return [...this.entries];
  }

  clear(): void {
    this.cancel();
    this.entries = [];
  }

  status(): AiStatus {
    return this.offline
      ? { reachable: false, version: null, baseUrl: 'mock', model: 'mock', error: { kind: 'unreachable', message: 'mock' } }
      : { reachable: true, version: 'mock', baseUrl: 'mock', model: 'mock', error: null };
  }
}

export const mock = new MockChat();
