<script lang="ts">
  import { convertFileSrc, invoke } from "@tauri-apps/api/core";

  type Item = { name: string; path: string; size: number; video: boolean };
  /** What the phone last reported: its library item names and its Ambient selection. */
  let { deckId, report }: { deckId: string; report: { have: string[]; selected: string[] } | undefined } = $props();

  let library = $state<Item[]>([]);
  let ticked = $state<Set<string>>(new Set());
  /** True once the ticks differ from what the phone reported (so a new report doesn't wipe them). */
  let dirty = $state(false);
  let busy = $state(false);
  let note = $state<{ text: string; error?: boolean } | null>(null);

  $effect(() => {
    invoke<Item[]>("library_items").then((items) => (library = items));
  });

  // Follow the phone until the user starts changing ticks here.
  $effect(() => {
    if (report && !dirty) ticked = new Set(report.selected);
  });

  const onPhoneOnly = $derived((report?.have ?? []).filter((n) => !library.some((i) => i.name === n)));
  const missing = $derived([...ticked].filter((n) => !(report?.have ?? []).includes(n)).length);

  function toggle(name: string) {
    const next = new Set(ticked);
    next.has(name) ? next.delete(name) : next.add(name);
    ticked = next;
    dirty = true;
  }

  async function apply() {
    busy = true;
    note = { text: missing ? `Sending ${missing} missing…` : "Updating the phone…" };
    try {
      const sent = await invoke<number>("set_ambient", { deckId, names: [...ticked] });
      note = { text: `${sent ? `Sent ${sent} new to the phone. ` : ""}Showing ${ticked.size}.` };
      dirty = false;
    } catch (e) {
      note = { text: String(e), error: true };
    } finally {
      busy = false;
    }
  }
</script>

<div class="picker">
  {#if !report}
    <p class="muted">Waiting for the phone to report its media…</p>
  {:else}
    <p class="muted">Tick what this phone's Ambient shows. Items it doesn't have yet are sent once; unticking never deletes anything on the phone.</p>
    <div class="grid">
      {#each library as item (item.name)}
        <button class="tile" class:on={ticked.has(item.name)} onclick={() => toggle(item.name)} aria-pressed={ticked.has(item.name)} aria-label={`${item.video ? "Video" : "Picture"}${report.have.includes(item.name) ? ", on the phone" : ""}`}>
          {#if item.video}
            <video src={convertFileSrc(item.path)} preload="metadata" muted></video>
          {:else}
            <img src={convertFileSrc(item.path)} alt="" loading="lazy" />
          {/if}
          {#if ticked.has(item.name)}<span class="badge tick" aria-hidden="true">✓</span>{/if}
          {#if report.have.includes(item.name)}<span class="badge here">on phone</span>{/if}
        </button>
      {/each}
      {#each onPhoneOnly as name (name)}
        <button class="tile phone-only" class:on={ticked.has(name)} onclick={() => toggle(name)} aria-pressed={ticked.has(name)} aria-label="Item only on the phone">
          <span>Only on<br />the phone</span>
          {#if ticked.has(name)}<span class="badge tick" aria-hidden="true">✓</span>{/if}
        </button>
      {/each}
    </div>
    {#if library.length === 0 && onPhoneOnly.length === 0}
      <p class="muted">Nothing yet: add media to the Media library below, or on the phone.</p>
    {/if}
    <div class="actions">
      <button class="primary" onclick={apply} disabled={busy || !dirty}>Show on phone</button>
      {#if dirty && missing}<span class="muted">{missing} to send</span>{/if}
    </div>
    {#if note}<p class:error={note.error} class="note">{note.text}</p>{/if}
  {/if}
</div>

<style>
  .picker {
    padding: 0.25rem 0 0.75rem 1.2rem;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(88px, 1fr));
    gap: 8px;
    max-width: 700px;
  }
  .tile {
    position: relative;
    padding: 0;
    aspect-ratio: 1;
    border-radius: 8px;
    overflow: hidden;
    border: 2px solid #333;
    opacity: 0.5;
  }
  .tile.on {
    border-color: #3ddc84;
    opacity: 1;
  }
  .tile img,
  .tile video {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .phone-only {
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 0.75rem;
    color: #9a9a9a;
  }
  .badge {
    position: absolute;
    font-size: 10px;
    color: white;
    background: rgba(0, 0, 0, 0.6);
    border-radius: 999px;
    padding: 1px 6px;
  }
  .tick {
    top: 4px;
    left: 4px;
    background: #3ddc84;
    color: #0b0b0f;
  }
  .here {
    bottom: 4px;
    right: 4px;
  }
  .actions {
    display: flex;
    gap: 0.75rem;
    align-items: center;
    margin-top: 0.6rem;
  }
  .primary {
    border-color: #3ddc84;
  }
  .note {
    font-size: 0.85rem;
  }
</style>
