<script lang="ts">
  // What can be done with the selected invoices.
  import { tick } from 'svelte';

  import { formatCount } from '../lib/format';
  import type { AppState } from '../lib/state.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import Icon from './Icon.svelte';

  let { app }: { app: AppState } = $props();

  const removal = $derived(app.removal);
  let button: HTMLButtonElement | undefined = $state();

  /** The dialog leaves the focus nowhere: the button that asked was disabled. */
  async function cancel() {
    app.cancelDelete();
    await tick();
    button?.focus();
  }
  const files = (count: number) => `${formatCount(count)} file`;
  const invoices = (count: number) => (count === 1 ? '1 fattura' : `${formatCount(count)} fatture`);
</script>

{#if removal?.step === 'moving'}
  <span role="status" aria-label="Eliminazione" class="truncate text-xs">Spostamento nel cestino…</span>
{/if}
<button
  bind:this={button}
  type="button"
  class="btn btn-ghost btn-xs"
  title="Sposta nel cestino i file delle fatture selezionate"
  disabled={app.selection.length === 0 || removal !== undefined}
  onclick={() => app.askDelete()}
>
  {#if removal}
    <span class="loading loading-spinner loading-xs" aria-hidden="true"></span>
  {:else}
    <Icon name="trash" />
  {/if}
  Elimina
</button>

{#if removal?.step === 'asking'}
  <ConfirmDialog
    title="Spostare nel cestino {files(removal.files)} di {invoices(removal.invoices)}?"
    confirm="Sposta nel cestino"
    onconfirm={() => app.confirmDelete()}
    oncancel={cancel}
  >
    {#if removal.files > removal.hashes.length}
      <p>Di alcune fatture esistono più copie nella cartella: saranno spostate tutte.</p>
    {/if}
    {#if removal.invoices > removal.chosen}
      <p>Alcuni file contengono più fatture: saranno eliminate anche quelle non selezionate.</p>
    {/if}
  </ConfirmDialog>
{/if}
