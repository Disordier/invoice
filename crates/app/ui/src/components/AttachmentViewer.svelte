<script lang="ts">
  // One attachment. It comes from others: an image is only shown by `<img>`, a PDF is only
  // drawn on a canvas, and nothing of it is ever opened as a page.
  import { onMount } from 'svelte';

  import { toAppError } from '../lib/answers';
  import { openPdf, type PdfDocument } from '../lib/pdf';
  import type { PreviewState } from '../lib/preview.svelte';
  import type { Attachment, AttachmentData, InvoiceId } from '../lib/types';

  type Props = { preview: PreviewState; id: InvoiceId; attachment: Attachment; onclose: () => void };
  let { preview, id, attachment, onclose }: Props = $props();

  const NONE = 'Anteprima non disponibile.';
  const PROTECTED = 'Anteprima non disponibile: il PDF è protetto da password.';
  const IMAGES = new Set(['image/jpeg', 'image/png', 'image/bmp']);

  type Content = { image: string } | { pdf: PdfDocument } | { problem: string };
  /** Undefined while it is on its way. */
  let content: Content | undefined = $state.raw();
  let page = $state(1);
  let canvas: HTMLCanvasElement | undefined = $state();

  onMount(() => {
    let closed = false;
    let made: Content | undefined;
    /** Frees what holds the content. */
    const free = (old: Content) => {
      if ('image' in old) URL.revokeObjectURL(old.image);
      else if ('pdf' in old) old.pdf.close();
    };

    async function make(): Promise<Content | undefined> {
      if (attachment.preview === 'none') return { problem: NONE };
      let data: AttachmentData;
      try {
        data = await preview.attachmentData(id, attachment.index);
      } catch (error) {
        return { problem: toAppError(error).message };
      }
      if (closed) return undefined;
      // The type is the one that the backend told from the content, and only these.
      if (IMAGES.has(data.mime)) {
        return { image: URL.createObjectURL(new Blob([data.bytes], { type: data.mime })) };
      }
      if (data.mime !== 'application/pdf') return { problem: NONE };
      try {
        return { pdf: await openPdf(data.bytes) };
      } catch (error) {
        return { problem: (error as Error).name === 'PasswordException' ? PROTECTED : NONE };
      }
    }

    void make().then((result) => {
      if (!result) return;
      if (closed) free(result);
      else content = made = result;
    });
    return () => {
      closed = true;
      if (made) free(made);
    };
  });

  $effect(() => {
    if (!content || !('pdf' in content) || !canvas) return;
    const width = canvas.parentElement!.clientWidth || 800;
    content.pdf.draw(page, canvas, width).catch(() => (content = { problem: NONE }));
  });

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
  }
</script>

<dialog class="modal" aria-labelledby="attachment-title" {@attach open} {onclose}>
  <div class="modal-box flex h-[90vh] max-h-[90vh] w-11/12 max-w-4xl flex-col p-0">
    <div class="flex items-center gap-3 border-b border-base-300 px-5 py-3">
      <h2 id="attachment-title" class="min-w-0 flex-1 truncate font-semibold" title={attachment.name}>
        {attachment.name}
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
        <p role="alert" class="m-auto max-w-md text-center text-sm wrap-anywhere">{content.problem}</p>
      {:else if 'image' in content}
        <img
          class="m-auto max-h-full max-w-full object-contain"
          src={content.image}
          alt={attachment.name}
          onerror={() => {
            if (content && 'image' in content) URL.revokeObjectURL(content.image);
            content = { problem: NONE };
          }}
        />
      {:else}
        <div class="w-full">
          <canvas bind:this={canvas} class="mx-auto block max-w-full bg-white shadow"></canvas>
        </div>
      {/if}
    </div>
  </div>
  <form method="dialog" class="modal-backdrop">
    <button aria-hidden="true" tabindex="-1">Chiudi</button>
  </form>
</dialog>
