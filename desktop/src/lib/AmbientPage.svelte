<script lang="ts">
  import { convertFileSrc, invoke } from "@tauri-apps/api/core";
  import { CLOCK_STYLES, linkOf, SPOT_NAMES, SPOTS, type AmbientSettings, type Spot, type Status } from "./status";

  /** What each phone's Ambient shows in its corner (clock, now playing, both, nothing) and the clock's style. The phone keeps the settings. */
  let { status }: { status: Status } = $props();

  /** The Show choice: [label, clock, music]. "Both" puts them side by side on one row. */
  const OVERLAYS: [string, boolean, boolean][] = [
    ["Clock", true, false],
    ["Music", false, true],
    ["Both", true, true],
    ["Nothing", false, false],
  ];

  /** The phone being set (each keeps its own clock): the one picked, else the first that can be changed. */
  let picked = $state<string | null>(null);
  const ready = (id: string) => !!(linkOf(status, id) && status.ambient[id]?.settings);
  const deckId = $derived(
    picked && status.paired.some((d) => d.id === picked) ? picked : (status.paired.find((d) => ready(d.id)) ?? status.paired[0])?.id,
  );
  const settings = $derived(deckId && ready(deckId) ? status.ambient[deckId]!.settings : null);
  let error = $state<string | null>(null);

  /** Ticked: a change goes to every connected phone. Remembered on this computer. */
  let sameOnAll = $state(localStorage.getItem("clockSameOnAll") === "1");
  $effect(() => localStorage.setItem("clockSameOnAll", sameOnAll ? "1" : "0"));

  /** Sends the change to the chosen phone, or to all connected ones; each keeps its other settings. */
  async function change(patch: Partial<AmbientSettings>) {
    if (!deckId || !settings) return;
    error = null;
    const targets = sameOnAll ? status.paired.map((d) => d.id).filter(ready) : [deckId];
    const failed: string[] = [];
    for (const id of targets) {
      const own = status.ambient[id]!.settings!;
      await invoke("set_ambient_settings", { deckId: id, settings: { ...own, ...patch } }).catch((e) => failed.push(String(e)));
    }
    if (failed.length) error = failed.join(" ");
  }

  // The previews show the real time; the minute is enough.
  let now = $state(new Date());
  $effect(() => {
    const timer = setInterval(() => (now = new Date()), 30_000);
    return () => clearInterval(timer);
  });
  const time = $derived(now.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }));
  const date = $derived(now.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long", year: "numeric" }));

  type Tile = "clock" | "music";
  const TILE_NAMES: Record<Tile, string> = { clock: "Clock", music: "Music" };
  /** Where each sits (the phone's defaults when it hasn't said). They never share a spot. */
  const at = $derived({ clock: settings?.clockAt ?? "bottomLeft", music: settings?.musicAt ?? "bottomRight" } as Record<Tile, Spot>);
  /** The tiles Ambient shows, with their spots. */
  const tiles = $derived(
    settings?.clockAt ? ((["clock", "music"] as Tile[]).filter((t) => settings![t]).map((t) => [t, at[t]]) as [Tile, Spot][]) : [],
  );
  /** Layout: the spots show and things can be moved. Preview: just what the phone shows. */
  let view = $state<"layout" | "preview">("layout");
  /** Picked by a click (or a key) for the next click on a spot; dragging works without it. */
  let chosen = $state<Tile | null>(null);
  /** A tile being dragged, and the spot under the pointer. */
  let drag = $state<{ tile: Tile; over: Spot | null } | null>(null);

  // A phone that has both at one spot (set before they were kept apart): move the card aside, once per phone.
  const separated = new Set<string>();
  $effect(() => {
    if (!deckId || !settings?.clockAt || at.clock !== at.music || separated.has(deckId)) return;
    separated.add(deckId);
    change({ musicAt: at.clock === "bottomRight" ? "bottomLeft" : "bottomRight" });
  });

  /** Moves `tile` to `spot`; if the other one is there, it takes `tile`'s old spot (as Keys swap). */
  function place(tile: Tile, spot: Spot) {
    const other: Tile = tile === "clock" ? "music" : "clock";
    const next = { ...at, [tile]: spot };
    if (at[other] === spot) next[other] = at[tile];
    if (next.clock !== at.clock || next.music !== at.music) change({ clockAt: next.clock, musicAt: next.music });
  }

  function startDrag(e: PointerEvent, tile: Tile) {
    if (e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag = { tile, over: null };
  }
  function moveDrag(e: PointerEvent) {
    if (!drag) return;
    const cell = document.elementsFromPoint(e.clientX, e.clientY).find((el) => el instanceof HTMLElement && el.dataset.spot);
    drag.over = ((cell as HTMLElement | undefined)?.dataset.spot as Spot) ?? null;
  }
  function endDrag(tile: Tile) {
    const over = drag?.over;
    drag = null;
    if (over && over !== at[tile]) {
      chosen = null;
      place(tile, over);
    } else {
      chosen = chosen === tile ? null : tile; // a click without moving picks it
    }
  }
  /** A size being dragged, shown in the preview before the phone confirms it. */
  let sizing = $state<{ tile: Tile; value: number } | null>(null);
  const clockScale = $derived(sizing?.tile === "clock" ? sizing.value : (settings?.clockScale ?? 100));
  const musicScale = $derived(sizing?.tile === "music" ? sizing.value : (settings?.musicScale ?? 100));
  /** While sliding, only the preview changes; letting go sends it to the phone. */
  function setSize(tile: Tile, value: number, done: boolean) {
    sizing = { tile, value };
    if (!done) return;
    change(tile === "clock" ? { clockScale: value } : { musicScale: value }).then(() => (sizing = null));
  }

  const tileKeys = (e: KeyboardEvent, tile: Tile) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      chosen = chosen === tile ? null : tile;
    } else if (e.key === "Escape") chosen = null;
  };
  // The preview is the phone's Ambient drawn at its real size in dp, then shrunk to fit: same
  // screen shape, same clock and card sizes (Ambient.kt), same 24 dp from the edges.
  const screen = $derived((deckId && status.ambient[deckId]?.screen) || [851, 393]);
  let previewWidth = $state(640);
  /** What Ambient shows first: the first chosen picture (a video by its thumbnail), else the default wallpaper. */
  type Item = { name: string; path: string; video: boolean; thumb: string | null };
  let library = $state<Item[]>([]);
  $effect(() => {
    invoke<Item[]>("library_items").then((items) => (library = items));
  });
  const wallpaper = $derived.by(() => {
    const first = library.find((i) => deckId && status.ambient[deckId]?.selected.includes(i.name));
    const file = first && (first.video ? first.thumb : (first.thumb ?? first.path));
    return file ? convertFileSrc(file) : null;
  });
  /** The phone's fonts for each clock style, as near as the computer has them. */
  const CLOCK_FONTS: Record<AmbientSettings["clockStyle"], string> = {
    thin: "font-weight: 300",
    bold: "font-weight: 700",
    condensed: 'font-family: "Arial Narrow", "Helvetica Neue", sans-serif; font-stretch: condensed',
    serif: "font-family: Georgia, serif",
    mono: "font-family: Menlo, monospace",
  };
  const fullDate = $derived(now.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long", year: "numeric" }));
</script>

<h1>Ambient</h1>

{#if status.paired.length === 0}
  <p class="muted">Pair a phone first: its Ambient is set here.</p>
{:else}
  <div class="phone">
    <label
      >Phone
      <select value={deckId} onchange={(e) => (picked = e.currentTarget.value)}>
        {#each status.paired as d (d.id)}
          <option value={d.id}>{d.name}{ready(d.id) ? "" : " (not connected)"}</option>
        {/each}
      </select>
    </label>
    <label class="all"><input type="checkbox" bind:checked={sameOnAll} /> Keep the same on all phones</label>
  </div>
  <p class="muted">
    {sameOnAll
      ? "Changes go to every connected phone. Phones that aren't connected keep their own until you change them again."
      : "Each phone keeps its own settings."}
  </p>
{/if}

{#if deckId && !settings}
  <p class="muted">Connect this phone (USB, or Wi-Fi from Settings) to change its Ambient. It keeps its current settings meanwhile.</p>
{:else if settings}
  {#if error}<p class="error">{error}</p>{/if}

  <h2>Show</h2>
  <div class="row" role="radiogroup" aria-label="Show">
    {#each OVERLAYS as [label, clock, music]}
      {@const on = settings.clock === clock && settings.music === music}
      <button class="choice" class:on role="radio" aria-checked={on} onclick={() => change({ clock, music })}>{label}</button>
    {/each}
  </div>
  <p class="muted">
    {settings.music
      ? "Music: what Spotify or Apple Music is playing on this computer, with working controls. It shows only while something plays."
      : settings.clock
        ? "The clock in a corner of Ambient."
        : "Just the pictures and videos."}
  </p>

  {#if settings.music && settings.musicControls !== undefined}
    <label class="controls-option">
      <input type="checkbox" checked={settings.musicControls} onchange={(e) => change({ musicControls: e.currentTarget.checked })} />
      Show music controls on the card (shuffle, previous, play/pause, next, repeat)
    </label>
  {/if}

  <h2>Clock style</h2>
  <p class="muted">The time and the date below it both use the style.</p>
  <div class="styles" role="radiogroup" aria-label="Clock style">
    {#each CLOCK_STYLES as [value, text]}
      <button
        class={`style ${value}`}
        class:on={settings.clockStyle === value}
        role="radio"
        aria-checked={settings.clockStyle === value}
        disabled={!settings.clock}
        onclick={() => change({ clockStyle: value })}
      >
        <span class="time">{time}</span>
        <span class="date">{date}</span>
        <span class="name muted">{text}</span>
      </button>
    {/each}
  </div>
  {#if !settings.clock}<p class="muted">Show the clock (Clock or Both) to pick its style.</p>{/if}

  <h2>Position</h2>
  {#if !settings.clockAt}
    <p class="muted">Update the PocketDeck app on this phone to place the clock and music card.</p>
  {:else if tiles.length === 0}
    <p class="muted">Show the clock or music (above) to place them.</p>
  {:else}
    <div class="views" role="tablist" aria-label="Layout or preview">
      <button role="tab" aria-selected={view === "layout"} class:on={view === "layout"} onclick={() => (view = "layout")}>Layout</button>
      <button role="tab" aria-selected={view === "preview"} class:on={view === "preview"} onclick={() => { view = "preview"; chosen = null; }}>Preview</button>
    </div>
    <p class="muted">
      {view === "preview"
        ? "How Ambient looks on this phone, at its real shape and sizes."
        : chosen
          ? `Now click where the ${TILE_NAMES[chosen].toLowerCase()} should go. Esc cancels.`
          : "Drag the clock or music card to where it should sit on the phone, or click it and then a spot. Dropping one on the other swaps them."}
    </p>
    <div class="preview" bind:clientWidth={previewWidth} style={`aspect-ratio: ${screen[0]} / ${screen[1]}`}>
      <div
        class="ambient"
        class:layout={view === "layout"}
        class:placing={drag || chosen}
        inert={view === "preview"}
        role="group"
        aria-label="Ambient on the phone"
        style={`width: ${screen[0]}px; height: ${screen[1]}px; zoom: ${previewWidth / screen[0]}`}
      >
        {#if wallpaper}<img class="wall" src={wallpaper} alt="" />{/if}
        <div class="spots">
          {#each SPOTS as spot (spot)}
            <div class="spot" class:over={drag?.over === spot} data-spot={spot}>
              {#if chosen && at[chosen] !== spot}
                <button class="target" aria-label={`Put the ${TILE_NAMES[chosen].toLowerCase()} at the ${SPOT_NAMES[spot]}`} onclick={() => { place(chosen!, spot); chosen = null; }}></button>
              {/if}
            </div>
          {/each}
        </div>
        {#each tiles as [tile, spot] (tile)}
          <div class={`pin ${spot}`}>
            <button
              class="tile"
              class:picked={chosen === tile}
              class:dragging={drag?.tile === tile}
              style={`zoom: ${(tile === "clock" ? clockScale : musicScale) / 100}`}
              aria-pressed={chosen === tile}
              aria-label={`${TILE_NAMES[tile]}, at the ${SPOT_NAMES[spot]}. Click, then click a spot to move it.`}
              onpointerdown={(e) => startDrag(e, tile)}
              onpointermove={moveDrag}
              onpointerup={() => endDrag(tile)}
              onpointercancel={() => (drag = null)}
              onkeydown={(e) => tileKeys(e, tile)}
            >
              {#if tile === "clock"}
                <span class="clockface" style={CLOCK_FONTS[settings.clockStyle]}>
                  <span class="t">{time}</span>
                  <span class="d">{fullDate}</span>
                </span>
              {:else}
                <span class="card">
                  <span class="art" aria-hidden="true">
                    <svg viewBox="0 0 24 24" width="28" height="28" fill="none" stroke="rgba(255,255,255,0.55)" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zM21 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z" /></svg>
                  </span>
                  <span class="info">
                    <span class="title">Song title</span>
                    <span class="artist">Artist</span>
                    <span class="progress"><span>1:24</span><span class="track"><span></span></span><span>3:30</span></span>
                    <span class="controls" aria-hidden="true" hidden={settings.musicControls === false}>
                      <svg viewBox="0 0 24 24"><path d="M16 3h5v5M4 20L21 3M21 16v5h-5M15 15l6 6M4 4l5 5" /></svg>
                      <svg viewBox="0 0 24 24"><path d="M19 20L9 12l10-8v16zM5 19V5" /></svg>
                      <svg viewBox="0 0 24 24" class="big"><path d="M10 4H6v16h4zM18 4h-4v16h4z" /></svg>
                      <svg viewBox="0 0 24 24"><path d="M5 4l10 8-10 8V4zM19 5v14" /></svg>
                      <svg viewBox="0 0 24 24"><path d="M17 1l4 4-4 4M3 11V9a4 4 0 0 1 4-4h14M7 23l-4-4 4-4M21 13v2a4 4 0 0 1-4 4H3" /></svg>
                    </span>
                  </span>
                </span>
              {/if}
            </button>
          </div>
        {/each}
      </div>
    </div>
    {#if settings.clockScale !== undefined}
      <div class="sizes">
        {#each tiles as [tile] (tile)}
          {@const value = tile === "clock" ? clockScale : musicScale}
          <label>
            <span>{tile === "clock" ? "Clock size" : "Music card size"}</span>
            <input
              type="range"
              min="50"
              max="200"
              step="10"
              {value}
              oninput={(e) => setSize(tile, +e.currentTarget.value, false)}
              onchange={(e) => setSize(tile, +e.currentTarget.value, true)}
            />
            <output>{value}%</output>
          </label>
        {/each}
      </div>
    {/if}
  {/if}
{/if}

<style>
  .sizes {
    display: flex;
    flex-wrap: wrap;
    gap: 0.6rem 2rem;
    margin-top: 0.9rem;
    max-width: 640px;
  }
  .sizes label {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    flex: 1 1 260px;
  }
  .sizes span {
    min-width: 7.5rem;
  }
  .sizes input {
    flex: 1;
  }
  .sizes output {
    min-width: 3rem;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  /* The phone's Ambient at its real size in dp (one CSS px each), zoomed to fit. */
  .preview {
    max-width: 680px;
    border-radius: 22px;
    border: 10px solid #050607;
    box-shadow: 0 0 0 1px #2a313a, 0 18px 40px rgba(0, 0, 0, 0.45);
    overflow: hidden;
    box-sizing: content-box;
  }
  .ambient {
    position: relative;
    overflow: hidden;
    user-select: none;
    /* The phone's own wallpaper (DefaultWallpaper), shown when no picture is chosen. */
    background:
      radial-gradient(circle at 26% 30%, rgba(61, 220, 132, 0.2), transparent 45%),
      radial-gradient(circle at 76% 78%, rgba(79, 140, 255, 0.18), transparent 42%),
      radial-gradient(circle at 62% 12%, rgba(245, 181, 68, 0.08), transparent 30%),
      linear-gradient(135deg, #0b0d10, #161a21 50%, #0b0d10);
  }
  .wall {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .spots {
    position: absolute;
    inset: 0;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    grid-template-rows: repeat(3, minmax(0, 1fr));
    gap: 8px;
    padding: 8px;
  }
  .spot {
    position: relative;
    border-radius: 16px;
    border: 2px dashed transparent;
  }
  .layout .spot {
    border-color: rgba(255, 255, 255, 0.12);
  }
  .placing .spot {
    border-color: rgba(255, 255, 255, 0.28);
  }
  .ambient:not(.layout) .tile {
    cursor: default;
  }
  .controls-option {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin-top: 0.6rem;
  }
  .controls[hidden] {
    display: none;
  }
  .views {
    display: inline-flex;
    gap: 4px;
    padding: 4px;
    margin-bottom: 0.6rem;
    border-radius: 10px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .views button {
    border: 0;
    background: transparent;
    padding: 0.35rem 1rem;
    border-radius: 7px;
  }
  .views button.on {
    background: var(--accent);
    color: var(--on-accent);
  }
  .spot.over {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 16%, transparent);
  }
  .target {
    position: absolute;
    inset: 0;
    border: 0;
    border-radius: 14px;
    background: transparent;
    cursor: pointer;
  }
  .target:hover {
    background: color-mix(in srgb, var(--accent) 24%, transparent);
  }
  /* Where the phone puts each one: Modifier.align(spot).padding(24.dp). */
  .pin {
    position: absolute;
    z-index: 1;
  }
  .topLeft, .top, .topRight { top: 24px; }
  .bottomLeft, .bottom, .bottomRight { bottom: 24px; }
  .left, .center, .right { top: 50%; transform: translateY(-50%); }
  .topLeft, .left, .bottomLeft { left: 24px; }
  .topRight, .right, .bottomRight { right: 24px; }
  .top, .bottom { left: 50%; transform: translateX(-50%); }
  .center { left: 50%; transform: translate(-50%, -50%); }
  .placing .pin { pointer-events: none; }
  .placing .pin .picked, .placing .pin .dragging { pointer-events: auto; }
  .tile {
    display: block;
    padding: 0;
    border: 2px solid transparent;
    border-radius: 24px;
    background: transparent;
    color: white;
    cursor: grab;
    touch-action: none;
    text-align: left;
    outline-offset: 6px;
  }
  .tile:hover {
    border-color: rgba(255, 255, 255, 0.35);
  }
  .tile.picked {
    border-color: var(--accent);
    box-shadow: 0 0 0 5px color-mix(in srgb, var(--accent) 35%, transparent);
  }
  .tile.dragging {
    cursor: grabbing;
    opacity: 0.6;
  }
  /* ClockFace: 64 sp time at 85 %, 18 sp date at 60 %. */
  .clockface {
    display: flex;
    flex-direction: column;
    font-family: Roboto, "Helvetica Neue", system-ui, sans-serif;
    white-space: nowrap;
  }
  .clockface .t {
    font-size: 64px;
    line-height: 1.15;
    color: rgba(255, 255, 255, 0.85);
  }
  .clockface .d {
    font-size: 18px;
    color: rgba(255, 255, 255, 0.6);
  }
  /* NowPlayingCard: 320 dp of clear glass, 68 dp artwork. */
  .card {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 320px;
    box-sizing: border-box;
    padding: 10px 12px 10px 10px;
    border-radius: 22px;
    background: linear-gradient(135deg, rgba(255, 255, 255, 0.1), rgba(255, 255, 255, 0.03));
    border: 1px solid rgba(255, 255, 255, 0.3);
    backdrop-filter: blur(2px);
    font-family: Roboto, "Helvetica Neue", system-ui, sans-serif;
  }
  .art {
    flex: none;
    width: 68px;
    height: 68px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.1);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .title {
    font-size: 15px;
    font-weight: 700;
  }
  .artist {
    font-size: 12px;
    color: rgba(255, 255, 255, 0.75);
  }
  .progress {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-top: 5px;
    font-size: 10px;
    color: rgba(255, 255, 255, 0.8);
  }
  .track {
    flex: 1;
    height: 3px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.25);
    overflow: hidden;
  }
  .track span {
    display: block;
    width: 40%;
    height: 100%;
    background: white;
  }
  .controls {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .controls svg {
    width: 32px;
    height: 32px;
    padding: 7px;
    box-sizing: border-box;
    fill: none;
    stroke: white;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .controls svg.big {
    width: 38px;
    height: 38px;
  }
  /* The slider: the app's own look, all the way to both ends. */
  .sizes input[type="range"] {
    -webkit-appearance: none;
    appearance: none;
    height: 6px;
    padding: 0;
    border: 0;
    border-radius: 3px;
    background: var(--line-2);
  }
  .sizes input[type="range"]::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: white;
    border: 3px solid var(--accent);
    cursor: pointer;
  }
  .phone {
    display: flex;
    align-items: center;
    gap: 1.2rem;
    flex-wrap: wrap;
    margin-bottom: 0.2rem;
  }
  select {
    margin-left: 0.4rem;
    min-width: 220px;
    background: var(--surface-2);
    color: inherit;
    border: 1px solid var(--line-2);
    border-radius: 6px;
    padding: 0.3rem;
  }
  .row {
    display: flex;
    gap: 0.4rem;
  }
  .choice.on {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--on-accent);
  }
  .styles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: 10px;
    max-width: 800px;
  }
  .style {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.15rem;
    padding: 0.8rem 1rem;
    border: 2px solid var(--line);
    background: var(--surface);
    text-align: left;
  }
  .style.on {
    border-color: var(--accent);
  }
  .style:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .time {
    font-size: 2rem;
    color: white;
  }
  .date {
    font-size: 0.85rem;
    color: rgba(255, 255, 255, 0.65);
  }
  .name {
    font-size: 0.75rem;
    margin-top: 0.3rem;
  }
  /* Close to the phone's fonts: Roboto Light, Bold, Condensed, Noto Serif, Droid Sans Mono. */
  .thin .time,
  .thin .date {
    font-weight: 300;
  }
  .bold .time,
  .bold .date {
    font-weight: 700;
  }
  .condensed .time,
  .condensed .date {
    font-family: "Arial Narrow", "Helvetica Neue", sans-serif;
    font-stretch: condensed;
  }
  .serif .time,
  .serif .date {
    font-family: Georgia, serif;
  }
  .mono .time,
  .mono .date {
    font-family: Menlo, monospace;
  }
</style>
