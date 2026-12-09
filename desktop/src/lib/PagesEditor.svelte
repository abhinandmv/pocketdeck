<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import ConfirmButton from "./ConfirmButton.svelte";
  import { MEDIA_KEYS, MODIFIERS, SPECIAL_KEYS, fromKeyboardEvent, toIcon } from "./hotkeys";
  import { PRESET_GROUPS, isMac } from "./presets";

  type Action =
    | { type: "openUrl"; url: string }
    | { type: "launchApp"; app: string }
    | { type: "shell"; command: string }
    | { type: "hotkey"; modifiers: string[]; key: string }
    | { type: "muteMic" }
    | { type: "muteSpeaker" }
    | { type: "goToPage"; page: string };
  type Key = {
    id: string; row: number; col: number; label: string; icon: string; color: string;
    image?: string; action: Action;
  };
  type Page = { id: string; name: string; rows: number; cols: number; keys: Key[] };

  /** Quick colours for a Key; any other comes from the last swatch. */
  const SWATCHES: [string, string][] = [
    ["Graphite", "#2A2F38"], ["Blue", "#1F6FEB"], ["Green", "#1E8F4E"], ["Teal", "#2D6A4F"],
    ["Indigo", "#4F5BD5"], ["Orange", "#C2410C"], ["Red", "#B42318"], ["Amber", "#B7791F"],
  ];

  /** A near-black Key would vanish into the dark panel: lift it to graphite, as the phone does. */
  function keyFace(color: string) {
    const n = parseInt(color.replace("#", ""), 16);
    const lum = (0.2126 * ((n >> 16) & 255) + 0.7152 * ((n >> 8) & 255) + 0.0722 * (n & 255)) / 255;
    return lum < 0.08 ? "#2A2F38" : color;
  }

  const actionLabels: Record<Action["type"], string> = {
    openUrl: "Open a website",
    launchApp: "Open an app",
    shell: "Run a shell command",
    hotkey: "Press a hotkey",
    muteMic: "Mute / unmute the microphone",
    muteSpeaker: "Mute / unmute the sound",
    goToPage: "Go to another Page",
  };

  let pages = $state<Page[]>([]);
  let current = $state(0);
  let draft = $state<Key | null>(null);
  let error = $state<string | null>(null);
  let recording = $state(false);
  let fetchingIcon = $state(false);

  /** What the phone draws for a toggle Key (it adds the muted look itself). */
  const toggleIcon: Partial<Record<Action["type"], string>> = { muteMic: "🎙️", muteSpeaker: "🔊" };

  const page = $derived(pages[current]);

  $effect(() => {
    invoke<Page[]>("get_pages").then((p) => (pages = p));
  });

  /** Saves the whole layout; the Agent validates it and sends it to connected phones. */
  async function save(next: Page[]): Promise<boolean> {
    try {
      await invoke("save_pages", { new: next });
      pages = next;
      error = null;
      return true;
    } catch (e) {
      error = String(e);
      return false;
    }
  }

  function withPage(change: (p: Page) => Page): Page[] {
    return pages.map((p, i) => (i === current ? change(structuredClone($state.snapshot(p)) as Page) : p));
  }

  function keyAt(row: number, col: number) {
    return page?.keys.find((k) => k.row === row && k.col === col);
  }

  /**
   * A Key being dragged: which one, the cell it came from, where the press began, how far the pointer
   * has moved, and the cell under it. `dropped` freezes it while the move saves.
   */
  let drag = $state<{
    id: string; from: string; x: number; y: number; dx: number; dy: number;
    moved: boolean; over: string | null; dropped: boolean;
  } | null>(null);
  /** Keys gliding into place after a drop: where (and how big) they start, relative to their cell. */
  let settle = $state<Record<string, { x: number; y: number; scale: number }>>({});
  let justDropped = false;

  /**
   * Every cell's place on screen, taken when a drag starts, before anything moves. Hit-testing the
   * live page instead would loop: the Key making room slides out from under the pointer, so it's no
   * longer "under" it and slides back.
   */
  let cells: { cell: string; r: DOMRect }[] = [];
  const rectOf = (cell: string) => cells.find((c) => c.cell === cell)?.r;

  function startDrag(e: PointerEvent, key: Key | undefined) {
    if (!key || e.button !== 0 || drag) return;
    cells = [...document.querySelectorAll<HTMLElement>("[data-cell]")].map((el) => ({ cell: el.dataset.cell!, r: el.getBoundingClientRect() }));
    drag = { id: key.id, from: `${key.row},${key.col}`, x: e.clientX, y: e.clientY, dx: 0, dy: 0, moved: false, over: null, dropped: false };
  }

  function moveDrag(e: PointerEvent) {
    if (!drag || drag.dropped) return;
    drag.dx = e.clientX - drag.x;
    drag.dy = e.clientY - drag.y;
    // A few pixels of wobble is still a click.
    if (!drag.moved && Math.hypot(drag.dx, drag.dy) < 6) return;
    drag.moved = true;
    const { clientX: x, clientY: y } = e;
    drag.over = cells.find(({ r }) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)?.cell ?? null;
  }

  /**
   * Drops the Key on the cell under the pointer: it moves there, swapping places with a Key already
   * there, and glides from the pointer into its new cell. Anywhere else, it glides back.
   */
  async function endDrag() {
    const d = drag;
    if (!d || d.dropped) return;
    if (!d.moved) return void (drag = null);
    d.dropped = true;
    justDropped = true;
    setTimeout(() => (justDropped = false));
    const from = page?.keys.find((k) => k.id === d.id);
    const origin = rectOf(d.from);
    const dest = d.over && d.over !== d.from ? rectOf(d.over) : undefined;
    let landed = false;
    if (from && origin && dest && d.over) {
      const [row, col] = d.over.split(",").map(Number);
      const next = withPage((p) => ({
        ...p,
        keys: p.keys.map((k) =>
          k.id === d.id ? { ...k, row, col } : k.row === row && k.col === col ? { ...k, row: from.row, col: from.col } : k,
        ),
      }));
      // An open form follows its Key; a new Key's form closes if its cell was taken.
      if (draft) {
        const moved = next[current].keys.find((k) => k.id === draft?.id);
        if (moved) draft = { ...draft, row: moved.row, col: moved.col };
        else if (draft.row === row && draft.col === col) draft = null;
      }
      const swapped = page?.keys.find((k) => k.row === row && k.col === col);
      landed = await save(next);
      // Same render as the new layout, so nothing jumps: the dropped Key starts where the pointer left
      // it, and the Key it swapped with where its make-room preview put it (already in its new cell).
      if (landed) {
        settle = { [d.id]: { x: origin.left + d.dx - dest.left, y: origin.top + d.dy - dest.top, scale: 1.06 } };
        if (swapped) settle[swapped.id] = { x: 0, y: 0, scale: 0.94 };
      }
    }
    if (!landed) settle = { [d.id]: { x: d.dx, y: d.dy, scale: 1.06 } };
    drag = null;
    // Next frame, let go: the transition in CSS glides it home.
    requestAnimationFrame(() => requestAnimationFrame(() => (settle = {})));
  }

  /** Inline motion for one cell while dragging or landing; none otherwise (the stylesheet's press effect applies). */
  function motion(key: Key | undefined, row: number, col: number): string | undefined {
    if (!key) return undefined;
    if (drag?.moved && drag.id === key.id) return `transform: translate(${drag.dx}px, ${drag.dy}px) scale(1.06); transition: none`;
    const start = settle[key.id];
    if (start) return `transform: translate(${start.x}px, ${start.y}px) scale(${start.scale}); transition: none`;
    // The Key under the dragged one slides over to the empty spot, showing the swap before the drop.
    if (drag?.moved && drag.over === `${row},${col}`) {
      const here = rectOf(drag.over);
      const there = rectOf(drag.from);
      if (here && there) return `transform: translate(${there.left - here.left}px, ${there.top - here.top}px) scale(0.94)`;
    }
    return undefined;
  }

  function editCell(row: number, col: number) {
    if (justDropped) return;
    const existing = keyAt(row, col);
    draft = existing
      ? (structuredClone($state.snapshot(existing)) as Key)
      : { id: crypto.randomUUID(), row, col, label: "", icon: "⭐", color: "#1f6feb", action: { type: "openUrl", url: "" } };
  }

  function setActionType(type: Action["type"]) {
    if (!draft) return;
    const other = pages.find((p) => p.id !== page.id)?.id ?? page.id;
    if ((type === "muteMic" || type === "muteSpeaker") && !draft.label) draft.label = type === "muteMic" ? "Mic" : "Sound";
    draft.action =
      type === "openUrl" ? { type, url: "" } :
      type === "launchApp" ? { type, app: "" } :
      type === "shell" ? { type, command: "" } :
      type === "hotkey" ? { type, modifiers: [], key: "" } :
      type === "muteMic" || type === "muteSpeaker" ? { type } :
      { type, page: other };
  }

  /** While recording, the next non-modifier key press becomes the hotkey. */
  function record(e: KeyboardEvent) {
    if (!recording || draft?.action.type !== "hotkey") return;
    e.preventDefault();
    const hotkey = fromKeyboardEvent(e);
    if (!hotkey) return; // a modifier on its own: wait for the rest
    draft.action.modifiers = hotkey.modifiers;
    draft.action.key = hotkey.key;
    recording = false;
  }

  function toggleModifier(name: string, on: boolean) {
    if (draft?.action.type !== "hotkey") return;
    const rest = draft.action.modifiers.filter((m) => m !== name);
    draft.action.modifiers = on ? [...rest, name] : rest;
  }

  /**
   * Uses the app's or website's own icon. `auto` is the quiet version run when the app or
   * address is filled in: it only acts on a Key still showing the default ⭐ with no image,
   * and stays silent if no icon is found.
   */
  async function useOwnIcon(auto = false) {
    const action = draft?.action;
    if (!draft || !action || fetchingIcon) return;
    if (auto && (draft.image || draft.icon !== "⭐")) return;
    const [command, arg] =
      action.type === "openUrl" ? ["site_icon", { url: action.url }] :
      action.type === "launchApp" ? ["app_icon", { app: action.app }] : [null, null];
    if (!command || !Object.values(arg!)[0]) return;
    fetchingIcon = true;
    const forKey = draft.id;
    try {
      const icon = await toIcon(await invoke<string>(command, arg!));
      if (draft?.id === forKey) draft.image = icon; // the user may have moved on to another Key
      error = null;
    } catch (e) {
      if (!auto) error = e instanceof Error ? e.message : String(e);
    } finally {
      fetchingIcon = false;
    }
  }

  /** Fills the form from a ready-made Key (keeping where it goes). Saved only on "Save Key". */
  function usePreset(value: string) {
    const [g, i] = value.split(":").map(Number);
    const preset = PRESET_GROUPS[g]?.presets[i];
    if (!draft || !preset) return;
    const { label, icon, color, action } = structuredClone(preset);
    draft = { ...draft, label, icon, color, action, image: undefined };
  }

  /** Picks the app's file, so the Key launches exactly that app (names can be ambiguous). */
  async function chooseApp() {
    if (draft?.action.type !== "launchApp") return;
    const path = await open({
      multiple: false,
      directory: false,
      defaultPath: isMac ? "/Applications" : undefined,
      filters: isMac ? [{ name: "Apps", extensions: ["app"] }] : [{ name: "Programs", extensions: ["exe", "lnk"] }],
    });
    if (typeof path !== "string" || draft?.action.type !== "launchApp") return;
    draft.action.app = path;
    if (!draft.label) draft.label = path.split(/[\\/]/).pop()!.replace(/\.(app|exe|lnk)$/i, "");
    await useOwnIcon(true);
  }

  async function pickImage(file: File | undefined) {
    if (!file || !draft) return;
    try {
      draft.image = await toIcon(file);
      error = null;
    } catch (e) {
      error = e instanceof Error ? e.message : "Couldn't read that image.";
    }
  }

  async function saveKey() {
    if (!draft) return;
    const key = $state.snapshot(draft) as Key;
    const next = withPage((p) => ({ ...p, keys: [...p.keys.filter((k) => k.id !== key.id), key] }));
    if (await save(next)) draft = null;
  }

  async function deleteKey() {
    if (!draft) return;
    const id = draft.id;
    if (await save(withPage((p) => ({ ...p, keys: p.keys.filter((k) => k.id !== id) })))) draft = null;
  }

  async function addPage() {
    const next = [...pages, { id: crypto.randomUUID(), name: `Page ${pages.length + 1}`, rows: 3, cols: 5, keys: [] }];
    if (await save(next)) {
      current = next.length - 1;
      draft = null;
    }
  }

  async function deletePage() {
    if (pages.length < 2) return;
    // Asked first by ConfirmButton, in the window (window.confirm can't be awaited here: #2).
    const { id } = page;
    if (await save(pages.filter((p) => p.id !== id))) {
      current = Math.max(0, current - 1);
      draft = null;
    }
  }

  function changePage(field: "name" | "rows" | "cols", value: string) {
    save(withPage((p) => ({ ...p, [field]: field === "name" ? value : Number(value) })));
  }
</script>

<svelte:window onkeydown={record} onpointermove={moveDrag} onpointerup={endDrag} onpointercancel={endDrag} />

<section>
  <h2>Pages</h2>
  {#if error}<p class="error">{error}</p>{/if}

  <div class="tabs">
    {#each pages as p, i (p.id)}
      <button class:active={i === current} onclick={() => ((current = i), (draft = null))}>{p.name}</button>
    {/each}
    <button onclick={addPage}>+ Page</button>
  </div>

  {#if page}
    <div class="page-settings">
      <label>Name <input value={page.name} maxlength="30" onchange={(e) => changePage("name", e.currentTarget.value)} /></label>
      <label>Rows <input type="number" min="1" max="6" value={page.rows} onchange={(e) => changePage("rows", e.currentTarget.value)} /></label>
      <label>Columns <input type="number" min="1" max="8" value={page.cols} onchange={(e) => changePage("cols", e.currentTarget.value)} /></label>
      {#if pages.length > 1}
        <ConfirmButton label="Delete Page" question={`Delete "${page.name}" and its Keys? This can't be undone.`} confirmLabel="Delete" onconfirm={deletePage} />
      {/if}
    </div>

    <div class="editor">
      <div class="grid" style:grid-template-columns="repeat({page.cols}, 1fr)">
        {#each Array.from({ length: page.rows }, (_, r) => r) as row}
          {#each Array.from({ length: page.cols }, (_, c) => c) as col}
            {@const key = keyAt(row, col)}
            <button
              class="cell"
              class:filled={!!key}
              class:selected={draft?.row === row && draft?.col === col}
              class:lifted={drag?.moved && drag.id === key?.id}
              class:drop={drag?.moved && !key && drag.over === `${row},${col}`}
              data-cell="{row},{col}"
              style={motion(key, row, col)}
              style:--key={key ? keyFace(key.color) : undefined}
              onpointerdown={(e) => startDrag(e, key)}
              onclick={() => editCell(row, col)}
              aria-label={key ? `Edit ${key.label || key.icon} (drag to move)` : `Add a Key at row ${row + 1}, column ${col + 1}`}
            >
              {#if key?.image}
                <img class="icon-img" src={key.image} alt="" draggable="false" />
                <span class="label">{key.label}</span>
              {:else if key}
                <span class="icon">{toggleIcon[key.action.type] ?? key.icon}</span>
                <span class="label">{key.label}</span>
              {:else}
                <span class="muted">+</span>
              {/if}
            </button>
          {/each}
        {/each}
      </div>

      {#if draft}
        {@const isNew = !page.keys.some((k) => k.id === draft?.id)}
        <form class="form" onsubmit={(e) => (e.preventDefault(), saveKey())}>
          <div class="form-head">
            <!-- What the Key will look like on the phone. -->
            <span class="preview" style:--key={keyFace(draft.color)} aria-hidden="true">
              {#if draft.image}<img src={draft.image} alt="" />{:else}<span class="preview-icon">{toggleIcon[draft.action.type] ?? (draft.icon || "＋")}</span>{/if}
              <span class="preview-label">{draft.label || "Label"}</span>
            </span>
            <div>
              <h2>{isNew ? "New key" : "Edit key"}</h2>
              <span class="muted small">{actionLabels[draft.action.type]}</span>
            </div>
          </div>
          {#if isNew}
            <label>
              Start from
              <select value="" onchange={(e) => usePreset(e.currentTarget.value)}>
                <option value="">Start from scratch…</option>
                {#each PRESET_GROUPS as group, g}
                  <optgroup label={group.title}>
                    {#each group.presets as preset, i}<option value="{g}:{i}">{preset.icon} {preset.name}</option>{/each}
                  </optgroup>
                {/each}
              </select>
            </label>
          {/if}
          <h3>Look</h3>
          <label>Label <input bind:value={draft.label} maxlength="30" placeholder="Shown under the icon" /></label>
          {#if toggleIcon[draft.action.type]}
            <p class="muted small">Shows {toggleIcon[draft.action.type]}, and turns red and crossed out on the phone while muted.</p>
          {:else}
            <span class="field-name">Icon</span>
            <div class="image-row">
              {#if draft.image}
                <img class="icon-img" src={draft.image} alt="Current icon" />
                <button type="button" onclick={() => draft && (draft.image = undefined)}>Remove image</button>
              {:else}
                <input class="emoji" bind:value={draft.icon} maxlength="8" placeholder="🙂" aria-label="Icon (an emoji)" />
                <!-- The file picker, drawn as a button. -->
                <label class="file-button">
                  Choose image…
                  <input type="file" accept="image/*" onchange={(e) => pickImage(e.currentTarget.files?.[0])} />
                </label>
              {/if}
              {#if draft.action.type === "openUrl" || draft.action.type === "launchApp"}
                <button type="button" onclick={() => useOwnIcon()} disabled={fetchingIcon}>
                  {fetchingIcon ? "Getting icon…" : draft.action.type === "openUrl" ? "Use the site's icon" : "Use the app's icon"}
                </button>
              {/if}
            </div>
          {/if}
          <span class="field-name">Colour</span>
          <div class="swatches" role="group" aria-label="Colour">
            {#each SWATCHES as [name, hex]}
              <button type="button" class="swatch" class:on={draft.color.toLowerCase() === hex.toLowerCase()} style:background={hex} aria-label={name} onclick={() => draft && (draft.color = hex)}></button>
            {/each}
            <label class="swatch custom" title="Any colour" style:background={draft.color}>
              <input type="color" bind:value={draft.color} aria-label="Any colour" />
            </label>
          </div>
          <h3>Action</h3>
          <label>
            When pressed
            <select value={draft.action.type} onchange={(e) => setActionType(e.currentTarget.value as Action["type"])}>
              {#each Object.entries(actionLabels) as [type, text]}
                <option value={type}>{text}</option>
              {/each}
            </select>
          </label>
          {#if draft.action.type === "openUrl"}
            <label>Website <input bind:value={draft.action.url} placeholder="https://github.com" required onchange={() => useOwnIcon(true)} /></label>
          {:else if draft.action.type === "launchApp"}
            <label>
              App
              <span class="app-row">
                <input bind:value={draft.action.app} placeholder="Spotify, or choose the app" required onchange={() => useOwnIcon(true)} />
                <button type="button" onclick={chooseApp}>Choose app…</button>
              </span>
            </label>
          {:else if draft.action.type === "shell"}
            <label>Command <input bind:value={draft.action.command} placeholder="open ~/Downloads" required /></label>
            <p class="muted small">Runs in your login shell. Red on the phone if it fails within 10 s.</p>
          {:else if draft.action.type === "hotkey"}
            {@const hk = draft.action}
            <button type="button" class:primary={recording} onclick={() => (recording = !recording)}>
              {recording ? "Press the keys now… (click to stop)" : "Record a hotkey"}
            </button>
            <div class="modifiers">
              {#each MODIFIERS as [name, text]}
                <label class="check">
                  <input type="checkbox" checked={hk.modifiers.includes(name)} onchange={(e) => toggleModifier(name, e.currentTarget.checked)} />
                  {text}
                </label>
              {/each}
            </div>
            <label>
              Key
              <select value={hk.key.length > 1 ? hk.key : "char"} onchange={(e) => (hk.key = e.currentTarget.value === "char" ? "" : e.currentTarget.value)}>
                <option value="char">A letter, digit or symbol…</option>
                <optgroup label="Media">
                  {#each MEDIA_KEYS as [value, text]}<option {value}>{text}</option>{/each}
                </optgroup>
                <optgroup label="Other keys">
                  {#each SPECIAL_KEYS as [value, text]}<option {value}>{text}</option>{/each}
                </optgroup>
              </select>
            </label>
            {#if hk.key.length <= 1}
              <input bind:value={hk.key} maxlength="1" placeholder="e.g. c" required aria-label="Character" />
            {/if}
            <p class="muted small">⌘Tab, ⌘Space and similar can't be recorded: tick them by hand.</p>
          {:else if draft.action.type === "goToPage"}
            <label>
              Page
              <select bind:value={draft.action.page}>
                {#each pages as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
              </select>
            </label>
          {/if}
          <div class="buttons">
            <button type="submit" class="primary">Save Key</button>
            <button type="button" onclick={() => (draft = null)}>Cancel</button>
            {#if !isNew}
              <button type="button" class="danger delete" onclick={deleteKey}>Delete</button>
            {/if}
          </div>
        </form>
      {:else}
        <p class="muted form">Click a cell to add or edit a Key, or drag a Key to move it. Changes go to connected phones straight away.</p>
      {/if}
    </div>
  {/if}
</section>

<style>
  .tabs, .page-settings, .buttons {
    display: flex;
    gap: 0.5rem;
    flex-wrap: wrap;
    align-items: center;
    margin-bottom: 0.75rem;
  }
  .tabs .active {
    background: var(--accent);
    color: var(--on-accent);
    border-color: var(--accent);
    font-weight: 600;
  }
  .page-settings input[type="number"] {
    width: 3.5rem;
  }
  /* Keys beside the form when there's room; the form drops below them in a narrow window. */
  .editor {
    display: flex;
    flex-wrap: wrap;
    gap: 1.25rem;
    align-items: flex-start;
  }
  /* The Keys sit in a dark panel, like the phone's screen. */
  .grid {
    display: grid;
    gap: 14px;
    flex: 1 1 440px;
    max-width: 640px;
    padding: 20px 20px 26px;
    border-radius: 20px;
    background: #07080a;
    border: 1px solid var(--line);
  }
  .cell {
    aspect-ratio: 1.1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    border: 1px dashed #2b313b;
    border-radius: 16px;
    background: #0b0d10;
    color: var(--muted);
    padding: 0.25rem;
    overflow: hidden;
  }
  /* A Key: raised, lit from above, with a darker edge; it sinks when pressed (as on the phone). */
  .cell.filled {
    border: none;
    color: #fff;
    background: linear-gradient(180deg, color-mix(in srgb, var(--key) 84%, white), var(--key) 55%, color-mix(in srgb, var(--key) 86%, black));
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.22), 0 5px 0 color-mix(in srgb, var(--key) 50%, black), 0 9px 14px rgba(0, 0, 0, 0.5);
    /* Slower for gliding into place after a drag; the press below stays instant. */
    transition: transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1), box-shadow 45ms ease-out, filter 45ms;
  }
  .cell.filled:active {
    transition-duration: 45ms;
    transform: translateY(4px);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.22), 0 1px 0 color-mix(in srgb, var(--key) 50%, black), 0 3px 6px rgba(0, 0, 0, 0.5);
    filter: brightness(1.18);
  }
  .cell.filled {
    cursor: grab;
    user-select: none;
    -webkit-user-drag: none;
  }
  /* Picked up: above the others, a deeper shadow, and the pointer passes through to the cell below. */
  .cell.lifted {
    position: relative;
    z-index: 2;
    pointer-events: none;
    filter: brightness(1.08);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.22), 0 5px 0 color-mix(in srgb, var(--key) 50%, black), 0 22px 34px rgba(0, 0, 0, 0.6);
  }
  /* An empty cell the Key would land in. */
  .cell.drop {
    border: 1.5px solid var(--accent);
    background: rgba(61, 220, 132, 0.08);
  }
  .cell.selected {
    outline: 2px solid var(--accent);
    outline-offset: 3px;
  }
  .icon {
    font-size: 1.6rem;
  }
  .icon-img {
    width: 2.2rem;
    height: 2.2rem;
    border-radius: 6px;
    object-fit: cover;
  }
  .app-row {
    display: flex;
    gap: 0.4rem;
  }
  .app-row input {
    flex: 1;
    min-width: 0;
  }
  .image-row, .modifiers {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
  }
  .form label.check {
    flex-direction: row;
    align-items: center;
    font-size: 0.85rem;
  }
  .label {
    font-size: 0.75rem;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .form {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    width: 280px;
    padding: 18px 20px;
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .form label {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }
  input[type="color"] {
    padding: 0;
    height: 2rem;
    width: 3rem;
    align-self: flex-start; /* only the swatch is clickable, not the whole row */
  }
  .primary {
    border-color: #3ddc84;
  }
  .danger {
    color: #ff6b6b;
  }
  .small {
    font-size: 0.8rem;
    margin: 0;
  }
  /* The Key form. */
  .form-head {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-bottom: 4px;
  }
  .form-head h2 {
    margin: 0 0 2px;
  }
  .preview {
    width: 72px;
    height: 66px;
    flex: none;
    border-radius: 14px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    color: #fff;
    background: linear-gradient(180deg, color-mix(in srgb, var(--key) 84%, white), var(--key) 55%, color-mix(in srgb, var(--key) 86%, black));
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.22), 0 4px 0 color-mix(in srgb, var(--key) 50%, black), 0 7px 12px rgba(0, 0, 0, 0.5);
    overflow: hidden;
  }
  .preview img {
    width: 28px;
    height: 28px;
    border-radius: 6px;
    object-fit: cover;
  }
  .preview-icon {
    font-size: 22px;
    line-height: 1;
  }
  .preview-label {
    font-size: 10px;
    font-weight: 600;
    max-width: 64px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .form h3 {
    margin: 10px 0 0;
    padding-top: 12px;
    border-top: 1px solid var(--line);
  }
  .field-name {
    font-size: 13px;
    color: var(--muted);
  }
  .emoji {
    width: 52px;
    text-align: center;
    font-size: 20px;
    padding: 4px !important;
  }
  .form .file-button {
    position: relative;
    display: inline-flex;
    align-items: center;
    padding: 8px 14px;
    border-radius: 10px;
    border: 1px solid var(--line-2);
    background: var(--surface-2);
    font-size: 14px;
    font-weight: 500;
    color: var(--text) !important;
    cursor: pointer;
  }
  .file-button input,
  .swatch.custom input {
    position: absolute;
    inset: 0;
    opacity: 0;
    cursor: pointer;
  }
  .swatches {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .swatch {
    position: relative;
    width: 28px;
    height: 28px;
    padding: 0;
    border-radius: 8px;
    border: 2px solid transparent;
    cursor: pointer;
  }
  .swatch.on {
    border-color: #fff;
  }
  .form .swatch.custom {
    background-image: conic-gradient(from 0deg, #ff5f5f, #ffd25f, #5fff8f, #5fc8ff, #b45fff, #ff5f5f) !important;
    box-shadow: inset 0 0 0 3px var(--surface);
  }
  .buttons .delete {
    margin-left: auto;
  }
</style>
