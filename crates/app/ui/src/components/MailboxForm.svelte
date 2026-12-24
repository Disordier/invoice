<script lang="ts">
  // A PEC mailbox, to add or to change. The password is here only, as long as
  // the form is open.
  import { onDestroy } from 'svelte';

  import { Latest, toAppError } from '../lib/answers';
  import { formatCount } from '../lib/format';
  import type { AppState } from '../lib/state.svelte';
  import type { Mailbox, MailboxInput } from '../lib/types';
  import Dialog from './Dialog.svelte';
  import Icon from './Icon.svelte';

  /** Without a `mailbox` it adds one. */
  let { app, mailbox, onclose }: { app: AppState; mailbox?: Mailbox; onclose: () => void } = $props();

  const id = $props.id();
  // As it is when the form opens.
  // svelte-ignore state_referenced_locally
  const saved = mailbox;

  let name = $state(saved?.name ?? '');
  let host = $state(saved?.host ?? '');
  let port = $state(String(saved?.port ?? 993));
  let user = $state(saved?.user ?? '');
  let password = $state('');
  let folder = $state(saved?.folder ?? 'INBOX');
  let active = $state(saved?.active ?? true);

  /** What was asked last: until then nothing is said to be missing. */
  let asked: 'test' | 'save' | undefined = $state();
  let saving = $state(false);
  let open = true;
  /** Why it was not saved. */
  let problem: string | undefined = $state();
  /** How the connection went, or that it is being tried. */
  let trial: { state: 'trying' | 'good' | 'bad'; text: string } | undefined = $state.raw();
  const trials = new Latest();
  let form: HTMLFormElement;

  const portNumber = $derived(/^\d{1,5}$/.test(port.trim()) ? Number(port) : 0);
  /** The password that there is belongs to another server or user. */
  const moved = $derived(
    saved !== undefined && (host.trim() !== saved.host || portNumber !== saved.port || user.trim() !== saved.user),
  );
  const wantsPassword = $derived(!saved || moved);
  /** The backend would refuse to change a mailbox now; a new one can be added. */
  const locked = $derived(saved !== undefined && app.fetching);

  const REQUIRED = 'Campo obbligatorio.';
  const errors = $derived({
    // To try the connection there is no need of a name.
    name: asked === 'save' && !name.trim() ? REQUIRED : undefined,
    host: asked && !host.trim() ? REQUIRED : undefined,
    port: asked && (portNumber < 1 || portNumber > 65535) ? 'Un numero da 1 a 65535.' : undefined,
    user: asked && !user.trim() ? REQUIRED : undefined,
    // Another server or user has its own words, below the field.
    password: asked && wantsPassword && !password ? (moved ? '' : REQUIRED) : undefined,
    folder: asked && !folder.trim() ? REQUIRED : undefined,
  });

  onDestroy(() => {
    open = false;
    password = '';
  });

  /** What to send, if nothing is missing; otherwise the focus goes to the first field to look at. */
  function filled(what: 'test' | 'save'): MailboxInput | undefined {
    asked = what;
    const wrong = (Object.keys(errors) as (keyof typeof errors)[]).find((field) => errors[field] !== undefined);
    if (wrong) {
      form.querySelector<HTMLInputElement>(`[name="${wrong}"]`)?.focus();
      return undefined;
    }
    return {
      ...(saved && { id: saved.id }),
      name: name.trim(),
      host: host.trim(),
      port: portNumber,
      user: user.trim(),
      folder: folder.trim(),
      active,
      ...(password && { password }),
    };
  }

  /** In a low window an outcome could be out of view. */
  const reveal = (element: HTMLElement) => element.scrollIntoView?.({ block: 'nearest' });

  /** What was tried is not what is written any more. */
  function forgetTrial() {
    trial = undefined;
    void trials.ask(async () => {});
  }

  async function test() {
    if (trial?.state === 'trying') return;
    trial = undefined;
    const input = filled('test');
    if (!input) return;
    trial = { state: 'trying', text: 'Collegamento in corso…' };
    try {
      const answer = await trials.ask(() => app.testMailbox(input));
      if (!answer) return;
      const { messages } = answer;
      const count = messages === 1 ? '1 messaggio' : `${formatCount(messages)} messaggi`;
      trial = { state: 'good', text: `Collegamento riuscito: ${count}` };
    } catch (error) {
      trial = { state: 'bad', text: toAppError(error).message };
    }
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (saving || locked) return;
    problem = undefined;
    const input = filled('save');
    if (!input) return;
    saving = true;
    try {
      await app.saveMailbox(input);
      password = '';
      if (open) onclose();
    } catch (error) {
      const { message } = toAppError(error);
      if (open) problem = message;
      else app.problem = message;
    }
    saving = false;
  }
</script>

{#snippet message(field: keyof typeof errors)}
  {#if errors[field]}
    <span id="{id}-{field}-error" class="flex items-center gap-1 text-xs">
      <Icon name="alert" class="size-3.5 text-error" />{errors[field]}
    </span>
  {/if}
{/snippet}

<Dialog title={saved ? 'Modifica casella' : 'Aggiungi casella'} {onclose}>
  <form bind:this={form} id="{id}-form" class="flex flex-col gap-3" novalidate autocomplete="off" onsubmit={save}>
    {#if problem}
      <p role="alert" class="alert alert-error wrap-anywhere" {@attach reveal}>{problem}</p>
    {/if}
    {#if locked}
      <p>Scaricamento in corso: la casella si può modificare quando è finito.</p>
    {/if}

    <div class="flex flex-col gap-1">
      <label for="{id}-name">Nome</label>
      <input
        id="{id}-name"
        name="name"
        class={['input input-sm w-full', errors.name && 'input-error']}
        maxlength="60"
        required
        aria-invalid={errors.name !== undefined}
        aria-describedby="{id}-name-note {id}-name-error"
        data-default
        bind:value={name}
      />
      <span id="{id}-name-note" class="text-xs opacity-75"
        >È anche il nome della cartella dei file scaricati, dentro «PEC».</span
      >
      {@render message('name')}
    </div>

    <div class="flex gap-3">
      <div class="flex min-w-0 flex-1 flex-col gap-1">
        <label for="{id}-host">Server</label>
        <input
          id="{id}-host"
          name="host"
          class={['input input-sm w-full', errors.host && 'input-error']}
          spellcheck="false"
          autocapitalize="off"
          required
          disabled={locked}
          aria-invalid={errors.host !== undefined}
          aria-describedby="{id}-host-error"
          bind:value={host}
          oninput={forgetTrial}
        />
        {@render message('host')}
      </div>
      <div class="flex w-28 flex-col gap-1">
        <label for="{id}-port">Porta</label>
        <input
          id="{id}-port"
          name="port"
          class={['input input-sm w-full', errors.port && 'input-error']}
          inputmode="numeric"
          required
          disabled={locked}
          aria-invalid={errors.port !== undefined}
          aria-describedby="{id}-port-error"
          bind:value={port}
          oninput={forgetTrial}
        />
        {@render message('port')}
      </div>
    </div>

    <div class="flex flex-col gap-1">
      <label for="{id}-user">Utente</label>
      <input
        id="{id}-user"
        name="user"
        class={['input input-sm w-full', errors.user && 'input-error']}
        spellcheck="false"
        autocapitalize="off"
        required
        disabled={locked}
        aria-invalid={errors.user !== undefined}
        aria-describedby="{id}-user-error"
        bind:value={user}
        oninput={forgetTrial}
      />
      {@render message('user')}
    </div>

    <div class="flex flex-col gap-1">
      <label for="{id}-password">Password</label>
      <input
        id="{id}-password"
        name="password"
        type="password"
        autocomplete="off"
        class={['input input-sm w-full', errors.password !== undefined && 'input-error']}
        required={wantsPassword}
        aria-invalid={errors.password !== undefined}
        aria-describedby="{id}-password-note {id}-password-error"
        bind:value={password}
        oninput={forgetTrial}
      />
      <span id="{id}-password-note" class={['flex items-center gap-1 text-xs', !moved && 'opacity-75']}>
        {#if moved}
          <Icon name="alert" class={['size-3.5', errors.password === '' ? 'text-error' : 'text-warning'].join(' ')} />
          Server, porta o utente sono cambiati: inserisci di nuovo la password.
        {:else if saved && !saved.hasPassword}
          Nessuna password salvata: inseriscila per poter scaricare.
        {:else if saved}
          lascia vuoto per non cambiarla
        {:else}
          Viene conservata solo nel portachiavi del sistema.
        {/if}
      </span>
      {@render message('password')}
    </div>

    <div class="flex flex-col gap-1">
      <label for="{id}-folder">Cartella</label>
      <input
        id="{id}-folder"
        name="folder"
        class={['input input-sm w-full', errors.folder && 'input-error']}
        spellcheck="false"
        autocapitalize="off"
        required
        disabled={locked}
        aria-invalid={errors.folder !== undefined}
        aria-describedby="{id}-folder-error"
        bind:value={folder}
        oninput={forgetTrial}
      />
      {@render message('folder')}
    </div>

    <label class="flex items-center gap-2 self-start">
      <input type="checkbox" class="checkbox checkbox-sm checkbox-primary" bind:checked={active} />Attiva
    </label>

    <!-- Always there: what appears in it is announced. -->
    <div aria-live="polite">
      {#if trial?.state === 'trying'}
        <p class="flex items-center gap-2" {@attach reveal}>
          <span class="loading loading-spinner loading-xs" aria-hidden="true"></span><span>{trial.text}</span>
        </p>
      {:else if trial?.state === 'good'}
        <p class="alert alert-success" {@attach reveal}>{trial.text}</p>
      {/if}
    </div>
    {#if trial?.state === 'bad'}
      <p role="alert" class="alert alert-error wrap-anywhere" {@attach reveal}>{trial.text}</p>
    {/if}
  </form>

  {#snippet footer()}
    <button type="button" class="btn btn-sm mr-auto" onclick={test}>Prova connessione</button>
    <button type="button" class="btn btn-sm" onclick={onclose}>Annulla</button>
    <button
      type="submit"
      form="{id}-form"
      class="btn btn-sm btn-primary"
      disabled={locked}
      title={locked ? 'Non si può durante lo scaricamento' : undefined}
    >
      {#if saving}<span class="loading loading-spinner loading-xs" aria-hidden="true"></span>{/if}Salva
    </button>
  {/snippet}
</Dialog>
