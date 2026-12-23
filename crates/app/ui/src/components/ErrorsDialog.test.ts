import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { renderApp, scanReport, scriptedApi, settle, stubLayout } from '../test/render';

beforeEach(() => stubLayout());
afterEach(() => vi.restoreAllMocks());

async function openDialog(prepare: (api: ReturnType<typeof scriptedApi>['api']) => void = () => {}) {
  const { api, events } = scriptedApi();
  prepare(api);
  await renderApp(api);
  events.finished(scanReport({ errors: 2 }));
  await settle();
  expect(api.scanErrors).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole('button', { name: '2 file non importati' }));
  await settle();
  expect(api.scanErrors).toHaveBeenCalledOnce();
  return screen.getByRole('dialog', { name: 'File non importati' });
}

test('the files not imported, each with the reason', async () => {
  const dialog = await openDialog();
  const items = within(dialog).getAllByRole('listitem');
  expect(items).toHaveLength(2);
  expect(items[0]!.textContent).toContain('2024/rovinata.xml');
  expect(items[0]!.textContent).toContain('il file XML non è valido');
  expect(items[1]!.textContent).toContain('PEC/vuota.xml.p7m');

  await fireEvent.click(within(dialog).getByRole('button', { name: 'Chiudi' }));
  await settle();
  expect(screen.queryByRole('dialog')).toBeNull();
});

test('the list of the errors cannot be read', async () => {
  const dialog = await openDialog((api) => {
    api.scanErrors.mockRejectedValue({ code: 'interno', message: 'Indice non leggibile.' });
  });
  expect(dialog.textContent).toContain('Indice non leggibile.');
});

test('of very many errors only the first are drawn', async () => {
  const dialog = await openDialog((api) => {
    api.scanErrors.mockResolvedValue(
      Array.from({ length: 1500 }, (_, i) => ({ path: `${i}.xml`, message: 'non valido' })),
    );
  });
  expect(within(dialog).getAllByRole('listitem')).toHaveLength(500);
  expect(dialog.textContent).toContain('e altri 1.000');
});
