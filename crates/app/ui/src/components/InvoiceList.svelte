<script lang="ts">
  import { formatCount } from '../lib/format';
  import { keyOf, type AppState, type SelectMode } from '../lib/state.svelte';
  import Icon from './Icon.svelte';
  import InvoiceRow, { ROW_HEIGHT } from './InvoiceRow.svelte';
  import ListActions from './ListActions.svelte';
  import PeriodStrip from './PeriodStrip.svelte';
  import SearchField from './SearchField.svelte';
  import VirtualList from './VirtualList.svelte';

  let { app }: { app: AppState } = $props();

  let list: VirtualList | undefined = $state();
  const currentKey = $derived(app.current && keyOf(app.current.id));
  const count = $derived(app.total === 1 ? '1 fattura' : `${formatCount(app.total)} fatture`);
  const selected = $derived(app.selection.length);
  const filtered = $derived(Object.keys(app.filter).length > 0);

  /** Only a row that is drawn can be the active one. */
  let range = $state.raw([0, -1]);
  const active = $derived.by(() => {
    const [first, last] = range as [number, number];
    for (let index = first; index <= last; index++) {
      const row = app.rowAt(index);
      if (row && keyOf(row.id) === currentKey) return `row-${currentKey}`;
    }
    return undefined;
  });

  const flagged = $derived(app.filter.flagged === undefined ? '' : app.filter.flagged ? 'si' : 'no');
  function chooseFlagged(value: string) {
    app.setFilter({ flagged: value === '' ? undefined : value === 'si' });
  }

  function onclick(event: MouseEvent) {
    const target = event.target as Element;
    const row = target.closest<HTMLElement>('[data-index]');
    if (!row) return;
    const toggle = event.ctrlKey || event.metaKey || target.closest('[role=checkbox]') !== null;
    const mode: SelectMode = event.shiftKey ? 'range' : toggle ? 'toggle' : 'only';
    void app.select(Number(row.dataset.index), mode);
    // The arrows are for the list, whatever was clicked.
    list?.focus();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.ctrlKey || event.metaKey || event.altKey || app.total === 0) return;
    const { cursor } = app;
    if (event.key === ' ') {
      // On the star it is a click.
      if (event.target !== event.currentTarget) return;
      event.preventDefault();
      if (cursor !== undefined) void app.select(cursor, 'toggle');
      return;
    }
    const page = list?.pageLength() ?? 1;
    const from = cursor ?? -1;
    const to = {
      ArrowDown: from + 1,
      ArrowUp: from - 1,
      PageDown: from + page,
      PageUp: from - page,
      Home: 0,
      End: app.total - 1,
    }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    const index = Math.max(0, Math.min(app.total - 1, to));
    list?.focus();
    list?.reveal(index);
    if (index !== cursor) void app.select(index, event.shiftKey ? 'range' : 'only');
  }
</script>

<div class="flex h-full flex-col">
  <PeriodStrip {app} />
  <div class="flex items-center gap-2 border-b border-base-300 px-2 py-2">
    <select
      class="select select-sm w-auto shrink-0"
      aria-label="Contrassegno"
      value={flagged}
      onchange={(event) => chooseFlagged(event.currentTarget.value)}
    >
      <option value="">Tutte</option>
      <option value="si">Contrassegnate</option>
      <option value="no">Non contrassegnate</option>
    </select>
    <SearchField
      label="Cerca nelle fatture"
      class="min-w-0 flex-1"
      value={app.text}
      oninput={(text) => app.setText(text)}
    />
  </div>

  <div class="relative min-h-0 flex-1">
    <VirtualList
      bind:this={list}
      count={app.total}
      rowHeight={ROW_HEIGHT}
      listing={app.listing}
      role="grid"
      tabindex={0}
      aria-label="Fatture"
      aria-multiselectable="true"
      aria-rowcount={app.total}
      aria-busy={app.loading}
      aria-activedescendant={active}
      class={[
        'group/list h-full overflow-x-hidden overflow-y-auto',
        // The focus is shown by the current row if it is drawn. `outline-none`
        // cannot stay with the others: it would win.
        active
          ? 'outline-none'
          : 'focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-primary',
      ]}
      onrange={(first, last) => {
        range = [first, last];
        app.show(first, last);
      }}
      {onclick}
      {onkeydown}
    >
      {#snippet row(index, style)}
        {const row = $derived(app.rowAt(index))}
        {const key = $derived(row && keyOf(row.id))}
        <InvoiceRow
          id="row-{key ?? index}"
          {index}
          {style}
          {row}
          selected={row !== undefined && app.isSelected(row.id)}
          current={key !== undefined && key === currentKey}
          ontoggleflag={(row) => app.toggleFlag(row)}
        />
      {/snippet}
    </VirtualList>
    {#if app.total === 0 && !app.loading && !app.problem}
      <div class="absolute inset-0 flex flex-col items-center justify-center gap-3 p-6 text-center text-sm">
        {#if filtered}
          <p>Nessuna fattura corrisponde ai filtri.</p>
          <button type="button" class="btn btn-sm" onclick={() => app.clearFilter()}>Mostra tutte</button>
        {:else if app.library?.scanning}
          <p>Lettura della cartella in corso…</p>
        {:else}
          <p>In questa cartella non ci sono fatture.</p>
        {/if}
      </div>
    {/if}
  </div>

  <!-- Bar of the list: the actions on the selection are at its end. -->
  <!-- In a narrow column the buttons show their icons only. -->
  <div class="@container flex h-11 items-center gap-2 border-t border-base-300 bg-base-200 px-3 text-sm">
    <span role="status" aria-label="Fatture in elenco" class="shrink-0 tabular-nums">{count}</span>
    {#if selected > 0}
      <span class="truncate font-medium tabular-nums"
        >{selected === 1 ? '1 selezionata' : `${formatCount(selected)} selezionate`}</span
      >
      <button type="button" class="btn btn-ghost btn-xs" title="Deseleziona" onclick={() => app.deselect()}>
        <Icon name="close" class="size-4 @min-[30rem]:hidden" />
        <span class="@max-[30rem]:sr-only">Deseleziona</span>
      </button>
    {/if}
    <div class="ml-auto flex min-w-0 items-center gap-1">
      <ListActions {app} />
    </div>
  </div>
</div>
