// A backend in memory, for the tests and for working on the interface in a
// browser (`VITE_MOCK=1`). Its invoices are invented, and the same at each run.
//
// What can go wrong is decided by a `MockControl`, read at each call:
// - `unreadable` holds the hashes of the files that cannot be read nor deleted.
//   The invoice ROTTA/2026 (`BROKEN_HASH`), among the first of the list, is
//   there from the start; adding another imitates a file lost after the list
//   was shown.
// - `folderProblem` is the message of a folder that cannot be opened, until
//   another one is. In the browser: `?folderProblem=<message>`.
// - `folder` is the folder that is open at the start; none if it is empty. In
//   the browser: `?folder=`.
// - `theme` is the setting at the start. In the browser: `?theme=dark`.
// - `scan: 'stuck'` is a scan that starts with the first question and stops half
//   way, until it is cancelled. In the browser: `?scan=stuck`.
// - `scanErrors` are the files not imported: every scan counts them.
// - `page: 'hostile'` makes every invoice a page that tries to run a script, to
//   load an image, to go elsewhere and to send a form. In the browser:
//   `?page=hostile`.
// - `mailboxes: 'none'` is a start without PEC mailboxes. Otherwise there are
//   two, and the server of the second refuses the password, as does any whose
//   name contains `errata`. In the browser: `?mailboxes=none`.
// - `pec: 'stuck'` is a download that stops half way, until it is cancelled. In
//   the browser: `?pec=stuck`.
// `mockControl` governs `mock`, the backend of the browser; a test makes its
// own with `createControl` and `createMock`.

import type {
  Api,
  AppError,
  Attachment,
  AttachmentData,
  FileCount,
  Filter,
  InvoiceId,
  Mailbox,
  MailboxInput,
  Party,
  PecProgress,
  PecResult,
  Row,
  ScanError,
  ScanProgress,
  ScanReport,
  Signatures,
  Stylesheet,
  ViewRef,
} from './types';

const INVOICES = 2000;
/** Files that a fake scan finds, and how it goes through them. */
const SCANNED = 2400;
const SCAN_STEPS = 20;
const STEP_MS = 100;

const DOC_TYPES: [code: string, title?: string][] = [
  ['TD01', 'Fattura'],
  ['TD01', 'Fattura'],
  ['TD01', 'Fattura'],
  ['TD01', 'Fattura'],
  ['TD24', 'Fattura differita'],
  ['TD04', 'Nota di credito'],
  ['TD06', 'Parcella'],
  ['TD17', "Integrazione/autofattura per acquisto servizi dall'estero"],
  ['TD99'],
];
const TRADES = ['Officine', 'Cartoleria', 'Trasporti', 'Studio', 'Forniture', 'Panificio', 'Edilizia', 'Tipografia'];
const NAMES = ['Esempio', 'Fittizia', 'Di Prova', 'Immaginaria', 'Inventata', 'Campione'];
const FORMS = ['S.r.l.', 'S.p.A.', 'S.n.c.', 'di Nessuno Mario'];
const CAUSALI = [
  'Fornitura di materiale di consumo',
  'Canone di manutenzione',
  'Consulenza del mese precedente',
  'Vendita di merce, consegna inclusa: il testo di questa causale è lungo per provare come viene tagliato',
];

/** A PNG image of 240 by 150, in three colours with a white band. */
const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAPAAAACWCAIAAABvmpKCAAACAElEQVR42u3dIRUAIBBEQTKh0cQhJyFIgoEOuOPmv40wfsvqLdX2zLU6ZqoVoIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKCBBhpooIEGGmiggQYaaKBDgj7SRwEtoCWgJaAloAW0BLQEtAS0BLSAloCWgJaAloAW0BLQEtAS0BLQAloCWgJaAloCWkBLQEtAS0BLQAtoCWgJaAloCWgBLQEtAS09gPZT6KfQ8SbQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAAw000EADDTTQQAMNNNBAR9wFQH6hHxkXXOkAAAAASUVORK5CYII=';
/** A ZIP with a file of text. */
const ZIP = 'UEsDBBQAAAAAAAAAIVz1Mvg9FQAAABUAAAAJAAAAcmlnaGUuY3N2Y29kaWNlO3F1YW50aXRhCkExOzMKUEsBAhQDFAAAAAAAAAAhXPUy+D0VAAAAFQAAAAkAAAAAAAAAAAAAAIABAAAAAHJpZ2hlLmNzdlBLBQYAAAAAAQABADcAAAA8AAAAAAA=';

/** mulberry32: a deterministic source of numbers in [0, 1). */
function random(seed: number): () => number {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function parties(): Party[] {
  const all: Party[] = TRADES.flatMap((trade, i) =>
    NAMES.map((name, j) => {
      const form = FORMS[(i + j) % FORMS.length];
      // No office has the code 999: these numbers are of nobody.
      const digits = String(i * NAMES.length + j).padStart(7, '0') + '9990';
      return { name: `${trade} ${name} ${form}`, vatId: `IT${digits}` };
    }),
  );
  // What makes a layout break.
  all.push(
    { name: `Consorzio ${'Esempio dal Nome Interminabile '.repeat(7)}`.slice(0, 200), vatId: 'IT00001009990' },
    { name: 'Bottega "Prova" & Figli <b>\\ L\'Esempio', vatId: 'IT00001019990' },
    { name: 'Esempio Maria', taxCode: 'XXXXXX00X00X000X' },
    { name: 'Sample Foreign Company' },
  );
  return all;
}

/** Identifies a party in the filters, as the engine does. */
function partyId(party: Party): string {
  return party.vatId ?? party.taxCode ?? party.name.toLowerCase();
}

/** The hash of the invoice whose file cannot be read. */
export const BROKEN_HASH = '0'.repeat(64);

export type MockControl = {
  folderProblem?: string;
  folder?: string;
  theme?: string;
  scan?: 'stuck';
  page?: 'hostile';
  scanErrors?: ScanError[];
  mailboxes?: 'none';
  pec?: 'stuck';
  unreadable: Set<string>;
};

const SCAN_ERRORS: ScanError[] = [
  { path: '2024/rovinata.xml', message: 'il file XML non è valido' },
  { path: 'PEC/vuota.xml.p7m', message: 'la busta della firma non è leggibile' },
];

const MAILBOXES: Mailbox[] = [
  {
    id: 1,
    name: 'Ditta Titolare',
    host: 'imaps.pec.example',
    port: 993,
    user: 'ditta@pec.example',
    folder: 'INBOX',
    active: true,
    hasPassword: true,
  },
  {
    id: 2,
    name: 'Studio di Prova',
    host: 'imaps.errata.example',
    port: 993,
    user: 'studio@errata.example',
    folder: 'INBOX',
    active: true,
    hasPassword: true,
  },
];
/** Messages of a fake download, and the new invoices in them. */
const FETCHED = 12;
const SAVED = 3;

/** `query` is that of the address of the page. */
export function createControl(query = ''): MockControl {
  const params = new URLSearchParams(query);
  return {
    folderProblem: params.get('folderProblem') || undefined,
    folder: params.get('folder') ?? undefined,
    theme: params.get('theme') ?? undefined,
    scan: params.get('scan') === 'stuck' ? 'stuck' : undefined,
    page: params.get('page') === 'hostile' ? 'hostile' : undefined,
    mailboxes: params.get('mailboxes') === 'none' ? 'none' : undefined,
    pec: params.get('pec') === 'stuck' ? 'stuck' : undefined,
    unreadable: new Set([BROKEN_HASH]),
  };
}

/** `message` is the path of the one that the file is attached to, instead of being in the folder. */
type File = { copies: number; signatures: number; message?: string };
type Library = { rows: Row[]; files: Map<string, File>; flagged: Set<string> };

function generate(): Library {
  const next = random(1);
  const below = (limit: number) => Math.floor(next() * limit);
  const pick = <T>(list: readonly T[]) => list[below(list.length)]!;
  const known = parties();
  // The owner of the folder is on one side of every invoice.
  const owner: Party = { name: 'Ditta Titolare Fittizia S.r.l.', vatId: 'IT00002009990' };

  const rows: Row[] = [];
  const files = new Map<string, File>();
  const flagged = new Set<string>();
  files.set(BROKEN_HASH, { copies: 1, signatures: 0 });
  rows.push({
    id: { hash: BROKEN_HASH, body: 0 },
    path: '2026/IT99999999999_ROTTA.xml',
    fileName: 'IT99999999999_ROTTA.xml',
    number: 'ROTTA/2026',
    date: '2026-12-27',
    docType: 'TD01',
    docTypeTitle: 'Fattura',
    supplier: known[0]!,
    customer: owner,
    causale: 'Il file di questa fattura non si può leggere',
    attachments: 2,
    bodyCount: 1,
    signed: false,
    timestamped: false,
    fromPec: false,
    flagged: false,
  });
  while (rows.length < INVOICES) {
    const index = files.size;
    const hash = Array.from({ length: 8 }, () => below(2 ** 32).toString(16).padStart(8, '0')).join('');
    const bodyCount = Math.min(below(50) === 0 ? 2 + below(4) : 1, INVOICES - rows.length);
    const year = 2022 + below(5);
    const month = String(1 + below(12)).padStart(2, '0');
    const [docType, docTypeTitle] = pick(DOC_TYPES);
    const other = pick(known);
    const received = below(4) > 0;
    const signed = below(3) === 0;
    const timestamped = signed && below(5) === 0;
    const fromPec = below(4) === 0;
    const extension = timestamped ? 'tsd' : signed ? 'xml.p7m' : 'xml';
    const fileName = `IT99999999999_${index.toString(36).toUpperCase().padStart(5, '0')}.${extension}`;
    files.set(hash, { copies: below(20) === 0 ? 2 : 1, signatures: signed ? 1 + below(2) : 0 });
    if (below(12) === 0) flagged.add(hash);

    for (let body = 0; body < bodyCount; body++) {
      const number = `${1 + below(900)}/${year}`;
      rows.push({
        id: { hash, body },
        path: `${fromPec ? 'PEC' : year}/${fileName}`,
        fileName,
        number,
        date: below(100) === 0 ? undefined : `${year}-${month}-${String(1 + below(28)).padStart(2, '0')}`,
        docType,
        docTypeTitle,
        supplier: received ? other : owner,
        customer: received ? owner : other,
        causale: below(3) === 0 ? undefined : pick(CAUSALI),
        attachments: below(4) === 0 ? 1 + below(4) : 0,
        bodyCount,
        signed,
        timestamped,
        fromPec,
        flagged: false,
      });
    }
  }
  // As the engine does: newest first, without a date last.
  const descending = (a = '', b = '') => b.localeCompare(a, 'it', { numeric: true });
  rows.sort((a, b) => descending(a.date, b.date) || descending(a.number, b.number));
  attach(rows, files);
  return { rows, files, flagged };
}

/** Puts some of the files, along the list, inside messages: two in one, then one alone. */
function attach(rows: Row[], files: Map<string, File>): void {
  const hashes = [...new Set(rows.map((row) => row.id.hash))];
  hashes.forEach((hash, i) => {
    const place = i % 12;
    if (hash === BROKEN_HASH || ![4, 6, 8].includes(place)) return;
    const number = Math.floor(i / 12) + 1;
    const message = `Posta/${place === 8 ? `Inoltro ${number}.msg` : `Fatture del mese ${number}.eml`}`;
    files.set(hash, { ...files.get(hash)!, copies: 1, message });
  });
  for (const row of rows) {
    const { message } = files.get(row.id.hash)!;
    if (message === undefined) continue;
    row.path = message;
    row.insideEmail = message.replace(/^.*\//, '');
  }
}

function words(text = ''): string[] {
  return text.toLowerCase().split(/\s+/).filter(Boolean);
}

function escape(text: string): string {
  return text.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
}

/** `bits` as a text of bytes. */
function packed(bits: string): string {
  const bytes = bits.match(/.{1,8}/g)!.map((byte) => Number.parseInt(byte.padEnd(8, '0'), 2));
  return String.fromCharCode(...bytes);
}

/**
 * A PDF of two pages of text. On the second there is also a black square, coded as scanners do
 * (CCITT group 4), which only a decoder of pdf.js can draw.
 */
function pdf(): string {
  // A first line all black, in horizontal mode, then 63 like the one above.
  const black = packed(`001${'00110101'}${'0000001111'}${'0000110111'}${'11'.repeat(63)}${'000000000001'.repeat(2)}`);
  const text = (content: string) => `BT /F1 24 Tf 72 720 Td (${content}) Tj ET`;
  const stream = (dictionary: string, content: string) =>
    `<< ${dictionary}/Length ${content.length} >>\nstream\n${content}\nendstream`;
  const page = (content: number) =>
    `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents ${content} 0 R /Resources << /Font << /F1 7 0 R /F2 9 0 R >> /XObject << /Q 8 0 R >> >> >>`;
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>',
    page(5),
    page(6),
    stream('', `${text('Allegato di prova, pagina 1')} BT /F2 24 Tf 72 670 Td (Un carattere con le grazie) Tj ET`),
    stream('', `${text('Allegato di prova, pagina 2')} q 300 0 0 300 147 300 cm /Q Do Q`),
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
    stream(
      '/Type /XObject /Subtype /Image /Width 64 /Height 64 /ColorSpace /DeviceGray /BitsPerComponent 1 ' +
        '/Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 64 /Rows 64 >> ',
      black,
    ),
    // Like the other, not in the document: whoever draws it must have it.
    '<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >>',
  ];
  let file = '%PDF-1.4\n';
  const offsets = objects.map((object, i) => {
    const offset = file.length;
    file += `${i + 1} 0 obj\n${object}\nendobj\n`;
    return `${String(offset).padStart(10, '0')} 00000 n \n`;
  });
  const start = file.length;
  const size = objects.length + 1;
  file += `xref\n0 ${size}\n0000000000 65535 f \n${offsets.join('')}`;
  return `${file}trailer\n<< /Size ${size} /Root 1 0 R >>\nstartxref\n${start}\n%%EOF\n`;
}

/** The content is a text of bytes, as `atob` gives. */
const ATTACHMENTS: { info: Omit<Attachment, 'index' | 'size'>; mime: string; content: string }[] = [
  { info: { name: 'documento.pdf', format: 'PDF', preview: 'pdf' }, mime: 'application/pdf', content: pdf() },
  { info: { name: 'immagine.png', format: 'PNG', preview: 'image' }, mime: 'image/png', content: atob(PNG) },
  { info: { name: 'archivio.zip', format: 'ZIP', preview: 'none' }, mime: 'application/octet-stream', content: atob(ZIP) },
  // It only says to be a PDF.
  {
    info: { name: 'scansione.pdf', format: 'PDF', preview: 'none' },
    mime: 'application/octet-stream',
    content: 'questo non e un PDF\n',
  },
];

function notFound(): AppError {
  return { code: 'non_trovata', message: 'La fattura non è più nella cartella.' };
}

function unreadable(): AppError {
  return { code: 'file', message: 'Accesso al file o alla cartella negato.' };
}

function invalidMailbox(message: string): AppError {
  return { code: 'casella_non_valida', message };
}

const validPort = (port: number) => port >= 1 && port <= 65535;

/** What is not seen, or changes how the text around it is shown: `is_control_or_bidi` of the engine. */
const UNSEEN = /[\p{Cc}\u00ad\u061c\u200b-\u200f\u2028-\u202f\u2060-\u2069\ufeff\u{e0000}-\u{e007f}]/u;
const DEVICE = /^(con|prn|aux|nul|conin\$|conout\$|(com|lpt)[1-9¹²³]) *(\.|$)/i;

/** Whether the engine would leave this name as it is for a folder: see its `safe_file_name`. */
function isFolderName(name: string): boolean {
  return !(
    UNSEEN.test(name) ||
    /[/\\<>:"|?*\u3164]|\.\.| {2}|^[. ]|[. ]$/.test(name) ||
    /[^\S ]/.test(name) ||
    DEVICE.test(name)
  );
}

/** The rules of the store of the engine, in its order. */
function checkFields({ name, host, port, user, folder }: MailboxInput): void {
  const blank = (text: string) => !text.trim() || UNSEEN.test(text);
  if (!name.trim()) throw invalidMailbox('Manca il nome della casella.');
  if ([...name].length > 60) throw invalidMailbox('Il nome della casella supera i 60 caratteri.');
  if (!isFolderName(name)) throw invalidMailbox('Il nome della casella non può essere il nome di una cartella.');
  if (blank(host) || /[\s/]/.test(host)) throw invalidMailbox('Il server non è valido.');
  if (!validPort(port)) throw invalidMailbox('La porta non è valida.');
  if (blank(user)) throw invalidMailbox("L'utente non è valido.");
  if (blank(folder)) throw invalidMailbox('La cartella della casella non è valida.');
}

/** Most invoices of one printing. */
const MAX_PRINTED = 200;

/** A backend with a state of its own. */
export function createMock(control: MockControl = createControl()): Api {
  const { rows: generated, files, flagged } = generate();
  let all = generated;
  let settings: Record<string, string> = {};
  const folder = control.folder ?? '/home/prova/Fatture';
  if (folder) settings.folder = folder;
  if (control.theme) settings.theme = control.theme;
  let stylesheets: Stylesheet[] = [{ id: 1, name: 'Foglio di prova' }];
  let lastStylesheet = 1;
  let scan: ReturnType<typeof setInterval> | undefined;
  let scanned = 0;
  let asked = false;

  let mailboxes = control.mailboxes === 'none' ? [] : [...MAILBOXES];
  let lastMailbox = mailboxes.length;
  /** `timer` is undefined while the scan before the download goes on. */
  let run: { mailboxes: Mailbox[]; results: PecResult[]; timer?: ReturnType<typeof setInterval> } | undefined;
  let lastResults: PecResult[] = [];

  const onProgress = new Set<(progress: ScanProgress) => void>();
  const onFinished = new Set<(report: ScanReport) => void>();
  const onChanged = new Set<() => void>();
  const onPecProgress = new Set<(progress: PecProgress) => void>();
  const onPecFinished = new Set<(results: PecResult[]) => void>();

  function subscribe<T>(handlers: Set<T>, handler: T): Promise<() => void> {
    handlers.add(handler);
    return Promise.resolve(() => void handlers.delete(handler));
  }

  /** The invoices, if there is a folder to take them from. */
  function available(): Row[] {
    return settings.folder === undefined || control.folderProblem ? [] : all;
  }

  function select(filter: Filter): Row[] {
    const wanted = words(filter.text);
    return available().filter((row) => {
      const { supplier, customer, date } = row;
      if (filter.year !== undefined && date?.slice(0, 4) !== String(filter.year)) return false;
      if (filter.month !== undefined && Number(date?.slice(5, 7)) !== filter.month) return false;
      if (filter.supplierId !== undefined && partyId(supplier) !== filter.supplierId) return false;
      if (filter.customerId !== undefined && partyId(customer) !== filter.customerId) return false;
      if (filter.flagged !== undefined && flagged.has(row.id.hash) !== filter.flagged) return false;
      if (wanted.length === 0) return true;
      const parties = [supplier, customer].flatMap((p) => [p.name, p.vatId, p.taxCode]);
      const text = [row.number, row.causale, ...parties].join('\n').toLowerCase();
      return wanted.every((word) => text.includes(word));
    });
  }

  function find(id: InvoiceId): Row {
    const row = available().find((row) => row.id.hash === id.hash && row.id.body === id.body);
    if (!row) throw notFound();
    return row;
  }

  /** Like `find`, for what needs the file and not only the index. */
  function read(id: InvoiceId): Row {
    const row = find(id);
    if (control.unreadable.has(id.hash)) throw unreadable();
    return row;
  }

  function attachmentsOf(id: InvoiceId): Attachment[] {
    return ATTACHMENTS.slice(0, read(id).attachments).map(({ info, content }, index) => ({
      ...info,
      index,
      size: content.length,
    }));
  }

  const notImported = () => control.scanErrors ?? SCAN_ERRORS;

  function startScan() {
    if (settings.folder === undefined || control.folderProblem) {
      const message = control.folderProblem ?? 'Nessuna cartella aperta.';
      throw { code: 'cartella', message } satisfies AppError;
    }
    if (scan !== undefined) return;
    scanned = 0;
    scan = setInterval(() => {
      if (control.scan === 'stuck' && scanned >= SCANNED / 2) return;
      scanned += SCANNED / SCAN_STEPS;
      for (const handler of onProgress) handler({ done: scanned, total: SCANNED });
      if (scanned >= SCANNED) endScan(false);
    }, STEP_MS);
  }

  function endScan(interrupted: boolean) {
    if (scan === undefined) return;
    clearInterval(scan);
    scan = undefined;
    const report = { added: 0, updated: 0, removed: 0, unchanged: scanned, notInvoices: 0, errors: notImported().length, interrupted };
    for (const handler of onFinished) handler(report);
    for (const handler of onChanged) handler();
    if (!run || run.timer !== undefined) return;
    if (interrupted) {
      const problem = "Non è stato possibile aggiornare l'elenco delle fatture: non è stato scaricato nulla.";
      endFetch({ problem });
    } else {
      download(run);
    }
  }

  function findMailbox(id: number | undefined): Mailbox {
    const mailbox = mailboxes.find((mailbox) => mailbox.id === id);
    if (!mailbox) throw { code: 'casella_assente', message: 'La casella non esiste più.' } satisfies AppError;
    return mailbox;
  }

  function checkIdle() {
    if (!run) return;
    const message = 'È in corso uno scaricamento dalle caselle PEC: attendere che finisca o annullarlo, poi riprovare.';
    throw { code: 'pec_in_corso', message } satisfies AppError;
  }

  /** Without a password, that of the mailbox is used: only with the same server and user. */
  function checkSameServer({ id, host, port, user }: MailboxInput) {
    const saved = findMailbox(id);
    if (saved.host === host && saved.port === port && saved.user === user) return;
    throw invalidMailbox('Server o utente sono cambiati: inserisci di nuovo la password.');
  }

  /** Why the server of a mailbox gives nothing. */
  function refusal({ host }: { host: string }): AppError | undefined {
    if (!host.includes('errata')) return undefined;
    return { code: 'pec_accesso', message: "Il server della casella ha rifiutato l'utente o la password." };
  }

  function startFetch(chosen: Mailbox[]) {
    if (settings.folder === undefined || control.folderProblem) {
      throw { code: 'nessuna_cartella', message: control.folderProblem ?? 'Nessuna cartella aperta.' } satisfies AppError;
    }
    run = { mailboxes: chosen, results: [] };
    if (chosen.length === 0) endFetch();
    // Its end starts the download.
    else startScan();
  }

  function download(current: NonNullable<typeof run>) {
    let done = 0;
    current.timer = setInterval(() => {
      if (control.pec === 'stuck' && done >= FETCHED / 2) return;
      const mailbox = current.mailboxes[current.results.length]!;
      const problem = refusal(mailbox)?.message;
      if (!problem) {
        done++;
        for (const handler of onPecProgress) handler({ mailboxId: mailbox.id, done, total: FETCHED });
        if (done < FETCHED) return;
      }
      done = 0;
      current.results.push(resultOf(mailbox, problem ? { problem } : { saved: SAVED, skipped: FETCHED - SAVED }));
      if (current.results.length < current.mailboxes.length) return;
      endFetch();
      startScan();
    }, STEP_MS);
  }

  function resultOf({ id, name }: Mailbox, outcome: Partial<PecResult>): PecResult {
    return { mailboxId: id, name, saved: 0, alreadyThere: 0, skipped: 0, interrupted: false, ...outcome };
  }

  /** The mailboxes not reached all have this `outcome`. */
  function endFetch(outcome: Partial<PecResult> = {}) {
    if (!run) return;
    clearInterval(run.timer);
    const left = run.mailboxes.slice(run.results.length);
    lastResults = [...run.results, ...left.map((mailbox) => resultOf(mailbox, outcome))];
    run = undefined;
    for (const handler of onPecFinished) handler(lastResults);
  }

  const copiesOf = (hash: string) => files.get(hash)?.copies ?? 0;

  /** What goes with these invoices: a message is one file, with all that is in it. */
  function leaving(hashes: string[]) {
    const movable = new Set(hashes.filter((hash) => !control.unreadable.has(hash)));
    const messages = new Set([...movable].flatMap((hash) => files.get(hash)?.message ?? []));
    const inMessages = [...files].filter(([, { message }]) => message !== undefined && messages.has(message));
    const loose = [...movable].filter((hash) => files.get(hash)?.message === undefined);
    return {
      movable,
      files: loose.reduce((sum, hash) => sum + copiesOf(hash), messages.size),
      emails: messages.size,
      others: new Set(inMessages.map(([hash]) => hash).filter((hash) => !movable.has(hash))),
    };
  }

  function countFiles(hashes: string[]): FileCount {
    const { movable, files, emails, others } = leaving(hashes);
    const invoicesOf = (wanted: Set<string>) => available().filter((row) => wanted.has(row.id.hash));
    const chosen = invoicesOf(movable);
    const alsoGone = invoicesOf(others).length;
    return {
      files,
      invoices: chosen.length + alsoGone,
      copied: chosen.filter((row) => copiesOf(row.id.hash) > 1).length,
      emails,
      alsoGone,
      gone: [],
      stuck: [...new Set(hashes)].filter((hash) => control.unreadable.has(hash)),
    };
  }

  // Async, so that what they throw is a rejection.
  return {
    pickFolder: async () => '/home/prova/Altre fatture',
    pickSavePath: async (defaultName) => `/home/prova/${defaultName}`,
    pickStylesheet: async () => '/home/prova/Ministeriale.xsl',
    htmlName: async (fileName) => `${fileName || 'fattura'}.html`,
    libraryState: async () => {
      if (control.scan === 'stuck' && !asked && settings.folder !== undefined) startScan();
      asked = true;
      return {
        folder: settings.folder,
        folderProblem: control.folderProblem,
        scanning: scan !== undefined,
      };
    },
    openFolder: async (path) => {
      settings.folder = path;
      control.folderProblem = undefined;
      endScan(true);
      startScan();
    },
    startScan: async () => startScan(),
    cancelScan: async () => endScan(true),
    scanErrors: async () => [...notImported()],
    listInvoices: async (filter, offset, limit) => {
      const selected = select(filter);
      const page = selected.slice(offset, offset + limit);
      return {
        total: selected.length,
        rows: page.map((row) => ({ ...row, flagged: flagged.has(row.id.hash) })),
      };
    },
    years: async (filter) => {
      const others = { ...filter, year: undefined, month: undefined };
      const years = new Set(select(others).flatMap(({ date }) => (date ? [Number(date.slice(0, 4))] : [])));
      return [...years].sort((a, b) => b - a);
    },
    months: async (filter) => {
      const counts = new Map<number, number>();
      for (const { date } of select({ ...filter, month: undefined })) {
        if (date) counts.set(Number(date.slice(5, 7)), (counts.get(Number(date.slice(5, 7))) ?? 0) + 1);
      }
      return [...counts].sort(([a], [b]) => a - b).map(([month, count]) => ({ month, count }));
    },
    facets: async (kind, filter, search) => {
      // The choice already made does not narrow its own list.
      const others = { ...filter, [`${kind}Id`]: undefined };
      const facets = new Map<string, { id: string; label: string; count: number }>();
      for (const row of select(others)) {
        const id = partyId(row[kind]);
        const facet = facets.get(id) ?? { id, label: row[kind].name, count: 0 };
        facet.count++;
        facets.set(id, facet);
      }
      const wanted = words(search);
      return [...facets.values()]
        .filter(({ id, label }) => wanted.every((word) => `${label}\n${id}`.toLowerCase().includes(word)))
        .sort((a, b) => a.label.localeCompare(b.label, 'it'));
    },
    setFlag: async (hash, flag) => {
      if (flag) flagged.add(hash);
      else flagged.delete(hash);
      // The backend too tells it to whoever asked.
      for (const handler of onChanged) handler();
    },
    renderInvoice: async (id, view) => {
      const row = read(id);
      return control.page === 'hostile' ? HOSTILE : html(row, view);
    },
    signatures: async (hash) => {
      const file = files.get(hash);
      if (!file) throw notFound();
      const { timestamped } = read({ hash, body: 0 });
      return signaturesOf(file, timestamped);
    },
    attachments: async (id) => attachmentsOf(id),
    attachmentData: async (id, index): Promise<AttachmentData> => {
      const attachment = attachmentsOf(id)[index];
      const data = ATTACHMENTS[index];
      if (!attachment || !data) throw { code: 'allegato_assente', message: "L'allegato non esiste." } satisfies AppError;
      // A buffer for each answer: whoever takes it may hand it over to a worker.
      const bytes = Uint8Array.from(data.content, (c) => c.charCodeAt(0));
      return { name: attachment.name, mime: data.mime, bytes };
    },
    exportAttachments: async (id, indexes, folder) => ({
      written: attachmentsOf(id)
        .filter(({ index }) => indexes?.includes(index) ?? true)
        .map(({ name }) => `${folder}/${name}`),
      failed: [],
    }),
    exportHtml: async (id) => void read(id),
    reveal: async (hash) => void find({ hash, body: 0 }),
    openReleases: async () => {},
    countFiles: async (hashes) => countFiles(hashes),
    deleteInvoices: async (hashes, confirmed) => {
      const now = countFiles(hashes);
      const same = (['files', 'invoices', 'alsoGone'] as const).every((name) => now[name] === confirmed[name]);
      if (!same) {
        const message = 'Nel frattempo i file delle fatture sono cambiati: controlla i nuovi numeri e conferma di nuovo.';
        throw { code: 'conferma_superata', message } satisfies AppError;
      }
      const { movable, files: trashed, others } = leaving(hashes);
      const removed = [...movable, ...others];
      const stay = [...new Set(hashes)].filter((hash) => !removed.includes(hash));
      const failed = stay.reduce((sum, hash) => sum + copiesOf(hash), 0);
      for (const hash of removed) files.delete(hash);
      all = all.filter((row) => files.has(row.id.hash));
      for (const handler of onChanged) handler();
      const reasons = failed > 0 ? ['Impossibile leggere il file: non è stato spostato nel cestino.'] : [];
      return { trashed, removed, failed, reasons };
    },
    // Nothing is printed: only what the backend would answer.
    printInvoices: async (ids) => {
      if (ids.length > MAX_PRINTED) {
        const message = `Si possono stampare al massimo ${MAX_PRINTED} fatture per volta.`;
        throw { code: 'troppe', message } satisfies AppError;
      }
      let leftOut = 0;
      let problem: unknown;
      for (const id of ids) {
        try {
          read(id);
        } catch (error) {
          leftOut++;
          problem = error;
        }
      }
      // With nothing to print there is no document.
      if (leftOut === ids.length && problem) throw problem;
      return { leftOut };
    },
    stylesheets: async () => [...stylesheets],
    importStylesheet: async (path) => {
      const name = path.replace(/^.*[/\\]/, '').replace(/\.xslt?$/i, '');
      if (stylesheets.some((stylesheet) => stylesheet.name === name)) {
        const message = `Il foglio di stile è già importato con il nome «${name}».`;
        throw { code: 'foglio_gia_importato', message } satisfies AppError;
      }
      const stylesheet = { id: ++lastStylesheet, name };
      stylesheets.push(stylesheet);
      return stylesheet;
    },
    removeStylesheet: async (id) => {
      stylesheets = stylesheets.filter((stylesheet) => stylesheet.id !== id);
      if (settings.view === JSON.stringify({ kind: 'custom', id })) delete settings.view;
    },
    getSettings: async () => ({ ...settings }),
    setSetting: async (key, value) => {
      settings[key] = value;
    },
    resetSettings: async () => {
      settings = {};
      control.folderProblem = undefined;
      endFetch({ interrupted: true });
      endScan(true);
      mailboxes = [];
      lastResults = [];
      for (const handler of onChanged) handler();
      return {};
    },
    appInfo: async () => ({
      version: '0.0.0-prova',
      logPath: '/home/prova/.local/share/invoice/invoice.log',
      dataPath: '/home/prova/.local/share/invoice',
    }),
    mailboxes: async () => [...mailboxes].sort((a, b) => a.name.localeCompare(b.name, 'it')),
    saveMailbox: async (input) => {
      const { password, id, ...fields } = input;
      if (id !== undefined) checkIdle();
      if (id !== undefined && !password) checkSameServer(input);
      checkFields(input);
      const saved = id === undefined ? undefined : findMailbox(id);
      const name = fields.name.toLowerCase();
      const taken = mailboxes.find((other) => other.id !== id && other.name.toLowerCase() === name);
      if (taken) {
        const message = `Esiste già una casella con il nome «${taken.name}».`;
        throw { code: 'casella_doppia', message } satisfies AppError;
      }
      const hasPassword = password ? true : (saved?.hasPassword ?? false);
      const mailbox = { ...fields, id: id ?? ++lastMailbox, hasPassword };
      mailboxes = [...mailboxes.filter((other) => other.id !== id), mailbox];
      return mailbox;
    },
    deleteMailbox: async (id) => {
      checkIdle();
      mailboxes = mailboxes.filter((mailbox) => mailbox.id !== id);
      lastResults = lastResults.filter((result) => result.mailboxId !== id);
      return {};
    },
    testMailbox: async (input) => {
      if (!validPort(input.port)) throw invalidMailbox('La porta non è valida.');
      if (!input.password) {
        const missing = 'Manca la password della casella.';
        if (input.id === undefined) throw invalidMailbox(missing);
        checkSameServer(input);
        if (!findMailbox(input.id).hasPassword) throw { code: 'pec_accesso', message: missing } satisfies AppError;
      }
      const refused = refusal(input);
      if (refused) throw refused;
      return { messages: 128 };
    },
    pecState: async () => ({ fetching: run !== undefined, lastResults }),
    fetchPec: async (id) => {
      if (run) return;
      startFetch(id === undefined ? mailboxes.filter(({ active }) => active) : [findMailbox(id)]);
    },
    cancelFetch: async () => endFetch({ interrupted: true }),
    refetchAll: async (id) => {
      checkIdle();
      startFetch([findMailbox(id)]);
    },

    onScanProgress: (handler) => subscribe(onProgress, handler),
    onScanFinished: (handler) => subscribe(onFinished, handler),
    onLibraryChanged: (handler) => subscribe(onChanged, handler),
    onPecProgress: (handler) => subscribe(onPecProgress, handler),
    onPecFinished: (handler) => subscribe(onPecFinished, handler),
  };
}

/**
 * What the engine would clean, as if it had not. Nobody listens at this address.
 * The hints of `<link>` are followed in spite of the frame: this page is not one
 * to see that nothing is asked of the network.
 */
const HOSTILE = `<!DOCTYPE html><html><head><title>Ostile</title>
<script>document.title='X'; try { top.document.title='X' } catch {} fetch('http://127.0.0.1:9/fetch')</script>
<meta http-equiv="refresh" content="0;url=http://127.0.0.1:9/refresh">
<link rel="stylesheet" href="http://127.0.0.1:9/style.css">
<link rel="prerender" href="http://127.0.0.1:9/prerender">
<link rel="preconnect" href="http://127.0.0.1:9">
<link rel="dns-prefetch" href="http://127.0.0.1:9"></head>
<body onload="document.title='X'"><h1>Pagina ostile</h1>
<img src="http://127.0.0.1:9/x" onerror="document.title='X'" alt="immagine">
<p><a href="http://127.0.0.1:9/link">collegamento</a></p>
<p><a href="http://127.0.0.1:9/top" target="_top">collegamento in alto</a></p>
<p><a href="http://127.0.0.1:9/blank" target="_blank">collegamento in una finestra</a></p>
<p><a href="javascript:document.title='X'">collegamento con script</a></p>
<form action="http://127.0.0.1:9/form"><button>invia</button></form>
<iframe src="http://127.0.0.1:9/frame"></iframe>
<iframe srcdoc="<link rel='preconnect' href='http://127.0.0.1:9'><p>pagina interna</p>"></iframe></body></html>`;

function html(row: Row, view: ViewRef): string {
  const lines = [
    ['Vista', view.kind],
    ['Documento', `${row.docTypeTitle ?? row.docType} n. ${row.number} del ${row.date ?? '-'}`],
    ['Cedente', `${row.supplier.name} ${partyId(row.supplier)}`],
    ['Cessionario', `${row.customer.name} ${partyId(row.customer)}`],
    ['Causale', row.causale ?? '-'],
  ];
  const cells = lines.map(([name, value]) => `<tr><th>${name}</th><td>${escape(value!)}</td></tr>`);
  return `<!DOCTYPE html><html lang="it"><head><meta charset="utf-8"><title>Fattura</title>
<style>body{font-family:sans-serif;margin:2rem}th{text-align:left;padding-right:1rem}</style></head>
<body><h1>Fattura di prova</h1><table>${cells.join('')}</table></body></html>`;
}

function signaturesOf(file: File, timestamped: boolean): Signatures {
  const all: Signatures['signatures'] = [
    {
      kind: 'CAdES',
      subject: 'Esempio Maria',
      issuer: 'Autorità di Certificazione di Prova',
      signingTime: '2026-03-02T10:15:00Z',
      result: 'valida',
    },
    { kind: 'CAdES', subject: 'Prova Luigi', result: 'non valida', reason: 'il documento è stato modificato' },
  ];
  return {
    signatures: all.slice(0, file.signatures),
    timestamps: timestamped ? [{ time: '2026-03-02T10:16:00Z', policy: '1.2.3.4' }] : [],
    notes: file.signatures > 0 ? ['La catena di certificati non viene verificata.'] : [],
  };
}

export const mockControl = createControl(globalThis.location?.search);
export const mock: Api = createMock(mockControl);
