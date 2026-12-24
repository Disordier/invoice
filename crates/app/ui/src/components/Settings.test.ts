import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { createControl } from '../lib/mock';
import { deferred, pecResult, renderApp, rows, scriptedApi, settle, spyApi, stubLayout } from '../test/render';

beforeEach(() => stubLayout());
afterEach(() => {
  vi.restoreAllMocks();
  document.documentElement.removeAttribute('data-theme');
  localStorage.clear();
});

const dialog = () => screen.getByRole<HTMLDialogElement>('dialog', { name: 'Impostazioni' });
const inDialog = (name: string | RegExp) => within(dialog()).getByRole('button', { name });
const question = () => screen.queryByRole<HTMLDialogElement>('alertdialog');
const answer = (name: string) => within(question()!).getByRole('button', { name });
const theme = () => within(dialog()).getByRole<HTMLSelectElement>('combobox', { name: 'Tema' });
const view = () => screen.getByRole<HTMLSelectElement>('combobox', { name: 'Vista' });
const sheets = () => {
  const list = within(dialog()).getByRole('list', { name: 'Fogli di stile importati' });
  return within(list)
    .queryAllByRole('listitem')
    .map((item) => item.querySelector('span')!.textContent);
};
const good = () => rows().filter((row) => !row.textContent!.includes('ROTTA'));

async function click(element: Element) {
  await fireEvent.click(element);
  await settle();
}

async function openSettings(api = spyApi()) {
  const rendered = await renderApp(api);
  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  return rendered;
}

/** A window that shows an invoice with the imported stylesheet of the mock. */
async function withSheetInUse() {
  const api = spyApi();
  await api.setSetting('view', JSON.stringify({ kind: 'custom', id: 1 }));
  await renderApp(api);
  await click(good()[0]!);
  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  return api;
}

test('the settings show the folder, the theme and the imported stylesheets', async () => {
  await openSettings();
  expect(dialog().textContent).toContain('/home/prova/Fatture');
  expect(theme().value).toBe('system');
  expect([...theme().options].map((option) => option.text)).toEqual(['Chiaro', 'Scuro', 'Come il sistema']);
  expect(sheets()).toEqual(['Foglio di prova']);
  expect(dialog().textContent!.replace(/\s+/g, ' ')).toContain(
    'Le pagine prodotte da un foglio importato vengono ripulite: script, collegamenti, moduli e risorse esterne sono rimossi.',
  );
  expect(inDialog('Cambia…')).toBeTruthy();
  expect(inDialog('Importa…')).toBeTruthy();
  expect(inDialog('Rimuovi «Foglio di prova»')).toBeTruthy();
  expect(inDialog('Ripristina impostazioni predefinite')).toBeTruthy();
  expect(within(dialog()).getByRole('heading', { name: 'Caselle PEC' })).toBeTruthy();
  // Of the later phases there is nothing.
  expect(dialog().textContent).not.toMatch(/proxy|aggiornament/i);

  await click(inDialog('Chiudi'));
  expect(screen.queryByRole('dialog')).toBeNull();
});

test('another folder is chosen from the settings', async () => {
  const { api } = await openSettings();
  await click(inDialog('Cambia…'));
  expect(api.openFolder).toHaveBeenCalledWith('/home/prova/Altre fatture');
  expect(dialog().textContent).toContain('/home/prova/Altre fatture');
});

test('a folder that cannot be opened is said inside the settings', async () => {
  const api = spyApi();
  api.openFolder.mockRejectedValue({ code: 'cartella', message: 'La cartella non esiste.' });
  await openSettings(api);
  await click(inDialog('Cambia…'));
  expect(within(dialog()).getByRole('alert').textContent).toContain('La cartella non esiste.');
});

test('the theme applies at once and is remembered', async () => {
  const { api } = await openSettings();
  for (const [value, applied] of [
    ['dark', 'dark'],
    ['light', 'light'],
    ['system', undefined],
  ] as const) {
    await fireEvent.change(theme(), { target: { value } });
    await settle();
    expect(document.documentElement.dataset.theme).toBe(applied);
    expect(api.setSetting).toHaveBeenLastCalledWith('theme', value);
  }
});

test('the remembered theme is applied at start', async () => {
  await openSettings(spyApi(createControl('?theme=dark')));
  expect(document.documentElement.dataset.theme).toBe('dark');
  expect(theme().value).toBe('dark');
});

test('an imported stylesheet can be used at once', async () => {
  const { api } = await openSettings();
  await click(inDialog('Importa…'));
  expect(api.importStylesheet).toHaveBeenCalledWith('/home/prova/Ministeriale.xsl');
  expect(sheets()).toEqual(['Foglio di prova', 'Ministeriale']);
  await click(inDialog('Chiudi'));
  await click(good()[0]!);
  expect([...view().options].map((option) => option.text)).toContain('Ministeriale');
});

test('giving up the choice of a stylesheet imports nothing', async () => {
  const api = spyApi();
  api.pickStylesheet.mockResolvedValue(undefined);
  await openSettings(api);
  await click(inDialog('Importa…'));
  expect(api.importStylesheet).not.toHaveBeenCalled();
});

test('why a stylesheet is refused is said inside the settings', async () => {
  const api = spyApi();
  const message = 'Foglio di stile non valido: XML non valido alla riga 2.';
  api.importStylesheet.mockRejectedValueOnce({ code: 'foglio_non_valido', message });
  await openSettings(api);
  await click(inDialog('Importa…'));
  expect(within(dialog()).getByRole('alert').textContent).toContain(message);
  // Gone with the next attempt.
  await click(inDialog('Importa…'));
  expect(within(dialog()).queryByRole('alert')).toBeNull();
});

test('removing a stylesheet is asked first', async () => {
  const { api } = await openSettings();
  await click(inDialog('Rimuovi «Foglio di prova»'));
  expect(question()!.textContent).toContain('Foglio di prova');
  await click(answer('Annulla'));
  expect(question()).toBeNull();
  expect(api.removeStylesheet).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(inDialog('Rimuovi «Foglio di prova»'));

  await click(inDialog('Rimuovi «Foglio di prova»'));
  await click(answer('Rimuovi'));
  expect(api.removeStylesheet).toHaveBeenCalledWith(1);
  expect(sheets()).toEqual([]);
  expect(dialog().textContent).toContain('Nessun foglio importato.');
});

test('removing the stylesheet in use renders the invoice with the Semplificata', async () => {
  const api = await withSheetInUse();
  expect(api.renderInvoice).toHaveBeenLastCalledWith(expect.anything(), { kind: 'custom', id: 1 });
  await click(inDialog('Rimuovi «Foglio di prova»'));
  await click(answer('Rimuovi'));
  expect(api.renderInvoice).toHaveBeenLastCalledWith(expect.anything(), { kind: 'semplificata' });
  expect(view().value).toBe('semplificata');
});

test('a view with a stylesheet that is not there starts as Semplificata, without an error', async () => {
  const api = spyApi();
  await api.setSetting('view', JSON.stringify({ kind: 'custom', id: 99 }));
  await renderApp(api);
  await click(good()[0]!);
  expect(api.renderInvoice).toHaveBeenLastCalledWith(expect.anything(), { kind: 'semplificata' });
  expect(screen.queryByRole('alert')).toBeNull();
});

test('the reset is asked, and says what is not touched', async () => {
  const { api } = await openSettings();
  await click(inDialog('Ripristina impostazioni predefinite'));
  const text = question()!.textContent!.replace(/\s+/g, ' ');
  for (const kept of ['fogli di stile importati', 'indice', 'contrassegni', 'file delle fatture']) {
    expect(text).toContain(kept);
  }
  expect(text).toContain('vista, zoom, tema, larghezza dei riquadri e intervallo tra gli scaricamenti dalla PEC');
  expect(text).toContain('Vengono rimosse anche le caselle PEC con le loro password: i file già scaricati restano.');
  expect(text).toContain("La posizione dell'ultima cartella resta memorizzata solo fino all'apertura di un'altra");
  await click(answer('Annulla'));
  expect(api.resetSettings).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(inDialog('Ripristina impostazioni predefinite'));
});

test('after a reset the window asks for a folder, with the defaults', async () => {
  const { api, events } = scriptedApi();
  await api.setSetting('theme', 'dark');
  await api.setSetting('view', JSON.stringify({ kind: 'completa' }));
  await api.setSetting('zoom', '150');
  await api.setSetting('columns', '[300,500,400]');
  const { app } = await renderApp(api);
  await click(good()[0]!);
  // The events of what the reset stops can come before its answer.
  api.resetSettings.mockRestore();
  const reset = api.resetSettings;
  api.resetSettings = vi.fn(async () => {
    const removal = await reset();
    // As the backend does without a folder; the mock only lists nothing.
    api.listInvoices.mockRejectedValue({ code: 'nessuna_cartella', message: 'Nessuna cartella aperta.' });
    events.finished({ added: 0, updated: 0, removed: 0, unchanged: 0, notInvoices: 0, errors: 0, interrupted: true });
    events.changed();
    await settle();
    return removal;
  });

  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  await click(inDialog('Ripristina impostazioni predefinite'));
  await click(answer('Ripristina'));
  await settle();

  expect(api.resetSettings).toHaveBeenCalledOnce();
  expect(screen.getByRole('heading').textContent).toBe('Scegli la cartella delle fatture');
  expect(screen.queryByRole('grid')).toBeNull();
  expect(screen.queryByRole('dialog')).toBeNull();
  expect(screen.queryByRole('alert')).toBeNull();
  expect(document.documentElement.dataset.theme).toBeUndefined();
  expect(app.view).toEqual({ kind: 'semplificata' });
  expect(app.preview.zoom).toBe(100);
  expect(app.columns).toEqual([264, 440]);
  expect(app.current).toBeNull();
  expect(app.selection).toEqual([]);
  // A late event changes nothing.
  events.changed();
  await settle();
  expect(screen.queryByRole('alert')).toBeNull();

  // The next folder starts from the top, with nothing of before.
  api.listInvoices.mockRestore();
  vi.spyOn(api, 'listInvoices');
  await click(screen.getByRole('button', { name: 'Scegli cartella…' }));
  expect(rows().length).toBeGreaterThan(5);
  expect(api.listInvoices).toHaveBeenCalledWith({}, 0, 200);
});

test('a reset that fails leaves everything, and says why', async () => {
  const api = spyApi();
  api.resetSettings.mockRejectedValue({ code: 'impostazioni', message: "Errore nell'archivio." });
  const { app } = await openSettings(api);
  await click(inDialog('Ripristina impostazioni predefinite'));
  await click(answer('Ripristina'));
  expect(within(dialog()).getByRole('alert').textContent).toContain("Errore nell'archivio.");
  expect(app.library?.folder).toBe('/home/prova/Fatture');
  expect(screen.getByRole('grid')).toBeTruthy();
});

test('after a reset nothing is left of the mailboxes, and a password that may be left is said', async () => {
  const { api, events } = scriptedApi();
  const warning = 'Il portachiavi del sistema non è disponibile.';
  await api.setSetting('pec_interval', '60');
  const { app } = await renderApp(api);
  events.pecFinished([pecResult({ saved: 2, skipped: 1 }), pecResult({ mailboxId: 2, name: 'Studio di Prova', problem: 'No.' })]);
  events.pecProgress({ mailboxId: 1, done: 1, total: 2 });
  await settle();
  expect(app.pecNotice).toBeDefined();
  expect(app.pecSkipped).toHaveLength(1);
  expect(app.pecInterval).toBe(60);
  api.resetSettings.mockResolvedValue({ warning });
  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  await click(inDialog('Ripristina impostazioni predefinite'));
  await click(answer('Ripristina'));

  const nothing = () => {
    expect(app.mailboxes).toEqual([]);
    expect(app.pecInterval).toBe(15);
    expect(app.fetching).toBe(false);
    expect(app.pecProgress).toBeUndefined();
    expect(app.pecNotice).toBeUndefined();
    expect(app.pecProblems).toEqual([]);
    expect(app.pecSkipped).toEqual([]);
  };
  nothing();
  expect(screen.getByRole('alert').textContent).toContain(warning);
  expect(screen.getByRole('alert').className).toContain('alert-warning');
  expect(app.problem).toBeUndefined();
  // The download that the reset has stopped may tell its end later.
  events.pecProgress({ mailboxId: 1, done: 1, total: 2 });
  events.pecFinished([pecResult({ saved: 2, problem: 'Tardi.' }), pecResult({ mailboxId: 2, skipped: 1 })]);
  await settle();
  nothing();

  await click(screen.getByRole('button', { name: 'Chiudi il messaggio' }));
  expect(screen.queryByText(warning)).toBeNull();
});

test('the warning of a reset is said also in the settings, if they stay open', async () => {
  const api = spyApi(createControl('?folder='));
  api.resetSettings.mockResolvedValue({ warning: 'Password rimasta.' });
  await openSettings(api);
  await click(inDialog('Ripristina impostazioni predefinite'));
  await click(answer('Ripristina'));
  expect(within(dialog()).getByText('Password rimasta.')).toBeTruthy();
});

test('a reset that fails reads the mailboxes again: some may be gone', async () => {
  const { api, events } = scriptedApi();
  await openSettings(api);
  events.pecFinished([
    pecResult({ problem: 'Primo.' }),
    pecResult({ mailboxId: 2, name: 'Studio di Prova', problem: 'Secondo.' }),
  ]);
  await settle();
  const [first] = await api.mailboxes();
  api.mailboxes.mockResolvedValue([first!]);
  api.resetSettings.mockRejectedValue({ code: 'pec_portachiavi', message: 'Caselle rimaste: «Ditta Titolare».' });
  await click(inDialog('Ripristina impostazioni predefinite'));
  await click(answer('Ripristina'));
  expect(within(dialog()).getByText(/Caselle rimaste/)).toBeTruthy();
  expect(within(dialog()).getByText('Ditta Titolare: Primo.')).toBeTruthy();
  expect(screen.queryByText('Studio di Prova: Secondo.')).toBeNull();
  expect(within(dialog()).queryByText('Studio di Prova')).toBeNull();
  expect(within(dialog()).getByText('Ditta Titolare')).toBeTruthy();
});

test('an event of the stopped scan that comes late shows no message', async () => {
  const { api, events } = scriptedApi();
  await openSettings(api);
  const state = deferred<{ scanning: boolean }>();
  api.libraryState.mockReturnValue(state.promise);
  api.listInvoices.mockRejectedValue({ code: 'nessuna_cartella', message: 'Nessuna cartella aperta.' });
  await click(inDialog('Ripristina impostazioni predefinite'));
  await click(answer('Ripristina'));

  // The reset has answered; what the folder is now is still on its way.
  events.changed();
  await settle();
  state.resolve({ scanning: false });
  await settle();

  expect(screen.getByRole('heading').textContent).toBe('Scegli la cartella delle fatture');
  expect(screen.queryByRole('alert')).toBeNull();
});

test('a message of before is not repeated inside the settings', async () => {
  const api = spyApi();
  const { app } = await renderApp(api);
  app.problem = 'Di prima.';
  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  expect(within(dialog()).queryByRole('alert')).toBeNull();
  // What goes wrong from here is said, also if it says the same.
  api.openFolder.mockRejectedValue({ code: 'cartella', message: 'Di prima.' });
  await click(inDialog('Cambia…'));
  expect(within(dialog()).getByRole('alert').textContent).toContain('Di prima.');
});

test('while the reset waits nothing else is asked, and after a failure the button has the focus', async () => {
  const api = spyApi();
  const reset = deferred<{ warning?: string }>();
  api.resetSettings.mockReturnValue(reset.promise);
  await openSettings(api);
  await click(inDialog('Ripristina impostazioni predefinite'));
  await click(answer('Ripristina'));

  expect(within(dialog()).getByRole('status').textContent).toContain('Ripristino in corso');
  for (const name of ['Cambia…', 'Importa…', 'Rimuovi «Foglio di prova»', 'Ripristina impostazioni predefinite']) {
    expect(inDialog(name).matches(':disabled')).toBe(true);
  }
  expect(theme().matches(':disabled')).toBe(true);

  reset.reject({ code: 'impostazioni', message: "Errore nell'archivio." });
  await settle();
  expect(within(dialog()).queryByRole('status')).toBeNull();
  expect(theme().matches(':disabled')).toBe(false);
  expect(document.activeElement).toBe(inDialog('Ripristina impostazioni predefinite'));
});

test('a print that was being prepared says nothing after a reset', async () => {
  for (const outcome of ['fails', 'leaves one out'] as const) {
    const api = spyApi();
    const print = deferred<{ leftOut: number }>();
    api.printInvoices.mockReturnValue(print.promise);
    const { app, unmount } = await renderApp(api);
    await click(good()[0]!);
    void app.askPrint([app.current!.id]);
    await settle();
    await click(screen.getByRole('button', { name: 'Impostazioni' }));
    await click(inDialog('Ripristina impostazioni predefinite'));
    await click(answer('Ripristina'));

    if (outcome === 'fails') print.reject({ code: 'nessuna_cartella', message: 'Nessuna cartella aperta.' });
    else print.resolve({ leftOut: 1 });
    await settle();
    expect(screen.queryByRole('alert'), outcome).toBeNull();
    unmount();
  }
});

test('a removed stylesheet goes also if the list cannot be read again', async () => {
  const api = await withSheetInUse();
  api.stylesheets.mockRejectedValue({ code: 'impostazioni', message: "Errore nell'archivio." });
  await click(inDialog('Rimuovi «Foglio di prova»'));
  await click(answer('Rimuovi'));
  expect(sheets()).toEqual([]);
  expect(view().value).toBe('semplificata');
  expect(api.renderInvoice).toHaveBeenLastCalledWith(expect.anything(), { kind: 'semplificata' });
  expect(within(dialog()).getByRole('alert').textContent).toContain("Errore nell'archivio.");
});

test('an imported stylesheet is there also if the list cannot be read again', async () => {
  const api = spyApi();
  await openSettings(api);
  api.stylesheets.mockRejectedValue({ code: 'impostazioni', message: "Errore nell'archivio." });
  await click(inDialog('Importa…'));
  expect(sheets()).toEqual(['Foglio di prova', 'Ministeriale']);
  expect(within(dialog()).getByRole('alert').textContent).toContain("Errore nell'archivio.");
});
