// The types exchanged with the backend: the mirror of `src/backend/dto.rs`.

export type InvoiceId = { hash: string; body: number };

export type ViewRef = { kind: 'semplificata' } | { kind: 'completa' } | { kind: 'custom'; id: number };

export type Filter = {
  year?: number;
  month?: number;
  supplierId?: string;
  customerId?: string;
  flagged?: boolean;
  text?: string;
};

/** A month of a year, 1 to 12, and its invoices. */
export type MonthCount = { month: number; count: number };

export type Party = { name: string; vatId?: string; taxCode?: string };

export type Row = {
  id: InvoiceId;
  path: string;
  /** Of the attached file, if it is inside a message. */
  fileName: string;
  number: string;
  /** YYYY-MM-DD */
  date?: string;
  docType: string;
  docTypeTitle?: string;
  supplier: Party;
  customer: Party;
  causale?: string;
  attachments: number;
  bodyCount: number;
  signed: boolean;
  timestamped: boolean;
  fromPec: boolean;
  flagged: boolean;
  /** The name of the message that the file is attached to, which is then the file at `path`. */
  insideEmail?: string;
};

export type FacetKind = 'supplier' | 'customer';

export type Facet = { id: string; label: string; count: number };

export type ScanProgress = { done: number; total: number };

export type ScanReport = {
  added: number;
  updated: number;
  removed: number;
  unchanged: number;
  notInvoices: number;
  errors: number;
  interrupted: boolean;
};

export type Signature = {
  kind: string;
  subject?: string;
  issuer?: string;
  signingTime?: string;
  result: 'valida' | 'non valida' | 'non verificata';
  reason?: string;
};

export type Signatures = {
  signatures: Signature[];
  timestamps: { time?: string; policy?: string }[];
  notes: string[];
};

export type Attachment = {
  index: number;
  name: string;
  format?: string;
  /** Absent if the content cannot be read. */
  size?: number;
  preview: 'image' | 'pdf' | 'none';
  /** What the content is, if it is one of the kinds that are recognised. */
  kind?: string;
  /** Why it cannot be shown, in Italian. */
  problem?: string;
};

/** The content of an attachment; `name` can be that of a file, `mime` is told by the content. */
export type AttachmentData = { name: string; mime: string; bytes: Uint8Array<ArrayBuffer> };

export type AttachmentExport = {
  /** The paths of the new files. */
  written: string[];
  failed: { index: number; name: string; message: string }[];
};

export type Stylesheet = { id: number; name: string };

/** The message is in Italian and can be shown as it is. */
export type AppError = { code: string; message: string };

export type LibraryState = { folder?: string; folderProblem?: string; scanning: boolean };

export type ScanError = { path: string; message: string };

export type InvoicePage = { total: number; rows: Row[] };

/** What deleting would move to the trash, and what it would not. */
export type FileCount = {
  /** Those that would be moved, copies included. */
  files: number;
  /** All those of these files, chosen or not: `alsoGone` too. */
  invoices: number;
  /** How many of them are in more than one of the files. */
  copied: number;
  /** How many of the files are email messages. */
  emails: number;
  /**
   * How many of the invoices were not chosen, and go because they are in one of those messages
   * and in no other file.
   */
  alsoGone: number;
  /** The hashes whose files are not there any more: deleting takes their invoices off the list. */
  gone: string[];
  /** The hashes of which nothing can be moved: they stay. */
  stuck: string[];
};

/** The numbers of a `FileCount` that the user was shown and confirmed. */
export type Confirmation = Pick<FileCount, 'files' | 'invoices' | 'alsoGone'>;

export type DeleteReport = {
  /** Files moved to the trash. */
  trashed: number;
  /** The hashes whose invoices are not in the list any more. */
  removed: string[];
  /** Files that stay where they are. */
  failed: number;
  /** Why, in Italian. */
  reasons: string[];
};

export type AppInfo = { version: string; logPath: string; dataPath: string };

/** Stops listening to an event. */
export type Unlisten = () => void;

/** The invoices left out of the document, as they could not be prepared. */
export type PrintReport = { leftOut: number };

/** The commands and the events of the backend. A command that fails rejects with an `AppError`. */
export interface Api {
  /** Asks the user for a folder, with the dialog of the system; undefined if none is chosen. */
  pickFolder(title?: string): Promise<string | undefined>;
  /** Asks where to save an HTML file; the system asks before replacing one. */
  pickSavePath(defaultName: string): Promise<string | undefined>;
  /** Asks for a stylesheet file; undefined if none is chosen. */
  pickStylesheet(): Promise<string | undefined>;
  /** The name to propose for the export of an invoice file, safe for a file. */
  htmlName(fileName: string): Promise<string>;
  libraryState(): Promise<LibraryState>;
  /** Opens the index of the folder and starts a scan. */
  openFolder(path: string): Promise<void>;
  startScan(): Promise<void>;
  cancelScan(): Promise<void>;
  scanErrors(): Promise<ScanError[]>;
  listInvoices(filter: Filter, offset: number, limit: number): Promise<InvoicePage>;
  /** The filter counts, except for its year and month. */
  years(filter: Filter): Promise<number[]>;
  /** The filter counts, except for its month. */
  months(filter: Filter): Promise<MonthCount[]>;
  facets(kind: FacetKind, filter: Filter, search?: string): Promise<Facet[]>;
  setFlag(hash: string, flagged: boolean): Promise<void>;
  /** The HTML is only to be shown in an `<iframe sandbox="" srcdoc>`. */
  renderInvoice(id: InvoiceId, view: ViewRef): Promise<string>;
  signatures(hash: string): Promise<Signatures>;
  attachments(id: InvoiceId): Promise<Attachment[]>;
  attachmentData(id: InvoiceId, index: number): Promise<AttachmentData>;
  /** All the attachments if `indexes` is undefined, each as it is listed: expanded if compressed. */
  exportAttachments(id: InvoiceId, indexes: number[] | undefined, folder: string): Promise<AttachmentExport>;
  exportHtml(id: InvoiceId, view: ViewRef, path: string): Promise<void>;
  reveal(hash: string): Promise<void>;
  /** The files, copies included, that hold these invoices. */
  countFiles(hashes: string[]): Promise<FileCount>;
  /** Moves nothing, and fails with `conferma_superata`, if the numbers are not those `confirmed` any more. */
  deleteInvoices(hashes: string[], confirmed: Confirmation): Promise<DeleteReport>;
  printInvoices(ids: InvoiceId[], view: ViewRef): Promise<PrintReport>;
  stylesheets(): Promise<Stylesheet[]>;
  importStylesheet(path: string): Promise<Stylesheet>;
  removeStylesheet(id: number): Promise<void>;
  getSettings(): Promise<Record<string, string>>;
  setSetting(key: string, value: string): Promise<void>;
  resetSettings(): Promise<void>;
  appInfo(): Promise<AppInfo>;

  onScanProgress(handler: (progress: ScanProgress) => void): Promise<Unlisten>;
  onScanFinished(handler: (report: ScanReport) => void): Promise<Unlisten>;
  onLibraryChanged(handler: () => void): Promise<Unlisten>;
}
