import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { BROKEN_HASH, createMock } from '../lib/mock';
import type { FileCount } from '../lib/types';
import { deferred, renderApp, rows, settle, spyApi, stubLayout } from '../test/render';

beforeEach(() => stubLayout());
afterEach(() => vi.restoreAllMocks());

const trash = () => screen.getByRole<HTMLButtonElement>('button', { name: 'Elimina' });
const dialog = () => screen.queryByRole<HTMLDialogElement>('alertdialog');
const inDialog = (name: string) => within(dialog()!).getByRole('button', { name });
const question = () => dialog()!.textContent!.replace(/\s+/g, ' ').trim();
/** The first rows whose file can be read. */
const good = () => rows().filter((row) => !row.textContent!.includes('ROTTA'));

async function click(element: Element, init?: MouseEventInit) {
  await fireEvent.click(element, init);
  await settle();
}

/** What `countFiles` answers, when nothing is in the way. */
const counted = (files: number, invoices: number, more: Partial<FileCount> = {}): FileCount => ({
  files,
  invoices,
  copied: 0,
  emails: 0,
  alsoGone: 0,
  gone: [],
  stuck: [],
  ...more,
});

/** A window with these rows selected, and what `countFiles` answers. */
async function selected(how: number, count?: FileCount) {
  const api = spyApi();
  if (count) api.countFiles.mockResolvedValue(count);
  const rendered = await renderApp(api);
  for (let i = 0; i < how; i++) await click(good()[i]!, { ctrlKey: i > 0 });
  return rendered;
}

test('there is nothing to delete without a selection', async () => {
  const { app } = await renderApp();
  expect(trash().disabled).toBe(true);
  await click(good()[0]!);
  expect(trash().disabled).toBe(false);
  app.deselect();
  await settle();
  expect(trash().disabled).toBe(true);
});

test('the question says how many files of how many invoices', async () => {
  const { app, api } = await selected(2, counted(2, 2));
  expect(dialog()).toBeNull();
  await click(trash());
  expect(api.countFiles).toHaveBeenCalledExactlyOnceWith(app.selection.map(({ hash }) => hash));
  expect(question()).toContain('Spostare nel cestino 2 file di 2 fatture?');
  expect(question()).not.toContain('più copie');
  expect(question()).not.toContain('non selezionate');
  expect(api.deleteInvoices).not.toHaveBeenCalled();
});

test('one file of one invoice', async () => {
  await selected(1, counted(1, 1));
  await click(trash());
  expect(question()).toContain('Spostare nel cestino 1 file di 1 fattura?');
});

test('the question tells of the copies', async () => {
  await selected(1, counted(2, 1, { copied: 1 }));
  await click(trash());
  expect(question()).toContain('Spostare nel cestino 2 file di 1 fattura?');
  expect(question()).toContain('più copie');
});

test('the question tells of the invoices that go with the chosen ones', async () => {
  await selected(1, counted(1, 3));
  await click(trash());
  expect(question()).toContain('Spostare nel cestino 1 file di 3 fatture?');
  expect(question()).toContain('anche quelle non selezionate');
});

test('without messages the question does not speak of them', async () => {
  await selected(2, counted(2, 2));
  await click(trash());
  expect(question()).not.toContain('messagg');
});

test('the question tells how many files are messages', async () => {
  await selected(3, counted(3, 3, { emails: 2 }));
  await click(trash());
  expect(question()).toContain('3 file, di cui 2 messaggi email.');
  expect(question()).not.toContain('nel cestino anche');
  expect(question()).not.toContain('non selezionate');
});

test('the question tells of the other invoices of the messages', async () => {
  const { app, api } = await selected(2, counted(1200, 5, { emails: 2, alsoGone: 3 }));
  const hashes = app.selection.map(({ hash }) => hash);
  await click(trash());
  expect(question()).toContain('Spostare nel cestino 1.200 file di 5 fatture?');
  expect(question()).toContain(
    '1.200 file, di cui 2 messaggi email. Con i messaggi vanno nel cestino anche altre 3 fatture che contengono.',
  );
  // They are of messages, not of a file with several invoices.
  expect(question()).not.toContain('non selezionate');
  await click(inDialog('Sposta nel cestino'));
  expect(api.deleteInvoices).toHaveBeenCalledExactlyOnceWith(hashes, { files: 1200, invoices: 5, alsoGone: 3 });
});

test.each([
  [1, 1, '1 file, di cui 1 messaggio email. Con il messaggio va nel cestino anche 1 altra fattura che contiene.'],
  [1, 2, '1 file, di cui 1 messaggio email. Con il messaggio vanno nel cestino anche altre 2 fatture che contiene.'],
  [2, 1, '2 file, di cui 2 messaggi email. Con i messaggi va nel cestino anche 1 altra fattura che contengono.'],
])('%i messages with %i other invoices', async (emails, alsoGone, text) => {
  await selected(1, counted(emails, 1 + alsoGone, { emails, alsoGone }));
  await click(trash());
  expect(question()).toContain(text);
});

test('both a file with several invoices and a message with others', async () => {
  await selected(2, counted(2, 6, { emails: 1, alsoGone: 1 }));
  await click(trash());
  expect(question()).toContain('anche quelle non selezionate');
  expect(question()).toContain('anche 1 altra fattura che contiene.');
});

test('in the mock an invoice goes with its message and the others in it', async () => {
  const api = createMock();
  const { rows } = await api.listInvoices({}, 0, 500);
  const inside = rows.filter(({ insideEmail }) => insideEmail);
  const shared = inside.find((row) => inside.some((other) => other.path === row.path && other.id.hash !== row.id.hash))!;
  const hash = shared.id.hash;
  const together = inside.filter(({ path }) => path === shared.path);
  const others = together.filter((row) => row.id.hash !== hash);
  const count = await api.countFiles([hash]);
  expect(count).toMatchObject({ files: 1, emails: 1, alsoGone: others.length, invoices: together.length });

  const { trashed, removed } = await api.deleteInvoices([hash], count);
  expect(trashed).toBe(1);
  expect(new Set(removed)).toEqual(new Set(together.map((row) => row.id.hash)));
  const left = await api.listInvoices({}, 0, 500);
  expect(left.rows.some(({ path }) => path === shared.path)).toBe(false);
});

test('it starts on Annulla, and neither that nor Esc deletes anything', async () => {
  const { app, api } = await selected(2);
  const before = app.selection;

  await click(trash());
  expect(document.activeElement).toBe(inDialog('Annulla'));
  expect(inDialog('Sposta nel cestino').hasAttribute('autofocus')).toBe(false);
  await click(inDialog('Annulla'));
  expect(dialog()).toBeNull();

  await click(trash());
  // What a browser does with Esc.
  dialog()!.close();
  await settle();
  expect(dialog()).toBeNull();

  expect(api.deleteInvoices).not.toHaveBeenCalled();
  expect(app.selection).toEqual(before);
});

test('after deleting the selection is empty and the preview of a deleted invoice closes', async () => {
  const { app, api } = await selected(2);
  const hashes = app.selection.map(({ hash }) => hash);
  const [first, second] = [good()[0]!.textContent, good()[1]!.textContent];
  expect(screen.queryByTitle('Anteprima della fattura')).not.toBeNull();

  await click(trash());
  await click(inDialog('Sposta nel cestino'));
  expect(api.deleteInvoices).toHaveBeenCalledExactlyOnceWith(hashes, { files: 2, invoices: 2, alsoGone: 0 });
  expect(dialog()).toBeNull();
  expect(app.selection).toEqual([]);
  expect(app.current).toBeNull();
  expect(screen.queryByTitle('Anteprima della fattura')).toBeNull();
  const shown = rows().map((row) => row.textContent);
  expect(shown).not.toContain(first);
  expect(shown).not.toContain(second);
  expect(screen.queryByRole('alert')).toBeNull();
});

test('a preview of an invoice that stays is not closed', async () => {
  const { app } = await selected(2);
  const current = app.current!;
  // The current one leaves the selection, and keeps the preview.
  await click(good()[1]!, { ctrlKey: true });
  await click(trash());
  await click(inDialog('Sposta nel cestino'));
  expect(app.current?.id).toEqual(current.id);
});

test('what could not be moved is told, and stays selected', async () => {
  const { app, api } = await renderApp();
  const broken = rows().find((row) => row.textContent!.includes('ROTTA'))!;
  await click(broken);
  await click(good()[0]!, { ctrlKey: true });
  await click(trash());
  await click(inDialog('Sposta nel cestino'));
  expect(api.deleteInvoices).toHaveBeenCalledOnce();
  expect(app.selection.map(({ hash }) => hash)).toEqual([BROKEN_HASH]);
  const alert = screen.getByRole('alert').textContent;
  expect(alert).toContain('1 file non è stato spostato nel cestino.');
  expect(alert).toContain('Impossibile leggere il file');
});

test('if the command fails nothing is taken from the selection', async () => {
  const { app, api } = await selected(1);
  api.deleteInvoices.mockRejectedValue({ code: 'interno', message: 'Errore interno imprevisto.' });
  await click(trash());
  await click(inDialog('Sposta nel cestino'));
  expect(app.selection).toHaveLength(1);
  expect(app.current).not.toBeNull();
  expect(screen.getByRole('alert').textContent).toContain('Errore interno imprevisto.');
  expect(trash().disabled).toBe(false);
});

test('while the files are counted or moved it cannot be asked again', async () => {
  const { api } = await selected(1);
  const count = deferred<FileCount>();
  api.countFiles.mockReturnValue(count.promise);
  await click(trash());
  expect(trash().disabled).toBe(true);
  count.resolve(counted(1, 1));
  await settle();

  const moved = deferred<never>();
  api.deleteInvoices.mockReturnValue(moved.promise);
  await click(inDialog('Sposta nel cestino'));
  expect(trash().disabled).toBe(true);
  expect(screen.getByRole('status', { name: 'Eliminazione' }).textContent).toContain('cestino');
});

test('if the selection changes while the files are counted there is no question', async () => {
  const { api } = await selected(1);
  const count = deferred<FileCount>();
  api.countFiles.mockReturnValue(count.promise);
  await click(trash());
  await click(good()[1]!);
  count.resolve(counted(1, 1));
  await settle();
  expect(dialog()).toBeNull();
  expect(trash().disabled).toBe(false);
});

test('after Annulla the focus is back where the question was asked from', async () => {
  await selected(1);
  trash().focus();
  await click(trash());
  await click(inDialog('Annulla'));
  expect(document.activeElement).toBe(trash());
});

test('the copies are told also when the numbers are even', async () => {
  // One invoice has two files, the other none that can be read.
  const { app, api } = await selected(2);
  api.countFiles.mockResolvedValue(counted(2, 2, { copied: 1, stuck: [app.selection[0]!.hash] }));
  await click(trash());
  expect(question()).toContain('più copie');
});

test('the question tells which invoices stay and which have lost their file', async () => {
  const { app, api } = await selected(3);
  const [first, second] = app.selection.map(({ hash }) => hash);
  api.countFiles.mockResolvedValue(counted(1, 1, { stuck: [first!], gone: [second!] }));
  await click(trash());
  expect(question()).toContain('Spostare nel cestino 1 file di 1 fattura?');
  expect(question()).toContain('1 fattura selezionata non si può spostare (file illeggibile o cambiato) e resterà in elenco.');
  expect(question()).toContain('1 fattura non ha più il file: sarà tolta dall’elenco.');
  expect(question()).not.toContain('non selezionate');
});

test('several that stay, and a file that brings more invoices than those chosen', async () => {
  const { app, api } = await selected(3);
  const [first, second] = app.selection.map(({ hash }) => hash);
  api.countFiles.mockResolvedValue(counted(1, 2, { stuck: [first!, second!] }));
  await click(trash());
  expect(question()).toContain('2 fatture selezionate non si possono spostare (file illeggibile o cambiato) e resteranno in elenco.');
  expect(question()).toContain('anche quelle non selezionate');
});

test('when nothing can be moved there is no question, only a message', async () => {
  const { app, api } = await selected(1);
  api.countFiles.mockResolvedValue(counted(0, 0, { stuck: [app.selection[0]!.hash] }));
  await click(trash());
  expect(dialog()).toBeNull();
  expect(screen.getByRole('alert').textContent).toContain(
    'Nessun file da spostare nel cestino: nessuna delle fatture selezionate ha un file che si possa spostare.',
  );
  expect(api.deleteInvoices).not.toHaveBeenCalled();
  expect(app.selection).toHaveLength(1);
  expect(trash().disabled).toBe(false);
});

test('if a message has changed since the last scan there is no question, and why is told', async () => {
  const { app, api } = await selected(1, counted(1, 1));
  await click(trash());
  const message = "Il messaggio è cambiato dopo l'ultimo aggiornamento dell'elenco.";
  api.deleteInvoices.mockRejectedValueOnce({ code: 'conferma_superata', message: 'I file sono cambiati.' });
  api.countFiles.mockRejectedValueOnce({ code: 'elenco_superato', message });
  await click(inDialog('Sposta nel cestino'));
  expect(dialog()).toBeNull();
  expect(screen.getByRole('alert').textContent).toContain(message);
  expect(app.selection).toHaveLength(1);
  expect(trash().disabled).toBe(false);
});

test('if the files have changed meanwhile the question is asked again', async () => {
  const { app, api } = await selected(1, counted(1, 1));
  const hashes = app.selection.map(({ hash }) => hash);
  await click(trash());
  api.deleteInvoices.mockRejectedValueOnce({ code: 'conferma_superata', message: 'I file sono cambiati.' });
  api.countFiles.mockResolvedValue(counted(2, 1, { copied: 1 }));
  await click(inDialog('Sposta nel cestino'));
  expect(api.countFiles).toHaveBeenCalledTimes(2);
  expect(question()).toContain('Spostare nel cestino 2 file di 1 fattura?');
  expect(question()).toContain('I file sono cambiati.');
  expect(document.activeElement).toBe(inDialog('Annulla'));
  expect(app.selection).toHaveLength(1);

  api.deleteInvoices.mockResolvedValueOnce({ trashed: 2, removed: hashes, failed: 0, reasons: [] });
  await click(inDialog('Sposta nel cestino'));
  expect(api.deleteInvoices).toHaveBeenLastCalledWith(hashes, { files: 2, invoices: 1, alsoGone: 0 });
  expect(api.deleteInvoices).toHaveBeenCalledTimes(2);
  expect(dialog()).toBeNull();
  expect(app.selection).toEqual([]);
});

test('the mock refuses a confirmation that is not of its files', async () => {
  const { app, api } = await selected(1);
  const hashes = app.selection.map(({ hash }) => hash);
  const right = { files: 1, invoices: 1, alsoGone: 0 };
  for (const wrong of [{ files: 9 }, { invoices: 9 }, { alsoGone: 9 }]) {
    await expect(api.deleteInvoices(hashes, { ...right, ...wrong })).rejects.toMatchObject({
      code: 'conferma_superata',
    });
  }
});
