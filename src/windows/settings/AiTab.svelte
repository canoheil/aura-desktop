<script lang="ts">
  // "سرویس AI" tab: Ollama address and status, model (installed list, capabilities, download), generation
  // settings, where the context goes, and the personality test. Edits stay in the draft until "ذخیره".
  import { onMount } from 'svelte';
  import type { AiStatus } from '../../lib/ipc/chat';
  import { aiModelCaps, aiModels, aiStatusAt, onAiStatus, openExternal, toAiError, type ModelCaps, type ModelInfo } from '../../lib/ipc/settings';
  import type { AiForm } from '../../lib/settings/form.svelte';
  import { aiErrorText, ctxLabel, KEEP_ALIVE_OPTIONS, modelMeta, NUM_CTX_OPTIONS, withCurrent } from '../../lib/settings/format';
  import BudgetChart from './BudgetChart.svelte';
  import ProbePanel from './ProbePanel.svelte';
  import PullBox from './PullBox.svelte';

  let { form }: { form: AiForm } = $props();

  let status = $state<AiStatus | null>(null);
  let checking = $state(false);
  let models = $state<ModelInfo[] | null>(null);
  let modelsError = $state<string | null>(null);
  let caps = $state<ModelCaps | null>(null);
  let capsError = $state<string | null>(null);
  let showPull = $state(false);
  let statusRun = 0;
  let capsRun = 0;

  /** An address typed but not saved yet is checked directly; otherwise the saved one. */
  const pendingBase = $derived(form.draft.baseUrl.trim() !== form.saved.baseUrl ? form.draft.baseUrl.trim() || undefined : undefined);
  const ctxOptions = $derived(withCurrent(NUM_CTX_OPTIONS, form.draft.numCtx, ctxLabel));
  const keepOptions = $derived(withCurrent(KEEP_ALIVE_OPTIONS, form.draft.keepAlive, (v) => v));
  const modelNames = $derived(models?.map((m) => m.name) ?? []);
  const modelMissing = $derived(form.draft.model !== '' && models != null && !modelNames.includes(form.draft.model));
  const hasThinking = $derived(caps?.capabilities.includes('thinking') ?? null);
  const ctxCapped = $derived(caps?.contextLength != null && caps.contextLength < form.draft.numCtx ? caps.contextLength : null);

  async function check(): Promise<void> {
    const id = ++statusRun;
    checking = true;
    const base = pendingBase;
    const s = await aiStatusAt(base);
    if (id !== statusRun) return;
    status = s;
    checking = false;
    if (s.reachable) await loadModels(base);
    else models = null;
  }

  async function loadModels(base = pendingBase): Promise<void> {
    modelsError = null;
    try {
      models = await aiModels(base);
      if (models.length === 0) showPull = true;
    } catch (e) {
      models = null;
      const err = toAiError(e);
      modelsError = aiErrorText(err.kind, err.message);
    }
  }

  // Capabilities of the chosen model (re-read when the model or the server changes).
  $effect(() => {
    const model = form.draft.model;
    const base = pendingBase;
    void models; // after a download, the model may exist now
    const id = ++capsRun;
    caps = null;
    capsError = null;
    if (!model) return;
    aiModelCaps(model, base).then(
      (c) => id === capsRun && (caps = c),
      (e) => {
        if (id !== capsRun) return;
        const err = toAiError(e);
        capsError = err.kind === 'model_missing' ? null : aiErrorText(err.kind, err.message);
      },
    );
  });

  onMount(() => {
    void check();
    let unlisten = () => {};
    void onAiStatus((s) => {
      if (!pendingBase) status = s;
    }).then((u) => (unlisten = u));
    return () => unlisten();
  });

  async function pulled(model: string): Promise<void> {
    await loadModels();
    if (!form.draft.model || modelMissing) form.draft.model = model;
  }

  function onBaseKey(e: KeyboardEvent): void {
    if (e.key === 'Enter') void check();
  }

  async function saveBeforeTest(): Promise<boolean> {
    return form.dirty ? form.save() : true;
  }
</script>

<section class="card">
  <h2>اتصال به Ollama</h2>
  <div class="status row" aria-live="polite">
    {#if checking || !status}
      <span class="dot busy"></span><span>در حال بررسی…</span>
    {:else if status.reachable}
      <span class="dot ok"></span>
      <span>وصل شد · Ollama <span class="ltr">{status.version}</span></span>
    {:else}
      <span class="dot bad"></span>
      <span>Ollama پیدا نشد</span>
    {/if}
  </div>
  {#if status && !status.reachable && !checking}
    <div class="missing">
      <p class="hint">
        Aura برای فکر کردن از <b>Ollama</b> استفاده می‌کنه؛ یه برنامه رایگان که مدل رو روی همین سیستم اجرا می‌کنه. نصبش کن (یا اگه نصبه، بازش کن) و دوباره امتحان کن.
      </p>
      {#if status.error}<p class="hint ltr detail">{status.error.message}</p>{/if}
      <div class="row">
        <button type="button" class="btn primary" onclick={() => openExternal('ollama_download')}>دانلود Ollama</button>
        <button type="button" class="btn" onclick={check}>دوباره امتحان کن</button>
      </div>
    </div>
  {/if}
  <label class="field">
    <span class="label">آدرس سرور</span>
    <div class="row">
      <input class="input grow ltr" bind:value={form.draft.baseUrl} onkeydown={onBaseKey} spellcheck="false" placeholder="http://127.0.0.1:11434" />
      <button type="button" class="btn" onclick={check} disabled={checking}>بررسی</button>
    </div>
    <p class="hint">معمولاً لازم نیست عوضش کنی. برای Ollama روی یه سیستم دیگه توی شبکه: <span class="ltr">http://192.168.1.5:11434</span></p>
  </label>
</section>

<section class="card">
  <h2>مدل</h2>
  <div class="field">
    <div class="row">
      <select class="select grow" dir="ltr" bind:value={form.draft.model} aria-label="مدل" disabled={models == null && !form.draft.model}>
        <option value="" dir="rtl">خودکار (بهترین Gemma نصب‌شده)</option>
        {#each models ?? [] as m (m.name)}
          <option value={m.name}>{m.name} — {modelMeta(m)}</option>
        {/each}
        {#if modelMissing || (models == null && form.draft.model)}
          <option value={form.draft.model}>{form.draft.model}{modelMissing ? ' (not installed)' : ''}</option>
        {/if}
      </select>
      <button type="button" class="btn" onclick={() => loadModels()} disabled={!status?.reachable} title="به‌روزرسانی لیست">↻</button>
    </div>
    {#if modelsError}<p class="error-text">{modelsError}</p>{/if}
    {#if models && models.length === 0}<p class="hint">هنوز هیچ مدلی نصب نیست؛ پایین یکی دانلود کن.</p>{/if}
    {#if modelMissing}<p class="error-text">این مدل روی این سرور نصب نیست. دانلودش کن یا یکی دیگه انتخاب کن.</p>{/if}
    {#if caps}
      <div class="chips">
        <span class="chip" class:yes={caps.capabilities.includes('tools')} class:no={!caps.capabilities.includes('tools')}>{caps.capabilities.includes('tools') ? '✓' : '✗'} ابزار</span>
        <span class="chip" class:yes={hasThinking} class:no={!hasThinking}>{hasThinking ? '✓' : '✗'} فکر کردن</span>
        <span class="chip" class:yes={caps.capabilities.includes('vision')} class:no={!caps.capabilities.includes('vision')}>{caps.capabilities.includes('vision') ? '✓' : '✗'} تصویر</span>
        {#if caps.contextLength}<span class="chip">حداکثر <span class="ltr">context {ctxLabel(caps.contextLength)}</span></span>{/if}
      </div>
    {:else if capsError}
      <p class="hint">{capsError}</p>
    {:else if !form.draft.model}
      <p class="hint">با اولین پیام بهترین مدل نصب‌شده انتخاب و ذخیره می‌شه.</p>
    {/if}
  </div>
  <div class="field">
    {#if showPull || (models && models.length === 0)}
      <span class="label">دانلود مدل</span>
      <PullBox baseUrl={pendingBase} installed={modelNames} ondone={pulled} />
    {:else}
      <div><button type="button" class="btn ghost small" onclick={() => (showPull = true)} disabled={!status?.reachable}>+ دانلود مدل جدید</button></div>
    {/if}
  </div>
</section>

<section class="card">
  <h2>تولید جواب</h2>
  <label class="field">
    <span class="label">حافظه گفتگو (num_ctx)</span>
    <select class="select" bind:value={form.draft.numCtx}>
      {#each ctxOptions as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
    </select>
    <p class="hint">چقدر از گفتگو یادش بمونه. بیشتر = حافظه گرافیکی (VRAM) بیشتر و شروع کُندتر. زیر 8K پرامپت فشرده استفاده می‌شه.</p>
    {#if ctxCapped}<p class="hint warn">این مدل حداکثر {ctxLabel(ctxCapped)} رو قبول می‌کنه؛ همون استفاده می‌شه.</p>{/if}
  </label>
  <label class="field">
    <span class="label">مدل چقدر توی حافظه بمونه (keep_alive)</span>
    <select class="select" bind:value={form.draft.keepAlive}>
      {#each keepOptions as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
    </select>
    <p class="hint">بعد از آخرین پیام. اگه آزاد بشه، پیام بعدی چند ثانیه منتظر بارگذاری مدل می‌مونه.</p>
  </label>
  <div class="field">
    <div class="row">
      <span class="label grow">فکر کردن قبل از جواب (think)</span>
      <button
        type="button"
        class="switch"
        role="switch"
        aria-checked={form.draft.think}
        aria-label="فکر کردن قبل از جواب"
        disabled={hasThinking === false && !form.draft.think}
        onclick={() => (form.draft.think = !form.draft.think)}
      ></button>
    </div>
    <p class="hint">
      {#if hasThinking === false}
        این مدل قابلیت فکر کردن نداره.
      {:else}
        پیشنهاد نمی‌شه: جواب‌های کوتاه Aura ازش سودی نمی‌برن ولی چند ثانیه دیرتر شروع می‌شن.
      {/if}
    </p>
  </div>
</section>

<section class="card">
  <h2>بودجه context</h2>
  <p class="hint intro">هر پیام، دستورهای Aura و گفتگوی تا اینجا رو با هم می‌فرسته. وقتی گفتگو جا نشه، قدیمی‌ترین پیام‌ها از یادش می‌رن (توی تاریخچه می‌مونن).</p>
  <BudgetChart numCtx={form.draft.numCtx} />
</section>

<section class="card">
  <h2>تست شخصیت</h2>
  <p class="hint intro">
    سه پیام کوتاه فارسی و انگلیسی به مدل انتخاب‌شده می‌فرسته (بیرون از گفتگوی اصلی) و نشون می‌ده چقدر سریع جواب می‌ده، جواب‌هاش چقدر کوتاهه و دستورهای Aura رو رعایت می‌کنه یا نه.
  </p>
  <ProbePanel before={saveBeforeTest} note={form.dirty ? `تغییرات اول ذخیره می‌شن` : ''} />
</section>

<p class="foot hint">
  فعلاً فقط Ollama پشتیبانی می‌شه؛ سرویس‌های سازگار با OpenAI بعداً اضافه می‌شن.
</p>

<style>
  .status {
    margin-bottom: 12px;
  }
  .missing {
    display: grid;
    gap: 8px;
    margin-bottom: 14px;
    padding: 12px 14px;
    border: 1px solid rgba(255, 154, 184, 0.35);
    border-radius: 10px;
    background: rgba(255, 154, 184, 0.06);
  }
  .detail {
    color: var(--faint);
    font-size: 11.5px;
    text-align: left;
  }
  .warn {
    color: var(--warn);
  }
  .chips {
    margin-top: 4px;
  }
  .intro {
    margin-bottom: 12px;
  }
  .foot {
    margin: 16px 4px 0;
    color: var(--faint);
  }
</style>
