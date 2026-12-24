<script lang="ts">
  // What can be done with the selected invoices.
  import { tick } from 'svelte';

  import { formatCount } from '../lib/format';
  import type { AppState } from '../lib/state.svelte';
  import type { FileCount } from '../lib/types';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import Icon from './Icon.svelte';

  let { app }: { app: AppState } = $props();

  const removal = $derived(app.removal);
  let button: HTMLButtonElement | undefined = $state();

  const printing = $derived(app.printing);
  let printButton: HTMLButtonElement | undefined = $state();

  async function cancelPrint() {
    app.cancelPrint();
    await tick();
    printButton?.focus();
  }

  /** The dialog leaves the focus nowhere: the button that asked was disabled. */
  async function cancel() {
    app.cancelDelete();
    await tick();
    button?.focus();
  }
  const files = (count: number) => `${formatCount(count)} file`;
  const invoices = (count: number) => (count === 1 ? '1 fattura' : `${formatCount(count)} fatture`);

  /** How many of the files are messages, and what else goes with them. */
  function messages({ files: all, emails, alsoGone }: FileCount): string {
    const one = emails === 1;
    const count = `${files(all)}, di cui ${one ? '1 messaggio' : `${formatCount(emails)} messaggi`} email.`;
    if (alsoGone === 0) return count;
    const others =
      alsoGone === 1 ? 'va nel cestino anche 1 altra fattura' : `vanno nel cestino anche altre ${formatCount(alsoGone)} fatture`;
    return `${count} ${one ? 'Con il messaggio' : 'Con i messaggi'} ${others} che ${one ? 'contiene' : 'contengono'}.`;
  }

  /** How many of the selected invoices are in these files. */
  const chosenIn = (hashes: string[]) => {
    const wanted = new Set(hashes);
    return removal?.step === 'asking' ? removal.chosen.filter(({ hash }) => wanted.has(hash)).length : 0;
  };

  async function ask() {
    await app.askDelete();
    // Without a question the focus would be left nowhere.
    await tick();
    if (!app.removal) button?.focus();
  }
</script>

{#if removal?.step === 'moving'}
  <span role="status" aria-label="Eliminazione" class="truncate text-xs">Spostamento nel cestino…</span>
{/if}
<button
  bind:this={printButton}
  type="button"
  class="btn btn-ghost btn-xs"
  title="Stampa le fatture selezionate, nella vista scelta"
  disabled={app.selection.length === 0 || printing !== undefined}
  onclick={() => app.askPrint(app.selection)}
>
  {#if printing?.step === 'preparing'}
    <span class="loading loading-spinner loading-xs" aria-hidden="true"></span>
  {:else}
    <Icon name="print" />
  {/if}
  <span class="@max-[30rem]:sr-only">Stampa</span>
</button>
<button
  bind:this={button}
  type="button"
  class="btn btn-ghost btn-xs"
  title="Sposta nel cestino i file delle fatture selezionate"
  disabled={app.selection.length === 0 || removal !== undefined}
  onclick={ask}
>
  {#if removal}
    <span class="loading loading-spinner loading-xs" aria-hidden="true"></span>
  {:else}
    <Icon name="trash" />
  {/if}
  <span class="@max-[30rem]:sr-only">Elimina</span>
</button>

{#if removal?.step === 'asking'}
  {const stuck = $derived(chosenIn(removal.stuck))}
  {const gone = $derived(chosenIn(removal.gone))}
  <ConfirmDialog
    title="Spostare nel cestino {files(removal.files)} di {invoices(removal.invoices)}?"
    confirm="Sposta nel cestino"
    onconfirm={() => app.confirmDelete()}
    oncancel={cancel}
  >
    {#if removal.outdated}
      <p class="font-medium">{removal.outdated}</p>
    {/if}
    {#if removal.emails > 0}
      <p>{messages(removal)}</p>
    {/if}
    {#if removal.copied > 0}
      <p>Di alcune fatture esistono più copie nella cartella: saranno spostate tutte.</p>
    {/if}
    {#if removal.invoices - removal.alsoGone > removal.chosen.length - stuck - gone}
      <p>Alcuni file contengono più fatture: saranno eliminate anche quelle non selezionate.</p>
    {/if}
    {#if stuck > 0}
      <p>
        {stuck === 1
          ? '1 fattura selezionata non si può spostare (file illeggibile o cambiato) e resterà in elenco.'
          : `${formatCount(stuck)} fatture selezionate non si possono spostare (file illeggibile o cambiato) e resteranno in elenco.`}
      </p>
    {/if}
    {#if gone > 0}
      <p>
        {gone === 1
          ? '1 fattura non ha più il file: sarà tolta dall’elenco.'
          : `${formatCount(gone)} fatture non hanno più il file: saranno tolte dall’elenco.`}
      </p>
    {/if}
  </ConfirmDialog>
{/if}

{#if printing?.step === 'asking'}
  <ConfirmDialog
    title="Stampare {invoices(printing.ids.length)}?"
    confirm="Stampa"
    danger={false}
    onconfirm={() => app.confirmPrint()}
    oncancel={cancelPrint}
  >
    <p>Ognuna comincia da una pagina nuova.</p>
  </ConfirmDialog>
{/if}
