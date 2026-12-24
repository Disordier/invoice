// What is done with the files: export, print, reveal, delete.

import { Latest, toAppError } from '../answers';
import { formatCount } from '../format';
import type { DeleteReport, FileCount, Filter, InvoiceId, Row } from '../types';
import { keyOf, MAX_ROWS } from './list.svelte';
import type { Parts } from './parts';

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

/** Printing, from the moment it is asked: a question for many, then the document. */
export type Printing = { step: 'asking'; ids: InvoiceId[] } | { step: 'preparing' };

export class ActionsPart {
  removal: Removal | undefined = $state.raw();
  printing: Printing | undefined = $state.raw();

  readonly #parts: Parts;
  readonly #printed = new Latest();

  constructor(parts: Parts) {
    this.#parts = parts;
  }

  async exportHtml(row: Row): Promise<void> {
    const { preview, problems } = this.#parts;
    await problems.guard(() => preview.exportHtml(row.id, row.fileName));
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
    const { api, filters, preview, problems } = this.#parts;
    const preparing: Printing = { step: 'preparing' };
    this.printing = preparing;
    // Those of now, whatever changes while the list is read.
    const { view } = preview;
    const { filter } = filters;
    const report = await problems.guard(() =>
      this.#printed.ask(async () => api.printInvoices(await this.#inListOrder(ids, filter), view)),
    );
    // A reset has forgotten it.
    if (this.printing !== preparing) return;
    this.printing = undefined;
    const left = report?.leftOut ?? 0;
    if (left === 1) {
      problems.current = '1 fattura non è stata inclusa nella stampa: non è stato possibile prepararla.';
    } else if (left > 1) {
      problems.current = `${formatCount(left)} fatture non sono state incluse nella stampa: non è stato possibile prepararle.`;
    }
  }

  /**
   * The same invoices as the list shows them, whatever the order of the clicks.
   * The pages in memory may not have them all, so the list is read from the top.
   */
  async #inListOrder(ids: InvoiceId[], filter: Filter): Promise<InvoiceId[]> {
    if (ids.length < 2) return ids;
    const { list } = this.#parts;
    const missing = new Set(ids.map(keyOf));
    const places = new Map<string, number>();
    for (let offset = 0; missing.size > 0; offset += MAX_ROWS) {
      const { total, rows } = await list.fetch(offset, MAX_ROWS, filter);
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
    const { api, problems } = this.#parts;
    await problems.guard(() => api.reveal(row.id.hash));
  }

  /** Counts the files of the selection, and asks the user about them. */
  async askDelete(): Promise<void> {
    const { selection } = this.#parts;
    if (this.removal || selection.ids.length === 0) return;
    await this.#ask(selection.ids);
  }

  async #ask(chosen: InvoiceId[], outdated?: string): Promise<void> {
    const { api, problems, selection } = this.#parts;
    const hashes = [...new Set(chosen.map(({ hash }) => hash))];
    this.removal = { step: 'counting' };
    const count = await problems.guard(() => api.countFiles(hashes));
    this.removal = undefined;
    if (!count) return;
    // What is asked about must still be what is selected.
    const same = chosen.length === selection.ids.length && chosen.every((id) => selection.isSelected(id));
    if (!same) problems.current = outdated ?? problems.current;
    else if (count.files === 0) problems.current = NOTHING_TO_MOVE;
    else this.removal = { step: 'asking', chosen, hashes, outdated, ...count };
  }

  cancelDelete(): void {
    if (this.removal?.step === 'asking') this.removal = undefined;
  }

  async confirmDelete(): Promise<void> {
    if (this.removal?.step !== 'asking') return;
    const { api, problems } = this.#parts;
    const { chosen, hashes, files, invoices, alsoGone } = this.removal;
    this.removal = { step: 'moving' };
    let report: DeleteReport;
    try {
      report = await api.deleteInvoices(hashes, { files, invoices, alsoGone });
    } catch (error) {
      const { code, message } = toAppError(error);
      // Nothing was moved: the user is to see the new numbers.
      if (code === 'conferma_superata') return this.#ask(chosen, message);
      this.removal = undefined;
      problems.report(error);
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
    const { problems, selection } = this.#parts;
    selection.dropFiles(removed);
    const count =
      failed === 1 ? '1 file non è stato spostato' : `${formatCount(failed)} file non sono stati spostati`;
    const what = failed > 0 ? [`${count} nel cestino.`, ...reasons] : reasons;
    if (what.length > 0) problems.current = what.join(' ');
  }

  /** The questions to the user go, and the answer to a print on its way is not taken. */
  forget(): void {
    void this.#printed.ask(async () => {});
    this.removal = undefined;
    this.printing = undefined;
  }
}
