<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";

  type Status = {
    decks: number;
    phones: string[];
    adb_error: string | null;
    server_error: string | null;
  };

  let status = $state<Status | null>(null);

  $effect(() => {
    const stop = listen<Status>("status", (e) => (status = e.payload));
    invoke<Status>("status").then((s) => (status ??= s));
    return () => stop.then((f) => f());
  });
</script>

<main>
  <h1>PocketDeck</h1>

  {#if status}
    {#if status.server_error}
      <p class="error">{status.server_error}</p>
    {/if}
    {#if status.adb_error}
      <p class="error">{status.adb_error}</p>
    {/if}

    <p class="big">
      {status.decks === 0 ? "No Deck connected" : `${status.decks} Deck${status.decks > 1 ? "s" : ""} connected over USB`}
    </p>

    {#if status.phones.length}
      <p>Phones on USB: {status.phones.join(", ")}</p>
    {:else if !status.adb_error}
      <p>Plug in a phone with USB debugging on. The Deck app opens by itself.</p>
    {/if}
  {/if}
</main>

<style>
  :root {
    font-family: system-ui, sans-serif;
    color: #e8e8e8;
    background: #141414;
  }
  main {
    padding: 2rem;
  }
  .big {
    font-size: 1.4rem;
  }
  .error {
    color: #ff6b6b;
  }
</style>
