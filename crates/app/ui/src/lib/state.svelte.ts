// What the window shows, and how it follows the backend. The components read it
// and call its methods; only this module asks for the list and the filters.

import { DEFAULT_COLUMNS, parseColumns, type Columns } from './columns';
import type {
  Api,
  AppError,
  Facet,
  FacetKind,
  Filter,
  InvoiceId,
  InvoicePage,
  LibraryState,
  Row,
  ScanProgress,
  ScanReport,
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

function toAppError(error: unknown): AppError {
  if (typeof error === 'object' && error !== null && 'message' in error && 'code' in error) {
    return error as AppError;
  }
  return { code: 'interno', message: 'Errore interno imprevisto.' };
}

/** Of several questions of a kind, only the answer to the last one counts. */
class Latest {
  #asked = 0;

  /** Undefined if meanwhile there was another question, also if this one failed. */
  async ask<T>(question: () => Promise<T>): Promise<T | undefined> {
    const mine = ++this.#asked;
    try {
      const answer = await question();
      return mine === this.#asked ? answer : undefined;
    } catch (error) {
      if (mine === this.#asked) throw error;
      return undefined;
    }
  }
}

/** The parties to choose from, as supplier or as customer. */
type Choices = { facets: Facet[]; search: string; chosen?: Facet };

/** Where a row was in the list. */
type Place = { index: number; key: string };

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
  /** Those of the year chosen. */
  months: number[] = $state.raw([]);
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

  /** In the order in which they were selected. Always within the filter. */
  selection: InvoiceId[] = $state.raw([]);
  #selected = $derived(new Set(this.selection.map(keyOf)));
  /** The invoice of the preview. It can be outside of the filter. */
  current: Row | null = $state.raw(null);

  /** Widths chosen for the filters and the list; the window can have less room. */
  columns: Columns = $state.raw(DEFAULT_COLUMNS);

  readonly #api: Api;
  readonly #questions = {
    years: new Latest(),
    months: new Latest(),
    supplier: new Latest(),
    customer: new Latest(),
    select: new Latest(),
  };
  #typing: ReturnType<typeof setTimeout> | undefined;
  #searching: Partial<Record<FacetKind, ReturnType<typeof setTimeout>>> = {};
  /** Changes with each query from scratch: the pages of the previous ones are not valid. */
  #query = 0;
  /** Rows drawn: first and last. */
  #visible: [number, number] = [0, 0];
  #fetching = false;
  #cursor: Place | undefined;
  /** Where a range starts. */
  #anchor: Place | undefined;
  /** Scans ended so far. */
  #finished = 0;
  #refreshed = 0;
  /** A scan has removed files: what is selected may not be there any more. */
  #doubtful = false;
  /** `library-changed` events to come because of our own flags. */
  #echoes = 0;
  /** Flags set here, and when the backend had them: older answers do not know. */
  readonly #flags = new Map<string, { flagged: boolean; since: number }>();
  #clock = 0;

  constructor(api: Api) {
    this.#api = api;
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
      clearTimeout(this.#typing);
      this.text = '';
      this.filter = {};
      this.parties.supplier = { facets: [], search: '' };
      this.parties.customer = { facets: [], search: '' };
      this.current = null;
      this.listed = false;
      this.problem = undefined;
      this.#forgetSelection();
      await this.#openLibrary();
    });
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
    await this.#reload(true);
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
    if (performance.now() - this.#refreshed >= GROWTH_MS) void this.refresh();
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
    void this.#reload(false);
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
    const years = await this.#questions.years.ask(() => this.#api.years());
    if (years) this.years = years;
  }

  async #loadMonths(): Promise<void> {
    const { year } = this.filter;
    const months = await this.#questions.months.ask(async () =>
      year === undefined ? [] : this.#api.months(year),
    );
    if (months) this.months = months;
  }

  // The list.

  /** Asks again for what is in view, which stays where it is. */
  async refresh(): Promise<void> {
    if (this.library?.folder === undefined) return;
    await this.#reload(true);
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

  async #reload(everything: boolean): Promise<void> {
    this.#refreshed = performance.now();
    await Promise.all([
      this.#guard(() => this.#loadList()),
      this.#guard(() => this.#loadParties('supplier')),
      this.#guard(() => this.#loadParties('customer')),
      this.#guard(() => this.#loadMonths()),
      everything && this.#guard(() => this.#loadYears()),
    ]);
  }

  /** The pages in view, or the first one if the list is another. The others are forgotten. */
  async #loadList(): Promise<void> {
    const query = ++this.#query;
    const listing = this.listing;
    const another = listing !== this.#shown;
    if (another) this.loading = true;
    const wanted = another ? [0] : this.#visiblePages();
    let answers: InvoicePage[];
    try {
      answers = await Promise.all(wanted.map((page) => this.#fetch(page * PAGE, PAGE)));
    } catch (error) {
      if (query !== this.#query) return;
      this.loading = false;
      if (another) {
        // What is in view does not match the filter.
        this.#pages = new Map();
        this.total = 0;
      }
      throw error;
    }
    if (query !== this.#query) return;
    this.#pages = new Map(wanted.map((page, i) => [page, answers[i]!.rows]));
    this.total = answers.at(-1)!.total;
    this.#shown = listing;
    this.loading = false;
    this.listed = true;
    this.#relocate();
    if (this.#doubtful && !this.library?.scanning) await this.#dropGone(query);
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

  async #fetchPage(page: number): Promise<void> {
    const query = this.#query;
    const { total, rows } = await this.#fetch(page * PAGE, PAGE);
    if (query !== this.#query) return;
    this.#pages = new Map(this.#pages).set(page, rows);
    this.total = total;
  }

  async #fetch(offset: number, limit: number): Promise<InvoicePage> {
    const asked = this.#clock;
    const { total, rows } = await this.#api.listInvoices(this.filter, offset, limit);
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
      place && { ...place, index: places.get(place.key) ?? Math.min(place.index, this.total - 1) };
    this.#cursor = move(this.#cursor);
    this.#anchor = move(this.#anchor);
    const found = this.current && places.get(keyOf(this.current.id));
    if (typeof found === 'number') {
      this.current = this.rowAt(found)!;
      this.#cursor = { index: found, key: keyOf(this.current.id) };
    }
  }

  /**
   * After a scan that has removed files, forgets the invoices that are not there
   * any more. It goes through the list only as far as it needs to.
   */
  async #dropGone(query: number): Promise<void> {
    const missing = new Set(this.#selected);
    for (let offset = 0; missing.size > 0 && offset < this.total; offset += MAX_ROWS) {
      const { rows } = await this.#fetch(offset, MAX_ROWS);
      // The next query starts again.
      if (query !== this.#query) return;
      for (const row of rows) missing.delete(keyOf(row.id));
    }

    // This one can be outside of the filter, but its own data find it.
    const { current } = this;
    let gone = false;
    if (current) {
      const [year, month] = current.date?.split('-').map(Number) ?? [];
      const own = { year, month, text: current.number || undefined };
      const { total, rows } = await this.#api.listInvoices(own, 0, MAX_ROWS);
      if (query !== this.#query) return;
      const key = keyOf(current.id);
      gone = total <= MAX_ROWS && !rows.some((row) => keyOf(row.id) === key);
    }

    this.#doubtful = false;
    if (missing.size > 0) this.selection = this.selection.filter((id) => !missing.has(keyOf(id)));
    if (gone && this.current && keyOf(this.current.id) === keyOf(current!.id)) this.current = null;
  }

  // The selection.

  /** Position of the current row in the list, if it is known. */
  get cursor(): number | undefined {
    return this.#cursor?.index;
  }

  /** Makes a row the current one and selects it. A page that is missing is awaited. */
  async select(index: number, mode: SelectMode): Promise<void> {
    if (index < 0 || index >= this.total) return;
    const from = mode === 'range' ? (this.#anchor?.index ?? index) : index;
    const range = Array.from({ length: Math.abs(index - from) + 1 }, (_, i) => Math.min(from, index) + i);
    // Without waiting if it can be done, so that quick keys follow each other.
    if (range.some((i) => !this.rowAt(i))) {
      const query = this.#query;
      const pages = new Set(range.map((i) => Math.floor(i / PAGE)));
      const ready = await this.#guard(() =>
        this.#questions.select.ask(async () => {
          for (const page of pages) {
            if (query === this.#query && !this.#pages.has(page)) await this.#fetchPage(page);
          }
          return true;
        }),
      );
      if (!ready || query !== this.#query) return;
    } else {
      // Whoever is waiting is too late.
      void this.#questions.select.ask(async () => {});
    }
    const row = this.rowAt(index);
    if (!row) return;

    const place = { index, key: keyOf(row.id) };
    if (mode === 'range') {
      this.selection = range.flatMap((i) => this.rowAt(i)?.id ?? []);
      this.#anchor ??= place;
    } else {
      if (mode === 'only') this.selection = [row.id];
      else if (this.isSelected(row.id)) {
        this.selection = this.selection.filter((id) => keyOf(id) !== place.key);
      } else this.selection = [...this.selection, row.id];
      this.#anchor = place;
    }
    this.#cursor = place;
    this.current = row;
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
    } catch (error) {
      this.#echoes--;
      if (this.#flags.get(hash) === own) {
        this.#flags.delete(hash);
        this.#showFlag(hash, !flagged);
      }
      this.#report(error);
    }
  }

  #showFlag(hash: string, flagged: boolean): void {
    const change = (row: Row) => (row.id.hash === hash ? { ...row, flagged } : row);
    this.#pages = new Map([...this.#pages].map(([page, rows]) => [page, rows.map(change)]));
    if (this.current) this.current = change(this.current);
  }

  // The settings.

  async #loadSettings(): Promise<void> {
    let settings: Record<string, string>;
    try {
      settings = await this.#api.getSettings();
    } catch {
      // The defaults are good enough.
      return;
    }
    this.columns = parseColumns(settings.columns) ?? this.columns;
    this.applyTheme(settings.theme);
  }

  /** `light`, `dark`, or else that of the system. */
  applyTheme(theme: string | undefined): void {
    const root = document.documentElement;
    if (theme === 'light' || theme === 'dark') root.dataset.theme = theme;
    else delete root.dataset.theme;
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
