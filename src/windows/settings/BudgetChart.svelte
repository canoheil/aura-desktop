<script lang="ts">
  // Where the model's context (num_ctx) goes: Aura's instructions, the conversation, the reply share and the
  // safety margin (docs/ARCHITECTURE.md, "بودجه Context"). Numbers come from Rust (`chat_budget`) for the
  // num_ctx / persona being edited, corrected by what Ollama really counted for this model.
  import { onMount } from 'svelte';
  import { chatBudget, type Budget } from '../../lib/ipc/chat';
  import type { PersonaSettings } from '../../lib/ipc/settings';
  import { faNum } from '../../lib/settings/format';
  import { budgetSegments } from '../../lib/settings/budget';

  let { numCtx = undefined, persona = undefined, compact = false }: { numCtx?: number; persona?: PersonaSettings; compact?: boolean } = $props();

  const REFRESH_MS = 8000;
  let budget = $state<Budget | null>(null);
  let failed = $state(false);
  let run = 0;

  async function load(): Promise<void> {
    const id = ++run;
    try {
      const b = await chatBudget({ numCtx, persona: persona ? { userName: persona.userName, notes: persona.notes } : undefined });
      if (id !== run) return;
      budget = b;
      failed = false;
    } catch (e) {
      if (id !== run) return;
      console.warn('[aura] chat_budget failed', e);
      failed = true;
    }
  }

  // Re-read when the edited values change (reads numCtx / persona fields inside load).
  $effect(() => {
    void numCtx;
    void persona?.userName;
    void persona?.notes;
    const t = setTimeout(() => void load(), 150);
    return () => clearTimeout(t);
  });

  onMount(() => {
    const t = setInterval(() => void load(), REFRESH_MS); // the conversation grows while the window is open
    return () => clearInterval(t);
  });

  const segments = $derived(budget ? budgetSegments(budget) : []);
  /** Rough Persian characters that still fit in one message. */
  const inputChars = $derived(budget ? Math.max(0, Math.floor(((budget.inputMax - budget.turnOverhead) / budget.ratio) * 1.7)) : 0);
</script>

{#if budget}
  <div class="budget" class:compact>
    <div class="stack" role="img" aria-label="تقسیم context">
      {#each segments as s (s.id)}
        {#if s.share > 0}
          <span class="seg {s.id}" style:flex-grow={s.share} title="{s.label}: {faNum(s.tokens)} توکن"></span>
        {/if}
      {/each}
    </div>
    <ul class="legend">
      {#each segments as s (s.id)}
        <li><i class="seg {s.id}" aria-hidden="true"></i>{s.label} <b>{faNum(s.tokens)}</b></li>
      {/each}
    </ul>
    {#if !compact}
      <p class="hint">
        از <b class="ltr">{faNum(budget.numCtx)}</b> توکن. بلندترین پیامی که می‌شه فرستاد: حدود <b>{faNum(inputChars)}</b> حرف فارسی.
        {#if budget.compact}پرامپت فشرده (num_ctx زیر 8K).{/if}
      </p>
      <p class="hint faint">
        {#if budget.ratio === 1}
          تخمینیه؛ بعد از اولین جواب با شمارش واقعی Ollama تنظیم می‌شه.
        {:else}
          تنظیم‌شده با شمارش واقعی Ollama (ضریب <span class="ltr">×{budget.ratio.toFixed(2)}</span>).
        {/if}
        {#if budget.lastPrompt != null}
          آخرین پیام: <span class="ltr">{faNum(budget.lastPrompt)}</span> توکن{#if budget.lastCached != null}، <span class="ltr">{faNum(budget.lastCached)}</span> تاش از کش{/if}.
        {/if}
      </p>
    {/if}
  </div>
{:else if failed}
  <p class="hint">نمودار بودجه در دسترس نیست.</p>
{/if}

<style>
  .budget {
    display: grid;
    gap: 8px;
  }
  .stack {
    display: flex;
    height: 14px;
    overflow: hidden;
    border-radius: 7px;
    background: var(--bg-2);
    direction: ltr; /* same order as the prompt: instructions first */
  }
  .stack .seg {
    min-width: 2px;
  }
  .stack .seg + .seg {
    border-left: 1px solid var(--card);
  }
  .seg.persona {
    background: #b9a8f0;
  }
  .seg.memory {
    background: #e0b8ff;
  }
  .seg.history {
    background: #6e8bf5;
  }
  .seg.free {
    background: rgba(140, 140, 240, 0.18);
  }
  .seg.reply {
    background: #7fe0b5;
  }
  .seg.safety {
    background: #7d78a8;
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 14px;
    margin: 0;
    padding: 0;
    list-style: none;
    color: var(--muted);
    font-size: 12.5px;
  }
  .legend b {
    color: var(--text);
    font-weight: 600;
  }
  .legend i {
    display: inline-block;
    width: 9px;
    height: 9px;
    margin-inline-end: 6px;
    border-radius: 3px;
    vertical-align: -1px;
  }
  .faint {
    color: var(--faint);
  }
</style>
