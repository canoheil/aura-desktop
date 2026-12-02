# ✨ Aura Desktop

> یه همراه انیمه‌ای که روی دسکتاپت زندگی می‌کنه، به هر سرویس هوش مصنوعی که بخوای وصل می‌شه، و باهاش با تایپ کردن حرف می‌زنی.
>
> *An anime desktop companion that lives on your Windows desktop, talks to any OpenAI-compatible AI service, and can do things for you.*

<p align="center">
  <img src="assets/reference/aura-character-sheet.png" width="520" alt="Aura character sheet">
</p>

## Aura کیه؟

Aura یه موجود آسمانی با موهای لاوندری، چشم‌های کریستالی و یه هاله نورانی پشت سرشه. شخصیتش شبیه **کورتانا**ست: آروم، باهوش، اولش یه کم سرد و فاصله‌دار، ولی گاهی شوخ‌طبعی خشکش رو نشون می‌ده و در اصل خیلی مهربونه. هرچی بیشتر باهاش وقت بگذرونی، گرم‌تر می‌شه.

## قابلیت‌ها (هدف نهایی)

- 🪟 **زندگی روی دسکتاپ.** کاراکتر Live2D فول‌بادی روی یه پنجره شفاف. کلیک از جاهای خالی پنجره رد می‌شه و به برنامه پشتش می‌رسه
- 🧠 **هر مغزی که بخوای.** Gemini، 9router، Ollama، OpenRouter، OpenAI یا هر endpoint سازگار با OpenAI، و جابه‌جایی بینشون با یه کلیک
- 💬 **چت دوزبانه.** فارسی یا انگلیسی، به همون زبونی جواب می‌ده که باهاش حرف می‌زنی
- 🎭 **احساسات واقعی.** حالت چهره، رنگ هاله و حرکاتش بر اساس مکالمه عوض می‌شه
- 💞 **سیستم صمیمیت.** از «محتاط» شروع می‌کنه و کم‌کم «صمیمی» می‌شه
- 🧩 **حافظه.** اسمت، علایقت و چیزایی که بهش گفتی یادش می‌مونه
- 🛠️ **انجام کار برات (Tool Calling).** بازکردن برنامه و لینک، یادآوری، یادداشت و غیره، با سیستم مجوز
- 🗨️ **سر صحبت رو باز می‌کنه.** میزانش از تنظیمات قابل کنترله (خاموش / کم / معمولی / زیاد)

## تکنولوژی

| بخش | انتخاب |
|---|---|
| دسکتاپ | Tauri v2 (Rust) |
| فرانت‌اند | Svelte 5 + TypeScript + Vite |
| رندر کاراکتر | PixiJS v8 + `untitled-pixi-live2d-engine` + Live2D Cubism Core |
| اتصال به AI | کلاینت OpenAI-compatible در Rust، با استریم SSE |
| حافظه | SQLite (لوکال) |
| کلیدهای API | Windows Credential Manager |
| پلتفرم | Windows 10/11 |

## داکیومنت‌ها

| فایل | محتوا |
|---|---|
| [docs/PLAN.md](docs/PLAN.md) | نقشه راه و فازهای پروژه |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | معماری فنی، ماژول‌ها و جریان داده |
| [docs/CHARACTER.md](docs/CHARACTER.md) | شخصیت، System Prompt، احساسات، صمیمیت و هاله |
| [docs/AI_PROVIDERS.md](docs/AI_PROVIDERS.md) | اتصال به سرویس‌های AI (Gemini، 9router، Ollama...) |
| [docs/LIVE2D_ART_GUIDE.md](docs/LIVE2D_ART_GUIDE.md) | راهنمای آماده‌سازی آرت، لایه‌بندی PSD و ریگ |

## وضعیت

🟣 **فاز ۰: طراحی و برنامه‌ریزی** (انجام شد). مرحله بعد: فاز ۱ (اسکلت اپ).
