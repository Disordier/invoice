// The settings of the window. Those of the preview are in its own state.

import { DEFAULT_COLUMNS, DEFAULT_SHARE, parseColumns, parseShare, type Columns } from '../columns';
import { applyTheme, type Theme } from '../theme';
import type { Parts } from './parts';
import { parseInterval } from './pec.svelte';

export class SettingsPart {
  /** Widths chosen for the filters and the list; the window can have less room. */
  columns: Columns = $state.raw(DEFAULT_COLUMNS);
  /** How much of the height of the filters is of the suppliers, in hundredths. */
  share = $state(DEFAULT_SHARE);
  /** Changed with `setTheme` only. */
  theme: Theme = $state('system');

  readonly #parts: Parts;

  constructor(parts: Parts) {
    this.#parts = parts;
  }

  async load(): Promise<void> {
    const { api, pec, preview } = this.#parts;
    let settings: Record<string, string> = {};
    try {
      settings = await api.getSettings();
      this.theme = applyTheme(settings.theme);
    } catch {
      // The defaults are good enough.
    }
    this.columns = parseColumns(settings.columns) ?? this.columns;
    this.share = parseShare(settings.parties) ?? this.share;
    pec.interval = parseInterval(settings.pec_interval) ?? pec.interval;
    await preview.load(settings);
  }

  /** Applies a theme at once, and remembers it. */
  setTheme(theme: string): void {
    this.theme = applyTheme(theme);
    this.#save('theme', this.theme);
  }

  /** Remembers how the suppliers and the customers share the height of the filters. */
  saveShare(): void {
    this.#save('parties', String(this.share));
  }

  /** Remembers the widths of the three columns. */
  saveColumns(preview: number): void {
    this.#save('columns', JSON.stringify([...this.columns, preview]));
  }

  #save(key: string, value: string): void {
    // Not worth a message: it is chosen again in a moment.
    this.#parts.api.setSetting(key, value).catch(() => {});
  }

  /** The backend forgets the folder, the preferences and the mailboxes, and so does the window. */
  async reset(): Promise<void> {
    const { api, library, pec, preview, problems } = this.#parts;
    problems.warning = undefined;
    const removal = await problems.guard(() => api.resetSettings());
    if (!removal) {
      // Some may be gone. If they cannot be read, the reason above is enough.
      await pec.loadMailboxes().catch(() => {});
      return;
    }
    // Whatever was heard meanwhile is forgotten with the rest.
    library.forgetFolder();
    this.#forgetList();
    // Before asking: what is heard meanwhile must not ask for a list.
    library.state = { scanning: false };
    this.columns = DEFAULT_COLUMNS;
    this.share = DEFAULT_SHARE;
    this.theme = applyTheme(undefined);
    preview.reset();
    pec.forget();
    problems.warning = removal.warning;
    await problems.guard(() => library.load());
  }

  /** Nothing of the list stays in any part, and no answer on its way is taken. */
  #forgetList(): void {
    const { actions, filters, flags, library, list, selection } = this.#parts;
    filters.forgetAnswers();
    selection.forgetPending();
    list.forget();
    flags.forget();
    library.forgetScan();
    actions.forget();
  }
}
