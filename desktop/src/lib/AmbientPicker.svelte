<script lang="ts">
  import { convertFileSrc, invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { untrack } from "svelte";

  type Item = { name: string; path: string; size: number; video: boolean };
  /** What the phone last reported: its library item names and its Ambient selection. */
  let { deckId, report }: { deckId: string; report: { have: string[]; selected: string[] } | undefined } = $props();

  let library = $state<Item[]>([]);
  let ticked = $state<Set<string>>(new Set());
  /** True once the ticks differ from what the phone reported (so a new report doesn't wipe them). */
  let dirty = $state(false);
  let busy = $state(false);
  let note = $state<{ text: string; error?: boolean } | null>(null);

  const EXTENSIONS = ["jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp", "mp4", "webm", "mkv", "3gp", "mov", "m4v"];

  async function loadLibrary() {
    library = await invoke<Item[]>("library_items");
  }

  $effect(() => {
    loadLibrary();
  });

  // Follow each new report from the phone, unless the user is in the middle of changing ticks.
  // Only a new report triggers this: finishing a send must not put back the old ticks while the
  // phone's next report is still on its way.
  $effect(() => {
    const r = report;
    untrack(() => {
      if (r && !dirty) ticked = new Set(r.selected);
    });
  });

  const onPhoneOnly = $derived((report?.have ?? []).filter((n) => !library.some((i) => i.name === n)));
  const missing = $derived([...ticked].filter((n) => !(report?.have ?? []).includes(n)).length);

  function toggle(name: string) {
    const next = new Set(ticked);
    next.has(name) ? next.delete(name) : next.add(name);
    ticked = next;
    dirty = true;
  }

  /** Sends the ticks to the phone: missing files first, then what to show. */
  async function apply(prefix = "") {
    busy = true;
    note = { text: prefix + (missing ? `Sending ${missing} to the phone…` : "Updating the phone…") };
    try {
      const sent = await invoke<number>("set_ambient", { deckId, names: [...ticked] });
      note = { text: `${prefix}${sent ? `Sent ${sent} to the phone. ` : ""}Showing ${ticked.size}.` };
      dirty = false;
    } catch (e) {
      note = { text: String(e), error: true };
    } finally {
      busy = false;
    }
  }

  /**
   * One step from files on disk to the phone's Ambient: into the PC library (kept once), into the
   * phone's library, and onto its screen, keeping whatever it already shows.
   */
  async function addFromComputer() {
    const picked = await open({ multiple: true, directory: false, filters: [{ name: "Pictures and videos", extensions: EXTENSIONS }] });
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
    if (!paths.length) return;
    busy = true;
    note = { text: `Adding ${paths.length} to the library…` };
    let r: { names: string[]; problems: string[] };
    try {
      r = await invoke("library_add", { paths });
      await loadLibrary();
    } catch (e) {
      note = { text: String(e), error: true };
      busy = false;
      return;
    }
    if (!r.names.length) {
      note = { text: r.problems.join(" ") || "Nothing was added.", error: true };
      busy = false;
      return;
    }
    ticked = new Set([...ticked, ...r.names]);
    dirty = true;
    const problems = r.problems.length ? `${r.problems.join(" ")} ` : "";
    await apply(problems);
  }
</script>

<div class="picker">
  {#if !report}
    <p class="muted">Waiting for the phone to report its media…</p>
  {:else}
    <div class="actions">
      <button class="primary" onclick={addFromComputer} disabled={busy}>Add from computer…</button>
      <span class="muted">Adds to the library, sends to the phone and shows it, in one go.</span>
    </div>
    {#if note}<p class:error={note.error} class="note">{note.text}</p>{/if}

    <h3>From this computer's library</h3>
    <p class="muted">Tick what this phone's Ambient shows. Items it doesn't have yet are sent once; unticking never deletes anything on the phone.</p>
    {#if library.length === 0}
      <p class="muted">The library is empty: use <b>Add from computer…</b> above.</p>
    {/if}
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
    </div>

    {#if onPhoneOnly.length}
      <!-- Picked on the phone and never copied to this computer: second place, folded away. -->
      <details>
        <summary>Also on the phone ({onPhoneOnly.length}, {onPhoneOnly.filter((n) => ticked.has(n)).length} shown)</summary>
        <div class="grid small">
          {#each onPhoneOnly as name (name)}
            <button class="tile phone-only" class:on={ticked.has(name)} onclick={() => toggle(name)} aria-pressed={ticked.has(name)} aria-label="Item only on the phone">
              <span>Only on<br />the phone</span>
              {#if ticked.has(name)}<span class="badge tick" aria-hidden="true">✓</span>{/if}
            </button>
          {/each}
        </div>
      </details>
    {/if}

    <div class="actions">
      <button onclick={() => apply()} disabled={busy || !dirty}>Show on phone</button>
      {#if dirty}<span class="muted">{missing ? `${missing} to send` : "Ticks changed"}</span>{/if}
    </div>
  {/if}
</div>

<style>
  .picker {
    padding: 0.25rem 0 0.75rem;
  }
  h3 {
    font-size: 0.9rem;
    margin: 1.2rem 0 0.2rem;
  }
  details {
    margin-top: 1rem;
  }
  summary {
    cursor: pointer;
    color: #9a9a9a;
    margin-bottom: 0.5rem;
  }
  .grid.small {
    grid-template-columns: repeat(auto-fill, minmax(64px, 1fr));
    max-width: 480px;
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
