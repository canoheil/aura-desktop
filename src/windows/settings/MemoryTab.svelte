<script lang="ts">
  // "حافظه" tab: what Aura remembers about the user (facts, always English: her instructions are English),
  // the summary of older conversations, and "delete everything". Changes apply at once (no save bar):
  // every command returns the new state. A memory pass in the background refreshes the list
  // (`aura://memory-changed`).
  import { onMount } from 'svelte';
  import {
    MAX_FACT,
    memoryClear,
    memoryFactAdd,
    memoryFactDelete,
    memoryFactUpdate,
    memoryGet,
    onMemoryChanged,
    type Fact,
    type MemoryView,
  } from '../../lib/ipc/memory';
  import { faNum } from '../../lib/settings/format';
  import { CATEGORY_LABELS, filterFacts, looksPersian, memoryErrorText, sortFacts, timeAgo } from '../../lib/settings/memory';

  let { notify }: { notify: (text: string) => void } = $props();

  let view = $state<MemoryView | null>(null);
  let loadError = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  let newText = $state('');
  let query = $state('');
  let editing = $state<{ id: number; text: string } | null>(null);
  let confirmDelete = $state<number | null>(null);
  let confirmClear = $state(false);
  let now = $state(Date.now());
  let confirmTimer = 0;

  const facts = $derived(view ? filterFacts(sortFacts(view.facts), query) : []);
  const total = $derived(view?.facts.length ?? 0);
  const newIsPersian = $derived(looksPersian(newText));

  async function load(): Promise<void> {
    try {
      view = await memoryGet();
      loadError = null;
    } catch (e) {
      loadError = String(e);
    }
  }

  onMount(() => {
    void load();
    let unlisten = () => {};
    void onMemoryChanged(() => void load()).then((u) => (unlisten = u));
    const tick = setInterval(() => (now = Date.now()), 30_000);
    return () => {
      unlisten();
      clearInterval(tick);
      clearTimeout(confirmTimer);
    };
  });

  /** Runs a command that returns the new state; errors show under the list. */
  async function run(action: () => Promise<MemoryView>, done?: string): Promise<boolean> {
    busy = true;
    error = null;
    try {
      view = await action();
      if (done) notify(done);
      return true;
    } catch (e) {
      error = memoryErrorText(String(e));
      return false;
    } finally {
      busy = false;
    }
  }

  async function add(): Promise<void> {
    const text = newText.trim();
    if (!text || busy) return;
    if (await run(() => memoryFactAdd(text), 'یادش موند')) newText = '';
  }

  function startEdit(f: Fact): void {
    editing = { id: f.id, text: f.text };
    confirmDelete = null;
    error = null;
  }

  async function saveEdit(): Promise<void> {
    if (!editing || busy) return;
    const { id, text } = editing;
    const old = view?.facts.find((f) => f.id === id);
    if (old && old.text === text.trim()) {
      editing = null;
      return;
    }
    if (await run(() => memoryFactUpdate(id, text), 'درست شد')) editing = null;
  }

  function editKey(e: KeyboardEvent): void {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      void saveEdit();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      editing = null;
    }
  }

  function askDelete(id: number): void {
    if (confirmDelete !== id) {
      confirmDelete = id;
      clearTimeout(confirmTimer);
      confirmTimer = window.setTimeout(() => (confirmDelete = null), 3000);
      return;
    }
    confirmDelete = null;
    void run(() => memoryFactDelete(id), 'فراموشش کرد');
  }

  async function clearAll(): Promise<void> {
    confirmClear = false;
    editing = null;
    await run(() => memoryClear(), 'همه‌چیز پاک شد');
  }
</script>

{#if loadError}
  <section class="card">
    <p class="error-text">حافظه خونده نشد: <span class="ltr">{loadError}</span></p>
    <button type="button" class="btn small" onclick={() => void load()}>دوباره</button>
  </section>
{:else if view && !view.available}
  <section class="card">
    <h2>حافظه</h2>
    <p class="error-text">پایگاه داده حافظه باز نشد؛ این بار Aura چیزی یادش نمی‌مونه. برنامه رو دوباره باز کن.</p>
  </section>
{:else if view}
  <section class="card">
    <div class="row head">
      <h2 class="grow">چیزایی که Aura درباره‌ت می‌دونه</h2>
      {#if total}<span class="count">{faNum(total)} مورد</span>{/if}
    </div>
    <p class="hint intro">
      Aura این‌ها رو از گفتگوها یاد گرفته و همیشه یادشه. وقتی دو دقیقه ساکت باشی یا بگی «یادت باشه…»، چیزای مهم رو یادداشت می‌کنه. به انگلیسی
      ذخیره می‌شن چون دستورهای Aura انگلیسیه. هر کدوم اشتباهه، درستش کن یا پاکش کن.
    </p>

    <form
      class="row add"
      onsubmit={(e) => {
        e.preventDefault();
        void add();
      }}
    >
      <input class="input grow" bind:value={newText} maxlength={MAX_FACT} dir="auto" placeholder="مثلاً: I'm allergic to peanuts." aria-label="یه چیز تازه برای یادش" />
      <button type="submit" class="btn primary" disabled={busy || !newText.trim()}>یادش بده</button>
    </form>
    {#if newIsPersian}
      <p class="hint warn">فارسی هم کار می‌کنه، ولی انگلیسی بنویسی دقیق‌تر یادش می‌مونه.</p>
    {/if}

    {#if total > 8}
      <input class="input search" type="search" bind:value={query} dir="auto" placeholder="جستجو…" aria-label="جستجو در حافظه" />
    {/if}

    {#if error}
      <p class="error-text" role="alert">{error}</p>
    {/if}

    {#if total === 0}
      <p class="empty">هنوز چیزی یاد نگرفته. باهاش حرف بزن، یا بگو «یادت باشه…».</p>
    {:else if facts.length === 0}
      <p class="empty">چیزی پیدا نشد.</p>
    {:else}
      <ul class="facts">
        {#each facts as f (f.id)}
          <li class:editing={editing?.id === f.id}>
            {#if editing && editing.id === f.id}
              <!-- svelte-ignore a11y_autofocus -->
              <textarea class="input edit" bind:value={editing.text} maxlength={MAX_FACT} rows="2" dir="auto" spellcheck="false" autofocus onkeydown={editKey}></textarea>
              <div class="row actions">
                <span class="hint grow">Enter ذخیره · Esc لغو</span>
                <button type="button" class="btn ghost small" onclick={() => (editing = null)} disabled={busy}>لغو</button>
                <button type="button" class="btn primary small" onclick={() => void saveEdit()} disabled={busy || !editing.text.trim()}>ذخیره</button>
              </div>
            {:else}
              <p class="text" dir="auto">{f.text}</p>
              <div class="row meta">
                <span class="chip">{CATEGORY_LABELS[f.category]}</span>
                {#if f.source === 'user'}<span class="chip mine">نوشته خودت</span>{/if}
                <span class="when grow">{timeAgo(f.updatedAt, now)}</span>
                <button type="button" class="btn ghost small" onclick={() => startEdit(f)} disabled={busy}>ویرایش</button>
                <button type="button" class="btn ghost small" class:danger={confirmDelete === f.id} onclick={() => askDelete(f.id)} disabled={busy}>
                  {confirmDelete === f.id ? 'پاک شه؟' : 'پاک کن'}
                </button>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <section class="card">
    <h2>خلاصه گفتگوهای قبلی</h2>
    {#if view.summary}
      <p class="summary" dir="auto">{view.summary}</p>
    {:else}
      <p class="empty">هنوز خلاصه‌ای نیست؛ وقتی گفتگو طولانی بشه، قسمت‌های قدیمی اینجا خلاصه می‌شن.</p>
    {/if}
    <p class="hint">
      پیام‌های اخیر کلمه‌به‌کلمه برای Aura فرستاده می‌شن و قدیمی‌ترها به این خلاصه تبدیل می‌شن.
      {faNum(view.messages)} پیام ذخیره شده{#if view.lastPassAt != null}، آخرین مرور حافظه: {timeAgo(view.lastPassAt, now)}{/if}.
    </p>
  </section>

  <section class="card danger-zone">
    <h2>پاک کردن همه‌چیز</h2>
    <p class="hint">همه پیام‌ها، چیزایی که یادشه و خلاصه برای همیشه پاک می‌شن و Aura از اول شروع می‌کنه. شخصیت و تنظیمات سر جاشون می‌مونن.</p>
    <div class="row">
      {#if confirmClear}
        <span class="grow warn-text">مطمئنی؟ برگشت نداره.</span>
        <button type="button" class="btn ghost" onclick={() => (confirmClear = false)} disabled={busy}>نه</button>
        <button type="button" class="btn danger-btn" onclick={() => void clearAll()} disabled={busy}>آره، همه‌چیز پاک شه</button>
      {:else}
        <button type="button" class="btn danger-btn" onclick={() => (confirmClear = true)} disabled={busy || (total === 0 && view.messages === 0 && !view.summary)}>
          پاک کردن همه‌چیز
        </button>
      {/if}
    </div>
  </section>
{:else}
  <p class="hint">در حال خوندن حافظه…</p>
{/if}

<style>
  .head h2 {
    margin: 0;
  }
  .count {
    color: var(--faint);
    font-size: 12.5px;
  }
  .intro {
    margin: 6px 0 12px;
  }
  .add {
    margin-bottom: 4px;
  }
  .warn {
    color: var(--warn);
  }
  .search {
    margin-top: 10px;
  }
  .error-text {
    margin: 8px 0 0;
    color: var(--bad);
  }
  .warn-text {
    color: var(--warn);
  }
  .empty {
    margin: 12px 0 0;
    color: var(--faint);
  }
  .facts {
    display: grid;
    gap: 6px;
    margin: 12px 0 0;
    padding: 0;
    list-style: none;
  }
  .facts li {
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg-2);
  }
  .facts li.editing {
    border-color: var(--accent);
  }
  .text {
    margin: 0;
    overflow-wrap: anywhere;
    unicode-bidi: plaintext;
  }
  .meta {
    gap: 6px;
    margin-top: 2px;
    font-size: 12px;
  }
  .meta .chip {
    padding: 0 8px;
    font-size: 11.5px;
  }
  .chip.mine {
    border-color: rgba(140, 140, 240, 0.4);
    color: var(--accent);
  }
  .when {
    color: var(--faint);
  }
  .meta .btn {
    padding: 0 8px;
    font-size: 12px;
  }
  .btn.danger {
    color: var(--bad);
  }
  .edit {
    min-height: 56px;
    color: inherit;
    font: inherit;
    resize: vertical;
    unicode-bidi: plaintext;
  }
  .actions {
    margin-top: 6px;
  }
  .summary {
    margin: 0 0 8px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-2);
    overflow-wrap: anywhere;
    unicode-bidi: plaintext;
  }
  .danger-zone {
    border-color: rgba(255, 154, 184, 0.25);
  }
  .danger-zone .hint {
    margin-bottom: 10px;
  }
  .danger-btn {
    border-color: rgba(255, 154, 184, 0.45);
    color: var(--bad);
  }
  .danger-btn:hover:not(:disabled) {
    background: rgba(255, 154, 184, 0.12);
  }
</style>
