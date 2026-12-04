<script lang="ts">
  import { onMount } from 'svelte';
  import CharacterView from './lib/character/CharacterView.svelte';
  import DebugPanel from './lib/debug/DebugPanel.svelte';
  import ChatLayer from './lib/chat/ChatLayer.svelte';
  import { ChatController } from './lib/chat/chat.svelte';
  import type { SpriteRenderer } from './lib/character/SpriteRenderer';
  import { frontendReady, getAppState, isTauri, onScale, onVisibility } from './lib/ipc';
  import { onMood, onOpenChat, onReminder } from './lib/ipc/chat';
  import { onMemoryChanged, onMemoryLearned } from './lib/ipc/memory';
  import { onAiStatus, onFirstHello } from './lib/ipc/settings';

  // Debug panel: always in a plain browser; in Tauri only when started with AURA_DEBUG=1 (or ?debug).
  const forceDebug = new URLSearchParams(location.search).has('debug');

  let scale = $state(1);
  let debug = $state(forceDebug || !isTauri);
  let loaded = $state(false);
  let renderer = $state<SpriteRenderer | null>(null);
  let chat = $state<ChatController | null>(null);
  let failed = $state<string | null>(null);

  onMount(() => {
    const unlisteners: Array<() => void> = [];
    void (async () => {
      const s = await getAppState();
      scale = s.scale;
      debug ||= s.debug;
      loaded = true;
      unlisteners.push(await onScale((v) => (scale = v)));
      unlisteners.push(await onVisibility((visible) => renderer?.setPaused(!visible)));
      unlisteners.push(await onOpenChat(() => chat?.openInput()));
      unlisteners.push(await onAiStatus((st) => chat?.applyStatus(st)));
      unlisteners.push(await onFirstHello(() => chat?.firstHello()));
      unlisteners.push(await onMood((m) => chat?.setMood(m)));
      unlisteners.push(await onMemoryLearned((e) => chat?.memoryLearned(e.facts)));
      unlisteners.push(await onMemoryChanged((e) => chat?.memoryChanged(e)));
      unlisteners.push(await onReminder((r) => chat?.reminderDue(r)));
    })();
    const onBlur = () => chat?.blurred();
    window.addEventListener('blur', onBlur);
    return () => {
      unlisteners.forEach((u) => u());
      window.removeEventListener('blur', onBlur);
      chat?.dispose();
    };
  });

  /** Chat UI elements catch the mouse; the rest of the window stays click-through. */
  function isInteractiveAt(x: number, y: number): boolean {
    return document.elementFromPoint(x, y)?.closest('[data-interactive]') != null;
  }

  function ready(r: SpriteRenderer): void {
    renderer = r;
    const now = () => performance.now();
    chat = new ChatController({
      setBase: (s) => r.director.setBase(s, now()),
      play: (a) => r.director.play(a, now()),
      greet: () => r.director.greet(now()),
      error: () => r.director.error(now()),
      setHalo: (h) => r.setHalo(h),
    });
    chat.start();
    // Not rAF-gated: a hidden WebView2 may not run requestAnimationFrame at all, so waiting for a frame here
    // would stall until Rust's 6s fallback. The window is fully transparent, so showing it one frame early
    // can't flash anything; the rest frame's textures are already loaded at this point.
    void frontendReady();
  }
</script>

<main class:checker={debug && !isTauri}>
  {#if loaded}
    <CharacterView {scale} clickThrough={isTauri} onready={ready} onerror={(e) => (failed = String(e))} onclick={() => chat?.toggleInput()} {isInteractiveAt} />
  {/if}
  {#if chat}
    <ChatLayer {chat} {scale} />
  {/if}
  {#if debug && renderer}
    <DebugPanel {renderer} bind:scale />
  {/if}
  {#if failed}
    <p class="error" dir="ltr">Aura failed to load: {failed}</p>
  {/if}
</main>

<style>
  main {
    position: fixed;
    inset: 0;
  }
  /* Browser preview only: a checkerboard proves the canvas is really transparent. */
  .checker {
    background: repeating-conic-gradient(#d9d6e8 0 25%, #f4f2fb 0 50%) 0 0 / 24px 24px;
  }
  .error {
    position: absolute;
    right: 12px;
    bottom: 12px;
    max-width: 360px;
    margin: 0;
    padding: 8px 12px;
    border-radius: 8px;
    background: #3a1630;
    color: #ffd6e6;
    font: 12px system-ui, sans-serif;
  }
</style>
