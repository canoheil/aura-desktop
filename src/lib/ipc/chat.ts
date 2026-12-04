// Chat/AI IPC (src-tauri/src/commands.rs + ai/types.rs — keep the shapes in sync). Outside Tauri (vite dev,
// live preview) a scripted mock answers instead, so the whole chat UI can be tried in a browser.
import { Channel, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { EVENTS, isTauri } from './index';
import { mock } from './chatMock';

export type ErrorKind = 'unreachable' | 'model_missing' | 'too_long' | 'input_too_long' | 'timeout' | 'provider' | 'cancelled';
export type EndReason = 'stop' | 'length' | 'soft_stop' | 'incomplete';

export interface Usage {
  prompt: number;
  completion: number;
  /** Prompt tokens reused from Ollama's KV cache (missing on older Ollama). */
  cached?: number;
}

/** Aura's short-term mood (src-tauri/src/persona/mood.rs): her recent replies' feeling, sleepy late at night. */
export type Mood = 'neutral' | 'happy' | 'sad' | 'annoyed' | 'sleepy';

/** Where the context goes (src-tauri/src/chat.rs `Budget`), in tokens already corrected by the model's ratio. */
export interface Budget {
  /** Configured model ('' = picked on the first message). */
  model: string;
  numCtx: number;
  /** numCtx < 8192: compact prompt. */
  compact: boolean;
  /** Real / estimated tokens (1 until Ollama reported a prompt size for this model). */
  ratio: number;
  safety: number;
  /** Reply share in chat mode. */
  reply: number;
  /** System prompt (core + extended + the user's notes). */
  persona: number;
  memory: number;
  tools: number;
  /** The part of the conversation that would be sent now. */
  history: number;
  /** What's left for history + the new message. */
  room: number;
  /** Time/mood line added to every message. */
  turnOverhead: number;
  /** Largest message (turn line included) that is still sent. */
  inputMax: number;
  lastPrompt: number | null;
  lastCached: number | null;
}

/** Tools Aura can use (src-tauri/src/tools). */
export type ToolName = 'reminder' | 'memory' | 'system_info';

/** The confirm bubble's answer; "always" stores the tool as allowed without asking. */
export type ToolAnswer = 'yes' | 'always' | 'no';

export type ChatEvent =
  | { type: 'start'; messageId: string; model: string }
  | { type: 'thinking' }
  | { type: 'delta'; text: string }
  | { type: 'history_trimmed'; dropped: number }
  /** A tool needs the user's OK first: answer with `toolConfirm(callId, …)` (no answer in 2 min = no). */
  | { type: 'tool_confirm'; callId: string; tool: string; args: Record<string, unknown> }
  /** A tool ran (ok), failed or was refused. `info` is for the UI, e.g. a reminder's `{action, id, text, dueAt}`. */
  | { type: 'tool_done'; tool: string; ok: boolean; info: Record<string, unknown> }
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

export interface HistoryView {
  entries: HistoryEntry[];
  /** Entries before this index are no longer sent to the model ("fresh start", or trimmed to fit). */
  windowStart: number;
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

export async function historyList(): Promise<HistoryView> {
  if (!isTauri) return mock.history();
  return invoke<HistoryView>('history_list');
}

/** "شروع تازه": the conversation stays in the panel but is no longer sent to the model. */
export async function historyFreshStart(): Promise<void> {
  if (!isTauri) return mock.freshStart();
  await invoke('history_fresh_start');
}

/** The context budget for the saved settings, or for an unsaved `numCtx` / persona (settings window). */
export async function chatBudget(draft: { numCtx?: number; persona?: { userName: string; notes: string } } = {}): Promise<Budget> {
  if (!isTauri) return mock.budget(draft);
  return invoke<Budget>('chat_budget', { numCtx: draft.numCtx ?? null, persona: draft.persona ?? null });
}

export async function moodGet(): Promise<Mood> {
  if (!isTauri) return mock.mood();
  return invoke<Mood>('mood_get');
}

/** The confirm bubble was answered. False if the question had already expired. */
export async function toolConfirm(callId: string, answer: ToolAnswer): Promise<boolean> {
  if (!isTauri) return mock.toolConfirm(callId, answer);
  return invoke<boolean>('tool_confirm', { callId, answer });
}

/** A reminder is due (src-tauri/src/events.rs `ReminderDue`). Rust already showed Aura and stored `message`. */
export interface ReminderDue {
  id: number;
  text: string;
  /** The bubble's line ("⏰ یادت نره: …"). */
  message: string;
  dueAt: number;
  /** Fired well after its time (the app wasn't running then). */
  late: boolean;
}

export async function onReminder(cb: (r: ReminderDue) => void): Promise<UnlistenFn> {
  if (!isTauri) return mock.onReminder(cb);
  return listen<ReminderDue>(EVENTS.reminder, (e) => cb(e.payload));
}

/** Aura's mood changed (main window). */
export async function onMood(cb: (m: Mood) => void): Promise<UnlistenFn> {
  return isTauri ? listen<Mood>(EVENTS.mood, (e) => cb(e.payload)) : () => {};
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
