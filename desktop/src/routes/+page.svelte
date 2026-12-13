<script lang="ts">
  import "@fontsource-variable/inter";
  import "@fontsource/space-grotesk/600.css";
  import "@fontsource/space-grotesk/700.css";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import PagesEditor from "$lib/PagesEditor.svelte";
  import MediaLibrary from "$lib/MediaLibrary.svelte";
  import PhonesPage from "$lib/PhonesPage.svelte";
  import PhonePage from "$lib/PhonePage.svelte";
  import SettingsPage from "$lib/SettingsPage.svelte";
  import AmbientPage from "$lib/AmbientPage.svelte";
  import PermissionGuide from "$lib/PermissionGuide.svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { linkOf, linkText, PERMISSION_TEXT, phoneUpdate, type Status } from "$lib/status";

  type View =
    | { page: "phones" }
    | { page: "phone"; deckId: string }
    | { page: "keys" }
    | { page: "library"; phone?: string }
    | { page: "ambient" }
    | { page: "settings" };

  // Line icons (24×24 paths), drawn with currentColor.
  const NAV = [
    { page: "phones", label: "Phones", d: "M7 2h10a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zM11 18h2" },
    { page: "keys", label: "Keys", d: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z" },
    { page: "library", label: "Media library", d: "M4 5h16v14H4zM4 15l4-4 4 4 3-3 5 5" },
    { page: "ambient", label: "Ambient", d: "M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z" },
    { page: "settings", label: "Settings", d: "M4 7h10M18 7h2M4 17h4M12 17h8M14 5v4M8 15v4" },
  ] as const;

  /** This page also runs in the floating guide card's window (permissions.rs), as just the card. */
  const isGuide = getCurrentWindow().label === "guide";
  let status = $state<Status | null>(null);
  /** Start over takes a moment before PocketDeck restarts: one click is enough. */
  let startingOver = $state(false);
  let view = $state<View>({ page: "phones" });

  $effect(() => {
    const stop = listen<Status>("status", (e) => (status = e.payload));
    invoke<Status>("status").then((s) => (status ??= s));
    return () => stop.then((f) => f());
  });

  /** The newest phone app any paired phone could update to (the Phones item shows it). */
  const phoneBadge = $derived(status?.paired.map((d) => status && phoneUpdate(status, d.id)).find(Boolean));

  /** A phone's page belongs under Phones in the sidebar. */
  const section = $derived(view.page === "phone" ? "phones" : view.page);
  /** The phone pinned at the bottom of the sidebar: the first connected one, else the first paired. */
  const pinned = $derived(status?.paired.find((d) => status && linkOf(status, d.id)) ?? status?.paired[0]);
</script>

{#if isGuide}
  <PermissionGuide />
{:else}
{#if status?.permissions.problem}
  {@const text = PERMISSION_TEXT[status.permissions.problem]}
  <div class="scrim">
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="perm-title">
      <h2 id="perm-title">Allow {text.name} again</h2>
      <p>PocketDeck was updated, and macOS still remembers the old version, so it won't let PocketDeck {text.for}, even if System Settings shows it switched on.</p>
      <p class="muted"><b>Start over</b> clears the old permission. macOS then asks you to allow it once more.</p>
      <div class="dialog-buttons">
        <button class="primary" disabled={startingOver} onclick={() => ((startingOver = true), invoke("start_over_permissions").catch(() => (startingOver = false)))}>
          {startingOver ? "Starting over…" : "Start over"}
        </button>
        <button onclick={() => invoke("dismiss_permission")}>Not now</button>
      </div>
    </div>
  </div>
{/if}

<div class="app">
  <nav aria-label="PocketDeck">
    <div class="brand">
      <svg width="28" height="28" viewBox="0 0 30 30" aria-hidden="true">
        <rect x="1" y="1" width="13" height="13" rx="3.5" fill="#3DDC84" />
        <rect x="16" y="1" width="13" height="13" rx="3.5" fill="#4F8CFF" />
        <rect x="1" y="16" width="13" height="13" rx="3.5" fill="#F5B544" />
        <rect x="16" y="16" width="13" height="13" rx="3.5" fill="#E8EAEE" />
      </svg>
      PocketDeck
    </div>
    {#each NAV as item}
      <button class="nav" class:active={section === item.page} aria-current={section === item.page ? "page" : undefined} onclick={() => (view = { page: item.page })}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={item.d} /></svg>
        {item.label}
        {#if item.page === "settings" && status?.updates.available}<span class="badge">{status.updates.available} ↑</span>{/if}
        {#if item.page === "phones" && phoneBadge}<span class="badge">{phoneBadge} ↑</span>{/if}
      </button>
    {/each}
    {#if status && pinned}
      {@const link = linkOf(status, pinned.id)}
      <button class="pinned" onclick={() => (view = { page: "phone", deckId: pinned.id })}>
        <span class="dot" class:on={link}></span>
        <span><span class="pinned-name">{pinned.name}</span><span class="muted small">{linkText(link)}</span></span>
      </button>
    {/if}
  </nav>

  <main>
    {#if status}
      {#each [status.server_error, status.adb_error] as error}
        {#if error}<p class="error banner">{error}</p>{/if}
      {/each}

      {#if view.page === "phones"}
        <PhonesPage {status} onopen={(deckId) => (view = { page: "phone", deckId })} />
      {:else if view.page === "phone"}
        <PhonePage {status} deckId={view.deckId} onback={() => (view = { page: "phones" })} onchoose={(phone) => (view = { page: "library", phone })} />
      {:else if view.page === "keys"}
        <h1>Keys</h1>
        <PagesEditor />
      {:else if view.page === "library"}
        <h1>Media library</h1>
        {#key view.phone}<MediaLibrary {status} phone={view.phone} />{/key}
      {:else if view.page === "ambient"}
        <AmbientPage {status} />
      {:else}
        <SettingsPage {status} />
      {/if}
    {/if}
  </main>
</div>

{/if}

<style>
  /* The redesign's tokens: graphite surfaces, one green accent, Space Grotesk headings, Inter text. */
  :root {
    --bg: #0b0d10;
    --panel: #0e1014;
    --surface: #13161b;
    --surface-2: #1a1e25;
    --line: #1e232b;
    --line-2: #2b313b;
    --text: #e8eaee;
    --muted: #9aa1ad;
    --accent: #3ddc84;
    --on-accent: #062b16;
    --danger: #ff8a80;
    font-family: "Inter Variable", Inter, system-ui, sans-serif;
    color: var(--text);
    background: var(--bg);
    font-size: 14px;
  }
  :global(body) {
    margin: 0;
  }
  .app {
    display: grid;
    grid-template-columns: 236px 1fr;
    height: 100vh;
  }
  nav {
    background: var(--panel);
    border-right: 1px solid var(--line);
    padding: 20px 14px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 10px 22px;
    font-family: "Space Grotesk", sans-serif;
    font-weight: 700;
    font-size: 19px;
  }
  .nav {
    display: flex;
    gap: 12px;
    align-items: center;
    height: 42px;
    padding: 0 12px;
    text-align: left;
    border: none;
    border-radius: 10px;
    background: transparent;
    color: #aeb4bf;
    font-weight: 500;
  }
  .nav:hover {
    background: #181c22;
  }
  .nav.active {
    background: #1c2129;
    color: #fff;
  }
  .badge {
    margin-left: auto;
    font-size: 11px;
    font-weight: 600;
    color: var(--accent);
  }
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 10;
    display: grid;
    place-items: center;
    background: rgba(0, 0, 0, 0.6);
  }
  .dialog {
    width: min(480px, calc(100vw - 48px));
    padding: 24px;
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--line-2);
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.6);
  }
  .dialog p {
    line-height: 1.5;
  }
  .dialog-buttons {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
    margin-top: 18px;
  }
  .pinned {
    margin-top: auto;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px;
    border: none;
    border-radius: 12px;
    background: var(--surface);
    text-align: left;
  }
  .pinned > span:last-child {
    display: flex;
    flex-direction: column;
  }
  .pinned-name {
    font-weight: 600;
    font-size: 13px;
  }
  main {
    overflow-y: auto;
    padding: 32px 40px;
  }
  .banner {
    margin-top: 0;
  }

  /* Shared by every page. */
  :global(h1) {
    font-family: "Space Grotesk", sans-serif;
    font-size: 30px;
    font-weight: 700;
    margin: 0 0 20px;
  }
  :global(h2) {
    font-family: "Space Grotesk", sans-serif;
    font-size: 18px;
    font-weight: 600;
    margin: 0 0 12px;
  }
  :global(h3) {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.8px;
  }
  :global(main section) {
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: 16px;
    padding: 20px 22px;
    margin-bottom: 16px;
    max-width: 920px;
  }
  :global(.muted) {
    color: var(--muted);
  }
  :global(.small) {
    font-size: 12px;
  }
  :global(.error) {
    color: var(--danger);
  }
  :global(.danger) {
    color: var(--danger);
  }
  :global(button) {
    font-family: inherit;
    font-size: 14px;
    font-weight: 500;
    background: var(--surface-2);
    color: var(--text);
    border: 1px solid var(--line-2);
    border-radius: 10px;
    padding: 8px 14px;
    cursor: pointer;
    transition: filter 80ms, background 80ms;
  }
  :global(button:hover:not(:disabled)) {
    filter: brightness(1.12);
  }
  :global(button:disabled) {
    opacity: 0.5;
    cursor: default;
  }
  :global(button.primary) {
    background: var(--accent);
    color: var(--on-accent);
    border-color: var(--accent);
    font-weight: 600;
  }
  :global(button.danger) {
    background: transparent;
    border-color: #4a2326;
  }
  :global(input:not([type="checkbox"]):not([type="color"]):not([type="file"]):not([type="range"]), select, textarea) {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--line-2);
    border-radius: 9px;
    padding: 8px 11px;
  }
  :global(input:focus-visible, select:focus-visible, button:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  /* Checkboxes are drawn as switches. */
  :global(input[type="checkbox"]) {
    appearance: none;
    width: 38px;
    height: 22px;
    border-radius: 999px;
    background: var(--line-2);
    position: relative;
    cursor: pointer;
    vertical-align: middle;
    margin: 0 10px 0 0;
    transition: background 100ms;
    flex: none;
  }
  :global(input[type="checkbox"]::after) {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    transition: left 100ms;
  }
  :global(input[type="checkbox"]:checked) {
    background: var(--accent);
  }
  :global(input[type="checkbox"]:checked::after) {
    left: 19px;
  }
  :global(.dot) {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #555;
    flex: none;
  }
  :global(.dot.on) {
    background: var(--accent);
    box-shadow: 0 0 0 4px rgba(61, 220, 132, 0.18);
  }
  /* A choice in a row of options (Show mode, Auto / Keys only, …). */
  :global(.choice.on) {
    background: var(--accent);
    color: var(--on-accent);
    border-color: var(--accent);
    font-weight: 600;
  }
</style>
