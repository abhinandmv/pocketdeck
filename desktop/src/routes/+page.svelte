<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import PagesEditor from "$lib/PagesEditor.svelte";
  import MediaLibrary from "$lib/MediaLibrary.svelte";
  import { open } from "@tauri-apps/plugin-dialog";

  type Link = "usb" | "wifi";
  type Status = {
    paired: { id: string; name: string }[];
    connected: { deck: string; link: Link }[];
    phones: string[];
    wifi_on: boolean;
    wifi_error: string | null;
    adb_error: string | null;
    server_error: string | null;
    errors: { at: number; key: string; error: string }[];
  };

  let status = $state<Status | null>(null);
  let qr = $state<string | null>(null);
  let qrError = $state<string | null>(null);

  $effect(() => {
    const stop = listen<Status>("status", (e) => {
      // A new pairing means the QR code was used; it's single-use, so hide it.
      if (qr && status && e.payload.paired.length > status.paired.length) qr = null;
      status = e.payload;
    });
    invoke<Status>("status").then((s) => (status ??= s));
    return () => stop.then((f) => f());
  });

  function linkOf(id: string): Link | undefined {
    const links = status?.connected.filter((c) => c.deck === id).map((c) => c.link) ?? [];
    return links.includes("usb") ? "usb" : links[0];
  }

  /** Per phone: what's happening with its Ambient media, shown on its row. */
  let mediaNote = $state<Record<string, { text: string; error?: boolean }>>({});

  async function sendMedia(deckId: string) {
    const picked = await open({
      multiple: true,
      directory: false,
      filters: [{ name: "Pictures and videos", extensions: ["jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp", "mp4", "webm", "mkv", "3gp", "mov", "m4v"] }],
    });
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
    if (!paths.length) return;
    mediaNote[deckId] = { text: `Sending ${paths.length}…` };
    try {
      const sent = await invoke<number>("send_media", { deckId, paths });
      mediaNote[deckId] = { text: `Sent ${sent}: now the phone's Ambient media` };
    } catch (e) {
      mediaNote[deckId] = { text: String(e), error: true };
    }
  }

  async function toggleWifi() {
    qr = null;
    await invoke("set_wifi", { on: !status?.wifi_on }).catch(() => {}); // error shows via status
  }

  async function showQr() {
    qrError = null;
    try {
      qr = await invoke<string>("wifi_pairing_qr");
    } catch (e) {
      qrError = String(e);
    }
  }
</script>

<main>
  <h1>PocketDeck</h1>

  {#if status}
    {#each [status.server_error, status.adb_error, status.wifi_error, qrError] as error}
      {#if error}<p class="error">{error}</p>{/if}
    {/each}

    <section>
      <h2>Phones</h2>
      {#if status.paired.length === 0}
        <p>No phones paired yet. Plug one in with USB debugging on, or pair over Wi-Fi.</p>
      {/if}
      <ul>
        {#each status.paired as deck (deck.id)}
          {@const link = linkOf(deck.id)}
          <li>
            <span class="dot" class:on={link}></span>
            <span class="name">{deck.name}</span>
            <span class="muted">{link === "usb" ? "Connected over USB" : link === "wifi" ? "Connected over Wi-Fi" : "Not connected"}</span>
            {#if link}
              <button onclick={() => sendMedia(deck.id)} disabled={mediaNote[deck.id]?.text.startsWith("Sending")}>Send Ambient media…</button>
            {/if}
            <button onclick={() => invoke("forget", { deckId: deck.id })}>Forget</button>
          </li>
          {#if mediaNote[deck.id]}
            <li class="note" class:error={mediaNote[deck.id].error}>{mediaNote[deck.id].text}</li>
          {/if}
        {/each}
      </ul>
      {#if status.phones.length}
        <p class="muted">On USB now: {status.phones.join(", ")}</p>
      {/if}
    </section>

    <PagesEditor />

    <MediaLibrary />

    {#if status.errors.length}
      <section>
        <h2>Recent problems</h2>
        <ul>
          {#each status.errors.toReversed() as e}
            <li><span class="muted">{new Date(e.at * 1000).toLocaleTimeString()}</span> <b>{e.key}</b> {e.error}</li>
          {/each}
        </ul>
      </section>
    {/if}

    <section>
      <h2>Wi-Fi</h2>
      <label>
        <input type="checkbox" checked={status.wifi_on} onchange={toggleWifi} />
        Let phones connect over Wi-Fi
      </label>
      {#if status.wifi_on}
        {#if qr}
          <div class="qr">{@html qr}</div>
          <p class="muted">On the phone, tap <b>Pair over Wi-Fi</b> and scan this. It works once, for 2 minutes.</p>
          <button onclick={() => (qr = null)}>Hide</button>
        {:else}
          <button onclick={showQr}>Pair a phone over Wi-Fi</button>
        {/if}
      {/if}
    </section>
  {/if}
</main>

<style>
  :root {
    font-family: system-ui, sans-serif;
    color: #e8e8e8;
    background: #141414;
  }
  main {
    padding: 1.5rem 2rem;
  }
  h2 {
    font-size: 1rem;
    margin-top: 1.5rem;
  }
  ul {
    list-style: none;
    padding: 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    padding: 0.4rem 0;
  }
  .name {
    font-weight: 600;
  }
  :global(.muted) {
    color: #9a9a9a;
  }
  li button:first-of-type {
    margin-left: auto;
  }
  li.note {
    padding: 0 0 0.4rem 1.2rem;
    font-size: 0.85rem;
    color: #9a9a9a;
  }
  .dot {
    width: 0.6rem;
    height: 0.6rem;
    border-radius: 50%;
    background: #555;
  }
  .dot.on {
    background: #3ddc84;
  }
  .qr {
    background: white;
    display: inline-block;
    padding: 0.5rem;
    margin-top: 0.75rem;
  }
  :global(.error) {
    color: #ff6b6b;
  }
  :global(button) {
    background: #2a2a2a;
    color: inherit;
    border: 1px solid #444;
    border-radius: 6px;
    padding: 0.35rem 0.8rem;
    cursor: pointer;
  }
</style>
