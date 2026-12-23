import { afterEach, expect, test, vi } from 'vitest';

import { api } from './api';
import { createMock, mock } from './mock';
import type { Row, ScanProgress, ScanReport } from './types';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

afterEach(() => {
  invoke.mockReset();
  vi.useRealTimers();
});

test('a command that the backend does not have yet is refused', async () => {
  await expect(api.listInvoices({}, 0, 50)).rejects.toMatchObject({ code: 'non_disponibile' });
  expect(invoke).not.toHaveBeenCalled();
});

test('a command that the backend has is called', async () => {
  const info = { version: '1', logPath: 'l', dataPath: 'd' };
  invoke.mockResolvedValueOnce(info);
  expect(await api.appInfo()).toEqual(info);
  expect(invoke).toHaveBeenCalledWith('app_info', undefined);
});

test('every failure is an AppError', async () => {
  const error = { code: 'file', message: 'Il file o la cartella non esiste.' };
  invoke.mockRejectedValueOnce(error);
  await expect(api.appInfo()).rejects.toEqual(error);
  invoke.mockRejectedValueOnce('state not managed');
  await expect(api.appInfo()).rejects.toMatchObject({ code: 'interno' });
});

test('the mock has the same functions as the backend', () => {
  expect(Object.keys(mock).sort()).toEqual(Object.keys(api).sort());
});

test('mock: pages of 2000 invoices, newest first', async () => {
  const { total, rows } = await mock.listInvoices({}, 0, 50);
  expect(total).toBe(2000);
  expect(rows).toHaveLength(50);
  const all = (await mock.listInvoices({}, 0, 5000)).rows;
  expect(all).toHaveLength(2000);
  expect(all.slice(0, 50)).toEqual(rows);
  const dates = all.map((row) => row.date ?? '');
  expect(dates).toEqual([...dates].sort().reverse());
  expect(new Set(all.map(({ id }) => `${id.hash} ${id.body}`)).size).toBe(2000);
});

test('mock: the invoices are the same at each run', async () => {
  const page = (api: typeof mock) => api.listInvoices({}, 0, 2000);
  expect(await page(createMock())).toEqual(await page(createMock()));
});

test('mock: only the flagged ones', async () => {
  const mock = createMock();
  const { total, rows } = await mock.listInvoices({ flagged: true }, 0, 50);
  expect(total).toBeGreaterThan(0);
  expect(total).toBeLessThan(2000);
  expect(rows.length).toBeGreaterThan(0);
  expect(rows.every((row) => row.flagged)).toBe(true);

  await mock.setFlag(rows[0]!.id.hash, false);
  const after = await mock.listInvoices({ flagged: true }, 0, 50);
  expect(after.total).toBe(total - rows[0]!.bodyCount);
});

test('mock: the facets count what the filter would select', async () => {
  const facets = await mock.facets('supplier', { year: 2024 });
  for (const { id, count } of facets) {
    expect((await mock.listInvoices({ year: 2024, supplierId: id }, 0, 1)).total).toBe(count);
  }
  // The supplier already chosen does not hide the others.
  const chosen = { year: 2024, supplierId: facets[0]!.id };
  expect(await mock.facets('supplier', chosen)).toEqual(facets);
  const found = await mock.facets('supplier', {}, 'officine ESEMPIO');
  expect(found.map(({ label }) => label)).toEqual(['Officine Esempio S.r.l.']);
});

test('mock: years, months and words', async () => {
  expect(await mock.years()).toEqual([2026, 2025, 2024, 2023, 2022]);
  expect(await mock.months(2024)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
  const march = await mock.listInvoices({ year: 2024, month: 3, text: 'canone officine' }, 0, 100);
  expect(march.total).toBeGreaterThan(0);
  expect(march.rows.every((row) => row.date?.startsWith('2024-03'))).toBe(true);
});

test('mock: a scan tells its progress, and can be stopped', async () => {
  vi.useFakeTimers();
  const mock = createMock();
  const progress: ScanProgress[] = [];
  const reports: ScanReport[] = [];
  await mock.onScanProgress((p) => progress.push(p));
  const unlisten = await mock.onScanFinished((r) => reports.push(r));

  await mock.startScan();
  expect((await mock.libraryState()).scanning).toBe(true);
  await vi.runAllTimersAsync();
  expect(progress.at(-1)).toEqual({ done: 2400, total: 2400 });
  expect(reports).toMatchObject([{ interrupted: false }]);
  expect((await mock.libraryState()).scanning).toBe(false);

  await mock.startScan();
  await vi.advanceTimersByTimeAsync(300);
  await mock.cancelScan();
  expect(reports).toMatchObject([{ interrupted: false }, { interrupted: true }]);

  unlisten();
  await mock.startScan();
  await vi.runAllTimersAsync();
  expect(reports).toHaveLength(2);
});

test('mock: the content of an invoice', async () => {
  const mock = createMock();
  const { rows } = await mock.listInvoices({}, 0, 2000);
  const find = (condition: (row: Row) => boolean) => rows.find(condition)!;

  const strange = find((row) => row.supplier.name.includes('<b>'));
  const page = await mock.renderInvoice(strange.id, { kind: 'completa' });
  expect(page).toContain('&#60;b&#62;');
  expect(page).not.toContain('<b>');

  const { id } = find((row) => row.attachments === 3);
  const attachments = await mock.attachments(id);
  expect(attachments.map(({ preview }) => preview)).toEqual(['pdf', 'image', 'none']);
  const { mime, base64 } = await mock.attachmentData(id, 0);
  expect(mime).toBe('application/pdf');
  expect(atob(base64)).toMatch(/^%PDF-/);
  expect(await mock.exportAttachments(id, [1], '/tmp')).toEqual(['/tmp/immagine.png']);

  const signed = find((row) => row.signed);
  expect((await mock.signatures(signed.id.hash)).signatures.length).toBeGreaterThan(0);

  expect((await mock.deleteInvoices([id.hash])).trashed).toBeGreaterThan(0);
  await expect(mock.renderInvoice(id, { kind: 'completa' })).rejects.toMatchObject({ code: 'non_trovata' });
});
