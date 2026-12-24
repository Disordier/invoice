<script lang="ts">
  // How the last download from the PEC mailboxes went: over the window, and in
  // the settings, which cover it.
  import type { AppState } from '../lib/state.svelte';
  import Icon from './Icon.svelte';
  import Message from './Message.svelte';

  let { app }: { app: AppState } = $props();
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
