<script lang="ts">
  import { convertFileSrc, invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { untrack } from "svelte";
  import ConfirmButton from "./ConfirmButton.svelte";
  import { linkOf, type Status } from "./status";

  type Item = { name: string; path: string; size: number; video: boolean; thumb: string | null };
  type AddReport = { added: number; duplicates: number; problems: string[]; names: string[] };

  /** `phone`: open filtered to what that phone shows (from its page). */
  let { status, phone }: { status: Status; phone?: string } = $props();

  let items = $state<Item[]>([]);
  let busy = $state(false);
  let note = $state<{ text: string; error?: boolean } | null>(null);
  /** The one item the sidebar is about. */
  let selectedName = $state<string | null>(null);
  /** "all", "none" (shown on no phone), or a phone's ID. */
  let filter = $state(untrack(() => phone ?? "all"));
  /** Phones whose change is on its way, and the last result per phone. */
  let changing = $state<Set<string>>(new Set());
  let phoneNote = $state<Record<string, { text: string; error?: boolean }>>({});

  const total = $derived(items.reduce((sum, i) => sum + i.size, 0));
  const selected = $derived(items.find((i) => i.name === selectedName));
  /** Connected phones that have reported their Ambient. */
  const reporting = $derived(status.paired.filter((d) => linkOf(status, d.id) && status.ambient[d.id]));
  const shownOn = (name: string) => reporting.filter((d) => status.ambient[d.id].selected.includes(name));
  const visible = $derived(
    filter === "all"
      ? items
      : filter === "none"
        ? items.filter((i) => shownOn(i.name).length === 0)
        : items.filter((i) => status.ambient[filter]?.selected.includes(i.name)),
  );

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
    // No type filter: macOS greys out pictures with one; library_add rejects what the phone can't show.
    const picked = await open({ multiple: true, directory: false });
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
    if (!paths.length) return;
    busy = true;
    note = { text: `Adding ${paths.length}…` };
    try {
      const r = await invoke<AddReport>("library_add", { paths });
      const parts = [`Added ${r.added}`];
      if (r.duplicates) parts.push(`${r.duplicates} already here`);
      note = { text: [parts.join(", "), ...r.problems].join(". "), error: r.problems.length > 0 };
      await refresh();
      // Ready to put on phones straight away.
      if (r.names.length) {
        filter = "all";
        selectedName = r.names[r.names.length - 1];
      }
    } catch (e) {
      note = { text: String(e), error: true };
    } finally {
      busy = false;
    }
  }

  /** Sets what a phone shows, sending what it lacks. */
  async function setPhone(deckId: string, names: string[]) {
    changing = new Set([...changing, deckId]);
    phoneNote[deckId] = { text: "Updating…" };
    try {
      const sent = await invoke<number>("set_ambient", { deckId, names });
      phoneNote[deckId] = { text: `${sent ? `Sent ${sent}. ` : ""}Showing ${names.length}.` };
    } catch (e) {
      phoneNote[deckId] = { text: String(e), error: true };
    } finally {
      changing = new Set([...changing].filter((d) => d !== deckId));
    }
  }

  /** Ticked: add it to what the phone shows. Unticked: take it off. */
  function toggle(deckId: string, name: string, show: boolean) {
    const now = status.ambient[deckId]?.selected ?? [];
    setPhone(deckId, show ? [...new Set([...now, name])] : now.filter((n) => n !== name));
  }

  async function remove(item: Item) {
    try {
      await invoke("library_delete", { name: item.name });
      note = null;
      selectedName = null;
    } catch (e) {
      note = { text: String(e), error: true };
    }
    await refresh();
  }
</script>

<div class="page" class:open={!!selected}>
  <section>
    <div class="bar">
      <button onclick={add} disabled={busy}>Add pictures or videos…</button>
      <span class="muted">
        {items.length === 0 ? "Empty: add media here to put it on your phones" : `${items.length} items · ${size(total)} on this computer`}
      </span>
    </div>
    {#if note}<p class:error={note.error} class="note">{note.text}</p>{/if}

    {#if items.length}
      <div class="bar">
        <label>
          Show
          <select bind:value={filter}>
            <option value="all">All</option>
            <option value="none">Not shown on any phone</option>
            {#each status.paired as d (d.id)}
              <option value={d.id}>Shown on {d.name}</option>
            {/each}
          </select>
        </label>
      </div>

      <div class="grid">
        {#each visible as item (item.name)}
          {@const phones = shownOn(item.name).length}
          <button
            class="tile"
            class:on={selectedName === item.name}
            onclick={() => (selectedName = selectedName === item.name ? null : item.name)}
            aria-pressed={selectedName === item.name}
            aria-label={`${item.video ? "Video" : "Picture"}, ${size(item.size)}${phones ? `, shown on ${phones} phone${phones > 1 ? "s" : ""}` : ""}`}
          >
            {#if item.video && item.thumb}
              <img src={convertFileSrc(item.thumb)} alt="" loading="lazy" />
            {:else if item.video}
              <!-- No PC-made thumbnail: let the web view draw a frame (#t=0.1 makes WebKit seek to one). -->
              <video src={`${convertFileSrc(item.path)}#t=0.1`} preload="metadata" muted></video>
            {:else}
              <img src={convertFileSrc(item.path)} alt="" loading="lazy" />
            {/if}
            {#if item.video}<span class="badge play" aria-hidden="true">▶</span>{/if}
            {#if phones}<span class="badge phones" aria-hidden="true">{phones} 📱</span>{/if}
            <span class="badge size" aria-hidden="true">{size(item.size)}</span>
          </button>
        {/each}
      </div>
      {#if visible.length === 0}<p class="muted">Nothing here with this filter.</p>{/if}
    {/if}
  </section>

  {#if selected}
    {@const item = selected}
    <aside aria-label="Selected media">
      {#key item.name}
        <div class="preview">
          {#if item.video && !item.thumb}
            <video src={`${convertFileSrc(item.path)}#t=0.1`} preload="metadata" muted></video>
          {:else}
            <!-- A still for videos (PC-made); pictures and GIFs as they are. -->
            <img src={convertFileSrc(item.video ? item.thumb! : item.path)} alt="" />
          {/if}
        </div>
      {/key}
      <p class="muted small">{item.video ? "Video" : item.name.endsWith(".gif") ? "GIF" : "Picture"} · {size(item.size)}</p>

      <h3>Show on</h3>
      {#each status.paired as d (d.id)}
        {@const report = status.ambient[d.id]}
        {@const shown = report?.selected ?? []}
        <div class="phone">
          <label class:off={!report}>
            <input
              type="checkbox"
              checked={shown.includes(item.name)}
              disabled={!report || changing.has(d.id)}
              onchange={(e) => toggle(d.id, item.name, e.currentTarget.checked)}
            />
            {d.name}
          </label>
          {#if report}
            <button
              class="only"
              disabled={changing.has(d.id) || (shown.length === 1 && shown[0] === item.name)}
              onclick={() => setPhone(d.id, [item.name])}>Show only this</button
            >
          {/if}
          {#if !linkOf(status, d.id)}
            <span class="muted small">Connect to change</span>
          {:else if !report}
            <span class="muted small">Waiting for the phone…</span>
          {:else if phoneNote[d.id]}
            <span class="small" class:error={phoneNote[d.id].error}>{phoneNote[d.id].text}</span>
          {:else}
            <span class="muted small">Showing {shown.length}</span>
          {/if}
        </div>
      {:else}
        <p class="muted small">No phones paired yet.</p>
      {/each}
      <p class="muted small">Tick to add it to what the phone already shows; <b>Show only this</b> replaces the rest. Nothing is deleted on the phone.</p>

      <h3>Library</h3>
      <ConfirmButton
        label="Delete from library"
        question="Delete it from PocketDeck's library? Phones keep their copies."
        confirmLabel="Delete"
        onconfirm={() => remove(item)}
      />
    </aside>
  {/if}
</div>

<style>
  .page {
    display: grid;
    grid-template-columns: 1fr;
    gap: 1.5rem;
  }
  .page.open {
    /* minmax(0, …): let the grid shrink so the sidebar stays inside the window. */
    grid-template-columns: minmax(0, 1fr) 280px;
  }
  .bar {
    display: flex;
    gap: 0.75rem;
    align-items: center;
    flex-wrap: wrap;
    margin-bottom: 0.6rem;
  }
  .note {
    font-size: 0.85rem;
  }
  select {
    margin-left: 0.3rem;
    background: #2a2a2a;
    color: inherit;
    border: 1px solid #444;
    border-radius: 6px;
    padding: 0.3rem;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(104px, 1fr));
    gap: 8px;
    max-width: 760px;
  }
  .tile {
    position: relative;
    padding: 0;
    aspect-ratio: 1;
    border-radius: 8px;
    overflow: hidden;
    border: 2px solid transparent;
    background: #222;
  }
  .tile.on {
    border-color: #3ddc84;
  }
  .tile img,
  .tile video {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .badge {
    position: absolute;
    font-size: 10px;
    color: white;
    background: rgba(0, 0, 0, 0.6);
    border-radius: 999px;
    padding: 1px 6px;
  }
  .phones {
    top: 4px;
    right: 4px;
  }
  .play {
    bottom: 4px;
    left: 4px;
  }
  .size {
    bottom: 4px;
    right: 4px;
  }
  aside {
    position: sticky;
    top: 0;
    align-self: start;
    background: #18181a;
    border: 1px solid #262626;
    border-radius: 10px;
    padding: 0.75rem 1rem 1rem;
  }
  aside h3 {
    font-size: 0.85rem;
    margin: 1rem 0 0.4rem;
    color: #9a9a9a;
  }
  .phone {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: center;
    gap: 0.2rem 0.5rem;
    padding: 0.35rem 0;
  }
  .phone .small {
    grid-column: 1 / -1;
  }
  .only {
    font-size: 0.75rem;
    padding: 0.2rem 0.5rem;
  }
  .preview {
    aspect-ratio: 16 / 10;
    border-radius: 8px;
    overflow: hidden;
    background: #000;
    margin-bottom: 0.3rem;
  }
  .preview img,
  .preview video {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
  }
  .off {
    color: #777;
  }
  .small {
    font-size: 0.8rem;
  }
</style>
