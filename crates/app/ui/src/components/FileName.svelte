<script lang="ts">
  // The name of a file of someone else, cut in the middle if it is long: what tells which file
  // it is, its extension, is at the end.
  let { name }: { name: string } = $props();

  /** The extension, or the last characters of a name without one. */
  const cut = $derived.by(() => {
    const dot = name.lastIndexOf('.');
    return dot > 0 && name.length - dot <= 16 ? dot : Math.max(0, name.length - 8);
  });
</script>

<span class="flex min-w-0" title={name}
  ><span class="overflow-hidden text-ellipsis whitespace-pre">{name.slice(0, cut)}</span><span
    class="shrink-0 whitespace-pre"
    data-part="tail">{name.slice(cut)}</span
  ></span
>
