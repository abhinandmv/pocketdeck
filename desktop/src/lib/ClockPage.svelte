<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { CLOCK_STYLES, linkOf, type AmbientSettings, type Status } from "./status";

  /** Ambient's clock on each phone: shown or not, and its style. The phone keeps the settings. */
  let { status }: { status: Status } = $props();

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

</script>

<h1>Clock</h1>

{#if status.paired.length === 0}
  <p class="muted">Pair a phone first: its Ambient clock is set here.</p>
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
      : "Each phone keeps its own clock settings."}
  </p>
{/if}

{#if deckId && !settings}
  <p class="muted">Connect this phone (USB, or Wi-Fi from Settings) to change its clock. It keeps showing its current clock meanwhile.</p>
{:else if settings}
  {#if error}<p class="error">{error}</p>{/if}

  <label class="switch">
    <input type="checkbox" checked={settings.clock} onchange={(e) => change({ clock: e.currentTarget.checked })} />
    Show the clock on Ambient
  </label>

  <h2>Style</h2>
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
  {#if !settings.clock}<p class="muted">Turn the clock on to pick its style.</p>{/if}
{/if}

<style>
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
    background: #2a2a2a;
    color: inherit;
    border: 1px solid #444;
    border-radius: 6px;
    padding: 0.3rem;
  }
  .switch {
    display: block;
    margin: 0.5rem 0;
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
    border: 2px solid #333;
    background: #111;
    text-align: left;
  }
  .style.on {
    border-color: #3ddc84;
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
