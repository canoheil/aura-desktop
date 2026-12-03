# 🧠 اتصال به AI

## نسخه ۱: فقط Ollama

نسخه اول Aura فقط با **[Ollama](https://ollama.com)** کار می‌کنه. معماری از اول طوری ساخته شده که اضافه کردن سرویس‌های دیگه بعداً بدون تغییر بقیه کد ممکن باشه (پایین‌تر: «بعداً»).

### چرا API بومی Ollama و نه endpoint سازگار با OpenAI؟

Ollama هر دو رو داره (`/api/chat` و `/v1/chat/completions`). چون نسخه ۱ فقط Ollama رو پشتیبانی می‌کنه، از **API بومی** استفاده می‌کنیم، چون چیزهایی داره که برای یه همراه دسکتاپ مهمن:

| قابلیت | `/api/chat` (بومی) | `/v1/...` (سازگار با OpenAI) |
|---|---|---|
| تنظیم اندازه context برای هر درخواست (`options.num_ctx`) | ✅ | ❌ (فقط با ساختن Modelfile جدید) |
| بارگذاری‌شده نگه داشتن مدل (`keep_alive`) | ✅ | ❌ |
| کنترل thinking (`think`) و جدا بودن متن استدلال (`message.thinking`) | ✅ | تا حدی (`reasoning_effort`) |
| قابلیت‌های مدل (`/api/show` → `capabilities`، `context_length`، `thinking`) | ✅ | ❌ |
| دانلود مدل از داخل اپ (`/api/pull`) | ✅ | ❌ |

مهم‌ترینش `num_ctx` هست: **پیش‌فرض context در Ollama روی کارت‌های گرافیک با کمتر از ۲۴ گیگ VRAM فقط 4k توکنه.** با API بومی، اندازه context رو خودمون برای هر درخواست تعیین می‌کنیم.

### رفتار Ollama با پر شدن context

بررسی‌شده در کد Ollama (`server/prompt.go` و `llm/llama_server.go`):

| موقعیت | رفتار پیش‌فرض Ollama | مشکل برای Aura |
|---|---|---|
| پرامپت از `num_ctx` بزرگ‌تره | **پیام‌های قدیمی کامل حذف می‌شن.** پیام‌های system و آخرین پیام همیشه می‌مونن (`truncate`، پیش‌فرض `true`) | بی‌صدا اتفاق می‌افته. جایی برای جواب نگه نمی‌داره |
| خود system + آخرین پیام از `num_ctx` بزرگ‌ترن | **برش در سطح توکن:** فقط ۴ توکن اول (`num_keep`) می‌مونه و از اول باقی‌مونده (یعنی **System Prompt**) حذف می‌شه | Aura شخصیتش رو فراموش می‌کنه |
| context وسط تولید جواب پر بشه | **Context shift:** نصف توکن‌ها بعد از `num_keep` (یعنی System Prompt) دور ریخته می‌شن و تولید ادامه پیدا می‌کنه (`shift`، پیش‌فرض `true`) | Aura وسط جمله شخصیتش رو فراموش می‌کنه |

**تصمیم:** Aura همیشه `"truncate": false` و `"shift": false` می‌فرسته. این‌جوری Ollama **هیچ‌وقت بی‌صدا چیزی رو نمی‌بره**. اگه پرامپت جا نشه، خطای 400 (`prompt is longer than the context length`) برمی‌گردونه، و اگه جواب به آخر context برسه، تولید متوقف می‌شه. مدیریت بودجه کامل دست خود Aura هست ([بودجه Context](ARCHITECTURE.md#-بودجه-context)) و این دو تنظیم فقط محافظ آخرن.

> این دو فیلد توی `api/types.go` تعریف شدن ولی هنوز توی `docs/api.md` نیومدن. نسخه‌های قدیمی‌تر Ollama فیلدهای ناشناخته رو نادیده می‌گیرن، پس طراحی Aura به اون‌ها **وابسته نیست**.

---

## ⚙️ تنظیمات

```jsonc
{
  "ai": {
    "provider": "ollama",
    "base_url": "http://localhost:11434",  // یا آدرس یه سیستم دیگه توی شبکه
    "model": "",                            // در اولین اجرا از لیست مدل‌ها انتخاب می‌شه
    "num_ctx": 8192,                        // اندازه context. با 4096 هم کار می‌کنه (حالت فشرده)
    "keep_alive": "30m",                    // مدت بارگذاری‌شده موندن مدل بعد از آخرین پیام
    "think": false,                         // برای مدل‌های استدلالی: جواب سریع‌تر
    "temperature": 0.8,
    "reply": {                              // کنترل طول جواب (ARCHITECTURE.md: «کنترل طول جواب»)
      "chat":   { "soft_sentences": 3, "soft_chars": 300,  "num_predict": 200 },
      "detail": { "soft_chars": 1200, "num_predict": 600 }
    },
    "utility_model": null,                  // مدل کوچیک‌تر برای خلاصه‌سازی (اختیاری)
    "timeout_secs": 120                     // اولین درخواست بعد از بارگذاری مدل کُنده
  }
}
```

نسخه ۱ کلید API نداره، پس ذخیره کلید (Windows Credential Manager) به بعد موکول شد.

---

## 🔌 Endpointهای مورد استفاده

| Endpoint | کاربرد در Aura |
|---|---|
| `GET /api/version` | سلامت اتصال (هر ۳۰ ثانیه، و قبل از هر پیام اگه قبلاً قطع بوده) |
| `GET /api/tags` | لیست مدل‌های نصب‌شده برای تنظیمات |
| `POST /api/show` | `capabilities` (`tools`، `thinking`، `vision`)، `model_info.*.context_length`، کنترل‌های thinking |
| `POST /api/chat` | چت استریم (NDJSON: هر خط یه شیء JSON) |
| `POST /api/pull` | دانلود مدل از داخل اپ، با نوار پیشرفت |

### نمونه درخواست چت

```json
{
  "model": "<model>",
  "messages": [ { "role": "system", "content": "..." }, { "role": "user", "content": "سلام" } ],
  "stream": true,
  "think": false,
  "keep_alive": "30m",
  "truncate": false,
  "shift": false,
  "tools": [ { "type": "function", "function": { "name": "reminder", "description": "...", "parameters": { } } } ],
  "options": { "num_ctx": 8192, "temperature": 0.8, "num_predict": 200 }
}
```

### نکات پیاده‌سازی

- **استریم NDJSON هست، نه SSE.** خط‌به‌خط خونده می‌شه و آخرین شیء `"done": true` داره، به‌اضافه آمار (`prompt_eval_count`، `eval_count`).
- **`tool_calls` در `message.tool_calls` میاد** و `arguments` یه **شیء JSON** هست، نه رشته (برخلاف OpenAI). نتیجه ابزار با `role: "tool"` (و `tool_name`) برگردونده می‌شه.
- **Thinking پیش‌فرض خاموشه** و `think: false` همیشه صریح فرستاده می‌شه، چون Ollama برای مدل‌های thinking-دار (مثل Gemma 4) وقتی `think` فرستاده نشه خودش روشنش می‌کنه. جواب‌های ۱ تا ۳ جمله‌ای Aura از استدلال سودی نمی‌برن ولی چند ثانیه تأخیر می‌خورن. اگه کاربر روشنش کنه، فقط وقتی فرستاده می‌شه که `/api/show` قابلیت `thinking` رو گزارش کنه (وگرنه Ollama خطای 400 می‌ده).
- **Thinking:** اگه مدل نتونه thinking رو خاموش کنه (`/api/show` → `thinking.values` شامل `false` نباشه)، محتوای `message.thinking` **هیچ‌وقت نمایش داده نمی‌شه**. فقط رویداد `thinking` فرستاده می‌شه تا Aura انیمیشن `thinking` رو نشون بده.
- **ابزارها** فقط وقتی فرستاده می‌شن که `capabilities` شامل `tools` باشه.
- **`num_ctx`** اگه از `context_length` مدل بیشتر باشه، به همون اندازه محدود می‌شه.
- **لغو:** با بستن اتصال HTTP، Ollama تولید جواب رو متوقف می‌کنه.

---

## 🚀 اولین اجرا

```
Ollama در دسترسه؟ (GET /api/version)
 ├─ نه → «Ollama پیدا نشد» + لینک دانلود + دکمه «دوباره امتحان کن»
 └─ آره → مدلی نصب شده؟ (GET /api/tags)
           ├─ نه → پیشنهاد دانلود یه مدل (POST /api/pull با نوار پیشرفت)
           └─ آره → انتخاب مدل → /api/show → ذخیره قابلیت‌ها → سلام اول Aura (wave)
```

### انتخاب مدل

Aura به مدلی نیاز داره که:
1. **فارسی خوب** حرف بزنه (کیفیت مدل‌های کوچیک در فارسی خیلی فرق می‌کنه)
2. **Tool Calling** داشته باشه ([لیست مدل‌ها](https://ollama.com/search?c=tools))
3. دستور «با `[[emo:...]]` شروع کن» رو رعایت کنه
4. توی VRAM کارت گرافیکت جا بشه (به‌اضافه حافظه `num_ctx`)

صفحه تنظیمات بعد از انتخاب مدل یه **«تست شخصیت»** کوتاه اجرا می‌کنه (یه پیام فارسی + یه پیام انگلیسی) و نشون می‌ده: زمان اولین توکن، سرعت تولید، پشتیبانی از ابزار، و رعایت تگ احساس.

> 💡 مدل‌های **Cloud** در Ollama (نیاز به حساب ollama.com دارن) هم از همون `localhost:11434` در دسترسن. پس حتی با «فقط Ollama» می‌شه از مدل‌های بزرگ استفاده کرد، بدون تغییر کد. ولی در این حالت پیام‌ها از سیستمت خارج می‌شن.

---

## ❗ مدیریت خطا

| خطا | تشخیص | واکنش Aura |
|---|---|---|
| Ollama اجرا نمی‌شه | اتصال رد شد (connection refused) | انیمیشن `error` + هاله `offline` + «انگار Ollama خاموشه...» |
| مدل نصب نیست | HTTP 404 / `model not found` | پیشنهاد `pull` از داخل اپ |
| بارگذاری مدل کُنده | اولین توکن دیر میاد | انیمیشن `thinking` ادامه پیدا می‌کنه. پیام «دارم بیدار می‌شم...» بعد از ۸ ثانیه |
| خطای داخلی Ollama | HTTP 500 (اغلب کمبود VRAM یا RAM موقع بارگذاری مدل) | نمایش متن خطا + پیشنهاد کم کردن `num_ctx` یا مدل کوچیک‌تر |
| قطع شدن وسط جواب | پایان استریم بدون `done` | نگه داشتن متن تا همین‌جا + «حرفم نصفه موند...» |
| پرامپت بزرگ‌تر از context | HTTP 400 `prompt is longer than the context length` (تخمین توکن اشتباه بوده) | بی‌صدا: حذف یه دسته از تاریخچه، اصلاح کالیبراسیون و یه بار تلاش دوباره |
| جواب به سقف رسید | `done_reason: "length"` | جواب تا همین‌جا نمایش داده می‌شه و آخرش «…» میاد |

---

## 🔮 بعداً: سرویس‌های دیگه

`OpenAiCompatProvider` یه پیاده‌سازی دوم از همون `ChatProvider` هست، با پروفایل‌های قابل انتخاب:

| سرویس | Base URL |
|---|---|
| Google Gemini | `https://generativelanguage.googleapis.com/v1beta/openai` |
| 9router (لوکال) | `http://localhost:20128/v1` |
| OpenRouter | `https://openrouter.ai/api/v1` |
| LM Studio (لوکال) | `http://localhost:1234/v1` |

همراه با این قابلیت اضافه می‌شن: ذخیره کلید API در Windows Credential Manager، دکمه «تست اتصال»، و جابه‌جایی پروفایل از منوی Tray.
