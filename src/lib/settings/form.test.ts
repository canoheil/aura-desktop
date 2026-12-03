import { describe, expect, it, vi } from 'vitest';
import type { AiSettings, Settings } from '../ipc/settings';
import { AiForm } from './form.svelte';

const ai = (over: Partial<AiSettings> = {}): AiSettings => ({
  provider: 'ollama',
  baseUrl: 'http://127.0.0.1:11434',
  model: 'gemma4:e2b',
  numCtx: 8192,
  keepAlive: '30m',
  think: false,
  temperature: 0.8,
  reply: { chat: { softSentences: 3, softChars: 300, numPredict: 200 }, detail: { softSentences: 0, softChars: 1200, numPredict: 600 } },
  timeoutSecs: 120,
  userName: '',
  ...over,
});

const stored = (a: AiSettings): Settings => ({ version: 1, scale: 1, alwaysOnTop: true, position: null, ai: a, firstRunDone: true });

describe('AiForm', () => {
  it('tracks unsaved edits and reverts them', () => {
    const f = new AiForm(ai());
    expect(f.dirty).toBe(false);
    f.draft.numCtx = 4096;
    expect(f.dirty).toBe(true);
    f.draft.numCtx = 8192;
    expect(f.dirty).toBe(false);
    f.draft.userName = 'Sara';
    f.revert();
    expect(f.draft.userName).toBe('');
    expect(f.dirty).toBe(false);
  });

  it('saves and takes over what Rust actually stored (sanitized)', async () => {
    const save = vi.fn(async (a: AiSettings) => stored({ ...a, userName: a.userName.trim(), baseUrl: 'http://localhost:11434' }));
    const f = new AiForm(ai(), save);
    f.draft.userName = '  Sara ';
    f.draft.baseUrl = 'localhost:11434';
    expect(await f.save()).toBe(true);
    expect(save).toHaveBeenCalledOnce();
    expect(f.saved.userName).toBe('Sara');
    expect(f.draft.baseUrl).toBe('http://localhost:11434');
    expect(f.dirty).toBe(false);
  });

  it('save() can add changes on top of the draft', async () => {
    const save = vi.fn(async (a: AiSettings) => stored(a));
    const f = new AiForm(ai({ model: '' }), save);
    await f.save({ model: 'gemma4:e4b' });
    expect(save.mock.calls[0][0].model).toBe('gemma4:e4b');
    expect(f.saved.model).toBe('gemma4:e4b');
  });

  it('keeps the draft when saving fails', async () => {
    const f = new AiForm(ai(), async () => {
      throw new Error('disk full');
    });
    f.draft.keepAlive = '1h';
    expect(await f.save()).toBe(false);
    expect(f.error).toMatch(/disk full/);
    expect(f.draft.keepAlive).toBe('1h');
    expect(f.dirty).toBe(true);
  });

  it('outside changes never overwrite unsaved typing', () => {
    const f = new AiForm(ai({ model: '' }));
    f.external(ai({ model: 'gemma4:e2b' })); // auto-picked by the first chat
    expect(f.draft.model).toBe('gemma4:e2b');
    expect(f.dirty).toBe(false);

    f.draft.userName = 'Sa';
    f.external(ai({ model: 'gemma4:e4b' }));
    expect(f.draft.userName).toBe('Sa');
    expect(f.draft.model).toBe('gemma4:e2b');
    expect(f.saved.model).toBe('gemma4:e4b');
    expect(f.dirty).toBe(true);
  });
});
