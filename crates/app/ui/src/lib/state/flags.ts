// The flags set here, which the answers on their way may not know yet.

import type { Row } from '../types';
import type { Parts } from './parts';

export class Flags {
  /** Goes on each time the backend has taken a flag. */
  clock = 0;

  readonly #parts: Parts;
  /** Flags set here, and when the backend had them: older answers do not know. */
  readonly #own = new Map<string, { flagged: boolean; since: number }>();
  /** `library-changed` events to come because of our own flags. */
  #echoes = 0;

  constructor(parts: Parts) {
    this.#parts = parts;
  }

  /** Flags the file of an invoice, or removes its flag. The list is not asked again. */
  async toggle(row: Row): Promise<void> {
    const { api, filters, list, problems, selection } = this.#parts;
    const { hash } = row.id;
    const flagged = !row.flagged;
    const own = { flagged, since: Infinity };
    this.#own.set(hash, own);
    this.#show(hash, flagged);
    this.#echoes++;
    try {
      await api.setFlag(hash, flagged);
      own.since = ++this.clock;
      if (filters.filter.flagged !== undefined && flagged !== filters.filter.flagged) {
        selection.ids = selection.ids.filter((id) => id.hash !== hash);
      }
    } catch (error) {
      if (this.#own.get(hash) === own) {
        this.#own.delete(hash);
        this.#show(hash, !flagged);
      }
      problems.report(error);
      // Its event does not come: the one taken for it, if any, was of another change.
      this.#echoes = Math.max(0, this.#echoes - 1);
      await list.refresh();
    }
  }

  #show(hash: string, flagged: boolean): void {
    const { list, selection } = this.#parts;
    const change = (row: Row) => (row.id.hash === hash ? { ...row, flagged } : row);
    list.changeRows(change);
    if (selection.current) selection.current = change(selection.current);
  }

  /** A row of an answer; its flag is the one set here, if the backend was `asked` before having it. */
  update(row: Row, asked: number): Row {
    const own = this.#own.get(row.id.hash);
    return own && own.since > asked ? { ...row, flagged: own.flagged } : row;
  }

  /** Whether the flag of a row is the one that the filter wants. */
  matches(row: Row): boolean {
    const { filter } = this.#parts.filters;
    return filter.flagged === undefined || row.flagged === filter.flagged;
  }

  /** Whether a `library-changed` event is of our own flags. Each flag explains one. */
  takeEcho(): boolean {
    if (this.#echoes === 0) return false;
    this.#echoes--;
    return true;
  }

  forget(): void {
    this.#own.clear();
    this.#echoes = 0;
  }
}
