import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { renderApp, settle, stubLayout } from '../test/render';
import indicators from './Indicators.svelte?raw';
import row from './InvoiceRow.svelte?raw';

beforeEach(() => stubLayout());
afterEach(() => vi.restoreAllMocks());

async function openDialog(name: string) {
  const rendered = await renderApp();
  await fireEvent.click(screen.getByRole('button', { name }));
  await settle();
  return { ...rendered, dialog: screen.getByRole<HTMLDialogElement>('dialog', { name }) };
}

/** The icons that a component draws, by their names in its source. */
const drawn = (source: string) =>
  [...source.matchAll(/icon: '(\w+)'|<Icon name="(\w+)"/g)].map((match) => match[1] ?? match[2]!);

test('the legend explains every icon of the list', async () => {
  const icons = [...new Set([...drawn(indicators), ...drawn(row)])].sort();
  // What is found in the sources: a change of their form must not empty the test.
  expect(icons).toEqual(expect.arrayContaining(['attachment', 'batch', 'mail', 'message', 'signed', 'star', 'timestamped']));

  const { dialog } = await openDialog('Legenda');
  const entries = within(dialog).getAllByRole('listitem');
  const explained = entries.map((entry) => entry.querySelector('[data-icon]')!.getAttribute('data-icon'));
  expect(explained.sort()).toEqual(icons);
  for (const entry of entries) expect(entry.textContent!.trim().length).toBeGreaterThan(10);
  expect(dialog.textContent).toContain('messaggio email');

  await fireEvent.click(within(dialog).getByRole('button', { name: 'Chiudi' }));
  await settle();
  expect(screen.queryByRole('dialog')).toBeNull();
});

test('the information: version, licence, log and what a valid signature means', async () => {
  const { dialog, api } = await openDialog('Informazioni');
  expect(api.appInfo).toHaveBeenCalled();
  const text = dialog.textContent!.replace(/\s+/g, ' ');
  expect(text).toContain('0.0.0-prova');
  expect(text).toContain('MIT oppure Apache-2.0');
  expect(text).toContain('/home/prova/.local/share/invoice/invoice.log');
  expect(text).toContain('"valida" indica solo che il file non è stato modificato dopo la firma');
  expect(text).toContain('La catena di certificati e la revoca non vengono verificate');
});

test('the licences of the third-party components, as plain text inside the application', async () => {
  const { dialog } = await openDialog('Informazioni');
  await fireEvent.click(within(dialog).getByRole('button', { name: 'Licenze di terze parti' }));
  const notices = () => screen.getByRole<HTMLDialogElement>('dialog', { name: 'Licenze di terze parti' });
  await vi.waitFor(() => expect(notices().querySelector('pre')).toBeTruthy());
  const text = notices().querySelector('pre')!.textContent!;
  for (const part of ['pdf.js', 'Foxit', 'SIL OPEN FONT LICENSE', 'Mozilla Public License', 'SQLite', 'WebKitGTK']) {
    expect(text).toContain(part);
  }
  // Nothing of it becomes markup or a way out of the application.
  expect(notices().querySelector('a')).toBeNull();

  await fireEvent.click(within(notices()).getByRole('button', { name: 'Chiudi' }));
  await settle();
  expect(screen.queryByRole('dialog', { name: 'Licenze di terze parti' })).toBeNull();
  expect(dialog.open).toBe(true);
});

test('opens the releases page from "Versioni e novità"', async () => {
  const { dialog, api } = await openDialog('Informazioni');
  expect(dialog.textContent!.replace(/\s+/g, ' ')).toContain(
    'Per passare a una versione nuova, scaricatela dalla pagina che si apre con "Versioni e novità" e installatela sopra quella presente.',
  );
  expect(api.openReleases).not.toHaveBeenCalled();
  await fireEvent.click(within(dialog).getByRole('button', { name: 'Versioni e novità' }));
  await settle();
  expect(vi.mocked(api.openReleases).mock.calls).toEqual([[]]);
  expect(within(dialog).queryByRole('alert')).toBeNull();
});

test('says a failure to open the browser', async () => {
  const { dialog, api } = await openDialog('Informazioni');
  const message = 'Non è stato possibile aprire il browser.';
  api.openReleases.mockRejectedValueOnce({ code: 'browser', message });
  const button = within(dialog).getByRole('button', { name: 'Versioni e novità' });
  await fireEvent.click(button);
  await settle();
  expect(within(dialog).getByRole('alert').textContent).toBe(message);
  // Said here, not as a notice of the whole window.
  expect(screen.getAllByRole('alert')).toHaveLength(1);

  await fireEvent.click(button);
  await settle();
  expect(within(dialog).queryByRole('alert')).toBeNull();
});
