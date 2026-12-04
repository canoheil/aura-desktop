<script lang="ts">
  // Developer panel: drive every action/halo state by hand and watch the Director. Not shipped in the character window.
  import { onDestroy } from 'svelte';
  import type { SpriteRenderer } from '../character/SpriteRenderer';
  import type { BaseState, DirectorSnapshot } from '../character/Director';
  import { HALO_STYLES, type HaloState } from '../character/halo';

  interface Props {
    renderer: SpriteRenderer;
    scale: number;
  }
  let { renderer, scale = $bindable() }: Props = $props();

  const bases: BaseState[] = ['idle', 'listening', 'thinking', 'talk'];
  const halos = Object.keys(HALO_STYLES) as HaloState[];
  let snap = $state<DirectorSnapshot | null>(null);
  let fps = $state(0);
  let halo = $state<HaloState>('calm'); // Halo's initial state
  let loop = $state('');
  // Folds to its title so it doesn't cover the chat UI (remembered across reloads).
  let collapsed = $state(localStorage.getItem('aura.debug.collapsed') === '1');
  $effect(() => localStorage.setItem('aura.debug.collapsed', collapsed ? '1' : '0'));
  let loaded = $state<string[]>([]); // renderer.isLoaded() is not reactive; refreshed by the timer

  const timer = setInterval(() => {
    snap = renderer.director.snapshot(performance.now());
    fps = Math.round(renderer.fps);
    if (loaded.length < renderer.actions.length) loaded = renderer.actions.filter((a) => renderer.isLoaded(a));
  }, 200);
  onDestroy(() => clearInterval(timer));

  const now = () => performance.now();
</script>

<aside class="panel" class:collapsed dir="ltr" data-interactive>
  <h2><button type="button" class="fold" aria-expanded={!collapsed} onclick={() => (collapsed = !collapsed)}>{collapsed ? '▸' : '▾'} Aura · debug</button></h2>
  {#if !collapsed}

  <section>
    <h3>Base state</h3>
    {#each bases as b (b)}
      <button class:on={snap?.base === b && !snap?.debugAction} onclick={() => renderer.director.setBase(b, now())}>{b}</button>
    {/each}
  </section>

  <section>
    <h3>One-shots</h3>
    <button onclick={() => renderer.director.greet(now())}>greet</button>
    <button onclick={() => renderer.director.play('happy', now())}>happy</button>
    <button onclick={() => renderer.director.play('sad', now())}>sad</button>
    <button onclick={() => renderer.director.error(now())}>error</button>
  </section>

  <section>
    <h3>Loop action</h3>
    <select bind:value={loop} onchange={() => renderer.director.debugLoop(loop || null, now())}>
      <option value="">— normal —</option>
      {#each renderer.actions as a (a)}
        <option value={a}>{a}{loaded.includes(a) ? '' : ' (loading)'}</option>
      {/each}
    </select>
  </section>

  <section>
    <h3>Halo</h3>
    {#each halos as h (h)}
      <button class:on={halo === h} onclick={() => renderer.setHalo((halo = h))}>{h}</button>
    {/each}
  </section>

  <section>
    <h3>Scale {scale.toFixed(2)}×</h3>
    <input type="range" min="0.5" max="2" step="0.05" bind:value={scale} />
  </section>

  {#if snap}
    <pre>{fps} fps
{snap.kind} · {snap.action} [{snap.frame}]
base: {snap.base}{snap.debugAction ? ` (loop ${snap.debugAction})` : ''}
pending: {snap.pending ?? '—'}
next accent: {snap.nextAccentInMs === null ? '—' : `${(snap.nextAccentInMs / 1000).toFixed(1)}s`}</pre>
  {/if}
  {/if}
</aside>

<style>
  .panel {
    position: fixed;
    top: 12px;
    left: 12px;
    width: 260px;
    padding: 12px 14px;
    border-radius: 12px;
    background: rgb(20 18 36 / 0.88);
    color: #e8e4ff;
    font: 12px/1.4 system-ui, sans-serif;
    box-shadow: 0 8px 30px rgb(0 0 0 / 0.35);
    z-index: 10;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 14px;
  }
  .collapsed {
    width: auto;
    padding: 6px 10px;
  }
  .collapsed h2 {
    margin: 0;
  }
  h2 .fold {
    margin: 0;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    font-weight: 700;
    cursor: pointer;
  }
  h3 {
    margin: 10px 0 4px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: #a59fd0;
  }
  button {
    margin: 0 4px 4px 0;
    padding: 3px 8px;
    border: 1px solid #4b4580;
    border-radius: 6px;
    background: #2a2550;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  button.on {
    background: #6b5cff;
    border-color: #8b80ff;
  }
  select,
  input[type='range'] {
    width: 100%;
  }
  pre {
    margin: 10px 0 0;
    padding: 8px;
    border-radius: 6px;
    background: rgb(0 0 0 / 0.3);
    font: 11px/1.5 ui-monospace, monospace;
    white-space: pre-wrap;
  }
</style>
