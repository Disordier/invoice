import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { createMock } from '../lib/mock';
import type { InvoicePage } from '../lib/types';
import {
  deferred,
  grid,
  renderApp,
  rows,
  scanReport,
  scriptedApi,
  scrollTo,
  settle,
  spyApi,
  stubLayout,
} from '../test/render';

beforeEach(() => stubLayout());
afterEach(() => vi.restoreAllMocks());

const pages = (api: ReturnType<typeof spyApi>) =>
  api.listInvoices.mock.calls.map(([, offset, limit]) => [offset, limit]);
const count = () => screen.getByRole('status', { name: 'Fatture in elenco' }).textContent!.trim();
const invoices = (total: number) => `${String(total).replace(/(?=\d{3}$)/, total > 999 ? '.' : '')} fatture`;
const rowHeight = () => Number.parseInt(rows()[0]!.style.height);
const party = (group: string, index: number) =>
  within(screen.getByRole('group', { name: group })).getAllByRole('button')[index]!;
const search = () => screen.getByRole('searchbox', { name: 'Cerca nelle fatture' });

test('of 2000 rows only the visible ones are drawn, and the pages are asked when needed', async () => {
  const { api } = await renderApp();
  expect(count()).toBe('2.000 fatture');
  expect(rows().length).toBeGreaterThan(5);
  expect(rows().length).toBeLessThan(80);
  expect(pages(api)).toEqual([[0, 200]]);

  await scrollTo(2000 * rowHeight() - 600);
  expect(rows().length).toBeLessThan(80);
  expect(pages(api)).toEqual([
    [0, 200],
    [1800, 200],
  ]);
  const last = (await api.listInvoices({}, 1999, 1)).rows[0]!;
  expect(rows().at(-1)!.textContent).toContain(last.number);
  expect(rows().at(-1)!.getAttribute('aria-rowindex')).toBe('2000');

  // A page already there is not asked again.
  api.listInvoices.mockClear();
  await scrollTo(0);
  expect(pages(api)).toEqual([]);
});

test('while a page is on its way only the last position counts', async () => {
  const { api } = await renderApp();
  const slow = deferred<InvoicePage>();
  api.listInvoices.mockClear();
  api.listInvoices.mockReturnValueOnce(slow.promise);
  const height = rowHeight();
  for (const row of [500, 700, 900, 1500]) await scrollTo(row * height);
  expect(pages(api)).toEqual([[400, 200]]);
  slow.resolve({ total: 2000, rows: [] });
  await settle();
  expect(pages(api)).toEqual([
    [400, 200],
    [1400, 200],
  ]);
});

test('each filter asks for the list once, and from the top', async () => {
  const { app, api } = await renderApp();
  const flag = (value: string) =>
    fireEvent.change(screen.getByRole('combobox', { name: 'Contrassegno' }), { target: { value } });
  const changes: [name: string, change: () => unknown][] = [
    ['year', () => fireEvent.click(screen.getByRole('button', { name: '2025' }))],
    ['month', () => fireEvent.click(screen.getByRole('button', { name: 'Marzo' }))],
    ['supplier', () => fireEvent.click(party('Cedenti', 1))],
    ['customerId', () => (app.clearFilter(), fireEvent.click(party('Cessionari', 1)))],
    ['flagged', () => (app.clearFilter(), flag('si'))],
    ['not flagged', () => flag('no')],
  ];
  const seen: object[] = [];
  for (const [name, change] of changes) {
    await scrollTo(100);
    if (name === 'customerId' || name === 'flagged') {
      app.clearFilter();
      await settle();
      await scrollTo(100);
    }
    api.listInvoices.mockClear();
    await change();
    await settle();
    expect(api.listInvoices, name).toHaveBeenCalledOnce();
    expect(pages(api), name).toEqual([[0, 200]]);
    expect(grid().scrollTop, name).toBe(0);
    seen.push(app.filter);
    const { total } = await api.listInvoices(app.filter, 0, 1);
    expect(count(), name).toBe(total === 1 ? '1 fattura' : invoices(total));
  }
  const id = expect.any(String);
  expect(seen).toEqual([
    { year: 2025 },
    { year: 2025, month: 3 },
    { year: 2025, month: 3, supplierId: id },
    { customerId: id },
    { flagged: true },
    { flagged: false },
  ]);
});

test('the text is searched 200 ms after the last key', async () => {
  const { api } = await renderApp();
  await scrollTo(300);
  api.listInvoices.mockClear();
  vi.useFakeTimers();
  try {
    await fireEvent.input(search(), { target: { value: 'can' } });
    await vi.advanceTimersByTimeAsync(150);
    await fireEvent.input(search(), { target: { value: 'canone' } });
    await vi.advanceTimersByTimeAsync(199);
    expect(api.listInvoices).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(api.listInvoices.mock.calls).toEqual([[{ text: 'canone' }, 0, 200]]);
    await vi.advanceTimersByTimeAsync(1000);
  } finally {
    vi.useRealTimers();
  }
  expect(api.listInvoices).toHaveBeenCalledOnce();
  expect(grid().scrollTop).toBe(0);
});

test('a filter chosen while typing takes the text with it', async () => {
  const { api } = await renderApp();
  api.listInvoices.mockClear();
  await fireEvent.input(search(), { target: { value: 'canone' } });
  await fireEvent.click(screen.getByRole('button', { name: '2025' }));
  await new Promise((resolve) => setTimeout(resolve, 250));
  expect(api.listInvoices.mock.calls).toEqual([[{ year: 2025, text: 'canone' }, 0, 200]]);
});

test('the late answer to an old filter is discarded', async () => {
  const { app, api } = await renderApp();
  const slow = deferred<InvoicePage>();
  api.listInvoices.mockReturnValueOnce(slow.promise);
  app.setFilter({ year: 2024 });
  app.setFilter({ year: 2025 });
  await settle();
  const shown = count();
  slow.resolve({ total: 0, rows: [] });
  await settle();
  expect(count()).toBe(shown);
  expect(rows().length).toBeGreaterThan(5);
});

test('the star changes the flag and the row, not the list', async () => {
  const { app, api } = await renderApp();
  api.listInvoices.mockClear();
  api.facets.mockClear();
  await fireEvent.click(within(rows()[0]!).getByRole('button', { name: 'Contrassegna' }));
  await settle();
  expect(api.setFlag.mock.calls).toEqual([[app.rowAt(0)!.id.hash, true]]);
  expect(within(rows()[0]!).getByRole('button', { name: 'Togli il contrassegno' })).toBeTruthy();
  expect(api.listInvoices).not.toHaveBeenCalled();
  expect(api.facets).not.toHaveBeenCalled();
  // Nor does it select.
  expect(app.selection).toEqual([]);
});

test('the flag is of the file: it changes in all the invoices of a batch', async () => {
  const { app } = await renderApp();
  const first = Array.from({ length: 200 }, (_, i) => app.rowAt(i)!);
  const batch = first.find((row) => row.bodyCount > 1)!;
  await app.toggleFlag(batch);
  first.forEach((row, i) => {
    const same = row.id.hash === batch.id.hash;
    expect(app.rowAt(i)!.flagged).toBe(same ? !batch.flagged : row.flagged);
  });
});

test('a flag that cannot be set goes back, and says why', async () => {
  const { app, api } = await renderApp();
  api.setFlag.mockRejectedValueOnce({ code: 'interno', message: 'Non riuscito.' });
  await fireEvent.click(within(rows()[0]!).getByRole('button', { name: 'Contrassegna' }));
  await settle();
  expect(app.rowAt(0)!.flagged).toBe(false);
  expect(screen.getByRole('alert').textContent).toContain('Non riuscito.');
});

test('an answer asked before the flag was set does not undo it', async () => {
  const { app, api } = await renderApp();
  const old = await api.listInvoices({}, 0, 200);
  const slow = deferred<InvoicePage>();
  api.listInvoices.mockReturnValueOnce(slow.promise);
  const refreshed = app.refresh();
  await app.toggleFlag(app.rowAt(0)!);
  slow.resolve(old);
  await refreshed;
  expect(app.rowAt(0)!.flagged).toBe(true);
});

test('clicks compose the selection', async () => {
  const { app } = await renderApp();
  const id = (index: number) => app.rowAt(index)!.id;
  const click = (index: number, keys = {}) => fireEvent.click(rows()[index]!, keys);
  await click(1);
  expect(app.selection).toEqual([id(1)]);
  expect(app.current?.id).toEqual(id(1));
  expect(screen.getByText('1 selezionata')).toBeTruthy();

  await click(4, { ctrlKey: true });
  expect(app.selection).toEqual([id(1), id(4)]);
  expect(app.current?.id).toEqual(id(4));
  await click(1, { ctrlKey: true });
  expect(app.selection).toEqual([id(4)]);

  await click(2);
  await click(5, { shiftKey: true });
  expect(app.selection).toEqual([2, 3, 4, 5].map(id));
  expect(rows().filter((row) => row.getAttribute('aria-selected') === 'true')).toHaveLength(4);
  // The range starts again from the same row.
  await click(0, { shiftKey: true });
  expect(app.selection).toEqual([0, 1, 2].map(id));

  await fireEvent.click(within(rows()[6]!).getByRole('checkbox'));
  expect(app.selection).toEqual([0, 1, 2, 6].map(id));
  expect(screen.getByText('4 selezionate')).toBeTruthy();
  await fireEvent.click(screen.getByRole('button', { name: 'Deseleziona' }));
  expect(app.selection).toEqual([]);
});

test('a range over pages that are not there yet', async () => {
  const { app, api } = await renderApp();
  await fireEvent.click(rows()[0]!);
  await app.select(650, 'range');
  const all = (await api.listInvoices({}, 0, 651)).rows.map((row) => row.id);
  expect(app.selection).toEqual(all);
});

test('the keyboard moves the current row', async () => {
  const { app } = await renderApp();
  const id = (index: number) => app.rowAt(index)!.id;
  const press = async (key: string, keys = {}) => {
    await fireEvent.keyDown(grid(), { key, ...keys });
    await settle();
  };
  grid().focus();
  await press('ArrowDown');
  expect(app.current?.id).toEqual(id(0));
  await press('ArrowDown');
  await press('ArrowDown');
  expect(app.current?.id).toEqual(id(2));
  expect(app.selection).toEqual([id(2)]);
  const active = grid().getAttribute('aria-activedescendant')!;
  expect(document.getElementById(active)).toBe(rows()[2]);
  await press('ArrowUp');
  expect(app.current?.id).toEqual(id(1));
  await press('ArrowDown', { shiftKey: true });
  expect(app.selection).toEqual([id(1), id(2)]);
  await press(' ');
  expect(app.selection).toEqual([id(1)]);

  await press('Home');
  await press('ArrowUp');
  expect(app.current?.id).toEqual(id(0));
  await press('End');
  expect(app.current?.id).toEqual(id(1999));
  expect(grid().scrollTop).toBeGreaterThan(100_000);
  await press('ArrowDown');
  expect(app.current?.id).toEqual(id(1999));
});

test('a name of 200 characters stays on a line, whole in its title', async () => {
  const api = spyApi();
  const { rows: all } = await api.listInvoices({}, 0, 500);
  const long = all.find((row) => row.supplier.name.length === 200)!;
  api.listInvoices.mockResolvedValue({ total: 1, rows: [long] });
  await renderApp(api);
  const name = within(rows()[0]!).getByText(long.supplier.name.trim());
  // One line, cut with an ellipsis.
  expect(name.classList).toContain('truncate');
  expect(name.title).toContain(long.supplier.name);
});

test('the indicators have a name, also as a tooltip', async () => {
  const api = spyApi();
  const row = (await api.listInvoices({}, 0, 1)).rows[0]!;
  const full = {
    ...row,
    id: { ...row.id, body: 1 },
    signed: true,
    timestamped: true,
    fromPec: true,
    insideEmail: 'a.eml',
    attachments: 2,
    bodyCount: 3,
  };
  api.listInvoices.mockResolvedValue({ total: 1, rows: [full] });
  await renderApp(api);
  const icons = within(rows()[0]!).getAllByRole('img');
  const names = [
    'Documento 2 del lotto',
    'Firmata',
    'Marcata temporalmente',
    'Ricevuta da PEC',
    'Nel messaggio a.eml',
    '2 allegati',
  ];
  expect(icons.map((icon) => icon.getAttribute('aria-label'))).toEqual(names);
  expect(icons.map((icon) => icon.getAttribute('title'))).toEqual(names);
});

test('no invoice: the list says why', async () => {
  const { app } = await renderApp();
  app.setFilter({ text: 'introvabile' });
  await settle();
  expect(count()).toBe('0 fatture');
  expect(screen.getByText('Nessuna fattura corrisponde ai filtri.')).toBeTruthy();
  app.clearFilter();
  await settle();
  expect(rows().length).toBeGreaterThan(5);
});

test('a change in the library keeps the position, the selection and the current row', async () => {
  const { api, events } = scriptedApi();
  const { app } = await renderApp(api);
  const top = rowHeight() * 500;
  await scrollTo(top);
  await fireEvent.click(rows()[12]!);
  const { current, selection } = app;
  expect(current).not.toBeNull();
  api.listInvoices.mockClear();
  events.changed();
  await settle();
  expect(pages(api)).toEqual([[400, 200]]);
  expect(grid().scrollTop).toBe(top);
  expect(app.current).toEqual(current);
  expect(app.selection).toEqual(selection);
});

test('a row that is missing is forgotten only once a scan has ended', async () => {
  const { api, events } = scriptedApi();
  const { app } = await renderApp(api);
  await fireEvent.click(rows()[2]!);
  await fireEvent.click(rows()[0]!, { ctrlKey: true });
  const [kept, gone] = app.selection;
  expect(app.current?.id).toEqual(gone);

  const all = createMock();
  api.listInvoices.mockImplementation(async (filter, offset, limit) => {
    const { rows } = await all.listInvoices(filter, 0, 2000);
    const left = rows.filter(({ id }) => id.hash !== gone!.hash);
    return { total: left.length, rows: left.slice(offset, offset + limit) };
  });
  events.progress({ done: 1, total: 9 });
  events.changed();
  await settle();
  expect(app.rowAt(0)!.id).not.toEqual(gone);
  expect(app.current?.id).toEqual(gone);
  expect(app.selection).toHaveLength(2);

  events.finished(scanReport({ removed: 1 }));
  events.changed();
  await settle();
  await settle();
  expect(app.current).toBeNull();
  expect(app.selection).toEqual([kept]);
});

test('a selected row far from the visible page is looked for, not forgotten', async () => {
  const { api, events } = scriptedApi();
  const { app } = await renderApp(api);
  await app.select(1700, 'only');
  await scrollTo(0);
  const { selection } = app;
  events.finished(scanReport({ removed: 1 }));
  events.changed();
  await settle();
  await settle();
  expect(app.selection).toEqual(selection);
  expect(app.current?.id).toEqual(selection[0]);
});

const isTicked = (row: HTMLElement) => {
  const box = within(row).getByRole('checkbox');
  return box instanceof HTMLInputElement ? box.checked : box.getAttribute('aria-checked') === 'true';
};

test.each([1000, 1500])('scrolling to row %i during a refresh leaves no blank rows', async (index) => {
  const { app, api } = await renderApp();
  await scrollTo(500 * rowHeight());
  const slow = deferred<void>();
  const all = createMock();
  api.listInvoices.mockImplementationOnce(async (filter, offset, limit) => {
    await slow.promise;
    return all.listInvoices(filter, offset, limit);
  });
  const refreshed = app.refresh();
  await scrollTo(index * rowHeight());
  slow.resolve();
  await refreshed;
  await settle();
  expect(app.rowAt(index)).toBeDefined();
  expect(screen.queryByLabelText('Caricamento')).toBeNull();
});

test('a page already seen is asked again when a refresh has forgotten it', async () => {
  const { app, api } = await renderApp();
  await scrollTo(1000 * rowHeight());
  const slow = deferred<void>();
  const all = createMock();
  api.listInvoices.mockImplementationOnce(async (filter, offset, limit) => {
    await slow.promise;
    return all.listInvoices(filter, offset, limit);
  });
  const refreshed = app.refresh();
  await scrollTo(0);
  slow.resolve();
  await refreshed;
  await settle();
  expect(app.rowAt(0)).toBeDefined();
});

test('the checkbox always tells what is selected', async () => {
  const { app } = await renderApp();
  await fireEvent.click(rows()[2]!);
  await fireEvent.click(rows()[5]!, { shiftKey: true });
  await fireEvent.click(within(rows()[4]!).getByRole('checkbox'), { shiftKey: true });
  expect(app.isSelected(app.rowAt(4)!.id)).toBe(true);
  await settle();
  expect(isTicked(rows()[4]!)).toBe(true);
  const chosen = rows().map((row) => row.getAttribute('aria-selected') === 'true');
  expect(rows().map(isTicked)).toEqual(chosen);
});

test('a row that leaves the filter with its star leaves the selection', async () => {
  const { app, api } = await renderApp();
  app.setFilter({ flagged: true });
  await settle();
  await fireEvent.click(rows()[0]!);
  await fireEvent.click(rows()[3]!, { ctrlKey: true });
  const [gone, kept] = app.selection;
  await fireEvent.click(within(rows()[0]!).getByRole('button', { name: 'Togli il contrassegno' }));
  await settle();
  expect(app.selection).toEqual([kept]);
  // Until the next refresh it is still in view: it can be read, not selected.
  await fireEvent.click(rows()[0]!, { ctrlKey: true });
  expect(app.current?.id).toEqual(gone);
  expect(app.selection).toEqual([kept]);

  // One that cannot be changed stays.
  api.setFlag.mockRejectedValueOnce({ code: 'interno', message: 'Non riuscito.' });
  await fireEvent.click(within(rows()[3]!).getByRole('button', { name: 'Togli il contrassegno' }));
  await settle();
  expect(app.selection).toEqual([kept]);
});

test('outside of a scan a refresh leaves selected only what the filter lists', async () => {
  const { api, events } = scriptedApi();
  const { app } = await renderApp(api);
  app.setFilter({ flagged: true });
  await settle();
  await fireEvent.click(rows()[0]!);
  await fireEvent.click(rows()[1]!, { ctrlKey: true });
  const [gone, kept] = app.selection;
  const all = createMock();
  await all.setFlag(gone!.hash, false);
  api.listInvoices.mockImplementation(all.listInvoices);

  events.progress({ done: 1, total: 9 });
  await app.refresh();
  expect(app.selection).toEqual([gone, kept]);
  events.finished(scanReport());
  events.changed();
  await settle();
  expect(app.selection).toEqual([kept]);
});

test('a page is not asked twice at the same time', async () => {
  const { app, api } = await renderApp();
  api.listInvoices.mockClear();
  await fireEvent.keyDown(grid(), { key: 'End' });
  await settle();
  expect(app.current).not.toBeNull();
  expect(pages(api)).toEqual([[1800, 200]]);
});

test('a key pressed before a refresh is not lost', async () => {
  const { app, api } = await renderApp();
  const slow = deferred<InvoicePage>();
  api.listInvoices.mockReturnValueOnce(slow.promise);
  await fireEvent.keyDown(grid(), { key: 'End' });
  await app.refresh();
  slow.resolve({ total: 2000, rows: [] });
  await settle();
  expect(app.current).not.toBeNull();
  expect(app.current?.id).toEqual(app.rowAt(1999)!.id);
});

test('a long range is completed also during a scan', async () => {
  const { api, events } = scriptedApi();
  const { app } = await renderApp(api);
  await fireEvent.click(rows()[0]!);
  const now = vi.spyOn(performance, 'now');
  const all = createMock();
  let time = 1e9;
  api.listInvoices.mockImplementation(async (filter, offset, limit) => {
    // Each answer takes longer than the time between two updates of the list.
    now.mockReturnValue((time += 5000));
    events.progress({ done: 1, total: 9 });
    return all.listInvoices(filter, offset, limit);
  });
  void app.select(1500, 'range');
  await settle();
  await settle();
  expect(app.selection).toHaveLength(1501);
});

test('a change in the library is not lost with a flag that fails', async () => {
  const { api, events } = scriptedApi();
  const { app } = await renderApp(api);
  const failure = deferred<void>();
  api.setFlag.mockImplementationOnce(async () => {
    await failure.promise;
    throw { code: 'interno', message: 'Non riuscito.' };
  });
  const toggled = app.toggleFlag(app.rowAt(0)!);
  api.listInvoices.mockClear();
  events.changed();
  failure.resolve();
  await toggled;
  await settle();
  expect(api.listInvoices).toHaveBeenCalledOnce();
  // The next flag is not counted wrong.
  api.listInvoices.mockClear();
  await app.toggleFlag(app.rowAt(0)!);
  events.changed();
  await settle();
  expect(api.listInvoices).not.toHaveBeenCalled();
});

test('the parties have their identifier under the name', async () => {
  const api = spyApi();
  const row = (await api.listInvoices({}, 0, 1)).rows[0]!;
  const supplier = { name: 'Alfa', vatId: 'IT00000009990', taxCode: 'XXXXXX00X00X000X' };
  const customer = { name: 'Beta', taxCode: 'YYYYYY00Y00Y000Y' };
  api.listInvoices.mockResolvedValue({ total: 1, rows: [{ ...row, supplier, customer }] });
  await renderApp(api);
  for (const id of [supplier.vatId, customer.taxCode]) {
    expect(within(rows()[0]!).getByText(id).classList).toContain('truncate');
  }
  // The VAT id comes first; the other is in the tooltip.
  expect(within(rows()[0]!).queryByText(supplier.taxCode)).toBeNull();
  expect(within(rows()[0]!).getByText('Alfa').title).toContain(supplier.taxCode);
});

test('the focus is seen also when the current row is not drawn', async () => {
  const { app } = await renderApp();
  // `outline-none` hides the outline of the other classes too.
  const seen = () =>
    grid().className.includes('focus-visible:outline-primary') && !grid().classList.contains('outline-none');
  expect(seen()).toBe(true);
  await app.select(1, 'only');
  await settle();
  // Now it is on the row.
  expect(seen()).toBe(false);
  await scrollTo(1000 * rowHeight());
  expect(seen()).toBe(true);
});
