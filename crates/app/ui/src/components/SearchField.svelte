<script lang="ts">
  import Icon from './Icon.svelte';

  type Props = { label: string; value: string; oninput: (text: string) => void; class?: string };
  let { label, value, oninput, class: extra = '' }: Props = $props();
</script>

<label class={['input input-sm w-full', extra]}>
  <Icon name="search" class="size-4 opacity-70" />
  <input
    type="search"
    aria-label={label}
    placeholder="Cerca…"
    autocomplete="off"
    spellcheck="false"
    {value}
    oninput={(event) => oninput(event.currentTarget.value)}
  />
</label>
