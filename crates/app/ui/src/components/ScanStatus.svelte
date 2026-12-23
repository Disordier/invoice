<script lang="ts">
  import { formatCount } from '../lib/format';
  import type { AppState } from '../lib/state.svelte';
  import ErrorsDialog from './ErrorsDialog.svelte';
  import Icon from './Icon.svelte';

  let { app }: { app: AppState } = $props();

  let showErrors = $state(false);
  const errors = $derived(app.report?.errors ?? 0);
  const errorsLabel = $derived(
    errors === 1 ? '1 file non importato' : `${formatCount(errors)} file non importati`,
  );
</script>

{#if app.library?.scanning}
  <div class="flex min-w-0 items-center gap-3 text-sm">
    {#if app.progress && app.progress.total > 0}
      {const { done, total } = $derived(app.progress)}
      <progress
        class="progress progress-primary w-24 min-w-8 shrink lg:w-48"
        aria-label="Lettura della cartella"
        value={done}
        max={total}
      ></progress>
      <span class="whitespace-nowrap tabular-nums">{formatCount(done)}/{formatCount(total)}</span>
    {:else}
      <progress class="progress progress-primary w-24 min-w-8 shrink lg:w-48" aria-label="Lettura della cartella"
      ></progress>
      <span class="truncate">Lettura della cartella…</span>
    {/if}
    <button type="button" class="btn btn-xs" onclick={() => app.cancelScan()}>Interrompi</button>
  </div>
{:else if app.report}
  <div class="flex min-w-0 items-center gap-3 text-sm">
    {#if app.report.interrupted && !app.library?.folderProblem}
      <span class="truncate">Aggiornamento interrotto</span>
    {/if}
    {#if errors > 0}
      <button
        type="button"
        class="btn btn-soft btn-warning btn-xs text-base-content"
        title="Mostra quali e perché"
        aria-label={errorsLabel}
        onclick={() => (showErrors = true)}
      >
        <Icon name="alert" />
        <span class="truncate">{errorsLabel}</span>
      </button>
    {/if}
  </div>
{/if}

{#if showErrors}
  <ErrorsDialog {app} onclose={() => (showErrors = false)} />
{/if}
