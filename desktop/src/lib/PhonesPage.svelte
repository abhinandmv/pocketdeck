<script lang="ts">
  import { linkOf, linkText, type Status } from "./status";

  let { status, onopen }: { status: Status; onopen: (deckId: string) => void } = $props();
</script>

<h1>Phones</h1>

{#if status.paired.length === 0}
  <p>No phones paired yet. Plug one in with USB debugging on, or pair over Wi-Fi in <b>Settings</b>.</p>
{:else}
  <ul class="list">
    {#each status.paired as deck (deck.id)}
      {@const link = linkOf(status, deck.id)}
      <li>
        <button class="row" onclick={() => onopen(deck.id)}>
          <span class="dot" class:on={link}></span>
          <span class="name">{deck.name}</span>
          <span class="muted">{linkText(link)}</span>
          <span class="chevron" aria-hidden="true">›</span>
        </button>
      </li>
    {/each}
  </ul>
{/if}

{#if status.phones.length}
  <p class="muted">On USB now: {status.phones.join(", ")}</p>
{/if}

<style>
  .list {
    list-style: none;
    padding: 0;
    max-width: 640px;
  }
  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.7rem 0.9rem;
    margin-bottom: 0.4rem;
    text-align: left;
  }
  .name {
    font-weight: 600;
  }
  .chevron {
    margin-left: auto;
    color: #777;
    font-size: 1.2rem;
  }
</style>
