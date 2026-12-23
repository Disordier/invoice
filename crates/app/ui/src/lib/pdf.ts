// Draws the pages of a PDF, which comes from others, on a canvas: nothing of it is run, there
// are no links nor forms, and nothing is asked of the network. pdf.js is loaded when first needed.

import type { RenderTask } from 'pdfjs-dist/legacy/build/pdf.mjs';
// The build for older web views, as those of the systems that do not update them.
import workerUrl from 'pdfjs-dist/legacy/build/pdf.worker.min.mjs?url';
import { LocalFonts } from './pdfFonts';

export type PdfDocument = {
  pages: number;
  /** Draws a page `width` CSS pixels wide, or less if it would be too large. */
  draw(page: number, canvas: HTMLCanvasElement, width: number): Promise<void>;
  close(): void;
};

/** Of a canvas, in pixels. */
const MAX_AREA = 16_000_000;
const MAX_SIDE = 8192;

const OPTIONS = {
  // Not known to this version, which never compiles code from a document; kept in case one does.
  isEvalSupported: false,
  enableXfa: false,
  // The policy of the application does not allow WebAssembly.
  useWasm: false,
  useWorkerFetch: false,
  // The fonts not in the document are those of the application, not those of the system.
  useSystemFonts: false,
  BinaryDataFactory: LocalFonts,
  // All the bytes are there already.
  disableAutoFetch: true,
  disableRange: true,
  disableStream: true,
  // One worker is enough.
  disableWorkerRendering: true,
  // An image larger than this is left out: a page scanned at 600 dpi has a third.
  maxImageSize: 100_000_000,
};

/** Where `vite.config.ts` puts the decoders; the development server has them where npm does. */
function decoders(): string {
  const path = import.meta.env.DEV ? '/node_modules/pdfjs-dist/wasm/' : 'pdfjs/';
  return new URL(path, document.baseURI).href;
}

export async function openPdf(data: Uint8Array): Promise<PdfDocument> {
  const { getDocument, GlobalWorkerOptions } = await import('pdfjs-dist/legacy/build/pdf.mjs');
  GlobalWorkerOptions.workerSrc = workerUrl;
  // Never fetched, but pdf.js asks for no font without it.
  const standardFontDataUrl = new URL('standard_fonts/', document.baseURI).href;
  const task = getDocument({ ...OPTIONS, wasmUrl: decoders(), standardFontDataUrl, data });
  let loaded: Awaited<typeof task.promise>;
  try {
    loaded = await task.promise;
  } catch (error) {
    void task.destroy();
    throw error;
  }

  let drawing: RenderTask | undefined;
  let asked = 0;
  return {
    pages: loaded.numPages,
    async draw(number, canvas, width) {
      const mine = ++asked;
      // Two drawings cannot share a canvas.
      drawing?.cancel();
      const page = await loaded.getPage(number);
      if (mine !== asked) return;
      const size = page.getViewport({ scale: 1 });
      const scale = Math.min(
        (width * (window.devicePixelRatio || 1)) / size.width,
        Math.sqrt(MAX_AREA / (size.width * size.height)),
        MAX_SIDE / Math.max(size.width, size.height),
      );
      const viewport = page.getViewport({ scale });
      canvas.width = Math.floor(viewport.width);
      canvas.height = Math.floor(viewport.height);
      drawing = page.render({ canvas, viewport });
      try {
        await drawing.promise;
      } catch (error) {
        if ((error as Error).name !== 'RenderingCancelledException') throw error;
      }
    },
    close: () => void task.destroy(),
  };
}
