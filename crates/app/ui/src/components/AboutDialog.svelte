<script lang="ts">
  import type { AppState } from '../lib/state.svelte';
  import type { AppError } from '../lib/types';
  import Dialog from './Dialog.svelte';

  let { app, onclose }: { app: AppState; onclose: () => void } = $props();

  const info = $derived(app.appInfo());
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
  </div>
</Dialog>
