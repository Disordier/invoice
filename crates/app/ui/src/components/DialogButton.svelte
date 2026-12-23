<script lang="ts">
  // A button with an icon that opens one of the dialogs of the window.
  import type { AppState } from '../lib/state.svelte';
  import AboutDialog from './AboutDialog.svelte';
  import Icon, { type IconName } from './Icon.svelte';
  import LegendDialog from './LegendDialog.svelte';
  import SettingsDialog from './SettingsDialog.svelte';

  let { app, dialog }: { app: AppState; dialog: 'settings' | 'legend' | 'about' } = $props();

  const BUTTONS: Record<typeof dialog, [IconName, string]> = {
    settings: ['menu', 'Impostazioni'],
    legend: ['legend', 'Legenda'],
    about: ['info', 'Informazioni'],
  };
  const [icon, label] = $derived(BUTTONS[dialog]);

  let open = $state(false);
  const close = () => (open = false);
</script>

<button
  type="button"
  class="btn btn-ghost btn-sm btn-square"
  aria-label={label}
  aria-haspopup="dialog"
  title={label}
  onclick={() => (open = true)}
>
  <Icon name={icon} class="size-5" />
</button>

{#if open}
  {#if dialog === 'settings'}
    <SettingsDialog {app} onclose={close} />
  {:else if dialog === 'legend'}
    <LegendDialog onclose={close} />
  {:else}
    <AboutDialog {app} onclose={close} />
  {/if}
{/if}
