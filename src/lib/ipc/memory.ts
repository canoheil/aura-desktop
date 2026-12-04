// Memory IPC (src-tauri/src/commands.rs "memory", memory/facts.rs `Fact` — keep the shapes in sync). Outside
// Tauri (vite dev, live preview) an in-memory mock answers, so the memory tab can be tried in a browser.
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { EVENTS, isTauri } from './index';
import { memoryMock as mock } from './memoryMock';

export type FactCategory = 'identity' | 'preference' | 'event' | 'other';

/** Something Aura remembers about the user, always in English. */
export interface Fact {
  id: number;
  text: string;
  category: FactCategory;
  /** 1..5 */
  importance: number;
  /** Written by a memory pass, or by the user in the memory tab (a pass never rewrites those). */
  source: 'pass' | 'user';
  /** Unix ms. */
  createdAt: number;
  updatedAt: number;
}

export interface MemoryView {
  /** False when the database couldn't be opened: nothing is remembered this session. */
  available: boolean;
  facts: Fact[];
  /** Summary of the conversation before the messages still sent word for word (English). */
  summary: string;
  /** Stored messages. */
  messages: number;
  /** Unix ms of the last memory pass that wrote something. */
  lastPassAt: number | null;
}

/** Errors of the fact commands. */
export type MemoryError = 'empty' | 'duplicate' | 'not_found' | string;

export interface MemoryLearned {
  facts: string[];
}

export interface MemoryChanged {
  /** The conversation itself was deleted (the main window empties its history). */
  conversationCleared: boolean;
}

/** Longest fact (chars), same as MAX_FACT_CHARS in memory/facts.rs. */
export const MAX_FACT = 240;

function memoryError(e: unknown): MemoryError {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : String(e);
}

async function call(cmd: string, args?: Record<string, unknown>): Promise<MemoryView> {
  try {
    return await invoke<MemoryView>(cmd, args);
  } catch (e) {
    throw memoryError(e);
  }
}

export async function memoryGet(): Promise<MemoryView> {
  if (!isTauri) return mock.get();
  return call('memory_get');
}

/** Rejects with 'empty' or 'duplicate'. */
export async function memoryFactAdd(text: string): Promise<MemoryView> {
  if (!isTauri) return mock.add(text);
  return call('memory_fact_add', { text });
}

/** Rejects with 'empty' or 'not_found'. */
export async function memoryFactUpdate(id: number, text: string): Promise<MemoryView> {
  if (!isTauri) return mock.update(id, text);
  return call('memory_fact_update', { id, text });
}

export async function memoryFactDelete(id: number): Promise<MemoryView> {
  if (!isTauri) return mock.remove(id);
  return call('memory_fact_delete', { id });
}

/** Deletes the whole conversation, every fact and the summary. */
export async function memoryClear(): Promise<MemoryView> {
  if (!isTauri) return mock.clear();
  return call('memory_clear');
}

/** A memory pass learned facts (main window: the "یادم موند ✓" hint). */
export async function onMemoryLearned(cb: (e: MemoryLearned) => void): Promise<UnlistenFn> {
  return isTauri ? listen<MemoryLearned>(EVENTS.memoryLearned, (e) => cb(e.payload)) : mock.onLearned(cb);
}

/** Facts, summary or the stored conversation changed. */
export async function onMemoryChanged(cb: (e: MemoryChanged) => void): Promise<UnlistenFn> {
  return isTauri ? listen<MemoryChanged>(EVENTS.memoryChanged, (e) => cb(e.payload)) : mock.onChanged(cb);
}
