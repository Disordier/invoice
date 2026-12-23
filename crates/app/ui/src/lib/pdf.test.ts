/// <reference types="node" />
import { readFileSync } from 'node:fs';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { openPdf, TIME_LIMIT } from './pdf';

const { getDocument, PDFWorker, portDestroyed } = vi.hoisted(() => {
  const portDestroyed = vi.fn();
  class PDFWorker {
    port: unknown;
    constructor({ port }: { port: unknown }) {
      this.port = port;
    }
    destroy = portDestroyed;
  }
  return { getDocument: vi.fn(), PDFWorker, portDestroyed };
});
vi.mock('pdfjs-dist/legacy/build/pdf.mjs', () => ({ getDocument, PDFWorker }));

/** The workers that are started, none of which does anything. */
const workers: FakeWorker[] = [];
class FakeWorker {
  terminate = vi.fn();
  fail: () => void = () => {};
  constructor(
    readonly url: string,
    readonly options: WorkerOptions,
  ) {
    workers.push(this);
  }
  addEventListener(type: string, listener: () => void) {
    if (type === 'error') this.fail = listener;
  }
}

/** What never answers, as a busy worker. */
const never = () => new Promise<never>(() => {});
const signal = () => new AbortController().signal;

const tasks: { cancel: ReturnType<typeof vi.fn>; end: () => void }[] = [];
const viewports: number[] = [];
let size = { width: 600, height: 800 };
const destroy = vi.fn<() => Promise<void>>();

const page = {
  getViewport: ({ scale }: { scale: number }) => ({ width: size.width * scale, height: size.height * scale, scale }),
  render: ({ viewport }: { viewport: { scale: number } }) => {
    viewports.push(viewport.scale);
    let end!: () => void;
    let fail!: (error: unknown) => void;
    const promise = new Promise<void>((yes, no) => ((end = yes), (fail = no)));
    const task = { promise, end, cancel: vi.fn(() => fail({ name: 'RenderingCancelledException' })) };
    tasks.push(task);
    return task;
  },
};

beforeEach(() => {
  tasks.length = 0;
  viewports.length = 0;
  size = { width: 600, height: 800 };
  workers.length = 0;
  vi.stubGlobal('Worker', FakeWorker);
  portDestroyed.mockReset();
  destroy.mockReset().mockResolvedValue(undefined);
  getDocument.mockReset();
  getDocument.mockReturnValue({ promise: Promise.resolve({ numPages: 2, getPage: async () => page }), destroy });
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const terminated = () => vi.waitFor(() => expect(workers[0]!.terminate).toHaveBeenCalled());

test('nothing of the document is run, and nothing is asked of the network', async () => {
  const bytes = new Uint8Array([1, 2, 3]);
  const document = await openPdf(bytes, signal());
  expect(document.pages).toBe(2);
  expect(getDocument).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({
      data: bytes,
      isEvalSupported: false,
      enableXfa: false,
      // The policy of the application does not allow WebAssembly.
      useWasm: false,
      useWorkerFetch: false,
      disableAutoFetch: true,
      disableRange: true,
      disableStream: true,
      disableWorkerRendering: true,
    }),
  );
  const { wasmUrl, maxImageSize } = getDocument.mock.calls[0]![0];
  expect(new URL(wasmUrl).origin).toBe(location.origin);
  expect(maxImageSize).toBeGreaterThan(30_000_000);
  // The worker is started here, to be stopped whenever wanted.
  expect(workers).toHaveLength(1);
  expect(workers[0]!.url).toContain('pdf.worker');
  expect(workers[0]!.options).toEqual({ type: 'module' });
  expect(getDocument.mock.calls[0]![0].worker.port).toBe(workers[0]);
});

/** Every file of data that pdf.js can ask for a standard font. */
const FONT_FILES = [
  'FoxitDingbats.pfb',
  'FoxitFixed.pfb',
  'FoxitFixedBold.pfb',
  'FoxitFixedBoldItalic.pfb',
  'FoxitFixedItalic.pfb',
  'FoxitSerif.pfb',
  'FoxitSerifBold.pfb',
  'FoxitSerifBoldItalic.pfb',
  'FoxitSerifItalic.pfb',
  'FoxitSymbol.pfb',
  'LiberationSans-Bold.ttf',
  'LiberationSans-BoldItalic.ttf',
  'LiberationSans-Italic.ttf',
  'LiberationSans-Regular.ttf',
];

test('the standard fonts are those of the application, and are not fetched', async () => {
  const fetch = vi.spyOn(globalThis, 'fetch');
  await openPdf(new Uint8Array(), signal());
  const { useSystemFonts, standardFontDataUrl, BinaryDataFactory } = getDocument.mock.calls[0]![0];
  // The same drawing on every system.
  expect(useSystemFonts).toBe(false);
  expect(new URL(standardFontDataUrl).origin).toBe(location.origin);
  const factory = new BinaryDataFactory({ standardFontDataUrl });
  for (const filename of FONT_FILES) {
    const data: Uint8Array = await factory.fetch({ kind: 'standardFontDataUrl', filename });
    expect(data.length, filename).toBeGreaterThan(10_000);
  }
  // Those of the sans serif that come with pdf.js are under the GPL: Arimo has their measures.
  const sans = await factory.fetch({ kind: 'standardFontDataUrl', filename: 'LiberationSans-Bold.ttf' });
  const arimo = readFileSync('node_modules/@expo-google-fonts/arimo/700Bold/Arimo_700Bold.ttf');
  expect(Buffer.from(sans).equals(arimo)).toBe(true);

  await expect(factory.fetch({ kind: 'standardFontDataUrl', filename: 'Altro.ttf' })).rejects.toThrow();
  await expect(factory.fetch({ kind: 'cMapUrl', filename: 'FoxitSymbol.pfb' })).rejects.toThrow();
  expect(fetch).not.toHaveBeenCalled();
});

test('a page is drawn as wide as asked, but never too large', async () => {
  const canvas = window.document.createElement('canvas');
  const document = await openPdf(new Uint8Array(), signal());
  const drawn = document.draw(1, canvas, 300);
  await vi.waitFor(() => expect(tasks).toHaveLength(1));
  tasks[0]!.end();
  await drawn;
  expect(viewports).toEqual([0.5]);
  expect([canvas.width, canvas.height]).toEqual([300, 400]);

  size = { width: 100_000, height: 1_000_000 };
  const huge = document.draw(2, canvas, 3000);
  await vi.waitFor(() => expect(tasks).toHaveLength(2));
  tasks[1]!.end();
  await huge;
  expect(canvas.width * canvas.height).toBeLessThanOrEqual(16_000_000);
  expect(canvas.height).toBeLessThanOrEqual(8192);
});

test('a new drawing stops the one that is going on, which is not an error', async () => {
  const canvas = window.document.createElement('canvas');
  const document = await openPdf(new Uint8Array(), signal());
  const first = document.draw(1, canvas, 300);
  await vi.waitFor(() => expect(tasks).toHaveLength(1));
  const second = document.draw(2, canvas, 300);
  await vi.waitFor(() => expect(tasks).toHaveLength(2));
  expect(tasks[0]!.cancel).toHaveBeenCalled();
  await expect(first).resolves.toBeUndefined();
  tasks[1]!.end();
  await second;
});

test('closing an idle document frees what pdf.js keeps and stops the worker', async () => {
  const abort = new AbortController();
  await openPdf(new Uint8Array(), abort.signal);
  expect(workers[0]!.terminate).not.toHaveBeenCalled();
  abort.abort();
  expect(destroy).toHaveBeenCalledOnce();
  await terminated();
  expect(portDestroyed).toHaveBeenCalled();
});

test('closing while it is opened stops the worker, which does not answer', async () => {
  getDocument.mockReturnValue({ promise: never(), destroy: destroy.mockImplementation(never) });
  const abort = new AbortController();
  const opening = openPdf(new Uint8Array(), abort.signal);
  const refused = expect(opening).rejects.toMatchObject({ name: 'AbortError' });
  await vi.waitFor(() => expect(getDocument).toHaveBeenCalled());
  abort.abort();
  await refused;
  await terminated();
});

test('closed before it starts, no worker is made', async () => {
  const abort = new AbortController();
  abort.abort();
  await expect(openPdf(new Uint8Array(), abort.signal)).rejects.toMatchObject({ name: 'AbortError' });
  expect(workers).toEqual([]);
});

test('closing while a page is drawn stops the drawing and the worker', async () => {
  destroy.mockImplementation(never);
  const abort = new AbortController();
  const document = await openPdf(new Uint8Array(), abort.signal);
  const drawn = document.draw(1, window.document.createElement('canvas'), 300);
  const refused = expect(drawn).rejects.toMatchObject({ name: 'AbortError' });
  await vi.waitFor(() => expect(tasks).toHaveLength(1));
  abort.abort();
  await refused;
  expect(tasks[0]!.cancel).toHaveBeenCalled();
  await terminated();
});

test('a document that takes too long to open is given up', async () => {
  vi.useFakeTimers();
  getDocument.mockReturnValue({ promise: never(), destroy: destroy.mockImplementation(never) });
  const failed = vi.fn();
  openPdf(new Uint8Array(), signal()).catch(failed);
  await vi.advanceTimersByTimeAsync(TIME_LIMIT - 1);
  expect(failed).not.toHaveBeenCalled();
  expect(workers[0]!.terminate).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1000);
  expect(failed).toHaveBeenCalledWith(expect.objectContaining({ name: 'TimeoutError' }));
  expect(workers[0]!.terminate).toHaveBeenCalled();
});

test('so is a page that takes too long to draw, and the document with it', async () => {
  vi.useFakeTimers();
  destroy.mockImplementation(never);
  const canvas = window.document.createElement('canvas');
  const document = await openPdf(new Uint8Array(), signal());
  const failed = vi.fn();
  document.draw(1, canvas, 300).catch(failed);
  await vi.advanceTimersByTimeAsync(TIME_LIMIT + 1000);
  expect(failed).toHaveBeenCalledWith(expect.objectContaining({ name: 'TimeoutError' }));
  expect(tasks[0]!.cancel).toHaveBeenCalled();
  expect(workers[0]!.terminate).toHaveBeenCalled();
  await expect(document.draw(2, canvas, 300)).rejects.toMatchObject({ name: 'TimeoutError' });
});

test('a page drawn in time leaves no time running', async () => {
  vi.useFakeTimers();
  const document = await openPdf(new Uint8Array(), signal());
  const drawn = document.draw(1, window.document.createElement('canvas'), 300);
  await vi.advanceTimersByTimeAsync(0);
  tasks[0]!.end();
  await drawn;
  await vi.advanceTimersByTimeAsync(TIME_LIMIT * 3);
  expect(workers[0]!.terminate).not.toHaveBeenCalled();
});

test('the time in which the window cannot be seen does not count', async () => {
  vi.useFakeTimers();
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  getDocument.mockReturnValue({ promise: never(), destroy });
  const failed = vi.fn();
  openPdf(new Uint8Array(), signal()).catch(failed);
  await vi.advanceTimersByTimeAsync(TIME_LIMIT * 3);
  expect(failed).not.toHaveBeenCalled();
  hidden.mockReturnValue(false);
  await vi.advanceTimersByTimeAsync(TIME_LIMIT);
  expect(failed).toHaveBeenCalled();
  hidden.mockRestore();
});

test('a document that cannot be opened, or a worker that fails, leave no worker', async () => {
  const invalid = Object.assign(new Error('x'), { name: 'InvalidPDFException' });
  getDocument.mockReturnValueOnce({ promise: Promise.reject(invalid), destroy });
  await expect(openPdf(new Uint8Array(), signal())).rejects.toBe(invalid);
  await terminated();

  getDocument.mockReturnValueOnce({ promise: never(), destroy });
  const opening = openPdf(new Uint8Array(), signal());
  const refused = expect(opening).rejects.toThrow();
  await vi.waitFor(() => expect(workers).toHaveLength(2));
  workers[1]!.fail();
  await refused;
  await vi.waitFor(() => expect(workers[1]!.terminate).toHaveBeenCalled());
});

test('a page of any shape gives a canvas that can be drawn on', async () => {
  const canvas = window.document.createElement('canvas');
  const document = await openPdf(new Uint8Array(), signal());
  for (const [width, height] of [[1, 10_000_000], [10_000_000, 1]] as const) {
    size = { width, height };
    const drawn = document.draw(1, canvas, 800);
    await vi.waitFor(() => expect(tasks.length).toBeGreaterThan(0));
    tasks.pop()!.end();
    await drawn;
    expect(Math.min(canvas.width, canvas.height)).toBe(1);
    expect(canvas.width * canvas.height).toBeLessThanOrEqual(16_000_000);
  }
});
