<script lang="ts">
  // Mounts the sprite renderer and handles interaction: pixel click-through, drag-to-move, clicks.
  import { onMount } from 'svelte';
  import { isTauri, onCursor, setClickThrough, startDragging } from '../ipc';
  import { SpriteRenderer } from './SpriteRenderer';

  interface Props {
    scale?: number;
    /** Manage OS click-through from Rust cursor events (character window only). */
    clickThrough?: boolean;
    onready?: (renderer: SpriteRenderer) => void;
    onerror?: (error: unknown) => void;
    /** A click (not a drag) on Aura. Default: she waves. */
    onclick?: (region: 'head' | 'body') => void;
    /** Other UI over the window that must catch the mouse (chat bubble, input), in window px. */
    isInteractiveAt?: (x: number, y: number) => boolean;
  }

  let { scale = 1, clickThrough = false, onready, onerror, onclick, isInteractiveAt }: Props = $props();

  const DRAG_THRESHOLD_PX = 4;

  let host: HTMLDivElement;
  let renderer = $state<SpriteRenderer | null>(null);
  let overCharacter = $state(false);
  let ignoring = true; // Rust starts the window with click-through ON (fail-safe)
  let press: { x: number; y: number; dragged: boolean } | null = null;

  $effect(() => {
    renderer?.setScale(scale);
  });

  function updateHover(x: number, y: number): void {
    if (!renderer) return;
    overCharacter = renderer.isOpaqueAt(x, y);
    const hit = overCharacter || (x >= 0 && (isInteractiveAt?.(x, y) ?? false));
    if (clickThrough && ignoring === hit) {
      ignoring = !hit;
      void setClickThrough(ignoring);
    }
  }

  function onPointerDown(e: PointerEvent): void {
    if (e.button !== 0 || !renderer?.isOpaqueAt(e.offsetX, e.offsetY)) return;
    press = { x: e.clientX, y: e.clientY, dragged: false };
  }

  function onPointerMove(e: PointerEvent): void {
    updateHover(e.offsetX, e.offsetY);
    if (!press || press.dragged || !(e.buttons & 1)) return;
    if (Math.hypot(e.clientX - press.x, e.clientY - press.y) < DRAG_THRESHOLD_PX) return;
    press.dragged = true;
    // The OS takes over the move loop; pointerup may never arrive, so `press` is reset on the next pointerdown.
    if (isTauri) void startDragging();
  }

  function onPointerUp(e: PointerEvent): void {
    const p = press;
    press = null;
    if (!p || p.dragged || !renderer) return;
    const region = renderer.hitRegion(e.offsetX, e.offsetY);
    if (!region) return;
    if (onclick) onclick(region);
    else renderer.director.greet(performance.now()); // (tap_head comes with batch 2)
  }

  function onPointerLeave(): void {
    overCharacter = false;
  }

  onMount(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;

    SpriteRenderer.create(host, { manifestUrl: '/sprites/aura/manifest.json', scale })
      .then(async (r) => {
        if (disposed) return r.destroy();
        renderer = r;
        if (clickThrough) unlisten = await onCursor((c) => (c.inside ? updateHover(c.x, c.y) : updateHover(-1, -1)));
        onready?.(r);
      })
      .catch((e) => {
        console.error('[aura] renderer failed', e);
        onerror?.(e);
      });

    const onVisibilityChange = () => renderer?.setPaused(document.hidden);
    document.addEventListener('visibilitychange', onVisibilityChange);

    return () => {
      disposed = true;
      unlisten?.();
      document.removeEventListener('visibilitychange', onVisibilityChange);
      renderer?.destroy();
    };
  });
</script>

<div
  class="stage"
  class:hover={overCharacter}
  bind:this={host}
  role="img"
  aria-label="Aura"
  onpointerdown={onPointerDown}
  onpointermove={onPointerMove}
  onpointerup={onPointerUp}
  onpointerleave={onPointerLeave}
></div>

<style>
  .stage {
    position: absolute;
    inset: 0;
    overflow: hidden;
    touch-action: none;
    user-select: none;
  }
  .stage.hover {
    cursor: grab;
  }
  .stage.hover:active {
    cursor: grabbing;
  }
</style>
