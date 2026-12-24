<script lang="ts">
  // Downloads the invoices from the PEC mailboxes, and stops the download. It is
  // one button, so that the focus stays on it.
  import { formatCount } from '../lib/format';
  import type { AppState } from '../lib/state.svelte';
  import Icon from './Icon.svelte';

  let { app }: { app: AppState } = $props();

  const active = $derived(app.mailboxes?.some((mailbox) => mailbox.active) ?? false);
  const mailbox = $derived(app.mailboxes?.find(({ id }) => id === app.pecProgress?.mailboxId)?.name);
  const label = $derived(mailbox === undefined ? 'Scaricamento dalla PEC' : `Scaricamento da «${mailbox}»`);
</script>

{#if active || app.fetching}
  <button
    type="button"
    class="btn btn-ghost btn-sm shrink-0 px-2 font-normal"
    title={app.fetching ? 'Ferma lo scaricamento dalla PEC' : 'Scarica le fatture nuove da tutte le caselle PEC attive'}
    onclick={() => (app.fetching ? app.cancelFetch() : app.fetchPec())}
  >
    <Icon name={app.fetching ? 'stop' : 'download'} class="size-5" />
    {app.fetching ? 'Ferma' : 'Scarica dalla PEC'}
  </button>
{/if}
<!-- Always there: what appears in it is announced. The count is not in it. -->
<span aria-live="polite" class="truncate text-sm">
  {#if app.stopping}
    Interruzione…
  {:else if app.fetching && !app.pecProgress}
    <!-- The scan that comes first has its own bar. -->
    Aggiornamento dell'elenco…
  {/if}
</span>
{#if app.pecProgress && !app.stopping}
  {const { done, total } = $derived(app.pecProgress)}
  <div class="flex min-w-0 items-center gap-2 text-sm" title={label}>
    <progress class="progress progress-primary w-24 min-w-8 shrink" aria-label={label} value={done} max={total || 1}
    ></progress>
    <span class="whitespace-nowrap tabular-nums">{formatCount(done)}/{formatCount(total)}</span>
  </div>
{/if}
