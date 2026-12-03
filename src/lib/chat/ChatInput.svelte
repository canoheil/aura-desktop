<script lang="ts">
  // The chat box. Enter sends, Shift+Enter is a new line, Esc closes. While Aura answers, the send button
  // becomes a stop button. A message longer than the model's context can take is flagged and not sent
  // (the limit comes from Rust's budget, see budget.ts).
  import { MAX_INPUT, type ChatController } from './chat.svelte';

  let { chat }: { chat: ChatController } = $props();
  let box = $state<HTMLTextAreaElement | null>(null);
  const MAX_HEIGHT = 112;

  $effect(() => {
    void chat.focusRequest;
    // After the open transition put it in the DOM; also re-focus on every request (shortcut pressed again).
    queueMicrotask(() => box?.focus());
  });

  // Shrink back after sending (the draft is cleared from the controller).
  $effect(() => {
    void chat.draft;
    autosize();
  });

  function autosize(): void {
    if (!box) return;
    box.style.height = 'auto';
    box.style.height = `${Math.min(box.scrollHeight, MAX_HEIGHT)}px`;
  }

  function onKeydown(e: KeyboardEvent): void {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      chat.send();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      chat.escape();
    }
  }
</script>

<div class="dock">
  {#if chat.inputTooLong}
    <p class="too-long glass" data-interactive role="alert" dir="auto">{chat.t.inputTooLong}</p>
  {/if}
  <form
    class="input glass"
    class:over={chat.inputTooLong}
    data-interactive
    onsubmit={(e) => {
      e.preventDefault();
      chat.send();
    }}
  >
    <button type="button" class="icon-btn" class:on={chat.historyOpen} title={chat.t.history} aria-label={chat.t.history} aria-pressed={chat.historyOpen} onclick={() => chat.toggleHistory()}>
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M3 12a9 9 0 1 0 3-6.7L3 8" /><path d="M3 3v5h5" /><path d="M12 7v5l3 2" />
      </svg>
    </button>
    <textarea
      bind:this={box}
      bind:value={chat.draft}
      dir={chat.draft ? 'auto' : chat.lang === 'fa' ? 'rtl' : 'ltr'}
      rows="1"
      maxlength={MAX_INPUT}
      placeholder={chat.t.placeholder}
      aria-label={chat.t.placeholder}
      spellcheck="false"
      oninput={() => {
        autosize();
        chat.onDraftInput();
      }}
      onkeydown={onKeydown}
    ></textarea>
    {#if chat.phase === 'idle'}
      <button type="submit" class="icon-btn send" title={chat.t.send} aria-label={chat.t.send} disabled={!chat.draft.trim() || chat.inputTooLong}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M3.4 20.4 21 12 3.4 3.6l.1 6.5L15 12l-11.5 1.9z" /></svg>
      </button>
    {:else}
      <button type="button" class="icon-btn" title={chat.t.stop} aria-label={chat.t.stop} onclick={() => chat.cancel()}>
        <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true"><rect x="1" y="1" width="12" height="12" rx="2.5" fill="currentColor" /></svg>
      </button>
    {/if}
  </form>
</div>

<style>
  .dock {
    position: absolute;
    left: 14px;
    bottom: 22px;
    width: 340px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .input {
    display: flex;
    align-items: flex-end;
    gap: 4px;
    padding: 6px;
    border-radius: 18px;
    direction: ltr; /* fixed button order; the text itself is dir=auto */
  }
  textarea {
    box-sizing: border-box; /* autosize sets height = scrollHeight, which includes the padding */
    flex: 1;
    min-width: 0;
    min-height: 30px;
    max-height: 112px;
    margin: 0;
    padding: 4px 6px;
    border: 0;
    outline: none;
    resize: none;
    background: transparent;
    color: inherit;
    font: inherit;
    line-height: 22px;
    unicode-bidi: plaintext;
    scrollbar-width: thin;
    scrollbar-color: rgba(185, 168, 240, 0.35) transparent;
    -webkit-user-select: text;
    user-select: text;
  }
  .input.over {
    box-shadow: 0 0 0 1px rgba(255, 170, 200, 0.55);
  }
  .too-long {
    margin: 0;
    padding: 6px 12px;
    border-radius: 12px;
    color: #ffc6da;
    font-size: 12.5px;
    unicode-bidi: plaintext;
  }
  textarea::placeholder {
    color: rgba(230, 227, 255, 0.42);
  }
  .send:not(:disabled) {
    color: #e6e3ff;
    background: #6e8bf5;
  }
  .send:not(:disabled):hover {
    background: #8c8cf0;
  }
</style>
