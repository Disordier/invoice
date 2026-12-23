<script lang="ts">
  import { formatCount } from '../lib/format';
  import type { AppState } from '../lib/state.svelte';
  import type { AppError } from '../lib/types';

  let { app, onclose }: { app: AppState; onclose: () => void } = $props();

  /** So many files with an error say that the folder is the wrong one. */
  const MOST = 500;
  const errors = $derived(app.scanErrors());

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
  }
</script>

<dialog class="modal" aria-labelledby="errors-title" {@attach open} {onclose}>
  <div class="modal-box flex max-h-[80vh] max-w-2xl flex-col p-0">
    <div class="px-6 pt-5 pb-3">
      <h2 id="errors-title" class="text-lg font-semibold">File non importati</h2>
      <p class="text-sm opacity-75">Questi file e cartelle non si possono leggere.</p>
    </div>
    <!-- It scrolls: the keyboard must get to it. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="min-h-24 flex-1 overflow-auto border-y border-base-300 px-6" tabindex="0" role="group" aria-labelledby="errors-title">
      {#await errors}
        <p class="py-6 text-center"><span class="loading loading-spinner"></span></p>
      {:then list}
        <ul class="divide-y divide-base-300">
          <!-- No key: names that are not Unicode can be shown alike. -->
          {#each list.slice(0, MOST) as { path, message }}
            <li class="py-2 text-sm">
              <div class="font-medium wrap-anywhere">{path}</div>
              <div class="wrap-anywhere opacity-75">{message}</div>
            </li>
          {:else}
            <li class="py-6 text-center text-sm">Nessun file.</li>
          {/each}
        </ul>
        {#if list.length > MOST}
          <p class="py-3 text-sm">…e altri {formatCount(list.length - MOST)}</p>
        {/if}
      {:catch error}
        <p class="py-6 text-sm">{(error as AppError).message}</p>
      {/await}
    </div>
    <form method="dialog" class="flex justify-end px-6 py-4">
      <button type="button" class="btn btn-sm" onclick={onclose}>Chiudi</button>
    </form>
  </div>
  <form method="dialog" class="modal-backdrop">
    <button aria-hidden="true" tabindex="-1">Chiudi</button>
  </form>
</dialog>
