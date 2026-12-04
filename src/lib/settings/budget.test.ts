import { describe, expect, it } from 'vitest';
import type { Budget } from '../ipc/chat';
import { budgetSegments } from './budget';

const budget = (over: Partial<Budget> = {}): Budget => ({
  model: 'gemma4:e2b',
  numCtx: 8192,
  compact: false,
  ratio: 1,
  safety: 820,
  reply: 200,
  persona: 2000,
  memory: 0,
  tools: 0,
  history: 1000,
  room: 8192 - 820 - 200 - 2000,
  turnOverhead: 25,
  inputMax: 2586,
  lastPrompt: null,
  lastCached: null,
  ...over,
});

describe('budgetSegments', () => {
  it('splits num_ctx in prompt order and adds up to the whole', () => {
    const s = budgetSegments(budget());
    expect(s.map((x) => x.id)).toEqual(['persona', 'history', 'free', 'reply', 'safety']);
    expect(s.find((x) => x.id === 'free')?.tokens).toBe(5172 - 1000);
    expect(s.reduce((a, x) => a + x.share, 0)).toBeCloseTo(1);
  });

  it('shows memory once it exists, and never overflows on a tiny num_ctx', () => {
    expect(budgetSegments(budget({ memory: 160, room: 5012 })).map((x) => x.id)).toContain('memory');
    const tiny = budgetSegments(budget({ numCtx: 1024, safety: 103, persona: 1500, room: 0, history: 300 }));
    expect(tiny.reduce((a, x) => a + x.share, 0)).toBeLessThanOrEqual(1);
    expect(tiny.find((x) => x.id === 'history')?.tokens).toBe(0);
  });
});
