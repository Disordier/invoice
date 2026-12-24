<script lang="ts">
  // The choice of the period: the years, and the months of the year chosen
  // with their invoices.
  import { formatCount, MONTHS } from '../lib/format';
  import type { AppState } from '../lib/state.svelte';

  let { app }: { app: AppState } = $props();

  /** The choice is always there, also if the other filters leave it out. */
  const years = $derived.by(() => {
    const { year } = app.filter;
    if (year === undefined || app.years.includes(year)) return app.years;
    return [...app.years, year].sort((a, b) => b - a);
  });
  const counts = $derived(new Map(app.months.map(({ month, count }) => [month, count])));
  const most = $derived(Math.max(1, ...counts.values()));
  const focus = 'focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-primary';
</script>

{#snippet year(label: string, value: number | undefined)}
  {const chosen = $derived(app.filter.year === value)}
  <button
    type="button"
    class={[
      'h-6 shrink-0 cursor-pointer rounded-field px-2.5 text-xs tabular-nums',
      focus,
      chosen ? 'bg-base-100 font-semibold shadow-sm' : 'hover:bg-base-100/60',
    ]}
    aria-pressed={chosen}
    onclick={() => app.setFilter({ year: value })}>{label}</button
  >
{/snippet}

<div class="@container flex flex-col gap-1.5 border-b border-base-300 bg-base-200 px-2 pt-2 pb-1.5">
  <div role="group" aria-label="Anni" class="flex gap-0.5 self-start overflow-x-auto rounded-field bg-base-300 p-0.5 max-w-full">
    {@render year('Tutti', undefined)}
    {#each years as value (value)}
      {@render year(String(value), value)}
    {/each}
  </div>
  <div
    role="group"
    aria-label="Mesi"
    title={app.filter.year === undefined ? 'Scegli prima un anno' : undefined}
    class="grid grid-cols-12 gap-0.5"
  >
    {#each MONTHS as name, i (name)}
      {const month = $derived(i + 1)}
      {const count = $derived(counts.get(month) ?? 0)}
      {const chosen = $derived(app.filter.month === month)}
      <button
        type="button"
        class={[
          'flex h-12 min-w-0 cursor-pointer flex-col items-center justify-end gap-0.5 rounded-field pb-1 text-[11px] leading-none',
          'disabled:cursor-default disabled:opacity-40',
          chosen
            ? 'bg-primary font-semibold text-primary-content focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-primary'
            : ['enabled:hover:bg-base-300', focus],
        ]}
        aria-label={name}
        aria-pressed={chosen}
        title={app.filter.year === undefined
          ? undefined
          : chosen
            ? `${name}: ${formatCount(count)} fatture\nFai clic di nuovo per tutto l'anno`
            : `${name}: ${formatCount(count)} fatture`}
        disabled={!chosen && count === 0}
        onclick={() => app.setFilter({ month: chosen ? undefined : month })}
      >
        <span
          aria-hidden="true"
          class={['w-3/5 max-w-4 rounded-xs', chosen ? 'bg-primary-content' : 'bg-primary/45']}
          style="height: {count === 0 ? 0 : Math.max(2, Math.round((count / most) * 16))}px"
        ></span>
        <span aria-hidden="true">{name.slice(0, 3)}</span>
        <span class="tabular-nums opacity-80 @max-[26rem]:sr-only">{count === 0 ? '–' : formatCount(count)}</span>
      </button>
    {/each}
  </div>
</div>
