<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  // The floating guide card (its own small window, above System Settings) after Start over. It
  // closes by itself once PocketDeck is switched on (permissions.rs).

  /** Long enough for the trip to System Settings and back; then it offers more help. */
  const STALE_AFTER = 12_000;
  let stale = $state(false);
  let startingOver = $state(false);
  $effect(() => {
    const t = setTimeout(() => (stale = true), STALE_AFTER);
    return () => clearTimeout(t);
  });

  async function startOver() {
    startingOver = true;
    stale = false;
    await invoke("start_over_permissions").catch(() => {});
    startingOver = false;
    setTimeout(() => (stale = true), STALE_AFTER);
  }
</script>

<div class="card" data-tauri-drag-region>
  <button class="close" aria-label="Close" onclick={() => invoke("close_permission_guide")}>×</button>
  <h2 data-tauri-drag-region>One step left</h2>
  <ol>
    <li>macOS opened System Settings on the right list.</li>
    <li>Turn <b>PocketDeck</b> on in that list.</li>
    <li>Come back. This card notices by itself.</li>
  </ol>
  {#if stale}
    <p class="muted small">Already on, but nothing happens?</p>
    <div class="buttons">
      <button disabled={startingOver} onclick={startOver}>{startingOver ? "Starting over…" : "Start over"}</button>
      <button onclick={() => invoke("relaunch")}>Relaunch to apply</button>
    </div>
  {/if}
</div>

<style>
  .card {
    position: fixed;
    inset: 0;
    padding: 16px 18px;
    background: var(--surface);
    border: 1px solid var(--line-2);
    box-sizing: border-box;
    overflow: hidden;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 16px;
  }
  ol {
    margin: 0;
    padding-left: 18px;
    line-height: 1.6;
    font-size: 13px;
  }
  .close {
    position: absolute;
    top: 8px;
    right: 8px;
    border: none;
    background: transparent;
    color: var(--muted);
    font-size: 18px;
    padding: 2px 8px;
  }
  .buttons {
    display: flex;
    gap: 8px;
    margin-top: 6px;
  }
  .muted.small {
    margin: 10px 0 0;
  }
</style>
