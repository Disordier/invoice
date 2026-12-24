<script lang="ts">
  // The name of a file of someone else, cut in the middle if it is long: what tells which file
  // it is, its extension, is at the end.
  type Props = {
    name: string;
    /** The message that the file is attached to. */
    inside?: string;
    title?: string;
  };
  let { name, inside, title }: Props = $props();

  /** The extension, or the last characters of a name without one. */
  function cut(name: string): [start: string, end: string] {
    const dot = name.lastIndexOf('.');
    const at = dot > 0 && name.length - dot <= 16 ? dot : Math.max(0, name.length - 8);
    return [name.slice(0, at), name.slice(at)];
  }
  const [start, end] = $derived(cut(name));
  const [insideStart, insideEnd] = $derived(cut(inside ?? ''));
</script>

<span class="flex min-w-0" title={title ?? (inside ? `${name} (in ${inside})` : name)}
  ><span class="overflow-hidden text-ellipsis whitespace-pre">{start}</span><span
    class="shrink-0 whitespace-pre"
    data-part="tail">{end}</span
  >{#if inside}<span class="shrink-0 whitespace-pre">{' (in '}</span><span
      class="overflow-hidden text-ellipsis whitespace-pre">{insideStart}</span
    ><span class="shrink-0 whitespace-pre">{insideEnd})</span>{/if}</span
>
