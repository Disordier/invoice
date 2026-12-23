import { fireEvent, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { renderApp, settle, spyApi, stubLayout } from '../test/render';

const FILTERS = 'Larghezza dei filtri';
const LIST = "Larghezza dell'elenco";

beforeEach(() => {
  stubLayout();
  vi.stubGlobal('innerWidth', 1280);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const handle = (name: string) => screen.getByRole('separator', { name });
const width = (name: string) => Number(handle(name).getAttribute('aria-valuenow'));
const saved = (api: ReturnType<typeof spyApi>) =>
  api.setSetting.mock.calls.filter(([key]) => key === 'columns').map(([, value]) => JSON.parse(value));

test('dragging a divider changes a column, and the end saves the widths', async () => {
  const { api } = await renderApp();
  const before = width(FILTERS);
  const divider = handle(FILTERS);
  await fireEvent.pointerDown(divider, { clientX: 100, button: 0, pointerId: 1 });
  await fireEvent.pointerMove(divider, { clientX: 130, pointerId: 1 });
  await fireEvent.pointerMove(divider, { clientX: 140, pointerId: 1 });
  expect(width(FILTERS)).toBe(before + 40);
  expect(saved(api)).toEqual([]);

  await fireEvent.pointerUp(divider, { clientX: 140, pointerId: 1 });
  expect(saved(api)).toHaveLength(1);
  const [columns] = saved(api);
  expect(columns).toHaveLength(3);
  expect(columns[0]).toBe(before + 40);

  // Without a button pressed nothing moves.
  await fireEvent.pointerMove(divider, { clientX: 300, pointerId: 1 });
  expect(width(FILTERS)).toBe(before + 40);
});

test('the arrows move a divider, within its limits', async () => {
  const { api } = await renderApp();
  const before = width(LIST);
  const divider = handle(LIST);
  await fireEvent.keyDown(divider, { key: 'ArrowRight' });
  expect(width(LIST)).toBe(before + 16);
  expect(saved(api)).toHaveLength(1);
  for (let i = 0; i < 100; i++) await fireEvent.keyDown(divider, { key: 'ArrowLeft' });
  expect(width(LIST)).toBe(Number(divider.getAttribute('aria-valuemin')));
});

test('the widths saved are used again', async () => {
  const api = spyApi();
  api.getSettings.mockResolvedValue({ columns: '[300,400,580]' });
  await renderApp(api);
  expect([width(FILTERS), width(LIST)]).toEqual([300, 400]);
});

test.each(['{"a":', '7', '["x",null]', '[-5,1e99]'])('widths that make no sense: %s', async (columns) => {
  const api = spyApi();
  api.getSettings.mockResolvedValue({ columns });
  await renderApp(api);
  for (const name of [FILTERS, LIST]) {
    expect(width(name)).toBeGreaterThan(100);
    expect(width(name)).toBeLessThan(1280);
  }
});

test('in a narrow window the columns leave room to the preview', async () => {
  const api = spyApi();
  api.getSettings.mockResolvedValue({ columns: '[300,640,340]' });
  const { app } = await renderApp(api);
  vi.stubGlobal('innerWidth', 900);
  await fireEvent(window, new Event('resize'));
  await settle();
  expect(width(FILTERS) + width(LIST)).toBeLessThanOrEqual(900 - 260);
  // What the user chose comes back with the room for it.
  expect(app.columns).toEqual([300, 640]);
});
