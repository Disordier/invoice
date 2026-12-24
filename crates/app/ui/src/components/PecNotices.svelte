<script lang="ts">
  // How the last download from the PEC mailboxes went: over the window, and in
  // the settings, which cover it.
  import { formatCount } from '../lib/format';
  import type { AppState } from '../lib/state.svelte';
  import Icon from './Icon.svelte';
  import Message from './Message.svelte';

  let { app }: { app: AppState } = $props();

  function skippedText(count: number): string {
    return count === 1
      ? '1 messaggio saltato, perché non consegnato dal server, troppo grande o rovinato. ' +
          'Può mancare qualche fattura: «Riscarica tutto» prova a scaricarlo di nuovo.'
      : `${formatCount(count)} messaggi saltati, perché non consegnati dal server, troppo grandi o rovinati. ` +
          'Può mancare qualche fattura: «Riscarica tutto» prova a scaricarli di nuovo.';
  }
</script>

<!-- Always there: what appears in it is announced. -->
<div aria-live="polite">
  {#if app.pecNotice}
    <p class="alert alert-success flex whitespace-normal">
      <Icon name="check" class="size-5" /><span>{app.pecNotice}</span>
    </p>
  {/if}
</div>
{#each app.pecProblems as { mailboxId, name, problem } (mailboxId)}
  <Message kind="error" text="{name}: {problem}" onclose={() => app.closePecProblem(mailboxId)} />
{/each}
{#each app.pecSkipped as { mailboxId, name, skipped } (mailboxId)}
  <Message kind="warning" text="{name}: {skippedText(skipped)}" onclose={() => app.closePecSkipped(mailboxId)} />
{/each}
