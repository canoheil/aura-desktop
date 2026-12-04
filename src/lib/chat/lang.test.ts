import { describe, expect, it } from 'vitest';
import { detectLang, reminderTime, STRINGS } from './lang';
import { emotionReaction } from './emotionMap';
import { errorLine, readingTimeMs } from './lines';
import { EMOTIONS } from './tags';

describe('detectLang', () => {
  it('detects Persian and English', () => {
    expect(detectLang('سلام داش، چطوری؟')).toBe('fa');
    expect(detectLang('hey, how are you?')).toBe('en');
  });

  it('uses the 30 % rule for mixed text', () => {
    expect(detectLang('این PR رو merge کن')).toBe('fa');
    expect(detectLang('open the file config.json in VS Code بعد')).toBe('en');
  });

  it('returns null when there are no letters', () => {
    expect(detectLang('😊 123 ?!')).toBeNull();
    expect(detectLang('')).toBeNull();
  });
});

describe('emotionReaction', () => {
  it('covers every emotion of the prompt', () => {
    for (const e of EMOTIONS) expect(emotionReaction(e).halo).toBeTruthy();
  });

  it('maps the emotions that have an animation', () => {
    expect(emotionReaction('smile')).toEqual({ action: 'happy', halo: 'happy' });
    expect(emotionReaction('sad')).toEqual({ action: 'sad', halo: 'calm' });
    expect(emotionReaction('thinking')).toEqual({ action: 'thinking', halo: 'thinking' });
    expect(emotionReaction('annoyed').action).toBeNull();
    expect(emotionReaction('annoyed').halo).toBe('annoyed');
  });

  it('treats unknown emotions as neutral', () => {
    expect(emotionReaction('ecstatic')).toEqual(emotionReaction('neutral'));
  });
});

describe('lines', () => {
  it('keeps a bubble readable but not forever', () => {
    expect(readingTimeMs(0)).toBe(6000);
    expect(readingTimeMs(100)).toBe(10_000);
    expect(readingTimeMs(5000)).toBe(30_000);
  });

  it('names the missing model in the pull hint', () => {
    const t = STRINGS.en;
    expect(errorLine(t, 'model_missing', 'model "gemma4:e2b" not found, try pulling it first', '')).toContain('gemma4:e2b');
    expect(errorLine(t, 'model_missing', 'something else', 'gemma3:4b')).toContain('gemma3:4b');
    expect(errorLine(t, 'model_missing', 'no models installed', '')).toBe(t.err.noModels);
  });

  it('has a line for every error kind in both languages', () => {
    for (const t of [STRINGS.fa, STRINGS.en]) {
      for (const k of ['unreachable', 'too_long', 'timeout', 'provider'] as const) expect(errorLine(t, k, '', 'm')).not.toBe('');
      expect(errorLine(t, 'cancelled', '', 'm')).toBe('');
    }
  });
});

describe('reminderTime', () => {
  const now = new Date(2026, 10, 25, 14, 5).getTime(); // a Wednesday
  it('shows only the time today, the weekday this week, else the date', () => {
    expect(reminderTime(new Date(2026, 10, 25, 14, 25).getTime(), 'en', now)).toBe('14:25');
    expect(reminderTime(new Date(2026, 10, 27, 9, 0).getTime(), 'en', now)).toBe('Friday 09:00');
    expect(reminderTime(new Date(2026, 11, 24, 9, 0).getTime(), 'en', now)).toBe('24 Dec 09:00');
    expect(reminderTime(new Date(2026, 10, 25, 14, 25).getTime(), 'fa', now)).toBe('۱۴:۲۵');
  });
});
