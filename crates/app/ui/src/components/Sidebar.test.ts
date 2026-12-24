import { fireEvent, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import type { Facet } from '../lib/types';
import { deferred, renderApp, settle, stubLayout } from '../test/render';

beforeEach(() => stubLayout());
afterEach(() => vi.restoreAllMocks());

const group = (name: string) => within(screen.getByRole('group', { name }));
const button = (name: string, label: string) =>
  group(name).getByRole<HTMLButtonElement>('button', { name: label });
const names = (name: string) =>
  group(name)
    .getAllByRole('button')
    .map((button) => button.textContent!.replace(/\s+/g, ' ').trim());

test('years and months; the months are those of the year', async () => {
  const { app, api } = await renderApp();
  expect(names('Anni')).toEqual(['Tutti', '2026', '2025', '2024', '2023', '2022']);
  // Without a year the months are those of all the years.
  expect(api.months).toHaveBeenLastCalledWith({});
  expect(button('Mesi', 'Marzo').disabled).toBe(false);
  await fireEvent.click(button('Mesi', 'Marzo'));
  expect(app.filter).toEqual({ month: 3 });
  await fireEvent.click(button('Mesi', 'Marzo'));
  expect(app.filter).toEqual({});

  api.months.mockResolvedValueOnce([
    { month: 1, count: 2 },
    { month: 3, count: 1234 },
  ]);
  await fireEvent.click(button('Anni', '2025'));
  await settle();
  expect(api.months).toHaveBeenCalledWith({ year: 2025 });
  expect(button('Mesi', 'Marzo').disabled).toBe(false);
  expect(button('Mesi', 'Aprile').disabled).toBe(true);
  expect(button('Mesi', 'Marzo').textContent).toContain('1.234');
  await fireEvent.click(button('Mesi', 'Marzo'));
  expect(app.filter).toEqual({ year: 2025, month: 3 });
  expect(button('Mesi', 'Marzo').getAttribute('aria-pressed')).toBe('true');

  // The month chosen gives back all of them.
  await fireEvent.click(button('Mesi', 'Marzo'));
  expect(app.filter).toEqual({ year: 2025 });
  await fireEvent.click(button('Mesi', 'Marzo'));
  expect(app.filter).toEqual({ year: 2025, month: 3 });

  // The counts follow the other filters.
  await fireEvent.click(group('Cedenti').getAllByRole('button')[1]!);
  await settle();
  expect(api.months).toHaveBeenLastCalledWith(app.filter);
  expect(api.years).toHaveBeenLastCalledWith(app.filter);
  // The year chosen stays, also if those invoices have none in it.
  api.years.mockResolvedValueOnce([2026]);
  await fireEvent.click(group('Cedenti').getAllByRole('button')[2]!);
  await settle();
  expect(names('Anni')).toEqual(['Tutti', '2026', '2025']);
  expect(app.filter.supplierId).toBeDefined();
  await fireEvent.click(button('Cedenti', 'Tutti'));

  // The month of a year is not that of another.
  await fireEvent.click(button('Anni', '2024'));
  expect(app.filter).toEqual({ year: 2024 });
});

test('the parties have "Tutti", the counts, and follow the other filters', async () => {
  const { app, api } = await renderApp();
  const [first] = await api.facets('supplier', {});
  expect(names('Cedenti').slice(0, 2)).toEqual(['Tutti', `${first!.label} ${first!.count}`]);

  await fireEvent.click(group('Cedenti').getAllByRole('button')[1]!);
  await settle();
  expect(app.filter).toEqual({ supplierId: first!.id });
  expect(api.facets).toHaveBeenLastCalledWith('customer', app.filter, undefined);
  await fireEvent.click(button('Cedenti', 'Tutti'));
  expect(app.filter).toEqual({});
});

test('searching among the parties does not touch the list', async () => {
  const { api } = await renderApp();
  api.facets.mockClear();
  api.listInvoices.mockClear();
  const search = screen.getByRole('searchbox', { name: 'Cerca tra i cedenti' });
  await fireEvent.input(search, { target: { value: 'officine es' } });
  await fireEvent.input(search, { target: { value: 'officine esempio' } });
  expect(api.facets).not.toHaveBeenCalled();
  await vi.waitFor(() => expect(names('Cedenti')).toHaveLength(2));
  expect(names('Cedenti')[1]).toMatch(/^Officine Esempio S\.r\.l\./);
  expect(api.facets.mock.calls).toEqual([['supplier', {}, 'officine esempio']]);
  expect(api.listInvoices).not.toHaveBeenCalled();
});

test('the late answer to an old search is discarded', async () => {
  const { app, api } = await renderApp();
  const slow = deferred<Facet[]>();
  api.facets.mockReturnValueOnce(slow.promise);
  app.searchParty('supplier', 'vecchia');
  await vi.waitFor(() => expect(api.facets).toHaveBeenLastCalledWith('supplier', {}, 'vecchia'));
  app.searchParty('supplier', 'officine esempio');
  await vi.waitFor(() => expect(names('Cedenti')).toHaveLength(2));
  slow.resolve([{ id: 'x', label: 'Vecchia', count: 1 }]);
  await settle();
  expect(names('Cedenti')[1]).toMatch(/^Officine/);
});

test('the choice stays in view when the other filters leave nothing of it', async () => {
  const { app, api } = await renderApp();
  const [chosen] = await api.facets('supplier', {});
  await fireEvent.click(group('Cedenti').getAllByRole('button')[1]!);
  await settle();
  api.facets.mockResolvedValue([]);
  app.setFilter({ year: 2022 });
  await settle();
  expect(names('Cedenti')).toEqual(['Tutti', `${chosen!.label} 0`]);
});

test('all the filters are removed at once', async () => {
  const { app, api } = await renderApp();
  expect(screen.queryByRole('button', { name: 'Azzera filtri' })).toBeNull();
  app.setFilter({ year: 2025 });
  app.setText('canone');
  await vi.waitFor(() => expect(app.filter).toEqual({ year: 2025, text: 'canone' }));
  await settle();
  api.listInvoices.mockClear();
  await fireEvent.click(screen.getByRole('button', { name: 'Azzera filtri' }));
  await settle();
  expect(app.filter).toEqual({});
  const search = screen.getByRole<HTMLInputElement>('searchbox', { name: 'Cerca nelle fatture' });
  expect(search.value).toBe('');
  expect(api.listInvoices).toHaveBeenCalledOnce();
});

test('the arrows go through the parties', async () => {
  await renderApp();
  const buttons = group('Cedenti').getAllByRole('button');
  expect(buttons.filter((button) => button.tabIndex === 0)).toEqual([buttons[0]]);
  buttons[0]!.focus();
  await fireEvent.keyDown(buttons[0]!, { key: 'ArrowDown' });
  expect(document.activeElement).toBe(buttons[1]);
  await fireEvent.keyDown(buttons[1]!, { key: 'ArrowUp' });
  expect(document.activeElement).toBe(buttons[0]);
});

test('a party chosen far down the list stays in view, with the focus', async () => {
  const { app } = await renderApp();
  const list = screen.getByRole('group', { name: 'Cedenti' });
  list.scrollTop = 28 * 30;
  await fireEvent.scroll(list);
  await settle();
  const chosen = app.parties.supplier.facets[34]!;
  const target = group('Cedenti').getByTitle(`${chosen.label.trim()} ${chosen.id}`);
  target.focus();
  await fireEvent.click(target);
  await settle();
  expect(app.filter).toEqual({ supplierId: chosen.id });
  expect(list.scrollTop).toBe(28 * 30);
  expect(document.activeElement?.textContent).toContain(chosen.label.trim());
  expect(document.activeElement?.getAttribute('aria-pressed')).toBe('true');
});

test('the choice is brought into view when another filter moves it', async () => {
  const { app, api } = await renderApp();
  const facets = await api.facets('supplier', {});
  const chosen = facets[2]!;
  app.chooseParty('supplier', chosen);
  await settle();
  const others = Array.from({ length: 60 }, (_, i) => ({ id: `x${i}`, label: `A ${i}`, count: 1 }));
  api.facets.mockResolvedValue([...others, chosen]);
  app.setFilter({ year: 2025 });
  await settle();
  const list = screen.getByRole('group', { name: 'Cedenti' });
  expect(list.scrollTop).toBe(28 * 62 - 600);
  expect(group('Cedenti').getByTitle(`${chosen.label.trim()} ${chosen.id}`)).toBeTruthy();
});

test('the divider between suppliers and customers moves, and the end saves it', async () => {
  const { app, api } = await renderApp();
  const divider = screen.getByRole('separator', { name: 'Altezza dei cedenti' });
  expect(divider.getAttribute('aria-orientation')).toBe('horizontal');
  expect(app.share).toBe(50);

  divider.focus();
  await fireEvent.keyDown(divider, { key: 'ArrowDown' });
  expect(app.share).toBeGreaterThan(50);
  expect(api.setSetting).toHaveBeenLastCalledWith('parties', String(app.share));
  await fireEvent.keyDown(divider, { key: 'ArrowUp' });
  await fireEvent.keyDown(divider, { key: 'ArrowUp' });
  expect(app.share).toBeLessThan(50);
});
