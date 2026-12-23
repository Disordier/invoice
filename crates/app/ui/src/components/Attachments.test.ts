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

beforeEach(() => {
  stubLayout();
  Object.assign(URL, { createObjectURL, revokeObjectURL });
  let made = 0;
  createObjectURL.mockReset().mockImplementation(() => `blob:prova/${++made}`);
  revokeObjectURL.mockReset();
  draw.mockClear();
  openPdf.mockReset().mockResolvedValue({ pages: 2, draw });
});
afterEach(() => vi.restoreAllMocks());

const panel = () => screen.queryByRole('region', { name: 'Allegati' });
const toggle = () => screen.getByRole('button', { name: /^Allegati \(/ });
const button = (name: string) => screen.getByRole<HTMLButtonElement>('button', { name });
const viewer = () => screen.queryByRole('dialog');

const signalOf = (call: number) => openPdf.mock.calls[call]![1] as AbortSignal;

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
  const bytes = (await api.attachmentData.mock.results[0]!.value).bytes;
  expect(openPdf).toHaveBeenCalledExactlyOnceWith(bytes, expect.any(AbortSignal));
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

  expect(signalOf(0).aborted).toBe(false);
  await press('Chiudi');
  expect(signalOf(0).aborted).toBe(true);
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

});

test('a page that cannot be drawn does not hide the others', async () => {
  await openPanel();
  draw.mockImplementation(async (page) => {
    if (page === 1) throw new Error('x');
  });
  await press('Apri documento.pdf');
  expect(within(viewer()!).getByRole('alert').textContent).toContain('Questa pagina non si può mostrare.');
  await press('Pagina successiva');
  expect(within(viewer()!).queryByRole('alert')).toBeNull();
  expect(viewer()!.querySelector('canvas')!.classList.contains('hidden')).toBe(false);
  await press('Pagina precedente');
  expect(within(viewer()!).getByRole('alert')).toBeTruthy();
});

test('while a page is drawn it is said', async () => {
  await openPanel();
  const slow = deferred<void>();
  draw.mockReturnValueOnce(slow.promise);
  await press('Apri documento.pdf');
  expect(within(viewer()!).getByRole('status', { name: 'Disegno della pagina' })).toBeTruthy();
  slow.resolve();
  await settle();
  expect(within(viewer()!).queryByRole('status', { name: 'Disegno della pagina' })).toBeNull();
});

test('closing, or choosing another invoice, gives up a PDF that is not open yet', async () => {
  const { app } = await openPanel();
  openPdf.mockImplementation(() => new Promise(() => {}));
  await press('Apri documento.pdf');
  expect(signalOf(0).aborted).toBe(false);
  await press('Chiudi');
  expect(signalOf(0).aborted).toBe(true);

  await press('Apri documento.pdf');
  expect(signalOf(1).aborted).toBe(false);
  app.current = null;
  await settle();
  expect(signalOf(1).aborted).toBe(true);
});

test.each(['opening', 'drawing'])('a PDF that takes too long while %s is said so, and can be exported', async (when) => {
  const { api, id } = await openPanel();
  const late = new DOMException('x', 'TimeoutError');
  if (when === 'opening') openPdf.mockRejectedValue(late);
  else draw.mockRejectedValue(late);
  await press('Apri documento.pdf');
  expect(viewer()!.textContent).toContain('Il PDF non si può mostrare: richiede troppo tempo.');
  expect(viewer()!.querySelector('canvas')).toBeNull();
  await press("Esporta l'allegato");
  expect(viewer()).toBeNull();
  expect(api.exportAttachments).toHaveBeenCalledExactlyOnceWith(id, [0], '/home/prova/Altre fatture');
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

test('what cannot be read or shown is said, and not as empty', async () => {
  const api = spyApi();
  api.attachments.mockResolvedValue([
    { index: 0, name: 'rotto', preview: 'none', problem: 'Il contenuto non è leggibile.' },
    { index: 1, name: 'grande.png', size: 9000, preview: 'none', kind: 'PNG', problem: "Immagine troppo grande per l'anteprima." },
  ]);
  await openPanel(api);
  const [broken, large] = within(panel()!).getAllByRole('listitem').map((item) => item.textContent!.replace(/\s+/g, ' '));
  expect(broken).toContain('Il contenuto non è leggibile.');
  expect(broken).not.toContain('byte');
  expect(large).toContain('8,8 KB');
  expect(large).toContain("Immagine troppo grande per l'anteprima.");

  await press('Apri grande.png');
  expect(viewer()!.textContent).toContain("Immagine troppo grande per l'anteprima.");
  expect(api.attachmentData).not.toHaveBeenCalled();
});

test('the end of a name is never cut off', async () => {
  const api = spyApi();
  const name = `fattura.pdf ${'molto lungo '.repeat(10)}.exe`;
  api.attachments.mockResolvedValue([{ index: 0, name, size: 1, preview: 'none' }]);
  await openPanel(api);
  const tail = panel()!.querySelector('[data-part=tail]')!;
  expect(tail.textContent).toBe('.exe');
  expect(tail.classList.contains('shrink-0')).toBe(true);
  expect(tail.parentElement!.textContent).toBe(name);
  await press(`Apri ${name}`);
  expect(viewer()!.querySelector('[data-part=tail]')!.textContent).toBe('.exe');
});

test.each([
  ['fattura.pdf', 'PDF', 'PDF', undefined],
  ['foto.jpg', undefined, 'JPEG', undefined],
  ['foglio.xlsx', 'XLSX', 'ZIP', undefined],
  ['senza', undefined, undefined, undefined],
  ['fattura.pdf', 'PDF', 'programma', 'il contenuto è un programma'],
  ['fattura.exe', undefined, 'PDF', 'il contenuto è PDF'],
  ['foto.png', 'PDF', 'PNG', 'il contenuto è PNG'],
  ['senza', undefined, 'ZIP', 'il contenuto è ZIP'],
] as const)('%s declared %s and holding %s', async (name, format, kind, said) => {
  const api = spyApi();
  api.attachments.mockResolvedValue([{ index: 0, name, format, kind, size: 1, preview: 'none' }]);
  await openPanel(api);
  const text = within(panel()!).getByRole('listitem').textContent!;
  if (said) expect(text).toContain(said);
  else expect(text).not.toContain('il contenuto è');
});
