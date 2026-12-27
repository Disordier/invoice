import { afterEach, expect, test, vi } from 'vitest';

import { api } from './api';
import { BROKEN_HASH, createControl, createMock, mock } from './mock';
import type { MailboxInput, PecProgress, PecResult, Row, ScanProgress, ScanReport } from './types';

const { invoke, listen, open, save } = vi.hoisted(() => ({
  invoke: vi.fn(),
  listen: vi.fn(),
  open: vi.fn(),
  save: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open, save }));

afterEach(() => {
  invoke.mockReset();
  vi.useRealTimers();
  vi.unstubAllEnvs();
  vi.restoreAllMocks();
});

test('the commands of the settings are served', async () => {
  invoke.mockResolvedValue(undefined);
  await api.importStylesheet('/x.xsl');
  await api.removeStylesheet(3);
  await api.resetSettings();
  expect(invoke.mock.calls).toEqual([
    ['import_stylesheet', { path: '/x.xsl' }],
    ['remove_stylesheet', { id: 3 }],
    ['reset_settings', undefined],
  ]);
});

const MAILBOX: MailboxInput = {
  name: 'Nuova',
  host: 'imaps.pec.example',
  port: 993,
  user: 'nuova@pec.example',
  folder: 'INBOX',
  active: true,
};

test('the commands and the events of the mailboxes', async () => {
  invoke.mockResolvedValue(undefined);
  const mailbox = { ...MAILBOX, id: 4, password: 'segreta' };
  await api.mailboxes();
  await api.saveMailbox(mailbox);
  await api.testMailbox(mailbox);
  await api.deleteMailbox(4);
  await api.pecState();
  await api.fetchPec();
  await api.fetchPec(4);
  await api.cancelFetch();
  await api.refetchAll(4);
  expect(invoke.mock.calls).toEqual([
    ['mailboxes', undefined],
    ['save_mailbox', { mailbox }],
    ['test_mailbox', { mailbox }],
    ['delete_mailbox', { id: 4 }],
    ['pec_state', undefined],
    ['fetch_pec', { mailboxId: undefined }],
    ['fetch_pec', { mailboxId: 4 }],
    ['cancel_fetch', undefined],
    ['refetch_all', { mailboxId: 4 }],
  ]);

  const heard: unknown[] = [];
  await api.onPecProgress((progress) => heard.push(progress));
  await api.onPecFinished((results) => heard.push(results));
  expect(listen.mock.calls.map(([name]) => name)).toEqual(['pec-progress', 'pec-finished']);
  for (const [name, handler] of listen.mock.calls) handler({ payload: name });
  expect(heard).toEqual(['pec-progress', 'pec-finished']);
});

test('the stylesheet is asked with the dialog of the system', async () => {
  open.mockResolvedValueOnce('/home/prova/foglio.xsl');
  expect(await api.pickStylesheet()).toBe('/home/prova/foglio.xsl');
  expect(open).toHaveBeenLastCalledWith({
    title: 'Scegli un foglio di stile',
    filters: [{ name: 'Foglio di stile XSLT', extensions: ['xsl', 'xslt'] }],
  });
  open.mockResolvedValueOnce(null);
  expect(await api.pickStylesheet()).toBeUndefined();
});

test('a command that the backend has is called', async () => {
  const info = { version: '1', logPath: 'l', dataPath: 'd' };
  invoke.mockResolvedValueOnce(info);
  expect(await api.appInfo()).toEqual(info);
  expect(invoke).toHaveBeenCalledWith('app_info', undefined);

  const id = { hash: 'h', body: 1 };
  const view = { kind: 'custom', id: 3 } as const;
  invoke.mockResolvedValue('');
  await Promise.all([
    api.renderInvoice(id, view),
    api.signatures('h'),
    api.stylesheets(),
    api.getSettings(),
    api.setSetting('zoom', '120'),
  ]);
  expect(invoke.mock.calls.slice(1)).toEqual([
    ['render_invoice', { id, view, asked: expect.any(Number) }],
    ['signatures', { hash: 'h' }],
    ['stylesheets', undefined],
    ['get_settings', undefined],
    ['set_setting', { key: 'zoom', value: '120' }],
  ]);
});

test('each preview has a higher number than the one before', async () => {
  const id = { hash: 'h', body: 1 };
  invoke.mockResolvedValue('');
  for (let i = 0; i < 3; i++) await api.renderInvoice(id, { kind: 'completa' });
  const numbers = invoke.mock.calls.map(([, args]) => (args as { asked: number }).asked);
  expect(new Set(numbers).size).toBe(3);
  expect(numbers).toEqual([...numbers].sort((a, b) => a - b));
});

test('the content of an attachment comes as bytes after a line of JSON', async () => {
  const id = { hash: 'h', body: 1 };
  const head = new TextEncoder().encode('{"name":"a.png","mime":"image/png"}\n');
  invoke.mockResolvedValueOnce(new Uint8Array([...head, 1, 10, 2]).buffer);
  const data = await api.attachmentData(id, 2);
  expect(invoke).toHaveBeenLastCalledWith('attachment_data', { id, index: 2 });
  expect(data).toEqual({ name: 'a.png', mime: 'image/png', bytes: new Uint8Array([1, 10, 2]) });
  // A buffer of its own: who reads it may hand it over to a worker.
  expect(data.bytes.buffer.byteLength).toBe(3);

  invoke.mockRejectedValueOnce({ code: 'troppo_grande', message: 'Troppo grande.' });
  await expect(api.attachmentData(id, 0)).rejects.toMatchObject({ code: 'troppo_grande' });

  invoke.mockResolvedValue([]);
  await api.attachments(id);
  expect(invoke).toHaveBeenLastCalledWith('attachments', { id });
  await api.exportAttachments(id, [1], '/cartella');
  expect(invoke).toHaveBeenLastCalledWith('export_attachments', { id, indexes: [1], folder: '/cartella' });
});

test('every failure is an AppError', async () => {
  const log = vi.spyOn(console, 'error').mockImplementation(() => {});
  const error = { code: 'file', message: 'Il file o la cartella non esiste.' };
  invoke.mockRejectedValueOnce(error);
  await expect(api.appInfo()).rejects.toEqual(error);
  expect(log).not.toHaveBeenCalled();

  // A developer sees the errors of Tauri, without the values that they quote.
  const invalid = 'invalid type: string "SEG\\"RETO", expected u32';
  invoke.mockRejectedValueOnce(invalid);
  await expect(api.appInfo()).rejects.toMatchObject({ code: 'interno' });
  expect(log).toHaveBeenCalledWith('app_info', 'invalid type: string "…", expected u32');

  log.mockClear();
  vi.stubEnv('DEV', false);
  invoke.mockRejectedValueOnce(invalid);
  await expect(api.appInfo()).rejects.toMatchObject({ code: 'interno' });
  expect(log).not.toHaveBeenCalled();
});

test('the folder is asked with the dialog of the system', async () => {
  open.mockResolvedValueOnce('/home/prova/Fatture');
  expect(await api.pickFolder()).toBe('/home/prova/Fatture');
  expect(open).toHaveBeenCalledWith(expect.objectContaining({ directory: true }));

  open.mockResolvedValueOnce(null);
  expect(await api.pickFolder()).toBeUndefined();

  open.mockResolvedValueOnce('/altra');
  await api.pickFolder('Dove esportare');
  expect(open).toHaveBeenLastCalledWith({ directory: true, title: 'Dove esportare' });

  vi.spyOn(console, 'error').mockImplementation(() => {});
  open.mockRejectedValueOnce('dialog.open not allowed');
  await expect(api.pickFolder()).rejects.toMatchObject({ code: 'interno' });
});

test('the actions on the files are called', async () => {
  invoke.mockResolvedValue(undefined);
  const id = { hash: 'h', body: 1 };
  const view = { kind: 'completa' } as const;
  await api.htmlName('a.xml');
  await api.exportHtml(id, view, '/x/a.html');
  await api.reveal('h');
  await api.countFiles(['h']);
  await api.deleteInvoices(['h'], { files: 2, invoices: 1, alsoGone: 0 });
  expect(invoke.mock.calls).toEqual([
    ['html_name', { fileName: 'a.xml' }],
    ['export_html', { id, view, path: '/x/a.html' }],
    ['reveal', { hash: 'h' }],
    ['count_files', { hashes: ['h'] }],
    ['delete_invoices', { hashes: ['h'], confirmed: { files: 2, invoices: 1, alsoGone: 0 } }],
  ]);
});

test('open_releases is called without arguments', async () => {
  invoke.mockResolvedValue(undefined);
  await api.openReleases();
  expect(invoke.mock.calls).toEqual([['open_releases', undefined]]);
});

test('where to save is asked with the dialog of the system', async () => {
  save.mockResolvedValueOnce('/home/prova/a.xml.html');
  expect(await api.pickSavePath('a.xml.html')).toBe('/home/prova/a.xml.html');
  expect(save).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: 'a.xml.html' }));
  save.mockResolvedValueOnce(null);
  expect(await api.pickSavePath('a.xml.html')).toBeUndefined();
});

test('the mock has the same functions as the backend', () => {
  expect(Object.keys(mock).sort()).toEqual(Object.keys(api).sort());
});

test('mock: pages of 2000 invoices, newest first', async () => {
  const { total, rows } = await mock.listInvoices({}, 0, 50);
  expect(total).toBe(2000);
  expect(rows).toHaveLength(50);
  const all = (await mock.listInvoices({}, 0, 5000)).rows;
  expect(all).toHaveLength(2000);
  expect(all.slice(0, 50)).toEqual(rows);
  const dates = all.map((row) => row.date ?? '');
  expect(dates).toEqual([...dates].sort().reverse());
  expect(new Set(all.map(({ id }) => `${id.hash} ${id.body}`)).size).toBe(2000);
});

test('mock: the invoices are the same at each run', async () => {
  const page = (api: typeof mock) => api.listInvoices({}, 0, 2000);
  expect(await page(createMock())).toEqual(await page(createMock()));
});

test('mock: only the flagged ones', async () => {
  const mock = createMock();
  const { total, rows } = await mock.listInvoices({ flagged: true }, 0, 50);
  expect(total).toBeGreaterThan(0);
  expect(total).toBeLessThan(2000);
  expect(rows.length).toBeGreaterThan(0);
  expect(rows.every((row) => row.flagged)).toBe(true);

  await mock.setFlag(rows[0]!.id.hash, false);
  const after = await mock.listInvoices({ flagged: true }, 0, 50);
  expect(after.total).toBe(total - rows[0]!.bodyCount);
});

test('mock: the facets count what the filter would select', async () => {
  const facets = await mock.facets('supplier', { year: 2024 });
  for (const { id, count } of facets) {
    expect((await mock.listInvoices({ year: 2024, supplierId: id }, 0, 1)).total).toBe(count);
  }
  // The supplier already chosen does not hide the others.
  const chosen = { year: 2024, supplierId: facets[0]!.id };
  expect(await mock.facets('supplier', chosen)).toEqual(facets);
  const found = await mock.facets('supplier', {}, 'officine ESEMPIO');
  expect(found.map(({ label }) => label)).toEqual(['Officine Esempio S.r.l.']);
});

test('mock: years, months and words', async () => {
  expect(await mock.years({})).toEqual([2026, 2025, 2024, 2023, 2022]);
  expect(await mock.years({ year: 2024, month: 3 })).toEqual([2026, 2025, 2024, 2023, 2022]);
  expect(await mock.years({ text: 'nessuna fattura ha queste parole' })).toEqual([]);
  const months = await mock.months({ year: 2024, month: 3 });
  expect(months.map(({ month }) => month)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
  const all = await mock.listInvoices({ year: 2024 }, 0, 0);
  expect(months.reduce((sum, { count }) => sum + count, 0)).toBe(all.total);
  const [supplier] = await mock.facets('supplier', { year: 2024 });
  const ofOne = await mock.months({ year: 2024, supplierId: supplier!.id });
  expect(ofOne.reduce((sum, { count }) => sum + count, 0)).toBe(supplier!.count);
  const march = await mock.listInvoices({ year: 2024, month: 3, text: 'canone officine' }, 0, 100);
  expect(march.total).toBeGreaterThan(0);
  expect(march.rows.every((row) => row.date?.startsWith('2024-03'))).toBe(true);
});

test('mock: a scan tells its progress, and can be stopped', async () => {
  vi.useFakeTimers();
  const mock = createMock();
  const progress: ScanProgress[] = [];
  const reports: ScanReport[] = [];
  await mock.onScanProgress((p) => progress.push(p));
  const unlisten = await mock.onScanFinished((r) => reports.push(r));

  await mock.startScan();
  expect((await mock.libraryState()).scanning).toBe(true);
  await vi.runAllTimersAsync();
  expect(progress.at(-1)).toEqual({ done: 2400, total: 2400 });
  expect(reports).toMatchObject([{ interrupted: false }]);
  expect((await mock.libraryState()).scanning).toBe(false);

  await mock.startScan();
  await vi.advanceTimersByTimeAsync(300);
  await mock.cancelScan();
  expect(reports).toMatchObject([{ interrupted: false }, { interrupted: true }]);

  unlisten();
  await mock.startScan();
  await vi.runAllTimersAsync();
  expect(reports).toHaveLength(2);
});

test('mock: the content of an invoice', async () => {
  const mock = createMock();
  const { rows } = await mock.listInvoices({}, 0, 2000);
  const find = (condition: (row: Row) => boolean) => rows.find(condition)!;

  const strange = find((row) => row.supplier.name.includes('<b>'));
  const page = await mock.renderInvoice(strange.id, { kind: 'completa' });
  expect(page).toContain('&#60;b&#62;');
  expect(page).not.toContain('<b>');

  const { id } = find((row) => row.attachments === 4);
  const attachments = await mock.attachments(id);
  // The last one says to be a PDF, and is not.
  expect(attachments.map(({ name }) => name)).toEqual(['documento.pdf', 'immagine.png', 'archivio.zip', 'scansione.pdf']);
  expect(attachments.map(({ preview }) => preview)).toEqual(['pdf', 'image', 'none', 'none']);
  const text = async (index: number) => String.fromCharCode(...(await mock.attachmentData(id, index)).bytes);
  expect((await mock.attachmentData(id, 0)).mime).toBe('application/pdf');
  expect(await text(0)).toMatch(/^%PDF-[^]*\/Count 2[^]*\/CCITTFaxDecode/);
  expect(await text(1)).toMatch(/^.PNG/);
  expect(await text(2)).toMatch(/^PK/);
  // Each answer can be handed over without spoiling the next.
  expect((await mock.attachmentData(id, 0)).bytes).not.toBe((await mock.attachmentData(id, 0)).bytes);
  expect(await mock.exportAttachments(id, [1], '/tmp')).toEqual({ written: ['/tmp/immagine.png'], failed: [] });
  await expect(mock.attachmentData(id, 9)).rejects.toMatchObject({ code: 'allegato_assente' });

  const signed = find((row) => row.signed);
  expect((await mock.signatures(signed.id.hash)).signatures.length).toBeGreaterThan(0);

  expect((await mock.countFiles([id.hash])).files).toBeGreaterThan(0);
  const count = await mock.countFiles([id.hash]);
  expect((await mock.deleteInvoices([id.hash], count)).removed).toEqual([id.hash]);
  await expect(mock.renderInvoice(id, { kind: 'completa' })).rejects.toMatchObject({ code: 'non_trovata' });
});

test('mock: the folder can have a problem', async () => {
  const control = createControl('?folderProblem=La%20cartella%20non%20c%27%C3%A8.');
  const mock = createMock(control);
  expect((await mock.libraryState()).folderProblem).toBe("La cartella non c'è.");
  expect((await mock.listInvoices({}, 0, 50)).total).toBe(0);
  await expect(mock.startScan()).rejects.toMatchObject({ code: 'cartella' });

  // Another folder solves it.
  await mock.openFolder('/home/prova/Altra');
  await mock.cancelScan();
  expect(await mock.libraryState()).toEqual({ folder: '/home/prova/Altra', scanning: false });
  expect((await mock.listInvoices({}, 0, 50)).total).toBe(2000);
});

test('mock: the state at the start can be chosen', async () => {
  const none = createMock(createControl('?folder='));
  expect((await none.libraryState()).folder).toBeUndefined();
  expect(await createMock(createControl('?theme=dark')).getSettings()).toMatchObject({ theme: 'dark' });

  vi.useFakeTimers();
  const stuck = createMock(createControl('?scan=stuck'));
  const progress: ScanProgress[] = [];
  await stuck.onScanProgress((p) => progress.push(p));
  expect((await stuck.libraryState()).scanning).toBe(true);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(progress.at(-1)).toEqual({ done: 1200, total: 2400 });
  await stuck.cancelScan();
  expect((await stuck.libraryState()).scanning).toBe(false);
});

test('mock: a file that cannot be read', async () => {
  const control = createControl();
  const mock = createMock(control);
  const { rows } = await mock.listInvoices({}, 0, 50);
  const { id } = rows.find((row) => row.id.hash === BROKEN_HASH)!;
  const view = { kind: 'completa' } as const;
  const denied = { code: 'file' };
  await expect(mock.renderInvoice(id, view)).rejects.toMatchObject(denied);
  await expect(mock.signatures(id.hash)).rejects.toMatchObject(denied);
  await expect(mock.attachments(id)).rejects.toMatchObject(denied);
  await expect(mock.exportHtml(id, view, '/tmp/x.html')).rejects.toMatchObject(denied);
  await expect(mock.printInvoices([id], view)).rejects.toMatchObject(denied);

  // One that becomes so after its attachments were listed.
  const other = rows.find((row) => row.attachments > 0 && row.id.hash !== BROKEN_HASH)!.id;
  await mock.attachments(other);
  control.unreadable.add(other.hash);
  await expect(mock.attachmentData(other, 0)).rejects.toMatchObject(denied);

  // Nor can it be deleted.
  const good = rows.find((row) => !control.unreadable.has(row.id.hash))!.id.hash;
  const count = await mock.countFiles([good, BROKEN_HASH]);
  expect(count.stuck).toEqual([BROKEN_HASH]);
  const report = await mock.deleteInvoices([good, BROKEN_HASH], count);
  expect(report).toEqual({
    trashed: (await createMock().countFiles([good])).files,
    removed: [good],
    failed: 1,
    reasons: ['Impossibile leggere il file: non è stato spostato nel cestino.'],
  });
  expect((await mock.listInvoices({}, 0, 50)).rows.some((row) => row.id.hash === BROKEN_HASH)).toBe(true);
});

test('mock: a page that tries everything', async () => {
  const mock = createMock(createControl('?page=hostile'));
  const { id } = (await mock.listInvoices({}, 1, 1)).rows[0]!;
  const page = await mock.renderInvoice(id, { kind: 'semplificata' });
  for (const part of ['<script>', '<img src="http:', 'http-equiv="refresh"', '<a href="http:', '<form', 'rel="prerender"', 'rel="preconnect"', 'rel="dns-prefetch"', '<iframe srcdoc=']) {
    expect(page).toContain(part);
  }
});

test('mock: without settings there is no folder and no invoice', async () => {
  const mock = createMock();
  await mock.resetSettings();
  expect(await mock.libraryState()).toEqual({ scanning: false });
  expect((await mock.listInvoices({}, 0, 50)).total).toBe(0);
  expect(await mock.years({})).toEqual([]);
  expect(await mock.facets('supplier', {})).toEqual([]);
  await expect(mock.startScan()).rejects.toMatchObject({ code: 'cartella' });
});

/** The mock with what it tells of its downloads. */
async function listened(mock = createMock()) {
  const progress: PecProgress[] = [];
  const ends: PecResult[][] = [];
  await mock.onPecProgress((p) => progress.push(p));
  await mock.onPecFinished((results) => ends.push(results));
  return { mock, progress, ends };
}

test('mock: a download from two mailboxes, one of which fails', async () => {
  vi.useFakeTimers();
  const { mock, progress, ends } = await listened();
  const reports: ScanReport[] = [];
  await mock.onScanFinished((r) => reports.push(r));
  await mock.fetchPec();
  // First the list is brought up to date.
  expect(await mock.pecState()).toEqual({ fetching: true, lastResults: [] });
  expect((await mock.libraryState()).scanning).toBe(true);
  await vi.runAllTimersAsync();
  expect(progress.at(-1)).toEqual({ mailboxId: 1, done: 12, total: 12 });
  expect(ends).toHaveLength(1);
  expect(ends[0]).toMatchObject([
    { mailboxId: 1, saved: 3 },
    { mailboxId: 2, saved: 0 },
  ]);
  expect(ends[0]!.map(({ problem }) => problem !== undefined)).toEqual([false, true]);
  expect(await mock.pecState()).toEqual({ fetching: false, lastResults: ends[0] });
  expect(reports).toHaveLength(2);
});

test('mock: a download can be stopped, also before it begins', async () => {
  vi.useFakeTimers();
  const { mock, progress, ends } = await listened();
  await mock.fetchPec();
  await mock.cancelFetch();
  expect(progress).toEqual([]);
  expect(ends[0]!.every(({ interrupted }) => interrupted)).toBe(true);
  await vi.runAllTimersAsync();

  const stuck = await listened(createMock(createControl('?pec=stuck')));
  await stuck.mock.fetchPec();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(stuck.progress.at(-1)).toEqual({ mailboxId: 1, done: 6, total: 12 });
  await expect(stuck.mock.deleteMailbox(2)).rejects.toMatchObject({ code: 'pec_in_corso' });
  await expect(stuck.mock.refetchAll(1)).rejects.toMatchObject({ code: 'pec_in_corso' });
  await stuck.mock.cancelFetch();
  expect((await stuck.mock.pecState()).fetching).toBe(false);
});

test('mock: the mailboxes, with the rules of the backend and without the passwords', async () => {
  const mock = createMock();
  const saved = await mock.saveMailbox({ ...MAILBOX, password: 'segreta' });
  expect(saved).toEqual({ ...MAILBOX, id: 3, hasPassword: true });
  expect((await mock.mailboxes()).map(({ name }) => name)).toEqual(['Ditta Titolare', 'Nuova', 'Studio di Prova']);
  await expect(mock.saveMailbox({ ...MAILBOX, name: 'NUOVA' })).rejects.toMatchObject({ code: 'casella_doppia' });
  const moved = { ...MAILBOX, id: 3, host: 'altro.example' };
  await expect(mock.saveMailbox(moved)).rejects.toMatchObject({ code: 'casella_non_valida' });
  await expect(mock.testMailbox(moved)).rejects.toMatchObject({ code: 'casella_non_valida' });
  await expect(mock.testMailbox(MAILBOX)).rejects.toEqual({
    code: 'casella_non_valida',
    message: 'Manca la password della casella.',
  });
  expect(await mock.testMailbox({ ...MAILBOX, id: 3 })).toEqual({ messages: 128 });
  const [, , wrong] = await mock.mailboxes();
  await expect(mock.testMailbox(wrong!)).rejects.toMatchObject({ code: 'pec_accesso' });
  expect(await mock.deleteMailbox(3)).toEqual({});
  expect(await mock.mailboxes()).toHaveLength(2);
  expect(await createMock(createControl('?mailboxes=none')).mailboxes()).toEqual([]);
});

test('mock: the fields of a mailbox are checked as the backend does', async () => {
  const mock = createMock();
  const wrong: [Partial<MailboxInput>, string][] = [
    [{ name: ' ' }, 'Manca il nome della casella.'],
    [{ name: '\u{1F4EC}'.repeat(61) }, 'Il nome della casella supera i 60 caratteri.'],
    ...['a/b', 'a:b', '.nascosta', 'fine.', ' a', 'a  b', 'a..b', 'con', 'LPT1.x', 'a\u202eb'].map(
      (name): [Partial<MailboxInput>, string] => [
        { name },
        'Il nome della casella non può essere il nome di una cartella.',
      ],
    ),
    ...['', 'a b', 'imaps://a', 'a\nb'].map((host): [Partial<MailboxInput>, string] => [
      { host },
      'Il server non è valido.',
    ]),
    [{ port: 0 }, 'La porta non è valida.'],
    [{ port: 65536 }, 'La porta non è valida.'],
    [{ user: ' ' }, "L'utente non è valido."],
    [{ folder: '' }, 'La cartella della casella non è valida.'],
  ];
  for (const [change, message] of wrong) {
    const mailbox = { ...MAILBOX, ...change, password: 'segreta' };
    const refused = { code: 'casella_non_valida', message };
    await expect(mock.saveMailbox(mailbox), JSON.stringify(change)).rejects.toEqual(refused);
    await expect(mock.saveMailbox({ ...mailbox, id: 1 }), JSON.stringify(change)).rejects.toEqual(refused);
  }
  const port = { ...MAILBOX, port: 0, password: 'segreta' };
  await expect(mock.testMailbox(port)).rejects.toMatchObject({ message: 'La porta non è valida.' });
  for (const name of ['\u{1F4EC}'.repeat(60), 'Ditta S.r.l', 'Console', 'COM10', 'Società & Figli']) {
    expect((await mock.saveMailbox({ ...MAILBOX, name })).name).toBe(name);
  }
  expect(await mock.mailboxes()).toHaveLength(7);
});

test('mock: a mailbox saved without a password cannot be tried', async () => {
  const mock = createMock();
  const { id } = await mock.saveMailbox(MAILBOX);
  await expect(mock.testMailbox({ ...MAILBOX, id })).rejects.toEqual({
    code: 'pec_accesso',
    message: 'Manca la password della casella.',
  });
});
