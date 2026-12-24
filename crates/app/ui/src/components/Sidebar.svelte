<script lang="ts">
  import type { AppState } from '../lib/state.svelte';
  import PartyFilter from './PartyFilter.svelte';

  let { app }: { app: AppState } = $props();

  const filtered = $derived(Object.keys(app.filter).length > 0);
</script>

<div class="flex h-full min-h-0 flex-col gap-3 overflow-y-auto py-2">
  <PartyFilter {app} kind="supplier" title="Cedenti" searchLabel="Cerca tra i cedenti" />
  <PartyFilter {app} kind="customer" title="Cessionari" searchLabel="Cerca tra i cessionari" />
  <!-- Its place is kept, so that the lists do not move at the first choice. -->
  <div class="h-8 shrink-0 px-3">
    {#if filtered}
      <button type="button" class="btn btn-sm btn-block" onclick={() => app.clearFilter()}>Azzera filtri</button>
    {/if}
  </div>
</div>
