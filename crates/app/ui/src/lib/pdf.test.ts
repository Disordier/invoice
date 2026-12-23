/// <reference types="node" />
import { readFileSync } from 'node:fs';
import { beforeEach, expect, test, vi } from 'vitest';

import { openPdf } from './pdf';

const { getDocument, GlobalWorkerOptions } = vi.hoisted(() => ({
  getDocument: vi.fn(),
  GlobalWorkerOptions: { workerSrc: '' },
}));
vi.mock('pdfjs-dist/legacy/build/pdf.mjs', () => ({ getDocument, GlobalWorkerOptions }));

const tasks: { cancel: ReturnType<typeof vi.fn>; end: () => void }[] = [];
const viewports: number[] = [];
let size = { width: 600, height: 800 };
const destroy = vi.fn();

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
  destroy.mockReset();
  getDocument.mockReset();
  getDocument.mockReturnValue({ promise: Promise.resolve({ numPages: 2, getPage: async () => page }), destroy });
});

test('nothing of the document is run, and nothing is asked of the network', async () => {
  const bytes = new Uint8Array([1, 2, 3]);
  const document = await openPdf(bytes);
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
  expect(GlobalWorkerOptions.workerSrc).toContain('pdf.worker');
  document.close();
  expect(destroy).toHaveBeenCalledOnce();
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
  await openPdf(new Uint8Array());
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
  const document = await openPdf(new Uint8Array());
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
  const document = await openPdf(new Uint8Array());
  const first = document.draw(1, canvas, 300);
  await vi.waitFor(() => expect(tasks).toHaveLength(1));
  const second = document.draw(2, canvas, 300);
  await vi.waitFor(() => expect(tasks).toHaveLength(2));
  expect(tasks[0]!.cancel).toHaveBeenCalled();
  await expect(first).resolves.toBeUndefined();
  tasks[1]!.end();
  await second;
});
