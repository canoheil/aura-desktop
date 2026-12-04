<script lang="ts">
  // Conversation history, stored by Rust (it continues after a restart; the newest 400 messages are shown).
  // Each message picks its own direction (dir=auto), so Persian and English mix correctly. Messages above
  // the divider are no longer sent to the model word for word ("شروع تازه", or folded into the memory
  // summary to fit the context) and are shown dimmed.
  import type { ChatController } from './chat.svelte';
  import { stripTags } from './tags';

  let { chat }: { chat: ChatController } = $props();
  let list = $state<HTMLOListElement | null>(null);
  let confirming = $state(false);
  let confirmTimer = 0;

  /** "14:05" today, "Nov 24 · 22:10" on earlier days. */
  function time(ts: number): string {
    const d = new Date(ts);
    const clock = d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    return d.toDateString() === new Date().toDateString() ? clock : `${d.toLocaleDateString([], { month: 'short', day: 'numeric' })} · ${clock}`;
  }
  const live = $derived(chat.phase !== 'idle' && chat.bubble?.text ? chat.bubble.text : null);
  /** Something is still in the model's context that a fresh start would drop. */
  const canFreshStart = $derived(chat.windowStart < chat.history.length);

  $effect(() => {
    void chat.history.length;
    void live;
    if (list) list.scrollTop = list.scrollHeight;
  });

  function clear(): void {
    if (!confirming) {
      confirming = true;
      clearTimeout(confirmTimer);
      confirmTimer = window.setTimeout(() => (confirming = false), 3000);
      return;
    }
    confirming = false;
    void chat.clearHistory();
  }

  function onKeydown(e: KeyboardEvent): void {
    if (e.key === 'Escape') {
      e.preventDefault();
      chat.escape();
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="history glass" data-interactive aria-label={chat.t.historyTitle} onkeydown={onKeydown}>
  <header dir="auto">
    <h2>{chat.t.historyTitle}</h2>
    <span class="status" class:offline={chat.online === false} title={chat.online === false ? chat.t.offline : chat.model}>
      <i aria-hidden="true"></i>{chat.online === false ? chat.t.offline : chat.model || 'Ollama'}
    </span>
    <button type="button" class="text-btn" title={chat.t.freshStartHint} disabled={!canFreshStart} onclick={() => void chat.freshStart()}>
      {chat.t.freshStart}
    </button>
    <button type="button" class="text-btn" class:danger={confirming} disabled={!chat.history.length && !confirming} onclick={clear}>
      {confirming ? chat.t.clearConfirm : chat.t.clear}
    </button>
    <button type="button" class="icon-btn" title={chat.t.close} aria-label={chat.t.close} onclick={() => chat.toggleHistory()}>
      <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M1 1l8 8M9 1l-8 8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
    </button>
  </header>
  <ol bind:this={list}>
    {#each chat.history as e, i (e.id)}
      {#if i === chat.windowStart && i > 0}
        <li class="divider" dir="auto"><span>{chat.t.windowDivider}</span></li>
      {/if}
      <li class={e.role} class:forgotten={i < chat.windowStart}>
        <p dir="auto">{stripTags(e.text).text}{#if e.partial}<span class="cut"> … ({chat.t.partial})</span>{/if}</p>
        <time>{e.role === 'user' ? chat.t.you : chat.t.aura} · {time(e.ts)}</time>
      </li>
    {:else}
      {#if !live}<li class="empty">{chat.t.historyEmpty}</li>{/if}
    {/each}
    {#if chat.windowStart > 0 && chat.windowStart >= chat.history.length && chat.history.length > 0}
      <li class="divider" dir="auto"><span>{chat.t.windowDivider}</span></li>
    {/if}
    {#if live}
      <li class="assistant live"><p dir="auto">{live}</p></li>
    {/if}
  </ol>
</section>

<style>
  .history {
    position: absolute;
    left: 14px;
    top: 14px;
    bottom: 82px;
    width: 340px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 8px 8px 14px;
    border-bottom: 1px solid rgba(185, 168, 240, 0.18);
  }
  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    white-space: nowrap;
  }
  .status {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11.5px;
    color: rgba(230, 227, 255, 0.55);
  }
  .status i {
    display: inline-block;
    width: 6px;
    height: 6px;
    margin-inline-end: 6px;
    border-radius: 50%;
    background: #8fe3b0;
    vertical-align: 1px;
  }
  .status.offline i {
    background: #8a8a99;
  }
  .text-btn {
    flex: none;
    padding: 2px 10px;
    border: 1px solid rgba(185, 168, 240, 0.35);
    border-radius: 9px;
    background: transparent;
    color: #b9a8f0;
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .text-btn:hover:not(:disabled) {
    background: rgba(185, 168, 240, 0.14);
  }
  .text-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .text-btn.danger {
    border-color: rgba(255, 170, 200, 0.6);
    color: #ffc6da;
  }
  ol {
    flex: 1;
    margin: 0;
    padding: 10px 12px 12px;
    list-style: none;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
    scrollbar-width: thin;
    scrollbar-color: rgba(185, 168, 240, 0.35) transparent;
    -webkit-user-select: text;
    user-select: text;
  }
  li {
    max-width: 86%;
    display: flex;
    flex-direction: column;
  }
  li p {
    margin: 0;
    padding: 6px 12px;
    border-radius: 14px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    unicode-bidi: plaintext;
  }
  li.user {
    align-self: flex-end;
    align-items: flex-end;
  }
  li.user p {
    background: rgba(110, 139, 245, 0.28);
    border-bottom-right-radius: 5px;
  }
  li.assistant {
    align-self: flex-start;
  }
  li.assistant p {
    background: rgba(185, 168, 240, 0.12);
    border-bottom-left-radius: 5px;
  }
  li.live p {
    opacity: 0.75;
  }
  li.forgotten {
    opacity: 0.45;
  }
  li.divider {
    align-self: stretch;
    max-width: none;
    flex-direction: row;
    align-items: center;
    gap: 8px;
    margin: 2px 0;
    color: rgba(185, 168, 240, 0.7);
    font-size: 11px;
  }
  li.divider::before,
  li.divider::after {
    content: '';
    flex: 1;
    border-top: 1px dashed rgba(185, 168, 240, 0.35);
  }
  time {
    padding: 1px 8px 0;
    font-size: 10.5px;
    color: rgba(230, 227, 255, 0.4);
  }
  .cut {
    color: rgba(230, 227, 255, 0.45);
    font-size: 12px;
  }
  .empty {
    align-self: center;
    margin-top: 30%;
    color: rgba(230, 227, 255, 0.45);
    font-size: 13px;
  }
</style>
