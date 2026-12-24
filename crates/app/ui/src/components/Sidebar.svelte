<script lang="ts">
  import { MAX_SHARE, MIN_PARTY, MIN_SHARE } from '../lib/columns';
  import type { AppState } from '../lib/state.svelte';
  import PartyFilter from './PartyFilter.svelte';
  import Splitter from './Splitter.svelte';

  let { app }: { app: AppState } = $props();

  const filtered = $derived(Object.keys(app.filter).length > 0);

  let suppliers: HTMLElement | undefined = $state();
  let customers: HTMLElement | undefined = $state();
  let above = $state(0);
  let below = $state(0);
  /** The heights as they are now: the window may have changed them. */
  function measure() {
    above = suppliers?.clientHeight ?? 0;
    below = customers?.clientHeight ?? 0;
  }
  $effect(measure);
  /** Height of the two lists together. */
  const room = $derived(Math.max(1, above + below));
  /** Neither list gets too short. */
  const least = $derived(Math.min(MIN_PARTY, Math.floor(room / 2)));

  function move(pixels: number) {
    const all = room;
    app.share = Math.max(MIN_SHARE, Math.min(MAX_SHARE, Math.round((pixels / all) * 100)));
    above = pixels;
    below = all - pixels;
  }
</script>

<div class="flex h-full min-h-0 flex-col overflow-y-auto pt-2">
  <div class="flex min-h-80 flex-1 flex-col">
    <div class="flex min-h-36 flex-col" style="flex: {app.share} 1 0%" bind:this={suppliers}>
      <PartyFilter {app} kind="supplier" title="Cedenti" searchLabel="Cerca tra i cedenti" />
    </div>
    <div class="shrink-0 py-2" onpointerdowncapture={measure} onkeydowncapture={measure} onfocusin={measure}>
      <Splitter
        rows
        label="Altezza dei cedenti"
        value={above}
        min={least}
        max={Math.max(least, room - least)}
        onmove={move}
        onend={() => app.saveShare()}
      />
    </div>
    <div class="flex min-h-36 flex-col" style="flex: {100 - app.share} 1 0%" bind:this={customers}>
      <PartyFilter {app} kind="customer" title="Cessionari" searchLabel="Cerca tra i cessionari" />
    </div>
  </div>
  <!-- Its place is kept, so that the lists do not move at the first choice. -->
  <div class="my-2 h-8 shrink-0 px-3">
    {#if filtered}
      <button type="button" class="btn btn-sm btn-block" onclick={() => app.clearFilter()}>Azzera filtri</button>
    {/if}
  </div>
</div>
