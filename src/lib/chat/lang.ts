// UI language follows the conversation: the language of the user's last message (> 30% Persian/Arabic
// letters → fa, docs/CHARACTER.md "زبان"), else the system language.

export type Lang = 'fa' | 'en';

const ARABIC_SCRIPT = /[\u0600-\u06FF\u0750-\u077F\u08A0-\u08FF\uFB50-\uFDFF\uFE70-\uFEFF]/u;
const LETTER = /\p{L}/u;

export function detectLang(text: string): Lang | null {
  let letters = 0;
  let persian = 0;
  for (const ch of text) {
    if (!LETTER.test(ch)) continue;
    letters++;
    if (ARABIC_SCRIPT.test(ch)) persian++;
  }
  if (letters === 0) return null;
  return persian / letters > 0.3 ? 'fa' : 'en';
}

export function systemLang(): Lang {
  const langs = typeof navigator === 'undefined' ? [] : (navigator.languages ?? [navigator.language]);
  return langs.some((l) => /^(fa|prs|tg)\b/i.test(l)) ? 'fa' : 'en';
}

export interface Strings {
  placeholder: string;
  send: string;
  stop: string;
  history: string;
  close: string;
  historyTitle: string;
  historyEmpty: string;
  clear: string;
  clearConfirm: string;
  you: string;
  aura: string;
  partial: string;
  wakingUp: string;
  offline: string;
  /** Aura's own lines for errors and notes (spoken in character, short). */
  err: {
    unreachable: string;
    modelMissing: (model: string) => string;
    noModels: string;
    tooLong: string;
    timeout: string;
    provider: string;
    incomplete: string;
    empty: string;
  };
}

export const STRINGS: Record<Lang, Strings> = {
  fa: {
    placeholder: 'یه چیزی بگو…',
    send: 'بفرست (Enter)',
    stop: 'بسه',
    history: 'تاریخچه',
    close: 'بستن (Esc)',
    historyTitle: 'تاریخچه گفتگو',
    historyEmpty: 'هنوز حرفی نزدیم.',
    clear: 'پاک کردن',
    clearConfirm: 'مطمئنی؟',
    you: 'تو',
    aura: 'Aura',
    partial: 'نصفه',
    wakingUp: 'دارم بیدار می‌شم…',
    offline: 'Ollama در دسترس نیست',
    err: {
      unreachable: 'به Ollama وصل نمی‌شم. روشنه؟',
      modelMissing: (m) => `مدل ${m || 'انتخاب‌شده'} نصب نیست. با «ollama pull ${m || 'gemma4:e2b'}» نصبش کن.`,
      noModels: 'هیچ مدلی نصب نیست. با «ollama pull gemma4:e2b» یکی نصب کن.',
      tooLong: 'این یکی برام زیادی طولانیه. کوتاه‌ترش کن.',
      timeout: 'خیلی طول کشید… یه بار دیگه بپرس.',
      provider: 'یه چیزی خراب شد. شاید این مدل برای این سیستم سنگینه؛ یه مدل کوچیک‌تر یا num_ctx کمتر رو امتحان کن.',
      incomplete: 'حرفم نصفه موند…',
      empty: '…',
    },
  },
  en: {
    placeholder: 'Say something…',
    send: 'Send (Enter)',
    stop: 'Stop',
    history: 'History',
    close: 'Close (Esc)',
    historyTitle: 'Conversation',
    historyEmpty: "We haven't talked yet.",
    clear: 'Clear',
    clearConfirm: 'Sure?',
    you: 'You',
    aura: 'Aura',
    partial: 'cut off',
    wakingUp: 'Waking up…',
    offline: 'Ollama is not reachable',
    err: {
      unreachable: "I can't reach Ollama. Is it running?",
      modelMissing: (m) => `The model ${m || ''} isn't installed. Run "ollama pull ${m || 'gemma4:e2b'}".`.replace('  ', ' '),
      noModels: 'No model is installed. Run "ollama pull gemma4:e2b".',
      tooLong: "That's too long for me. Try something shorter.",
      timeout: 'That took too long. Ask me again?',
      provider: 'Something broke. This model may be too heavy for this PC; try a smaller one or a lower num_ctx.',
      incomplete: 'I lost my train of thought…',
      empty: '…',
    },
  },
};
