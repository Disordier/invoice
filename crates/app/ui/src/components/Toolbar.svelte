<script lang="ts">
  import type { AppState } from '../lib/state.svelte';
  import DialogButton from './DialogButton.svelte';
  import Icon from './Icon.svelte';
  import PecButton from './PecButton.svelte';
  import ScanStatus from './ScanStatus.svelte';

  let { app }: { app: AppState } = $props();

  const folder = $derived(app.library?.folder ?? '');
  /** The last part of the path, or all of it if it is the root of a disk. */
  const name = $derived(folder.split(/[/\\]/).filter(Boolean).at(-1) ?? folder);
</script>

<header class="flex items-center gap-1 border-b border-base-300 bg-base-100 px-2 py-1.5">
  <DialogButton {app} dialog="settings" />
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
  <PecButton {app} />
  <div class="flex min-w-0 flex-1 items-center px-2">
    <ScanStatus {app} />
  </div>
  <DialogButton {app} dialog="legend" />
  <DialogButton {app} dialog="about" />
</header>
