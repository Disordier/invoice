<script lang="ts">
  // The divider between two columns, or between two rows: it is dragged, or
  // moved with the arrows.
  type Props = {
    label: string;
    /** Width of the column on its left, or height of the row above it. */
    value: number;
    min: number;
    max: number;
    onmove: (width: number) => void;
    /** The movement has ended. */
    onend: () => void;
    /** Between two rows. */
    rows?: boolean;
  };
  let { label, value, min, max, onmove, onend, rows = false }: Props = $props();

  const STEP = 16;
  let start: { at: number; width: number } | undefined = $state.raw();
  const where = (event: PointerEvent) => (rows ? event.clientY : event.clientX);

  function move(width: number) {
    onmove(Math.round(Math.max(min, Math.min(max, width))));
  }

  function onpointerdown(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (event.button !== 0) return;
    // Also the movements outside of the divider are for it. jsdom does not have this.
    event.currentTarget.setPointerCapture?.(event.pointerId);
    start = { at: where(event), width: value };
  }

  function onpointermove(event: PointerEvent) {
    if (start) move(start.width + where(event) - start.at);
  }

  function stop() {
    if (!start) return;
    start = undefined;
    onend();
  }

  function onkeydown(event: KeyboardEvent) {
    const steps: Record<string, number> = rows
      ? { ArrowUp: -STEP, ArrowDown: STEP }
      : { ArrowLeft: -STEP, ArrowRight: STEP };
    const step = steps[event.key];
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
  aria-orientation={rows ? 'horizontal' : 'vertical'}
  aria-label={label}
  aria-valuenow={value}
  aria-valuemin={min}
  aria-valuemax={max}
  tabindex="0"
  class={[
    'relative z-10 touch-none bg-base-300 outline-none select-none after:absolute after:content-[""]',
    rows
      ? 'h-px shrink-0 cursor-row-resize after:inset-x-0 after:-top-1.5 after:h-3'
      : 'cursor-col-resize after:inset-y-0 after:-left-1 after:w-3',
    'hover:bg-primary focus-visible:bg-primary',
    start && 'bg-primary',
  ]}
  {onpointerdown}
  {onpointermove}
  onpointerup={stop}
  onpointercancel={stop}
  {onkeydown}
></div>
