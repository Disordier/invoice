<script lang="ts">
  import type { AppState } from '../lib/state.svelte';
  import Icon, { type IconName } from './Icon.svelte';
  import ScanStatus from './ScanStatus.svelte';

  let { app }: { app: AppState } = $props();

  const folder = $derived(app.library?.folder ?? '');
  /** The last part of the path, or all of it if it is the root of a disk. */
  const name = $derived(folder.split(/[/\\]/).filter(Boolean).at(-1) ?? folder);
</script>

<!-- To be connected with the dialogs of the settings, the legend and the information. -->
{#snippet later(icon: IconName, label: string)}
  <button
    type="button"
    class="btn btn-ghost btn-sm btn-square cursor-default opacity-60"
    aria-label={label}
    aria-disabled="true"
    title="{label} (non ancora disponibile)"
  >
    <Icon name={icon} class="size-5" />
  </button>
{/snippet}

<header class="flex items-center gap-1 border-b border-base-300 bg-base-100 px-2 py-1.5">
  {@render later('menu', 'Impostazioni')}
  <button
    type="button"
    class="btn btn-ghost btn-sm min-w-0 shrink justify-start px-2 font-normal"
    aria-label="Cartella {name}"
    title="Cartella delle fatture: {folder}&#10;Fai clic per sceglierne un'altra"
    onclick={() => app.chooseFolder()}
  >
    <Icon name="folder" class="size-5" />
    <span class="max-w-64 truncate font-medium">{name}</span>
  </button>
  <button
    type="button"
    class="btn btn-ghost btn-sm btn-square"
    aria-label="Aggiorna"
    title="Aggiorna: cerca le fatture nuove o cambiate nella cartella"
    disabled={app.library?.scanning}
    onclick={() => app.startScan()}
  >
    <Icon name="refresh" class="size-5" />
  </button>
  <div class="flex min-w-0 flex-1 items-center px-2">
    <ScanStatus {app} />
  </div>
  {@render later('legend', 'Legenda')}
  {@render later('info', 'Informazioni')}
</header>
