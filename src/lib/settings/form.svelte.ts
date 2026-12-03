// Draft/saved state of a settings tab. The user edits `draft`; "ذخیره" sends it to Rust, which sanitizes it
// and answers with what was really stored. Changes from elsewhere (an auto-picked model, another save)
// update `saved` and — only while there are no unsaved edits — the draft too, so typing is never overwritten.
import { settingsSet, type AiSettings, type PersonaSettings, type Settings } from '../ipc/settings';
import { sameValue } from './format';

export class DraftForm<T extends object> {
  saved = $state<T>() as T;
  draft = $state<T>() as T;
  saving = $state(false);
  error = $state<string | null>(null);
  readonly dirty: boolean = $derived(!sameValue($state.snapshot(this.saved), $state.snapshot(this.draft)));

  constructor(
    initial: T,
    private readonly save_: (value: T) => Promise<Settings>,
    private readonly pick: (s: Settings) => T,
  ) {
    this.saved = structuredClone(initial);
    this.draft = structuredClone(initial);
  }

  /** Settings changed outside this form. */
  external(value: T): void {
    const wasDirty = this.dirty;
    this.saved = structuredClone(value);
    if (!wasDirty) this.draft = structuredClone(value);
  }

  revert(): void {
    this.draft = structuredClone($state.snapshot(this.saved)) as T;
    this.error = null;
  }

  /** Saves the draft (optionally with changes on top). Returns false if saving failed. */
  async save(override: Partial<T> = {}): Promise<boolean> {
    if (this.saving) return false;
    this.saving = true;
    this.error = null;
    try {
      const next = { ...($state.snapshot(this.draft) as T), ...override };
      const stored = this.pick(await this.save_(next));
      this.saved = structuredClone(stored);
      this.draft = structuredClone(stored);
      return true;
    } catch (e) {
      this.error = String(e);
      return false;
    } finally {
      this.saving = false;
    }
  }
}

/** "سرویس AI" tab. */
export class AiForm extends DraftForm<AiSettings> {
  constructor(initial: AiSettings, save: (ai: AiSettings) => Promise<Settings> = (ai) => settingsSet({ ai })) {
    super(initial, save, (s) => s.ai);
  }
}

/** "شخصیت" tab. */
export class PersonaForm extends DraftForm<PersonaSettings> {
  constructor(initial: PersonaSettings, save: (persona: PersonaSettings) => Promise<Settings> = (persona) => settingsSet({ persona })) {
    super(initial, save, (s) => s.persona);
  }
}
