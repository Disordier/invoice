// The list: its pages are asked when they are needed.

import type { Filter, InvoiceId, InvoicePage, Row } from '../types';
import type { Parts } from './parts';

/** Rows asked at once. */
export const PAGE = 200;
/** Most rows that the backend gives at once. */
export const MAX_ROWS = 500;

/** A text that is the same for the same invoice. */
export function keyOf({ hash, body }: InvoiceId): string {
  return `${hash}-${body}`;
}

export class ListPart {
  /** The invoices selected by the filter. */
  total = $state(0);
  /** The first answer for the present filter is still to come. */
  loading = $state(false);
  /** The present folder gave a list at least once. */
  listed = $state(false);
  /** Changes when the list is another one, to be shown from the top. */
  listing = $state(0);
  #pages: ReadonlyMap<number, Row[]> = $state.raw(new Map());

  /** When it was last asked again. */
  refreshed = 0;

  readonly #parts: Parts;
  /** Changes with each query from scratch: the pages of the previous ones are not valid. */
  #query = 0;
  /** The `listing` that the pages belong to. */
  #shown = 0;
  /** Rows drawn: first and last. */
  #visible: [number, number] = [0, 0];
  #fetching = false;
  /** Pages on their way for the present query: who needs one waits for the same answer. */
  #requests = new Map<number, Promise<void>>();
  /** During a refresh, the pages that will take the place of the present ones. */
  #incoming: Map<number, Row[]> | undefined;

  constructor(parts: Parts) {
    this.#parts = parts;
  }

  /** Asks again for what is in view, which stays where it is. */
  async refresh(): Promise<void> {
    if (this.#parts.library.state?.folder === undefined) return;
    await this.reload();
  }

  /** The list, and what the filters offer with it. */
  async reload(): Promise<void> {
    const { filters, problems } = this.#parts;
    this.refreshed = performance.now();
    await Promise.all([
      problems.guard(() => this.#load()),
      problems.guard(() => filters.loadParties('supplier')),
      problems.guard(() => filters.loadParties('customer')),
      problems.guard(() => filters.loadMonths()),
      problems.guard(() => filters.loadYears()),
    ]);
  }

  /** The row at this position, if its page is there. */
  rowAt(index: number): Row | undefined {
    return this.#pages.get(Math.floor(index / PAGE))?.[index % PAGE];
  }

  hasPage(page: number): boolean {
    return this.#pages.has(page);
  }

  /** The rows of the pages that are there. */
  loadedRows(): Row[] {
    return [...this.#pages.values()].flat();
  }

  /** The positions of the rows that are there, by `keyOf`. */
  places(): Map<string, number> {
    const places = new Map<string, number>();
    for (const [page, rows] of this.#pages) {
      rows.forEach((row, i) => places.set(keyOf(row.id), page * PAGE + i));
    }
    return places;
  }

  /** Changes the rows that are there, and those of a refresh on its way. */
  changeRows(change: (row: Row) => Row): void {
    this.#pages = new Map([...this.#pages].map(([page, rows]) => [page, rows.map(change)]));
    for (const [page, rows] of this.#incoming ?? []) this.#incoming!.set(page, rows.map(change));
  }

  /** The list draws these rows: the pages that are missing are asked, one after the other. */
  show(first: number, last: number): void {
    const { problems } = this.#parts;
    this.#visible = [first, last];
    if (!this.loading) void problems.guard(() => this.#fetchVisible());
  }

  /** The pages in view, or the first one if the list is another. The others are forgotten. */
  async #load(): Promise<void> {
    const { library, problems, selection } = this.#parts;
    const query = ++this.#query;
    const listing = this.listing;
    const another = listing !== this.#shown;
    if (another) this.loading = true;
    const wanted = another ? [0] : this.#visiblePages();
    const incoming = new Map<number, Row[]>();
    this.#incoming = incoming;
    this.#requests = new Map();
    try {
      await Promise.all(wanted.map((page) => this.fetchPage(page)));
    } catch (error) {
      if (query !== this.#query) return;
      this.#incoming = undefined;
      this.loading = false;
      if (another) {
        // What is in view does not match the filter.
        this.#pages = new Map();
        this.total = 0;
      }
      throw error;
    }
    if (query !== this.#query) return;
    this.#incoming = undefined;
    this.#pages = incoming;
    this.#shown = listing;
    this.loading = false;
    this.listed = true;
    selection.relocate();
    // Meanwhile the user may have scrolled to a page that is not among these.
    void problems.guard(() => this.#fetchVisible());
    if (!library.state?.scanning) await selection.dropGone(() => query === this.#query);
  }

  #visiblePages(): number[] {
    const [first, last] = this.#visible;
    const from = Math.floor(first / PAGE);
    const to = Math.floor(Math.max(first, last) / PAGE);
    return Array.from({ length: to - from + 1 }, (_, i) => from + i);
  }

  async #fetchVisible(): Promise<void> {
    // Whoever is fetching looks at what is in view when it has done.
    if (this.#fetching) return;
    this.#fetching = true;
    try {
      for (;;) {
        const missing = this.#visiblePages().find(
          (page) => page * PAGE < this.total && !this.#pages.has(page),
        );
        if (missing === undefined || this.loading) return;
        await this.fetchPage(missing);
      }
    } finally {
      this.#fetching = false;
    }
  }

  /** Waits for a page. If meanwhile there is another query, it is not there. */
  fetchPage(page: number): Promise<void> {
    const requests = this.#requests;
    let request = requests.get(page);
    if (!request) {
      request = this.#requestPage(page).finally(() => requests.delete(page));
      requests.set(page, request);
    }
    return request;
  }

  async #requestPage(page: number): Promise<void> {
    const query = this.#query;
    const { total, rows } = await this.fetch(page * PAGE, PAGE);
    if (query !== this.#query) return;
    this.#incoming?.set(page, rows);
    // The pages in view are replaced all together, when the refresh has ended.
    if (!this.loading && !this.#pages.has(page)) this.#pages = new Map(this.#pages).set(page, rows);
    this.total = total;
  }

  /** Rows from the backend, of the present filter if no other is given, with the flags set here. */
  async fetch(offset: number, limit: number, filter?: Filter): Promise<InvoicePage> {
    const { api, filters, flags } = this.#parts;
    const asked = flags.clock;
    const { total, rows } = await api.listInvoices(filter ?? filters.filter, offset, limit);
    return { total, rows: rows.map((row) => flags.update(row, asked)) };
  }

  /** Nothing of the list stays, and no answer on its way is taken. */
  forget(): void {
    this.#query++;
    this.#requests = new Map();
    this.#incoming = undefined;
    this.#pages = new Map();
    this.#visible = [0, 0];
    this.total = 0;
    this.loading = false;
    this.listing++;
  }
}
