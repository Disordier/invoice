<script lang="ts">
  // The divider between two columns: it is dragged, or moved with the arrows.
  type Props = {
    label: string;
    /** Width of the column on its left. */
    value: number;
    min: number;
    max: number;
    onmove: (width: number) => void;
    /** The movement has ended. */
    onend: () => void;
  };
  let { label, value, min, max, onmove, onend }: Props = $props();

  const STEP = 16;
  let start: { x: number; width: number } | undefined = $state.raw();

  function move(width: number) {
    onmove(Math.round(Math.max(min, Math.min(max, width))));
  }

  function onpointerdown(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (event.button !== 0) return;
    // Also the movements outside of the divider are for it. jsdom does not have this.
    event.currentTarget.setPointerCapture?.(event.pointerId);
    start = { x: event.clientX, width: value };
  }

  function onpointermove(event: PointerEvent) {
    if (start) move(start.width + event.clientX - start.x);
  }

  function stop() {
    if (!start) return;
    start = undefined;
    onend();
  }

  function onkeydown(event: KeyboardEvent) {
    const step = { ArrowLeft: -STEP, ArrowRight: STEP }[event.key];
    if (step === undefined) return;
    event.preventDefault();
    move(value + step);
    onend();
  }
</script>

<!-- A separator that can be moved is a control. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  role="separator"
  aria-orientation="vertical"
  aria-label={label}
  aria-valuenow={value}
  aria-valuemin={min}
  aria-valuemax={max}
  tabindex="0"
  class={[
    'relative z-10 cursor-col-resize touch-none bg-base-300 outline-none select-none',
    'after:absolute after:inset-y-0 after:-left-1 after:w-3 after:content-[""]',
    'hover:bg-primary focus-visible:bg-primary',
    start && 'bg-primary',
  ]}
  {onpointerdown}
  {onpointermove}
  onpointerup={stop}
  onpointercancel={stop}
  {onkeydown}
></div>
