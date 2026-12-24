<script lang="ts">
  // The invoice chosen in the list. Its page comes from others: it is shown only
  // in a frame that can do nothing, and never gets into this document.
  import { untrack } from 'svelte';

  import { keyOf, type AppState } from '../lib/state.svelte';
  import Attachments from './Attachments.svelte';
  import FileName from './FileName.svelte';
  import Icon from './Icon.svelte';
  import SignaturePanel from './SignaturePanel.svelte';
  import ViewSelect from './ViewSelect.svelte';
  import Zoom from './Zoom.svelte';

  let { app }: { app: AppState } = $props();

  const { preview } = $derived(app);
  /** The row is another object after each refresh: the invoice is the same as long as this is. */
  const key = $derived(app.current && keyOf(app.current.id));
  /** Likewise, so that the panels do not read the file again. */
  const hash = $derived(app.current?.id.hash);
  const body = $derived(app.current?.id.body);
  /** The panel open below the buttons, until another invoice is chosen. */
  let panel = $derived.by((): 'signatures' | 'attachments' | undefined => {
    void key;
    return undefined;
  });
  const toggle = (wanted: typeof panel) => (panel = panel === wanted ? undefined : wanted);

  let exporting = $state(false);
  async function exportHtml() {
    exporting = true;
    await app.exportHtml(app.current!);
    exporting = false;
  }

  const load = () => preview.show(app.current?.id, preview.view);
  $effect(() => {
    void key;
    void preview.view;
    untrack(load);
  });
</script>

{#if app.current}
  {const { fileName, insideEmail, path, signed, timestamped, attachments } = $derived(app.current)}
  <div class="flex h-full flex-col">
    <div class="shrink-0 border-b border-base-300 bg-base-100 px-4 py-2">
      <!-- During a scan the name can be missing for a moment. -->
      <h2 class="text-sm font-medium" title={path}>
        <FileName name={fileName || 'Fattura'} inside={insideEmail} title={path} />
      </h2>
      <div class="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <div class="flex min-w-0 items-center gap-1">
          <ViewSelect {preview} />
          <button
            type="button"
            class="btn btn-ghost btn-sm btn-square"
            aria-label="Ricarica l'anteprima"
            title="Ricarica l'anteprima"
            onclick={load}
          >
            <Icon name="refresh" />
          </button>
          {#if signed || timestamped}
            <button
              type="button"
              class={['btn btn-sm', panel !== 'signatures' && 'btn-ghost']}
              aria-expanded={panel === 'signatures'}
              title="Dati di firma"
              onclick={() => toggle('signatures')}
            >
              <Icon name="signed" />Firma
            </button>
          {/if}
          {#if attachments > 0}
            <button
              type="button"
              class={['btn btn-sm', panel !== 'attachments' && 'btn-ghost']}
              aria-expanded={panel === 'attachments'}
              onclick={() => toggle('attachments')}
            >
              <Icon name="attachment" />Allegati ({attachments})
            </button>
          {/if}
        </div>
        <Zoom {preview} />
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="btn btn-ghost btn-sm"
            title="Stampa questa fattura, nella vista scelta"
            disabled={app.printing !== undefined}
            onclick={() => app.askPrint([app.current!.id])}
          >
            <Icon name="print" />Stampa
          </button>
          <button
            type="button"
            class="btn btn-ghost btn-sm"
            title="Salva la fattura in un file HTML, nella vista scelta"
            disabled={exporting}
            onclick={exportHtml}
          >
            <Icon name="export" />Esporta HTML
          </button>
          <button
            type="button"
            class="btn btn-ghost btn-sm btn-square"
            aria-label="Mostra nella cartella"
            title="Mostra il file nella sua cartella"
            onclick={() => app.reveal(app.current!)}
          >
            <Icon name="folder" />
          </button>
        </div>
      </div>
    </div>
    {#if panel === 'signatures' && hash}
      <SignaturePanel {preview} {hash} />
    {:else if panel === 'attachments' && hash && body !== undefined}
      <Attachments {preview} {hash} {body} />
    {/if}
    {#if !preview.page}
      <span
        class="loading loading-spinner late m-auto"
        role="status"
        aria-label="Preparazione dell'anteprima"
      ></span>
    {:else if 'problem' in preview.page}
      <div role="alert" class="m-auto flex max-w-md flex-col items-center gap-3 p-6 text-center text-sm">
        <Icon name="alert" class="size-10 text-warning" />
        <p class="wrap-anywhere">{preview.page.problem}</p>
      </div>
    {:else}
      <div class="min-h-0 flex-1 overflow-hidden">
        <!-- Drawn larger or smaller, it always fills the pane. The property `zoom` is not for
             this: WebKitGTK does not apply its changes to a frame that is already loaded. -->
        <div
          class="origin-top-left"
          style:transform="scale({preview.zoom / 100})"
          style:width="{10000 / preview.zoom}%"
          style:height="{10000 / preview.zoom}%"
        >
          <!-- `sandbox` stays empty: any permission would be given to whoever wrote the page. -->
          {#key preview.page}
            <iframe
              title="Anteprima della fattura"
              sandbox=""
              referrerpolicy="no-referrer"
              srcdoc={preview.page.html}
              class="block size-full border-0 bg-white scheme-light"
            ></iframe>
          {/key}
        </div>
      </div>
    {/if}
  </div>
{:else}
  <div class="flex h-full flex-col items-center justify-center gap-3 p-6 text-center text-sm">
    <Icon name="invoice" class="size-12 opacity-40" />
    <p class="opacity-75">Seleziona una fattura dall'elenco</p>
  </div>
{/if}
