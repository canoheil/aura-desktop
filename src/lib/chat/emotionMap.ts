// Emotion tag → one-shot animation (played once before/while talking) + halo state
// (docs/CHARACTER.md, table "احساسات و انیمیشن‌ها"). Tags without their own animation yet (batch 2) map to
// the halo only.
import type { HaloState } from '../character/halo';

export type EmotionAction = 'happy' | 'sad' | 'thinking';

export interface EmotionReaction {
  action: EmotionAction | null;
  halo: HaloState;
}

const MAP: Record<string, EmotionReaction> = {
  neutral: { action: null, halo: 'calm' },
  smile: { action: 'happy', halo: 'happy' },
  happy: { action: 'happy', halo: 'happy' },
  smirk: { action: null, halo: 'happy' },
  wink: { action: null, halo: 'happy' },
  sad: { action: 'sad', halo: 'calm' },
  thinking: { action: 'thinking', halo: 'thinking' },
  annoyed: { action: null, halo: 'annoyed' },
  surprised: { action: null, halo: 'happy' },
  shy: { action: null, halo: 'happy' },
  sleepy: { action: null, halo: 'sleepy' },
};

export function emotionReaction(emotion: string): EmotionReaction {
  return MAP[emotion.trim().toLowerCase()] ?? MAP.neutral;
}
