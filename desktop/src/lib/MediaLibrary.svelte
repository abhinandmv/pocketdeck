<script lang="ts">
  import { convertFileSrc, invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";

  type Item = { name: string; path: string; size: number; video: boolean };
  type AddReport = { added: number; duplicates: number; problems: string[] };

  const EXTENSIONS = ["jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp", "mp4", "webm", "mkv", "3gp", "mov", "m4v"];

  let items = $state<Item[]>([]);
  let busy = $state(false);
  let note = $state<{ text: string; error?: boolean } | null>(null);
  /** The item waiting for "Delete?" to be answered (asked in the window, above the grid). */
  let deleting = $state<Item | null>(null);

  const total = $derived(items.reduce((sum, i) => sum + i.size, 0));

  $effect(() => {
    refresh();
  });

  async function refresh() {
    items = await invoke<Item[]>("library_items");
  }

  function size(bytes: number) {
    const mb = bytes / (1024 * 1024);
    return mb < 10 ? `${mb.toFixed(1)} MB` : `${Math.round(mb)} MB`;
  }

  async function add() {
    const picked = await open({ multiple: true, directory: false, filters: [{ name: "Pictures and videos", extensions: EXTENSIONS }] });
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
    if (!paths.length) return;
    busy = true;
    note = { text: `Adding ${paths.length}…` };
    try {
      const r = await invoke<AddReport>("library_add", { paths });
      const parts = [`Added ${r.added}`];
      if (r.duplicates) parts.push(`${r.duplicates} already here`);
      note = { text: [parts.join(", "), ...r.problems].join(". "), error: r.problems.length > 0 };
    } catch (e) {
      note = { text: String(e), error: true };
    } finally {
      busy = false;
      await refresh();
    }
  }

  async function remove(item: Item) {
    deleting = null;
    try {
      await invoke("library_delete", { name: item.name });
      note = null;
    } catch (e) {
      note = { text: String(e), error: true };
    }
    await refresh();
  }
</script>

<section>
  <div class="bar">
    <button onclick={add} disabled={busy}>Add pictures or videos…</button>
    <span class="muted">
      {items.length === 0 ? "Empty: add media here to put it on any phone later" : `${items.length} items · ${size(total)} on this computer`}
    </span>
  </div>
  {#if note}<p class:error={note.error} class="note">{note.text}</p>{/if}
  {#if deleting}
    {@const item = deleting}
    <p class="confirm">
      Delete this {item.video ? "video" : "picture"} ({size(item.size)}) from PocketDeck's library? Phones that already have it keep their copy.
      <button class="danger" onclick={() => remove(item)}>Delete</button>
      <button onclick={() => (deleting = null)}>Cancel</button>
    </p>
  {/if}

  {#if items.length}
    <div class="grid">
      {#each items as item (item.name)}
        <figure>
          {#if item.video}
            <!-- The first frame is enough for a thumbnail; nothing plays. -->
            <video src={convertFileSrc(item.path)} preload="metadata" muted></video>
            <span class="badge play" aria-hidden="true">▶</span>
          {:else}
            <img src={convertFileSrc(item.path)} alt="" loading="lazy" />
          {/if}
          <button class="badge delete" onclick={() => (deleting = item)} aria-label="Delete">✕</button>
          <figcaption class="muted">{size(item.size)}</figcaption>
        </figure>
      {/each}
    </div>
  {/if}
</section>

<style>
  .bar {
    display: flex;
    gap: 0.75rem;
    align-items: center;
  }
  .note {
    font-size: 0.85rem;
  }
  .confirm {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
    background: #1f1f22;
    border: 1px solid #3a2a2a;
    border-radius: 8px;
    padding: 0.5rem 0.75rem;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(96px, 1fr));
    gap: 8px;
    margin-top: 0.75rem;
    max-width: 760px;
  }
  figure {
    position: relative;
    margin: 0;
  }
  img,
  video {
    width: 100%;
    aspect-ratio: 1;
    object-fit: cover;
    border-radius: 8px;
    background: #222;
    display: block;
  }
  figcaption {
    font-size: 0.75rem;
    text-align: center;
  }
  .badge {
    position: absolute;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: rgba(0, 0, 0, 0.6);
    color: white;
    font-size: 11px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: none;
  }
  .play {
    left: 4px;
    bottom: 22px;
  }
  .delete {
    right: 4px;
    top: 4px;
    cursor: pointer;
  }
</style>
