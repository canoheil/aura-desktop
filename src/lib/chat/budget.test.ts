import { describe, expect, it } from 'vitest';
import { estimateTokens, inputFill, turnCost } from './budget';

describe('token estimate (mirror of tokens.rs)', () => {
  it('counts Persian heavier than English', () => {
    expect(estimateTokens('')).toBe(0);
    expect(estimateTokens('Hello, how are you today?')).toBe(Math.ceil(25 / 3.5));
    expect(estimateTokens('سلام، امروز حالت چطوره؟')).toBeGreaterThan(estimateTokens('Hello, how are you today?'));
  });

  it('scales by the model ratio and adds the turn line', () => {
    const b = { ratio: 1.5, turnOverhead: 30, inputMax: 100 };
    expect(turnCost('a'.repeat(35), b)).toBe(30 + 15);
    expect(inputFill('', b)).toBe(0);
    expect(inputFill('a'.repeat(35), b)).toBeCloseTo(0.45);
    expect(inputFill('a'.repeat(400), b)).toBeGreaterThan(1);
    expect(inputFill('anything', null)).toBe(0);
  });
});
