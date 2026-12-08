<script lang="ts">
  import { linkOf, linkText, phoneUpdate, type Status } from "./status";

  let { status, onopen }: { status: Status; onopen: (deckId: string) => void } = $props();

  const MODES: Record<string, string> = { auto: "Auto", keysOnly: "Keys only", ambientOnly: "Ambient only" };
</script>

<h1>Phones</h1>
<p class="muted intro">Plug a phone in over USB to pair it, or pair over Wi‑Fi from <b>Settings</b>.</p>

<div class="cards">
  {#each status.paired as deck (deck.id)}
    {@const link = linkOf(status, deck.id)}
    {@const report = status.ambient[deck.id]}
    <button class="card" onclick={() => onopen(deck.id)}>
      <span class="top">
        <span class="dot" class:on={link}></span>
        <span class="name">{deck.name}</span>
        <svg class="chevron" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M9 6l6 6-6 6" /></svg>
      </span>
      <span class="muted">{linkText(link)}{report?.settings ? ` · ${MODES[report.settings.mode] ?? ""}` : ""}{report ? ` · Showing ${report.selected.length}` : ""}</span>
      {#if report?.app_version}
        <span class="muted small">App {report.app_version}{#if phoneUpdate(status, deck.id)}<span class="new">{phoneUpdate(status, deck.id)} ↑</span>{/if}</span>
      {/if}
    </button>
  {/each}
  <div class="add muted">
    {status.paired.length === 0 ? "No phones yet: plug one in with USB debugging on" : "Plug in another phone to add it"}
  </div>
</div>

{#if status.phones.length}
  <p class="muted small">On USB now: {status.phones.join(", ")}</p>
{/if}

<style>
  .intro {
    margin: -12px 0 22px;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    gap: 16px;
    max-width: 920px;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 18px 20px;
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--line);
    text-align: left;
  }
  .card:hover {
    border-color: var(--line-2);
  }
  .top {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .name {
    font-family: "Space Grotesk", sans-serif;
    font-size: 18px;
    font-weight: 600;
  }
  .chevron {
    margin-left: auto;
    color: var(--muted);
  }
  .new {
    margin-left: 8px;
    font-weight: 600;
    color: var(--accent);
  }
  .add {
    border: 1.5px dashed var(--line-2);
    border-radius: 16px;
    padding: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
    text-align: center;
    min-height: 92px;
  }
</style>
