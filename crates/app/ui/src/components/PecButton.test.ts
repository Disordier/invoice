import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { createControl } from '../lib/mock';
import { deferred, pecResult, renderApp, scanReport, scriptedApi, settle, spyApi, stubLayout } from '../test/render';

beforeEach(() => stubLayout());
afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});

const button = () => screen.queryByRole('button', { name: 'Scarica dalla PEC' });
const stop = () => screen.queryByRole('button', { name: 'Ferma' });
const bar = () => screen.queryByRole('progressbar', { name: /Scaricamento/ });

async function click(element: Element) {
  await fireEvent.click(element);
  await settle();
}

/** A window with a download that the test leads. */
async function fetching() {
  const { api, events } = scriptedApi();
  api.fetchPec.mockImplementation(async () => {
    api.pecState.mockResolvedValue({ fetching: true, lastResults: [] });
  });
  const rendered = await renderApp(api);
  await click(button()!);
  /** As the backend does: first it is not running any more, then it tells. */
  const finish = (...results: ReturnType<typeof pecResult>[]) => {
    api.pecState.mockResolvedValue({ fetching: false, lastResults: results });
    events.pecFinished(results);
  };
  return { ...rendered, events, finish };
}

test('the button is there only with active mailboxes', async () => {
  const none = await renderApp(spyApi(createControl('?mailboxes=none')));
  expect(button()).toBeNull();
  none.unmount();

  const api = spyApi();
  const mailboxes = await api.mailboxes();
  api.mailboxes.mockResolvedValue(mailboxes.map((mailbox) => ({ ...mailbox, active: false })));
  const inactive = await renderApp(api);
  expect(button()).toBeNull();
  inactive.unmount();

  await renderApp();
  expect(button()).toBeTruthy();
});

test('a click downloads from all; it can be stopped while the list is updated', async () => {
  const { api, events, finish } = await fetching();
  expect(api.fetchPec).toHaveBeenCalledExactlyOnceWith();
  expect(button()).toBeNull();
  expect(screen.getByText("Aggiornamento dell'elenco…")).toBeTruthy();
  expect(bar()).toBeNull();

  // The scan is told as always, and its end is not that of the download.
  events.progress({ done: 3, total: 9 });
  await settle();
  expect(screen.getByRole('progressbar', { name: 'Lettura della cartella' })).toBeTruthy();
  events.finished(scanReport());
  events.changed();
  await settle();
  expect(screen.getByText("Aggiornamento dell'elenco…")).toBeTruthy();

  await click(stop()!);
  expect(api.cancelFetch).toHaveBeenCalledOnce();
  expect(api.cancelScan).not.toHaveBeenCalled();
  expect(screen.getByText('Interruzione…')).toBeTruthy();

  finish(pecResult({ interrupted: true }));
  await settle();
  expect(button()).toBeTruthy();
  expect(stop()).toBeNull();
  expect(screen.queryByRole('alert')).toBeNull();
});

test('the progress, then the end and the scan after it', async () => {
  const { api, events, finish } = await fetching();
  events.pecProgress({ mailboxId: 1, done: 1200, total: 4000 });
  await settle();
  expect(screen.getByText('1.200/4.000')).toBeTruthy();
  expect(bar()!.getAttribute('aria-label')).toContain('Ditta Titolare');
  expect([bar()!.getAttribute('value'), bar()!.getAttribute('max')]).toEqual(['1200', '4000']);
  await click(stop()!);
  expect(api.cancelFetch).toHaveBeenCalledOnce();

  finish(pecResult({ saved: 1 }));
  events.progress({ done: 1, total: 1 });
  events.finished(scanReport({ added: 1 }));
  await settle();
  expect(bar()).toBeNull();
  expect(button()).toBeTruthy();
});

test('a notice with the count, which goes by itself', async () => {
  const { finish } = await fetching();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  finish(pecResult({ saved: 1200 }), pecResult({ mailboxId: 2, saved: 34 }));
  await vi.advanceTimersByTimeAsync(100);
  const notice = screen.getByText('1.234 nuove fatture scaricate');
  expect(notice.closest('[aria-live="polite"]')).toBeTruthy();
  await vi.advanceTimersByTimeAsync(10_000);
  expect(screen.queryByText('1.234 nuove fatture scaricate')).toBeNull();
});

test('one new invoice, and none', async () => {
  const { finish } = await fetching();
  finish(pecResult());
  await settle();
  expect(screen.queryByText(/scaricat[ae]/)).toBeNull();
  finish(pecResult({ saved: 1 }));
  await settle();
  expect(screen.getByText('1 nuova fattura scaricata')).toBeTruthy();
});

test('the problems stay, one for each mailbox, until they are closed', async () => {
  const { finish } = await fetching();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  finish(
    pecResult({ problem: 'Connessione non riuscita.' }),
    pecResult({ mailboxId: 2, name: 'Studio di Prova', problem: 'Password rifiutata.' }),
  );
  await vi.advanceTimersByTimeAsync(60_000);
  expect(alerts()).toEqual(['Ditta Titolare: Connessione non riuscita.', 'Studio di Prova: Password rifiutata.']);

  // The next download has a problem with the same mailbox: only the last is said.
  finish(pecResult({ problem: 'Server non disponibile.' }));
  await vi.advanceTimersByTimeAsync(100);
  expect(alerts()).toEqual(['Studio di Prova: Password rifiutata.', 'Ditta Titolare: Server non disponibile.']);

  const first = screen.getAllByRole('alert')[0]!;
  await fireEvent.click(within(first).getByRole('button', { name: 'Chiudi il messaggio' }));
  expect(alerts()).toEqual(['Ditta Titolare: Server non disponibile.']);
});

const alerts = () => screen.queryAllByRole('alert').map((alert) => alert.textContent!.trim());
const SKIPPED_ONE =
  'Ditta Titolare: 1 messaggio saltato, perché non consegnato dal server, troppo grande o rovinato. ' +
  'Può mancare qualche fattura: «Riscarica tutto» prova a scaricarlo di nuovo.';
const skippedMany = (name: string, count: string) =>
  `${name}: ${count} messaggi saltati, perché non consegnati dal server, troppo grandi o rovinati. ` +
  'Può mancare qualche fattura: «Riscarica tutto» prova a scaricarli di nuovo.';

test('the skipped messages are told, for each mailbox, until it is closed', async () => {
  const { finish } = await fetching();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  finish(pecResult({ saved: 3, skipped: 1 }), pecResult({ mailboxId: 2, name: 'Studio di Prova', skipped: 1200 }));
  await vi.advanceTimersByTimeAsync(60_000);
  expect(alerts()).toEqual([SKIPPED_ONE, skippedMany('Studio di Prova', '1.200')]);
  const [first] = screen.getAllByRole('alert');
  expect(first!.className).toContain('alert-warning');
  await fireEvent.click(within(first!).getByRole('button', { name: 'Chiudi il messaggio' }));
  expect(alerts()).toEqual([skippedMany('Studio di Prova', '1.200')]);
});

test('the skipped messages of a mailbox add up, and only closing them takes them away', async () => {
  const { finish } = await fetching();
  finish(pecResult({ skipped: 1 }));
  await settle();
  expect(alerts()).toEqual([SKIPPED_ONE]);

  // They are not asked for again: they are still missing after a download without any.
  finish(pecResult({ saved: 2 }));
  finish(pecResult({ interrupted: true }));
  await settle();
  expect(alerts()).toEqual([SKIPPED_ONE]);

  finish(pecResult({ skipped: 2 }), pecResult({ mailboxId: 2, name: 'Studio di Prova', skipped: 4 }));
  finish(pecResult({ problem: 'Server non disponibile.' }));
  await settle();
  const [mine, other] = [skippedMany('Ditta Titolare', '3'), skippedMany('Studio di Prova', '4')];
  expect(alerts()).toEqual(['Ditta Titolare: Server non disponibile.', mine, other]);

  await click(within(screen.getAllByRole('alert')[1]!).getByRole('button', { name: 'Chiudi il messaggio' }));
  expect(alerts()).toEqual(['Ditta Titolare: Server non disponibile.', other]);
  // What was closed is not counted again.
  finish(pecResult({ skipped: 1 }));
  await settle();
  expect(alerts()).toEqual([other, SKIPPED_ONE]);
});

test('at the start: the skipped messages of a download that ends meanwhile are counted once', async () => {
  const { api, events } = scriptedApi();
  const state = deferred<{ fetching: boolean; lastResults: [] }>();
  const results = [pecResult({ skipped: 1 })];
  api.pecState.mockReturnValueOnce(state.promise).mockResolvedValue({ fetching: false, lastResults: results });
  await renderApp(api);
  events.pecFinished(results);
  state.resolve({ fetching: true, lastResults: [] });
  await settle();
  expect(alerts()).toEqual([SKIPPED_ONE]);
});

test('a problem goes when its mailbox succeeds, not when it is stopped', async () => {
  const { finish } = await fetching();
  finish(
    pecResult({ problem: 'Password rifiutata.' }),
    pecResult({ mailboxId: 2, name: 'Studio di Prova', problem: 'Connessione non riuscita.' }),
  );
  finish(pecResult({ interrupted: true }));
  await settle();
  expect(alerts()).toEqual(['Ditta Titolare: Password rifiutata.', 'Studio di Prova: Connessione non riuscita.']);
  finish(pecResult());
  await settle();
  expect(alerts()).toEqual(['Studio di Prova: Connessione non riuscita.']);
});

test('a download that started by itself is noticed', async () => {
  const { api, events } = scriptedApi();
  await renderApp(api);
  // It begins with a scan.
  api.pecState.mockResolvedValue({ fetching: true, lastResults: [] });
  events.progress({ done: 1, total: 9 });
  await settle();
  expect(stop()).toBeTruthy();
  events.pecFinished([]);
  await settle();
  expect(button()).toBeTruthy();
  events.pecProgress({ mailboxId: 1, done: 1, total: 3 });
  await settle();
  expect(stop()).toBeTruthy();
});

/** A window opened while the first scan goes on; the backend starts the download only after its first answers. */
async function openedDuringScan() {
  const { api, events } = scriptedApi();
  api.libraryState.mockResolvedValue({ folder: '/home/prova/Fatture', scanning: true });
  api.pecState.mockResolvedValue({ fetching: false, lastResults: [] });
  return { api, events };
}

test('the download at the start is noticed while the first scan goes on, also before the mailboxes are known', async () => {
  const { api, events } = await openedDuringScan();
  const mailboxes = await api.mailboxes();
  const answer = deferred<typeof mailboxes>();
  api.mailboxes.mockReturnValue(answer.promise);
  await renderApp(api);
  expect(stop()).toBeNull();
  api.pecState.mockResolvedValue({ fetching: true, lastResults: [] });
  events.progress({ done: 1, total: 900 });
  await settle();
  expect(stop()).toBeTruthy();
  expect(screen.getByText("Aggiornamento dell'elenco…")).toBeTruthy();

  answer.resolve(mailboxes);
  await settle();
  await click(screen.getByRole('button', { name: 'Impostazioni' }));
  for (const action of ['Modifica', 'Riscarica tutto da', 'Rimuovi']) {
    const name = `${action} «Ditta Titolare»`;
    expect(screen.getByRole<HTMLButtonElement>('button', { name }).disabled, name).toBe(true);
  }
});

test('during a scan it is asked at most once a second whether a download has started', async () => {
  const { api, events } = await openedDuringScan();
  await renderApp(api);
  vi.useFakeTimers();
  api.pecState.mockClear();
  // Ten times a second, for five seconds.
  for (let i = 1; i <= 50; i++) {
    events.progress({ done: i, total: 900 });
    await vi.advanceTimersByTimeAsync(100);
  }
  expect(api.pecState.mock.calls.length).toBeGreaterThanOrEqual(4);
  expect(api.pecState.mock.calls.length).toBeLessThanOrEqual(5);

  api.pecState.mockResolvedValue({ fetching: true, lastResults: [] });
  await vi.advanceTimersByTimeAsync(1000);
  events.progress({ done: 51, total: 900 });
  await vi.advanceTimersByTimeAsync(100);
  expect(stop()).toBeTruthy();
  // Once it is known there is nothing to ask.
  api.pecState.mockClear();
  await vi.advanceTimersByTimeAsync(2000);
  events.progress({ done: 52, total: 900 });
  await vi.advanceTimersByTimeAsync(100);
  expect(api.pecState).not.toHaveBeenCalled();
});

test('what the download is doing is announced, but not each message', async () => {
  const { api, events } = scriptedApi();
  api.fetchPec.mockImplementation(async () => {
    api.pecState.mockResolvedValue({ fetching: true, lastResults: [] });
  });
  await renderApp(api);
  // There before the text: what appears together with its region may not be announced.
  const region = button()!.parentElement!.querySelector('[aria-live="polite"]')!;
  expect(region.textContent).toBe('');
  await click(button()!);
  expect(region.textContent).toBe("Aggiornamento dell'elenco…");
  events.pecProgress({ mailboxId: 1, done: 3, total: 9 });
  await settle();
  expect(screen.getByText('3/9').closest('[aria-live]')).toBeNull();
  expect(region.textContent).toBe('');
  await click(stop()!);
  expect(region.textContent).toBe('Interruzione…');
});

test('at the start: a download already running, and what the last one said', async () => {
  const api = spyApi();
  api.pecState.mockResolvedValue({ fetching: true, lastResults: [pecResult({ problem: 'Non riuscito.' })] });
  await renderApp(api);
  expect(stop()).toBeTruthy();
  expect(screen.getByRole('alert').textContent).toContain('Ditta Titolare: Non riuscito.');
});

test('an answer about the state that is older than the end changes nothing', async () => {
  const { api, events } = scriptedApi();
  await renderApp(api);
  const state = deferred<{ fetching: boolean; lastResults: [] }>();
  api.fetchPec.mockResolvedValue(undefined);
  api.pecState.mockReturnValueOnce(state.promise);
  await click(button()!);
  events.pecFinished([]);
  state.resolve({ fetching: true, lastResults: [] });
  await settle();
  expect(button()).toBeTruthy();
});

test('a stop asked before the download has started is not lost', async () => {
  const { api } = scriptedApi();
  await renderApp(api);
  const started = deferred<void>();
  api.fetchPec.mockReturnValue(started.promise);
  await click(button()!);
  await click(stop()!);
  expect(api.cancelFetch).not.toHaveBeenCalled();
  started.resolve();
  await settle();
  expect(api.cancelFetch).toHaveBeenCalledOnce();
});

test('a download that cannot start says why', async () => {
  const { api } = scriptedApi();
  await renderApp(api);
  api.fetchPec.mockRejectedValue({ code: 'interno', message: 'Non è stato possibile avviare lo scaricamento.' });
  await click(button()!);
  expect(screen.getByRole('alert').textContent).toContain('Non è stato possibile avviare lo scaricamento.');
  expect(button()).toBeTruthy();
});

test('a download from a mailbox that is not active can be stopped too', async () => {
  const { api } = scriptedApi();
  const [first] = await api.mailboxes();
  api.mailboxes.mockResolvedValue([{ ...first!, active: false }]);
  api.pecState.mockResolvedValue({ fetching: true, lastResults: [] });
  await renderApp(api);
  expect(stop()).toBeTruthy();
});
