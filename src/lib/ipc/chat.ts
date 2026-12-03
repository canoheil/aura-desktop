// Chat/AI IPC (src-tauri/src/commands.rs + ai/types.rs — keep the shapes in sync). Outside Tauri (vite dev,
// live preview) a scripted mock answers instead, so the whole chat UI can be tried in a browser.
import { Channel, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { EVENTS, isTauri } from './index';
import { mock } from './chatMock';

export type ErrorKind = 'unreachable' | 'model_missing' | 'too_long' | 'timeout' | 'provider' | 'cancelled';
export type EndReason = 'stop' | 'length' | 'soft_stop' | 'incomplete';

export interface Usage {
  prompt: number;
  completion: number;
}

export type ChatEvent =
  | { type: 'start'; messageId: string; model: string }
  | { type: 'thinking' }
  | { type: 'delta'; text: string }
  | { type: 'history_trimmed'; dropped: number }
  | { type: 'done'; reason: EndReason; usage: Usage | null }
  | { type: 'error'; kind: ErrorKind; message: string };

export interface HistoryEntry {
  id: string;
  role: 'user' | 'assistant';
  /** Raw text (inline tags included). */
  text: string;
  ts: number;
  partial: boolean;
}

export interface AiError {
  kind: ErrorKind;
  message: string;
}

export interface AiStatus {
  reachable: boolean;
  version: string | null;
  baseUrl: string;
  model: string;
  error: AiError | null;
}

/** Starts a reply. Events arrive on `onEvent` and always end with exactly one `done` or `error`. */
export async function chatSend(text: string, onEvent: (e: ChatEvent) => void): Promise<void> {
  if (!isTauri) return mock.send(text, onEvent);
  const channel = new Channel<ChatEvent>();
  channel.onmessage = onEvent;
  await invoke('chat_send', { text, onEvent: channel });
}

export async function chatCancel(): Promise<void> {
  if (!isTauri) return mock.cancel();
  await invoke('chat_cancel');
}

export async function historyList(): Promise<HistoryEntry[]> {
  if (!isTauri) return mock.history();
  return (await invoke<{ entries: HistoryEntry[]; windowStart: number }>('history_list')).entries;
}

export async function historyClear(): Promise<void> {
  if (!isTauri) return mock.clear();
  await invoke('history_clear');
}

export async function aiStatus(): Promise<AiStatus> {
  if (!isTauri) return mock.status();
  return invoke<AiStatus>('ai_status');
}

/** Global shortcut / tray "Chat" → open the chat box. */
export async function onOpenChat(cb: () => void): Promise<UnlistenFn> {
  return isTauri ? listen(EVENTS.openChat, () => cb()) : () => {};
}
