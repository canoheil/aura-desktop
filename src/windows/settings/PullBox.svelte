<script lang="ts">
  // Download a model through Ollama (/api/pull) with a progress bar, speed and time left. Cancelling stops
  // the download; Ollama keeps the finished parts, so starting it again resumes.
  import { onDestroy } from 'svelte';
  import { aiPullCancel, aiPullModel, type PullEvent, type PullProgress } from '../../lib/ipc/settings';
  import { aiErrorText, formatBytes, formatEta, percent, pullPhaseLabel, RateMeter, SUGGESTED_MODELS } from '../../lib/settings/format';

  let {
    baseUrl = undefined,
    installed = [],
    ondone,
  }: {
    /** Unsaved server address to use instead of the saved one. */
    baseUrl?: string;
    installed?: string[];
    ondone?: (model: string) => void;
  } = $props();

  let name = $state(SUGGESTED_MODELS[0].name);
  let running = $state(false);
  let progress = $state<PullProgress | null>(null);
  let error = $state<string | null>(null);
  let finished = $state<string | null>(null);
  let speed = $state<number | null>(null);
  let eta = $state<number | null>(null);
  let run = 0;
  const meter = new RateMeter();

  const pct = $derived(progress ? percent(progress.completed, progress.total) : null);
  const isInstalled = $derived(installed.includes(name.trim()));

  function start(): void {
    const model = name.trim();
    if (!model || running) return;
    const id = ++run;
    running = true;
    error = null;
    finished = null;
    progress = null;
    speed = eta = null;
    meter.reset();
    void aiPullModel(model, baseUrl, (e) => onEvent(id, e));
  }

  function onEvent(id: number, e: PullEvent): void {
    if (id !== run) return;
    switch (e.type) {
      case 'progress':
        progress = { phase: e.phase, status: e.status, completed: e.completed, total: e.total };
        if (e.phase === 'downloading') {
          meter.push(e.completed, performance.now());
          speed = meter.bytesPerSec;
          eta = meter.eta(e.total - e.completed);
        } else {
          speed = eta = null;
        }
        break;
      case 'done':
        running = false;
        finished = e.model;
        ondone?.(e.model);
        break;
      case 'error':
        running = false;
        error = e.kind === 'cancelled' ? 'لغو شد. دوباره که بزنی از همون‌جا ادامه می‌ده.' : aiErrorText(e.kind, e.message);
        break;
    }
  }

  function cancel(): void {
    void aiPullCancel();
  }

  onDestroy(() => {
    if (running) void aiPullCancel();
  });
</script>

<div class="pull">
  <div class="suggest chips">
    {#each SUGGESTED_MODELS as s (s.name)}
      <button type="button" class="chip pick" class:active={name === s.name} disabled={running} onclick={() => (name = s.name)}>
        <span class="ltr">{s.name}</span>
        <span class="note">{s.note}</span>
      </button>
    {/each}
  </div>
  <div class="row">
    <input class="input grow ltr" bind:value={name} disabled={running} placeholder="gemma4:e2b" spellcheck="false" aria-label="اسم مدل" onkeydown={(e) => e.key === 'Enter' && start()} />
    {#if running}
      <button type="button" class="btn" onclick={cancel}>لغو</button>
    {:else}
      <button type="button" class="btn primary" onclick={start} disabled={!name.trim()}>{isInstalled ? 'دانلود دوباره' : 'دانلود'}</button>
    {/if}
  </div>

  {#if running || (progress && !error)}
    <div class="progress" aria-live="polite">
      <div class="bar" class:indeterminate={running && pct == null} role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={pct == null ? undefined : Math.round(pct)}>
        <span style:width="{pct ?? 0}%"></span>
      </div>
      <div class="meta">
        <span>{progress ? pullPhaseLabel(progress.phase, progress.status) : 'شروع…'}{#if pct != null && progress?.phase === 'downloading'}&nbsp;· {Math.floor(pct).toLocaleString('fa-IR')}٪{/if}</span>
        {#if progress && progress.total > 0 && progress.phase === 'downloading'}
          <span class="muted">
            {formatBytes(progress.completed)} از {formatBytes(progress.total)}{#if speed}&nbsp;· {formatBytes(speed)}/ثانیه{/if}{#if eta != null}&nbsp;· {formatEta(eta)} مونده{/if}
          </span>
        {/if}
      </div>
    </div>
  {/if}
  {#if finished}
    <p class="ok">✓ <span class="ltr">{finished}</span> نصب شد.</p>
  {/if}
  {#if error}
    <p class="error-text">{error}</p>
  {/if}
  <p class="hint">
    اسم هر مدلی از کتابخونه Ollama رو می‌تونی بنویسی. مدل‌ها چند گیگابایتن و دانلودشون ممکنه طول بکشه.
  </p>
</div>

<style>
  .pull {
    display: grid;
    gap: 10px;
  }
  .pick {
    flex-direction: column;
    align-items: flex-start;
    gap: 0;
    padding: 6px 12px;
    border-radius: 10px;
    cursor: pointer;
    text-align: start;
  }
  .pick .note {
    color: var(--muted);
    font-size: 11.5px;
  }
  .pick.active {
    border-color: var(--accent);
    background: rgba(140, 140, 240, 0.14);
  }
  .pick:disabled {
    cursor: default;
    opacity: 0.6;
  }
  .progress {
    display: grid;
    gap: 6px;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 4px 12px;
    font-size: 13px;
  }
  .muted {
    color: var(--muted);
  }
  .ok {
    margin: 0;
    color: var(--good);
  }
</style>
