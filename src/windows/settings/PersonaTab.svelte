<script lang="ts">
  // "شخصیت" tab: what Aura calls the user, and the user's own notes, appended to the end of her instructions
  // (docs/CHARACTER.md, block `custom`). Her base personality is fixed: the emotion tags and the short
  // replies depend on it. Edits stay in the draft until "ذخیره".
  import { MAX_NOTES, MAX_USER_NAME } from '../../lib/ipc/settings';
  import { faNum } from '../../lib/settings/format';
  import type { PersonaForm } from '../../lib/settings/form.svelte';
  import BudgetChart from './BudgetChart.svelte';

  let { form }: { form: PersonaForm } = $props();

  const EXAMPLES = ['منو «رئیس» صدا کن.', 'من برنامه‌نویسم و شب‌ها دیر می‌خوابم.', 'وقتی خسته‌م، کمتر سربه‌سرم بذار.', 'Always answer in English.'];

  const used = $derived([...form.draft.notes].length);
  const nearLimit = $derived(used > MAX_NOTES * 0.9);

  function addExample(text: string): void {
    const notes = form.draft.notes.trimEnd();
    const next = notes ? `${notes}\n${text}` : text;
    if ([...next].length <= MAX_NOTES) form.draft.notes = next;
  }
</script>

<section class="card">
  <h2>تو</h2>
  <label class="field">
    <span class="label">Aura تو رو چی صدا کنه؟</span>
    <input class="input" bind:value={form.draft.userName} maxlength={MAX_USER_NAME} dir="auto" placeholder="خالی بذاری، اسمی صدات نمی‌کنه" />
  </label>
</section>

<section class="card">
  <h2>یادداشت‌های تو برای Aura</h2>
  <p class="hint intro">
    شخصیت اصلی Aura ثابته. اینجا هر چیزی که دوست داری درباره خودت بدونه یا توی لحنش رعایت کنه رو بنویس؛ به آخر دستورهاش اضافه می‌شه و از پیام بعدی اثر داره. فارسی یا انگلیسی، فرقی نمی‌کنه.
  </p>
  <div class="field">
    <textarea class="input notes" bind:value={form.draft.notes} maxlength={MAX_NOTES} rows="6" dir="auto" spellcheck="false" placeholder="مثلاً: منو «رئیس» صدا کن. من برنامه‌نویسم و شب‌ها دیر می‌خوابم."></textarea>
    <div class="row meta">
      <div class="examples grow">
        {#each EXAMPLES as ex (ex)}
          <button type="button" class="btn ghost small" dir="auto" onclick={() => addExample(ex)} disabled={used + ex.length + 1 > MAX_NOTES}>+ {ex}</button>
        {/each}
      </div>
      <span class="count" class:warn={nearLimit}>{faNum(used)} / {faNum(MAX_NOTES)}</span>
    </div>
  </div>
  <div class="field">
    <span class="label">جایی که از context می‌گیره</span>
    <BudgetChart persona={form.draft} compact />
    <p class="hint">یادداشت‌ها با هر پیام فرستاده می‌شن؛ هر چی بلندتر باشن، جای کمتری برای گفتگو می‌مونه.</p>
  </div>
</section>

<style>
  .intro {
    margin-bottom: 12px;
  }
  .notes {
    min-height: 120px;
    color: inherit;
    font: inherit;
    resize: vertical;
    line-height: 1.8;
    unicode-bidi: plaintext;
  }
  .meta {
    align-items: flex-start;
  }
  .examples {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .count {
    flex: none;
    color: var(--faint);
    font-size: 12px;
  }
  .count.warn {
    color: var(--warn);
  }
</style>
