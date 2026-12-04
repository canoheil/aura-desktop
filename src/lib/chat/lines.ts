// Pure helpers for what the bubble says and how long it stays.
import type { ErrorKind } from '../ipc/chat';
import type { Strings } from './lang';

/** How long a finished bubble stays: ~reading time, 6–30 s. */
export function readingTimeMs(chars: number): number {
  return Math.min(30_000, Math.max(6000, 4000 + chars * 60));
}

export function errorLine(t: Strings, kind: ErrorKind, message: string, model: string): string {
  switch (kind) {
    case 'unreachable':
      return t.err.unreachable;
    case 'model_missing': {
      if (/no models/i.test(message)) return t.err.noModels;
      const named = /model\s+["'“]?([^"'”\s,]+)["'”]?\s+not found/i.exec(message)?.[1];
      return t.err.modelMissing(named ?? model);
    }
    case 'too_long':
      return t.err.tooLong;
    case 'input_too_long':
      return t.err.inputTooLong;
    case 'timeout':
      return t.err.timeout;
    case 'cancelled':
      return '';
    default:
      return t.err.provider;
  }
}

