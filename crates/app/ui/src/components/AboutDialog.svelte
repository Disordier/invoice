<script lang="ts">
  import type { AppState } from '../lib/state.svelte';
  import type { AppError } from '../lib/types';
  import Dialog from './Dialog.svelte';

  let { app, onclose }: { app: AppState; onclose: () => void } = $props();

  const info = $derived(app.appInfo());

  /** Said in the dialog, next to the button that failed. */
  let openFailure = $state('');

  async function openReleases() {
    openFailure = '';
    try {
      await app.openReleases();
    } catch (error) {
      openFailure = (error as AppError).message;
    }
  }

  let showNotices = $state(false);
  /** Read only when asked for: it is large. */
  const notices = () => import('../../../../../THIRD-PARTY-NOTICES.md?raw');
</script>

<Dialog title="Informazioni" {onclose}>
  <div class="flex flex-col gap-3">
    <p>Fatture: visualizzatore di fatture elettroniche FatturaPA.</p>
    {#await info}
      <span class="loading loading-spinner loading-sm self-center" aria-label="Lettura delle informazioni"></span>
    {:then { version, logPath, dataPath }}
      <dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
        <dt class="opacity-75">Versione</dt>
        <dd>{version}</dd>
        <dt class="opacity-75">Licenza</dt>
        <dd>MIT oppure Apache-2.0, a scelta</dd>
        <dt class="opacity-75">Registro</dt>
        <dd class="wrap-anywhere select-text">{logPath}</dd>
        <dt class="opacity-75">Dati dell'app</dt>
        <dd class="wrap-anywhere select-text">{dataPath}</dd>
      </dl>
    {:catch error}
      <p role="alert">{(error as AppError).message}</p>
    {/await}
    <div>
      <h3 class="font-semibold">Verifica delle firme</h3>
      <p class="mt-1">
        "valida" indica solo che il file non è stato modificato dopo la firma. La catena di certificati e la
        revoca non vengono verificate, e nemmeno la scadenza. Le marche temporali non sono verificate.
      </p>
    </div>
    <p>
      Per passare a una versione nuova, scaricatela dalla pagina che si apre con "Versioni e novità" e installatela
      sopra quella presente.
    </p>
    <div class="flex flex-wrap gap-2">
      <button type="button" class="btn btn-sm" onclick={openReleases}>Versioni e novità</button>
      <button type="button" class="btn btn-sm" aria-haspopup="dialog" onclick={() => (showNotices = true)}>
        Licenze di terze parti
      </button>
    </div>
    {#if openFailure}
      <p role="alert">{openFailure}</p>
    {/if}
  </div>
</Dialog>

{#if showNotices}
  <Dialog title="Licenze di terze parti" onclose={() => (showNotices = false)}>
    {#await notices()}
      <span class="loading loading-spinner loading-sm" aria-label="Lettura delle licenze"></span>
    {:then { default: text }}
      <pre class="text-xs break-words whitespace-pre-wrap select-text">{text}</pre>
    {:catch}
      <p role="alert">Impossibile leggere le licenze.</p>
    {/await}
  </Dialog>
{/if}
