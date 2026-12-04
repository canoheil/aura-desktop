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

/** The text a tool works on (a fact, a reminder), quoted on a new line for the confirm bubble. */
function quoted(args: Record<string, unknown>): string {
  const v = args.fact ?? args.text;
  if (typeof v !== 'string' || !v.trim()) return '';
  const t = v.trim();
  return `\n«${t.length > 120 ? `${t.slice(0, 119)}…` : t}»`;
}

/** A reminder's time for the note: "14:25" today, else with the day ("Fri 09:00" / "جمعه ۹:۰۰"). */
export function reminderTime(ms: number, lang: Lang, now = Date.now()): string {
  const locale = lang === 'fa' ? 'fa-IR' : 'en-GB';
  const d = new Date(ms);
  const time = d.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' });
  if (d.toDateString() === new Date(now).toDateString()) return time;
  const days = (ms - now) / 86_400_000;
  const day = days < 6 ? d.toLocaleDateString(locale, { weekday: 'long' }) : d.toLocaleDateString(locale, { month: 'short', day: 'numeric' });
  return `${day} ${time}`;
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
  /** "Fresh start" button and its tooltip. */
  freshStart: string;
  freshStartHint: string;
  /** Divider in the history: older messages are no longer sent to the model. */
  windowDivider: string;
  /** Under the input box when the message is longer than the model can take. */
  inputTooLong: string;
  you: string;
  aura: string;
  partial: string;
  wakingUp: string;
  offline: string;
  /** First words after the setup (with a wave). */
  firstHello: string;
  openSettings: string;
  /** Faint line under the bubble after a memory pass learned something; clicking opens the memory tab. */
  memoryHint: string;
  memoryHintTitle: string;
  /** The confirm bubble when a tool asks first. */
  confirm: {
    question: (tool: string, args: Record<string, unknown>) => string;
    yes: string;
    always: string;
    alwaysHint: string;
    no: string;
  };
  /** Muted note under the reply after a reminder was set ("⏰ 14:25"). */
  reminderSet: (when: string) => string;
  /** Aura's own lines for errors and notes (spoken in character, short). */
  err: {
    unreachable: string;
    modelMissing: (model: string) => string;
    noModels: string;
    tooLong: string;
    inputTooLong: string;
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
    freshStart: 'شروع تازه',
    freshStartHint: 'گفتگو اینجا می‌مونه، ولی Aura از این به بعد از صفر شروع می‌کنه',
    windowDivider: 'بالاتر از اینجا رو فقط خلاصه‌وار یادمه',
    inputTooLong: 'این پیام برای حافظه این مدل زیادی بلنده؛ کوتاه‌ترش کن.',
    you: 'تو',
    aura: 'Aura',
    partial: 'نصفه',
    wakingUp: 'دارم بیدار می‌شم…',
    offline: 'Ollama در دسترس نیست',
    firstHello: 'سلام! من اینجام. هر وقت خواستی روم کلیک کن یا Ctrl+Alt+A رو بزن.',
    openSettings: 'تنظیمات',
    memoryHint: 'یادم موند ✓',
    memoryHintTitle: 'دیدن چیزایی که یادمه',
    confirm: {
      question: (tool, args) => {
        const q = quoted(args);
        switch (`${tool}:${String(args.action ?? '')}`) {
          case 'memory:forget':
            return `اینو فراموش کنم؟${q}`;
          case 'reminder:list':
            return 'یادآورهات رو نگاه کنم؟';
          case 'reminder:cancel':
            return `این یادآور رو لغو کنم؟${q}`;
        }
        if (tool === 'memory') return `اینو یادم بمونه؟${q}`;
        if (tool === 'reminder') return `یادآور بذارم؟${q}`;
        if (tool === 'system_info') return 'وضعیت سیستمت رو نگاه کنم؟';
        return `اجازه هست از «${tool}» استفاده کنم؟`;
      },
      yes: 'بله',
      always: 'همیشه',
      alwaysHint: 'از این به بعد برای این کار نپرس',
      no: 'نه',
    },
    reminderSet: (when) => `⏰ ${when}`,
    err: {
      unreachable: 'به Ollama وصل نمی‌شم. روشنه؟',
      modelMissing: (m) => `مدل ${m || 'انتخاب‌شده'} نصب نیست. از تنظیمات دانلودش کن یا یکی دیگه انتخاب کن.`,
      noModels: 'هیچ مدلی نصب نیست. از تنظیمات یکی دانلود کن.',
      tooLong: 'این یکی برام زیادی طولانیه. کوتاه‌ترش کن.',
      inputTooLong: 'این همه رو یه‌جا نمی‌تونم بخونم. کوتاه‌ترش کن یا تیکه‌تیکه بفرست.',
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
    freshStart: 'Fresh start',
    freshStartHint: 'The conversation stays here, but Aura starts over from now on',
    windowDivider: 'Above this I only remember the gist',
    inputTooLong: "Too long for this model's memory; shorten it.",
    you: 'You',
    aura: 'Aura',
    partial: 'cut off',
    wakingUp: 'Waking up…',
    offline: 'Ollama is not reachable',
    firstHello: "Hi! I'm here. Click me or press Ctrl+Alt+A whenever you want to talk.",
    openSettings: 'Settings',
    memoryHint: 'Noted ✓',
    memoryHintTitle: 'See what I remember',
    confirm: {
      question: (tool, args) => {
        const q = quoted(args);
        switch (`${tool}:${String(args.action ?? '')}`) {
          case 'memory:forget':
            return `Forget this?${q}`;
          case 'reminder:list':
            return 'Look at your reminders?';
          case 'reminder:cancel':
            return `Cancel this reminder?${q}`;
        }
        if (tool === 'memory') return `Remember this?${q}`;
        if (tool === 'reminder') return `Set a reminder?${q}`;
        if (tool === 'system_info') return 'Check how your PC is doing?';
        return `May I use “${tool}”?`;
      },
      yes: 'Yes',
      always: 'Always',
      alwaysHint: "Don't ask again for this",
      no: 'No',
    },
    reminderSet: (when) => `⏰ ${when}`,
    err: {
      unreachable: "I can't reach Ollama. Is it running?",
      modelMissing: (m) => `The model ${m || ''} isn't installed. Download it or pick another one in Settings.`.replace('  ', ' '),
      noModels: 'No model is installed. Download one in Settings.',
      tooLong: "That's too long for me. Try something shorter.",
      inputTooLong: "That's too much to read in one go. Shorten it or send it in parts.",
      timeout: 'That took too long. Ask me again?',
      provider: 'Something broke. This model may be too heavy for this PC; try a smaller one or a lower num_ctx.',
      incomplete: 'I lost my train of thought…',
      empty: '…',
    },
  },
};
