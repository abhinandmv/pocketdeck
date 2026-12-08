<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import type { Status } from "./status";

  let { status }: { status: Status } = $props();

  let qr = $state<string | null>(null);
  let qrError = $state<string | null>(null);
  let pairedWhenShown = 0;

  // A new pairing means the QR code was used; it's single-use, so hide it.
  $effect(() => {
    if (qr && status.paired.length > pairedWhenShown) qr = null;
  });

  async function toggleWifi() {
    qr = null;
    await invoke("set_wifi", { on: !status.wifi_on }).catch(() => {}); // the error shows via status
  }

  async function showQr() {
    qrError = null;
    try {
      pairedWhenShown = status.paired.length;
      qr = await invoke<string>("wifi_pairing_qr");
    } catch (e) {
      qrError = String(e);
    }
  }
</script>

<h1>Settings</h1>

<section>
  <h2>Wi-Fi and pairing</h2>
  {#if status.wifi_error}<p class="error">{status.wifi_error}</p>{/if}
  <label>
    <input type="checkbox" checked={status.wifi_on} onchange={toggleWifi} />
    Let phones connect over Wi-Fi
  </label>
  <p class="muted">A phone paired over USB moves to Wi-Fi by itself when you unplug it. Traffic is encrypted.</p>
  {#if status.wifi_on}
    {#if qrError}<p class="error">{qrError}</p>{/if}
    {#if qr}
      <div class="qr">{@html qr}</div>
      <p class="muted">On the phone, open ⚙ → <b>Pair with a computer over Wi-Fi</b> and scan this. It works once, for 2 minutes.</p>
      <button onclick={() => (qr = null)}>Hide</button>
    {:else}
      <button onclick={showQr}>Pair a phone over Wi-Fi</button>
    {/if}
  {/if}
</section>

<section>
  <h2>Recent problems</h2>
  {#if status.errors.length === 0}
    <p class="muted">Nothing has gone wrong lately. Keys that fail are listed here.</p>
  {:else}
    <ul class="problems">
      {#each status.errors.toReversed() as e}
        <li><span class="muted">{new Date(e.at * 1000).toLocaleTimeString()}</span> <b>{e.key}</b> {e.error}</li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .qr {
    background: white;
    display: inline-block;
    padding: 0.5rem;
    margin: 0.75rem 0 0.5rem;
  }
  .problems {
    list-style: none;
    padding: 0;
  }
  .problems li {
    padding: 0.3rem 0;
  }
</style>
