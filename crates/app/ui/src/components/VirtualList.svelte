<script lang="ts">
  // A list of rows of one height that draws only those in view.
  import { createVirtualizer } from '@tanstack/svelte-virtual';
  import { untrack, type Snippet } from 'svelte';
  import type { HTMLAttributes } from 'svelte/elements';

  type Props = HTMLAttributes<HTMLDivElement> & {
    count: number;
    rowHeight: number;
    /** When it changes the list goes back to the top; without it, it stays where it is. */
    listing?: number;
    /** `style` puts the row in its place. */
    row: Snippet<[index: number, style: string]>;
    /** The rows drawn, whenever they change. */
    onrange?: (first: number, last: number) => void;
  };
  let { count, rowHeight, listing = 0, row, onrange, ...rest }: Props = $props();

  let element: HTMLDivElement | undefined = $state();
  const virtualizer = createVirtualizer<HTMLDivElement, HTMLElement>({
    count: 0,
    getScrollElement: () => element ?? null,
    estimateSize: () => untrack(() => rowHeight),
    overscan: 6,
  });
  $effect.pre(() => {
    const options = { count };
    untrack(() => $virtualizer.setOptions(options));
  });
  const items = $derived($virtualizer.getVirtualItems());

  function goTo(top: number) {
    if (!element || element.scrollTop === top) return;
    element.scrollTop = top;
    // The browser would tell it later: until then other rows would be asked.
    element.dispatchEvent(new Event('scroll'));
  }

  $effect(() => {
    void listing;
    untrack(() => goTo(0));
  });

  $effect(() => {
    const first = items[0];
    if (first) onrange?.(first.index, items.at(-1)!.index);
  });

  /** Scrolls as little as needed to have a row in view. */
  export function reveal(index: number) {
    if (!element) return;
    const top = index * rowHeight;
    const bottom = top + rowHeight - element.clientHeight;
    if (top < element.scrollTop) goTo(top);
    else if (bottom > element.scrollTop) goTo(bottom);
  }

  /** Rows that fit in the view. */
  export function pageLength(): number {
    return Math.max(1, Math.floor((element?.clientHeight ?? 0) / rowHeight) - 1);
  }

  export function focus() {
    element?.focus();
  }
</script>

<div bind:this={element} {...rest}>
  <div role="presentation" class="relative w-full" style="height: {$virtualizer.getTotalSize()}px">
    {#each items as item (item.key)}
      {@render row(item.index, `height: ${rowHeight}px; transform: translateY(${item.start}px)`)}
    {/each}
  </div>
</div>
