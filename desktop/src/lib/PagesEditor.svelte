<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  type Action =
    | { type: "openUrl"; url: string }
    | { type: "launchApp"; app: string }
    | { type: "shell"; command: string }
    | { type: "goToPage"; page: string };
  type Key = { id: string; row: number; col: number; label: string; icon: string; color: string; action: Action };
  type Page = { id: string; name: string; rows: number; cols: number; keys: Key[] };

  const actionLabels: Record<Action["type"], string> = {
    openUrl: "Open a website",
    launchApp: "Open an app",
    shell: "Run a shell command",
    goToPage: "Go to another Page",
  };

  let pages = $state<Page[]>([]);
  let current = $state(0);
  let draft = $state<Key | null>(null);
  let error = $state<string | null>(null);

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
    draft.action =
      type === "openUrl" ? { type, url: "" } :
      type === "launchApp" ? { type, app: "" } :
      type === "shell" ? { type, command: "" } :
      { type, page: other };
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
    if (pages.length < 2 || !confirm(`Delete the Page "${page.name}" and its Keys?`)) return;
    if (await save(pages.filter((_, i) => i !== current))) {
      current = Math.max(0, current - 1);
      draft = null;
    }
  }

  function changePage(field: "name" | "rows" | "cols", value: string) {
    save(withPage((p) => ({ ...p, [field]: field === "name" ? value : Number(value) })));
  }
</script>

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
              {#if key}
                <span class="icon">{key.icon}</span>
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
          <label>Label <input bind:value={draft.label} maxlength="30" placeholder="Shown under the icon" /></label>
          <label>Icon <input bind:value={draft.icon} maxlength="8" placeholder="An emoji" /></label>
          <label>Colour <input type="color" bind:value={draft.color} /></label>
          <label>
            When pressed
            <select value={draft.action.type} onchange={(e) => setActionType(e.currentTarget.value as Action["type"])}>
              {#each Object.entries(actionLabels) as [type, text]}
                <option value={type}>{text}</option>
              {/each}
            </select>
          </label>
          {#if draft.action.type === "openUrl"}
            <label>Website <input bind:value={draft.action.url} placeholder="https://github.com" required /></label>
          {:else if draft.action.type === "launchApp"}
            <label>App name <input bind:value={draft.action.app} placeholder="Spotify" required /></label>
          {:else if draft.action.type === "shell"}
            <label>Command <input bind:value={draft.action.command} placeholder="open ~/Downloads" required /></label>
            <p class="muted small">Runs in your login shell. Red on the phone if it fails within 10 s.</p>
          {:else}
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
  input[type="color"] {
    padding: 0;
    height: 2rem;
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
