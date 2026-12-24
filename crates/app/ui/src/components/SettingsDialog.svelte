<script lang="ts">
  import { tick } from 'svelte';

  import type { AppState } from '../lib/state.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import Dialog from './Dialog.svelte';
  import MailboxesPanel from './MailboxesPanel.svelte';
  import StylesheetsPanel from './StylesheetsPanel.svelte';

  let { app, onclose }: { app: AppState; onclose: () => void } = $props();

  const id = $props.id();
  let resetting = $state(false);
  /** Something was asked from here: only then a message is about this dialog. */
  let asked = $state(false);
  /** A message of before stays with the window, behind this dialog. */
  function ask(action: () => Promise<void>) {
    app.problem = undefined;
    app.warning = undefined;
    asked = true;
    return action();
  }
  let resetButton: HTMLButtonElement | undefined = $state();
  /** While the reset waits for the scan to stop. */
  let busy = $state(false);

  async function cancel() {
    resetting = false;
    await tick();
    resetButton?.focus();
  }

  async function reset() {
    resetting = false;
    busy = true;
    await ask(() => app.resetSettings());
    busy = false;
    // If it failed, and also if this dialog is still here.
    await tick();
    resetButton?.focus();
  }
</script>

<Dialog title="Impostazioni" {onclose}>
  <fieldset class="flex min-w-0 flex-col gap-5" disabled={busy}>
    <!-- The message of the window is behind this one. -->
    {#if asked && app.problem}
      <p role="alert" class="alert alert-error wrap-anywhere">{app.problem}</p>
    {/if}
    {#if asked && app.warning}
      <p role="alert" class="alert alert-warning wrap-anywhere">{app.warning}</p>
    {/if}

    <section aria-labelledby="{id}-folder">
      <div class="flex items-center justify-between gap-3">
        <h3 id="{id}-folder" class="font-semibold">Cartella di lavoro</h3>
        <button type="button" class="btn btn-sm" onclick={() => ask(() => app.chooseFolder())}>Cambia…</button>
      </div>
      <p class="mt-1 wrap-anywhere opacity-75">{app.library?.folder ?? 'Nessuna cartella.'}</p>
    </section>

    <label class="flex items-center justify-between gap-3">
      <span class="font-semibold">Tema</span>
      <select
        class="select select-sm w-48"
        value={app.theme}
        onchange={(event) => app.setTheme(event.currentTarget.value)}
      >
        <option value="light">Chiaro</option>
        <option value="dark">Scuro</option>
        <option value="system">Come il sistema</option>
      </select>
    </label>

    <MailboxesPanel {app} />

    <StylesheetsPanel preview={app.preview} />

    <div class="border-t border-base-300 pt-4">
      <button bind:this={resetButton} type="button" class="btn btn-sm" onclick={() => (resetting = true)}
        >Ripristina impostazioni predefinite</button
      >
      {#if busy}
        <span role="status" class="ml-2 inline-flex items-center gap-2">
          <span class="loading loading-spinner loading-xs" aria-hidden="true"></span>Ripristino in corso…
        </span>
      {/if}
    </div>
  </fieldset>
</Dialog>

{#if resetting}
  <ConfirmDialog
    title="Ripristinare le impostazioni predefinite?"
    confirm="Ripristina"
    onconfirm={reset}
    oncancel={cancel}
  >
    <p>
      L'app dimentica la cartella di lavoro e le preferenze: vista, zoom, tema, larghezza dei riquadri e
      intervallo tra gli scaricamenti dalla PEC.
    </p>
    <p>Vengono rimosse anche le caselle PEC con le loro password: i file già scaricati restano.</p>
    <p>
      Restano i fogli di stile importati, l'indice delle fatture e i contrassegni. I file delle fatture non
      vengono toccati.
    </p>
    <p>
      La posizione dell'ultima cartella resta memorizzata solo fino all'apertura di un'altra, per portare con
      sé i contrassegni se è stata spostata.
    </p>
  </ConfirmDialog>
{/if}
