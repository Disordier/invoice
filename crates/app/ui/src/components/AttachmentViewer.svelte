<script lang="ts">
  // One attachment. It comes from others: an image is only shown by `<img>`, a PDF is only
  // drawn on a canvas, and nothing of it is ever opened as a page.
  import { onMount } from 'svelte';

  import { toAppError } from '../lib/answers';
  import { openPdf, type PdfDocument } from '../lib/pdf';
  import type { PreviewState } from '../lib/preview.svelte';
  import type { Attachment, AttachmentData, InvoiceId } from '../lib/types';
  import FileName from './FileName.svelte';

  type Props = {
    preview: PreviewState;
    id: InvoiceId;
    attachment: Attachment;
    onexport: () => void;
    onclose: () => void;
  };
  let { preview, id, attachment, onexport, onclose }: Props = $props();

  const NONE = 'Anteprima non disponibile.';
  const PROTECTED = 'Anteprima non disponibile: il PDF è protetto da password.';
  const TOO_SLOW = 'Il PDF non si può mostrare: richiede troppo tempo.';
  const BAD_PAGE = 'Questa pagina non si può mostrare.';
  const IMAGES = new Set(['image/jpeg', 'image/png', 'image/bmp']);

  type Content = { image: string } | { pdf: PdfDocument } | { problem: string };
  /** Undefined while it is on its way. */
  let content: Content | undefined = $state.raw();
  let page = $state(1);
  let canvas: HTMLCanvasElement | undefined = $state();
  let drawing = $state(false);
  /** The page in view could not be drawn. */
  let badPage = $state(false);

  function pdfProblem(error: unknown): string {
    const { name } = error as Error;
    return name === 'TimeoutError' ? TOO_SLOW : name === 'PasswordException' ? PROTECTED : NONE;
  }

  onMount(() => {
    // Aborted on closing: whatever is going on is given up, also the opening of a PDF.
    const closing = new AbortController();
    let address: string | undefined;

    async function make(): Promise<Content | undefined> {
      if (attachment.preview === 'none') return { problem: attachment.problem ?? NONE };
      let data: AttachmentData;
      try {
        data = await preview.attachmentData(id, attachment.index);
      } catch (error) {
        return { problem: toAppError(error).message };
      }
      if (closing.signal.aborted) return undefined;
      // The type is the one that the backend told from the content, and only these.
      if (IMAGES.has(data.mime)) {
        address = URL.createObjectURL(new Blob([data.bytes], { type: data.mime }));
        return { image: address };
      }
      if (data.mime !== 'application/pdf') return { problem: NONE };
      try {
        return { pdf: await openPdf(data.bytes, closing.signal) };
      } catch (error) {
        return { problem: pdfProblem(error) };
      }
    }

    void make().then((result) => {
      if (result && !closing.signal.aborted) content = result;
    });
    return () => {
      closing.abort();
      if (address !== undefined) URL.revokeObjectURL(address);
    };
  });

  $effect(() => {
    if (!content || !('pdf' in content) || !canvas) return;
    const width = canvas.parentElement!.clientWidth || 800;
    let current = true;
    badPage = false;
    drawing = true;
    content.pdf.draw(page, canvas, width).then(
      () => {
        if (current) drawing = false;
      },
      (error) => {
        if (!current) return;
        drawing = false;
        // The document is gone with it; another error is only of this page.
        if ((error as Error).name === 'TimeoutError') content = { problem: TOO_SLOW };
        else badPage = true;
      },
    );
    return () => {
      current = false;
    };
  });

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
  }
</script>

<dialog class="modal" aria-labelledby="attachment-title" {@attach open} {onclose}>
  <div class="modal-box flex h-[90vh] max-h-[90vh] w-11/12 max-w-4xl flex-col p-0">
    <div class="flex items-center gap-3 border-b border-base-300 px-5 py-3">
      <h2 id="attachment-title" class="min-w-0 flex-1 font-semibold">
        <FileName name={attachment.name} />
      </h2>
      {#if content && 'pdf' in content}
        <div class="flex shrink-0 items-center gap-2 text-sm">
          <button type="button" class="btn btn-sm" disabled={page <= 1} onclick={() => page--}>
            Pagina precedente
          </button>
          <span aria-live="polite">Pagina {page} di {content.pdf.pages}</span>
          <button type="button" class="btn btn-sm" disabled={page >= content.pdf.pages} onclick={() => page++}>
            Pagina successiva
          </button>
        </div>
      {/if}
      <button type="button" class="btn btn-sm shrink-0" onclick={onclose}>Chiudi</button>
    </div>
    <!-- It scrolls: the keyboard must get to it. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="flex min-h-0 flex-1 overflow-auto bg-base-200 p-3" tabindex="0" role="group" aria-label="Anteprima dell'allegato">
      {#if !content}
        <span class="loading loading-spinner late m-auto" role="status" aria-label="Lettura dell'allegato"></span>
      {:else if 'problem' in content}
        <div class="m-auto flex max-w-md flex-col items-center gap-3 text-center text-sm">
          <p role="alert" class="wrap-anywhere">{content.problem}</p>
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => {
              onexport();
              onclose();
            }}
          >
            Esporta l'allegato
          </button>
        </div>
      {:else if 'image' in content}
        <img
          class="m-auto max-h-full max-w-full object-contain"
          src={content.image}
          alt={attachment.name}
          onerror={() => {
            content = { problem: NONE };
          }}
        />
      {:else}
        <div class="relative w-full">
          {#if drawing}
            <span
              class="loading loading-spinner late absolute top-4 left-1/2"
              role="status"
              aria-label="Disegno della pagina"
            ></span>
          {/if}
          {#if badPage}
            <p role="alert" class="p-6 text-center text-sm">{BAD_PAGE}</p>
          {/if}
          <canvas bind:this={canvas} class={['mx-auto block max-w-full bg-white shadow', badPage && 'hidden']}></canvas>
        </div>
      {/if}
    </div>
  </div>
  <form method="dialog" class="modal-backdrop">
    <button aria-hidden="true" tabindex="-1">Chiudi</button>
  </form>
</dialog>
