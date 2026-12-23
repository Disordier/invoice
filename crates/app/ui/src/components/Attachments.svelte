<script lang="ts">
  // The files inside the invoice. Names and contents are of whoever sent it.
  import { toAppError } from '../lib/answers';
  import { formatSize } from '../lib/format';
  import type { PreviewState } from '../lib/preview.svelte';
  import type { AppError, Attachment, AttachmentExport } from '../lib/types';
  import AttachmentViewer from './AttachmentViewer.svelte';
  import FileName from './FileName.svelte';

  // Two texts and not the object of the row, which is another at each refresh.
  let { preview, hash, body }: { preview: PreviewState; hash: string; body: number } = $props();

  const id = $derived({ hash, body });
  const answer = $derived(preview.attachments(id));

  let opened: Attachment | undefined = $state.raw();
  let exporting = $state(false);
  let outcome: AttachmentExport | { problem: string } | undefined = $state.raw();

  async function save(indexes?: number[]) {
    exporting = true;
    outcome = undefined;
    try {
      outcome = await preview.exportAttachments(id, indexes);
    } catch (error) {
      outcome = { problem: toAppError(error).message };
    } finally {
      exporting = false;
    }
  }

  /** The names and formats that say the same as each kind of content; none does for a program. */
  const SAYS: Record<string, string[]> = {
    PDF: ['pdf'],
    PNG: ['png'],
    JPEG: ['jpg', 'jpeg'],
    BMP: ['bmp'],
    ZIP: ['zip', 'docx', 'xlsx', 'pptx', 'odt', 'ods', 'odp'],
  };

  /** What the content is, if it is not what the name or the declared format say. */
  function truth({ name, format, kind }: Attachment): string | undefined {
    if (!kind) return undefined;
    const dot = name.lastIndexOf('.');
    const said = [format, dot > 0 ? name.slice(dot + 1) : undefined].filter((text) => text !== undefined);
    const agree = said.length > 0 && said.every((text) => SAYS[kind]?.includes(text.toLowerCase()));
    if (agree) return undefined;
    return kind === 'programma' ? 'il contenuto è un programma' : `il contenuto è ${kind}`;
  }

  function written(count: number): string {
    if (count === 0) return 'Non è stato scritto nessun file.';
    return count === 1 ? 'È stato scritto 1 file.' : `Sono stati scritti ${count} file.`;
  }
</script>

<!-- It scrolls: the keyboard must get to it. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<section
  aria-label="Allegati"
  tabindex="0"
  class="max-h-1/2 shrink-0 overflow-auto border-b border-base-300 bg-base-100 px-4 py-3 text-sm"
>
  {#await answer}
    <span class="loading loading-spinner loading-sm" aria-label="Lettura degli allegati"></span>
  {:then list}
    <div class="mb-2 flex items-center justify-between gap-2">
      <h3 class="font-semibold">Allegati</h3>
      <button type="button" class="btn btn-sm" disabled={exporting} onclick={() => save()}>Esporta tutti</button>
    </div>
    <ul class="divide-y divide-base-300">
      {#each list as attachment (attachment.index)}
        {const { name, format, size, index, problem } = $derived(attachment)}
        {const actual = $derived(truth(attachment))}
        <li class="flex items-center gap-2 py-1.5">
          <div class="min-w-0 flex-1">
            <div class="font-medium"><FileName {name} /></div>
            <div class="text-xs wrap-anywhere">
              <span class="opacity-75"
                >{format ?? 'formato non indicato'}{size === undefined ? '' : ` · ${formatSize(size)}`}</span
              >
              {#if actual}<strong>· {actual}</strong>{/if}
              {#if problem}<span>· {problem}</span>{/if}
            </div>
          </div>
          <button type="button" class="btn btn-ghost btn-sm" aria-label="Apri {name}" onclick={() => (opened = attachment)}>
            Apri
          </button>
          <button
            type="button"
            class="btn btn-ghost btn-sm"
            aria-label="Esporta {name}"
            disabled={exporting}
            onclick={() => save([index])}
          >
            Esporta
          </button>
        </li>
      {/each}
    </ul>
    {#if outcome}
      {#if 'problem' in outcome}
        <p role="alert" class="mt-2 wrap-anywhere">{outcome.problem}</p>
      {:else}
        <p role="status" class="mt-2">{written(outcome.written.length)}</p>
        {#if outcome.failed.length > 0}
          <div role="alert" class="mt-1">
            <p>Non è stato possibile esportare:</p>
            <ul class="list-disc pl-5">
              {#each outcome.failed as { index, name, message } (index)}
                <li class="wrap-anywhere">{name || `allegato ${index + 1}`}: {message}</li>
              {/each}
            </ul>
          </div>
        {/if}
      {/if}
    {/if}
  {:catch error}
    <p role="alert">{(error as AppError).message}</p>
  {/await}
</section>

{#if opened}
  <AttachmentViewer
    {preview}
    {id}
    attachment={opened}
    onexport={() => save([opened!.index])}
    onclose={() => (opened = undefined)}
  />
{/if}
