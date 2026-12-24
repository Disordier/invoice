// What the window shows, and how it follows the backend. The components read it
// and call its methods; only this module asks for the list and the filters.

import { Latest, toAppError } from './answers';
import { DEFAULT_COLUMNS, DEFAULT_SHARE, parseColumns, parseShare, type Columns } from './columns';
import { formatCount } from './format';
import { PreviewState } from './preview.svelte';
import { applyTheme, type Theme } from './theme';
import type {
  Api,
  DeleteReport,
  Facet,
  FacetKind,
  FileCount,
  Filter,
  InvoiceId,
  InvoicePage,
  LibraryState,
  MonthCount,
  Row,
  ScanProgress,
  ScanReport,
  ViewRef,
} from './types';

/** Rows asked at once. */
export const PAGE = 200;
/** Most rows that the backend gives at once. */
const MAX_ROWS = 500;
/** From the last key to the search. */
const TYPING_MS = 200;
/** Least time between two updates of the list during a scan. */
const GROWTH_MS = 2000;

/** How a row joins the selection: alone, added or removed, or with all those from the last one. */
export type SelectMode = 'only' | 'toggle' | 'range';

/** A text that is the same for the same invoice. */
export function keyOf({ hash, body }: InvoiceId): string {
  return `${hash}-${body}`;
}

/** The parties to choose from, as supplier or as customer. */
type Choices = { facets: Facet[]; search: string; chosen?: Facet };

/**
 * Deleting, from the moment it is asked: the files are counted, the user is
 * asked, they are moved. `chosen` are the invoices that were selected, and
 * `outdated` says why the question is asked again.
 */
export type Removal =
  | { step: 'counting' }
  | ({ step: 'asking'; chosen: InvoiceId[]; hashes: string[]; outdated?: string } & FileCount)
  | { step: 'moving' };

const NOTHING_TO_MOVE =
  'Nessun file da spostare nel cestino: nessuna delle fatture selezionate ha un file che si possa spostare.';

/** Where a row was in the list. */
type Place = { index: number; key: string };

/** Printing, from the moment it is asked: a question for many, then the document. */
export type Printing = { step: 'asking'; ids: InvoiceId[] } | { step: 'preparing' };

export class AppState {
  /** Undefined until the backend has answered. */
  library: LibraryState | undefined = $state.raw();
  /** Something went wrong and the user was not told elsewhere. */
  problem: string | undefined = $state();

  progress: ScanProgress | undefined = $state.raw();
  /** Of the last scan, if none is running. */
  report: ScanReport | undefined = $state.raw();

  /** Changed with `setFilter`, `setText` and `clearFilter` only. */
  filter: Filter = $state.raw({});
  /** The text being typed: it gets into `filter` a little later. */
  text = $state('');
  years: number[] = $state.raw([]);
  /** Those of the year chosen, or of all the years, with their invoices. */
  months: MonthCount[] = $state.raw([]);
  parties: Record<FacetKind, Choices> = $state({
    supplier: { facets: [], search: '' },
    customer: { facets: [], search: '' },
  });

  /** The invoices selected by the filter. */
  total = $state(0);
  /** The first answer for the present filter is still to come. */
  loading = $state(false);
  /** The present folder gave a list at least once. */
  listed = $state(false);
  /** Changes when the list is another one, to be shown from the top. */
  listing = $state(0);
  #pages: ReadonlyMap<number, Row[]> = $state.raw(new Map());

  /**
   * In the order in which they were selected. Only what the filter lists; during
   * a scan a row can be missing for a moment, and then it stays here.
   */
  selection: InvoiceId[] = $state.raw([]);
  #selected = $derived(new Set(this.selection.map(keyOf)));
  /** The invoice of the preview. It can be outside of the filter. */
  current: Row | null = $state.raw(null);

  removal: Removal | undefined = $state.raw();
  printing: Printing | undefined = $state.raw();

  /** Widths chosen for the filters and the list; the window can have less room. */
  columns: Columns = $state.raw(DEFAULT_COLUMNS);
  /** How much of the height of the filters is of the suppliers, in hundredths. */
  share = $state(DEFAULT_SHARE);
  /** Changed with `setTheme` only. */
  theme: Theme = $state('system');

  readonly preview: PreviewState;

  readonly #api: Api;
  readonly #questions = {
    years: new Latest(),
    months: new Latest(),
    supplier: new Latest(),
    customer: new Latest(),
    select: new Latest(),
    print: new Latest(),
  };
  #typing: ReturnType<typeof setTimeout> | undefined;
  #searching: Partial<Record<FacetKind, ReturnType<typeof setTimeout>>> = {};
  /** Changes with each query from scratch: the pages of the previous ones are not valid. */
  #query = 0;
  /** Rows drawn: first and last. */
  #visible: [number, number] = [0, 0];
  #fetching = false;
  /** Pages on their way for the present query: who needs one waits for the same answer. */
  #requests = new Map<number, Promise<void>>();
  /** During a refresh, the pages that will take the place of the present ones. */
  #incoming: Map<number, Row[]> | undefined;
  /** Selections that wait for their pages. */
  #selecting = 0;
  #cursor: Place | undefined;
  /** Where a range starts. */
  #anchor: Place | undefined;
  /** The row that a selection waits for. */
  #target: Place | undefined;
  /** Scans ended so far. */
  #finished = 0;
  #refreshed = 0;
  /** A scan has removed files: the current invoice may not be there any more. */
  #doubtful = false;
  /** `library-changed` events to come because of our own flags. */
  #echoes = 0;
  /** Flags set here, and when the backend had them: older answers do not know. */
  readonly #flags = new Map<string, { flagged: boolean; since: number }>();
  #clock = 0;

  constructor(api: Api) {
    this.#api = api;
    this.preview = new PreviewState(api);
  }

  /** How the invoices are shown. */
  get view(): ViewRef {
    return this.preview.view;
  }

  /** Listens to the backend and shows what it has. Returns how to stop. */
  start(): () => void {
    let stopped = false;
    // First of all: the first question starts a scan.
    const listening = Promise.all([
      this.#api.onScanProgress((progress) => this.#onProgress(progress)),
      this.#api.onScanFinished((report) => this.#onFinished(report)),
      this.#api.onLibraryChanged(() => this.#onChanged()),
    ]);
    void this.#guard(async () => {
      await listening;
      if (stopped) return;
      await Promise.all([this.#loadSettings(), this.#openLibrary()]);
    });
    return () => {
      stopped = true;
      clearTimeout(this.#typing);
      for (const timer of Object.values(this.#searching)) clearTimeout(timer);
      listening.then(
        (all) => all.forEach((unlisten) => unlisten()),
        () => {},
      );
    };
  }

  // The folder and its scan.

  async chooseFolder(): Promise<void> {
    await this.#guard(async () => {
      const path = await this.#api.pickFolder();
      if (path === undefined) return;
      await this.#api.openFolder(path);
      this.#forgetFolder();
      await this.#openLibrary();
    });
  }

  /** What is on view of a folder that is not the open one any more. */
  #forgetFolder(): void {
    clearTimeout(this.#typing);
    this.text = '';
    this.filter = {};
    this.parties.supplier = { facets: [], search: '' };
    this.parties.customer = { facets: [], search: '' };
    this.current = null;
    this.listed = false;
    this.problem = undefined;
    this.#forgetSelection();
  }

  async startScan(): Promise<void> {
    await this.#guard(async () => {
      this.report = undefined;
      try {
        await this.#api.startScan();
      } catch (error) {
        await Promise.all([this.#loadLibrary(), this.refresh()]);
        // The state of the library says it already.
        if (this.library?.folderProblem) return;
        throw error;
      }
      // The folder may be back after a problem.
      if (this.listed) await this.#loadLibrary();
      else await this.#openLibrary();
    });
  }

  async cancelScan(): Promise<void> {
    await this.#guard(() => this.#api.cancelScan());
  }

  scanErrors() {
    return this.#api.scanErrors();
  }

  async #openLibrary(): Promise<void> {
    await this.#loadLibrary();
    if (this.library?.folder === undefined) return;
    this.listing++;
    await this.#reload();
  }

  /** If it is asked again meanwhile, all wait for the last answer. */
  async #loadLibrary(): Promise<void> {
    let last = (this.#asking = this.#askLibrary());
    let library = await last;
    while (last !== this.#asking) library = await (last = this.#asking!);
    this.library = library;
  }
  #asking: Promise<LibraryState> | undefined;

  async #askLibrary(): Promise<LibraryState> {
    for (;;) {
      const finished = this.#finished;
      const library = await this.#api.libraryState();
      // If a scan ended meanwhile the answer may still speak of it.
      if (finished === this.#finished) return library;
    }
  }

  #onProgress(progress: ScanProgress): void {
    this.progress = progress;
    this.report = undefined;
    if (!this.library) return;
    if (!this.library.scanning) this.library = { ...this.library, scanning: true };
    // A selection must be able to gather its pages: the list can grow after it.
    if (this.#selecting === 0 && performance.now() - this.#refreshed >= GROWTH_MS) void this.refresh();
  }

  #onFinished(report: ScanReport): void {
    this.#finished++;
    this.progress = undefined;
    this.report = report;
    if (report.removed + report.updated > 0) this.#doubtful = true;
    if (!this.library) return;
    this.library = { ...this.library, scanning: false };
    // It tells whether the scan has failed.
    void this.#guard(() => this.#loadLibrary());
    // The list follows with `library-changed`.
  }

  #onChanged(): void {
    if (this.#echoes > 0) this.#echoes--;
    else void this.refresh();
  }

  // The filters.

  /** Changes a part of the filter; what is undefined is removed. */
  setFilter(change: Partial<Filter>): void {
    clearTimeout(this.#typing);
    const next: Filter = { ...this.filter, text: this.text.trim() || undefined, ...change };
    // The months are those of a year.
    if ('year' in change && change.year !== this.filter.year) delete next.month;
    for (const name of Object.keys(next) as (keyof Filter)[]) {
      if (next[name] === undefined) delete next[name];
    }
    const names = new Set([...Object.keys(next), ...Object.keys(this.filter)] as (keyof Filter)[]);
    if ([...names].every((name) => next[name] === this.filter[name])) return;

    if (next.year !== this.filter.year) this.months = [];
    this.filter = next;
    // What is not in view must not be printed or deleted.
    this.#forgetSelection();
    this.listing++;
    void this.#reload();
  }

  /** The text typed: the list follows when the typing stops. */
  setText(text: string): void {
    this.text = text;
    clearTimeout(this.#typing);
    this.#typing = setTimeout(() => this.setFilter({}), TYPING_MS);
  }

  clearFilter(): void {
    this.text = '';
    const none: Record<keyof Filter, undefined> = {
      year: undefined,
      month: undefined,
      supplierId: undefined,
      customerId: undefined,
      flagged: undefined,
      text: undefined,
    };
    this.setFilter(none);
  }

  chooseParty(kind: FacetKind, facet: Facet | undefined): void {
    this.parties[kind].chosen = facet;
    this.setFilter({ [`${kind}Id`]: facet?.id });
  }

  searchParty(kind: FacetKind, search: string): void {
    this.parties[kind].search = search;
    clearTimeout(this.#searching[kind]);
    this.#searching[kind] = setTimeout(
      () => void this.#guard(() => this.#loadParties(kind)),
      TYPING_MS,
    );
  }

  async #loadParties(kind: FacetKind): Promise<void> {
    const search = this.parties[kind].search.trim() || undefined;
    const facets = await this.#questions[kind].ask(() => this.#api.facets(kind, this.filter, search));
    if (facets) this.parties[kind].facets = facets;
  }

  async #loadYears(): Promise<void> {
    const years = await this.#questions.years.ask(() => this.#api.years(this.filter));
    if (years) this.years = years;
  }

  async #loadMonths(): Promise<void> {
    const { filter } = this;
    const months = await this.#questions.months.ask(() => this.#api.months(filter));
    if (months) this.months = months;
  }

  // The list.

  /** Asks again for what is in view, which stays where it is. */
  async refresh(): Promise<void> {
    if (this.library?.folder === undefined) return;
    await this.#reload();
  }

  /** The row at this position, if its page is there. */
  rowAt(index: number): Row | undefined {
    return this.#pages.get(Math.floor(index / PAGE))?.[index % PAGE];
  }

  isSelected(id: InvoiceId): boolean {
    return this.#selected.has(keyOf(id));
  }

  /** The list draws these rows: the pages that are missing are asked, one after the other. */
  show(first: number, last: number): void {
    this.#visible = [first, last];
    if (!this.loading) void this.#guard(() => this.#fetchVisible());
  }

  async #reload(): Promise<void> {
    this.#refreshed = performance.now();
    await Promise.all([
      this.#guard(() => this.#loadList()),
      this.#guard(() => this.#loadParties('supplier')),
      this.#guard(() => this.#loadParties('customer')),
      this.#guard(() => this.#loadMonths()),
      this.#guard(() => this.#loadYears()),
    ]);
  }

  /** The pages in view, or the first one if the list is another. The others are forgotten. */
  async #loadList(): Promise<void> {
    const query = ++this.#query;
    const listing = this.listing;
    const another = listing !== this.#shown;
    if (another) this.loading = true;
    const wanted = another ? [0] : this.#visiblePages();
    const incoming = new Map<number, Row[]>();
    this.#incoming = incoming;
    this.#requests = new Map();
    try {
      await Promise.all(wanted.map((page) => this.#fetchPage(page)));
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
    this.#relocate();
    // Meanwhile the user may have scrolled to a page that is not among these.
    void this.#guard(() => this.#fetchVisible());
    if (!this.library?.scanning) await this.#dropGone(query);
  }
  /** The `listing` that the pages belong to. */
  #shown = 0;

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
        await this.#fetchPage(missing);
      }
    } finally {
      this.#fetching = false;
    }
  }

  /** Waits for a page. If meanwhile there is another query, it is not there. */
  #fetchPage(page: number): Promise<void> {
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
    const { total, rows } = await this.#fetch(page * PAGE, PAGE);
    if (query !== this.#query) return;
    this.#incoming?.set(page, rows);
    // The pages in view are replaced all together, when the refresh has ended.
    if (!this.loading && !this.#pages.has(page)) this.#pages = new Map(this.#pages).set(page, rows);
    this.total = total;
  }

  async #fetch(offset: number, limit: number, filter = this.filter): Promise<InvoicePage> {
    const asked = this.#clock;
    const { total, rows } = await this.#api.listInvoices(filter, offset, limit);
    const flag = (row: Row) => {
      const own = this.#flags.get(row.id.hash);
      return own && own.since > asked ? { ...row, flagged: own.flagged } : row;
    };
    return { total, rows: rows.map(flag) };
  }

  /** After the list has changed, finds again the rows that were known by position. */
  #relocate(): void {
    const places = new Map<string, number>();
    for (const [page, rows] of this.#pages) {
      rows.forEach((row, i) => places.set(keyOf(row.id), page * PAGE + i));
    }
    const move = (place: Place | undefined) =>
      place && { ...place, index: places.get(place.key) ?? Math.max(0, Math.min(place.index, this.total - 1)) };
    this.#cursor = move(this.#cursor);
    this.#anchor = move(this.#anchor);
    this.#target = move(this.#target);
    const found = this.current && places.get(keyOf(this.current.id));
    if (typeof found === 'number') {
      this.current = this.rowAt(found)!;
      this.#cursor = { index: found, key: keyOf(this.current.id) };
    }
  }

  /** Whether the flag of a row is the one that the filter wants. */
  #flagMatches(row: Row): boolean {
    return this.filter.flagged === undefined || row.flagged === this.filter.flagged;
  }

  /**
   * Forgets the selected invoices that the filter does not list any more and,
   * after a scan that has removed files, the current one if it is gone. The list
   * is asked only as far as needed, and not at all if they are in view.
   */
  async #dropGone(query: number): Promise<void> {
    const missing = new Set(this.#selected);
    for (const row of [...this.#pages.values()].flat()) {
      if (this.#flagMatches(row)) missing.delete(keyOf(row.id));
    }
    for (let offset = 0; missing.size > 0 && offset < this.total; offset += MAX_ROWS) {
      const { rows } = await this.#fetch(offset, MAX_ROWS);
      // The next query starts again.
      if (query !== this.#query) return;
      for (const row of rows) if (this.#flagMatches(row)) missing.delete(keyOf(row.id));
    }

    // This one can be outside of the filter, but its own data find it.
    const { current } = this;
    let gone = false;
    if (current && this.#doubtful) {
      const [year, month] = current.date?.split('-').map(Number) ?? [];
      const own = { year, month, text: current.number || undefined };
      const { total, rows } = await this.#api.listInvoices(own, 0, MAX_ROWS);
      if (query !== this.#query) return;
      const key = keyOf(current.id);
      gone = total <= MAX_ROWS && !rows.some((row) => keyOf(row.id) === key);
    }

    // What a scan does not find now may come back: its end will tell.
    if (this.library?.scanning) return;
    this.#doubtful = false;
    if (missing.size > 0) this.selection = this.selection.filter((id) => !missing.has(keyOf(id)));
    if (gone && this.current && keyOf(this.current.id) === keyOf(current!.id)) this.current = null;
  }

  // The selection.

  /** Position of the current row in the list, if it is known. */
  get cursor(): number | undefined {
    return this.#cursor?.index;
  }

  /**
   * Makes a row the current one and selects it. The pages that are missing are
   * awaited, also through a refresh, but not if the filter changes.
   */
  async select(index: number, mode: SelectMode): Promise<void> {
    // The rows in view are still those of the previous filter.
    if (this.loading || index < 0 || index >= this.total) return;
    const known = this.rowAt(index);
    // A refresh moves it, if it moves the row.
    this.#target = { index, key: known ? keyOf(known.id) : '' };
    // Without waiting if it can be done, so that quick keys follow each other.
    if (this.#missingFor(mode) === undefined) {
      // Whoever is waiting is too late.
      void this.#questions.select.ask(async () => {});
    } else {
      const { listing } = this;
      this.#selecting++;
      const ready = await this.#guard(() =>
        this.#questions.select.ask(async () => {
          for (;;) {
            const page = this.#missingFor(mode);
            if (page === undefined || listing !== this.listing) return true;
            await this.#fetchPage(page);
          }
        }),
      );
      this.#selecting--;
      if (!ready || listing !== this.listing) return;
    }
    const [from, to] = this.#rangeFor(mode);
    const target = this.#target.index;
    const row = this.rowAt(target);
    if (!row) return;

    const place = { index: target, key: keyOf(row.id) };
    // A row whose flag has just changed is in view until the next refresh, but
    // the filter does not list it any more.
    const listed = this.#flagMatches(row);
    if (mode === 'range') {
      const ids: InvoiceId[] = [];
      for (let i = from; i <= to; i++) {
        const other = this.rowAt(i);
        if (other && this.#flagMatches(other)) ids.push(other.id);
      }
      this.selection = ids;
      this.#anchor ??= place;
    } else {
      if (mode === 'only') this.selection = listed ? [row.id] : [];
      else if (this.isSelected(row.id)) {
        this.selection = this.selection.filter((id) => keyOf(id) !== place.key);
      } else if (listed) this.selection = [...this.selection, row.id];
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
    const [from, to] = this.#rangeFor(mode).map((index) => Math.floor(index / PAGE)) as [number, number];
    for (let page = from; page <= to; page++) if (!this.#pages.has(page)) return page;
    return undefined;
  }

  deselect(): void {
    this.selection = [];
  }

  #forgetSelection(): void {
    this.selection = [];
    this.#cursor = undefined;
    this.#anchor = undefined;
  }

  /** Flags the file of an invoice, or removes its flag. The list is not asked again. */
  async toggleFlag(row: Row): Promise<void> {
    const { hash } = row.id;
    const flagged = !row.flagged;
    const own = { flagged, since: Infinity };
    this.#flags.set(hash, own);
    this.#showFlag(hash, flagged);
    this.#echoes++;
    try {
      await this.#api.setFlag(hash, flagged);
      own.since = ++this.#clock;
      if (this.filter.flagged !== undefined && flagged !== this.filter.flagged) {
        this.selection = this.selection.filter((id) => id.hash !== hash);
      }
    } catch (error) {
      if (this.#flags.get(hash) === own) {
        this.#flags.delete(hash);
        this.#showFlag(hash, !flagged);
      }
      this.#report(error);
      // Its event does not come: the one taken for it, if any, was of another change.
      this.#echoes = Math.max(0, this.#echoes - 1);
      await this.refresh();
    }
  }

  #showFlag(hash: string, flagged: boolean): void {
    const change = (row: Row) => (row.id.hash === hash ? { ...row, flagged } : row);
    this.#pages = new Map([...this.#pages].map(([page, rows]) => [page, rows.map(change)]));
    for (const [page, rows] of this.#incoming ?? []) this.#incoming!.set(page, rows.map(change));
    if (this.current) this.current = change(this.current);
  }

  // What is done with the files.

  async exportHtml(row: Row): Promise<void> {
    await this.#guard(() => this.preview.exportHtml(row.id, row.fileName));
  }

  /** Prints these invoices, in the view chosen; for more than one it asks first. */
  async askPrint(ids: InvoiceId[]): Promise<void> {
    if (this.printing || ids.length === 0) return;
    if (ids.length > 1) this.printing = { step: 'asking', ids };
    else await this.#print(ids);
  }

  cancelPrint(): void {
    if (this.printing?.step === 'asking') this.printing = undefined;
  }

  async confirmPrint(): Promise<void> {
    if (this.printing?.step === 'asking') await this.#print(this.printing.ids);
  }

  /** The answer comes when the window that prints is open. */
  async #print(ids: InvoiceId[]): Promise<void> {
    const preparing: Printing = { step: 'preparing' };
    this.printing = preparing;
    // Those of now, whatever changes while the list is read.
    const { view, filter } = this;
    const report = await this.#guard(() =>
      this.#questions.print.ask(async () =>
        this.#api.printInvoices(await this.#inListOrder(ids, filter), view),
      ),
    );
    // A reset has forgotten it.
    if (this.printing !== preparing) return;
    this.printing = undefined;
    const left = report?.leftOut ?? 0;
    if (left === 1) {
      this.problem = '1 fattura non è stata inclusa nella stampa: non è stato possibile prepararla.';
    } else if (left > 1) {
      this.problem = `${formatCount(left)} fatture non sono state incluse nella stampa: non è stato possibile prepararle.`;
    }
  }

  /**
   * The same invoices as the list shows them, whatever the order of the clicks.
   * The pages in memory may not have them all, so the list is read from the top.
   */
  async #inListOrder(ids: InvoiceId[], filter: Filter): Promise<InvoiceId[]> {
    if (ids.length < 2) return ids;
    const missing = new Set(ids.map(keyOf));
    const places = new Map<string, number>();
    for (let offset = 0; missing.size > 0; offset += MAX_ROWS) {
      const { total, rows } = await this.#fetch(offset, MAX_ROWS, filter);
      rows.forEach((row, i) => {
        if (missing.delete(keyOf(row.id))) places.set(keyOf(row.id), offset + i);
      });
      if (offset + MAX_ROWS >= total) break;
    }
    // What the list does not have any more comes last.
    const place = (id: InvoiceId) => places.get(keyOf(id)) ?? Number.MAX_SAFE_INTEGER;
    return [...ids].sort((a, b) => place(a) - place(b));
  }

  async reveal(row: Row): Promise<void> {
    await this.#guard(() => this.#api.reveal(row.id.hash));
  }

  /** Counts the files of the selection, and asks the user about them. */
  async askDelete(): Promise<void> {
    if (this.removal || this.selection.length === 0) return;
    await this.#ask(this.selection);
  }

  async #ask(chosen: InvoiceId[], outdated?: string): Promise<void> {
    const hashes = [...new Set(chosen.map(({ hash }) => hash))];
    this.removal = { step: 'counting' };
    const count = await this.#guard(() => this.#api.countFiles(hashes));
    this.removal = undefined;
    if (!count) return;
    // What is asked about must still be what is selected.
    const same = chosen.length === this.selection.length && chosen.every((id) => this.isSelected(id));
    if (!same) this.problem = outdated ?? this.problem;
    else if (count.files === 0) this.problem = NOTHING_TO_MOVE;
    else this.removal = { step: 'asking', chosen, hashes, outdated, ...count };
  }

  cancelDelete(): void {
    if (this.removal?.step === 'asking') this.removal = undefined;
  }

  async confirmDelete(): Promise<void> {
    if (this.removal?.step !== 'asking') return;
    const { chosen, hashes, files, invoices } = this.removal;
    this.removal = { step: 'moving' };
    let report: DeleteReport;
    try {
      report = await this.#api.deleteInvoices(hashes, { files, invoices });
    } catch (error) {
      const { code, message } = toAppError(error);
      // Nothing was moved: the user is to see the new numbers.
      if (code === 'conferma_superata') return this.#ask(chosen, message);
      this.removal = undefined;
      this.#report(error);
      return;
    }
    this.removal = undefined;
    this.#forgetDeleted(report);
  }

  /**
   * Only what the backend says is gone: a row missing from the list during a
   * scan may come back. The list follows with `library-changed`.
   */
  #forgetDeleted({ removed, failed, reasons }: DeleteReport): void {
    const gone = new Set(removed);
    this.selection = this.selection.filter(({ hash }) => !gone.has(hash));
    if (this.current && gone.has(this.current.id.hash)) {
      this.current = null;
      this.#cursor = undefined;
      this.#anchor = undefined;
    }
    const count =
      failed === 1 ? '1 file non è stato spostato' : `${formatCount(failed)} file non sono stati spostati`;
    const what = failed > 0 ? [`${count} nel cestino.`, ...reasons] : reasons;
    if (what.length > 0) this.problem = what.join(' ');
  }

  // The settings.

  async #loadSettings(): Promise<void> {
    let settings: Record<string, string> = {};
    try {
      settings = await this.#api.getSettings();
      this.theme = applyTheme(settings.theme);
    } catch {
      // The defaults are good enough.
    }
    this.columns = parseColumns(settings.columns) ?? this.columns;
    this.share = parseShare(settings.parties) ?? this.share;
    await this.preview.load(settings);
  }

  /** Applies a theme at once, and remembers it. */
  setTheme(theme: string): void {
    this.theme = applyTheme(theme);
    // Not worth a message: it is chosen again in a moment.
    this.#api.setSetting('theme', this.theme).catch(() => {});
  }

  /** The backend forgets the folder and the preferences, and so does the window. */
  async resetSettings(): Promise<void> {
    const done = await this.#guard(async () => {
      await this.#api.resetSettings();
      return true;
    });
    if (!done) return;
    // Whatever was heard meanwhile is forgotten with the rest.
    this.#forgetFolder();
    this.#forgetList();
    // Before asking: what is heard meanwhile must not ask for a list.
    this.library = { scanning: false };
    this.columns = DEFAULT_COLUMNS;
    this.share = DEFAULT_SHARE;
    this.theme = applyTheme(undefined);
    this.preview.reset();
    await this.#guard(() => this.#loadLibrary());
  }

  /** Nothing of the list stays, and no answer on its way is taken. */
  #forgetList(): void {
    for (const timer of Object.values(this.#searching)) clearTimeout(timer);
    for (const question of Object.values(this.#questions)) void question.ask(async () => {});
    this.#query++;
    this.#requests = new Map();
    this.#incoming = undefined;
    this.#pages = new Map();
    this.#visible = [0, 0];
    this.#target = undefined;
    this.#flags.clear();
    this.#echoes = 0;
    this.#doubtful = false;
    this.total = 0;
    this.loading = false;
    this.listing++;
    this.years = [];
    this.months = [];
    this.progress = undefined;
    this.report = undefined;
    this.removal = undefined;
    this.printing = undefined;
  }

  appInfo() {
    return this.#api.appInfo();
  }

  /** Remembers how the suppliers and the customers share the height of the filters. */
  saveShare(): void {
    // Not worth a message: it is chosen again in a moment.
    this.#api.setSetting('parties', String(this.share)).catch(() => {});
  }

  /** Remembers the widths of the three columns. */
  saveColumns(preview: number): void {
    const widths = JSON.stringify([...this.columns, preview]);
    // Not worth a message: they are chosen again in a moment.
    this.#api.setSetting('columns', widths).catch(() => {});
  }

  // What goes wrong.

  async #guard<T>(action: () => Promise<T>): Promise<T | undefined> {
    try {
      return await action();
    } catch (error) {
      this.#report(error);
      return undefined;
    }
  }

  #report(error: unknown): void {
    const { code, message } = toAppError(error);
    if (code !== 'nessuna_cartella') {
      this.problem = message;
      return;
    }
    // The state of the library says it better, and offers the remedy.
    this.listed = false;
    this.#loadLibrary().then(
      () => {
        if (!this.library?.folderProblem) this.problem = message;
      },
      () => (this.problem = message),
    );
  }
}
