<script lang="ts">
  // The chat UI over the character window: bubble next to Aura's head, input box and history panel on the
  // left. Laid out at scale 1 in the window's base size and scaled with Aura (anchored bottom-right, like
  // the character). Only elements marked `data-interactive` catch the mouse; everything else stays
  // click-through (see CharacterView: isInteractiveAt).
  import { BASE_HEIGHT, BASE_WIDTH } from '../character/layout';
  import ChatBubble from './ChatBubble.svelte';
  import ChatInput from './ChatInput.svelte';
  import HistoryPanel from './HistoryPanel.svelte';
  import type { ChatController } from './chat.svelte';

  let { chat, scale = 1 }: { chat: ChatController; scale?: number } = $props();
</script>

<div class="layer" style:width="{BASE_WIDTH}px" style:height="{BASE_HEIGHT}px" style:transform="scale({scale})">
  {#if chat.historyOpen}
    <HistoryPanel {chat} />
  {:else}
    <ChatBubble {chat} />
  {/if}
  {#if chat.inputOpen}
    <ChatInput {chat} />
  {/if}
</div>

<style>
  .layer {
    position: absolute;
    right: 0;
    bottom: 0;
    transform-origin: bottom right;
    pointer-events: none;
    font-family: 'Vazirmatn Variable', 'Segoe UI', system-ui, sans-serif;
    font-size: 14px;
    line-height: 1.75;
    color: #e6e3ff;
    -webkit-font-smoothing: antialiased;
  }
  .layer :global([data-interactive]) {
    pointer-events: auto;
  }
  .layer :global(.glass) {
    background: rgba(30, 26, 51, 0.9);
    border: 1px solid rgba(185, 168, 240, 0.45);
    border-radius: 16px;
    box-shadow:
      0 0 0 1px rgba(30, 26, 51, 0.35),
      0 6px 24px rgba(10, 8, 24, 0.45),
      0 0 22px rgba(140, 140, 240, 0.22);
    backdrop-filter: blur(6px);
  }
  .layer :global(.icon-btn) {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    flex: none;
    padding: 0;
    border: 0;
    border-radius: 10px;
    background: transparent;
    color: #b9a8f0;
    cursor: pointer;
    transition:
      background 0.15s,
      color 0.15s;
  }
  .layer :global(.icon-btn:hover),
  .layer :global(.icon-btn.on) {
    background: rgba(185, 168, 240, 0.16);
    color: #e6e3ff;
  }
  .layer :global(.icon-btn:disabled) {
    opacity: 0.35;
    cursor: default;
    background: transparent;
  }
  .layer :global(.icon-btn:focus-visible) {
    outline: 2px solid #6e8bf5;
    outline-offset: 1px;
  }
</style>
