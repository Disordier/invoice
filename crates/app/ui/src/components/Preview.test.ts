import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { BROKEN_HASH, createControl, createMock } from '../lib/mock';
import type { Row, ViewRef } from '../lib/types';
import { deferred, renderApp, rows, scanReport, scriptedApi, settle, spyApi, stubLayout } from '../test/render';

beforeEach(() => stubLayout());
afterEach(() => vi.restoreAllMocks());

const frames = () => [...document.querySelectorAll('iframe')];
const frame = () => {
  expect(frames()).toHaveLength(1);
  return frames()[0]!;
};
const selector = () => screen.getByRole<HTMLSelectElement>('combobox', { name: 'Vista' });
const slider = () => screen.getByRole<HTMLInputElement>('slider', { name: 'Zoom' });
const button = (name: string) => screen.getByRole('button', { name });
const pane = () => screen.getByRole('region', { name: 'Anteprima' });
const saved = (api: ReturnType<typeof spyApi>, name: string) =>
  api.setSetting.mock.calls.filter(([key]) => key === name).map(([, value]) => value);

/** The first rows whose file can be read. */
const good = () => rows().filter((row) => !row.textContent!.includes('ROTTA'));

async function open(row: HTMLElement) {
  await fireEvent.click(row);
  await settle();
}

async function choose(label: string) {
  const option = [...selector().options].find((option) => option.text === label)!;
  await fireEvent.change(selector(), { target: { value: option.value } });
  await settle();
}

async function slide(value: number) {
  await fireEvent.input(slider(), { target: { value } });
  await fireEvent.change(slider(), { target: { value } });
}

test('the invoice is only in a frame without any permission', async () => {
  const api = spyApi();
  const page = '<p id="fattura">SEGNO</p><script>window.x=1</script>';
  api.renderInvoice.mockResolvedValue(page);
  const { app } = await renderApp(api);
  await open(good()[0]!);

  expect(api.renderInvoice).toHaveBeenCalledExactlyOnceWith(app.current!.id, { kind: 'semplificata' });
  expect(frame().getAttribute('sandbox')).toBe('');
  expect(frame().getAttribute('srcdoc')).toBe(page);
  expect(frame().hasAttribute('src')).toBe(false);
  expect(frame().hasAttribute('allow')).toBe(false);
  expect(frame().getAttribute('referrerpolicy')).toBe('no-referrer');
  expect(frame().title).toBe('Anteprima della fattura');
  expect('x' in window).toBe(false);

  // Nowhere else, neither as elements nor as text.
  expect(document.querySelector('#fattura')).toBeNull();
  const rest = document.documentElement.cloneNode(true) as HTMLElement;
  rest.querySelector('iframe')!.remove();
  expect(rest.outerHTML).not.toContain('SEGNO');
  expect(rest.outerHTML).not.toContain('window.x');
});

test('a page that tries everything has no more than the frame', async () => {
  const { title } = document;
  await renderApp(spyApi(createControl('?page=hostile')));
  await open(good()[0]!);
  expect(frame().getAttribute('sandbox')).toBe('');
  expect(document.title).toBe(title);
  const rest = document.documentElement.cloneNode(true) as HTMLElement;
  rest.querySelector('iframe')!.remove();
  expect(rest.outerHTML).not.toContain('http://127.0.0.1');
});

test('the name of the file is above the preview', async () => {
  const { app } = await renderApp();
  await open(good()[0]!);
  const heading = screen.getByRole('heading', { name: app.current!.fileName });
  expect(pane().contains(heading)).toBe(true);
  expect(heading.title).toBe(app.current!.path);
});

test('of a file attached to a message the name tells also which message', async () => {
  const api = spyApi();
  const row = (await api.listInvoices({}, 0, 2)).rows[1]!;
  const inside = { ...row, fileName: 'IT99999999999_00001.xml', path: 'posta/a.eml', insideEmail: 'a.eml' };
  api.listInvoices.mockResolvedValue({ total: 1, rows: [inside] });
  await renderApp(api);
  await open(rows()[0]!);
  const heading = within(pane()).getByRole('heading');
  expect(heading.textContent).toBe('IT99999999999_00001.xml (in a.eml)');
  expect(heading.title).toBe('posta/a.eml');
  // Exported, it is the invoice and not the message.
  await fireEvent.click(screen.getByRole('button', { name: 'Esporta HTML' }));
  await settle();
  expect(api.htmlName).toHaveBeenCalledWith('IT99999999999_00001.xml');
});

test('an error is told in place of the invoice, and another view can be tried', async () => {
  const { api } = await renderApp();
  await open(rows().find((row) => row.textContent!.includes('ROTTA'))!);
  expect(screen.getByRole('alert').textContent).toContain('Accesso al file o alla cartella negato.');
  expect(pane().contains(screen.getByRole('alert'))).toBe(true);
  expect(frames()).toEqual([]);
  expect(selector().disabled).toBe(false);

  api.renderInvoice.mockResolvedValue('<p>ora sì</p>');
  await choose('Completa');
  expect(api.renderInvoice).toHaveBeenLastCalledWith({ hash: BROKEN_HASH, body: 0 }, { kind: 'completa' });
  expect(frame().getAttribute('srcdoc')).toBe('<p>ora sì</p>');
  expect(screen.queryByRole('alert')).toBeNull();

  await open(good()[0]!);
  expect(frames()).toHaveLength(1);
});

test('the views are the two own ones and those imported', async () => {
  const { app, api } = await renderApp();
  await open(good()[0]!);
  expect([...selector().options].map(({ text }) => text)).toEqual(['Semplificata', 'Completa', 'Foglio di prova']);
  expect(selector().selectedOptions[0]!.text).toBe('Semplificata');

  await choose('Foglio di prova');
  const custom: ViewRef = { kind: 'custom', id: 1 };
  expect(api.renderInvoice).toHaveBeenLastCalledWith(app.current!.id, custom);
  expect(app.view).toEqual(custom);
  await choose('Completa');
  expect(saved(api, 'view').map((value) => JSON.parse(value))).toEqual([custom, { kind: 'completa' }]);

  // It stays for the next invoice.
  await open(good()[1]!);
  expect(api.renderInvoice).toHaveBeenLastCalledWith(app.current!.id, { kind: 'completa' });
  expect(api.renderInvoice).toHaveBeenCalledTimes(4);
});

test('the name of a stylesheet is only text', async () => {
  const api = spyApi();
  api.stylesheets.mockResolvedValue([{ id: 7, name: '<b>Mio</b>' }]);
  await renderApp(api);
  await open(good()[0]!);
  expect([...selector().options].at(-1)!.text).toBe('<b>Mio</b>');
});

test('the view and the zoom of the last time', async () => {
  const api = spyApi();
  api.getSettings.mockResolvedValue({ view: '{"kind":"custom","id":1}', zoom: '150' });
  await renderApp(api);
  await open(good()[0]!);
  expect(selector().selectedOptions[0]!.text).toBe('Foglio di prova');
  expect(slider().value).toBe('150');
  expect(api.renderInvoice).toHaveBeenCalledExactlyOnceWith(expect.anything(), { kind: 'custom', id: 1 });
});

test.each([
  ['{"kind":', 'abc'],
  ['"completa"', '1000'],
  ['{"kind":"altra"}', '0'],
  ['{"kind":"custom","id":99}', ''],
])('settings that make no sense: %s, %s', async (view, zoom) => {
  const api = spyApi();
  api.getSettings.mockResolvedValue({ view, zoom });
  await renderApp(api);
  await open(good()[0]!);
  expect(selector().selectedOptions[0]!.text).toBe('Semplificata');
  expect(slider().value).toBe('100');
  expect(frames()).toHaveLength(1);
});

test('without the list of the stylesheets the own views are there', async () => {
  const api = spyApi();
  api.stylesheets.mockRejectedValue({ code: 'impostazioni', message: 'x' });
  await renderApp(api);
  await open(good()[0]!);
  expect([...selector().options].map(({ text }) => text)).toEqual(['Semplificata', 'Completa']);
});

test('only the answer to the last question is shown', async () => {
  const api = spyApi();
  const answers = Array.from({ length: 3 }, () => deferred<string>());
  for (const { promise } of answers) api.renderInvoice.mockReturnValueOnce(promise);
  await renderApp(api);
  await open(good()[0]!);
  await open(good()[1]!);
  await choose('Completa');
  expect(api.renderInvoice).toHaveBeenCalledTimes(3);
  expect(frames()).toEqual([]);

  answers[1]!.resolve('seconda');
  await settle();
  expect(frames()).toEqual([]);
  answers[2]!.resolve('terza');
  await settle();
  answers[0]!.resolve('prima');
  await settle();
  expect(frame().getAttribute('srcdoc')).toBe('terza');
});

test('while another invoice is on its way the previous one is not shown', async () => {
  const { api } = await renderApp();
  await open(good()[0]!);
  const slow = deferred<string>();
  api.renderInvoice.mockReturnValueOnce(slow.promise);
  await open(good()[1]!);
  expect(frames()).toEqual([]);
  expect(screen.getByLabelText("Preparazione dell'anteprima")).toBeTruthy();
  slow.resolve('nuova');
  await settle();
  expect(frame().getAttribute('srcdoc')).toBe('nuova');
});

test('the frame stays as it is while the list is refreshed and the flags change', async () => {
  const { api, events } = scriptedApi();
  const { app } = await renderApp(api);
  await open(good()[0]!);
  const before = frame();
  const { current } = app;

  await app.toggleFlag(app.current!);
  await settle();
  events.changed();
  events.changed();
  events.finished(scanReport());
  await settle();
  expect(app.current).not.toBe(current);
  expect(frame()).toBe(before);
  expect(api.renderInvoice).toHaveBeenCalledTimes(1);

  // Nor does choosing again the same.
  await open(good()[0]!);
  expect(frame()).toBe(before);
  expect(api.renderInvoice).toHaveBeenCalledTimes(1);
});

test('reloading makes a new frame, also with the same page', async () => {
  const { app, api } = await renderApp();
  await open(good()[0]!);
  const before = frame();
  await fireEvent.click(button("Ricarica l'anteprima"));
  await settle();
  expect(api.renderInvoice).toHaveBeenCalledTimes(2);
  expect(api.renderInvoice).toHaveBeenLastCalledWith(app.current!.id, { kind: 'semplificata' });
  expect(frame()).not.toBe(before);
  expect(frame().getAttribute('srcdoc')).toBe(before.getAttribute('srcdoc'));
});

test('the zoom goes from 50 to 300, comes back to 100 and is remembered', async () => {
  const { api } = await renderApp();
  await open(good()[0]!);
  const before = frame();
  const zoom = () => {
    const { transform, width, height } = frame().parentElement!.style;
    return [transform, width, height];
  };
  expect([slider().min, slider().max, slider().value]).toEqual(['50', '300', '100']);

  await fireEvent.input(slider(), { target: { value: 200 } });
  expect(zoom()).toEqual(['scale(2)', '50%', '50%']);
  // Not at each step of the movement.
  expect(saved(api, 'zoom')).toEqual([]);
  await slide(300);
  expect(zoom()[0]).toBe('scale(3)');
  await slide(50);
  expect(zoom()).toEqual(['scale(0.5)', '200%', '200%']);
  await fireEvent.click(button("Riporta lo zoom al 100%"));
  expect(zoom()).toEqual(['scale(1)', '100%', '100%']);
  expect(slider().value).toBe('100');
  expect(saved(api, 'zoom')).toEqual(['300', '50', '100']);

  // Neither the invoice nor its frame have changed.
  expect(frame()).toBe(before);
  expect(api.renderInvoice).toHaveBeenCalledTimes(1);
});

test('choices that cannot be saved are used all the same', async () => {
  const api = spyApi();
  api.setSetting.mockRejectedValue({ code: 'impostazioni', message: 'x' });
  await renderApp(api);
  await open(good()[0]!);
  await slide(200);
  await choose('Completa');
  expect(slider().value).toBe('200');
  expect(selector().selectedOptions[0]!.text).toBe('Completa');
  expect(screen.queryByRole('alert')).toBeNull();
});

// The signatures.

const panel = () => screen.queryByRole('region', { name: 'Dati di firma' });
/** Shows only the invoice that is like this. */
async function openLike(condition: Partial<Row>, changes: Partial<Row> = {}) {
  const api = spyApi();
  const { rows: all } = await api.listInvoices({}, 0, 2000);
  const matches = (row: Row) => Object.entries(condition).every(([key, value]) => row[key as keyof Row] === value);
  const found = all.filter((row) => row.id.hash !== BROKEN_HASH && matches(row)).slice(0, 2).map((row) => ({ ...row, ...changes }));
  api.listInvoices.mockResolvedValue({ total: found.length, rows: found });
  await renderApp(api);
  await open(rows()[0]!);
  return { api, found };
}

test('the panel of the signatures is only for a signed or timestamped invoice', async () => {
  const { api } = await openLike({ signed: false, timestamped: false });
  expect(screen.queryByRole('button', { name: 'Firma' })).toBeNull();
  expect(api.signatures).not.toHaveBeenCalled();
});

test('a timestamp without a signature has the panel too', async () => {
  await openLike({ timestamped: true }, { signed: false });
  expect(button('Firma')).toBeTruthy();
});

test('the panel tells who signed, when and with which outcome, when it is asked', async () => {
  const { api, found } = await openLike({ signed: true });
  expect(api.signatures).not.toHaveBeenCalled();
  expect(panel()).toBeNull();
  api.signatures.mockResolvedValue({
    signatures: [
      {
        kind: 'CAdES',
        subject: 'CN=<b>Maria</b>, O=Prova',
        issuer: 'CN=Autorità di Prova',
        signingTime: '2026-03-02T10:15:00Z',
        result: 'valida',
      },
      { kind: 'CAdES', subject: 'CN=Luigi', result: 'non valida' },
      { kind: 'XAdES', result: 'non verificata', reason: 'verifica non disponibile' },
    ],
    timestamps: [{ time: '2026-03-02T10:16:30Z', policy: '1.2.3.4' }],
    notes: ['Nota: prima.', 'Nota: seconda.'],
  });

  await fireEvent.click(button('Firma'));
  await settle();
  expect(api.signatures).toHaveBeenCalledExactlyOnceWith(found[0]!.id.hash);
  expect(button('Firma').getAttribute('aria-expanded')).toBe('true');
  const [first, second, third] = [...panel()!.querySelectorAll('li')].map((item) => item.textContent!.replace(/\s+/g, ' '));
  expect(first).toContain('CN=<b>Maria</b>, O=Prova');
  expect(panel()!.querySelector('b')).toBeNull();
  expect(first).toContain('CN=Autorità di Prova');
  expect(first).toContain('02/03/2026 10:15:00 UTC');
  expect(first).toMatch(/Esito: ?valida/);
  expect(second).toMatch(/Esito: ?non valida/);
  expect(second).toMatch(/Emittente: ?non indicato/);
  expect(second).toMatch(/Data: ?non indicata/);
  expect(third).toMatch(/Esito: ?non verificata: verifica non disponibile/);
  const text = panel()!.textContent!;
  expect(text).toContain('Marche temporali (non verificate)');
  expect(text).toContain('02/03/2026 10:16:30 UTC');
  expect(text).toContain('1.2.3.4');
  expect(text).toContain('Nota: prima.');
  expect(text).toContain('Nota: seconda.');

  await fireEvent.click(button('Firma'));
  expect(panel()).toBeNull();
});

test('the file is not read again while the list is refreshed', async () => {
  const { api, events } = scriptedApi();
  // As from the backend, each answer is made of new objects.
  const list = api.listInvoices.getMockImplementation() ?? createMock().listInvoices;
  api.listInvoices.mockImplementation(async (...args) => structuredClone(await list(...args)));
  const { app } = await renderApp(api);
  const signed = rows().find((row) => row.querySelector('[aria-label=Firmata]'))!;
  await open(signed);
  await fireEvent.click(button('Firma'));
  await settle();
  const before = panel()!.querySelector('li');
  const { current } = app;
  for (let i = 0; i < 3; i++) {
    events.changed();
    await settle();
  }
  await app.toggleFlag(app.current!);
  await settle();
  expect(app.current).not.toBe(current);
  expect(api.signatures).toHaveBeenCalledTimes(1);
  expect(panel()!.querySelector('li')).toBe(before);
});

test('another invoice closes the panel', async () => {
  const { api } = await openLike({ signed: true });
  await fireEvent.click(button('Firma'));
  await settle();
  expect(panel()).toBeTruthy();
  await open(rows()[1]!);
  expect(panel()).toBeNull();
  expect(api.signatures).toHaveBeenCalledTimes(1);
});

test('signatures that cannot be read leave the preview', async () => {
  const { api } = await openLike({ signed: true });
  api.signatures.mockRejectedValue({ code: 'file_assente', message: 'Il file non è più nella cartella.' });
  await fireEvent.click(button('Firma'));
  await settle();
  expect(panel()!.textContent).toContain('Il file non è più nella cartella.');
  expect(frames()).toHaveLength(1);
});

test('the invoice is exported in the chosen view, with the name of its file', async () => {
  const { app, api } = await renderApp();
  await open(good()[0]!);
  await choose('Completa');
  await fireEvent.click(button('Esporta HTML'));
  await settle();
  const name = `${app.current!.fileName}.html`;
  expect(api.pickSavePath).toHaveBeenCalledExactlyOnceWith(name);
  expect(api.exportHtml).toHaveBeenCalledExactlyOnceWith(app.current!.id, { kind: 'completa' }, `/home/prova/${name}`);
});

test('without a place to save it nothing is exported, and what goes wrong is told', async () => {
  const { api } = await renderApp();
  await open(good()[0]!);
  api.pickSavePath.mockResolvedValueOnce(undefined);
  await fireEvent.click(button('Esporta HTML'));
  await settle();
  expect(api.exportHtml).not.toHaveBeenCalled();

  api.exportHtml.mockRejectedValueOnce({ code: 'file', message: 'Accesso al file o alla cartella negato.' });
  await fireEvent.click(button('Esporta HTML'));
  await settle();
  expect(screen.getByRole('alert').textContent).toContain('Accesso al file o alla cartella negato.');
});

test('the file of the invoice is shown in its folder', async () => {
  const { app, api } = await renderApp();
  await open(good()[0]!);
  await fireEvent.click(button('Mostra nella cartella'));
  await settle();
  expect(api.reveal).toHaveBeenCalledExactlyOnceWith(app.current!.id.hash);

  api.reveal.mockRejectedValueOnce({ code: 'mostra', message: 'Impossibile aprire il gestore dei file.' });
  await fireEvent.click(button('Mostra nella cartella'));
  await settle();
  expect(screen.getByRole('alert').textContent).toContain('Impossibile aprire il gestore dei file.');
});
