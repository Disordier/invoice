<script lang="ts">
  // Something that went wrong, or that is to be known, until it is closed.
  import Icon from './Icon.svelte';

  type Props = { kind: 'error' | 'warning'; text: string; onclose: () => void };
  let { kind, text, onclose }: Props = $props();
</script>

<div
  role="alert"
  class={['alert flex w-full whitespace-normal', kind === 'error' ? 'alert-error' : 'alert-warning']}
>
  <Icon name="alert" class="size-5" />
  <span class="min-w-0 flex-1 wrap-anywhere">{text}</span>
  <button
    type="button"
    class="btn btn-ghost btn-xs btn-square text-current"
    aria-label="Chiudi il messaggio"
    title="Chiudi"
    onclick={onclose}
  >
    <Icon name="close" />
  </button>
</div>
