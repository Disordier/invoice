// The only module that talks to the backend.

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';

import type {
  Api,
  AppError,
  AttachmentData,
  PecProgress,
  PecResult,
  ScanProgress,
  ScanReport,
} from './types';

/** The commands that the backend has: a new one is to be added here. */
const SERVED: ReadonlySet<string> = new Set([
  'app_info',
  'library_state',
  'open_folder',
  'start_scan',
  'cancel_scan',
  'scan_errors',
  'list_invoices',
  'years',
  'months',
  'facets',
  'set_flag',
  'render_invoice',
  'signatures',
  'attachments',
  'attachment_data',
  'export_attachments',
  'html_name',
  'export_html',
  'print_invoices',
  'reveal',
  'open_releases',
  'count_files',
  'delete_invoices',
  'stylesheets',
  'import_stylesheet',
  'remove_stylesheet',
  'get_settings',
  'set_setting',
  'reset_settings',
  'mailboxes',
  'save_mailbox',
  'delete_mailbox',
  'test_mailbox',
  'pec_state',
  'fetch_pec',
  'cancel_fetch',
  'refetch_all',
]);

function isAppError(error: unknown): error is AppError {
  return typeof error === 'object' && error !== null && 'code' in error && 'message' in error;
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!SERVED.has(command)) {
    throw { code: 'non_disponibile', message: 'Funzione non ancora disponibile.' } satisfies AppError;
  }
  return checked(command, invoke<T>(command, args));
}

/** Whatever goes wrong becomes an `AppError`. */
async function checked<T>(command: string, answer: Promise<T>): Promise<T> {
  try {
    return await answer;
  } catch (error) {
    if (isAppError(error)) throw error;
    // Tauri itself fails with a text, in English. It can quote the arguments.
    if (import.meta.env.DEV) {
      console.error(command, String(error).replace(/"(?:[^"\\]|\\.)*"/g, '"…"'));
    }
    throw { code: 'interno', message: 'Errore interno imprevisto.' } satisfies AppError;
  }
}

/** A line of JSON with the name and the type, then the bytes: see `AttachmentData` in `dto.rs`. */
function attachmentFrom(answer: ArrayBuffer): AttachmentData {
  const message = new Uint8Array(answer);
  const end = message.indexOf('\n'.charCodeAt(0));
  const { name, mime } = JSON.parse(new TextDecoder().decode(message.subarray(0, end)));
  return { name, mime, bytes: message.slice(end + 1) };
}

// The number of the last preview asked: the backend gives up the ones before. From
// the clock, so that it still grows if the interface is loaded again.
let previews = Date.now();

const tauri: Api = {
  pickFolder: async (title = 'Scegli la cartella delle fatture') => {
    return (await checked('dialog', open({ directory: true, title }))) ?? undefined;
  },
  pickSavePath: async (defaultName) => {
    const filters = [{ name: 'Pagina HTML', extensions: ['html'] }];
    const options = { title: 'Esporta HTML', defaultPath: defaultName, filters };
    return (await checked('dialog', save(options))) ?? undefined;
  },
  pickStylesheet: async () => {
    const filters = [{ name: 'Foglio di stile XSLT', extensions: ['xsl', 'xslt'] }];
    const options = { title: 'Scegli un foglio di stile', filters };
    return (await checked('dialog', open(options))) ?? undefined;
  },
  htmlName: (fileName) => call('html_name', { fileName }),
  libraryState: () => call('library_state'),
  openFolder: (path) => call('open_folder', { path }),
  startScan: () => call('start_scan'),
  cancelScan: () => call('cancel_scan'),
  scanErrors: () => call('scan_errors'),
  listInvoices: (filter, offset, limit) => call('list_invoices', { filter, offset, limit }),
  years: (filter) => call('years', { filter }),
  months: (filter) => call('months', { filter }),
  facets: (kind, filter, search) => call('facets', { kind, filter, search }),
  setFlag: (hash, flagged) => call('set_flag', { hash, flagged }),
  renderInvoice: (id, view) => call('render_invoice', { id, view, asked: ++previews }),
  signatures: (hash) => call('signatures', { hash }),
  attachments: (id) => call('attachments', { id }),
  attachmentData: async (id, index) => attachmentFrom(await call('attachment_data', { id, index })),
  exportAttachments: (id, indexes, folder) => call('export_attachments', { id, indexes, folder }),
  exportHtml: (id, view, path) => call('export_html', { id, view, path }),
  reveal: (hash) => call('reveal', { hash }),
  openReleases: () => call('open_releases'),
  countFiles: (hashes) => call('count_files', { hashes }),
  deleteInvoices: (hashes, confirmed) => call('delete_invoices', { hashes, confirmed }),
  printInvoices: (ids, view) => call('print_invoices', { ids, view }),
  stylesheets: () => call('stylesheets'),
  importStylesheet: (path) => call('import_stylesheet', { path }),
  removeStylesheet: (id) => call('remove_stylesheet', { id }),
  getSettings: () => call('get_settings'),
  setSetting: (key, value) => call('set_setting', { key, value }),
  resetSettings: () => call('reset_settings'),
  appInfo: () => call('app_info'),
  mailboxes: () => call('mailboxes'),
  saveMailbox: (mailbox) => call('save_mailbox', { mailbox }),
  deleteMailbox: (id) => call('delete_mailbox', { id }),
  testMailbox: (mailbox) => call('test_mailbox', { mailbox }),
  pecState: () => call('pec_state'),
  fetchPec: (mailboxId) => call('fetch_pec', { mailboxId }),
  cancelFetch: () => call('cancel_fetch'),
  refetchAll: (mailboxId) => call('refetch_all', { mailboxId }),

  onScanProgress: (handler) => listen<ScanProgress>('scan-progress', (event) => handler(event.payload)),
  onScanFinished: (handler) => listen<ScanReport>('scan-finished', (event) => handler(event.payload)),
  onLibraryChanged: (handler) => listen('library-changed', () => handler()),
  onPecProgress: (handler) => listen<PecProgress>('pec-progress', (event) => handler(event.payload)),
  onPecFinished: (handler) => listen<PecResult[]>('pec-finished', (event) => handler(event.payload)),
};

// The condition is resolved by the build, so the application does not contain the mock.
export const api: Api =
  import.meta.env.VITE_MOCK === '1' ? (await import('./mock')).mock : tauri;
