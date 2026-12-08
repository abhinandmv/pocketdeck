<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import type { Status } from "./status";

  let { status }: { status: Status } = $props();

  let qr = $state<string | null>(null);
  let qrError = $state<string | null>(null);
  let pairedWhenShown = 0;
  let version = $state<string | null>(null);
  $effect(() => {
    invoke<string>("app_version").then((v) => (version = v));
  });
  let atLogin = $state<boolean | null>(null);
  let inMenuBar = $state<boolean | null>(null);
  let loginError = $state<string | null>(null);

  $effect(() => {
    invoke<boolean>("menu_bar_icon").then((on) => (inMenuBar = on));
    invoke<boolean>("start_at_login").then(
      (on) => (atLogin = on),
      (e) => (loginError = String(e)),
    );
  });

  async function toggleMenuBar() {
    loginError = null;
    try {
      await invoke("set_menu_bar_icon", { on: !inMenuBar });
      inMenuBar = !inMenuBar;
    } catch (e) {
      loginError = String(e);
    }
  }

  async function toggleLogin() {
    loginError = null;
    try {
      await invoke("set_start_at_login", { on: !atLogin });
      atLogin = !atLogin;
    } catch (e) {
      loginError = String(e);
    }
  }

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
  <h2>Running in the background</h2>
  {#if loginError}<p class="error">{loginError}</p>{/if}
  <label>
    <input type="checkbox" checked={atLogin ?? false} disabled={atLogin === null} onchange={toggleLogin} />
    Start at login
  </label>
  <label>
    <input type="checkbox" checked={inMenuBar ?? false} disabled={inMenuBar === null} onchange={toggleMenuBar} />
    Show in the menu bar
  </label>
  <p class="muted">
    Closing this window keeps PocketDeck running, so your phones stay connected; it lives in the menu bar (the tray on Windows). Use
    <b>Quit PocketDeck</b> there to stop it. Started at login, it opens without this window. With the menu-bar icon hidden, open
    PocketDeck again (Applications, Spotlight or the Dock) to bring this window back.
  </p>
</section>

<section>
  <h2>About</h2>
  <p class="muted">PocketDeck {version ?? "…"}</p>
</section>

<section>
  <!-- Folded away: opened only when there's something to look at. -->
  <details class="problems-box">
    <summary>
      <h2>Recent problems</h2>
      <span class="count" class:none={status.errors.length === 0}>{status.errors.length === 0 ? "Nothing lately" : status.errors.length}</span>
      <svg class="chevron" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg>
    </summary>
    {#if status.errors.length === 0}
      <p class="muted">Nothing has gone wrong lately. Keys that fail are listed here.</p>
    {:else}
      <ul class="problems">
        {#each status.errors.toReversed() as e}
          <li><span class="muted">{new Date(e.at * 1000).toLocaleTimeString()}</span> <b>{e.key}</b> {e.error}</li>
        {/each}
      </ul>
    {/if}
  </details>
</section>

<style>
  label {
    display: block;
    margin: 0.3rem 0;
  }
  .qr {
    background: white;
    display: inline-block;
    padding: 0.5rem;
    margin: 0.75rem 0 0.5rem;
  }
  .problems-box summary {
    display: flex;
    align-items: center;
    gap: 10px;
    cursor: pointer;
    list-style: none;
  }
  .problems-box summary::-webkit-details-marker {
    display: none;
  }
  .problems-box h2 {
    margin: 0;
  }
  .count {
    font-size: 12px;
    font-weight: 600;
    padding: 2px 9px;
    border-radius: 999px;
    background: #4a2326;
    color: var(--danger);
  }
  .count.none {
    background: var(--surface-2);
    color: var(--muted);
  }
  .chevron {
    margin-left: auto;
    color: var(--muted);
    transition: transform 120ms;
  }
  .problems-box[open] .chevron {
    transform: rotate(180deg);
  }
  .problems-box[open] summary {
    margin-bottom: 12px;
  }
  .problems {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .problems li {
    padding: 0.3rem 0;
  }
</style>
