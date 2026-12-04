<script lang="ts">
  // "تست شخصیت": a few Persian and English messages with the real prompt, outside the conversation. Shows
  // each reply as it streams, then time to the first word, speed, tag compliance, reply length and a verdict.
  import { onDestroy } from 'svelte';
  import { stripTags } from '../../lib/chat/tags';
  import { aiTestCancel, aiTestModel, type ProbeEvent, type ProbeLang, type ProbeSample, type ProbeStart, type TagCheck } from '../../lib/ipc/settings';
  import { aiErrorText, ctxLabel, faNum, probeStats, probeVerdict, SLOW_TOKENS_PER_SEC } from '../../lib/settings/format';

  let {
    before = undefined,
    note = '',
  }: {
    /** Runs first (e.g. save unsaved settings); `false` aborts the test. */
    before?: () => Promise<boolean>;
    /** Shown under the button (e.g. "unsaved changes are saved first"). */
    note?: string;
  } = $props();

  interface Live {
    lang: ProbeLang;
    prompt: string;
    text: string;
    sample: ProbeSample | null;
  }

  let running = $state(false);
  let start = $state<ProbeStart | null>(null);
  let live = $state<Live[]>([]);
  let error = $state<string | null>(null);
  let run = 0;

  const samples = $derived(live.map((l) => l.sample).filter((s): s is ProbeSample => s != null));
  const finished = $derived(start != null && !running && !error && samples.length > 0 && samples.length === live.length);
  const verdict = $derived(finished && start ? probeVerdict(start, samples) : null);
  const stats = $derived(finished ? probeStats(samples) : null);

  async function go(): Promise<void> {
    if (running) return;
    const id = ++run;
    running = true;
    error = null;
    start = null;
    live = [];
    if (before && !(await before())) {
      running = false;
      return;
    }
    void aiTestModel((e) => onEvent(id, e));
  }

  function onEvent(id: number, e: ProbeEvent): void {
    if (id !== run) return;
    switch (e.type) {
      case 'start':
        start = { model: e.model, numCtx: e.numCtx, capsKnown: e.capsKnown, tools: e.tools, thinking: e.thinking, vision: e.vision, contextLength: e.contextLength };
        break;
      case 'sample_start':
        live.push({ lang: e.lang, prompt: e.prompt, text: '', sample: null });
        break;
      case 'delta': {
        const l = live.filter((x) => x.lang === e.lang).at(-1);
        if (l) l.text += e.text;
        break;
      }
      case 'sample_done': {
        const l = live.filter((x) => x.lang === e.sample.lang).at(-1);
        if (l) l.sample = e.sample;
        break;
      }
      case 'done':
        running = false;
        break;
      case 'error':
        running = false;
        error = e.kind === 'cancelled' ? 'تست لغو شد.' : aiErrorText(e.kind, e.message);
        break;
    }
  }

  function stop(): void {
    void aiTestCancel();
  }

  onDestroy(() => {
    if (running) void aiTestCancel();
  });

  const secs = (ms: number) => `${faNum(ms / 1000, 1)} ثانیه`;
  const TAG_TEXT: Record<TagCheck, string> = { exact: '✓ دقیق', loose: '~ نامرتب', missing: '✗ نداره' };
  const TAG_CLASS: Record<TagCheck, string> = { exact: 'good', loose: 'warn', missing: 'bad' };
</script>

<div class="probe">
  <div class="row">
    {#if running}
      <button type="button" class="btn" onclick={stop}>توقف تست</button>
      <span class="muted">{start ? `در حال تست ${start.model}…` : 'آماده‌سازی…'}</span>
    {:else}
      <button type="button" class="btn primary" onclick={go}>{live.length ? 'تست دوباره' : 'اجرای تست شخصیت'}</button>
      {#if note}<span class="muted">{note}</span>{/if}
    {/if}
  </div>

  {#if start}
    <div class="chips caps">
      <span class="chip ltr">{start.model}</span>
      {#if start.capsKnown}
        <span class="chip" class:yes={start.tools} class:no={!start.tools}>{start.tools ? '✓' : '✗'} ابزار</span>
        <span class="chip" class:yes={start.thinking} class:no={!start.thinking}>{start.thinking ? '✓' : '✗'} فکر کردن</span>
        <span class="chip" class:yes={start.vision} class:no={!start.vision}>{start.vision ? '✓' : '✗'} تصویر</span>
      {:else}
        <span class="chip no">قابلیت‌ها نامعلوم</span>
      {/if}
      <span class="chip ltr">context {ctxLabel(start.numCtx)}</span>
    </div>
  {/if}

  {#each live as l, i (i)}
    <div class="sample">
      <div class="prompt"><span class="who">تو</span><bdi dir="auto">{l.prompt}</bdi></div>
      <div class="reply">
        <span class="who">Aura</span><bdi dir="auto">{stripTags(l.text).text}{#if !l.sample && running}<span class="caret" aria-hidden="true"></span>{/if}</bdi>
      </div>
      {#if l.sample}
        {@const s = l.sample}
        <div class="metrics">
          <span title="از فرستادن پیام تا اولین کلمه (بار اول شامل بارگذاری مدل هم هست)">اولین کلمه: <b>{s.firstTokenMs == null ? '—' : secs(s.firstTokenMs)}</b></span>
          <span class:warn={s.tokensPerSec != null && s.tokensPerSec < SLOW_TOKENS_PER_SEC}>سرعت: <b>{s.tokensPerSec == null ? '—' : `${faNum(s.tokensPerSec, 1)} توکن/ثانیه`}</b></span>
          <span class={TAG_CLASS[s.tag]}>تگ احساس: <b>{TAG_TEXT[s.tag]}</b></span>
          {#if s.end === 'soft_stop'}<span title="جواب از ۳ جمله بیشتر شد و Aura سر مرز جمله قطعش کرد">توقف نرم</span>{/if}
          {#if s.end === 'length'}<span class="warn">به سقف توکن خورد</span>{/if}
          {#if s.thought}<span>قبل از جواب فکر کرد</span>{/if}
        </div>
      {/if}
    </div>
  {/each}

  {#if stats}
    <div class="metrics summary">
      <span title="بدون تگ‌ها؛ Aura باید ۱ تا ۳ جمله کوتاه جواب بده">میانگین طول جواب: <b>{faNum(stats.avgChars)} حرف</b></span>
      <span class:warn={stats.softStops > stats.count / 2}>توقف نرم: <b>{faNum(stats.softStops)} از {faNum(stats.count)}</b></span>
      {#if stats.capped}<span class="warn">به سقف توکن خورد: <b>{faNum(stats.capped)}</b></span>{/if}
    </div>
  {/if}
  {#if verdict}
    <div class="verdict {verdict.level}">
      {#if verdict.level === 'good'}
        <b>این مدل برای Aura خوبه.</b>
      {:else}
        <b>{verdict.level === 'bad' ? 'این مدل برای Aura مناسب نیست:' : 'کار می‌کنه، ولی:'}</b>
        <ul>
          {#each verdict.issues as issue (issue)}<li>{issue}</li>{/each}
        </ul>
      {/if}
    </div>
  {/if}
  {#if error}
    <p class="error-text">{error}</p>
  {/if}
</div>

<style>
  .probe {
    display: grid;
    gap: 12px;
  }
  .muted {
    color: var(--muted);
    font-size: 13px;
  }
  .sample {
    display: grid;
    gap: 4px;
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg-2);
  }
  .prompt {
    color: var(--muted);
    font-size: 13px;
  }
  .reply {
    min-height: 1.7em;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .prompt,
  .reply {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .prompt bdi,
  .reply bdi {
    flex: 1;
  }
  .who {
    flex: none;
    width: 30px;
    color: var(--faint);
    font-size: 12px;
  }
  .caret {
    display: inline-block;
    width: 2px;
    height: 1em;
    margin-inline-start: 2px;
    vertical-align: -2px;
    background: var(--accent);
    animation: blink 1s steps(1) infinite;
  }
  @keyframes blink {
    50% {
      opacity: 0;
    }
  }
  .metrics {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 16px;
    margin-top: 4px;
    color: var(--muted);
    font-size: 12.5px;
  }
  .metrics b {
    color: var(--text);
    font-weight: 600;
  }
  .metrics .good b {
    color: var(--good);
  }
  .metrics .warn b,
  .metrics .warn {
    color: var(--warn);
  }
  .metrics .bad b {
    color: var(--bad);
  }
  .summary {
    margin-top: 0;
    padding: 0 4px;
  }
  .verdict {
    padding: 10px 14px;
    border: 1px solid;
    border-radius: 10px;
    font-size: 13.5px;
  }
  .verdict ul {
    margin: 4px 0 0;
    padding-inline-start: 20px;
  }
  .verdict.good {
    border-color: rgba(127, 224, 181, 0.4);
    background: rgba(127, 224, 181, 0.07);
  }
  .verdict.warn {
    border-color: rgba(255, 210, 122, 0.4);
    background: rgba(255, 210, 122, 0.06);
  }
  .verdict.bad {
    border-color: rgba(255, 154, 184, 0.45);
    background: rgba(255, 154, 184, 0.07);
  }
</style>
