// What the tests of the components share.

import { fireEvent, render, screen } from '@testing-library/svelte';
import { vi, type Mocked } from 'vitest';

import App from '../App.svelte';
import { createControl, createMock, type MockControl } from '../lib/mock';
import { AppState } from '../lib/state.svelte';
import type { Api, PecProgress, PecResult, ScanProgress, ScanReport } from '../lib/types';

/** jsdom has no layout: every element gets this height. Nor has it modal dialogs. */
export function stubLayout(height = 600) {
  vi.spyOn(Element.prototype, 'clientHeight', 'get').mockReturnValue(height);
  vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(400);
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
    this.dispatchEvent(new Event('close'));
  };
}

/** A mock backend whose calls are recorded. */
export function spyApi(control: MockControl = createControl()): Mocked<Api> {
  const api = createMock(control);
  for (const name of Object.keys(api) as (keyof Api)[]) vi.spyOn(api, name);
  return api as Mocked<Api>;
}

/** The same, with the events sent by the test. */
export function scriptedApi() {
  const api = spyApi();
  const events = {
    progress: (_: ScanProgress) => {},
    finished: (_: ScanReport) => {},
    changed: () => {},
    pecProgress: (_: PecProgress) => {},
    pecFinished: (_: PecResult[]) => {},
  };
  api.onScanProgress.mockImplementation(async (handler) => ((events.progress = handler), () => {}));
  api.onScanFinished.mockImplementation(async (handler) => ((events.finished = handler), () => {}));
  api.onLibraryChanged.mockImplementation(async (handler) => ((events.changed = handler), () => {}));
  api.onPecProgress.mockImplementation(async (handler) => ((events.pecProgress = handler), () => {}));
  api.onPecFinished.mockImplementation(async (handler) => ((events.pecFinished = handler), () => {}));
  return { api, events };
}

export function scanReport(changes: Partial<ScanReport> = {}): ScanReport {
  const none = { added: 0, updated: 0, removed: 0, unchanged: 0, notInvoices: 0, errors: 0 };
  return { ...none, interrupted: false, ...changes };
}

export function pecResult(changes: Partial<PecResult> = {}): PecResult {
  const none = { saved: 0, alreadyThere: 0, skipped: 0, interrupted: false };
  return { mailboxId: 1, name: 'Ditta Titolare', ...none, ...changes };
}

/** The whole window, once it shows the list or why it cannot. */
export async function renderApp(api: Mocked<Api> = spyApi()) {
  const app = new AppState(api);
  const view = render(App, { app });
  await vi.waitFor(() => {
    if (!app.library || app.loading) throw new Error('still loading');
  });
  await settle();
  return { app, api, ...view };
}

/** Lets the pending answers arrive and be drawn. */
export async function settle() {
  for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 0));
}

export const grid = () => screen.getByRole('grid', { name: 'Fatture' });
export const rows = () => screen.getAllByRole('row');

export async function scrollTo(top: number) {
  grid().scrollTop = top;
  await fireEvent.scroll(grid());
  await settle();
}

/** An answer that is given by hand. */
export function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((yes, no) => ([resolve, reject] = [yes, no]));
  return { promise, resolve, reject };
}
