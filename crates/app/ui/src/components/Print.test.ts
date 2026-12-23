import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { BROKEN_HASH } from '../lib/mock';
import type { InvoicePage, PrintReport } from '../lib/types';
import { deferred, renderApp, rows, settle, spyApi, stubLayout } from '../test/render';

beforeEach(() => stubLayout());
afterEach(() => vi.restoreAllMocks());

const buttons = () => screen.getAllByRole<HTMLButtonElement>('button', { name: 'Stampa' });
const dialog = () => screen.queryByRole<HTMLDialogElement>('alertdialog');
const inDialog = (name: string) => within(dialog()!).getByRole('button', { name });
/** The button of the list: that of the preview comes after it. */
const fromList = () => buttons()[0]!;
const good = () => rows().filter((row) => !row.textContent!.includes('ROTTA'));

async function click(element: Element, init?: MouseEventInit) {
  await fireEvent.click(element, init);
  await settle();
}

async function selected(how: number, api = spyApi()) {
  const rendered = await renderApp(api);
  for (let i = 0; i < how; i++) await click(good()[i]!, { ctrlKey: i > 0 });
  return rendered;
}

test('there is nothing to print without a selection', async () => {
  const { app } = await renderApp();
  expect(fromList().disabled).toBe(true);
  await click(good()[0]!);
  expect(fromList().disabled).toBe(false);
  app.deselect();
  await settle();
  expect(fromList().disabled).toBe(true);
});

test('one invoice is printed without a question, in the view chosen', async () => {
  const { app, api } = await selected(1);
  app.preview.view = { kind: 'semplificata' };
  await click(fromList());
  expect(dialog()).toBeNull();
  expect(api.printInvoices).toHaveBeenCalledExactlyOnceWith(app.selection, { kind: 'semplificata' });
  expect(app.problem).toBeUndefined();
});

test('for more than one it asks first, and Annulla prints nothing', async () => {
  const { app, api } = await selected(3);
  await click(fromList());
  expect(dialog()!.textContent).toContain('Stampare 3 fatture?');
  expect(api.printInvoices).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(inDialog('Annulla'));
  // Nothing is taken away by it.
  expect(inDialog('Stampa').classList).not.toContain('btn-error');

  await click(inDialog('Annulla'));
  expect(dialog()).toBeNull();
  expect(api.printInvoices).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(fromList());

  await click(fromList());
  await click(inDialog('Stampa'));
  expect(dialog()).toBeNull();
  expect(api.printInvoices).toHaveBeenCalledExactlyOnceWith(app.selection, app.view);
});

test('they are printed in the order of the list, not in that of the clicks', async () => {
  const { app, api } = await renderApp();
  const chosen = () => good().slice(0, 3);
  await click(chosen()[2]!);
  await click(chosen()[0]!, { ctrlKey: true });
  await click(chosen()[1]!, { ctrlKey: true });
  const [third, first, second] = app.selection;

  await click(fromList());
  await click(inDialog('Stampa'));
  expect(api.printInvoices).toHaveBeenCalledExactlyOnceWith([first, second, third], app.view);
});

test('the whole order is read with the filter of the moment of the printing', async () => {
  const { app, api } = await selected(2);
  const chosen = [...app.selection];
  const listed = good().length;
  const { rows: all } = await api.listInvoices(app.filter, 0, listed + 5);
  const asked = app.filter;
  const first = deferred<InvoicePage>();
  api.listInvoices.mockClear();
  api.listInvoices.mockReturnValueOnce(first.promise);
  api.listInvoices.mockResolvedValue({ total: 501, rows: all });

  await click(fromList());
  await click(inDialog('Stampa'));
  app.filter = { text: 'altro' };
  first.resolve({ total: 501, rows: [] });
  await settle();

  const read = api.listInvoices.mock.calls.filter(([, , limit]) => limit === 500);
  expect(read.map(([filter, offset]) => [filter, offset])).toEqual([
    [asked, 0],
    [asked, 500],
  ]);
  expect(api.printInvoices).toHaveBeenCalledExactlyOnceWith(chosen, app.view);
});

test('the invoice of the preview is printed alone, whatever is selected', async () => {
  const { app, api } = await selected(2);
  await click(buttons()[1]!);
  expect(dialog()).toBeNull();
  expect(api.printInvoices).toHaveBeenCalledExactlyOnceWith([app.current!.id], app.view);
});

test('while the document is built no other printing can be asked', async () => {
  const api = spyApi();
  const answer = deferred<PrintReport>();
  api.printInvoices.mockReturnValue(answer.promise);
  await selected(1, api);
  await click(fromList());
  expect(buttons().map((button) => button.disabled)).toEqual([true, true]);
  answer.resolve({ leftOut: 0 });
  await settle();
  expect(buttons().map((button) => button.disabled)).toEqual([false, false]);
});

test.each([
  [1, '1 fattura non è stata inclusa nella stampa: non è stato possibile prepararla.'],
  [2, '2 fatture non sono state incluse nella stampa: non è stato possibile prepararle.'],
])('the user is told how many were left out: %i', async (leftOut, message) => {
  const api = spyApi();
  api.printInvoices.mockResolvedValue({ leftOut });
  const { app } = await selected(1, api);
  await click(fromList());
  expect(app.problem).toBe(message);
});

test('an error of the printing is told', async () => {
  const api = spyApi();
  const message = 'C’è già una stampa aperta.';
  api.printInvoices.mockRejectedValue({ code: 'stampa_in_corso', message });
  const { app } = await selected(1, api);
  await click(fromList());
  expect(app.problem).toBe(message);
  expect(fromList().disabled).toBe(false);
});

test('mock: what cannot be read is left out, and counted', async () => {
  const api = spyApi();
  const { rows: listed } = await api.listInvoices({}, 0, 500);
  const broken = listed.find((row) => row.id.hash === BROKEN_HASH)!.id;
  const fine = listed.find((row) => row.id.hash !== BROKEN_HASH)!.id;
  const view = { kind: 'completa' } as const;
  await expect(api.printInvoices([fine, broken], view)).resolves.toEqual({ leftOut: 1 });
  await expect(api.printInvoices([fine], view)).resolves.toEqual({ leftOut: 0 });
  await expect(api.printInvoices(Array(201).fill(fine), view)).rejects.toMatchObject({
    code: 'troppe',
    message: 'Si possono stampare al massimo 200 fatture per volta.',
  });
});
