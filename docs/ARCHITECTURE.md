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
│  │  persona/   Prompt Builder، Mood                             │  │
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
│   │   │   ├── ollama.rs       # /api/chat (NDJSON)، /api/tags، /api/show، /api/version
│   │   │   └── stream.rs       # پارس استریم + توقف نرم سر مرز جمله
│   │   ├── chat.rs             # یه نوبت گفتگو + بودجه Context + تاریخچه
│   │   ├── tokens.rs           # تخمین توکن + کالیبراسیون با prompt_eval_count
│   │   ├── persona/
│   │   │   ├── mod.rs          # Prompt Builder (بلوک‌ها از CHARACTER.md)
│   │   │   ├── reply_mode.rs   # حالت گفتگو / توضیح
│   │   │   └── mood.rs         # Mood کوتاه‌مدت
│   │   ├── memory/
│   │   │   ├── db.rs           # rusqlite + migrations
│   │   │   ├── history.rs
│   │   │   ├── facts.rs
│   │   │   └── summarize.rs
│   │   ├── tools/
│   │   │   ├── mod.rs          # رجیستری، مجوزها، Toolbox (اجرا + سؤال تأیید)؛ حلقه در chat.rs
│   │   │   ├── router.rs       # انتخاب ابزارها بر اساس کلمات کلیدی (حالت فشرده)
│   │   │   ├── reminder.rs     # add / list / cancel، حساب زمان
│   │   │   ├── memory_tool.rs  # remember / forget
│   │   │   └── system_info.rs  # CPU، RAM، دیسک، باتری
│   │   ├── proactive/
│   │   │   ├── engine.rs       # Behavior Engine: رفتار / جمله آماده / پیام AI
│   │   │   ├── sensors/        # idle، clock، fullscreen (بعداً: app، media، vision)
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
│   │   │   ├── SpriteRenderer.ts   # PixiJS: نمایش فریم‌ها روی mesh، crossfade دقیق، hit test
│   │   │   ├── textures.ts         # لود فریم: texture با آلفای premultiplied + ماسک آلفا
│   │   │   ├── Director.ts         # ماشین حالت انیمیشن (پایین)
│   │   │   ├── ambient.ts          # تنفس و شناور بودن با کد
│   │   │   ├── rig.ts              # تاب مو، باز شدن سینه، پلک زدن (mesh مشترک)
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
│   └── sprites/aura/           # فریم‌های تثبیت‌شده + rest/ + manifest.json v2 (خروجی tools/stabilize_sprites.py)
├── tools/                      # اسکریپت‌های پایتون برای آماده‌سازی asset
│   ├── import_sprites.py       # bundle → assets/sprites/aura (با despill)
│   ├── despill.py
│   ├── stabilize_sprites.py    # assets/sprites/aura → public/sprites/aura
│   └── make_icon.py
├── assets/
│   ├── sprites/aura/           # فریم‌های خام (منبع stabilize_sprites.py)
│   └── reference/              # شیت کاراکتر و مرجع‌ها
├── tests/render/               # pnpm test:render: لبه‌ها و crossfade توی Chrome واقعی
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

برای `isOpaqueAt` از هر فریم یه **ماسک آلفای کوچیک‌شده** (یک‌چهارم اندازه) موقع لود ساخته می‌شه. ۷۵ فریم در این اندازه حدود ۶۵۰ کیلوبایت حافظه می‌گیرن.

---

## 🎞️ لایه کاراکتر

### SpriteRenderer

```ts
export interface SpriteRenderer {
  load(manifestUrl: string): Promise<void>;       // پیش‌لود همه فریم‌ها + ماسک‌ها
  show(action: ActionName, frame: number): void;  // فقط نمایش، بدون منطق زمان‌بندی
  crossfade(action: ActionName, frame: number, ms: number): void;
  setHalo(state: HaloState): void;
  isOpaqueAt(screenX: number, screenY: number): boolean;
  hitRegion(screenX: number, screenY: number): 'head' | 'body' | null; // سر = ۱۸٪ بالای بدن
  setScale(s: number): void;                      // ضربدر devicePixelRatio
  setPaused(paused: boolean): void;               // پنجره مخفی = بدون رندر
  destroy(): void;
}
```

- **PixiJS v8:** سه `Mesh` (فریم قبلی برای crossfade، فریم فعلی، چشم‌های بسته) که **یه** `MeshGeometry` مشترک دارن؛ `rig.ts` هر تیک رأس‌های این شبکه رو جابه‌جا می‌کنه (تاب مو، سینه). هاله پشت کاراکتر کشیده می‌شه.
- **FPS:** بدون سقف (نرخ تازه‌سازی صفحه). `ticker.maxFPS` توی Pixi فریم‌ها رو نامنظم نگه می‌داره.
- **crossfade:** برای هر عوض شدن کلیپ، و برای قدم‌های داخل کلیپ‌هایی که `blend_ms` دارن (listening، thinking). فقط موقع fade، روی بدن یه `AlphaFilter` (لایه جدا) فعال می‌شه؛ فریم قبلی با 1−t و فریم جدید با t و `blendMode: 'add'` = لرپ دقیق premultiplied.
- **texture و آلفا (`textures.ts`):** WebGL فلگ `UNPACK_PREMULTIPLY_ALPHA` رو برای ImageBitmap نادیده می‌گیره؛ پس تصویر موقع decode با `premultiplyAlpha: 'premultiply'` ساخته می‌شه و texture با `alphaMode: 'premultiplied-alpha'` علامت می‌خوره (علت خط سفید دور Aura همین بود). فیلتر `linear` با mipmap.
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
| جابه‌جایی عادی | در انتهای دور انیمیشن فعلی |
| جابه‌جایی فوری | `user_typing`، `error`: همون لحظه |
| crossfade | **هر** عوض شدن انیمیشن و هر برگشت به rest: دویست میلی‌ثانیه، smoothstep (فقط اگه همون تصویر از قبل روی صفحه نباشه) |
| اولویت | error > listening > thinking > talk > emotion > greet > idle accent > rest |
| زمان‌بندی | `durations_ms` هر فریم از manifest، با ساعت `requestAnimationFrame` |
| تنفس و rig | `ambient.ts` و `rig.ts` همیشه فعالن، با دامنه کامل (فریم‌های تثبیت‌شده حرکت بدن ندارن که باهاش تداخل کنه). پلک فقط روی rest |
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
2. Prompt Builder (بودجه = num_ctx، بخش «بودجه Context»):
     [system] core → extended (≥8k) → memory                  ← ثابت، برای KV cache
     [tools]  همه، یا فقط ابزارهای روتر (در حالت فشرده)
     [...]    پیام‌های قبلی (تا جایی که بودجه اجازه بده)
     [user]   (زمان · تاریخ شمسی · mood) + پیام جدید
3. provider.chat(request) ── Ollama: POST /api/chat  (stream، tools، think، options.num_ctx، keep_alive)
4. پارس NDJSON ─┬─▶ message.thinking ──▶ Channel: { type: "thinking" }  (متنش نمایش داده نمی‌شه)
                ├─▶ message.content  ──▶ Channel: { type: "delta", text }
                ├─▶ tool_calls       ──▶ بررسی مجوز ─▶ (تأیید کاربر؟) ─▶ اجرا ─▶ برگشت به ۳
                └─▶ done: true       ──▶ Channel: { type: "done", usage }
5. ذخیره پاسخ + به‌روزرسانی Mood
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
| `ai_pull_model` / `ai_pull_cancel` | دانلود مدل با نمایش پیشرفت (Channel)، قابل لغو و ادامه |
| `ai_test_model` / `ai_test_cancel` | تست شخصیت (Channel)، بیرون از تاریخچه گفتگو |
| `settings_get` / `settings_set` | تنظیمات (شامل آدرس Ollama، مدل، num_ctx، keep_alive، think). `settings_set` فقط `ai` و `firstRunDone` رو می‌گیره، نه اندازه و جای پنجره |
| `settings_open` / `open_external` | باز کردن پنجره تنظیمات / باز کردن چند لینک ثابت (صفحه دانلود Ollama) در مرورگر |
| `history_fresh_start` / `chat_budget` / `mood_get` | شروع تازه / تقسیم context / mood فعلی (فاز ۳) |
| `memory_get` / `memory_fact_add` / `memory_fact_update` / `memory_fact_delete` / `memory_clear` | تب حافظه (فاز ۴). همه `MemoryView` برمی‌گردونن: `{available, facts, summary, messages, lastPassAt}`. خطاها: `empty`، `duplicate`، `not_found`. `memory_clear` = «پاک کردن همه‌چیز» (پیام‌ها + Factها + خلاصه) |
| `settings_open{tab?}` / `settings_pending_tab` | باز کردن تنظیمات روی یه تب (`ai`، `persona`، `memory`)؛ اگه پنجره بازه رویداد `aura://settings-tab`، وگرنه پنجره تازه موقع شروع تب رو می‌پرسه |
| `tool_confirm` | پاسخ کاربر به درخواست مجوز |
| `set_click_through` | Click-through |

### رویدادهای سراسری (Rust → Frontend)

`cursor`، `proactive_message`، `reminder_due`، `ai_status_changed` (`aura://ai-status`)، `settings_changed` (`aura://settings-changed`)، `first_hello` (`aura://first-hello`، بعد از اولین اجرا: Aura دست تکون می‌ده و سلام می‌کنه)، `mood` (`aura://mood`)، `memory_learned` (`aura://memory-learned` `{facts}`، فقط پنجره اصلی: «یادم موند ✓»)، `memory_changed` (`aura://memory-changed` `{conversationCleared}`)، `settings_tab` (`aura://settings-tab`)

> `ai_status` و `ai_models` و `ai_model_caps` و `ai_pull_model` یه `baseUrl` اختیاری هم می‌گیرن تا پنجره تنظیمات بتونه آدرسی رو که هنوز ذخیره نشده امتحان کنه.

---

## 🧩 حافظه (SQLite)

مسیر: `%APPDATA%\aura-desktop\aura.db` (`memory/store.rs`، rusqlite با SQLite داخلی، WAL). اگه باز نشه، یه دیتابیس توی حافظه برای همین اجرا (تب حافظه می‌گه چیزی یادش نمی‌مونه).

```sql
CREATE TABLE messages (          -- کل گفتگو، برای همیشه (فقط «پاک کردن» حذفش می‌کنه)
  id INTEGER PRIMARY KEY AUTOINCREMENT,   -- ترتیب؛ بعد از پاک کردن هم دوباره استفاده نمی‌شه
  uid TEXT NOT NULL UNIQUE,               -- id پیام در frontend (u12 / a13)
  role TEXT NOT NULL,                     -- user | assistant
  content TEXT NOT NULL,                  -- جواب Aura با تگ‌ها، همون‌طور که اومده
  partial INTEGER NOT NULL DEFAULT 0,     -- جواب نصفه (لغو / قطع)
  created_at INTEGER NOT NULL             -- unix ms
);

CREATE TABLE facts (
  id INTEGER PRIMARY KEY,
  content TEXT NOT NULL,                  -- "Kano has a cat named Mochi." (همیشه انگلیسی، حداکثر ۲۴۰ حرف)
  category TEXT NOT NULL DEFAULT 'other', -- identity | preference | event | other
  importance INTEGER NOT NULL DEFAULT 3,  -- 1..5
  source TEXT NOT NULL DEFAULT 'pass',    -- pass | user (دور حافظه هیچ‌وقت نوشته کاربر رو عوض نمی‌کنه)
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
```

**نشانگرها در `kv`** (همه id پیام):

| کلید | معنی |
|---|---|
| `window_after` | پیام‌های بعد از این کلمه‌به‌کلمه برای مدل فرستاده می‌شن (پنجره) |
| `summary_upto` | خلاصه تا این پیام رو پوشش می‌ده. اگه `window_after > summary_upto` باشه، یه تیکه «در انتظار خلاصه» هست |
| `facts_upto` | Factهای پیام‌ها تا اینجا استخراج شده |
| `summary` / `last_pass_at` | متن خلاصه (انگلیسی، حداکثر ۸۰ کلمه) / زمان آخرین دور حافظه |
| `epoch` | با هر پاک کردن یکی زیاد می‌شه؛ دور حافظه‌ای که قبلش شروع شده چیزی نمی‌نویسه |

- **بعد از اجرای دوباره، همون‌جا ادامه می‌ده:** پنجره (`window_after` به بعد، حداکثر ۴۰۰ پیام) دوباره بارگذاری می‌شه و پنل تاریخچه هم از دیتابیس پر می‌شه. قدیمی‌ترها به‌شکل خلاصه + Factها توی بلوک `memory` پرامپت هستن. اگه از آخرین پیام بیش از چند ساعت گذشته باشه، خط `turn` یه یادداشت کوتاه می‌گیره (`(back after 14 hours)`) تا Aura بدونه وقت گذشته.
- **بلوک `memory`** (`memory::prompt_block`، آخر system prompt): Factهای مهم‌تر و تازه‌تر اول، بعد خلاصه، تا سقف ۱۶۰ / ۴۰۰ توکن.
- **Factها** از سه راه ثبت می‌شن: «دور حافظه» موقع بیکاری (پایین)، کلمات کلیدی (`یادت باشه|یادم باشه|remember`، فاز ۴: دور حافظه فوراً بعد از جواب اجرا می‌شه؛ ابزار `memory` در فاز ۵)، و دستی از تب حافظه. **همیشه به انگلیسی** ذخیره می‌شن. اگه دور حافظه چیز تازه یاد بگیره، زیر حباب یه «یادم موند ✓» کم‌رنگ میاد؛ کلیک روش تب حافظه رو باز می‌کنه.
- **تب حافظه:** لیست Factها (اضافه، ویرایش، حذف)، خلاصه، تعداد پیام‌ها، زمان آخرین دور حافظه، و **پاک کردن همه‌چیز** (با تأیید). هیچ چیزی خودکار پاک نمی‌شه.
- **بودجه توکن:** بخش «بودجه Context» پایین.
- **دور حافظه (Memory pass, `memory/pass.rs`):** وقتی کاربر بیش از ۲ دقیقه بیکار باشه و پیام‌های پردازش‌نشده وجود داشته باشن (یا ۳۰ ثانیه بعد از شروع برنامه اگه کاری مونده، یا فوراً بعد از «یادت باشه…»، یا وقتی تاریخچه به آستانه فشرده‌سازی برسه، بخش «چرخه عمر تاریخچه»)، با همون مدل یه درخواست جدا (`format` = JSON schema، `think: false`، دمای پایین) فرستاده می‌شه که **هم Factهای جدید رو استخراج می‌کنه و هم خلاصه رو به‌روز می‌کنه** (خروجی JSON، به انگلیسی، خلاصه حداکثر ۸۰ کلمه). Factهای تکراری ادغام می‌شن (حداکثر ۸ مورد در هر دور، ۳۰۰ در کل). این کار توی پس‌زمینه انجام می‌شه تا GPU موقع جواب دادن درگیر نباشه؛ هر پیام تازه لغوش می‌کنه. اگه خروجی خراب بود یه بار دوباره امتحان می‌کنه، بعد اون تیکه رو رد می‌کنه تا گیر نکنه.

---

## 📏 بودجه Context

هدف: Aura با **`num_ctx` = 4096** هم درست کار کنه. اندازه‌گیری با توکنایزرهای واقعی (`tools/prompt_budget`):

| بخش | Qwen3 | Gemma3 | Llama 3.1 |
|---|---:|---:|---:|
| `core` (نسخه ۳: شامل رابطه و قوانین بات تلگرام) | 429 | 435 | 426 |
| `memory` (۶ Fact + خلاصه، انگلیسی) | 120 | 123 | 116 |
| `turn` (زمان و mood) | 36 | 36 | 26 |
| **جمع پرامپت ثابت** | **~585** | **~595** | **~570** |
| ابزارها: هر ۶ تا | 438 | 478 | 441 |
| ابزارها: ۱ ابزار (روتر) | 172 | 200 | 175 |
| `extended` (فقط ≥8k) | 193 | 167 | 160 |
| یه پیام + جواب کوتاه فارسی | 90 | 59 | 61 |
| همون به انگلیسی | 52 | 55 | 52 |

> نسخه ۱ پرامپت (۱۲ ابزار، Factهای فارسی) حدود **۱۶۰۰ توکن** بود، یعنی ۴۰٪ از 4k قبل از اولین پیام. نسخه ۲: حدود **۴۳۰** (بدون ابزار) تا **۸۷۰** (همه ابزارها). نسخه ۳ (رابطه از روز اول + قوانین بات تلگرام، بدون بلوک `relationship`): حدود **۵۹۰** تا **۱۰۷۰**؛ با 4k هنوز حدود ۲۴۰۰ تا ۲۹۰۰ توکن برای تاریخچه می‌مونه.

### تقسیم بودجه

```
num_ctx
 ├─ 10%  حاشیه امن (خطای تخمین توکن)
 ├─ سهم جواب                   حالت گفتگو 200 / حالت توضیح 600 (بخش «کنترل طول جواب»)
 ├─ پرامپت ثابت                 core + memory + turn (+ extended)
 ├─ ابزارها                     همه / روتر / هیچ
 └─ باقی‌مونده → تاریخچه        @4k ≈ 2400–2900 توکن (حدود ۲۰ تا ۳۰ تبادل فارسی)
```

### حالت‌ها (خودکار، بر اساس `num_ctx`)

| | فشرده (< 8k) | استاندارد (≥ 8k) |
|---|---|---|
| `extended` (توضیح بیشتر + نمونه لحن) | ❌ | ✅ |
| ابزارها | **روتر**: فقط وقتی پیام کاربر به کلمات کلیدی می‌خوره | همیشه همه |
| سقف `memory` | ۱۶۰ توکن | ۴۰۰ توکن |
| نتیجه ابزار در تاریخچه | حداکثر ۳۰۰ کاراکتر | حداکثر ۱۰۰۰ کاراکتر |

**روتر ابزار** (`tools/router.rs`): کلمات کلیدی دوزبانه برای هر ابزار، مثلاً `یادم بنداز|یادآوری|remind` → `reminder`، `باز کن|اجرا کن|open|launch` → `open`، `یادت باشه|فراموش کن|remember|forget` → `memory`. اگه مدل وسط یه دور Tool Calling باشه، ابزارها تا آخر اون دور می‌مونن. یه مزیت جانبی هم داره: مدل‌های کوچیک وقتی ابزار جلوشون نباشه، الکی صداش نمی‌زنن.

### قوانین فشرده‌سازی تاریخچه

1. **فقط تگ احساس اول هر جواب** نگه داشته می‌شه (برای حفظ فرمت به‌عنوان نمونه). تگ‌های وسط جواب، `[[aff]]` و `[[act]]` حذف می‌شن.
2. **پیام‌های Tool Calling دورهای قبلی** حذف می‌شن و فقط جواب نهایی Aura می‌مونه.
3. **`turn` (زمان و mood)** فقط روی آخرین پیام کاربر هست.
4. **حذف دسته‌ای:** پیام‌ها **۴۰٪ ۴۰٪** از پنجره مدل خارج می‌شن، نه یه پیام در هر درخواست. این‌جوری اول پرامپت برای چند پیام بعدی ثابت می‌مونه و KV cache معتبر می‌مونه.

### ✂️ کنترل طول جواب

Aura باید مثل یه آدم توی چت جواب بده، نه مثل یه مقاله. این هم شخصیتشه و هم context و زمان GPU رو نجات می‌ده:

| | جواب کوتاه Aura (۳ جمله) | جواب «طوماری» معمول AI (لیست ۵ تایی + جمع‌بندی) |
|---|---:|---:|
| توکن (Qwen3 / Gemma3) | **69 / 49** | **510 / 289** |
| تبادل‌ها در 4k (حدوداً) | ~۲۵ | ~۵ |
| زمان تولید با ۳۰ توکن در ثانیه | ~۲ ثانیه | ~۱۷ ثانیه |

کنترل در **پنج لایه**، از نرم به سخت:

1. **پرامپت (`core`):** «۱ تا ۳ جمله کوتاه، مثل پیام دادن: بدون لیست و تیتر و بولد، بدون نصیحت ناخواسته، بدون "اگه خواستی کمکت می‌کنم"». جواب‌های بلندتر فقط وقتی کاربر جزئیات یا کمک واقعی بخواد. نمونه‌های لحن در `extended` هم کوتاهن.
2. **دو حالت جواب** (`persona/reply_mode.rs`):

   | | گفتگو (پیش‌فرض) | توضیح |
   |---|---|---|
   | فعال می‌شه وقتی | همیشه | پیام کاربر کلمات کلیدی داره (`توضیح بده`، `مفصل`، `چطوری`، `قدم به قدم`، `explain`، `how do I`، `in detail`، ...) یا کمک فنی خواسته |
   | توقف نرم | بعد از **۳ جمله یا ۳۰۰ کاراکتر** | بعد از **۱۲۰۰ کاراکتر** |
   | `num_predict` (سقف سخت) | 200 | 600 |
   | نمایش | حباب چت | حباب با «ادامه در تاریخچه» اگه جا نشه |

3. **توقف نرم سر مرز جمله** (`ai/stream.rs`): وقتی متن تمیز (بدون تگ) از حد حالت رد بشه، به **اولین پایان جمله** بعدش (`.` `!` `?` `؟` `…` یا خط جدید) که برسه، جواب تموم می‌شه و اتصال HTTP بسته می‌شه (Ollama فوراً تولید رو متوقف می‌کنه و GPU آزاد می‌شه). پس جواب **هیچ‌وقت وسط جمله نمی‌بُره**. `num_predict` فقط محافظ آخره.
4. **تاریخچه کوتاه می‌مونه:** جواب‌های قدیمی Aura که از **۱۲۰ توکن** (فشرده) یا **۳۰۰ توکن** (استاندارد) بلندترن، کوتاه‌شده (جمله‌های اول + «…») برای مدل فرستاده می‌شن. متن کامل توی SQLite می‌مونه. دلیلش اینه که مدل از جواب‌های قبلی خودش تقلید می‌کنه، و یه جواب بلند توی تاریخچه باعث می‌شه جواب‌های بعدی هم بلند بشن.
5. **یادآوری تطبیقی:** اگه ۲ تا از ۳ جواب آخر به توقف نرم رسیده باشن، به `turn` اضافه می‌شه: `(be brief)`. این یادآوری حدود ۵ توکن خرج داره و وقتی جواب‌ها کوتاه شدن، دیگه اضافه نمی‌شه.

**تست شخصیت** (تنظیمات) میانگین طول جواب و تعداد توقف‌های نرم مدل رو هم نشون می‌ده، تا مدل‌های «پرحرف» قبل از استفاده مشخص بشن.

### 🔄 چرخه عمر تاریخچه (وقتی context پر می‌شه)

> **هیچ پیامی پاک نمی‌شه.** همه‌چی توی SQLite و پنل تاریخچه می‌مونه. «حذف» فقط یعنی اون پیام دیگه **کلمه‌به‌کلمه** برای مدل فرستاده نمی‌شه و به‌جاش خلاصه‌ش توی `memory` هست.

```
پر بودن تاریخچه (نسبت به سهم تاریخچه از بودجه)
0% ────────────── 70% ─────────────────── 100%
   همه کلمه‌به‌کلمه │  آستانه نرم           │  آستانه سخت
                    │  بعد از جواب Aura:    │  اگه خلاصه هنوز آماده نیست:
                    │  فشرده‌سازی در        │  ۴۰٪ قدیمی فوراً از پنجره خارج می‌شه
                    │  پس‌زمینه             │  و «در انتظار خلاصه» علامت می‌خوره
```

**فشرده‌سازی (Compaction)**، همون دور حافظه، فقط با یه محرک دیگه:
1. وقتی تاریخچه از **۷۰٪** سهمش رد بشه، **بعد از تموم شدن جواب Aura** (وقتی کاربر داره می‌خونه یا تایپ می‌کنه) یه درخواست پس‌زمینه فرستاده می‌شه که:
   - **۴۰٪ قدیمی‌ترین پیام‌ها** رو توی خلاصه ادغام می‌کنه (خلاصه قبلی + این پیام‌ها → خلاصه جدید، حداکثر ۸۰ کلمه)
   - Factهای مهم اون پیام‌ها رو استخراج می‌کنه، که **دائمی** می‌مونن، حتی وقتی خلاصه بعداً دوباره فشرده بشه
2. وقتی آماده شد، اون پیام‌ها از پنجره خارج می‌شن و خلاصه جدید جاشون رو می‌گیره (فقط یه بار KV cache باطل می‌شه).
3. **چت اولویت داره:** اگه کاربر وسط فشرده‌سازی پیام بفرسته، فشرده‌سازی لغو می‌شه و بعد از جواب بعدی دوباره شروع می‌شه. روی یه GPU، Ollama درخواست‌ها رو پشت سر هم اجرا می‌کنه، پس جواب کاربر نباید منتظر خلاصه بمونه.
4. روی ۴k، فشرده‌سازی حدود هر **۱۰ تا ۱۵ تبادل** یه بار اتفاق می‌افته و روی یه مدل ۴B چند ثانیه طول می‌کشه.

**آستانه سخت (۱۰۰٪):** فقط وقتی پیش میاد که کاربر خیلی سریع پشت سر هم پیام بده و فشرده‌سازی فرصت اجرا نداشته باشه. ۴۰٪ قدیمی فوراً و **بدون خلاصه** از پنجره خارج می‌شه، ولی «در انتظار خلاصه» علامت می‌خوره تا دور حافظه بعدی خلاصه‌ش کنه. یعنی Aura اون بخش رو چند دقیقه «یادش نیست» و بعد به‌شکل خلاصه برمی‌گرده.

**اثر روی Aura:** جزئیات قدیمی کم‌کم کم‌رنگ‌تر می‌شن (اول کلمه‌به‌کلمه، بعد خلاصه، بعد فقط Factها)، مثل حافظه آدم. کاربر هیچ خطا یا پیام «context پر شد» نمی‌بینه.

**موارد خاص:**

| موقعیت | واکنش |
|---|---|
| پیام خیلی بلند (مثلاً متن کپی‌شده) | سقف یه پیام **۵۰٪ جای خالی** (`room`) هست، با خط `turn`. ورودی چت همون عدد رو از `chat_budget` می‌گیره: بالاتر از سقف، یه هشدار بالای کادر میاد و دکمه ارسال غیرفعال می‌شه. اگه باز هم برسه، Rust قبل از فرستادن ردش می‌کنه (`input_too_long`)، توی تاریخچه نمی‌ره، متن به کادر برمی‌گرده و Aura با جمله از پیش نوشته‌شده (بدون AI) می‌گه کوتاه‌ترش کن |
| نتیجه بزرگ ابزار | بریده می‌شه به ۳۰۰ / ۱۰۰۰ کاراکتر (بسته به حالت) |
| چند دور Tool Calling | بعد از هر دور، بودجه دوباره حساب می‌شه. اگه رد شد، یه دسته دیگه از تاریخچه خارج می‌شه |
| مدلی که thinking اش خاموش نمی‌شه | سهم جواب به **۱۵۰۰** می‌رسه (سقف کوتاه بودن جواب از طریق توقف نرم اعمال می‌شه، نه num_predict)، چون توکن‌های فکر کردن هم موقع تولید جا می‌گیرن |
| خطای 400 «prompt too long» از Ollama | تخمین اشتباه بوده: یه دسته از تاریخچه خارج می‌شه، کالیبراسیون اصلاح می‌شه، یه بار تلاش دوباره |
| جواب به سقف رسید (`done_reason: "length"`) | جواب تا همین‌جا نمایش داده می‌شه + «…» |
| «بیا از اول شروع کنیم» | دکمه **شروع تازه** در پنل تاریخچه: کل تاریخچه از پنجره مدل خارج می‌شه ولی توی پنل می‌مونه (کم‌رنگ، با خط «بالاتر از اینجا رو فقط خلاصه‌وار یادمه»). بعدش دور حافظه اون بخش رو خلاصه می‌کنه (Factها می‌مونن) |

### KV cache (سرعت)

Ollama اول پرامپت رو که با درخواست قبلی یکی باشه دوباره پردازش نمی‌کنه (`prompt_eval_cached_count` در پاسخ). برای همین **هر چیزی که مدام عوض می‌شه (ساعت، mood) آخر پرامپت میاد**. اگه ساعت توی system بود، با هر دقیقه کل پرامپت دوباره پردازش می‌شد، و روی یه GPU معمولی یعنی چند ثانیه تأخیر بیشتر قبل از اولین کلمه.

### شمردن توکن در Rust (`tokens.rs`)

Ollama endpoint برای توکنایز کردن نداره، پس:
1. **تخمین بر اساس نوع خط:** متن لاتین حدود ۳.۵ کاراکتر برای هر توکن، فارسی و عربی حدود ۱.۷ (بدترین حالت، در Qwen3)
2. **کالیبراسیون:** هر جواب Ollama `prompt_eval_count` واقعی رو برمی‌گردونه. نسبت «واقعی به تخمین» برای هر مدل (سرور + اسم مدل) نگه داشته می‌شه: نمونه اول مستقیم، بعدی‌ها با میانگین متحرک (وزن ۰.۳)، همیشه بین ۰.۵ و ۲. پرامپت‌های زیر ۶۴ توکن حساب نمی‌شن. اگه Ollama قدیمی باشه و `prompt_eval_cached_count` نفرسته، عدد گزارش‌شده ممکنه بخش کش‌شده رو نشمره، پس فقط اصلاح رو به بالا قبول می‌شه. خطای «prompt too long» نسبت رو ×۱.۱۵ می‌کنه. همه بودجه‌ها (شخصیت، تاریخچه، سقف پیام) با این نسبت ضرب می‌شن.
   اگه با وجود تاریخچه، کمتر از نصف System Prompt از کش اومده باشه، یه هشدار «KV cache miss» در لاگ ثبت می‌شه.
3. **محافظ:** درخواست‌ها با `"truncate": false, "shift": false` فرستاده می‌شن ([AI_PROVIDERS.md](AI_PROVIDERS.md#رفتار-ollama-با-پر-شدن-context)). پس Ollama هیچ‌وقت بی‌صدا System Prompt رو نمی‌بره و اگه تخمین اشتباه باشه، خطای 400 می‌گیریم و دوباره تلاش می‌کنیم. اگه `prompt_eval_count` از ۹۵٪ `num_ctx` رد بشه، یه هشدار در لاگ ثبت می‌شه.

### 4k یا 8k؟

4k کار می‌کنه، ولی 8k هزینه کمی داره. KV cache برای Qwen3 4B یا 8B حدود **۱۴۰ کیلوبایت به ازای هر توکن** (f16) می‌گیره، پس 4k→8k فقط حدود **۰.۶ گیگ VRAM** بیشتر می‌خواد. با `OLLAMA_KV_CACHE_TYPE=q8_0` (نیاز به Flash Attention) این عدد نصف می‌شه و کیفیت تقریباً تغییری نمی‌کنه. تب AI در تنظیمات یه **نمودار بودجه** نشون می‌ده (شخصیت / حافظه / ابزارها / تاریخچه / جواب) تا کاربر ببینه چی کجا می‌ره.

---

## 🛠️ Tool Calling

کد: `src-tauri/src/tools/` (رجیستری، مجوزها، ابزارها) و حلقه در `chat.rs` (`run_turn` / `run_tool`).

```rust
pub struct ToolSpec {
    pub name: &'static str,
    pub default: Permission,     // Auto | Confirm | Blocked
    schema: fn() -> Value,       // ورودی آرایه tools در Ollama
}
pub static SPECS: [ToolSpec; N]; // ترتیب ثابت: کش KV ثابت می‌مونه
```

| ابزار | مجوز پیش‌فرض |
|---|---|
| `reminder` (add / list / cancel)، `notes` (save / search)، `memory` (remember / forget)، `system_info`، `open` (برنامه منوی Start یا لینک http/https) | خودکار |
| `read_clipboard` | با تأیید |

> ابزارهای هم‌خانواده با یه پارامتر `action` ادغام شدن. `get_datetime` نداریم، چون ساعت و تاریخ شمسی همیشه توی `turn` هست. `open`, `notes`, `read_clipboard` مرحله ۲ فاز ۵ هستن.

**حلقه** (برای هر پیام):

1. ابزارها **فقط وقتی فرستاده می‌شن که مدل قابلیت `tools` داشته باشه** (`/api/show`). در حالت استاندارد همه ابزارهای مسدودنشده هر بار فرستاده می‌شن (پیشوند ثابت برای کش KV). در حالت فشرده (`num_ctx` < 8192) فقط ابزارهایی که روتر کلمات کلیدی پیدا کرده. بلوک `tools` پرامپت فقط وقتی اضافه می‌شه که درخواست ابزار داشته باشه.
2. مدل جواب می‌ده. اگه `message.tool_calls` داشت: پیام assistant با `tool_calls` و بعد برای هر فراخوان یه `{"role":"tool","tool_name",...}` به‌ترتیب اضافه می‌شه و دوباره درخواست می‌ره. حداکثر ۴ فراخوان در هر دور، **حداکثر ۵ دور**. درخواست آخر بدون ابزار می‌ره تا مدل مجبور شه با کلمات جواب بده.
3. متنی که مدل قبل از فراخوان گفته می‌مونه و دور بعد ادامه‌ش می‌ده (یه فاصله بینشون). فقط متن نهایی قابل‌دیدن ذخیره می‌شه. پیام‌های ابزار فقط توی درخواست‌های همون پیام هستن.
4. نتیجه ابزار JSON کوتاهه (حداکثر ۳۰۰ / ۱۰۰۰ کاراکتر). برای رابط کاربری `tool_done{tool, ok, info}` فرستاده می‌شه.
5. بودجه: ۱۵۰ / ۴۰۰ توکن برای دورهای ابزار از سهم تاریخچه کنار گذاشته می‌شه. اسکیماها توی تخمین و کالیبراسیون حساب می‌شن.

**مجوزها:** ابزار ناشناخته → «there is no tool named». مسدود → «the user has turned this tool off». با تأیید → رویداد `tool_confirm{callId, tool, args}`، حباب بله / همیشه / نه، جواب با فرمان `tool_confirm{callId, answer}`. اگه ۲ دقیقه جواب نیاد یا پیام لغو بشه، یعنی «نه». «همیشه» برای بقیه همون پیام اعمال می‌شه و بعد از پیام به‌صورت `auto` در `settings.tools.permissions` ذخیره می‌شه.

**یادآورها:** جدول `reminders` در SQLite (بعد از ری‌استارت هم می‌مونن). مدل فقط `in_minutes` یا `at` (ساعت محلی) می‌ده و همه حساب زمان در Rust انجام می‌شه. نخ پس‌زمینه هر ۲ ثانیه یادآورهای سررسیده رو برمی‌داره: Aura رو نشون می‌ده، رویداد `aura://reminder` می‌فرسته (دست تکون دادن، حباب، «دینگ» با WebAudio) و جمله رو به گفتگو اضافه می‌کنه (اگه پیامی در جریان باشه، بعد از تموم شدنش). یادآوری که بیشتر از ۲ دقیقه دیر شده (برنامه بسته بوده) می‌گه «یه کم دیر شد».

**`memory`:** فکت انگلیسی با منبع `user` (حافظه پس‌زمینه بازنویسیش نمی‌کنه). اگه با موفقیت ذخیره بشه، اجرای فوری حافظه به خاطر «یادت باشه» دیگه لازم نیست. `forget` فقط وقتی پاک می‌کنه که یه فکت به‌وضوح بهترین تطابق باشه. وگرنه نزدیک‌ترین‌ها رو برمی‌گردونه تا Aura بپرسه کدوم.

**`system_info`:** CPU و RAM و دیسک از `sysinfo` (چندسکویی). باتری روی ویندوز از `GetSystemPowerStatus`، روی لینوکس از `/sys/class/power_supply`.

- `open` با هدفی که URL نباشه، فقط میانبرهای منوی Start رو باز می‌کنه. **اجرای دستور شل دلخواه وجود نداره.**

---

## 🗨️ موتور Proactive

> از اول روی **Sensorها** ساخته می‌شه (`trait Sensor`، رویداد `SensorEvent`). نسخه ۱ فقط حس‌های `idle`، `clock` و `fullscreen` رو داره. حس‌های بعدی (برنامه فعال، موسیقی، vision) در [LIVING.md](LIVING.md) هستن.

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
  تریگر برنده → درخواست کوتاه به AI (+ «Write in Persian/English.»، بخش زبان در CHARACTER.md) → emit("proactive_message")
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
