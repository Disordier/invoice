<script lang="ts">
  // The PEC mailboxes: to add, to change, to remove, and how often to download.
  import { onDestroy, onMount, tick } from 'svelte';

  import { toAppError } from '../lib/answers';
  import type { AppState } from '../lib/state.svelte';
  import type { Mailbox } from '../lib/types';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import Icon from './Icon.svelte';
  import MailboxForm from './MailboxForm.svelte';
  import PecNotices from './PecNotices.svelte';

  let { app }: { app: AppState } = $props();

  const id = $props.id();
  const INTERVALS = [0, 5, 10, 15, 30, 60, 120, 240];
  /** With that of now, which may have been chosen elsewhere. */
  const intervals = $derived([...new Set([...INTERVALS, app.pecInterval])].sort((a, b) => a - b));

  /** What is open over the settings. */
  let asking: { what: 'form'; mailbox?: Mailbox } | { what: 'remove' | 'refetch'; mailbox: Mailbox } | undefined =
    $state.raw();
  /** Why the last thing asked was not done. */
  let problem: string | undefined = $state();
  /** What there is to know of the last thing done. */
  let warning: string | undefined = $state();
  let busy = $state(false);
  let addButton: HTMLButtonElement | undefined;
  /** Whether this is still on view. */
  let open = true;
  /** The button that opened what is open. */
  let asker: HTMLButtonElement | undefined;

  /** The backend would refuse. */
  const locked = $derived(app.fetching ? 'Non si può durante lo scaricamento' : undefined);

  onMount(() => {
    if (!app.mailboxes) void attempt(() => app.loadMailboxes());
    // The keychain may be open now. Otherwise those known are good enough.
    else app.loadMailboxes().catch(() => {});
  });
  onDestroy(() => (open = false));

  /** The action gives what there is to know, if anything. After this is closed the window says it. */
  async function attempt(action: () => Promise<string | void>) {
    busy = true;
    problem = warning = undefined;
    try {
      const known = (await action()) ?? undefined;
      if (open) warning = known;
      else app.warning = known ?? app.warning;
    } catch (error) {
      const { message } = toAppError(error);
      if (open) problem = message;
      else app.problem = message;
    }
    busy = false;
  }

  function ask(event: MouseEvent & { currentTarget: HTMLButtonElement }, what: typeof asking) {
    asker = event.currentTarget;
    asking = what;
  }

  /** The focus goes back to the button that asked or, if it cannot take it, to the one that adds. */
  async function close() {
    asking = undefined;
    await tick();
    if (asker?.isConnected && !asker.disabled) asker.focus();
    else addButton?.focus();
  }

  async function confirm() {
    if (!asking || asking.what === 'form') return;
    const { what, mailbox } = asking;
    asking = undefined;
    await attempt(async () => {
      if (what === 'remove') return (await app.deleteMailbox(mailbox.id)).warning;
      await app.refetchAll(mailbox.id);
    });
    await close();
  }
</script>

<section aria-labelledby="{id}-title">
  <div class="flex items-center justify-between gap-3">
    <h3 id="{id}-title" class="font-semibold">Caselle PEC</h3>
    <button
      bind:this={addButton}
      type="button"
      class="btn btn-sm"
      aria-haspopup="dialog"
      disabled={busy}
      onclick={(event) => ask(event, { what: 'form' })}>Aggiungi casella</button
    >
  </div>
  <p class="mt-1 text-xs opacity-75">
    Le caselle vengono solo lette: nessun messaggio viene spostato, eliminato o segnato come letto.
  </p>
  <div class="flex flex-col *:not-empty:mt-2">
    {#if problem}
      <p role="alert" class="alert alert-error wrap-anywhere">{problem}</p>
    {/if}
    {#if warning}
      <p role="alert" class="alert alert-warning wrap-anywhere">{warning}</p>
    {/if}
    <PecNotices {app} />
  </div>
  {#if app.fetching}
    <p id="{id}-locked" class="mt-2 flex items-center gap-2">
      <span class="loading loading-spinner loading-xs shrink-0" aria-hidden="true"></span>
      Scaricamento in corso: le caselle si possono modificare, riscaricare o rimuovere quando è finito.
    </p>
  {/if}
  {#if app.mailboxes}
    <ul aria-labelledby="{id}-title" class="mt-2 divide-y divide-base-300">
      {#each app.mailboxes as mailbox (mailbox.id)}
        <li class="flex flex-wrap items-center gap-x-2 gap-y-1 py-1.5">
          <span class="max-w-full min-w-32 flex-1 truncate" title={mailbox.name}>{mailbox.name}</span>
          <span class={['badge badge-sm', mailbox.active ? 'badge-soft badge-primary' : 'badge-ghost']}>
            {mailbox.active ? 'Attiva' : 'Non attiva'}
          </span>
          {#if !mailbox.hasPassword}
            <span class="badge badge-sm badge-warning" title="La password non risulta nel portachiavi del sistema"
              >Senza password</span
            >
          {/if}
          <span class="flex">
            {#snippet action(text: string, name: string, what: NonNullable<typeof asking>)}
              <button
                type="button"
                class="btn btn-ghost btn-xs"
                aria-label={name}
                aria-haspopup="dialog"
                aria-describedby={locked && `${id}-locked`}
                title={locked}
                disabled={busy || app.fetching}
                onclick={(event) => ask(event, what)}
              >
                {#if what.what === 'remove'}<Icon name="trash" />{/if}{text}
              </button>
            {/snippet}
            {@render action('Modifica', `Modifica «${mailbox.name}»`, { what: 'form', mailbox })}
            {@render action('Riscarica tutto', `Riscarica tutto da «${mailbox.name}»`, { what: 'refetch', mailbox })}
            {@render action('Rimuovi', `Rimuovi «${mailbox.name}»`, { what: 'remove', mailbox })}
          </span>
        </li>
      {/each}
    </ul>
    {#if app.mailboxes.length === 0}
      <p class="py-1 opacity-75">Nessuna casella.</p>
    {/if}
  {:else if !problem}
    <span class="loading loading-spinner loading-sm mt-2" aria-label="Lettura delle caselle"></span>
  {/if}
  <div class="mt-2 flex items-center gap-2">
    <label for="{id}-interval">Scarica ogni</label>
    <select
      id="{id}-interval"
      class="select select-sm w-20"
      aria-describedby="{id}-unit"
      value={String(app.pecInterval)}
      onchange={(event) => {
        const minutes = Number(event.currentTarget.value);
        void attempt(() => app.setPecInterval(minutes));
      }}
    >
      {#each intervals as minutes (minutes)}
        <option value={String(minutes)}>{minutes === 0 ? 'mai' : minutes}</option>
      {/each}
    </select>
    <span id="{id}-unit">minuti</span>
  </div>
</section>

{#if asking?.what === 'form'}
  <MailboxForm {app} mailbox={asking.mailbox} onclose={close} />
{:else if asking?.what === 'remove'}
  <ConfirmDialog title="Rimuovere la casella?" confirm="Rimuovi" onconfirm={confirm} oncancel={close}>
    <p class="wrap-anywhere">«{asking.mailbox.name}» e la sua password vengono tolte dall'app.</p>
    <p>I file già scaricati restano nella cartella di lavoro, e i messaggi restano nella casella.</p>
  </ConfirmDialog>
{:else if asking}
  <ConfirmDialog
    title="Riscaricare tutto?"
    confirm="Riscarica tutto"
    danger={false}
    onconfirm={confirm}
    oncancel={close}
  >
    <p class="wrap-anywhere">
      Tutti i messaggi di «{asking.mailbox.name}» vengono letti di nuovo, dal primo: può richiedere tempo.
    </p>
    <p>
      Le fatture che sono già nella cartella di lavoro non vengono duplicate; quelle che hai eliminato possono
      tornare.
    </p>
  </ConfirmDialog>
{/if}
