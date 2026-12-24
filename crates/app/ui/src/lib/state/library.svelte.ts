// The folder and its scan.

import type { LibraryState, ScanProgress, ScanReport } from '../types';
import type { Parts } from './parts';

/** Least time between two updates of the list during a scan. */
const GROWTH_MS = 2000;

export class LibraryPart {
  /** Undefined until the backend has answered. */
  state: LibraryState | undefined = $state.raw();
  progress: ScanProgress | undefined = $state.raw();
  /** Of the last scan, if none is running. */
  report: ScanReport | undefined = $state.raw();

  readonly #parts: Parts;
  /** Scans ended so far. */
  #finished = 0;
  #asking: Promise<LibraryState> | undefined;

  constructor(parts: Parts) {
    this.#parts = parts;
  }

  async chooseFolder(): Promise<void> {
    const { api, problems } = this.#parts;
    await problems.guard(async () => {
      const path = await api.pickFolder();
      if (path === undefined) return;
      await api.openFolder(path);
      this.forgetFolder();
      await this.open();
    });
  }

  /** What is on view of a folder that is not the open one any more. */
  forgetFolder(): void {
    const { filters, list, problems, selection } = this.#parts;
    filters.forgetChoices();
    selection.current = null;
    list.listed = false;
    problems.current = undefined;
    selection.forget();
  }

  async startScan(): Promise<void> {
    const { api, list, problems } = this.#parts;
    await problems.guard(async () => {
      this.report = undefined;
      try {
        await api.startScan();
      } catch (error) {
        await Promise.all([this.load(), list.refresh()]);
        // The state of the library says it already.
        if (this.state?.folderProblem) return;
        throw error;
      }
      // The folder may be back after a problem.
      if (list.listed) await this.load();
      else await this.open();
    });
  }

  async cancelScan(): Promise<void> {
    const { api, problems } = this.#parts;
    await problems.guard(() => api.cancelScan());
  }

  /** Reads the state of the library and, if there is a folder, its list from the top. */
  async open(): Promise<void> {
    const { list } = this.#parts;
    await this.load();
    if (this.state?.folder === undefined) return;
    list.listing++;
    await list.reload();
  }

  /** If it is asked again meanwhile, all wait for the last answer. */
  async load(): Promise<void> {
    let last = (this.#asking = this.#ask());
    let library = await last;
    while (last !== this.#asking) library = await (last = this.#asking!);
    this.state = library;
  }

  async #ask(): Promise<LibraryState> {
    for (;;) {
      const finished = this.#finished;
      const library = await this.#parts.api.libraryState();
      // If a scan ended meanwhile the answer may still speak of it.
      if (finished === this.#finished) return library;
    }
  }

  onProgress(progress: ScanProgress): void {
    const { list, pec, selection } = this.#parts;
    this.progress = progress;
    this.report = undefined;
    if (!this.state) return;
    if (!this.state.scanning) {
      this.state = { ...this.state, scanning: true };
      pec.onScan();
    }
    // A selection must be able to gather its pages: the list can grow after it.
    if (!selection.waiting && performance.now() - list.refreshed >= GROWTH_MS) void list.refresh();
  }

  onFinished(report: ScanReport): void {
    const { pec, problems, selection } = this.#parts;
    this.#finished++;
    this.progress = undefined;
    this.report = report;
    if (report.removed + report.updated > 0) selection.doubtful = true;
    if (!this.state) return;
    this.state = { ...this.state, scanning: false };
    // It tells whether the scan has failed.
    void problems.guard(() => this.load());
    pec.onScan();
    // The list follows with `library-changed`.
  }

  onChanged(): void {
    const { flags, list } = this.#parts;
    if (!flags.takeEcho()) void list.refresh();
  }

  /** As before any scan. */
  forgetScan(): void {
    this.progress = undefined;
    this.report = undefined;
  }
}
