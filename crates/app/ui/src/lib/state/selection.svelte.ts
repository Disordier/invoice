// The selected invoices, and the one of the preview.

import { Latest } from '../answers';
import type { InvoiceId, Row } from '../types';
import { keyOf, MAX_ROWS, PAGE } from './list.svelte';
import type { Parts } from './parts';

/** How a row joins the selection: alone, added or removed, or with all those from the last one. */
export type SelectMode = 'only' | 'toggle' | 'range';

/** Where a row was in the list. */
type Place = { index: number; key: string };

export class SelectionPart {
  /**
   * In the order in which they were selected. Only what the filter lists; during
   * a scan a row can be missing for a moment, and then it stays here.
   */
  ids: InvoiceId[] = $state.raw([]);
  #keys = $derived(new Set(this.ids.map(keyOf)));
  /** The invoice of the preview. It can be outside of the filter. */
  current: Row | null = $state.raw(null);

  /** A scan has removed files: the current invoice may not be there any more. */
  doubtful = false;

  readonly #parts: Parts;
  readonly #question = new Latest();
  /** Selections that wait for their pages. */
  #selecting = 0;
  #cursor: Place | undefined;
  /** Where a range starts. */
  #anchor: Place | undefined;
  /** The row that a selection waits for. */
  #target: Place | undefined;

  constructor(parts: Parts) {
    this.#parts = parts;
  }

  /** Position of the current row in the list, if it is known. */
  get cursor(): number | undefined {
    return this.#cursor?.index;
  }

  /** Whether a selection waits for its pages. */
  get waiting(): boolean {
    return this.#selecting > 0;
  }

  isSelected(id: InvoiceId): boolean {
    return this.#keys.has(keyOf(id));
  }

  /**
   * Makes a row the current one and selects it. The pages that are missing are
   * awaited, also through a refresh, but not if the filter changes.
   */
  async select(index: number, mode: SelectMode): Promise<void> {
    const { flags, list, problems } = this.#parts;
    // The rows in view are still those of the previous filter.
    if (list.loading || index < 0 || index >= list.total) return;
    const known = list.rowAt(index);
    // A refresh moves it, if it moves the row.
    this.#target = { index, key: known ? keyOf(known.id) : '' };
    // Without waiting if it can be done, so that quick keys follow each other.
    if (this.#missingFor(mode) === undefined) {
      // Whoever is waiting is too late.
      void this.#question.ask(async () => {});
    } else {
      const { listing } = list;
      this.#selecting++;
      const ready = await problems.guard(() =>
        this.#question.ask(async () => {
          for (;;) {
            const page = this.#missingFor(mode);
            if (page === undefined || listing !== list.listing) return true;
            await list.fetchPage(page);
          }
        }),
      );
      this.#selecting--;
      if (!ready || listing !== list.listing) return;
    }
    const [from, to] = this.#rangeFor(mode);
    const target = this.#target.index;
    const row = list.rowAt(target);
    if (!row) return;

    const place = { index: target, key: keyOf(row.id) };
    // A row whose flag has just changed is in view until the next refresh, but
    // the filter does not list it any more.
    const listed = flags.matches(row);
    if (mode === 'range') {
      const ids: InvoiceId[] = [];
      for (let i = from; i <= to; i++) {
        const other = list.rowAt(i);
        if (other && flags.matches(other)) ids.push(other.id);
      }
      this.ids = ids;
      this.#anchor ??= place;
    } else {
      if (mode === 'only') this.ids = listed ? [row.id] : [];
      else if (this.isSelected(row.id)) {
        this.ids = this.ids.filter((id) => keyOf(id) !== place.key);
      } else if (listed) this.ids = [...this.ids, row.id];
      this.#anchor = place;
    }
    this.#cursor = place;
    this.current = row;
  }

  /** First and last row of the selection that is being made. */
  #rangeFor(mode: SelectMode): [number, number] {
    const to = this.#target!.index;
    const from = mode === 'range' ? (this.#anchor?.index ?? to) : to;
    return [Math.min(from, to), Math.max(from, to)];
  }

  /** The first page that it needs and is not there. */
  #missingFor(mode: SelectMode): number | undefined {
    const { list } = this.#parts;
    const [from, to] = this.#rangeFor(mode).map((index) => Math.floor(index / PAGE)) as [number, number];
    for (let page = from; page <= to; page++) if (!list.hasPage(page)) return page;
    return undefined;
  }

  /** After the list has changed, finds again the rows that were known by position. */
  relocate(): void {
    const { list } = this.#parts;
    const places = list.places();
    const move = (place: Place | undefined) =>
      place && { ...place, index: places.get(place.key) ?? Math.max(0, Math.min(place.index, list.total - 1)) };
    this.#cursor = move(this.#cursor);
    this.#anchor = move(this.#anchor);
    this.#target = move(this.#target);
    const found = this.current && places.get(keyOf(this.current.id));
    if (typeof found === 'number') {
      this.current = list.rowAt(found)!;
      this.#cursor = { index: found, key: keyOf(this.current.id) };
    }
  }

  /**
   * Forgets the selected invoices that the filter does not list any more and,
   * after a scan that has removed files, the current one if it is gone. The list
   * is asked only as far as needed, and not at all if they are in view. Once the
   * list is not `valid` any more, nothing is forgotten.
   */
  async dropGone(valid: () => boolean): Promise<void> {
    const { api, flags, library, list } = this.#parts;
    const missing = new Set(this.#keys);
    for (const row of list.loadedRows()) {
      if (flags.matches(row)) missing.delete(keyOf(row.id));
    }
    for (let offset = 0; missing.size > 0 && offset < list.total; offset += MAX_ROWS) {
      const { rows } = await list.fetch(offset, MAX_ROWS);
      // The next query starts again.
      if (!valid()) return;
      for (const row of rows) if (flags.matches(row)) missing.delete(keyOf(row.id));
    }

    // This one can be outside of the filter, but its own data find it.
    const { current } = this;
    let gone = false;
    if (current && this.doubtful) {
      const [year, month] = current.date?.split('-').map(Number) ?? [];
      const own = { year, month, text: current.number || undefined };
      const { total, rows } = await api.listInvoices(own, 0, MAX_ROWS);
      if (!valid()) return;
      const key = keyOf(current.id);
      gone = total <= MAX_ROWS && !rows.some((row) => keyOf(row.id) === key);
    }

    // What a scan does not find now may come back: its end will tell.
    if (library.state?.scanning) return;
    this.doubtful = false;
    if (missing.size > 0) this.ids = this.ids.filter((id) => !missing.has(keyOf(id)));
    if (gone && this.current && keyOf(this.current.id) === keyOf(current!.id)) this.current = null;
  }

  /** The invoices of files that are not there any more, by hash. */
  dropFiles(removed: string[]): void {
    const gone = new Set(removed);
    this.ids = this.ids.filter(({ hash }) => !gone.has(hash));
    if (this.current && gone.has(this.current.id.hash)) {
      this.current = null;
      this.#cursor = undefined;
      this.#anchor = undefined;
    }
  }

  deselect(): void {
    this.ids = [];
  }

  /** The selection and its places in the list. The current invoice stays. */
  forget(): void {
    this.ids = [];
    this.#cursor = undefined;
    this.#anchor = undefined;
  }

  /** What waits for an answer about the list. */
  forgetPending(): void {
    void this.#question.ask(async () => {});
    this.#target = undefined;
    this.doubtful = false;
  }
}
