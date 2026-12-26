// What the window shows, and how it follows the backend. The components read it
// and call its methods. The work is done by the parts, in `state/`: here are the
// names that the components know, each handed on to its part, where it is explained.

import type { Columns } from './columns';
import type { PreviewState } from './preview.svelte';
import type { Printing, Removal } from './state/actions.svelte';
import type { Choices } from './state/filters.svelte';
import { Parts } from './state/parts';
import type { SelectMode } from './state/selection.svelte';
import type { Theme } from './theme';
import type {
  Api,
  Facet,
  FacetKind,
  Filter,
  InvoiceId,
  LibraryState,
  Mailbox,
  MailboxInput,
  MonthCount,
  PecProgress,
  PecResult,
  Row,
  ScanProgress,
  ScanReport,
  ViewRef,
} from './types';

export { keyOf, PAGE } from './state/list.svelte';
export type { Printing, Removal, SelectMode };

export class AppState {
  readonly preview: PreviewState;
  readonly #parts: Parts;

  constructor(api: Api) {
    this.#parts = new Parts(api);
    this.preview = this.#parts.preview;
  }

  /** Listens to the backend and shows what it has. Returns how to stop. */
  start(): () => void {
    const { api, filters, library, pec, problems, settings } = this.#parts;
    let stopped = false;
    // First of all: the first question starts a scan.
    const listening = Promise.all([
      api.onScanProgress((progress) => library.onProgress(progress)),
      api.onScanFinished((report) => library.onFinished(report)),
      api.onLibraryChanged(() => library.onChanged()),
      api.onPecProgress((progress) => pec.onProgress(progress)),
      api.onPecFinished((results) => pec.onFinished(results)),
    ]);
    void problems.guard(async () => {
      await listening;
      if (stopped) return;
      await Promise.all([settings.load(), library.open(), problems.guard(() => pec.load())]);
    });
    return () => {
      stopped = true;
      filters.stop();
      pec.closeNotice();
      listening.then(
        (all) => all.forEach((unlisten) => unlisten()),
        () => {},
      );
    };
  }

  /** How the invoices are shown. */
  get view(): ViewRef {
    return this.preview.view;
  }

  // The folder, its scan, and what goes wrong.

  get problem(): string | undefined { return this.#parts.problems.current; }
  set problem(problem) { this.#parts.problems.current = problem; }
  get warning(): string | undefined { return this.#parts.problems.warning; }
  set warning(warning) { this.#parts.problems.warning = warning; }
  get library(): LibraryState | undefined { return this.#parts.library.state; }
  set library(library) { this.#parts.library.state = library; }
  get progress(): ScanProgress | undefined { return this.#parts.library.progress; }
  set progress(progress) { this.#parts.library.progress = progress; }
  get report(): ScanReport | undefined { return this.#parts.library.report; }
  set report(report) { this.#parts.library.report = report; }

  chooseFolder(): Promise<void> {
    return this.#parts.library.chooseFolder();
  }

  startScan(): Promise<void> {
    return this.#parts.library.startScan();
  }

  cancelScan(): Promise<void> {
    return this.#parts.library.cancelScan();
  }

  scanErrors() {
    return this.#parts.api.scanErrors();
  }

  // The filters.

  get filter(): Filter { return this.#parts.filters.filter; }
  set filter(filter) { this.#parts.filters.filter = filter; }
  get text(): string { return this.#parts.filters.text; }
  set text(text) { this.#parts.filters.text = text; }
  get years(): number[] { return this.#parts.filters.years; }
  set years(years) { this.#parts.filters.years = years; }
  get months(): MonthCount[] { return this.#parts.filters.months; }
  set months(months) { this.#parts.filters.months = months; }
  get parties(): Record<FacetKind, Choices> { return this.#parts.filters.parties; }
  set parties(parties) { this.#parts.filters.parties = parties; }

  setFilter(change: Partial<Filter>): void {
    this.#parts.filters.setFilter(change);
  }

  setText(text: string): void {
    this.#parts.filters.setText(text);
  }

  clearFilter(): void {
    this.#parts.filters.clearFilter();
  }

  chooseParty(kind: FacetKind, facet: Facet | undefined): void {
    this.#parts.filters.chooseParty(kind, facet);
  }

  searchParty(kind: FacetKind, search: string): void {
    this.#parts.filters.searchParty(kind, search);
  }

  // The list.

  get total(): number { return this.#parts.list.total; }
  set total(total) { this.#parts.list.total = total; }
  get loading(): boolean { return this.#parts.list.loading; }
  set loading(loading) { this.#parts.list.loading = loading; }
  get listed(): boolean { return this.#parts.list.listed; }
  set listed(listed) { this.#parts.list.listed = listed; }
  get listing(): number { return this.#parts.list.listing; }
  set listing(listing) { this.#parts.list.listing = listing; }

  refresh(): Promise<void> {
    return this.#parts.list.refresh();
  }

  rowAt(index: number): Row | undefined {
    return this.#parts.list.rowAt(index);
  }

  show(first: number, last: number): void {
    this.#parts.list.show(first, last);
  }

  toggleFlag(row: Row): Promise<void> {
    return this.#parts.flags.toggle(row);
  }

  // The selection.

  get selection(): InvoiceId[] { return this.#parts.selection.ids; }
  set selection(selection) { this.#parts.selection.ids = selection; }
  get current(): Row | null { return this.#parts.selection.current; }
  set current(current) { this.#parts.selection.current = current; }
  get cursor(): number | undefined { return this.#parts.selection.cursor; }

  isSelected(id: InvoiceId): boolean {
    return this.#parts.selection.isSelected(id);
  }

  select(index: number, mode: SelectMode): Promise<void> {
    return this.#parts.selection.select(index, mode);
  }

  deselect(): void {
    this.#parts.selection.deselect();
  }

  // What is done with the files.

  get removal(): Removal | undefined { return this.#parts.actions.removal; }
  set removal(removal) { this.#parts.actions.removal = removal; }
  get printing(): Printing | undefined { return this.#parts.actions.printing; }
  set printing(printing) { this.#parts.actions.printing = printing; }

  exportHtml(row: Row): Promise<void> {
    return this.#parts.actions.exportHtml(row);
  }

  askPrint(ids: InvoiceId[]): Promise<void> {
    return this.#parts.actions.askPrint(ids);
  }

  cancelPrint(): void {
    this.#parts.actions.cancelPrint();
  }

  confirmPrint(): Promise<void> {
    return this.#parts.actions.confirmPrint();
  }

  reveal(row: Row): Promise<void> {
    return this.#parts.actions.reveal(row);
  }

  askDelete(): Promise<void> {
    return this.#parts.actions.askDelete();
  }

  cancelDelete(): void {
    this.#parts.actions.cancelDelete();
  }

  confirmDelete(): Promise<void> {
    return this.#parts.actions.confirmDelete();
  }

  // The PEC mailboxes, and the download from them.

  get mailboxes(): Mailbox[] | undefined { return this.#parts.pec.mailboxes; }
  get fetching(): boolean { return this.#parts.pec.fetching; }
  get stopping(): boolean { return this.#parts.pec.stopping; }
  get pecProgress(): PecProgress | undefined { return this.#parts.pec.progress; }
  get pecNotice(): string | undefined { return this.#parts.pec.notice; }
  get pecProblems(): PecResult[] { return this.#parts.pec.problems; }
  get pecSkipped(): PecResult[] { return this.#parts.pec.skipped; }
  get pecInterval(): number { return this.#parts.pec.interval; }

  loadMailboxes(): Promise<void> {
    return this.#parts.pec.loadMailboxes();
  }

  saveMailbox(mailbox: MailboxInput): Promise<Mailbox> {
    return this.#parts.pec.save(mailbox);
  }

  deleteMailbox(id: number) {
    return this.#parts.pec.delete(id);
  }

  testMailbox(mailbox: MailboxInput) {
    return this.#parts.api.testMailbox(mailbox);
  }

  fetchPec(): Promise<void> {
    return this.#parts.pec.fetch();
  }

  cancelFetch(): Promise<void> {
    return this.#parts.pec.cancel();
  }

  refetchAll(mailboxId: number): Promise<void> {
    return this.#parts.pec.refetchAll(mailboxId);
  }

  closePecProblem(mailboxId: number): void {
    this.#parts.pec.closeProblem(mailboxId);
  }

  closePecSkipped(mailboxId: number): void {
    this.#parts.pec.closeSkipped(mailboxId);
  }

  setPecInterval(minutes: number): Promise<void> {
    return this.#parts.pec.setInterval(minutes);
  }

  // The settings.

  get columns(): Columns { return this.#parts.settings.columns; }
  set columns(columns) { this.#parts.settings.columns = columns; }
  get share(): number { return this.#parts.settings.share; }
  set share(share) { this.#parts.settings.share = share; }
  get theme(): Theme { return this.#parts.settings.theme; }
  set theme(theme) { this.#parts.settings.theme = theme; }

  setTheme(theme: string): void {
    this.#parts.settings.setTheme(theme);
  }

  saveShare(): void {
    this.#parts.settings.saveShare();
  }

  saveColumns(preview: number): void {
    this.#parts.settings.saveColumns(preview);
  }

  resetSettings(): Promise<void> {
    return this.#parts.settings.reset();
  }

  appInfo() {
    return this.#parts.api.appInfo();
  }

  openReleases(): Promise<void> {
    return this.#parts.api.openReleases();
  }
}
