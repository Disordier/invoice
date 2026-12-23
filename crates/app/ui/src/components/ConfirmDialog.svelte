<script lang="ts">
  // A question before something that takes things away, or a long one. It starts
  // on "Annulla", and Esc is the same: confirming takes a choice.
  import type { Snippet } from 'svelte';

  type Props = {
    title: string;
    /** The text of the button that goes on. */
    confirm: string;
    /** Whether going on takes something away. */
    danger?: boolean;
    onconfirm: () => void;
    oncancel: () => void;
    children?: Snippet;
  };
  let { title, confirm, danger = true, onconfirm, oncancel, children }: Props = $props();

  const id = $props.id();

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
    dialog.querySelector<HTMLButtonElement>('[data-default]')?.focus();
  }
</script>

<dialog
  class="modal"
  role="alertdialog"
  aria-labelledby="{id}-title"
  aria-describedby="{id}-text"
  {@attach open}
  onclose={oncancel}
>
  <div class="modal-box">
    <h2 id="{id}-title" class="text-lg font-semibold">{title}</h2>
    <div id="{id}-text" class="mt-2 space-y-2 text-sm">{@render children?.()}</div>
    <div class="modal-action">
      <button type="button" class="btn btn-sm" data-default onclick={oncancel}>Annulla</button>
      <button type="button" class={['btn btn-sm', danger ? 'btn-error' : 'btn-primary']} onclick={onconfirm}>{confirm}</button>
    </div>
  </div>
</dialog>
