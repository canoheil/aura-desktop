# 🏗️ معماری Aura Desktop

## نمای کلی

```
┌──────────────────────────── Windows ─────────────────────────────┐
│                                                                  │
│  ┌──────── Character Window (شفاف، همیشه رو) ─────────┐          │
│  │  Svelte 5 + TypeScript                              │          │
│  │  ┌───────────────┐  ┌────────────────────────────┐  │          │
│  │  │ CharacterView │  │ ChatBubble / ChatInput     │  │          │
│  │  │  PixiJS v8    │  │ History panel, RTL         │  │          │
│  │  │  Live2D       │  │ Tool-confirm bubble        │  │          │
│  │  │  Halo (FX)    │  └────────────────────────────┘  │          │
│  │  └───────────────┘                                  │          │
│  └──────────────▲──────────────────────────────────────┘          │
│                 │  Tauri IPC (commands, events, Channel)          │
│  ┌──────────────┴─────────── Rust Core ────────────────────────┐  │
│  │  ai/        کلاینت OpenAI-compatible، استریم SSE، پروفایل‌ها │  │
│  │  persona/   Prompt Builder، صمیمیت، Mood                     │  │
│  │  memory/    SQLite: تاریخچه، Facts، خلاصه‌ها                 │  │
│  │  tools/     رجیستری ابزارها، مجوزها، حلقه Tool Calling      │  │
│  │  proactive/ زمان‌بند، تریگرها، محدودیت‌ها                    │  │
│  │  window/    Click-through، ردیابی موس، موقعیت                │  │
│  │  secrets    Windows Credential Manager (keyring)             │  │
│  └──────────────────────────────┬──────────────────────────────┘  │
│                                 │ HTTPS / HTTP                    │
└─────────────────────────────────┼─────────────────────────────────┘
                                  ▼
        Gemini · OpenRouter · OpenAI · 9router (localhost:20128) · Ollama
```

### اصول طراحی

1. **همه درخواست‌های AI از سمت Rust فرستاده می‌شن.** WebView هیچ‌وقت مستقیم به سرویس AI وصل نمی‌شه. نتیجه‌ش اینه که مشکل CORS (مثلاً با localhost) پیش نمیاد و کلید API هیچ‌وقت به JavaScript نمی‌رسه.
2. **رندرر کاراکتر قابل تعویضه.** فرانت‌اند فقط با رابط `CharacterRenderer` کار می‌کنه، نه مستقیم با Live2D.
3. **سرویس‌ها قابل تعویضن.** هر سرویس فقط یه پروفایله (آدرس + مدل + کلید). منطق اختصاصی هر سرویس توی کد نیست.
4. **همه‌چی لوکاله.** حافظه، تنظیمات و تاریخچه روی سیستم خودت می‌مونه.
5. **سبک.** وقتی بیکاره FPS پایین میاد و وقتی مخفیه رندر متوقف می‌شه.

---

## ساختار پوشه‌ها

```
aura-desktop/
├── src-tauri/                  # Rust core
│   ├── src/
│   │   ├── main.rs
│   │   ├── lib.rs              # ثبت پلاگین‌ها، commands و state
│   │   ├── config.rs           # تنظیمات کلی (JSON در %APPDATA%)
│   │   ├── secrets.rs          # keyring wrapper
│   │   ├── ai/
│   │   │   ├── mod.rs
│   │   │   ├── profile.rs      # ProviderProfile
│   │   │   ├── openai_compat.rs# /chat/completions، /models
│   │   │   ├── stream.rs       # پارس SSE → ChatEvent
│   │   │   └── types.rs        # Message، ToolCall، ...
│   │   ├── persona/
│   │   │   ├── prompt.rs       # Prompt Builder
│   │   │   ├── affection.rs
│   │   │   └── mood.rs
│   │   ├── memory/
│   │   │   ├── db.rs           # rusqlite + migrations
│   │   │   ├── history.rs
│   │   │   ├── facts.rs
│   │   │   └── summarize.rs
│   │   ├── tools/
│   │   │   ├── registry.rs
│   │   │   ├── permissions.rs
│   │   │   ├── runner.rs       # حلقه Tool Calling
│   │   │   └── builtin/        # datetime، reminders، launch_app، notes، ...
│   │   ├── proactive/
│   │   │   ├── engine.rs
│   │   │   └── triggers.rs
│   │   └── window/
│   │       ├── click_through.rs
│   │       └── cursor.rs
│   ├── capabilities/           # مجوزهای Tauri v2
│   └── tauri.conf.json
├── src/                        # Svelte frontend
│   ├── windows/
│   │   ├── character/          # پنجره اصلی شفاف
│   │   └── settings/           # پنجره تنظیمات (پنجره عادی)
│   ├── lib/
│   │   ├── renderer/
│   │   │   ├── CharacterRenderer.ts   # رابط
│   │   │   ├── Live2DRenderer.ts
│   │   │   ├── halo/                  # Halo FX (Pixi filters)
│   │   │   └── modelContract.ts       # نام پارامترها و حالت‌ها
│   │   ├── chat/
│   │   │   ├── ChatBubble.svelte
│   │   │   ├── ChatInput.svelte
│   │   │   ├── HistoryPanel.svelte
│   │   │   └── emotionParser.ts       # پارسر تگ‌های استریم
│   │   ├── ipc/                # wrapperهای تایپ‌دار برای commands
│   │   ├── i18n/               # fa.json، en.json
│   │   └── stores/
│   └── app.css
├── public/
│   └── live2d/                 # live2dcubismcore.min.js (gitignored، دانلود دستی)
├── models/                     # مدل‌های Live2D (gitignored به جز aura/)
│   ├── samples/                # Hiyori و...
│   └── aura/                   # مدل اختصاصی (فاز ۷)
├── assets/
│   └── reference/              # شیت کاراکتر و مرجع‌ها
└── docs/
```

---

## 🪟 پنجره‌ها

### Character Window
| تنظیم | مقدار |
|---|---|
| `transparent` | `true` |
| `decorations` | `false` |
| `alwaysOnTop` | `true` |
| `skipTaskbar` | `true` |
| `shadow` | `false` |
| `resizable` | `false` (اندازه از تنظیمات Scale میاد) |
| اندازه پیش‌فرض | حدود 720×1000 (کاراکتر سمت راست، حباب چت سمت چپ) |
| موقعیت پیش‌فرض | پایین‌راست، بالای تسک‌بار |

### Settings Window
یه پنجره عادی با تب‌های: سرویس‌ها، شخصیت، رفتار، ظاهر، ابزارها، حافظه، درباره.

---

## 🖱️ Click-through پیکسلی

مشکل اینه که پنجره شفاف مستطیلیه، ولی کاربر باید بتونه روی فضای خالی دور کاراکتر روی برنامه‌های پشتش کلیک کنه.

```
Rust thread (حدود 30Hz)                  Frontend
───────────────────────                  ────────
GetCursorPos + window rect
  │ emit("cursor", {x, y, inside})  ──▶  1. ردیابی چشم (حتی بیرون پنجره)
  │                                      2. اگر inside:
  │                                         hitTest(x, y)
  │                                         = پیکسل غیرشفاف کاراکتر یا UI؟
  │  ◀── invoke("set_click_through", !hit)
  ▼
window.set_ignore_cursor_events(bool)
```

- Hit test روی آلفای کاراکتر و مستطیل‌های UI (حباب و ورودی) انجام می‌شه.
- تغییر حالت فقط وقتی فرستاده می‌شه که حالت واقعاً عوض شده باشه.
- همین جریان موقعیت موس برای «نگاه به موس» هم استفاده می‌شه.

---

## 🎭 رابط CharacterRenderer

```ts
export type Emotion =
  | 'neutral' | 'smile' | 'smirk' | 'wink' | 'surprised'
  | 'sad' | 'annoyed' | 'shy' | 'sleepy' | 'thinking';

export type HaloState =
  | 'calm' | 'thinking' | 'speaking' | 'happy'
  | 'annoyed' | 'sleepy' | 'offline';

export interface CharacterRenderer {
  load(modelUrl: string): Promise<void>;
  setEmotion(e: Emotion, opts?: { durationMs?: number }): void;
  playMotion(group: 'Idle' | 'TapHead' | 'TapBody' | 'Greet' | 'Think'): void;
  lookAt(x: number, y: number): void;       // مختصات صفحه
  setMouthOpen(v: number): void;            // 0..1 برای lip-sync
  setHalo(state: HaloState): void;
  hitTest(x: number, y: number): 'head' | 'body' | null;
  isOpaqueAt(x: number, y: number): boolean; // برای click-through
  setScale(s: number): void;
  setFrameRate(fps: number): void;          // بیکاری = FPS پایین
  destroy(): void;
}
```

پیاده‌سازی نسخه ۱ `Live2DRenderer` روی **PixiJS v8 + `untitled-pixi-live2d-engine`** (مجوز MIT، پشتیبانی Cubism 2 تا 5) ساخته می‌شه. اگه به مشکل بخوریم، گزینه جایگزین **Cubism SDK for Web** رسمیه.

> ⚖️ **مجوز:** فایل `live2dcubismcore.min.js` نرم‌افزار انحصاری Live2D هست. باید از سایت Live2D دانلود بشه و داخل `public/live2d/` گذاشته بشه، ولی **توی گیت کامیت نمی‌شه**. مدل‌های نمونه (Hiyori و...) هم تحت «Free Material License» هستن و کامیت نمی‌شن.

---

## 💬 جریان یک پیام

```
کاربر تایپ می‌کنه
   │
   ▼
invoke("chat_send", { text, channel })
   │
   ▼  Rust
1. ذخیره پیام کاربر در history
2. Prompt Builder:
     [system] هسته شخصیت Aura
     [system] سطح صمیمیت + Mood فعلی
     [system] زمان و تاریخ، زبان رابط
     [system] Factهای مرتبط از حافظه
     [system] خلاصه گفتگوهای قبلی
     [...]    N پیام آخر (تا جایی که بودجه توکن اجازه بده)
     [user]   پیام جدید
3. POST {base_url}/chat/completions  (stream: true، tools: [...])
4. پارس SSE ─┬─▶ delta متن   ──▶ Channel: { type: "delta", text }
             ├─▶ tool_calls  ──▶ بررسی مجوز ─▶ (تأیید کاربر؟) ─▶ اجرا ─▶ برگشت به ۳
             └─▶ [DONE]      ──▶ Channel: { type: "done" }
5. ذخیره پاسخ + به‌روزرسانی صمیمیت و Mood
   │
   ▼  Frontend
emotionParser: تگ‌های [[emo:x]] رو از متن جدا می‌کنه
   ├─▶ renderer.setEmotion(x)
   ├─▶ متن تمیز ──▶ ChatBubble (افکت تایپ)
   └─▶ setMouthOpen() هم‌زمان با نمایش کاراکترها
```

### رویدادهای Channel

```ts
type ChatEvent =
  | { type: 'start'; messageId: string }
  | { type: 'delta'; text: string }
  | { type: 'tool_request'; id: string; tool: string; args: unknown; needsConfirm: boolean }
  | { type: 'tool_result'; id: string; ok: boolean; summary: string }
  | { type: 'done'; usage?: { prompt: number; completion: number } }
  | { type: 'error'; kind: 'network' | 'auth' | 'rate_limit' | 'provider' | 'cancelled'; message: string };
```

### Commandهای اصلی IPC

| Command | کار |
|---|---|
| `chat_send` / `chat_cancel` | ارسال پیام و لغو پاسخ |
| `history_list` / `history_clear` | تاریخچه |
| `profiles_list` / `profile_save` / `profile_delete` / `profile_activate` | پروفایل‌های سرویس |
| `profile_test` | تست اتصال، لیست مدل‌ها و تست tools |
| `secret_set` / `secret_delete` | کلید API (کلید هیچ‌وقت به فرانت برنمی‌گرده) |
| `settings_get` / `settings_set` | تنظیمات |
| `memory_facts_list` / `memory_fact_update` / `memory_fact_delete` | حافظه |
| `tool_confirm` | پاسخ کاربر به درخواست مجوز |
| `set_click_through` | Click-through |

### رویدادهای سراسری (Rust → Frontend)

`cursor`، `proactive_message`، `reminder_due`، `profile_changed`، `settings_changed`

---

## 🧩 حافظه (SQLite)

مسیر: `%APPDATA%\aura-desktop\aura.db`

```sql
CREATE TABLE messages (
  id INTEGER PRIMARY KEY,
  role TEXT NOT NULL,            -- user | assistant | tool | proactive
  content TEXT NOT NULL,
  emotion TEXT,
  profile_id TEXT,
  created_at INTEGER NOT NULL
);

CREATE TABLE facts (
  id INTEGER PRIMARY KEY,
  content TEXT NOT NULL,         -- "اسم کاربر کانو است"
  category TEXT,                 -- identity | preference | event | other
  importance INTEGER DEFAULT 1,  -- 1..5
  created_at INTEGER NOT NULL,
  last_used_at INTEGER
);

CREATE TABLE summaries (
  id INTEGER PRIMARY KEY,
  from_message_id INTEGER,
  to_message_id INTEGER,
  content TEXT NOT NULL,
  created_at INTEGER NOT NULL
);

CREATE TABLE reminders (
  id INTEGER PRIMARY KEY,
  text TEXT NOT NULL,
  due_at INTEGER NOT NULL,
  status TEXT DEFAULT 'pending'  -- pending | fired | cancelled
);

CREATE TABLE kv (                -- affection، mood، آمار
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
```

- **Facts** هم توسط خود Aura با ابزار `remember` ثبت می‌شن و هم دستی از تنظیمات.
- در نسخه ۱ همه Factهای مهم (importance ≥ 3) و چندتا از آخرین‌ها وارد پرامپت می‌شن. جستجوی معنایی با embedding بعداً اضافه می‌شه.
- **خلاصه‌سازی:** وقتی پیام‌های خلاصه‌نشده از آستانه رد بشن، با «مدل کمکی» پروفایل (اگه تعریف شده باشه) خلاصه می‌شن.

---

## 🛠️ Tool Calling

```rust
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: serde_json::Value,     // JSON Schema
    pub default_permission: Permission,    // Auto | Confirm | Blocked
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn def(&self) -> &ToolDef;
    async fn run(&self, args: serde_json::Value, ctx: &ToolCtx) -> anyhow::Result<serde_json::Value>;
}
```

| ابزار | مجوز پیش‌فرض |
|---|---|
| `get_datetime`، `system_info`، `list_reminders`، `notes_search` | خودکار |
| `set_reminder`، `cancel_reminder`، `notes_create`، `remember`، `forget` | خودکار |
| `open_url`، `launch_app`، `read_clipboard` | با تأیید |

- حداکثر ۵ دور Tool Calling برای هر پیام.
- `launch_app` فقط برنامه‌های لیست سفید و میانبرهای منوی Start رو باز می‌کنه. **اجرای دستور شل دلخواه وجود نداره.**
- اگه کاربر «همیشه» رو بزنه، مجوز اون ابزار (یا اون برنامه خاص) ذخیره می‌شه.

---

## 🗨️ موتور Proactive

```
هر ۱ دقیقه:
  اگر level == off                → رد
  اگر ساعات سکوت                  → رد
  اگر برنامه تمام‌صفحه یا Focus Assist (SHQueryUserNotificationState) → رد
  اگر سهمیه ساعتی یا روزانه پر شده → رد
  تریگرها رو بررسی کن:
    - first_of_day    (اولین فعالیت امروز)
    - welcome_back    (GetLastInputInfo: بیکاری بیشتر از ۳۰ دقیقه و حالا برگشته)
    - long_session    (بیشتر از ۲ ساعت فعالیت بدون وقفه)
    - musing          (فقط سطح «زیاد»، تصادفی)
  تریگر برنده → درخواست کوتاه به AI → emit("proactive_message")
```

| سطح | حداکثر پیام در روز (به جز یادآوری‌ها) |
|---|---|
| خاموش | ۰ |
| کم | ۳ |
| معمولی | ۸ |
| زیاد | ۱۵ |

> یادآوری‌ها همیشه نمایش داده می‌شن، صرف‌نظر از سطح Proactive (به جز ساعات سکوت، که در اون صورت فقط نوتیفیکیشن ویندوز نشون داده می‌شه).

---

## 📦 وابستگی‌های اصلی

**Rust:** `tauri` v2، `reqwest` (stream، rustls)، `eventsource-stream`، `tokio`، `serde`/`serde_json`، `rusqlite` (bundled)، `keyring`، `windows` (Win32 API)، `chrono`، `anyhow`/`thiserror`

**پلاگین‌های Tauri:** `global-shortcut`، `single-instance`، `autostart`، `notification`، `opener`، `window-state`، `updater`، tray (داخلی v2)

**Frontend:** `svelte` 5، `vite`، `typescript`، `@tauri-apps/api` v2، `pixi.js` v8، `untitled-pixi-live2d-engine`، فونت `Vazirmatn`

---

## 🧪 محیط توسعه (Windows)

1. Rust stable (`rustup`)
2. Node.js 20+ و pnpm
3. Visual Studio Build Tools (Desktop development with C++)
4. WebView2 (روی ویندوز ۱۰ و ۱۱ از قبل نصبه)
5. دانلود `live2dcubismcore.min.js` و قراردادنش در `public/live2d/`
6. دانلود یه مدل نمونه Live2D و قراردادنش در `models/samples/`

```bash
pnpm install
pnpm tauri dev
```

بیلدهای نصاب ویندوز هم توسط GitHub Actions (`windows-latest`) ساخته می‌شن.
