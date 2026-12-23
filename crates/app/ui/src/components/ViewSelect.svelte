<script lang="ts">
  // With which stylesheet the invoices are shown.
  import { viewKey, type PreviewState } from '../lib/preview.svelte';
  import type { ViewRef } from '../lib/types';

  let { preview }: { preview: PreviewState } = $props();

  type Option = { view: ViewRef; label: string };
  const options = $derived.by(() => {
    const all: Option[] = [
      { view: { kind: 'semplificata' }, label: 'Semplificata' },
      { view: { kind: 'completa' }, label: 'Completa' },
      ...preview.stylesheets.map(({ id, name }): Option => ({ view: { kind: 'custom', id }, label: name })),
    ];
    // The list of the stylesheets could not be read.
    if (!all.some(({ view }) => viewKey(view) === viewKey(preview.view))) {
      all.push({ view: preview.view, label: 'Foglio importato' });
    }
    return all;
  });

  function onchange(event: Event & { currentTarget: HTMLSelectElement }) {
    const option = options[event.currentTarget.selectedIndex];
    if (option) preview.setView(option.view);
  }
</script>

<select
  class="select select-sm w-40 min-w-0 shrink"
  aria-label="Vista"
  title="Come mostrare la fattura"
  value={viewKey(preview.view)}
  {onchange}
>
  {#each options as { view, label } (viewKey(view))}
    <option value={viewKey(view)}>{label}</option>
  {/each}
</select>
