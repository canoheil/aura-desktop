<script lang="ts">
  // First run (docs/AI_PROVIDERS.md, "اولین اجرا"): find Ollama → pick or download a model → optional
  // personality test → Aura's first hello (wave). "بعداً" skips to the normal settings.
  import { onMount } from 'svelte';
  import type { AiStatus } from '../../lib/ipc/chat';
  import { aiModels, aiStatusAt, openExternal, settingsSet, toAiError, type ModelInfo } from '../../lib/ipc/settings';
  import type { AiForm } from '../../lib/settings/form.svelte';
  import { aiErrorText, modelMeta, suggestModel } from '../../lib/settings/format';
  import ProbePanel from './ProbePanel.svelte';
  import PullBox from './PullBox.svelte';

  let { form, onfinish }: { form: AiForm; onfinish: (how: 'done' | 'skipped') => void } = $props();

  type Step = 'find' | 'model' | 'test';
  const STEPS: { id: Step; label: string }[] = [
    { id: 'find', label: 'پیدا کردن Ollama' },
    { id: 'model', label: 'انتخاب مدل' },
    { id: 'test', label: 'تست' },
  ];

  let step = $state<Step>('find');
  let status = $state<AiStatus | null>(null);
  let checking = $state(false);
  let showAddress = $state(false);
  let models = $state<ModelInfo[] | null>(null);
  let modelsError = $state<string | null>(null);
  let selected = $state('');
  let busy = $state(false);
  let error = $state<string | null>(null);
  let finishing = $state(false);

  const stepIndex = $derived(STEPS.findIndex((s) => s.id === step));
  const base = $derived(form.draft.baseUrl.trim() !== form.saved.baseUrl ? form.draft.baseUrl.trim() || undefined : undefined);

  async function check(): Promise<void> {
    checking = true;
    status = await aiStatusAt(base);
    checking = false;
    if (status.reachable) {
      await loadModels();
      setTimeout(() => step === 'find' && status?.reachable && (step = 'model'), 700);
    }
  }

  async function loadModels(): Promise<void> {
    modelsError = null;
    try {
      models = await aiModels(base);
      if (!selected || !models.some((m) => m.name === selected)) selected = suggestModel(models) ?? '';
    } catch (e) {
      const err = toAiError(e);
      modelsError = aiErrorText(err.kind, err.message);
    }
  }

  async function pulled(model: string): Promise<void> {
    await loadModels();
    selected = model;
  }

  /** Saves the address + chosen model, then the test step. */
  async function chooseModel(): Promise<void> {
    if (!selected) return;
    busy = true;
    error = null;
    const ok = await form.save({ model: selected, baseUrl: form.draft.baseUrl });
    busy = false;
    if (ok) step = 'test';
    else error = form.error;
  }

  async function finish(how: 'done' | 'skipped'): Promise<void> {
    finishing = true;
    try {
      await settingsSet({ firstRunDone: true });
      onfinish(how);
    } catch (e) {
      error = String(e);
      finishing = false;
    }
  }

  onMount(() => void check());
</script>

<div class="setup">
  <aside class="side">
    <img src="/sprites/aura/wave/wave_05.png" alt="" class="portrait" draggable="false" />
  </aside>

  <main class="main">
    <header>
      <h1>سلام! بیا Aura رو راه بندازیم.</h1>
      <p class="hint">Aura با یه مدل هوش مصنوعی که روی همین سیستم اجرا می‌شه فکر می‌کنه و حرف می‌زنه. هیچ پیامی از سیستمت خارج نمی‌شه.</p>
      <ol class="steps">
        {#each STEPS as s, i (s.id)}
          <li class:done={i < stepIndex} class:current={i === stepIndex}><span class="n">{(i + 1).toLocaleString('fa-IR')}</span>{s.label}</li>
        {/each}
      </ol>
    </header>

    {#if step === 'find'}
      <section class="card">
        <div class="row status" aria-live="polite">
          {#if checking || !status}
            <span class="dot busy"></span><span>دنبال Ollama می‌گردم…</span>
          {:else if status.reachable}
            <span class="dot ok"></span><span>پیدا شد! Ollama <span class="ltr">{status.version}</span></span>
          {:else}
            <span class="dot bad"></span><b>Ollama پیدا نشد</b>
          {/if}
        </div>
        {#if status && !status.reachable && !checking}
          <p>
            <b>Ollama</b> یه برنامه رایگانه که مدل‌های هوش مصنوعی رو روی خود سیستمت اجرا می‌کنه. دانلود و نصبش کن، بعد اینجا «دوباره امتحان کن» رو بزن. اگه نصبه، فقط بازش کن.
          </p>
          <div class="row">
            <button type="button" class="btn primary" onclick={() => openExternal('ollama_download')}>دانلود Ollama</button>
            <button type="button" class="btn" onclick={check}>دوباره امتحان کن</button>
            <button type="button" class="btn ghost small" onclick={() => (showAddress = !showAddress)}>روی یه آدرس دیگه‌ست؟</button>
          </div>
          {#if showAddress}
            <div class="row address">
              <input class="input grow ltr" bind:value={form.draft.baseUrl} spellcheck="false" placeholder="http://127.0.0.1:11434" onkeydown={(e) => e.key === 'Enter' && check()} />
              <button type="button" class="btn" onclick={check}>بررسی</button>
            </div>
          {/if}
        {/if}
      </section>
    {:else if step === 'model'}
      <section class="card">
        {#if models == null}
          {#if modelsError}<p class="error-text">{modelsError}</p>{:else}<div class="row"><span class="dot busy"></span>لیست مدل‌ها…</div>{/if}
        {:else if models.length === 0}
          <h2>هنوز هیچ مدلی نصب نیست</h2>
          <p class="hint">یکی دانلود کن. برای شروع <span class="ltr">gemma4:e2b</span> پیشنهاد می‌شه: سبکه، فارسی بلده و از ابزارها پشتیبانی می‌کنه.</p>
          <PullBox baseUrl={base} ondone={pulled} />
        {:else}
          <h2>Aura با کدوم مدل فکر کنه؟</h2>
          <div class="models" role="radiogroup" aria-label="مدل">
            {#each models as m (m.name)}
              <label class="model" class:active={selected === m.name}>
                <input type="radio" name="model" value={m.name} bind:group={selected} />
                <span class="grow">
                  <span class="ltr name">{m.name}</span>
                  {#if m.name === suggestModel(models)}<span class="badge">پیشنهادی</span>{/if}
                  <span class="meta ltr">{modelMeta(m)}</span>
                </span>
              </label>
            {/each}
          </div>
          <details class="more">
            <summary>یه مدل دیگه دانلود کن</summary>
            <PullBox baseUrl={base} installed={models.map((m) => m.name)} ondone={pulled} />
          </details>
        {/if}
        {#if error}<p class="error-text">{error}</p>{/if}
      </section>
      <div class="nav">
        <button type="button" class="btn ghost" onclick={() => (step = 'find')}>قبلی</button>
        <button type="button" class="btn primary" onclick={chooseModel} disabled={!selected || busy}>{busy ? 'ذخیره…' : 'ادامه'}</button>
      </div>
    {:else}
      <section class="card">
        <h2>یه تست کوچیک</h2>
        <p class="hint">چند پیام کوتاه فارسی و انگلیسی به <span class="ltr">{form.saved.model}</span> فرستاده می‌شه تا ببینیم چقدر سریعه و شخصیت Aura رو درست بازی می‌کنه یا نه. بار اول بارگذاری مدل چند ثانیه طول می‌کشه.</p>
        <ProbePanel />
      </section>
      <div class="nav">
        <button type="button" class="btn ghost" onclick={() => (step = 'model')}>قبلی</button>
        <button type="button" class="btn primary" onclick={() => finish('done')} disabled={finishing}>تموم! Aura رو صدا کن</button>
      </div>
    {/if}

    <footer>
      <button type="button" class="btn ghost small" onclick={() => finish('skipped')} disabled={finishing}>بعداً تنظیمش می‌کنم</button>
    </footer>
  </main>
</div>

<style>
  .setup {
    display: flex;
    height: 100%;
  }
  .side {
    display: flex;
    flex: none;
    align-items: flex-end;
    justify-content: center;
    width: 210px;
    padding: 24px 0 0;
    background: radial-gradient(120% 60% at 50% 30%, rgba(140, 140, 240, 0.22), transparent 70%), var(--bg-2);
    border-inline-end: 1px solid var(--line);
  }
  .portrait {
    width: 190px;
    max-height: 100%;
    object-fit: contain;
    object-position: bottom;
    -webkit-user-drag: none;
  }
  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
    padding: 24px 28px 16px;
    overflow-y: auto;
  }
  h1 {
    margin: 0 0 4px;
    font-size: 20px;
    font-weight: 700;
  }
  .steps {
    display: flex;
    gap: 18px;
    margin: 14px 0 0;
    padding: 0;
    list-style: none;
    color: var(--faint);
    font-size: 13px;
  }
  .steps li {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .steps .n {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border: 1px solid var(--line-strong);
    border-radius: 50%;
    font-size: 12px;
  }
  .steps .current {
    color: var(--text);
  }
  .steps .current .n {
    border-color: transparent;
    background: var(--accent-deep);
    color: #fff;
  }
  .steps .done {
    color: var(--good);
  }
  .steps .done .n {
    border-color: rgba(127, 224, 181, 0.5);
  }
  .status {
    margin-bottom: 8px;
  }
  .card p {
    margin: 0 0 12px;
  }
  .address {
    margin-top: 10px;
  }
  .models {
    display: grid;
    gap: 6px;
    max-height: 260px;
    overflow-y: auto;
  }
  .model {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg-2);
    cursor: pointer;
  }
  .model.active {
    border-color: var(--accent);
    background: rgba(140, 140, 240, 0.12);
  }
  .model input {
    accent-color: var(--accent);
  }
  .name {
    font-weight: 600;
  }
  .meta {
    display: block;
    color: var(--muted);
    font-size: 12px;
    text-align: right;
  }
  .badge {
    margin-inline-start: 6px;
    padding: 0 8px;
    border-radius: 99px;
    background: rgba(127, 224, 181, 0.15);
    color: var(--good);
    font-size: 11.5px;
  }
  .more {
    margin-top: 12px;
  }
  .more summary {
    margin-bottom: 8px;
    color: var(--muted);
    cursor: pointer;
  }
  .nav {
    display: flex;
    justify-content: space-between;
  }
  footer {
    margin-top: auto;
    text-align: center;
  }
</style>
