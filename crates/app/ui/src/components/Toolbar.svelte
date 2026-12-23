<script lang="ts">
  import type { AppState } from '../lib/state.svelte';
  import AboutDialog from './AboutDialog.svelte';
  import Icon, { type IconName } from './Icon.svelte';
  import LegendDialog from './LegendDialog.svelte';
  import ScanStatus from './ScanStatus.svelte';
  import SettingsDialog from './SettingsDialog.svelte';

  let { app }: { app: AppState } = $props();

  const folder = $derived(app.library?.folder ?? '');
  /** The last part of the path, or all of it if it is the root of a disk. */
  const name = $derived(folder.split(/[/\\]/).filter(Boolean).at(-1) ?? folder);

  /** The dialog that is open. */
  let shown: 'settings' | 'legend' | 'about' | undefined = $state();
  const close = () => (shown = undefined);
</script>

{#snippet opener(icon: IconName, label: string, dialog: typeof shown)}
  <button
    type="button"
    class="btn btn-ghost btn-sm btn-square"
    aria-label={label}
    aria-haspopup="dialog"
    title={label}
    onclick={() => (shown = dialog)}
  >
    <Icon name={icon} class="size-5" />
  </button>
{/snippet}

<header class="flex items-center gap-1 border-b border-base-300 bg-base-100 px-2 py-1.5">
  {@render opener('menu', 'Impostazioni', 'settings')}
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
  {@render opener('legend', 'Legenda', 'legend')}
  {@render opener('info', 'Informazioni', 'about')}
</header>

{#if shown === 'settings'}
  <SettingsDialog {app} onclose={close} />
{:else if shown === 'legend'}
  <LegendDialog onclose={close} />
{:else if shown === 'about'}
  <AboutDialog {app} onclose={close} />
{/if}
