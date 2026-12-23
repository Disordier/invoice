<script lang="ts">
  import { MONTHS } from '../lib/format';
  import type { AppState } from '../lib/state.svelte';
  import PartyFilter from './PartyFilter.svelte';

  let { app }: { app: AppState } = $props();

  const filtered = $derived(Object.keys(app.filter).length > 0);
</script>

{#snippet choice(label: string, short: string, chosen: boolean, choose: () => void, disabled = false)}
  <button
    type="button"
    class={[
      'btn btn-xs h-6 min-w-0 px-1 font-normal tabular-nums',
      !chosen ? 'btn-ghost' : label === 'Tutti' ? 'btn-ghost bg-base-content/10 font-medium' : 'btn-primary',
    ]}
    aria-label={label}
    aria-pressed={chosen}
    title={short === label ? undefined : label}
    {disabled}
    onclick={choose}>{short}</button
  >
{/snippet}

<div class="flex h-full min-h-0 flex-col gap-3 overflow-y-auto py-2">
  <div class="flex shrink-0 gap-3 px-3">
    <div class="flex w-16 shrink-0 flex-col">
      <h2 class="mb-1 text-xs font-semibold">Anni</h2>
      <div role="group" aria-label="Anni" class="-ml-1 flex max-h-36 flex-col gap-0.5 overflow-y-auto pr-1 pl-1">
        {@render choice('Tutti', 'Tutti', app.filter.year === undefined, () => app.setFilter({ year: undefined }))}
        {#each app.years as year (year)}
          {@render choice(String(year), String(year), app.filter.year === year, () => app.setFilter({ year }))}
        {/each}
      </div>
    </div>
    <div class="min-w-0 flex-1">
      <h2 class="mb-1 text-xs font-semibold">Mesi</h2>
      <div
        role="group"
        aria-label="Mesi"
        title={app.filter.year === undefined ? 'Scegli prima un anno' : undefined}
        class="grid grid-cols-3 gap-0.5"
      >
        <div class="col-span-3 grid">
          {@render choice(
            'Tutti',
            'Tutti',
            app.filter.month === undefined,
            () => app.setFilter({ month: undefined }),
            app.filter.year === undefined,
          )}
        </div>
        {#each MONTHS as name, i (name)}
          {@render choice(
            name,
            name.slice(0, 3),
            app.filter.month === i + 1,
            () => app.setFilter({ month: i + 1 }),
            app.filter.month !== i + 1 && !app.months.includes(i + 1),
          )}
        {/each}
      </div>
    </div>
  </div>
  <PartyFilter {app} kind="supplier" title="Cedenti" searchLabel="Cerca tra i cedenti" />
  <PartyFilter {app} kind="customer" title="Cessionari" searchLabel="Cerca tra i cessionari" />
  <!-- Its place is kept, so that the lists do not move at the first choice. -->
  <div class="h-8 shrink-0 px-3">
    {#if filtered}
      <button type="button" class="btn btn-sm btn-block" onclick={() => app.clearFilter()}>Azzera filtri</button>
    {/if}
  </div>
</div>
