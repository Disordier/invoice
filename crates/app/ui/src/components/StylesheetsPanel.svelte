<script lang="ts">
  // The imported stylesheets, to add to and to take from.
  import { tick } from 'svelte';

  import { toAppError } from '../lib/answers';
  import type { PreviewState } from '../lib/preview.svelte';
  import type { Stylesheet } from '../lib/types';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import Icon from './Icon.svelte';

  let { preview }: { preview: PreviewState } = $props();

  const id = $props.id();
  /** Why the last thing asked was not done. */
  let problem: string | undefined = $state();
  let busy = $state(false);
  let removing: Stylesheet | undefined = $state.raw();
  let importButton: HTMLButtonElement;
  /** The button of the stylesheet that the question is about. */
  let asker: HTMLButtonElement | undefined;

  async function attempt(action: () => Promise<void>) {
    busy = true;
    problem = undefined;
    try {
      await action();
    } catch (error) {
      problem = toAppError(error).message;
    }
    busy = false;
  }

  function ask(stylesheet: Stylesheet, button: HTMLButtonElement) {
    asker = button;
    removing = stylesheet;
  }

  async function cancel() {
    removing = undefined;
    await tick();
    asker?.focus();
  }

  async function remove() {
    const { id } = removing!;
    removing = undefined;
    await attempt(() => preview.removeStylesheet(id));
    // The button that asked is gone.
    await tick();
    importButton.focus();
  }
</script>

<section aria-labelledby="{id}-title">
  <div class="flex items-center justify-between gap-3">
    <h3 id="{id}-title" class="font-semibold">Fogli di stile importati</h3>
    <button
      bind:this={importButton}
      type="button"
      class="btn btn-sm"
      disabled={busy}
      onclick={() => attempt(() => preview.importStylesheet())}>Importa…</button
    >
  </div>
  <p class="mt-1 text-xs opacity-75">
    Le pagine prodotte da un foglio importato vengono ripulite: script, collegamenti, moduli e risorse
    esterne sono rimossi.
  </p>
  {#if problem}
    <p role="alert" class="alert alert-error mt-2 wrap-anywhere">{problem}</p>
  {/if}
  <ul aria-labelledby="{id}-title" class="mt-2 divide-y divide-base-300">
    {#each preview.stylesheets as stylesheet (stylesheet.id)}
      <li class="flex items-center gap-2 py-1">
        <span class="min-w-0 flex-1 truncate" title={stylesheet.name}>{stylesheet.name}</span>
        <button
          type="button"
          class="btn btn-ghost btn-xs"
          aria-label="Rimuovi «{stylesheet.name}»"
          disabled={busy}
          onclick={(event) => ask(stylesheet, event.currentTarget)}
        >
          <Icon name="trash" />Rimuovi
        </button>
      </li>
    {/each}
  </ul>
  {#if preview.stylesheets.length === 0}
    <p class="py-1 opacity-75">Nessun foglio importato.</p>
  {/if}
</section>

{#if removing}
  <ConfirmDialog title="Rimuovere il foglio di stile?" confirm="Rimuovi" onconfirm={remove} oncancel={cancel}>
    <p class="wrap-anywhere">«{removing.name}» non sarà più disponibile. Il file da cui è stato importato non viene toccato.</p>
  </ConfirmDialog>
{/if}
