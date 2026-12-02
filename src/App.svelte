<script lang="ts">
  import { onMount } from 'svelte';
  import CharacterView from './lib/character/CharacterView.svelte';
  import DebugPanel from './lib/debug/DebugPanel.svelte';
  import type { SpriteRenderer } from './lib/character/SpriteRenderer';
  import { frontendReady, getAppState, isTauri, onScale, onVisibility } from './lib/ipc';

  // Debug panel: always in a plain browser; in Tauri only when started with AURA_DEBUG=1 (or ?debug).
  const forceDebug = new URLSearchParams(location.search).has('debug');

  let scale = $state(1);
  let debug = $state(forceDebug || !isTauri);
  let loaded = $state(false);
  let renderer = $state<SpriteRenderer | null>(null);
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
    })();
    return () => unlisteners.forEach((u) => u());
  });

  function ready(r: SpriteRenderer): void {
    renderer = r;
    // Not rAF-gated: a hidden WebView2 may not run requestAnimationFrame at all, so waiting for a frame here
    // would stall until Rust's 6s fallback. The window is fully transparent, so showing it one frame early
    // can't flash anything; the rest frame's textures are already loaded at this point.
    void frontendReady();
  }
</script>

<main class:checker={debug && !isTauri}>
  {#if loaded}
    <CharacterView {scale} clickThrough={isTauri} onready={ready} onerror={(e) => (failed = String(e))} />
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
