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
};

/** How long opening a document, or drawing a page, may take. */
export const TIME_LIMIT = 20_000;
/** How long a worker that is to be stopped has to free what it keeps. */
const GRACE = 200;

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

/**
 * Opens a PDF in a worker of its own, which is stopped when `signal` aborts, or when the document
 * takes too long (`TimeoutError`). A PDF can keep it busy for minutes taking gigabytes: a busy
 * worker answers nothing, so it is terminated and nothing of it is waited for.
 */
export async function openPdf(data: Uint8Array, signal: AbortSignal): Promise<PdfDocument> {
  const { getDocument, PDFWorker } = await import('pdfjs-dist/legacy/build/pdf.mjs');
  signal.throwIfAborted();
  const worker = new Worker(workerUrl, { type: 'module' });
  // Its types do not say that the port can be given.
  const port = new PDFWorker({ port: worker as unknown as null });
  // Never fetched, but pdf.js asks for no font without it.
  const standardFontDataUrl = new URL('standard_fonts/', document.baseURI).href;
  const task = getDocument({ ...OPTIONS, wasmUrl: decoders(), standardFontDataUrl, data, worker: port });

  let drawing: RenderTask | undefined;
  /** Why the worker was stopped. */
  let reason: unknown;
  let fail!: (reason: unknown) => void;
  const stopped = new Promise<never>((_, reject) => (fail = reject));
  stopped.catch(() => {});

  function stop(why: unknown) {
    if (reason !== undefined) return;
    reason = why;
    // Before the drawing is cancelled, which would look like a new one taking its place.
    fail(why);
    drawing?.cancel();
    const terminate = () => {
      clearTimeout(grace);
      port.destroy();
      worker.terminate();
    };
    const grace = setTimeout(terminate, GRACE);
    // It frees the fonts given to the page, if the worker answers.
    task.destroy().then(terminate, terminate);
  }

  signal.addEventListener('abort', () => stop(signal.reason), { once: true });
  worker.addEventListener('error', () => stop(new Error('the worker failed')));

  /** What the worker is asked, unless it is stopped or takes too long. */
  async function within<T>(work: () => Promise<T>): Promise<T> {
    if (reason !== undefined) throw reason;
    let timer: ReturnType<typeof setTimeout>;
    const expire = () => {
      // A window that cannot be seen draws nothing: that time does not count.
      if (document.hidden) timer = setTimeout(expire, TIME_LIMIT);
      else stop(new DOMException('the PDF takes too long', 'TimeoutError'));
    };
    timer = setTimeout(expire, TIME_LIMIT);
    try {
      return await Promise.race([work(), stopped]);
    } finally {
      clearTimeout(timer);
    }
  }

  let loaded: Awaited<typeof task.promise>;
  try {
    loaded = await within(() => task.promise);
  } catch (error) {
    stop(error);
    throw error;
  }

  let asked = 0;
  return {
    pages: loaded.numPages,
    async draw(number, canvas, width) {
      const mine = ++asked;
      // Two drawings cannot share a canvas.
      drawing?.cancel();
      await within(async () => {
        const page = await loaded.getPage(number);
        if (mine !== asked || reason !== undefined) return;
        const size = page.getViewport({ scale: 1 });
        const scale = Math.min(
          (width * (window.devicePixelRatio || 1)) / size.width,
          Math.sqrt(MAX_AREA / (size.width * size.height)),
          MAX_SIDE / Math.max(size.width, size.height),
        );
        const viewport = page.getViewport({ scale });
        // A page much longer than wide, or the opposite, still has one pixel.
        canvas.width = Math.max(1, Math.floor(viewport.width) || 1);
        canvas.height = Math.max(1, Math.floor(viewport.height) || 1);
        drawing = page.render({ canvas, viewport });
        try {
          await drawing.promise;
        } catch (error) {
          if ((error as Error).name !== 'RenderingCancelledException') throw error;
        }
      });
    },
  };
}
