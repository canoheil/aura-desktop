# ✨ Aura Desktop

> یه همراه انیمه‌ای که روی دسکتاپت زندگی می‌کنه، با مدل AI لوکال (Ollama) کار می‌کنه، و باهاش با تایپ کردن حرف می‌زنی.
>
> *An anime desktop companion that lives on your Windows desktop, runs on a local Ollama model, and can do things for you.*

<p align="center">
  <img src="public/sprites/aura/idle/idle_00.png" height="380" alt="Aura">
  &nbsp;&nbsp;
  <img src="assets/reference/aura-character-sheet.png" height="380" alt="Aura character sheet">
</p>

## Aura کیه؟

Aura یه موجود آسمانی با موهای لاوندری، چشم‌های کریستالی و یه هاله نورانی پشت سرشه. شخصیتش شبیه **کورتانا**ست: آروم، باهوش، اولش یه کم سرد و فاصله‌دار، ولی گاهی شوخ‌طبعی خشکش رو نشون می‌ده و در اصل خیلی مهربونه. هرچی بیشتر باهاش وقت بگذرونی، گرم‌تر می‌شه.

## قابلیت‌ها (هدف نسخه ۱)

- 🪟 **زندگی روی دسکتاپ.** کاراکتر انیمیشنی فول‌بادی روی یه پنجره شفاف. نفس می‌کشه، تکون می‌خوره، و کلیک از جاهای خالی دورش رد می‌شه
- 🧠 **مغز لوکال.** با هر مدلی که روی [Ollama](https://ollama.com) داری کار می‌کنه، کاملاً آفلاین
- 💬 **چت دوزبانه.** فارسی یا انگلیسی، به همون زبونی جواب می‌ده که باهاش حرف می‌زنی
- 🎭 **واکنش زنده.** موقع تایپ تو گوش می‌ده، موقع انتظار فکر می‌کنه، موقع جواب حرف می‌زنه، و خوشحال یا ناراحت می‌شه
- 💞 **سیستم صمیمیت.** از «محتاط» شروع می‌کنه و کم‌کم «صمیمی» می‌شه
- 🧩 **حافظه.** اسمت، علایقت و چیزایی که بهش گفتی یادش می‌مونه
- 🛠️ **انجام کار برات.** بازکردن برنامه و لینک، یادآوری، یادداشت و غیره، با سیستم مجوز
- 🗨️ **سر صحبت رو باز می‌کنه.** میزانش از تنظیمات قابل کنترله (خاموش / کم / معمولی / زیاد)

## تکنولوژی

| بخش | انتخاب |
|---|---|
| دسکتاپ | Tauri v2 (Rust) |
| فرانت‌اند | Svelte 5 + TypeScript + Vite |
| کاراکتر | انیمیشن اسپرایت (۸ انیمیشن، ۸۴ فریم) روی PixiJS v8 + حرکت‌های ریز با کد |
| AI | Ollama (API بومی `/api/chat`، استریم) |
| حافظه | SQLite (لوکال) |
| پلتفرم | Windows 10/11 |

## داکیومنت‌ها

| فایل | محتوا |
|---|---|
| [docs/PLAN.md](docs/PLAN.md) | تصمیم‌ها، نقشه راه و فازهای پروژه |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | معماری فنی، Animation Director، جریان داده |
| [docs/CHARACTER.md](docs/CHARACTER.md) | شخصیت، System Prompt، احساسات، صمیمیت و هاله |
| [docs/SPRITES.md](docs/SPRITES.md) | انیمیشن‌ها، قوانین پخش، مسیر وارد کردن انیمیشن جدید، QA |
| [docs/AI_PROVIDERS.md](docs/AI_PROVIDERS.md) | اتصال به Ollama، انتخاب مدل، مدیریت خطا |
| [docs/LIVING.md](docs/LIVING.md) | آینده: Aura زنده (زندگی وقتی نیستی، آگاهی از سیستم، دیدن صفحه) |

## ساختار

```
src/                   فرانت‌اند (Svelte 5 + PixiJS): کاراکتر، Director، هاله، دیباگ
src-tauri/             بک‌اند Rust (Tauri v2): پنجره، Tray، click-through، تنظیمات
public/sprites/aura/   فریم‌های تثبیت‌شده که اپ نشون می‌ده + manifest.json (خروجی stabilize_sprites.py)
assets/sprites/aura/   فریم‌های خام (منبع)
tools/                 import_sprites.py · despill.py · stabilize_sprites.py · make_icon.py  (آماده‌سازی asset)
tests/render/          تست رندر توی Chrome (لبه‌ها، crossfade)
assets/reference/      شیت کاراکتر
docs/                  داکیومنت‌ها و بررسی‌ها
```

## وضعیت

🟣 **فاز ۰: طراحی و آماده‌سازی** انجام شد.
🟣 **فاز ۱: اسکلت و بدن** کدش نوشته شده و تست شده؛ مونده تست دستی روی ویندوز.

## اجرا (ویندوز)

پیش‌نیازها: [Rust](https://rustup.rs) (۱.۹۲ به بالا)، Node.js 20 به بالا، pnpm 10 (`npm i -g pnpm@10`)، و WebView2 (روی ویندوز ۱۰/۱۱ معمولاً هست).

```powershell
pnpm install
pnpm tauri dev                      # اجرای اپ
$env:AURA_DEBUG=1; pnpm tauri dev   # همراه پنل دیباگ
pnpm tauri build                    # ساخت نصاب (src-tauri/target/release/bundle/nsis/)
```

فقط فرانت‌اند توی مرورگر (بدون Rust، با پنل دیباگ): `pnpm dev` و بعد `http://localhost:1420`.
تست‌ها: `pnpm check` · `pnpm test` · `pnpm test:render` (به Chrome یا Edge نیاز داره؛ مسیرش با `CHROME_PATH`) · `cd src-tauri && cargo test`
