<script lang="ts">
  import DialogButton from './components/DialogButton.svelte';
  import Icon from './components/Icon.svelte';
  import InvoiceList from './components/InvoiceList.svelte';
  import Preview from './components/Preview.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import Splitter from './components/Splitter.svelte';
  import Toolbar from './components/Toolbar.svelte';
  import { api } from './lib/api';
  import { DIVIDER, fitColumns, MIN_FILTERS, MIN_LIST, MIN_PREVIEW } from './lib/columns';
  import { AppState } from './lib/state.svelte';

  let { app = new AppState(api) }: { app?: AppState } = $props();
  $effect(() => app.start());

  let width = $state(window.innerWidth);
  const [filters, list] = $derived(fitColumns(app.columns, width));
  const room = $derived(width - 2 * DIVIDER - MIN_PREVIEW);
  const saveColumns = () => app.saveColumns(width - 2 * DIVIDER - filters - list);

  const folderProblem = $derived(app.library?.folderProblem);
  /** With invoices to show, a problem is only a notice above them. */
  const blocked = $derived(
    folderProblem !== undefined &&
      (!app.listed || (app.total === 0 && Object.keys(app.filter).length === 0)),
  );
</script>

<svelte:window onresize={() => (width = window.innerWidth)} />

<div class="flex h-full flex-col bg-base-100 text-base-content">
  {#if !app.library}
    {#if !app.problem}
      <div class="m-auto"><span class="loading loading-spinner loading-lg" aria-label="Caricamento"></span></div>
    {/if}
  {:else if app.library.folder === undefined && !folderProblem}
    <!-- There is no bar yet: what does not need a folder is reached from here. -->
    <div class="flex justify-end gap-1 px-2 py-1.5">
      <DialogButton {app} dialog="settings" />
      <DialogButton {app} dialog="about" />
    </div>
    <main class="m-auto flex max-w-md flex-col items-center gap-6 p-6 text-center">
      <Icon name="folder" class="size-16 text-primary" />
      <h1 class="text-2xl font-semibold">Scegli la cartella delle fatture</h1>
      <button type="button" class="btn btn-primary" onclick={() => app.chooseFolder()}>Scegli cartella…</button>
    </main>
  {:else}
    <Toolbar {app} />
    {#if blocked}
      <main class="m-auto flex max-w-lg flex-col items-center gap-5 p-6 text-center">
        <Icon name="alert" class="size-14 text-warning" />
        <h1 class="text-xl font-semibold">Le fatture non sono disponibili</h1>
        <p role="alert" class="wrap-anywhere">{folderProblem}</p>
        {#if app.library.folder}
          <p class="text-sm wrap-anywhere opacity-75">{app.library.folder}</p>
        {/if}
        <div class="flex flex-wrap justify-center gap-2">
          <button type="button" class="btn btn-primary" onclick={() => app.chooseFolder()}
            >Scegli un'altra cartella</button
          >
          <button type="button" class="btn" onclick={() => app.startScan()}>Riprova</button>
        </div>
      </main>
    {:else}
      {#if folderProblem}
        <div role="alert" class="flex items-center gap-2 border-b border-base-300 bg-warning/20 px-3 py-1.5 text-sm">
          <Icon name="alert" class="size-5" />
          <span class="min-w-0 flex-1 wrap-anywhere">{folderProblem}</span>
          <button type="button" class="btn btn-xs" onclick={() => app.chooseFolder()}>Scegli un'altra cartella</button>
        </div>
      {/if}
      <main
        class="grid min-h-0 flex-1 grid-rows-[minmax(0,1fr)]"
        style="grid-template-columns: {filters}px {DIVIDER}px {list}px {DIVIDER}px minmax(0, 1fr)"
      >
        <section aria-label="Filtri" class="min-h-0 min-w-0 bg-base-200"><Sidebar {app} /></section>
        <Splitter
          label="Larghezza dei filtri"
          value={filters}
          min={MIN_FILTERS}
          max={Math.max(MIN_FILTERS, room - list)}
          onmove={(width) => (app.columns = [width, list])}
          onend={saveColumns}
        />
        <section aria-label="Elenco" class="min-h-0 min-w-0"><InvoiceList {app} /></section>
        <Splitter
          label="Larghezza dell'elenco"
          value={list}
          min={MIN_LIST}
          max={Math.max(MIN_LIST, room - filters)}
          onmove={(width) => (app.columns = [filters, width])}
          onend={saveColumns}
        />
        <section aria-label="Anteprima" class="min-h-0 min-w-0 overflow-auto bg-base-200"><Preview {app} /></section>
      </main>
    {/if}
  {/if}

  {#if app.problem}
    <div class="toast toast-center z-20">
      <div role="alert" class="alert alert-error max-w-xl whitespace-normal">
        <Icon name="alert" class="size-5" />
        <span class="wrap-anywhere">{app.problem}</span>
        <button
          type="button"
          class="btn btn-ghost btn-xs btn-square"
          aria-label="Chiudi il messaggio"
          title="Chiudi"
          onclick={() => (app.problem = undefined)}
        >
          <Icon name="close" />
        </button>
      </div>
    </div>
  {/if}
</div>
