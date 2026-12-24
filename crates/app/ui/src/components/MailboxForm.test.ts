import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { AppState } from '../lib/state.svelte';
import { deferred, renderApp, scriptedApi, settle, spyApi, stubLayout } from '../test/render';

const SECRET = 'segreta-di-prova';

beforeEach(() => stubLayout());
afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

const form = () => screen.queryByRole('dialog', { name: /^(Aggiungi|Modifica) casella$/ });
const button = (name: string) => within(form()!).getByRole<HTMLButtonElement>('button', { name });
const field = (name: string) => within(form()!).getByLabelText<HTMLInputElement>(name);
const password = () => field('Password');
/** What a field says of itself. */
const said = (input: HTMLInputElement) =>
  (input.getAttribute('aria-describedby') ?? '')
    .split(' ')
    .map((id) => document.getElementById(id)?.textContent ?? '')
    .join(' ')
    .trim();
const opener = (name: string) =>
  within(screen.getByRole('region', { name: 'Caselle PEC' })).getByRole('button', { name });

async function click(element: Element) {
  await fireEvent.click(element);
  await settle();
}

const type = (input: HTMLInputElement, value: string) => fireEvent.input(input, { target: { value } });

async function open(name: string, api = spyApi()) {
  const rendered = await renderApp(api);
  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  await click(opener(name));
  return rendered;
}
const add = (api = spyApi()) => open('Aggiungi casella', api);
const edit = (api = spyApi()) => open('Modifica «Ditta Titolare»', api);

async function fill() {
  await type(field('Nome'), ' Nuova ');
  await type(field('Server'), ' imaps.pec.example ');
  await type(field('Utente'), 'nuova@pec.example');
  await type(password(), SECRET);
}

test('a new mailbox: the usual values, and what is wanted', async () => {
  const { api } = await add();
  expect(document.activeElement).toBe(field('Nome'));
  expect([field('Porta').value, field('Cartella').value, field('Attiva').checked]).toEqual(['993', 'INBOX', true]);
  expect([password().type, password().getAttribute('autocomplete'), password().value]).toEqual(['password', 'off', '']);

  await type(field('Porta'), '70000');
  await type(field('Cartella'), ' ');
  await click(button('Salva'));
  expect(api.saveMailbox).not.toHaveBeenCalled();
  for (const name of ['Nome', 'Server', 'Porta', 'Utente', 'Password', 'Cartella']) {
    expect(field(name).getAttribute('aria-invalid'), name).toBe('true');
    expect(said(field(name)), name).not.toBe('');
  }
  expect(document.activeElement).toBe(field('Nome'));
});

test('a new mailbox is saved, and the form closes', async () => {
  const { api } = await add();
  await fill();
  await click(button('Salva'));
  expect(api.saveMailbox).toHaveBeenCalledExactlyOnceWith({
    name: 'Nuova',
    host: 'imaps.pec.example',
    port: 993,
    user: 'nuova@pec.example',
    folder: 'INBOX',
    active: true,
    password: SECRET,
  });
  expect(form()).toBeNull();
  expect(opener('Modifica «Nuova»')).toBeTruthy();
  expect(document.activeElement).toBe(opener('Aggiungi casella'));
});

test('the password of a saved mailbox is not shown, nor sent if it is left empty', async () => {
  const { api } = await edit();
  expect(password().value).toBe('');
  expect(said(password())).toContain('lascia vuoto per non cambiarla');
  await type(field('Nome'), 'Ditta');
  await click(field('Attiva'));
  await click(button('Salva'));
  const [sent] = api.saveMailbox.mock.lastCall!;
  expect(sent).toMatchObject({ id: 1, name: 'Ditta', active: false });
  expect('password' in sent).toBe(false);
  expect(form()).toBeNull();
  expect(document.activeElement).toBe(opener('Modifica «Ditta»'));
});

test('a saved mailbox without a password: it is said, and the rest can be changed', async () => {
  const api = spyApi();
  const [first] = await api.mailboxes();
  api.mailboxes.mockResolvedValue([{ ...first!, hasPassword: false }]);
  await edit(api);
  expect(said(password())).not.toContain('lascia vuoto');
  expect(said(password())).toContain('Nessuna password salvata');
  // The backend takes it: the keychain may only be closed.
  expect(password().required).toBe(false);
  await click(field('Attiva'));
  await click(button('Salva'));
  expect(api.saveMailbox).toHaveBeenCalledWith(expect.objectContaining({ id: 1, active: false }));
  expect(form()).toBeNull();
});

test('another server, port or user wants the password again', async () => {
  const { api } = await edit();
  for (const name of ['Server', 'Porta', 'Utente']) {
    const before = field(name).value;
    await type(field(name), name === 'Porta' ? '1993' : 'altro.example');
    expect(said(password()), name).toContain('inserisci di nuovo la password');
    expect(said(password()), name).not.toContain('lascia vuoto');
    expect(password().required, name).toBe(true);
    await click(button('Prova connessione'));
    await click(button('Salva'));
    expect(document.activeElement).toBe(password());
    await type(field(name), before);
    expect(said(password()), name).toContain('lascia vuoto per non cambiarla');
    expect(password().required, name).toBe(false);
  }
  expect(api.testMailbox).not.toHaveBeenCalled();
  expect(api.saveMailbox).not.toHaveBeenCalled();

  await type(field('Server'), 'altro.example');
  await type(password(), SECRET);
  await click(button('Salva'));
  expect(api.saveMailbox).toHaveBeenCalledWith(expect.objectContaining({ host: 'altro.example', password: SECRET }));
});

test('the connection is tried, also without a name', async () => {
  const { api } = await add();
  await fill();
  await type(field('Nome'), '');
  await click(button('Prova connessione'));
  expect(api.testMailbox).toHaveBeenCalledWith(
    expect.objectContaining({ host: 'imaps.pec.example', password: SECRET }),
  );
  const outcome = within(form()!).getByText('Collegamento riuscito: 128 messaggi');
  expect(outcome.closest('[aria-live="polite"]')).toBeTruthy();
  // It is about what was tried.
  await type(field('Server'), 'altro.example');
  expect(within(form()!).queryByText(/Collegamento riuscito/)).toBeNull();
});

test('a connection that fails says why', async () => {
  const api = spyApi();
  const message = "Il portachiavi non è disponibile. Può essere necessario riavviare l'app.";
  api.testMailbox.mockRejectedValue({ code: 'pec_portachiavi', message });
  await edit(api);
  await click(button('Prova connessione'));
  expect(within(form()!).getByRole('alert').textContent).toContain(message);
});

test('the answer about what is not written any more is not shown', async () => {
  const api = spyApi();
  const answer = deferred<{ messages: number }>();
  api.testMailbox.mockReturnValue(answer.promise);
  await edit(api);
  await click(button('Prova connessione'));
  expect(within(form()!).getByText('Collegamento in corso…')).toBeTruthy();
  await click(button('Prova connessione'));
  expect(api.testMailbox).toHaveBeenCalledOnce();
  await type(field('Cartella'), 'Altra');
  answer.resolve({ messages: 5 });
  await settle();
  expect(within(form()!).queryByText(/Collegamento/)).toBeNull();
});

test('why it is not saved is said in the form, which stays as it is', async () => {
  const api = spyApi();
  const message = 'Esiste già una casella con questo nome.';
  api.saveMailbox.mockRejectedValueOnce({ code: 'casella_doppia', message });
  await add(api);
  await fill();
  await click(button('Salva'));
  expect(within(form()!).getByRole('alert').textContent).toContain(message);
  expect(password().value).toBe(SECRET);
  await click(button('Salva'));
  expect(form()).toBeNull();
});

test('a form closed before the answer: the error is said by the window', async () => {
  const api = spyApi();
  const answer = deferred<never>();
  api.saveMailbox.mockReturnValue(answer.promise);
  const { app } = await add(api);
  await fill();
  await click(button('Salva'));
  await click(button('Salva'));
  expect(api.saveMailbox).toHaveBeenCalledOnce();
  await click(button('Annulla'));
  expect(form()).toBeNull();
  answer.reject({ code: 'pec_portachiavi', message: 'Portachiavi chiuso.' });
  await settle();
  expect(app.problem).toBe('Portachiavi chiuso.');
});

test('a download that starts meanwhile: a saved mailbox waits, a new one does not', async () => {
  const { api, events } = scriptedApi();
  const { unmount } = await edit(api);
  events.pecProgress({ mailboxId: 1, done: 1, total: 9 });
  await settle();
  expect(button('Salva').disabled).toBe(true);
  expect(within(form()!).getByText(/Scaricamento in corso/)).toBeTruthy();
  for (const name of ['Server', 'Porta', 'Utente', 'Cartella']) expect(field(name).disabled, name).toBe(true);
  events.pecFinished([]);
  await settle();
  expect(button('Salva').disabled).toBe(false);
  expect(field('Server').disabled).toBe(false);
  unmount();

  const other = scriptedApi();
  await add(other.api);
  other.events.pecProgress({ mailboxId: 1, done: 1, total: 9 });
  await settle();
  expect(button('Salva').disabled).toBe(false);
  expect(field('Server').disabled).toBe(false);
});

test('the password is nowhere but in the open form', async () => {
  const logs = (['log', 'info', 'warn', 'error', 'debug'] as const).map((name) =>
    vi.spyOn(console, name).mockImplementation(() => {}),
  );
  const api = spyApi();
  api.saveMailbox.mockRejectedValueOnce({ code: 'pec_portachiavi', message: 'Portachiavi chiuso.' });
  const { app } = await add(api);
  /** All that the components can read of the state. */
  const state = () => {
    const getters = Object.entries(Object.getOwnPropertyDescriptors(AppState.prototype)).filter(([, { get }]) => get);
    expect(getters.length).toBeGreaterThan(20);
    return JSON.stringify(getters.map(([name]) => app[name as keyof AppState]));
  };
  const nowhere = () => {
    expect(state()).not.toContain(SECRET);
    expect(JSON.stringify({ ...localStorage })).not.toContain(SECRET);
    expect(document.documentElement.outerHTML).not.toContain(SECRET);
    expect(JSON.stringify(logs.flatMap((log) => log.mock.calls))).not.toContain(SECRET);
    for (const [, value] of api.setSetting.mock.calls) expect(value).not.toContain(SECRET);
  };
  await fill();
  await click(button('Prova connessione'));
  await click(button('Salva'));
  nowhere();

  // Closed and opened again, it is empty.
  await click(button('Annulla'));
  await click(opener('Aggiungi casella'));
  expect(password().value).toBe('');
  await fill();
  await click(button('Salva'));
  expect(form()).toBeNull();
  nowhere();
});
