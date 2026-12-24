import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { createControl } from './lib/mock';
import { renderApp, rows, settle, spyApi, stubLayout } from './test/render';

beforeEach(() => stubLayout());
afterEach(() => {
  vi.restoreAllMocks();
  document.documentElement.removeAttribute('data-theme');
});

test('the window has a toolbar and three columns', async () => {
  await renderApp();
  const names = screen.getAllByRole('region').map((region) => region.getAttribute('aria-label'));
  expect(names).toEqual(['Filtri', 'Elenco', 'Anteprima']);
  for (const name of ['Impostazioni', 'Cartella Fatture', 'Aggiorna', 'Legenda', 'Informazioni']) {
    expect(screen.getByRole('button', { name })).toBeTruthy();
  }
  expect(screen.getByRole('button', { name: 'Scarica dalla PEC' })).toBeTruthy();
});

test('without a folder there is the invitation to choose one, and nothing of a list', async () => {
  const { api } = await renderApp(spyApi(createControl('?folder=')));
  expect(screen.getByRole('heading').textContent).toBe('Scegli la cartella delle fatture');
  const names = screen.getAllByRole('button').map((button) => button.getAttribute('aria-label') ?? button.textContent);
  expect(names).toEqual(['Impostazioni', 'Informazioni', 'Scegli cartella…']);
  expect(screen.queryAllByRole('region')).toEqual([]);
  expect(screen.queryByRole('grid')).toBeNull();
  expect(screen.queryByRole('banner')).toBeNull();
  expect(api.listInvoices).not.toHaveBeenCalled();

  await fireEvent.click(screen.getByRole('button', { name: 'Scegli cartella…' }));
  await settle();
  expect(api.openFolder).toHaveBeenCalledWith('/home/prova/Altre fatture');
  expect(rows().length).toBeGreaterThan(5);
});

test('giving up the choice of a folder changes nothing', async () => {
  const api = spyApi(createControl('?folder='));
  api.pickFolder.mockResolvedValue(undefined);
  await renderApp(api);
  await fireEvent.click(screen.getByRole('button', { name: 'Scegli cartella…' }));
  await settle();
  expect(api.openFolder).not.toHaveBeenCalled();
  expect(screen.getByRole('heading').textContent).toBe('Scegli la cartella delle fatture');
});

test('a folder with a problem: the message, and another one can be chosen', async () => {
  const message = 'La cartella non esiste.';
  const { api } = await renderApp(spyApi(createControl(`?folderProblem=${message}`)));
  expect(screen.getByRole('alert').textContent).toContain(message);
  expect(screen.queryByRole('grid')).toBeNull();

  await fireEvent.click(screen.getByRole('button', { name: "Scegli un'altra cartella" }));
  await settle();
  expect(api.openFolder).toHaveBeenCalledWith('/home/prova/Altre fatture');
  expect(screen.queryByText(message)).toBeNull();
  expect(rows().length).toBeGreaterThan(5);
});

test('the invoices already known stay in view when only the update failed', async () => {
  const api = spyApi();
  const message = "L'aggiornamento si è interrotto per un errore imprevisto.";
  api.libraryState.mockResolvedValue({ folder: '/f', folderProblem: message, scanning: false });
  await renderApp(api);
  expect(screen.getByRole('alert').textContent).toContain(message);
  expect(rows().length).toBeGreaterThan(5);
});

test('a folder lost while the application is open', async () => {
  const api = spyApi();
  await renderApp(api);
  const message = 'La cartella non esiste.';
  api.libraryState.mockResolvedValue({ folder: '/f', folderProblem: message, scanning: false });
  const error = { code: 'nessuna_cartella', message: 'La cartella di lavoro non è disponibile.' };
  for (const command of [api.listInvoices, api.facets, api.months]) command.mockRejectedValue(error);
  await fireEvent.click(screen.getByRole('button', { name: '2025' }));
  await settle();
  expect(screen.getByRole('alert').textContent).toContain(message);
  expect(screen.getByRole('button', { name: "Scegli un'altra cartella" })).toBeTruthy();
  expect(screen.queryByRole('grid')).toBeNull();
});

test('a folder that cannot be opened leaves the present one', async () => {
  const { api } = await renderApp();
  api.openFolder.mockRejectedValueOnce({ code: 'file', message: 'Accesso negato.' });
  await fireEvent.click(screen.getByRole('button', { name: 'Cartella Fatture' }));
  await settle();
  expect(screen.getByRole('alert').textContent).toContain('Accesso negato.');
  expect(rows().length).toBeGreaterThan(5);

  await fireEvent.click(screen.getByRole('button', { name: 'Chiudi il messaggio' }));
  expect(screen.queryByRole('alert')).toBeNull();
});

test('the theme follows the setting', async () => {
  await renderApp(spyApi(createControl('?theme=dark')));
  expect(document.documentElement.dataset.theme).toBe('dark');
});

test('the theme is that of the system when the settings cannot be read', async () => {
  const api = spyApi();
  api.getSettings.mockRejectedValue({ code: 'non_disponibile', message: 'x' });
  await renderApp(api);
  expect(document.documentElement.dataset.theme).toBeUndefined();
  expect(screen.queryByRole('alert')).toBeNull();
});

test('the preview tells which invoice is shown', async () => {
  const { app } = await renderApp();
  const preview = screen.getByRole('region', { name: 'Anteprima' });
  expect(preview.textContent).toContain("Seleziona una fattura dall'elenco");
  await fireEvent.click(rows()[2]!);
  expect(preview.textContent).toContain(app.current!.fileName);
});

test('without a folder the settings and the information can be reached', async () => {
  await renderApp(spyApi(createControl('?folder=')));
  for (const name of ['Impostazioni', 'Informazioni']) {
    await fireEvent.click(screen.getByRole('button', { name }));
    await settle();
    const dialog = screen.getByRole('dialog', { name });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Chiudi' }));
    await settle();
    expect(screen.queryByRole('dialog')).toBeNull();
  }
});
