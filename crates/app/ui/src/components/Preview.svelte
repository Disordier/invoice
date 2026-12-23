<script lang="ts">
  // PLACEHOLDER for the preview of the invoice: only the name of its file.
  import type { AppState } from '../lib/state.svelte';
  import Icon from './Icon.svelte';

  let { app }: { app: AppState } = $props();
</script>

{#if app.current}
  {const { fileName, path } = $derived(app.current)}
  <div class="flex h-full flex-col">
    <!-- During a scan the name can be missing for a moment. -->
    <h2 class="truncate border-b border-base-300 bg-base-100 px-4 py-2.5 text-sm font-medium" title={path}>
      {fileName || 'Fattura'}
    </h2>
    <p class="m-auto p-6 text-center text-sm opacity-75">L'anteprima non è ancora disponibile.</p>
  </div>
{:else}
  <div class="flex h-full flex-col items-center justify-center gap-3 p-6 text-center text-sm">
    <Icon name="invoice" class="size-12 opacity-40" />
    <p class="opacity-75">Seleziona una fattura dall'elenco</p>
  </div>
{/if}
