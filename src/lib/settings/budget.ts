// Budget chart segments (settings window, BudgetChart.svelte). Pure: unit-tested in budget.test.ts.
import type { Budget } from '../ipc/chat';

export type SegmentId = 'persona' | 'memory' | 'history' | 'free' | 'reply' | 'safety';

export interface Segment {
  id: SegmentId;
  label: string;
  tokens: number;
  /** Share of num_ctx, 0..1 (all shares add up to at most 1). */
  share: number;
}

/**
 * In prompt order: instructions, memory (phase 4), the conversation, what's still free for it, the reply
 * share and the safety margin. If the instructions alone don't fit (tiny num_ctx), the later parts shrink.
 */
export function budgetSegments(b: Budget): Segment[] {
  const total = Math.max(1, b.numCtx);
  const history = Math.min(b.history, b.room);
  const parts: [SegmentId, string, number][] = [
    ['persona', 'دستورهای Aura', b.persona],
    ['memory', 'حافظه', b.memory],
    ['history', 'گفتگو', history],
    ['free', 'جای خالی', Math.max(0, b.room - history)],
    ['reply', 'جواب', b.reply],
    ['safety', 'حاشیه امن', b.safety],
  ];
  let left = total;
  return parts
    .filter(([id, , tokens]) => id !== 'memory' || tokens > 0)
    .map(([id, label, tokens]) => {
      const shown = Math.min(tokens, left);
      left -= shown;
      return { id, label, tokens, share: shown / total };
    });
}
