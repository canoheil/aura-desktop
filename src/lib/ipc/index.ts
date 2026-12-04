// Typed wrappers around Tauri IPC. In a plain browser (vite dev / live preview) every call is a safe no-op,
// so the character and debug pages also run outside Tauri.
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';

export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Event names emitted by src-tauri (keep in sync with src-tauri/src/events.rs). */
export const EVENTS = {
  cursor: 'aura://cursor',
  scale: 'aura://scale',
  visibility: 'aura://visibility',
  openChat: 'aura://open-chat',
  settingsChanged: 'aura://settings-changed',
  aiStatus: 'aura://ai-status',
  firstHello: 'aura://first-hello',
  mood: 'aura://mood',
  memoryLearned: 'aura://memory-learned',
  memoryChanged: 'aura://memory-changed',
  settingsTab: 'aura://settings-tab',
  reminder: 'aura://reminder',
} as const;

export interface AppState {
  scale: number;
  debug: boolean;
}

/** Cursor position in logical px relative to the window's client area. Sent ~30×/s while inside. */
export interface CursorEvent {
  x: number;
  y: number;
  inside: boolean;
}

const noop: UnlistenFn = () => {};

export async function getAppState(): Promise<AppState> {
  if (!isTauri) return { scale: 1, debug: true };
  return invoke<AppState>('get_app_state');
}

/** Tells Rust the first frame is on screen, so it can show the (initially hidden) window without a flash. */
export async function frontendReady(): Promise<void> {
  if (isTauri) await invoke('frontend_ready');
}

export async function setClickThrough(ignore: boolean): Promise<void> {
  if (isTauri) await invoke('set_click_through', { ignore });
}

export async function startDragging(): Promise<void> {
  if (isTauri) await getCurrentWindow().startDragging();
}

export async function onCursor(cb: (e: CursorEvent) => void): Promise<UnlistenFn> {
  return isTauri ? listen<CursorEvent>(EVENTS.cursor, (e) => cb(e.payload)) : noop;
}

export async function onScale(cb: (scale: number) => void): Promise<UnlistenFn> {
  return isTauri ? listen<number>(EVENTS.scale, (e) => cb(e.payload)) : noop;
}

export async function onVisibility(cb: (visible: boolean) => void): Promise<UnlistenFn> {
  return isTauri ? listen<boolean>(EVENTS.visibility, (e) => cb(e.payload)) : noop;
}
