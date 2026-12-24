<script lang="ts">
  // What the icons of the list mean. A new one there needs its entry here.
  import Dialog from './Dialog.svelte';
  import Icon, { type IconName } from './Icon.svelte';

  let { onclose }: { onclose: () => void } = $props();

  const ENTRIES: { icon: IconName; name: string; meaning: string }[] = [
    { icon: 'star', name: 'Contrassegnata', meaning: 'Un clic sulla stella mette o toglie il contrassegno.' },
    { icon: 'batch', name: 'Lotto', meaning: 'Il file contiene più fatture: il numero dice quale è questa.' },
    { icon: 'signed', name: 'Firmata', meaning: "Il file ha una firma digitale: l'esito della verifica è in «Firma»." },
    { icon: 'timestamped', name: 'Marcata temporalmente', meaning: 'Il file ha una marca temporale.' },
    { icon: 'mail', name: 'Da PEC', meaning: 'La fattura è arrivata per posta certificata: scaricata da una casella PEC o in un messaggio salvato nella cartella.' },
    { icon: 'message', name: 'In un messaggio', meaning: 'Il file della fattura è allegato a un messaggio email della cartella.' },
    { icon: 'attachment', name: 'Allegati', meaning: 'La fattura ha allegati: il numero dice quanti.' },
  ];
</script>

<Dialog title="Legenda" {onclose}>
  <ul class="flex flex-col gap-3">
    {#each ENTRIES as { icon, name, meaning } (icon)}
      <li class="flex items-start gap-3">
        <span class={['mt-0.5', icon === 'star' && 'text-flag']}>
          <Icon name={icon} filled={icon === 'star'} class="size-5" />
        </span>
        <span><span class="font-medium">{name}.</span> {meaning}</span>
      </li>
    {/each}
  </ul>
</Dialog>
