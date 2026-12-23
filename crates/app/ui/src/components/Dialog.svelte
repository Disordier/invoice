<script lang="ts">
  // A window over the others, with a title and a button to close it. It starts
  // on that button; Esc and a click outside close it too.
  import type { Snippet } from 'svelte';

  type Props = { title: string; onclose: () => void; children: Snippet };
  let { title, onclose, children }: Props = $props();

  const id = $props.id();
  let dialog: HTMLDialogElement;

  function open(element: HTMLDialogElement) {
    dialog = element;
    element.showModal();
    element.querySelector<HTMLButtonElement>('[data-default]')?.focus();
  }
</script>

<dialog class="modal" aria-labelledby="{id}-title" {@attach open} {onclose}>
  <div class="modal-box flex max-h-[85vh] max-w-xl flex-col p-0">
    <h2 id="{id}-title" class="px-6 pt-5 pb-3 text-lg font-semibold">{title}</h2>
    <!-- It scrolls: the keyboard must get to it. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      class="min-h-0 flex-1 overflow-auto border-y border-base-300 px-6 py-4 text-sm"
      tabindex="0"
      role="group"
      aria-labelledby="{id}-title"
    >
      {@render children()}
    </div>
    <div class="flex justify-end px-6 py-3">
      <!-- Closed by the element itself, which gives the focus back. -->
      <button type="button" class="btn btn-sm" data-default onclick={() => dialog.close()}>Chiudi</button>
    </div>
  </div>
  <form method="dialog" class="modal-backdrop">
    <button aria-hidden="true" tabindex="-1">Chiudi</button>
  </form>
</dialog>
