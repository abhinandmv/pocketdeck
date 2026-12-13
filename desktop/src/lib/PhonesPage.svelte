<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { linkOf, linkText, phoneUpdate, type Status } from "./status";

  let { status, onopen }: { status: Status; onopen: (deckId: string) => void } = $props();

  const MODES: Record<string, string> = { auto: "Auto", keysOnly: "Keys only", ambientOnly: "Ambient only" };

  /** True for a moment after **Check for devices**, long enough for the watcher's next look. */
  let checking = $state(false);
  async function checkDevices() {
    checking = true;
    await invoke("check_devices");
    setTimeout(() => (checking = false), 2500);
  }
</script>

<div class="head">
  <h1>Phones</h1>
  <button onclick={checkDevices} disabled={checking}>{checking ? "Checking…" : "Check for devices"}</button>
</div>
<p class="muted intro">Plug a phone in over USB to pair it, or pair over Wi‑Fi from <b>Settings</b>. If a plugged-in phone doesn't show up, click <b>Check for devices</b>: it opens PocketDeck on every phone on USB again.</p>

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
    {status.paired.length === 0 ? "No phones yet: plug one in with USB debugging on, then click Check for devices if it doesn't appear" : "Plug in another phone to add it"}
  </div>
</div>

{#if status.adb_fetching}
  <p class="muted small">Getting USB support: downloading adb from Google (about 16 MB). This happens once.</p>
{:else if status.phones.length}
  <p class="muted small">On USB now: {status.phones.join(", ")}</p>
{:else if status.adb_error}
  <p class="error small">{status.adb_error}</p>
{:else}
  <p class="muted small">No phone on USB. Check the cable, and that USB debugging is on (and the phone allowed this computer).</p>
{/if}
{#if status.adb_downloaded}
  <p class="muted small">USB uses Google's Android Platform Tools (adb), which PocketDeck downloaded for you. Google's terms: developer.android.com/studio/terms</p>
{/if}

<style>
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    max-width: 920px;
  }
  .head h1 {
    margin-bottom: 8px;
  }
  .intro {
    margin: 0 0 22px;
    max-width: 760px;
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
