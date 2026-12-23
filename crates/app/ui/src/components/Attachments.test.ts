import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { BROKEN_HASH } from '../lib/mock';
import type { Attachment, Row } from '../lib/types';
import { deferred, renderApp, rows, scriptedApi, settle, spyApi, stubLayout } from '../test/render';

const { openPdf } = vi.hoisted(() => ({ openPdf: vi.fn() }));
vi.mock('../lib/pdf', () => ({ openPdf }));

const createObjectURL = vi.fn<(blob: Blob) => string>();
const revokeObjectURL = vi.fn<(url: string) => void>();
const draw = vi.fn(async (_page: number, _canvas: HTMLCanvasElement, _width: number) => {});
const close = vi.fn();

beforeEach(() => {
  stubLayout();
  Object.assign(URL, { createObjectURL, revokeObjectURL });
  let made = 0;
  createObjectURL.mockReset().mockImplementation(() => `blob:prova/${++made}`);
  revokeObjectURL.mockReset();
  draw.mockClear();
  close.mockReset();
  openPdf.mockReset().mockResolvedValue({ pages: 2, draw, close });
});
afterEach(() => vi.restoreAllMocks());

const panel = () => screen.queryByRole('region', { name: 'Allegati' });
const toggle = () => screen.getByRole('button', { name: /^Allegati \(/ });
const button = (name: string) => screen.getByRole<HTMLButtonElement>('button', { name });
const viewer = () => screen.queryByRole('dialog');

async function press(name: string) {
  await fireEvent.click(button(name));
  await settle();
}

/** Opens the list with these two invoices only, and chooses the first. */
async function openInvoice(api: ReturnType<typeof spyApi>, attachments = 4) {
  const { rows: all } = await api.listInvoices({}, 0, 2000);
  const good = all.filter((row) => row.id.hash !== BROKEN_HASH);
  const found: Row[] = [
    good.find((row) => row.attachments === attachments)!,
    good.find((row) => row.attachments === 4 && row.id.hash !== good.find((r) => r.attachments === attachments)!.id.hash)!,
  ];
  // As from the backend, each answer is made of new objects.
  api.listInvoices.mockImplementation(async () => structuredClone({ total: 2, rows: found }));
  const rendered = await renderApp(api);
  await fireEvent.click(rows()[0]!);
  await settle();
  return { ...rendered, found };
}

async function openPanel(api = spyApi()) {
  const rendered = await openInvoice(api);
  await press('Allegati (4)');
  return { ...rendered, id: rendered.found[0]!.id };
}

test('an invoice without attachments has no button for them', async () => {
  const api = spyApi();
  await openInvoice(api, 0);
  expect(screen.queryByRole('button', { name: /Allegati/ })).toBeNull();
  expect(api.attachments).not.toHaveBeenCalled();
});

test('the list tells name, format and size, when it is asked', async () => {
  const api = spyApi();
  const { found } = await openInvoice(api);
  expect(panel()).toBeNull();
  expect(api.attachments).not.toHaveBeenCalled();
  const listed: Attachment[] = [
    { index: 0, name: '<b>uno</b>.pdf', format: 'PDF', size: 2_500_000, preview: 'pdf' },
    { index: 1, name: 'due', size: 12, preview: 'none' },
  ];
  api.attachments.mockResolvedValue(listed);

  await press('Allegati (4)');
  expect(api.attachments).toHaveBeenCalledExactlyOnceWith(found[0]!.id);
  expect(toggle().getAttribute('aria-expanded')).toBe('true');
  const [first, second] = within(panel()!).getAllByRole('listitem').map((item) => item.textContent!.replace(/\s+/g, ' '));
  expect(first).toContain('<b>uno</b>.pdf');
  expect(panel()!.querySelector('b')).toBeNull();
  expect(first).toContain('PDF');
  expect(first).toContain('2,4 MB');
  expect(second).toContain('due');
  expect(second).toContain('12 byte');

  await press('Allegati (4)');
  expect(panel()).toBeNull();
});

test('a refresh of the list does not read the invoice again, nor close what is open', async () => {
  const { api, events } = scriptedApi();
  const { app } = await openPanel(api);
  await press('Apri immagine.png');
  const image = screen.getByRole('img', { name: 'immagine.png' });
  const { current } = app;
  events.changed();
  await settle();
  events.changed();
  await settle();
  expect(app.current).not.toBe(current);
  expect(api.attachments).toHaveBeenCalledTimes(1);
  expect(api.attachmentData).toHaveBeenCalledTimes(1);
  expect(screen.getByRole('img', { name: 'immagine.png' })).toBe(image);
  expect(revokeObjectURL).not.toHaveBeenCalled();
});

test('another invoice closes the list', async () => {
  const { api } = await openPanel();
  await fireEvent.click(rows()[1]!);
  await settle();
  expect(panel()).toBeNull();
  expect(api.attachments).toHaveBeenCalledTimes(1);
});

test('an image is shown from a blob address, which is revoked on closing', async () => {
  const { api, id } = await openPanel();
  await press('Apri immagine.png');
  expect(api.attachmentData).toHaveBeenCalledExactlyOnceWith(id, 1);
  const image = screen.getByRole<HTMLImageElement>('img', { name: 'immagine.png' });
  expect(viewer()!.contains(image)).toBe(true);
  expect(image.getAttribute('src')).toBe('blob:prova/1');
  expect(createObjectURL.mock.calls[0]![0].type).toBe('image/png');
  expect(revokeObjectURL).not.toHaveBeenCalled();
  expect(document.querySelector('iframe[src], object, embed')).toBeNull();

  await press('Chiudi');
  expect(viewer()).toBeNull();
  expect(revokeObjectURL).toHaveBeenCalledExactlyOnceWith('blob:prova/1');
});

test('the address is revoked also if the invoice goes away', async () => {
  const { app } = await openPanel();
  await press('Apri immagine.png');
  app.current = null;
  await settle();
  expect(revokeObjectURL).toHaveBeenCalledExactlyOnceWith('blob:prova/1');
});

test.each(['image/svg+xml', 'text/html', 'application/octet-stream'])('what says to be %s is not shown', async (mime) => {
  const { api } = await openPanel();
  api.attachmentData.mockResolvedValue({ name: 'x', mime, bytes: new Uint8Array([1]) });
  await press('Apri immagine.png');
  expect(viewer()!.textContent).toContain('Anteprima non disponibile');
  expect(createObjectURL).not.toHaveBeenCalled();
  expect(openPdf).not.toHaveBeenCalled();
});

test('an image that cannot be decoded is said so', async () => {
  await openPanel();
  await press('Apri immagine.png');
  await fireEvent.error(screen.getByRole('img', { name: 'immagine.png' }));
  expect(viewer()!.textContent).toContain('Anteprima non disponibile');
});

test('for other files there is no preview, and their content is not asked', async () => {
  const { api } = await openPanel();
  await press('Apri scansione.pdf');
  expect(viewer()!.textContent).toContain('Anteprima non disponibile');
  expect(api.attachmentData).not.toHaveBeenCalled();
});

test('a PDF is drawn on a canvas, one page at a time', async () => {
  const { api, id } = await openPanel();
  await press('Apri documento.pdf');
  expect(api.attachmentData).toHaveBeenCalledExactlyOnceWith(id, 0);
  expect(openPdf).toHaveBeenCalledExactlyOnceWith((await api.attachmentData.mock.results[0]!.value).bytes);
  const canvas = viewer()!.querySelector('canvas')!;
  expect(draw).toHaveBeenCalledExactlyOnceWith(1, canvas, expect.any(Number));
  expect(viewer()!.textContent).toContain('Pagina 1 di 2');
  expect(button('Pagina precedente').disabled).toBe(true);

  await press('Pagina successiva');
  expect(draw).toHaveBeenLastCalledWith(2, canvas, expect.any(Number));
  expect(viewer()!.textContent).toContain('Pagina 2 di 2');
  expect(button('Pagina successiva').disabled).toBe(true);
  await press('Pagina precedente');
  expect(draw).toHaveBeenLastCalledWith(1, canvas, expect.any(Number));
  expect(document.querySelector('a[href]')).toBeNull();
  expect(createObjectURL).not.toHaveBeenCalled();

  expect(close).not.toHaveBeenCalled();
  await press('Chiudi');
  expect(close).toHaveBeenCalledOnce();
});

test('a PDF that cannot be opened or drawn is said so', async () => {
  await openPanel();
  openPdf.mockRejectedValueOnce(Object.assign(new Error('x'), { name: 'InvalidPDFException' }));
  await press('Apri documento.pdf');
  expect(viewer()!.textContent).toContain('Anteprima non disponibile');
  await press('Chiudi');

  openPdf.mockRejectedValueOnce(Object.assign(new Error('x'), { name: 'PasswordException' }));
  await press('Apri documento.pdf');
  expect(viewer()!.textContent).toContain('protetto da password');
  await press('Chiudi');

  draw.mockRejectedValueOnce(new Error('x'));
  await press('Apri documento.pdf');
  expect(viewer()!.textContent).toContain('Anteprima non disponibile');
});

test('closed before the content arrives, nothing is made of it', async () => {
  const { api } = await openPanel();
  const slow = deferred<Awaited<ReturnType<typeof api.attachmentData>>>();
  api.attachmentData.mockReturnValueOnce(slow.promise);
  await press('Apri immagine.png');
  await press('Chiudi');
  slow.resolve({ name: 'x', mime: 'image/png', bytes: new Uint8Array([1]) });
  await settle();
  expect(createObjectURL).not.toHaveBeenCalled();
});

test('one is exported in the folder that is chosen', async () => {
  const { api, id } = await openPanel();
  await press('Esporta immagine.png');
  expect(api.pickFolder).toHaveBeenCalledExactlyOnceWith('Scegli dove esportare gli allegati');
  expect(api.exportAttachments).toHaveBeenCalledExactlyOnceWith(id, [1], '/home/prova/Altre fatture');
  expect(within(panel()!).getByRole('status').textContent).toContain('È stato scritto 1 file.');
});

test('all are exported, and those that could not are told', async () => {
  const { api, id } = await openPanel();
  api.exportAttachments.mockResolvedValue({
    written: ['/c/a', '/c/b'],
    failed: [{ index: 2, name: 'archivio.zip', message: 'Impossibile scrivere il file.' }],
  });
  await press('Esporta tutti');
  expect(api.exportAttachments).toHaveBeenCalledExactlyOnceWith(id, undefined, '/home/prova/Altre fatture');
  expect(within(panel()!).getByRole('status').textContent).toContain('Sono stati scritti 2 file.');
  const alert = within(panel()!).getByRole('alert').textContent!.replace(/\s+/g, ' ');
  expect(alert).toContain('archivio.zip');
  expect(alert).toContain('Impossibile scrivere il file.');
});

test('without a folder nothing is exported', async () => {
  const { api } = await openPanel();
  api.pickFolder.mockResolvedValue(undefined);
  await press('Esporta tutti');
  expect(api.exportAttachments).not.toHaveBeenCalled();
  expect(within(panel()!).queryByRole('status')?.textContent?.trim() ?? '').toBe('');
});

test('while one export goes on no other is started', async () => {
  const { api } = await openPanel();
  const slow = deferred<Awaited<ReturnType<typeof api.exportAttachments>>>();
  api.exportAttachments.mockReturnValueOnce(slow.promise);
  await press('Esporta tutti');
  expect(button('Esporta tutti').disabled).toBe(true);
  expect(button('Esporta immagine.png').disabled).toBe(true);
  slow.resolve({ written: [], failed: [] });
  await settle();
  expect(button('Esporta tutti').disabled).toBe(false);
});

test('a file gone meanwhile is told in the panel, and the application stays usable', async () => {
  const { api } = await openPanel();
  const gone = { code: 'file_assente', message: 'Il file della fattura non è più nella cartella di lavoro.' };
  api.attachmentData.mockRejectedValue(gone);
  api.exportAttachments.mockRejectedValue(gone);
  await press('Apri immagine.png');
  expect(viewer()!.textContent).toContain(gone.message);
  await press('Chiudi');
  await press('Esporta tutti');
  expect(within(panel()!).getByRole('alert').textContent).toContain(gone.message);
  await press('Allegati (4)');

  api.attachments.mockRejectedValue(gone);
  await press('Allegati (4)');
  expect(panel()!.textContent).toContain(gone.message);
  await fireEvent.click(rows()[1]!);
  await settle();
  expect(panel()).toBeNull();
});
