// Token estimate for the long-message guard, mirroring src-tauri/src/tokens.rs (`estimate_tokens`): ~3.5
// chars/token for Latin text, ~1.7 for Persian. Rust refuses a message whose turn costs more than half the
// room (`Budget.inputMax`); the UI checks the same number first so nothing is sent just to be refused.
import type { Budget } from '../ipc/chat';

const ARABIC_SCRIPT = /[\u0600-\u06FF\u0750-\u077F\u08A0-\u08FF\uFB50-\uFDFF\uFE70-\uFEFF]/u;
/** Role markers etc. per message (tokens.rs `PER_MESSAGE_TOKENS`). */
export const PER_MESSAGE_TOKENS = 5;

export function estimateTokens(text: string): number {
  let arabic = 0;
  let other = 0;
  for (const ch of text) {
    if (ARABIC_SCRIPT.test(ch)) arabic++;
    else other++;
  }
  return Math.ceil(arabic / 1.7 + other / 3.5);
}

/** What a message would cost as a turn (scaled like Rust does; `turnOverhead` already includes the markers). */
export function turnCost(text: string, budget: Pick<Budget, 'ratio' | 'turnOverhead'>): number {
  return budget.turnOverhead + Math.ceil(estimateTokens(text.trim()) * budget.ratio);
}

/** How full the message is relative to the limit, 0..∞ (> 1 = would be refused). */
export function inputFill(text: string, budget: Pick<Budget, 'ratio' | 'turnOverhead' | 'inputMax'> | null): number {
  if (!budget || budget.inputMax <= 0 || !text.trim()) return 0;
  return turnCost(text, budget) / budget.inputMax;
}
