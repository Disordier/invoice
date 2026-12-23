<script lang="ts">
  // The choice of a supplier or of a customer.
  import { tick, untrack } from 'svelte';

  import { formatCount } from '../lib/format';
  import type { AppState } from '../lib/state.svelte';
  import type { FacetKind } from '../lib/types';
  import SearchField from './SearchField.svelte';
  import VirtualList from './VirtualList.svelte';

  type Props = { app: AppState; kind: FacetKind; title: string; searchLabel: string };
  let { app, kind, title, searchLabel }: Props = $props();

  const party = $derived(app.parties[kind]);
  const chosenId = $derived(app.filter[`${kind}Id`]);
  /** The choice is always there, also if the other filters or the search leave it out. */
  const facets = $derived.by(() => {
    const { facets, chosen } = party;
    if (chosenId === undefined || chosen?.id !== chosenId) return facets;
    return facets.some(({ id }) => id === chosenId) ? facets : [{ ...chosen, count: 0 }, ...facets];
  });
  /** Row 0 is "Tutti". */
  const chosenRow = $derived(
    chosenId === undefined ? 0 : facets.findIndex(({ id }) => id === chosenId) + 1,
  );
  let first = $state(0);
  let last = $state(0);
  /** The tab key stops at one row: the choice, or the first if the choice is not drawn. */
  const stop = $derived(chosenRow >= first && chosenRow <= last ? chosenRow : first);

  let list: VirtualList | undefined = $state();
  let box: HTMLElement | undefined = $state();
  let revealed = untrack(() => app.listing);
  // Another filter can move the choice away from the view. Not so a refresh,
  // during which the user may be looking elsewhere in the list.
  $effect(() => {
    void party.facets;
    const row = chosenRow;
    untrack(() => {
      if (app.listing === revealed) return;
      revealed = app.listing;
      const { activeElement } = document;
      const focused = activeElement instanceof HTMLButtonElement && box?.contains(activeElement);
      list?.reveal(row);
      if (focused) void tick().then(() => box?.querySelector<HTMLElement>('[aria-pressed=true]')?.focus());
    });
  });

  function onkeydown(event: KeyboardEvent) {
    const button = event.target as HTMLElement;
    const next = {
      ArrowDown: button.nextElementSibling,
      ArrowUp: button.previousElementSibling,
    }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    // The rows out of view are drawn as this one scrolls into it.
    (next as HTMLElement | null)?.focus();
  }
</script>

<div bind:this={box} class="flex min-h-36 flex-1 flex-col">
  <h2 class="mb-1 px-3 text-xs font-semibold">{title}</h2>
  <div class="px-3 pb-1">
    <SearchField
      label={searchLabel}
      value={party.search}
      oninput={(text) => app.searchParty(kind, text)}
    />
  </div>
  <VirtualList
    bind:this={list}
    count={facets.length + 1}
    rowHeight={28}
    role="group"
    aria-label={title}
    class="min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-1.5"
    onrange={(from, to) => ([first, last] = [from, to])}
    {onkeydown}
  >
    {#snippet row(index, style)}
      {const facet = $derived(facets[index - 1])}
      {#if index === 0 || facet}
        <button
          type="button"
          {style}
          class={[
            'absolute inset-x-0 top-0 flex cursor-pointer items-center gap-2 rounded-field px-2 text-left text-sm',
            'focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-primary',
            index !== chosenRow && 'hover:bg-base-300',
            index === chosenRow && !facet && 'bg-base-content/10 font-medium',
            index === chosenRow && facet && 'bg-primary text-primary-content focus-visible:outline-current',
          ]}
          aria-pressed={index === chosenRow}
          tabindex={index === stop ? 0 : -1}
          title={facet && `${facet.label}\n${facet.id}`}
          onclick={() => app.chooseParty(kind, facet)}
        >
          <span class="min-w-0 flex-1 truncate">{facet ? facet.label : 'Tutti'}</span>
          {#if facet}
            <span class="text-xs tabular-nums opacity-80">{formatCount(facet.count)}</span>
          {/if}
        </button>
      {/if}
    {/snippet}
  </VirtualList>
</div>
