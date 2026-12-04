import { describe, expect, it, vi } from 'vitest';
import type { AiSettings, PersonaSettings, Settings } from '../ipc/settings';
import { AiForm, PersonaForm } from './form.svelte';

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
  ...over,
});

const stored = (a: AiSettings, persona: PersonaSettings = { userName: '', notes: '' }): Settings => ({ version: 1, scale: 1, alwaysOnTop: true, position: null, ai: a, persona, tools: { permissions: {} }, firstRunDone: true });

describe('AiForm', () => {
  it('tracks unsaved edits and reverts them', () => {
    const f = new AiForm(ai());
    expect(f.dirty).toBe(false);
    f.draft.numCtx = 4096;
    expect(f.dirty).toBe(true);
    f.draft.numCtx = 8192;
    expect(f.dirty).toBe(false);
    f.draft.keepAlive = '1h';
    f.revert();
    expect(f.draft.keepAlive).toBe('30m');
    expect(f.dirty).toBe(false);
  });

  it('saves and takes over what Rust actually stored (sanitized)', async () => {
    const save = vi.fn(async (a: AiSettings) => stored({ ...a, numCtx: Math.max(a.numCtx, 2048), baseUrl: 'http://localhost:11434' }));
    const f = new AiForm(ai(), save);
    f.draft.numCtx = 100;
    f.draft.baseUrl = 'localhost:11434';
    expect(await f.save()).toBe(true);
    expect(save).toHaveBeenCalledOnce();
    expect(f.saved.numCtx).toBe(2048);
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

    f.draft.keepAlive = '1h';
    f.external(ai({ model: 'gemma4:e4b' }));
    expect(f.draft.keepAlive).toBe('1h');
    expect(f.draft.model).toBe('gemma4:e2b');
    expect(f.saved.model).toBe('gemma4:e4b');
    expect(f.dirty).toBe(true);
  });
});

describe('PersonaForm', () => {
  it('saves the persona part and takes over the sanitized notes', async () => {
    const save = vi.fn(async (p: PersonaSettings) => stored(ai(), { userName: p.userName.trim(), notes: p.notes.trim() }));
    const f = new PersonaForm({ userName: '', notes: '' }, save);
    f.draft.userName = ' Sara ';
    f.draft.notes = 'Call me by my nickname.\n\n';
    expect(f.dirty).toBe(true);
    expect(await f.save()).toBe(true);
    expect(f.saved).toEqual({ userName: 'Sara', notes: 'Call me by my nickname.' });
    expect(f.dirty).toBe(false);
  });
});
