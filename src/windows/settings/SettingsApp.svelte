<script lang="ts">
  // Settings window root: the first-run setup until it's finished or skipped, then the tabbed settings.
  // "سرویس AI", "شخصیت" and "درباره" exist so far; the other tabs are listed for the road ahead (docs/PLAN.md).
  // Each tab keeps its own draft; the save bar belongs to the tab on screen.
  import { onMount } from 'svelte';
  import { frontendReady } from '../../lib/ipc';
  import { closeThisWindow, onSettingsChanged, onSettingsTab, settingsGet, settingsPendingTab, type Settings, type SettingsTab } from '../../lib/ipc/settings';
  import { AiForm, PersonaForm } from '../../lib/settings/form.svelte';
  import AiTab from './AiTab.svelte';
  import MemoryTab from './MemoryTab.svelte';
  import PersonaTab from './PersonaTab.svelte';
  import Setup from './Setup.svelte';

  type Tab = 'ai' | 'persona' | 'behavior' | 'look' | 'tools' | 'memory' | 'about';
  const TABS: { id: Tab; label: string; icon: string; ready: boolean }[] = [
    { id: 'ai', label: 'سرویس AI', icon: '✦', ready: true },
    { id: 'persona', label: 'شخصیت', icon: '♡', ready: true },
    { id: 'behavior', label: 'رفتار', icon: '◔', ready: false },
    { id: 'look', label: 'ظاهر', icon: '◐', ready: false },
    { id: 'tools', label: 'ابزارها', icon: '⚒', ready: false },
    { id: 'memory', label: 'حافظه', icon: '❖', ready: true },
    { id: 'about', label: 'درباره', icon: 'ℹ', ready: true },
  ];

  let form = $state<AiForm | null>(null);
  let personaForm = $state<PersonaForm | null>(null);
  let mode = $state<'setup' | 'settings'>('settings');
  let tab = $state<Tab>('ai');
  let loadError = $state<string | null>(null);
  let toast = $state<string | null>(null);
  let toastTimer = 0;

  /** The form whose changes the save bar shows. */
  const active = $derived(tab === 'persona' ? personaForm : tab === 'ai' ? form : null);

  function showToast(text: string): void {
    toast = text;
    clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => (toast = null), 2600);
  }

  /** Opened for a tab (e.g. the "یادم موند ✓" hint → memory). Ignored during the first-run setup. */
  function goTo(t: SettingsTab | null): void {
    if (t && mode === 'settings') tab = t;
  }

  onMount(() => {
    const unlisteners: (() => void)[] = [];
    void (async () => {
      try {
        const s: Settings = await settingsGet();
        form = new AiForm(s.ai);
        personaForm = new PersonaForm(s.persona);
        mode = s.firstRunDone ? 'settings' : 'setup';
        unlisteners.push(
          await onSettingsChanged((next) => {
            form?.external(next.ai);
            personaForm?.external(next.persona);
          }),
        );
        goTo(await settingsPendingTab());
        unlisteners.push(await onSettingsTab(goTo));
      } catch (e) {
        loadError = String(e);
      }
      // Next frame: the first paint is ready, so showing the (hidden) window can't flash white.
      requestAnimationFrame(() => void frontendReady());
    })();
    return () => unlisteners.forEach((u) => u());
  });

  async function setupFinished(how: 'done' | 'skipped'): Promise<void> {
    if (how === 'done') {
      showToast('Aura اومد! 👋');
      setTimeout(() => void closeThisWindow(), 1200);
    }
    mode = 'settings';
  }

  async function save(): Promise<void> {
    if (active && (await active.save())) showToast('ذخیره شد');
  }

  function onKey(e: KeyboardEvent): void {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's' && active?.dirty) {
      e.preventDefault();
      void save();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if loadError}
  <p class="fatal">تنظیمات خونده نشد: <span class="ltr">{loadError}</span></p>
{:else if form && mode === 'setup'}
  <Setup {form} onfinish={setupFinished} />
{:else if form}
  <div class="shell">
    <nav class="sidebar" aria-label="بخش‌ها">
      <div class="brand">Aura <span>تنظیمات</span></div>
      {#each TABS as t (t.id)}
        <button
          type="button"
          class="tab"
          class:active={tab === t.id}
          disabled={!t.ready}
          title={t.ready ? undefined : 'به‌زودی'}
          aria-current={tab === t.id ? 'page' : undefined}
          onclick={() => (tab = t.id)}
        >
          <span class="icon" aria-hidden="true">{t.icon}</span>
          {t.label}
          {#if !t.ready}<span class="soon">به‌زودی</span>{/if}
        </button>
      {/each}
    </nav>

    <div class="content">
      <div class="scroll">
        {#if tab === 'ai'}
          <AiTab {form} />
        {:else if tab === 'persona' && personaForm}
          <PersonaTab form={personaForm} />
        {:else if tab === 'memory'}
          <MemoryTab notify={showToast} />
        {:else if tab === 'about'}
          <section class="card about">
            <h2>Aura Desktop</h2>
            <p>همدم انیمه‌ای که روی دسکتاپ ویندوزت زندگی می‌کنه. همه‌چیز لوکال اجرا می‌شه: مدل روی Ollama خودت، تنظیمات و گفتگو روی همین سیستم.</p>
            <p class="hint">نسخه <span class="ltr">0.1.0</span> · فاز ۴ (حافظه)</p>
            <p class="hint">میانبر چت: <span class="ltr kbd">Ctrl+Alt+A</span> · یا روی Aura کلیک کن.</p>
          </section>
        {/if}
      </div>

      {#if active && (active.dirty || active.error)}
        <div class="savebar" role="region" aria-label="ذخیره تغییرات">
          {#if active.error}
            <span class="error-text grow">ذخیره نشد: {active.error}</span>
          {:else}
            <span class="grow">تغییرات ذخیره نشده</span>
          {/if}
          <button type="button" class="btn ghost" onclick={() => active?.revert()} disabled={active.saving}>برگردون</button>
          <button type="button" class="btn primary" onclick={save} disabled={active.saving || !active.dirty}>{active.saving ? 'ذخیره…' : 'ذخیره'}</button>
        </div>
      {/if}
    </div>
  </div>
{/if}

{#if toast}
  <div class="toast" role="status">{toast}</div>
{/if}

<style>
  .shell {
    display: flex;
    height: 100%;
  }
  .sidebar {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 2px;
    width: 190px;
    padding: 18px 10px;
    border-inline-end: 1px solid var(--line);
    background: var(--bg-2);
  }
  .brand {
    margin: 0 10px 14px;
    font-size: 18px;
    font-weight: 750;
    letter-spacing: 0.3px;
  }
  .brand span {
    color: var(--muted);
    font-size: 13px;
    font-weight: 400;
  }
  .tab {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    border: 0;
    border-radius: 9px;
    background: transparent;
    cursor: pointer;
    text-align: start;
  }
  .tab:hover:not(:disabled) {
    background: rgba(185, 168, 240, 0.08);
  }
  .tab.active {
    background: rgba(140, 140, 240, 0.18);
    color: #fff;
  }
  .tab:disabled {
    color: var(--faint);
    cursor: default;
  }
  .icon {
    width: 18px;
    color: var(--accent);
    text-align: center;
  }
  .tab:disabled .icon {
    color: inherit;
  }
  .soon {
    margin-inline-start: auto;
    font-size: 10.5px;
  }
  .content {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .scroll {
    flex: 1;
    padding: 22px 26px 28px;
    overflow-y: auto;
  }
  .savebar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 26px;
    border-top: 1px solid var(--line);
    background: var(--bg-2);
  }
  .about p {
    margin: 0 0 8px;
  }
  .kbd {
    padding: 0 6px;
    border: 1px solid var(--line-strong);
    border-radius: 5px;
    font-size: 12px;
  }
  .toast {
    position: fixed;
    bottom: 64px;
    left: 50%;
    padding: 8px 18px;
    border: 1px solid var(--line-strong);
    border-radius: 99px;
    background: var(--card-2);
    box-shadow: 0 6px 24px rgba(0, 0, 0, 0.35);
    transform: translateX(-50%);
  }
  .fatal {
    margin: 24px;
    color: var(--bad);
  }
</style>
