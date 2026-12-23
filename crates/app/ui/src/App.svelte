<script lang="ts">
  import { api } from './lib/api';

  // Without it nothing is shown: the version is not worth a message.
  let version = $state('');
  api.appInfo().then(
    (info) => (version = info.version),
    () => {},
  );
</script>

<div class="flex h-full flex-col bg-base-100 text-base-content">
  <header class="flex items-baseline gap-2 border-b border-base-300 px-4 py-2">
    <h1 class="text-lg font-semibold">Fatture</h1>
    <span class="text-xs opacity-60">{version}</span>
  </header>
  <main class="grid min-h-0 flex-1 grid-cols-[16rem_26rem_minmax(0,1fr)]">
    <section aria-label="Filtri" class="overflow-auto border-r border-base-300 bg-base-200"></section>
    <section aria-label="Elenco" class="overflow-auto border-r border-base-300"></section>
    <section aria-label="Anteprima" class="overflow-auto bg-base-200"></section>
  </main>
</div>
