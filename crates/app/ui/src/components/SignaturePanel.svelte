<script lang="ts">
  // Who signed the file, as the file says: the names are not to be trusted.
  import { formatTime } from '../lib/format';
  import type { PreviewState } from '../lib/preview.svelte';
  import type { AppError } from '../lib/types';

  let { preview, hash }: { preview: PreviewState; hash: string } = $props();

  const answer = $derived(preview.signatures(hash));
</script>

{#snippet field(name: string, value: string)}
  <div class="flex gap-1.5">
    <dt class="shrink-0 opacity-75">{name}:</dt>
    <dd class="min-w-0 wrap-anywhere">{value}</dd>
  </div>
{/snippet}

<!-- It scrolls: the keyboard must get to it. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<section
  aria-label="Dati di firma"
  tabindex="0"
  class="max-h-1/2 shrink-0 overflow-auto border-b border-base-300 bg-base-100 px-4 py-3 text-sm"
>
  <h3 class="mb-2 font-semibold">Dati di firma</h3>
  {#await answer}
    <span class="loading loading-spinner loading-sm" aria-label="Lettura delle firme"></span>
  {:then { signatures, timestamps, notes }}
    <ul class="flex flex-col gap-3">
      {#each signatures as { kind, subject, issuer, signingTime, result, reason }, i (i)}
        <li>
          <h4 class="font-medium">Firma {i + 1} ({kind})</h4>
          <dl>
            {@render field('Firmatario', subject ?? 'non indicato')}
            {@render field('Emittente', issuer ?? 'non indicato')}
            {@render field('Data', signingTime ? formatTime(signingTime) : 'non indicata')}
            <div class="flex gap-1.5">
              <dt class="shrink-0 opacity-75">Esito:</dt>
              <dd class="min-w-0 wrap-anywhere">
                <strong class={[result === 'non valida' && 'rounded-field bg-error px-1.5 text-error-content']}
                  >{result}</strong
                >{reason ? `: ${reason}` : ''}
              </dd>
            </div>
          </dl>
        </li>
      {:else}
        <li>Nessuna firma presente.</li>
      {/each}
    </ul>
    {#if timestamps.length > 0}
      <h4 class="mt-3 font-medium">Marche temporali (non verificate)</h4>
      <ul>
        {#each timestamps as { time, policy }, i (i)}
          <li>
            <dl>
              {@render field('Data', time ? formatTime(time) : 'non indicata')}
              {@render field('Policy', policy ?? 'non indicata')}
            </dl>
          </li>
        {/each}
      </ul>
    {/if}
    {#each notes as note (note)}
      <p class="mt-2 text-xs opacity-75">{note}</p>
    {/each}
  {:catch error}
    <p role="alert">{(error as AppError).message}</p>
  {/await}
</section>
