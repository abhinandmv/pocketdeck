<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { ask, open } from "@tauri-apps/plugin-dialog";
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

  function editCell(row: number, col: number) {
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
    const { id, name } = page;
    // Not window.confirm(): the dialog plugin makes that async, so it returns before the answer (#2).
    const yes = await ask(`Delete the Page "${name}" and its Keys? This can't be undone.`, {
      title: "Delete Page",
      kind: "warning",
      okLabel: "Delete",
      cancelLabel: "Cancel",
    });
    if (!yes) return;
    if (await save(pages.filter((p) => p.id !== id))) {
      current = Math.max(0, current - 1);
      draft = null;
    }
  }

  function changePage(field: "name" | "rows" | "cols", value: string) {
    save(withPage((p) => ({ ...p, [field]: field === "name" ? value : Number(value) })));
  }
</script>

<svelte:window onkeydown={record} />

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
      {#if pages.length > 1}<button class="danger" onclick={deletePage}>Delete Page</button>{/if}
    </div>

    <div class="editor">
      <div class="grid" style:grid-template-columns="repeat({page.cols}, 1fr)">
        {#each Array.from({ length: page.rows }, (_, r) => r) as row}
          {#each Array.from({ length: page.cols }, (_, c) => c) as col}
            {@const key = keyAt(row, col)}
            <button
              class="cell"
              class:selected={draft?.row === row && draft?.col === col}
              style:background={key?.color ?? "transparent"}
              onclick={() => editCell(row, col)}
              aria-label={key ? `Edit ${key.label || key.icon}` : `Add a Key at row ${row + 1}, column ${col + 1}`}
            >
              {#if key?.image}
                <img class="icon-img" src={key.image} alt="" />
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
        <form class="form" onsubmit={(e) => (e.preventDefault(), saveKey())}>
          {#if !page.keys.some((k) => k.id === draft?.id)}
            <label>
              Ready-made Key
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
          <label>Label <input bind:value={draft.label} maxlength="30" placeholder="Shown under the icon" /></label>
          {#if toggleIcon[draft.action.type]}
            <p class="muted small">Shows {toggleIcon[draft.action.type]}, and turns red and crossed out on the phone while muted.</p>
          {:else}
          <label>Icon <input bind:value={draft.icon} maxlength="8" placeholder="An emoji" disabled={!!draft.image} /></label>
          <div class="image-row">
            {#if draft.image}
              <img class="icon-img" src={draft.image} alt="Current icon" />
              <button type="button" onclick={() => draft && (draft.image = undefined)}>Remove image</button>
            {:else}
              <label class="file">
                Or use an image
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
          <div class="field">
            <span>Colour</span>
            <input type="color" bind:value={draft.color} aria-label="Colour" />
          </div>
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
            {#if page.keys.some((k) => k.id === draft?.id)}
              <button type="button" class="danger" onclick={deleteKey}>Delete</button>
            {/if}
            <button type="button" onclick={() => (draft = null)}>Cancel</button>
          </div>
        </form>
      {:else}
        <p class="muted form">Click a cell to add or edit a Key. Changes go to connected phones straight away.</p>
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
    border-color: #3ddc84;
  }
  .page-settings input[type="number"] {
    width: 3.5rem;
  }
  .editor {
    display: flex;
    gap: 1.25rem;
    align-items: flex-start;
  }
  .grid {
    display: grid;
    gap: 6px;
    flex: 1;
    max-width: 560px;
  }
  .cell {
    aspect-ratio: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    border: 1px dashed #444;
    border-radius: 10px;
    padding: 0.25rem;
    overflow: hidden;
  }
  .cell.selected {
    outline: 2px solid #3ddc84;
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
  .file input {
    font-size: 0.8rem;
  }
  .label {
    font-size: 0.75rem;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .form {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    width: 260px;
  }
  .form label {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }
  input, select {
    background: #1e1e1e;
    color: inherit;
    border: 1px solid #444;
    border-radius: 6px;
    padding: 0.3rem 0.4rem;
  }
  .field {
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
</style>
