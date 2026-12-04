// Browser-only stand-in for the Rust chat service (vite dev / live preview). Streams canned replies with the
// same event sequence as the real thing. Magic words to try the edge cases:
//   /offline  → Ollama unreachable        /missing → model not installed
//   /slow     → 9 s before the first word ("waking up")
//   /cut      → stream ends without done   /think   → reasoning tokens first
//   "یادت باشه …" / "remember …" → a fact is "learned" after the reply (the "یادم موند ✓" hint)
// Mood and budget are simplified versions of the Rust ones (persona/mood.rs, chat.rs `budget`).
import { estimateTokens, PER_MESSAGE_TOKENS } from '../chat/budget';
import type { AiStatus, Budget, ChatEvent, HistoryEntry, HistoryView, Mood } from './chat';
import { memoryMock } from './memoryMock';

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

const MOODS: Record<string, Mood> = { smile: 'happy', happy: 'happy', smirk: 'happy', wink: 'happy', surprised: 'happy', shy: 'happy', sad: 'sad', annoyed: 'annoyed', sleepy: 'sleepy' };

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
  private windowStart = 0;
  private lastMood: { mood: Mood; at: number } | null = null;
  private abort: AbortController | null = null;
  private offline = false;
  private n = 0;

  async send(text: string, emit: (e: ChatEvent) => void): Promise<void> {
    this.abort?.abort();
    const ctl = new AbortController();
    this.abort = ctl;
    const t = text.trim();
    const b = this.budget();
    const cost = b.turnOverhead + Math.ceil(estimateTokens(t) * b.ratio);
    if (cost > b.inputMax) return emit({ type: 'error', kind: 'input_too_long', message: `message needs ~${cost} tokens, limit ${b.inputMax}` });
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
      const feeling = [...reply.matchAll(/\[\[emo:(\w+)\]\]/g)].map((m) => MOODS[m[1]]).filter(Boolean).pop();
      if (feeling) this.lastMood = { mood: feeling, at: Date.now() };
      emit({ type: 'done', reason: t === '/cut' ? 'incomplete' : 'stop', usage: { prompt: 420, completion: 30 } });
      if (/یادت\s*\u200c?\s*باشه|remember/i.test(t)) setTimeout(() => memoryMock.learn(`Kano asked Aura to remember: ${t.slice(0, 80)}`), 1500);
    } catch {
      if (reply) this.entries.push({ id, role: 'assistant', text: reply, ts: Date.now(), partial: true });
      emit({ type: 'error', kind: 'cancelled', message: 'cancelled' });
    }
  }

  cancel(): void {
    this.abort?.abort();
    this.abort = null;
  }

  history(): HistoryView {
    return { entries: [...this.entries], windowStart: this.windowStart };
  }

  clear(): void {
    this.cancel();
    this.entries = [];
    this.windowStart = 0;
    this.lastMood = null;
  }

  freshStart(): void {
    this.cancel();
    this.windowStart = this.entries.length;
  }

  mood(): Mood {
    if (this.lastMood && Date.now() - this.lastMood.at < 10 * 60_000) return this.lastMood.mood;
    const h = new Date().getHours();
    return h >= 1 && h < 6 ? 'sleepy' : 'neutral';
  }

  budget(draft: { numCtx?: number; persona?: { userName: string; notes: string } } = {}): Budget {
    const numCtx = draft.numCtx ?? 8192;
    const compact = numCtx < 8192;
    const usable = Math.floor(numCtx * 0.9);
    const persona = (compact ? 900 : 2100) + (draft.persona ? estimateTokens(draft.persona.notes + draft.persona.userName) : 0);
    const reply = 200;
    const history = this.entries.slice(this.windowStart).reduce((n, e) => n + estimateTokens(e.text) + PER_MESSAGE_TOKENS, 0);
    const room = Math.max(0, usable - persona - reply);
    return {
      model: 'gemma4:e2b',
      numCtx,
      compact,
      ratio: 1.12,
      safety: numCtx - usable,
      reply,
      persona,
      memory: 120,
      tools: 0,
      history,
      room,
      turnOverhead: 24,
      inputMax: Math.floor(room / 2),
      lastPrompt: this.entries.length ? persona + history : null,
      lastCached: this.entries.length ? persona : null,
    };
  }

  status(): AiStatus {
    return this.offline
      ? { reachable: false, version: null, baseUrl: 'mock', model: 'mock', error: { kind: 'unreachable', message: 'mock' } }
      : { reachable: true, version: 'mock', baseUrl: 'mock', model: 'mock', error: null };
  }
}

export const mock = new MockChat();
