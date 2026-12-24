/// <reference types="node" />
import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { createControl } from '../lib/mock';
import { deferred, pecResult, renderApp, scriptedApi, settle, spyApi, stubLayout } from '../test/render';

beforeEach(() => stubLayout());
afterEach(() => vi.restoreAllMocks());

const panel = () => within(screen.getByRole('region', { name: 'Caselle PEC' }));
const inPanel = (name: string) => panel().getByRole<HTMLButtonElement>('button', { name });
const items = () =>
  panel()
    .queryAllByRole('listitem')
    .map((item) => item.textContent!.replace(/\s+/g, ' ').trim());
const question = () => screen.queryByRole('alertdialog');
const answer = (name: string) => within(question()!).getByRole('button', { name });
const interval = () => panel().getByRole<HTMLSelectElement>('combobox', { name: 'Scarica ogni' });

async function click(element: Element) {
  await fireEvent.click(element);
  await settle();
}

async function openSettings(api = spyApi()) {
  const rendered = await renderApp(api);
  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  return rendered;
}

test('the mailboxes, with what can be done with each', async () => {
  const api = spyApi();
  const [first, second] = await api.mailboxes();
  api.mailboxes.mockResolvedValue([first!, { ...second!, active: false, hasPassword: false }]);
  await openSettings(api);
  expect(items()[0]).toMatch(/^Ditta Titolare Attiva/);
  expect(items()[0]).not.toContain('Senza password');
  expect(items()[1]).toMatch(/^Studio di Prova Non attiva Senza password/);
  const actions = ['Modifica «Ditta Titolare»', 'Riscarica tutto da «Ditta Titolare»', 'Rimuovi «Ditta Titolare»'];
  for (const name of [...actions, 'Aggiungi casella']) expect(inPanel(name).disabled).toBe(false);
});

test('without mailboxes', async () => {
  await openSettings(spyApi(createControl('?mailboxes=none')));
  expect(panel().getByText('Nessuna casella.')).toBeTruthy();
});

test('mailboxes that could not be read are asked again when the settings open', async () => {
  const api = spyApi();
  const mailboxes = await api.mailboxes();
  api.mailboxes.mockRejectedValue({ code: 'impostazioni', message: 'Archivio non leggibile.' });
  await openSettings(api);
  expect(panel().getByRole('alert').textContent).toContain('Archivio non leggibile.');
  expect(panel().queryByText('Nessuna casella.')).toBeNull();
  await click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Chiudi' }));
  api.mailboxes.mockResolvedValue(mailboxes);
  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  expect(items()).toHaveLength(2);
});

test('removing is asked first, and says that the files stay', async () => {
  const { api } = await openSettings();
  await click(inPanel('Rimuovi «Studio di Prova»'));
  expect(question()!.textContent).toContain('Studio di Prova');
  expect(question()!.textContent).toMatch(/file già scaricati restano/);
  await click(answer('Annulla'));
  expect(api.deleteMailbox).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(inPanel('Rimuovi «Studio di Prova»'));

  await click(inPanel('Rimuovi «Studio di Prova»'));
  await click(answer('Rimuovi'));
  expect(api.deleteMailbox).toHaveBeenCalledWith(2);
  expect(items()).toHaveLength(1);
  expect(document.activeElement).toBe(inPanel('Aggiungi casella'));
});

test('a password that may be left in the keychain is a warning, not an error', async () => {
  const api = spyApi();
  api.deleteMailbox.mockResolvedValue({ warning: 'Il portachiavi del sistema non è disponibile.' });
  await openSettings(api);
  await click(inPanel('Rimuovi «Studio di Prova»'));
  await click(answer('Rimuovi'));
  const warning = panel().getByRole('alert');
  expect(warning.textContent).toContain('Il portachiavi del sistema non è disponibile.');
  expect(warning.className).toContain('alert-warning');
  expect(warning.className).not.toContain('alert-error');
  expect(items()).toHaveLength(1);
});

test('the last mailbox removed takes the button and the problems away', async () => {
  const { api, events } = scriptedApi();
  await openSettings(api);
  events.pecFinished([
    pecResult({ skipped: 1 }),
    pecResult({ mailboxId: 2, name: 'Studio di Prova', problem: 'Password rifiutata.' }),
  ]);
  await settle();
  expect(panel().getByText('Studio di Prova: Password rifiutata.')).toBeTruthy();
  expect(panel().getByText(/^Ditta Titolare: 1 messaggio saltato/)).toBeTruthy();
  for (const name of ['Studio di Prova', 'Ditta Titolare']) {
    await click(inPanel(`Rimuovi «${name}»`));
    await click(answer('Rimuovi'));
  }
  expect(screen.queryByText('Studio di Prova: Password rifiutata.')).toBeNull();
  expect(screen.queryByText(/messaggio saltato/)).toBeNull();
  expect(screen.queryByRole('button', { name: 'Scarica dalla PEC' })).toBeNull();
});

test('downloading everything again is asked first', async () => {
  const { api } = await openSettings();
  await click(inPanel('Riscarica tutto da «Ditta Titolare»'));
  expect(question()!.textContent).toContain('Ditta Titolare');
  await click(answer('Annulla'));
  expect(api.refetchAll).not.toHaveBeenCalled();
  await click(inPanel('Riscarica tutto da «Ditta Titolare»'));
  await click(answer('Riscarica tutto'));
  expect(api.refetchAll).toHaveBeenCalledExactlyOnceWith(1);
  expect(screen.getByRole('button', { name: 'Ferma' })).toBeTruthy();
});

test('downloading everything again, once accepted, counts the skipped messages of that mailbox from the start', async () => {
  const { api, events } = scriptedApi();
  await openSettings(api);
  const told = () => panel().queryAllByText(/messagg.*saltat/).map((text) => text.textContent!.split(',')[0]);
  const refetch = async () => {
    await click(inPanel('Riscarica tutto da «Ditta Titolare»'));
    await click(answer('Riscarica tutto'));
  };
  events.pecFinished([pecResult({ skipped: 2 }), pecResult({ mailboxId: 2, name: 'Studio di Prova', skipped: 1 })]);
  await settle();
  const both = ['Ditta Titolare: 2 messaggi saltati', 'Studio di Prova: 1 messaggio saltato'];
  expect(told()).toEqual(both);

  api.refetchAll.mockRejectedValueOnce({ code: 'interno', message: 'Non riuscito.' });
  await refetch();
  expect(told()).toEqual(both);
  if (question()) await click(answer('Annulla'));

  api.refetchAll.mockResolvedValue(undefined);
  await refetch();
  expect(told()).toEqual([both[1]]);
  events.pecFinished([pecResult({ skipped: 2 })]);
  await settle();
  expect(told()).toEqual([both[1], both[0]]);
});

test('during a download the mailboxes are not changed, and it is said why', async () => {
  const { api, events } = scriptedApi();
  await openSettings(api);
  events.pecProgress({ mailboxId: 1, done: 1, total: 9 });
  await settle();
  for (const action of ['Modifica', 'Riscarica tutto da', 'Rimuovi']) {
    const button = inPanel(`${action} «Ditta Titolare»`);
    expect(button.disabled).toBe(true);
    expect(button.title).toContain('scaricamento');
  }
  expect(panel().getByText(/Scaricamento in corso/)).toBeTruthy();
  expect(inPanel('Aggiungi casella').disabled).toBe(false);
  events.pecFinished([pecResult({ saved: 2 })]);
  await settle();
  expect(inPanel('Rimuovi «Ditta Titolare»').disabled).toBe(false);
  // The window behind cannot be read now.
  expect(panel().getByText('2 nuove fatture scaricate')).toBeTruthy();
});

test('what the backend refuses is said in its own words', async () => {
  const api = spyApi();
  const message = 'È in corso uno scaricamento dalle caselle PEC.';
  api.deleteMailbox.mockRejectedValue({ code: 'pec_in_corso', message });
  api.refetchAll.mockRejectedValue({ code: 'nessuna_cartella', message: 'Nessuna cartella aperta.' });
  await openSettings(api);
  await click(inPanel('Rimuovi «Ditta Titolare»'));
  await click(answer('Rimuovi'));
  expect(panel().getByRole('alert').textContent).toContain(message);
  expect(items()).toHaveLength(2);
  await click(inPanel('Riscarica tutto da «Ditta Titolare»'));
  await click(answer('Riscarica tutto'));
  expect(panel().getByRole('alert').textContent).toContain('Nessuna cartella aperta.');
});

test('what comes of an action after the settings are closed is said by the window', async () => {
  const unhandled = vi.fn();
  process.on('unhandledRejection', unhandled);
  try {
    const error = { code: 'pec_portachiavi', message: 'Portachiavi chiuso.' };
    const warning = 'La password può esservi rimasta.';
    const ask = async (name: string, confirm: string) => {
      await click(inPanel(name));
      await click(answer(confirm));
    };
    const cases = [
      {
        command: 'deleteMailbox',
        start: () => ask('Rimuovi «Ditta Titolare»', 'Rimuovi'),
        end: (wait: ReturnType<typeof deferred<any>>) => wait.resolve({ warning }),
        said: { warning, problem: undefined },
      },
      {
        command: 'deleteMailbox',
        start: () => ask('Rimuovi «Ditta Titolare»', 'Rimuovi'),
        end: (wait: ReturnType<typeof deferred<any>>) => wait.reject(error),
        said: { warning: undefined, problem: error.message },
      },
      {
        command: 'refetchAll',
        start: () => ask('Riscarica tutto da «Ditta Titolare»', 'Riscarica tutto'),
        end: (wait: ReturnType<typeof deferred<any>>) => wait.reject(error),
        said: { warning: undefined, problem: error.message },
      },
      {
        command: 'setSetting',
        start: () => fireEvent.change(interval(), { target: { value: '60' } }),
        end: (wait: ReturnType<typeof deferred<any>>) => wait.reject(error),
        said: { warning: undefined, problem: error.message },
      },
    ] as const;
    for (const { command, start, end, said } of cases) {
      const { app, api, unmount } = await openSettings();
      const wait = deferred<any>();
      api[command].mockReturnValue(wait.promise);
      await start();
      await click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Chiudi' }));
      expect(screen.queryByRole('dialog')).toBeNull();
      end(wait);
      await settle();
      expect({ warning: app.warning, problem: app.problem }, command).toEqual(said);
      expect(screen.getByRole('alert').textContent).toContain(said.warning ?? said.problem);
      unmount();
    }
    expect(unhandled).not.toHaveBeenCalled();
  } finally {
    process.off('unhandledRejection', unhandled);
  }
});

test('a download that succeeds tells that there is a password, without asking the keychain again', async () => {
  const { api, events } = scriptedApi();
  const missing = (await api.mailboxes()).map((mailbox) => ({ ...mailbox, hasPassword: false }));
  api.mailboxes.mockResolvedValue(missing);
  await openSettings(api);
  const badges = () =>
    panel()
      .getAllByRole('listitem')
      .map((item) => within(item).queryByText('Senza password') !== null);
  expect(badges()).toEqual([true, true]);
  api.mailboxes.mockClear();

  // Neither of these tells that the password was read.
  events.pecFinished([
    pecResult({ problem: 'Manca la password della casella.' }),
    pecResult({ mailboxId: 2, name: 'Studio di Prova', interrupted: true }),
  ]);
  await settle();
  expect(badges()).toEqual([true, true]);

  events.pecFinished([
    pecResult(),
    pecResult({ mailboxId: 2, name: 'Studio di Prova', problem: 'Manca la password della casella.' }),
  ]);
  await settle();
  expect(api.mailboxes).not.toHaveBeenCalled();
  expect(badges()).toEqual([false, true]);
});

test('whether there is a password is read again when the settings open', async () => {
  const api = spyApi();
  const all = await api.mailboxes();
  api.mailboxes.mockResolvedValue(all.map((mailbox) => ({ ...mailbox, hasPassword: false })));
  await openSettings(api);
  const badges = () => panel().queryAllByText('Senza password').length;
  expect(badges()).toBe(2);
  await click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Chiudi' }));
  api.mailboxes.mockResolvedValue(all);
  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  expect(badges()).toBe(0);
  await click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Chiudi' }));

  // If they cannot be read again, those known stay.
  api.mailboxes.mockRejectedValue({ code: 'impostazioni', message: 'Archivio non leggibile.' });
  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  expect(items()).toHaveLength(2);
});

test('the interval: 15 minutes unless it was chosen, or never', async () => {
  const { api, app } = await openSettings();
  expect(interval().value).toBe('15');
  expect([...interval().options].map(({ text }) => text)).toContain('mai');
  await fireEvent.change(interval(), { target: { value: '60' } });
  await settle();
  expect(api.setSetting).toHaveBeenLastCalledWith('pec_interval', '60');
  await fireEvent.change(interval(), { target: { value: '0' } });
  await settle();
  expect(api.setSetting).toHaveBeenLastCalledWith('pec_interval', '0');
  expect(interval().selectedOptions[0]!.text).toBe('mai');

  api.setSetting.mockRejectedValue({ code: 'impostazioni', message: "Errore nell'archivio." });
  await fireEvent.change(interval(), { target: { value: '30' } });
  await settle();
  expect(panel().getByRole('alert').textContent).toContain("Errore nell'archivio.");
  expect(interval().value).toBe('0');
  expect(app.pecInterval).toBe(0);
});

test('an interval that is not among the usual ones is shown', async () => {
  const api = spyApi();
  await api.setSetting('pec_interval', '45');
  await openSettings(api);
  expect(interval().value).toBe('45');
  const values = [...interval().options].map(({ value }) => Number(value));
  expect(values).toEqual([...values].sort((a, b) => a - b));
});

test('an interval that makes no sense is the usual one', async () => {
  for (const value of ['', 'x', '-1', '1441', '1.5']) {
    const api = spyApi();
    await api.setSetting('pec_interval', value);
    const { app, unmount } = await renderApp(api);
    expect(app.pecInterval, value).toBe(15);
    unmount();
  }
});
