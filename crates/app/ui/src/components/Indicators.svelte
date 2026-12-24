<script lang="ts">
  // What is particular of an invoice, each thing with its icon.
  import type { Row } from '../lib/types';
  import Icon, { type IconName } from './Icon.svelte';

  let { row }: { row: Row } = $props();

  type Indicator = { icon: IconName; label: string; text?: number };
  const indicators = $derived.by(() => {
    const all: Indicator[] = [];
    if (row.bodyCount > 1) {
      const position = row.id.body + 1;
      all.push({ icon: 'batch', label: `Documento ${position} del lotto`, text: position });
    }
    if (row.signed) all.push({ icon: 'signed', label: 'Firmata' });
    if (row.timestamped) all.push({ icon: 'timestamped', label: 'Marcata temporalmente' });
    if (row.fromPec) all.push({ icon: 'mail', label: 'Ricevuta da PEC' });
    if (row.insideEmail) all.push({ icon: 'message', label: `Nel messaggio ${row.insideEmail}` });
    if (row.attachments > 0) {
      const label = row.attachments === 1 ? '1 allegato' : `${row.attachments} allegati`;
      all.push({ icon: 'attachment', label, text: row.attachments });
    }
    return all;
  });
</script>

{#each indicators as { icon, label, text } (icon)}
  <span role="img" title={label} aria-label={label} class="flex items-center gap-px text-xs opacity-75">
    <Icon name={icon} />{text}
  </span>
{/each}
