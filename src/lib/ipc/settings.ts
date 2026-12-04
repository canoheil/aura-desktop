// Settings window IPC (src-tauri/src/commands.rs, settings.rs, probe.rs, ai/types.rs — keep the shapes in
// sync). Outside Tauri a scripted mock answers (settingsMock.ts), so the settings UI runs in a browser too.
import { Channel, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { EVENTS, isTauri } from './index';
import type { AiError, AiStatus, EndReason, ErrorKind } from './chat';
import { settingsMock as mock } from './settingsMock';

export interface ReplyLimits {
  softSentences: number;
  softChars: number;
  numPredict: number;
}

export interface AiSettings {
  provider: 'ollama';
  baseUrl: string;
  /** '' = pick automatically on the first message. */
  model: string;
  numCtx: number;
  keepAlive: string;
  think: boolean;
  temperature: number;
  reply: { chat: ReplyLimits; detail: ReplyLimits };
  timeoutSecs: number;
}

/** Settings tab "شخصیت" (src-tauri/src/settings.rs `PersonaSettings`). The prompt itself is fixed. */
export interface PersonaSettings {
  /** What Aura calls the user ('' = no name). At most 40 characters. */
  userName: string;
  /** The user's own notes, appended to the end of Aura's instructions. At most 1000 characters. */
  notes: string;
}

export const MAX_USER_NAME = 40;
export const MAX_NOTES = 1000;

/** How a tool may run: on its own, after asking (بله / همیشه / نه), or not at all. */
export type ToolPermission = 'auto' | 'confirm' | 'blocked';

/** src-tauri/src/settings.rs `ToolSettings`: only the user's choices; other tools keep their default. */
export interface ToolSettings {
  permissions: Record<string, ToolPermission>;
}

export interface Settings {
  version: number;
  scale: number;
  alwaysOnTop: boolean;
  position: { x: number; y: number } | null;
  ai: AiSettings;
  persona: PersonaSettings;
  tools: ToolSettings;
  firstRunDone: boolean;
}

/** What the settings window may change. */
export interface SettingsPatch {
  ai?: AiSettings;
  persona?: PersonaSettings;
  tools?: ToolSettings;
  firstRunDone?: boolean;
}

export interface ModelInfo {
  name: string;
  /** Bytes on disk. */
  size: number;
  family: string | null;
  parameterSize: string | null;
  quantization: string | null;
}

export interface ModelCaps {
  capabilities: string[];
  contextLength: number | null;
}

export type PullPhase = 'manifest' | 'downloading' | 'verifying' | 'writing' | 'success' | 'other';

export interface PullProgress {
  phase: PullPhase;
  /** Ollama's raw status line. */
  status: string;
  completed: number;
  total: number;
}

export type PullEvent =
  | ({ type: 'progress' } & PullProgress)
  | { type: 'done'; model: string }
  | { type: 'error'; kind: ErrorKind; message: string };

export type ProbeLang = 'fa' | 'en';
export type TagCheck = 'exact' | 'loose' | 'missing';

export interface ProbeSample {
  lang: ProbeLang;
  prompt: string;
  /** Raw reply (tags included). */
  reply: string;
  firstTokenMs: number | null;
  totalMs: number;
  tokens: number;
  tokensPerSec: number | null;
  end: EndReason;
  tag: TagCheck;
  thought: boolean;
}

export interface ProbeStart {
  model: string;
  numCtx: number;
  capsKnown: boolean;
  tools: boolean;
  thinking: boolean;
  vision: boolean;
  contextLength: number | null;
}

export type ProbeEvent =
  | ({ type: 'start' } & ProbeStart)
  | { type: 'sample_start'; lang: ProbeLang; prompt: string }
  | { type: 'delta'; lang: ProbeLang; text: string }
  | { type: 'sample_done'; sample: ProbeSample }
  | { type: 'done' }
  | { type: 'error'; kind: ErrorKind; message: string };

/** Fixed pages `open_external` may open. */
export type ExternalLink = 'ollama_download' | 'ollama_models';

/** Errors of the `ai_*` commands arrive as `{ kind, message }`; anything else is wrapped. */
export function toAiError(e: unknown): AiError {
  if (e && typeof e === 'object' && 'kind' in e && 'message' in e) return e as AiError;
  return { kind: 'provider', message: String(e) };
}

export async function settingsGet(): Promise<Settings> {
  if (!isTauri) return mock.get();
  return invoke<Settings>('settings_get');
}

export async function settingsSet(patch: SettingsPatch): Promise<Settings> {
  if (!isTauri) return mock.set(patch);
  return invoke<Settings>('settings_set', { patch });
}

/** Status of the saved server, or of `baseUrl` (an address typed but not saved yet). */
export async function aiStatusAt(baseUrl?: string): Promise<AiStatus> {
  if (!isTauri) return mock.status(baseUrl);
  return invoke<AiStatus>('ai_status', { baseUrl: baseUrl ?? null });
}

export async function aiModels(baseUrl?: string): Promise<ModelInfo[]> {
  if (!isTauri) return mock.models();
  try {
    return await invoke<ModelInfo[]>('ai_models', { baseUrl: baseUrl ?? null });
  } catch (e) {
    throw toAiError(e);
  }
}

export async function aiModelCaps(model: string, baseUrl?: string): Promise<ModelCaps> {
  if (!isTauri) return mock.caps(model);
  try {
    return await invoke<ModelCaps>('ai_model_caps', { model, baseUrl: baseUrl ?? null });
  } catch (e) {
    throw toAiError(e);
  }
}

/** Downloads a model; events end with exactly one `done` or `error`. */
export async function aiPullModel(model: string, baseUrl: string | undefined, onEvent: (e: PullEvent) => void): Promise<void> {
  if (!isTauri) return mock.pull(model, onEvent);
  const channel = new Channel<PullEvent>();
  channel.onmessage = onEvent;
  try {
    await invoke('ai_pull_model', { model, baseUrl: baseUrl ?? null, onEvent: channel });
  } catch (e) {
    const err = toAiError(e);
    onEvent({ type: 'error', kind: err.kind, message: err.message });
  }
}

export async function aiPullCancel(): Promise<void> {
  if (!isTauri) return mock.pullCancel();
  await invoke('ai_pull_cancel');
}

/** Personality test with the saved settings; events end with exactly one `done` or `error`. */
export async function aiTestModel(onEvent: (e: ProbeEvent) => void): Promise<void> {
  if (!isTauri) return mock.probe(onEvent);
  const channel = new Channel<ProbeEvent>();
  channel.onmessage = onEvent;
  try {
    await invoke('ai_test_model', { onEvent: channel });
  } catch (e) {
    const err = toAiError(e);
    onEvent({ type: 'error', kind: err.kind, message: err.message });
  }
}

export async function aiTestCancel(): Promise<void> {
  if (!isTauri) return mock.probeCancel();
  await invoke('ai_test_cancel');
}

/** Settings tabs that can be opened directly. */
export type SettingsTab = 'ai' | 'persona' | 'memory';

/** Opens (or focuses) the settings window, optionally on a tab. */
export async function settingsOpen(tab?: SettingsTab): Promise<void> {
  if (isTauri) await invoke('settings_open', { tab: tab ?? null });
  else if (tab) window.open(`settings.html#${tab}`, '_blank');
}

/** The tab the settings window was opened for (asked once on start). */
export async function settingsPendingTab(): Promise<SettingsTab | null> {
  if (!isTauri) {
    const hash = location.hash.slice(1);
    return hash === 'ai' || hash === 'persona' || hash === 'memory' ? hash : null;
  }
  return invoke<SettingsTab | null>('settings_pending_tab');
}

/** The open settings window should switch to a tab. */
export async function onSettingsTab(cb: (tab: SettingsTab) => void): Promise<UnlistenFn> {
  return isTauri ? listen<SettingsTab>(EVENTS.settingsTab, (e) => cb(e.payload)) : () => {};
}

export async function openExternal(target: ExternalLink): Promise<void> {
  if (isTauri) await invoke('open_external', { target });
  else window.open(target === 'ollama_download' ? 'https://ollama.com/download' : 'https://ollama.com/search', '_blank');
}

export async function closeThisWindow(): Promise<void> {
  if (isTauri) await getCurrentWindow().close();
}

export async function onSettingsChanged(cb: (s: Settings) => void): Promise<UnlistenFn> {
  return isTauri ? listen<Settings>(EVENTS.settingsChanged, (e) => cb(e.payload)) : () => {};
}

export async function onAiStatus(cb: (s: AiStatus) => void): Promise<UnlistenFn> {
  return isTauri ? listen<AiStatus>(EVENTS.aiStatus, (e) => cb(e.payload)) : () => {};
}

/** First-run setup finished: Aura's first hello (main window). */
export async function onFirstHello(cb: () => void): Promise<UnlistenFn> {
  return isTauri ? listen(EVENTS.firstHello, () => cb()) : () => {};
}
