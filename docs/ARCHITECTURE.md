# 🏗️ معماری Aura Desktop

## نمای کلی

```
┌──────────────────────────── Windows ─────────────────────────────┐
│                                                                  │
│  ┌──────── Character Window (شفاف، همیشه رو) ─────────┐          │
│  │  Svelte 5 + TypeScript                              │          │
│  │  ┌────────────────┐  ┌───────────────────────────┐  │          │
│  │  │ CharacterView  │  │ ChatBubble / ChatInput    │  │          │
│  │  │  PixiJS v8     │  │ History panel, RTL        │  │          │
│  │  │  SpriteRenderer│  │ Tool-confirm bubble       │  │          │
│  │  │  Director      │  └───────────────────────────┘  │          │
│  │  │  Halo (FX)     │                                 │          │
│  │  └────────────────┘                                 │          │
│  └──────────────▲──────────────────────────────────────┘          │
│                 │  Tauri IPC (commands، events، Channel)          │
│  ┌──────────────┴─────────── Rust Core ────────────────────────┐  │
│  │  ai/        ChatProvider trait ← OllamaProvider (v1)         │  │
│  │  persona/   Prompt Builder، صمیمیت، Mood                     │  │
│  │  memory/    SQLite: تاریخچه، Facts، خلاصه‌ها                 │  │
│  │  tools/     رجیستری ابزارها، مجوزها، حلقه Tool Calling      │  │
│  │  proactive/ زمان‌بند، تریگرها، محدودیت‌ها                    │  │
│  │  window/    Click-through، موقعیت                            │  │
│  └──────────────────────────────┬──────────────────────────────┘  │
│                                 │ HTTP (NDJSON stream)            │
│                                 ▼                                 │
│                      Ollama  ·  localhost:11434                   │
└──────────────────────────────────────────────────────────────────┘
```

### اصول طراحی

1. **همه درخواست‌های AI از سمت Rust فرستاده می‌شن.** WebView هیچ‌وقت مستقیم به Ollama وصل نمی‌شه. این‌جوری مشکل CORS پیش نمیاد و بعداً که کلید API اضافه بشه، هیچ‌وقت به JavaScript نمی‌رسه.
2. **سرویس AI پشت یه trait تعریف می‌شه.** نسخه ۱ فقط `OllamaProvider` داره، ولی بقیه کد با `ChatProvider` کار می‌کنه. برای اضافه کردن Gemini یا 9router بعداً کافیه یه پیاده‌سازی جدید (`OpenAiCompatProvider`) نوشته بشه.
3. **انیمیشن‌ها با داده تعریف می‌شن.** کد اسم فریم‌ها رو نمی‌دونه و همه‌چی از `manifest.json` خونده می‌شه. انیمیشن جدید = import + یه خط در جدول نگاشت.
4. **همه‌چی لوکاله.** حافظه، تنظیمات، تاریخچه و خود مدل AI روی سیستم خودت می‌مونن.
5. **سبک.** وقتی بیکاره FPS پایین میاد و وقتی مخفیه رندر متوقف می‌شه.

---

## ساختار پوشه‌ها

```
aura-desktop/
├── src-tauri/                  # Rust core
│   ├── src/
│   │   ├── main.rs
│   │   ├── lib.rs              # ثبت پلاگین‌ها، commands و state
│   │   ├── config.rs           # تنظیمات (JSON در %APPDATA%)
│   │   ├── ai/
│   │   │   ├── mod.rs          # ChatProvider trait، ChatEvent
│   │   │   ├── types.rs        # Message، ToolCall، ToolDef، ...
│   │   │   └── ollama.rs       # /api/chat (NDJSON)، /api/tags، /api/show، /api/version
│   │   ├── persona/
│   │   │   ├── prompt.rs       # Prompt Builder + بودجه توکن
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
│   │       └── click_through.rs
│   ├── capabilities/           # مجوزهای Tauri v2
│   └── tauri.conf.json
├── src/                        # Svelte frontend
│   ├── windows/
│   │   ├── character/          # پنجره اصلی شفاف
│   │   └── settings/           # پنجره تنظیمات (پنجره عادی)
│   ├── lib/
│   │   ├── character/
│   │   │   ├── manifest.ts         # تایپ و لودر manifest.json
│   │   │   ├── SpriteRenderer.ts   # PixiJS: نمایش فریم‌ها، crossfade، hit test
│   │   │   ├── Director.ts         # ماشین حالت انیمیشن (پایین)
│   │   │   ├── ambient.ts          # تنفس و شناور بودن با کد
│   │   │   ├── halo.ts             # هاله (Pixi Graphics + Glow filter)
│   │   │   └── emotionMap.ts       # نگاشت تگ احساس به انیمیشن
│   │   ├── chat/
│   │   │   ├── ChatBubble.svelte
│   │   │   ├── ChatInput.svelte
│   │   │   ├── HistoryPanel.svelte
│   │   │   └── emotionParser.ts    # پارسر تگ‌های استریم
│   │   ├── ipc/                # wrapperهای تایپ‌دار برای commands
│   │   ├── i18n/               # fa.json، en.json
│   │   └── stores/
│   └── app.css
├── public/
│   └── sprites/aura/           # فریم‌ها + manifest.json (خروجی tools/import_sprites.py)
├── tools/                      # اسکریپت‌های پایتون برای آماده‌سازی asset
│   ├── import_sprites.py
│   └── despill.py
├── assets/reference/           # شیت کاراکتر و مرجع‌ها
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
| اندازه پیش‌فرض | حدود 640×560 در مقیاس ۱۰۰٪ (کاراکتر سمت راست، حباب چت سمت چپ) |
| موقعیت پیش‌فرض | پایین‌راست، بالای تسک‌بار |

### Settings Window
یه پنجره عادی با تب‌های: سرویس AI، شخصیت، رفتار، ظاهر، ابزارها، حافظه، درباره.

---

## 🖱️ Click-through پیکسلی

مشکل اینه که پنجره شفاف مستطیلیه، ولی کاربر باید بتونه روی فضای خالی دور کاراکتر روی برنامه‌های پشتش کلیک کنه.

```
Rust thread (حدود 30Hz)                  Frontend
───────────────────────                  ────────
GetCursorPos + window rect
  │ emit("cursor", {x, y, inside})  ──▶  اگر inside:
  │                                        hit = renderer.isOpaqueAt(x, y)
  │                                              || داخل مستطیل حباب یا ورودی چت
  │  ◀── invoke("set_click_through", !hit)  (فقط وقتی حالت عوض بشه)
  ▼
window.set_ignore_cursor_events(bool)
```

برای `isOpaqueAt` از هر فریم یه **ماسک آلفای کوچیک‌شده** (یک‌چهارم اندازه) موقع لود ساخته می‌شه. ۸۴ فریم در این اندازه حدود ۶۵۰ کیلوبایت حافظه می‌گیرن.

---

## 🎞️ لایه کاراکتر

### SpriteRenderer

```ts
export interface SpriteRenderer {
  load(manifestUrl: string): Promise<void>;       // پیش‌لود همه فریم‌ها + ماسک‌ها
  show(action: ActionName, frame: number): void;  // فقط نمایش، بدون منطق زمان‌بندی
  crossfadeTo(action: ActionName, frame: number, ms?: number): void;
  setAmbient(offsetY: number, breathScale: number): void; // از ambient.ts
  setHalo(state: HaloState): void;
  isOpaqueAt(screenX: number, screenY: number): boolean;
  hitRegion(screenX: number, screenY: number): 'head' | 'body' | null; // سر = ۱۸٪ بالای بدن
  setScale(s: number): void;                      // ضربدر devicePixelRatio
  setFrameRate(fps: number): void;                // بیکاری = 30، انیمیشن = 60
  destroy(): void;
}
```

- **PixiJS v8:** یه `Sprite` که texture اون عوض می‌شه، به‌اضافه یه `Sprite` دوم فقط برای crossfade. هاله پشت کاراکتر کشیده می‌شه.
- **فیلتر texture:** `linear`. Pixi موقع آپلود texture آلفا رو premultiply می‌کنه، پس لبه‌ها حاشیه تیره پیدا نمی‌کنن.
- **HiDPI:** بوم با `devicePixelRatio` ساخته می‌شه. روی مقیاس ۱۵۰٪ ویندوز، اسپرایت ۱.۵ برابر بزرگ می‌شه (بخش رزولوشن در [SPRITES.md](SPRITES.md#️-محدودیتهای-شناختهشده)).

### 🎬 Animation Director

یه ماشین حالت که تصمیم می‌گیره چی پخش بشه. ورودی‌هاش رویدادهای اپ هستن و خروجیش دستورهای `show` و `crossfadeTo`.

```
               ┌──────────── هر 6–14s ────────────┐
               ▼                                   │
   ┌──────────────────┐  پایان دور  ┌────────────┐ │
   │  REST            │◀───────────│ idle (×1)  │─┘
   │  idle#0 + ambient│            └────────────┘
   └──┬───┬───┬───┬───┘
      │   │   │   └─ user_typing ──────▶ listening (loop)
      │   │   └───── request_sent ─────▶ thinking  (loop)
      │   └───────── emotion(tag) ─────▶ happy/sad/... (×1، بعد talk یا rest)
      └───────────── greet ────────────▶ wave (×1)

   thinking ── first_token ──▶ talk (loop) ── stream_done ──▶ [emotion ×1] ──▶ REST
   هر حالت ── error ──▶ error (یک‌باره، نگه داشتن فریم آخر ۳ ثانیه) ──▶ REST
```

| قانون | توضیح |
|---|---|
| جابه‌جایی عادی | در انتهای دور انیمیشن فعلی (فریم ۰ همه انیمیشن‌ها یکیه، پس پرشی نیست) |
| جابه‌جایی فوری | `user_typing`، `error`: crossfade صد و بیست میلی‌ثانیه‌ای |
| اولویت | error > listening > thinking > talk > emotion > greet > idle accent > rest |
| زمان‌بندی | `durations_ms` هر فریم از manifest، با ساعت `requestAnimationFrame` |
| تنفس | `ambient.ts` همیشه فعاله، حتی موقع پخش انیمیشن (با دامنه کمتر) |
| انیمیشن ناموجود | برگشت به fallback از `emotionMap.ts` (مثلاً `annoyed` → `sad`، و اگه اونم نبود → rest) |

---

## 💬 جریان یک پیام

```
کاربر تایپ می‌کنه ──▶ Director: listening
   │ Enter
   ▼
invoke("chat_send", { text, channel }) ──▶ Director: thinking
   │
   ▼  Rust
1. ذخیره پیام کاربر در history
2. Prompt Builder (بودجه = num_ctx پروفایل):
     [system] هسته شخصیت Aura
     [system] سطح صمیمیت + Mood فعلی
     [system] زمان و تاریخ، زبان رابط
     [system] Factهای مهم از حافظه
     [system] خلاصه گفتگوهای قبلی
     [...]    N پیام آخر (تا جایی که بودجه اجازه بده)
     [user]   پیام جدید
3. provider.chat(request) ── Ollama: POST /api/chat  (stream، tools، think، options.num_ctx، keep_alive)
4. پارس NDJSON ─┬─▶ message.thinking ──▶ Channel: { type: "thinking" }  (متنش نمایش داده نمی‌شه)
                ├─▶ message.content  ──▶ Channel: { type: "delta", text }
                ├─▶ tool_calls       ──▶ بررسی مجوز ─▶ (تأیید کاربر؟) ─▶ اجرا ─▶ برگشت به ۳
                └─▶ done: true       ──▶ Channel: { type: "done", usage }
5. ذخیره پاسخ + به‌روزرسانی صمیمیت و Mood
   │
   ▼  Frontend
emotionParser: تگ‌های [[emo:x]] رو از متن جدا می‌کنه
   ├─▶ Director.emotion(x)       (اولین delta ← talk)
   └─▶ متن تمیز ──▶ ChatBubble (افکت تایپ)
```

### ChatProvider (Rust)

```rust
#[async_trait]
pub trait ChatProvider: Send + Sync {
    async fn health(&self) -> Result<ProviderInfo>;                 // نسخه، در دسترس بودن
    async fn list_models(&self) -> Result<Vec<ModelInfo>>;
    async fn model_caps(&self, model: &str) -> Result<ModelCaps>;   // tools، thinking، context_length
    async fn chat(&self, req: ChatRequest, tx: Sender<ChatEvent>, cancel: CancellationToken) -> Result<()>;
}
```

جزئیات `OllamaProvider` در [AI_PROVIDERS.md](AI_PROVIDERS.md).

### رویدادهای Channel

```ts
type ChatEvent =
  | { type: 'start'; messageId: string }
  | { type: 'thinking' }                         // مدل استدلالی در حال فکر کردن
  | { type: 'delta'; text: string }
  | { type: 'tool_request'; id: string; tool: string; args: unknown; needsConfirm: boolean }
  | { type: 'tool_result'; id: string; ok: boolean; summary: string }
  | { type: 'done'; usage?: { prompt: number; completion: number } }
  | { type: 'error'; kind: 'unreachable' | 'model_missing' | 'provider' | 'cancelled'; message: string };
```

### Commandهای اصلی IPC

| Command | کار |
|---|---|
| `chat_send` / `chat_cancel` | ارسال پیام و لغو پاسخ |
| `history_list` / `history_clear` | تاریخچه |
| `ai_status` | آیا Ollama در دسترسه، نسخه‌ش چیه، مدل فعلی کدومه |
| `ai_models` / `ai_model_caps` | لیست مدل‌ها و قابلیت‌های هر مدل |
| `ai_pull_model` | دانلود مدل با نمایش پیشرفت (Channel) |
| `settings_get` / `settings_set` | تنظیمات (شامل آدرس Ollama، مدل، num_ctx، keep_alive، think) |
| `memory_facts_list` / `memory_fact_update` / `memory_fact_delete` | حافظه |
| `tool_confirm` | پاسخ کاربر به درخواست مجوز |
| `set_click_through` | Click-through |

### رویدادهای سراسری (Rust → Frontend)

`cursor`، `proactive_message`، `reminder_due`، `ai_status_changed`، `settings_changed`

---

## 🧩 حافظه (SQLite)

مسیر: `%APPDATA%\aura-desktop\aura.db`

```sql
CREATE TABLE messages (
  id INTEGER PRIMARY KEY,
  role TEXT NOT NULL,            -- user | assistant | tool | proactive
  content TEXT NOT NULL,
  emotion TEXT,
  model TEXT,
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
- **بودجه توکن:** چون پیش‌فرض‌ها کوچیکن (پیش‌فرض Ollama روی کارت‌های زیر ۲۴ گیگ VRAM فقط 4k هست)، Prompt Builder به ترتیب اولویت حذف می‌کنه: پیام‌های قدیمی، بعد خلاصه، بعد Factهای کم‌اهمیت. هسته شخصیت هیچ‌وقت حذف نمی‌شه.
- **خلاصه‌سازی:** وقتی پیام‌های خلاصه‌نشده از آستانه رد بشن، با همون مدل (یا یه «مدل کمکی» کوچیک‌تر اگه تعریف شده باشه) خلاصه می‌شن، **فقط وقتی کاربر بیکاره** تا GPU درگیر جواب دادن نباشه.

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

- ابزارها **فقط وقتی فرستاده می‌شن که مدل قابلیت `tools` داشته باشه** (از `/api/show`). در غیر این صورت چت عادی کار می‌کنه و تنظیمات توضیح می‌ده چرا ابزارها غیرفعالن.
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
  اگر Ollama در دسترس نیست         → پیام آفلاین از پیش نوشته‌شده (بدون AI)
  تریگرها رو بررسی کن:
    - first_of_day    (اولین فعالیت امروز)          → wave
    - welcome_back    (بیکاری بیشتر از ۳۰ دقیقه و حالا برگشته) → wave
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

> یادآوری‌ها همیشه نمایش داده می‌شن، صرف‌نظر از سطح Proactive (به جز ساعات سکوت، که در اون صورت فقط نوتیفیکیشن ویندوز نشون داده می‌شه). تمام‌صفحه بودن یه برنامه (مثلاً بازی) یعنی GPU سرش شلوغه، پس پیام‌های Proactive (که مدل AI رو بیدار می‌کنن) هم متوقف می‌شن.

---

## 📦 وابستگی‌های اصلی

**Rust:** `tauri` v2، `reqwest` (stream)، `tokio` + `tokio-util` (codec خط‌به‌خط برای NDJSON، CancellationToken)، `serde`/`serde_json`، `rusqlite` (bundled)، `windows` (Win32 API)، `chrono`، `anyhow`/`thiserror`، `async-trait`

**پلاگین‌های Tauri:** `global-shortcut`، `single-instance`، `autostart`، `notification`، `opener`، `window-state`، `updater`، tray (داخلی v2)

**Frontend:** `svelte` 5، `vite`، `typescript`، `@tauri-apps/api` v2، `pixi.js` v8، `pixi-filters` (Glow)، فونت `Vazirmatn`

**ابزارهای asset (فقط برای توسعه):** Python 3.10+، `pillow`، `numpy`، `scipy` (`tools/requirements.txt`)

---

## 🧪 محیط توسعه (Windows)

1. Rust stable (`rustup`)
2. Node.js 20+ و pnpm
3. Visual Studio Build Tools (Desktop development with C++)
4. WebView2 (روی ویندوز ۱۰ و ۱۱ از قبل نصبه)
5. [Ollama](https://ollama.com) + حداقل یه مدل (`ollama pull <model>`)

```bash
pnpm install
pnpm tauri dev
```

بیلدهای نصاب ویندوز هم توسط GitHub Actions (`windows-latest`) ساخته می‌شن.
