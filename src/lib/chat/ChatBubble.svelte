<script lang="ts">
  // Speech bubble beside Aura's head: the reply as it is typed, a caret while typing, an optional muted note.
  // After a memory pass learned something, a faint "یادم موند ✓" under it (on its own if no bubble is open);
  // clicking it opens the memory tab. A tool that asks first shows its question here with بله / همیشه / نه.
  import { fade } from 'svelte/transition';
  import type { ChatController } from './chat.svelte';

  let { chat }: { chat: ChatController } = $props();
  let el = $state<HTMLDivElement | null>(null);
  let scroller = $state<HTMLDivElement | null>(null);

  $effect(() => {
    chat.isBubbleHovered = () => el?.matches(':hover') ?? false;
  });

  // Keep the newest line in view while typing.
  $effect(() => {
    void chat.bubble?.text;
    void chat.confirm;
    if (scroller) scroller.scrollTop = scroller.scrollHeight;
  });
</script>

{#if chat.bubble}
  {@const b = chat.bubble}
  <div class="bubble glass" class:error={b.error} bind:this={el} data-interactive role="status" aria-live="polite" transition:fade={{ duration: 180 }}>
    <div class="scroll" bind:this={scroller}>
      {#if b.text}
        <p class="text" dir="auto">{b.text}{#if b.typing}<span class="caret" aria-hidden="true"></span>{/if}</p>
      {/if}
      {#if b.note}
        <p class="note" dir="auto">{b.note}{#if b.typing && !b.text}<span class="dots" aria-hidden="true"></span>{/if}</p>
      {/if}
      {#if b.settings && !b.typing}
        <button class="action" type="button" onclick={() => chat.openSettings()}>{chat.t.openSettings}</button>
      {/if}
      {#if chat.confirm}
        {@const c = chat.confirm}
        <div class="confirm" class:below={!!b.text} role="group" aria-label={c.question}>
          <p class="question" dir="auto">{c.question}</p>
          <div class="choices">
            <button class="action primary" type="button" onclick={() => chat.answerConfirm('yes')}>{chat.t.confirm.yes}</button>
            <button class="action" type="button" title={chat.t.confirm.alwaysHint} onclick={() => chat.answerConfirm('always')}>{chat.t.confirm.always}</button>
            <button class="action" type="button" onclick={() => chat.answerConfirm('no')}>{chat.t.confirm.no}</button>
          </div>
        </div>
      {/if}
    </div>
    {#if chat.memoryHint && !b.typing}
      <button class="memory-hint" type="button" dir="auto" title={chat.t.memoryHintTitle} onclick={() => chat.openMemory()} transition:fade={{ duration: 220 }}>
        {chat.t.memoryHint}
      </button>
    {/if}
    {#if !b.typing}
      <button class="close icon-btn" type="button" title={chat.t.close} aria-label={chat.t.close} onclick={() => chat.dismissBubble()}>
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M1 1l8 8M9 1l-8 8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
      </button>
    {/if}
  </div>
{:else if chat.memoryHint}
  <button class="memory-hint alone glass" type="button" dir="auto" title={chat.t.memoryHintTitle} data-interactive onclick={() => chat.openMemory()} transition:fade={{ duration: 220 }}>
    {chat.t.memoryHint}
  </button>
{/if}

<style>
  .bubble {
    position: absolute;
    /* Beside the head: Aura's face is ~150 px from the right edge, ~95 px from the top (layout.ts). */
    right: 262px;
    top: 52px;
    min-width: 64px;
    max-width: 330px;
    padding: 10px 16px;
    border-radius: 18px 18px 6px 18px;
  }
  /* Tail pointing at Aura. */
  .bubble::after {
    content: '';
    position: absolute;
    right: -7px;
    top: 30px;
    width: 12px;
    height: 12px;
    background: rgba(30, 26, 51, 0.9);
    border-right: 1px solid rgba(185, 168, 240, 0.45);
    border-top: 1px solid rgba(185, 168, 240, 0.45);
    transform: rotate(45deg);
    border-radius: 0 3px 0 0;
  }
  .bubble.error {
    border-color: rgba(255, 170, 200, 0.5);
  }
  .scroll {
    max-height: 236px;
    overflow-y: auto;
    scrollbar-width: thin;
    scrollbar-color: rgba(185, 168, 240, 0.35) transparent;
  }
  .action {
    margin-top: 6px;
    padding: 2px 12px;
    border: 1px solid rgba(185, 168, 240, 0.45);
    border-radius: 99px;
    background: rgba(110, 139, 245, 0.18);
    color: inherit;
    font: inherit;
    font-size: 12.5px;
    cursor: pointer;
  }
  .action:hover {
    background: rgba(110, 139, 245, 0.3);
  }
  .confirm.below {
    margin-top: 8px;
    padding-top: 8px;
    border-top: 1px solid rgba(185, 168, 240, 0.22);
  }
  .question {
    font-size: 14px;
  }
  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .choices .action {
    margin-top: 8px;
  }
  .action.primary {
    background: rgba(110, 139, 245, 0.34);
  }
  .action.primary:hover {
    background: rgba(110, 139, 245, 0.48);
  }
  p {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    unicode-bidi: plaintext;
  }
  .text {
    font-size: 14.5px;
  }
  .note {
    color: rgba(230, 227, 255, 0.6);
    font-size: 12.5px;
  }
  .text + .note {
    margin-top: 4px;
  }
  .memory-hint {
    display: block;
    margin: 4px 0 -4px auto;
    padding: 0 2px;
    border: 0;
    background: transparent;
    color: rgba(185, 168, 240, 0.62);
    font: inherit;
    font-size: 11.5px;
    cursor: pointer;
    transition: color 0.15s;
  }
  .memory-hint:hover,
  .memory-hint:focus-visible {
    color: #e6e3ff;
    text-decoration: underline dotted;
  }
  .memory-hint.alone {
    position: absolute;
    right: 262px;
    top: 72px;
    margin: 0;
    padding: 2px 12px;
    border-radius: 99px;
  }
  .close {
    position: absolute;
    top: -9px;
    left: -9px;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: rgba(30, 26, 51, 0.95) !important;
    border: 1px solid rgba(185, 168, 240, 0.45);
    opacity: 0;
    transition: opacity 0.15s;
  }
  .bubble:hover .close,
  .close:focus-visible {
    opacity: 1;
  }
  .caret {
    display: inline-block;
    width: 2px;
    height: 1.05em;
    margin-inline-start: 2px;
    vertical-align: -0.15em;
    background: #b9a8f0;
    animation: blink 0.9s steps(1) infinite;
  }
  .dots::after {
    content: '';
    animation: dots 1.2s steps(4) infinite;
  }
  @keyframes blink {
    50% {
      opacity: 0;
    }
  }
  @keyframes dots {
    0% {
      content: '';
    }
    25% {
      content: '.';
    }
    50% {
      content: '..';
    }
    75% {
      content: '...';
    }
  }
</style>
