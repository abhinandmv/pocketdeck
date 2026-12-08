<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import PagesEditor from "$lib/PagesEditor.svelte";
  import MediaLibrary from "$lib/MediaLibrary.svelte";
  import PhonesPage from "$lib/PhonesPage.svelte";
  import PhonePage from "$lib/PhonePage.svelte";
  import SettingsPage from "$lib/SettingsPage.svelte";
  import AmbientPage from "$lib/AmbientPage.svelte";
  import type { Status } from "$lib/status";

  type View = { page: "phones" } | { page: "phone"; deckId: string } | { page: "keys" } | { page: "library"; phone?: string } | { page: "ambient" } | { page: "settings" };

  const NAV = [
    { page: "phones", label: "Phones", icon: "📱" },
    { page: "keys", label: "Keys", icon: "⌨️" },
    { page: "library", label: "Media library", icon: "🖼️" },
    { page: "ambient", label: "Ambient", icon: "🌙" },
    { page: "settings", label: "Settings", icon: "⚙️" },
  ] as const;

  let status = $state<Status | null>(null);
  let view = $state<View>({ page: "phones" });

  $effect(() => {
    const stop = listen<Status>("status", (e) => (status = e.payload));
    invoke<Status>("status").then((s) => (status ??= s));
    return () => stop.then((f) => f());
  });

  /** A phone's page belongs under Phones in the sidebar. */
  const section = $derived(view.page === "phone" ? "phones" : view.page);
</script>

<div class="app">
  <nav aria-label="PocketDeck">
    <div class="brand">PocketDeck</div>
    {#each NAV as item}
      <button class="nav" class:active={section === item.page} aria-current={section === item.page ? "page" : undefined} onclick={() => (view = { page: item.page })}>
        <span aria-hidden="true">{item.icon}</span>
        {item.label}
      </button>
    {/each}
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

<style>
  :root {
    font-family: system-ui, sans-serif;
    color: #e8e8e8;
    background: #141414;
  }
  :global(body) {
    margin: 0;
  }
  .app {
    display: grid;
    grid-template-columns: 200px 1fr;
    height: 100vh;
  }
  nav {
    background: #0f0f10;
    border-right: 1px solid #262626;
    padding: 1rem 0.6rem;
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }
  .brand {
    font-weight: 700;
    padding: 0.2rem 0.6rem 1rem;
  }
  .nav {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    text-align: left;
    border: none;
    background: transparent;
    padding: 0.5rem 0.6rem;
  }
  .nav:hover {
    background: #1d1d1f;
  }
  .nav.active {
    background: #232326;
    font-weight: 600;
  }
  main {
    overflow-y: auto;
    padding: 1.5rem 2rem;
  }
  .banner {
    margin-top: 0;
  }
  :global(h1) {
    font-size: 1.4rem;
    margin: 0 0 1rem;
  }
  :global(h2) {
    font-size: 1rem;
    margin-top: 1.5rem;
  }
  :global(.muted) {
    color: #9a9a9a;
  }
  :global(.error) {
    color: #ff6b6b;
  }
  :global(.danger) {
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
  :global(.dot) {
    width: 0.6rem;
    height: 0.6rem;
    border-radius: 50%;
    background: #555;
    flex: none;
  }
  :global(.dot.on) {
    background: #3ddc84;
  }
</style>
