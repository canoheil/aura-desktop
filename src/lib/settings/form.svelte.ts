// Draft/saved state of the AI tab. The user edits `draft`; "ذخیره" sends it to Rust, which sanitizes it and
// answers with what was really stored. Changes from elsewhere (an auto-picked model, another save) update
// `saved` and — only while there are no unsaved edits — the draft too, so typing is never overwritten.
import { settingsSet, type AiSettings, type Settings } from '../ipc/settings';
import { sameValue } from './format';

export class AiForm {
  saved = $state<AiSettings>() as AiSettings;
  draft = $state<AiSettings>() as AiSettings;
  saving = $state(false);
  error = $state<string | null>(null);
  readonly dirty: boolean = $derived(!sameValue($state.snapshot(this.saved), $state.snapshot(this.draft)));

  constructor(
    initial: AiSettings,
    private readonly save_: (ai: AiSettings) => Promise<Settings> = (ai) => settingsSet({ ai }),
  ) {
    this.saved = structuredClone(initial);
    this.draft = structuredClone(initial);
  }

  /** Settings changed outside this form. */
  external(ai: AiSettings): void {
    const wasDirty = this.dirty;
    this.saved = structuredClone(ai);
    if (!wasDirty) this.draft = structuredClone(ai);
  }

  revert(): void {
    this.draft = structuredClone($state.snapshot(this.saved));
    this.error = null;
  }

  /** Saves the draft (optionally with changes on top). Returns false if saving failed. */
  async save(override: Partial<AiSettings> = {}): Promise<boolean> {
    if (this.saving) return false;
    this.saving = true;
    this.error = null;
    try {
      const next = { ...$state.snapshot(this.draft), ...override } as AiSettings;
      const stored = await this.save_(next);
      this.saved = structuredClone(stored.ai);
      this.draft = structuredClone(stored.ai);
      return true;
    } catch (e) {
      this.error = String(e);
      return false;
    } finally {
      this.saving = false;
    }
  }
}
