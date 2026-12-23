// What the preview shows, and how: the view and the zoom are remembered.

import { Latest, toAppError } from './answers';
import type {
  Api,
  Attachment,
  AttachmentData,
  AttachmentExport,
  InvoiceId,
  Signatures,
  Stylesheet,
  ViewRef,
} from './types';

export const MIN_ZOOM = 50;
export const MAX_ZOOM = 300;

/** The page of the invoice, or why there is none. */
export type Page = { html: string } | { problem: string };

/** A text that is the same for the same view. */
export function viewKey(view: ViewRef): string {
  return view.kind === 'custom' ? `custom-${view.id}` : view.kind;
}

/** The setting: the JSON of a `ViewRef`. */
function parseView(setting: string | undefined): ViewRef | undefined {
  if (!setting) return undefined;
  try {
    const { kind, id } = JSON.parse(setting);
    if (kind === 'custom') return Number.isInteger(id) ? { kind, id } : undefined;
    return kind === 'semplificata' || kind === 'completa' ? { kind } : undefined;
  } catch {
    return undefined;
  }
}

function parseZoom(setting: string | undefined): number | undefined {
  const zoom = Number(setting);
  return Number.isInteger(zoom) && zoom >= MIN_ZOOM && zoom <= MAX_ZOOM ? zoom : undefined;
}

export class PreviewState {
  /** Changed with `setView` only. */
  view: ViewRef = $state.raw({ kind: 'semplificata' });
  /** In percent. */
  zoom = $state(100);
  stylesheets: Stylesheet[] = $state.raw([]);
  /** Undefined while it is on its way. Another object for each answer, also if it says the same. */
  page: Page | undefined = $state.raw();

  readonly #api: Api;
  readonly #pages = new Latest();

  constructor(api: Api) {
    this.#api = api;
  }

  /** Takes up the settings, and finds which stylesheets there are. */
  async load(settings: Record<string, string>): Promise<void> {
    this.view = parseView(settings.view) ?? this.view;
    this.zoom = parseZoom(settings.zoom) ?? this.zoom;
    await this.loadStylesheets();
  }

  async loadStylesheets(): Promise<void> {
    try {
      await this.#readStylesheets();
    } catch {
      // The own views are there all the same.
    }
  }

  async #readStylesheets(): Promise<void> {
    this.stylesheets = await this.#api.stylesheets();
    const { view } = this;
    // The stylesheet of the last time was removed.
    if (view.kind === 'custom' && !this.stylesheets.some(({ id }) => id === view.id)) {
      this.view = { kind: 'semplificata' };
    }
  }

  /** Imports the file that the user chooses, if any. */
  async importStylesheet(): Promise<void> {
    const path = await this.#api.pickStylesheet();
    if (path === undefined) return;
    const imported = await this.#api.importStylesheet(path);
    // It is there, also if the list cannot be read.
    this.stylesheets = [...this.stylesheets, imported];
    await this.#readStylesheets();
  }

  /** If it was in use, the invoices are shown with the Semplificata. */
  async removeStylesheet(id: number): Promise<void> {
    await this.#api.removeStylesheet(id);
    // It is gone, also if the list cannot be read.
    this.stylesheets = this.stylesheets.filter((stylesheet) => stylesheet.id !== id);
    if (this.view.kind === 'custom' && this.view.id === id) this.view = { kind: 'semplificata' };
    await this.#readStylesheets();
  }

  /** As before any setting. The stylesheets stay. */
  reset(): void {
    this.view = { kind: 'semplificata' };
    this.zoom = 100;
  }

  /** Asks for the page of an invoice; the previous one is not shown any more. */
  async show(id: InvoiceId | undefined, view: ViewRef): Promise<void> {
    this.page = undefined;
    const page = await this.#pages.ask(async (): Promise<Page | undefined> => {
      if (!id) return undefined;
      try {
        return { html: await this.#api.renderInvoice(id, view) };
      } catch (error) {
        return { problem: toAppError(error).message };
      }
    });
    if (page) this.page = page;
  }

  signatures(hash: string): Promise<Signatures> {
    return this.#api.signatures(hash);
  }

  attachments(id: InvoiceId): Promise<Attachment[]> {
    return this.#api.attachments(id);
  }

  attachmentData(id: InvoiceId, index: number): Promise<AttachmentData> {
    return this.#api.attachmentData(id, index);
  }

  /** Undefined if the user chooses no folder. */
  async exportAttachments(id: InvoiceId, indexes?: number[]): Promise<AttachmentExport | undefined> {
    const folder = await this.#api.pickFolder('Scegli dove esportare gli allegati');
    return folder === undefined ? undefined : this.#api.exportAttachments(id, indexes, folder);
  }

  /** Saves the page where the user says, in the view of now. */
  async exportHtml(id: InvoiceId, fileName: string): Promise<void> {
    const { view } = this;
    const path = await this.#api.pickSavePath(await this.#api.htmlName(fileName));
    if (path !== undefined) await this.#api.exportHtml(id, view, path);
  }

  setView(view: ViewRef): void {
    if (viewKey(view) === viewKey(this.view)) return;
    this.view = view;
    this.#save('view', JSON.stringify(view));
  }

  saveZoom(): void {
    this.#save('zoom', String(this.zoom));
  }

  #save(key: string, value: string): void {
    // Not worth a message: it is chosen again in a moment.
    this.#api.setSetting(key, value).catch(() => {});
  }
}
