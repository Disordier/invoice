import { fireEvent, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { createControl } from '../lib/mock';
import { renderApp, rows, scanReport, scriptedApi, settle, spyApi, stubLayout } from '../test/render';

beforeEach(() => stubLayout());
afterEach(() => vi.restoreAllMocks());

test('during a scan: the bar, how many files, and the way to stop it', async () => {
  const { api } = await renderApp(spyApi(createControl('?scan=stuck')));
  // Meanwhile the list is there.
  expect(rows().length).toBeGreaterThan(5);
  await vi.waitFor(() => expect(screen.getByText('1.200/2.400')).toBeTruthy(), { timeout: 3000 });
  const bar = screen.getByRole('progressbar');
  expect([bar.getAttribute('value'), bar.getAttribute('max')]).toEqual(['1200', '2400']);

  await fireEvent.click(screen.getByRole('button', { name: 'Interrompi' }));
  await settle();
  expect(api.cancelScan).toHaveBeenCalledOnce();
  expect(screen.queryByRole('progressbar')).toBeNull();
  expect(screen.getByText('Aggiornamento interrotto')).toBeTruthy();
});

test('the files not imported are counted once the scan has ended', async () => {
  const { api, events } = scriptedApi();
  await renderApp(api);
  events.progress({ done: 3, total: 9 });
  await settle();
  expect(screen.getByRole('progressbar')).toBeTruthy();
  events.finished(scanReport({ errors: 2 }));
  events.changed();
  await settle();
  expect(screen.queryByRole('progressbar')).toBeNull();
  expect(screen.getByRole('button', { name: '2 file non importati' })).toBeTruthy();
  events.finished(scanReport({ errors: 1 }));
  await settle();
  expect(screen.getByRole('button', { name: '1 file non importato' })).toBeTruthy();
  events.finished(scanReport());
  await settle();
  expect(screen.queryByText(/non importat/)).toBeNull();
});

test('"Aggiorna" starts a scan, and not two', async () => {
  const { api } = await renderApp();
  const button = screen.getByRole<HTMLButtonElement>('button', { name: 'Aggiorna' });
  await fireEvent.click(button);
  await settle();
  expect(api.startScan).toHaveBeenCalledOnce();
  expect(button.disabled).toBe(true);
});

test('a scan that ends before the answer about the library is not left running', async () => {
  const { api, events } = scriptedApi();
  api.libraryState.mockImplementationOnce(async () => {
    events.finished(scanReport());
    return { folder: '/f', scanning: true };
  });
  const { app } = await renderApp(api);
  expect(app.library?.scanning).toBe(false);
});

test('the list grows during the first scan, without a query for each step', async () => {
  const { api, events } = scriptedApi();
  await renderApp(api);
  api.listInvoices.mockClear();
  const now = vi.spyOn(performance, 'now');
  for (let i = 1; i <= 50; i++) {
    now.mockReturnValue(1e9 + i * 100);
    events.progress({ done: i, total: 50 });
    await settle();
  }
  expect(api.listInvoices.mock.calls.length).toBeGreaterThan(0);
  expect(api.listInvoices.mock.calls.length).toBeLessThanOrEqual(3);
});
