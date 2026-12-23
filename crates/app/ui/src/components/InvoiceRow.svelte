<script module lang="ts">
  export const ROW_HEIGHT = 72;
</script>

<script lang="ts">
  import { formatDate } from '../lib/format';
  import type { Party, Row } from '../lib/types';
  import Icon from './Icon.svelte';
  import Indicators from './Indicators.svelte';

  type Props = {
    id: string;
    index: number;
    style: string;
    /** Undefined while its page is on its way. */
    row: Row | undefined;
    selected: boolean;
    current: boolean;
    ontoggleflag: (row: Row) => void;
  };
  let { id, index, style, row, selected, current, ontoggleflag }: Props = $props();

  const flagLabel = $derived(row?.flagged ? 'Togli il contrassegno' : 'Contrassegna');

  /** All that is known of a party, a thing on each line. */
  function describe(role: string, { name, vatId, taxCode }: Party): string {
    const lines = [`${role}: ${name}`, vatId && `P.IVA ${vatId}`, taxCode && `C.F. ${taxCode}`];
    return lines.filter(Boolean).join('\n');
  }
</script>

<!-- The clicks are handled by the grid. -->
<div
  {id}
  {style}
  role="row"
  data-index={index}
  aria-rowindex={index + 1}
  aria-selected={selected}
  class={[
    'absolute inset-x-0 top-0 flex cursor-default items-center gap-3 border-b border-base-300 pr-2 pl-3 select-none',
    selected ? 'bg-primary/15' : 'hover:bg-base-200',
    current && 'shadow-[inset_3px_0_0_var(--color-primary)]',
    current && 'group-focus-visible/list:outline-2 group-focus-visible/list:-outline-offset-2 group-focus-visible/list:outline-primary',
  ]}
>
  {#if row}
    <div role="gridcell" class="flex">
      <input
        type="checkbox"
        class="checkbox checkbox-primary checkbox-xs rounded-sm border-base-content/50"
        tabindex="-1"
        aria-label="Seleziona"
        checked={selected}
      />
    </div>
    <div role="gridcell" class="min-w-0 flex-1 text-sm leading-5">
      <div class="flex items-center gap-2">
        <span class="shrink-0 tabular-nums">{formatDate(row.date)}</span>
        <span class="max-w-32 shrink-0 truncate font-semibold" title="Numero {row.number}">{row.number}</span>
        <span
          class="min-w-0 flex-1 truncate text-xs opacity-75"
          title="{row.docType}{row.docTypeTitle ? ` – ${row.docTypeTitle}` : ''}"
        >
          {row.docTypeTitle ?? row.docType}
        </span>
        <Indicators {row} />
      </div>
      <div class="flex items-center gap-1.5">
        <span class="max-w-3/5 min-w-0 truncate font-medium" title={describe('Cedente', row.supplier)}
          >{row.supplier.name}</span
        >
        <span aria-hidden="true" class="opacity-60">→</span>
        <span class="min-w-0 flex-1 truncate" title={describe('Cessionario', row.customer)}
          >{row.customer.name}</span
        >
      </div>
      <div class="h-4 truncate text-xs leading-4 opacity-75" title={row.causale}>{row.causale}</div>
    </div>
    <div role="gridcell" class="flex">
      <button
        type="button"
        class={['btn btn-ghost btn-xs btn-square', row.flagged ? 'text-flag' : 'opacity-60']}
        aria-label={flagLabel}
        title={flagLabel}
        tabindex={current ? 0 : -1}
        onclick={(event) => {
          event.stopPropagation();
          ontoggleflag(row);
        }}
      >
        <Icon name="star" filled={row.flagged} class="size-5" />
      </button>
    </div>
  {:else}
    <div role="gridcell" class="flex flex-1 flex-col gap-2 pl-7" aria-label="Caricamento">
      <div class="h-3 w-2/5 rounded bg-base-300"></div>
      <div class="h-3 w-4/5 rounded bg-base-300"></div>
    </div>
  {/if}
</div>
