<script lang="ts">
  import { MAX_ZOOM, MIN_ZOOM, type PreviewState } from '../lib/preview.svelte';

  let { preview }: { preview: PreviewState } = $props();

  function reset() {
    preview.zoom = 100;
    preview.saveZoom();
  }
</script>

<div class="flex min-w-0 items-center gap-2 text-sm">
  <input
    type="range"
    class="range range-xs w-28 min-w-12 shrink"
    aria-label="Zoom"
    title="Zoom"
    aria-valuetext="{preview.zoom}%"
    min={MIN_ZOOM}
    max={MAX_ZOOM}
    step="10"
    value={preview.zoom}
    oninput={(event) => (preview.zoom = event.currentTarget.valueAsNumber)}
    onchange={() => preview.saveZoom()}
  />
  <span class="w-10 text-right tabular-nums" aria-hidden="true">{preview.zoom}%</span>
  <button
    type="button"
    class="btn btn-ghost btn-xs"
    aria-label="Riporta lo zoom al 100%"
    title="Riporta lo zoom al 100%"
    onclick={reset}>100%</button
  >
</div>
