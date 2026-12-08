<script lang="ts">
  import { convertFileSrc, invoke } from "@tauri-apps/api/core";
  import ConfirmButton from "./ConfirmButton.svelte";
  import { IDLE_CHOICES, linkOf, linkText, phoneUpdate, ROTATE_CHOICES, type AmbientSettings, type Status } from "./status";

  type Item = { name: string; path: string; video: boolean; thumb: string | null };

  let {
    status,
    deckId,
    onback,
    onchoose,
  }: { status: Status; deckId: string; onback: () => void; onchoose: (deckId: string) => void } = $props();

  const deck = $derived(status.paired.find((d) => d.id === deckId));
  const link = $derived(linkOf(status, deckId));
  const report = $derived(status.ambient[deckId]);
  const update = $derived(phoneUpdate(status, deckId));

  let library = $state<Item[]>([]);
  $effect(() => {
    invoke<Item[]>("library_items").then((items) => (library = items));
  });

  /** What it shows, drawn from the PC library. */
  const fromPc = $derived(library.filter((i) => report?.selected.includes(i.name)));

  let settingsError = $state<string | null>(null);

  /** Sends one change; the phone's next report (and so these controls) shows what it took. */
  async function change(patch: Partial<AmbientSettings>) {
    if (!report?.settings) return;
    settingsError = null;
    try {
      await invoke("set_ambient_settings", { deckId, settings: { ...report.settings, ...patch } });
    } catch (e) {
      settingsError = String(e);
    }
  }

  const rotateText = (s: number) => (s === 0 ? "Never" : s < 60 ? `${s} s` : `${s / 60} min`);

  async function forget() {
    await invoke("forget", { deckId });
    onback();
  }
</script>

<button class="back" onclick={onback}>‹ Phones</button>

{#if !deck}
  <p class="muted">This phone isn't paired any more.</p>
{:else}
  <header>
    <span class="dot" class:on={link}></span>
    <h1>{deck.name}</h1>
    <span class="muted">{linkText(link)}</span>
  </header>
  {#if link}
    <p class="muted version">
      PocketDeck app {report?.app_version ?? "version unknown (update the phone app)"}
      {#if update}<span class="new">{update} ↑</span>{/if}
    </p>
  {/if}
  {#if update || status.updates.phone_busy || status.updates.phone_errors.length}
    <section>
      <h2>Phone app update</h2>
      {#each status.updates.phone_errors as e}<p class="error">{e}</p>{/each}
      {#if status.updates.phone_busy}
        <p class="muted">{status.updates.phone_busy}</p>
      {:else if update && link === "usb"}
        <div class="row">
          <button class="primary" onclick={() => invoke("update_phones_now")}>Update now</button>
          <span class="muted small">Installs {update} over USB; the phone keeps its pairing, settings and media. Any other phone on USB with an older app updates too.</span>
        </div>
      {:else if update}
        <p class="muted">Plug this phone in with USB to update it to {update}.</p>
      {/if}
    </section>
  {/if}

  <section>
    <h2>Ambient</h2>
    {#if !link}
      <p class="muted">Connect this phone (USB, or Wi-Fi from Settings) to see and change what its Ambient shows. It keeps showing its current choice meanwhile.</p>
    {:else if !report}
      <p class="muted">Waiting for the phone to report its media…</p>
    {:else}
      <p class="muted">Showing {report.selected.length}.</p>
      {#if fromPc.length}
        <div class="strip">
          {#each fromPc as item (item.name)}
            {#if item.video && !item.thumb}
              <video src={`${convertFileSrc(item.path)}#t=0.1`} preload="metadata" muted></video>
            {:else}
              <img src={convertFileSrc(item.thumb ?? item.path)} alt="" loading="lazy" />
            {/if}
          {/each}
        </div>
      {/if}
      <button onclick={() => onchoose(deckId)}>Choose in Media library</button>
    {/if}
  </section>

  {#if link && report?.settings}
    {@const s = report.settings}
    <section>
      <h2>Display</h2>
      {#if settingsError}<p class="error">{settingsError}</p>{/if}
      <div class="row" role="radiogroup" aria-label="Show">
        {#each [["auto", "Auto"], ["keysOnly", "Keys only"], ["ambientOnly", "Ambient only"]] as [value, text]}
          <button class="choice" class:on={s.mode === value} aria-pressed={s.mode === value} onclick={() => change({ mode: value as AmbientSettings["mode"] })}
            >{text}</button
          >
        {/each}
      </div>
      <p class="muted">
        {s.mode === "auto"
          ? "Keys while they're used; Ambient after a while untouched or when this computer is away."
          : s.mode === "keysOnly"
            ? "Always the Keys."
            : "Always Ambient, like a live wallpaper."}
      </p>
      {#if s.mode === "auto"}
        <label
          >Switch to Ambient after
          <select value={s.idleMinutes} onchange={(e) => change({ idleMinutes: Number(e.currentTarget.value) })}>
            {#each IDLE_CHOICES as m}<option value={m}>{m} min</option>{/each}
          </select>
        </label>
      {/if}
      <label
        >Change picture every
        <select value={s.rotateSeconds} onchange={(e) => change({ rotateSeconds: Number(e.currentTarget.value) })}>
          {#each ROTATE_CHOICES as r}<option value={r}>{rotateText(r)}</option>{/each}
        </select>
      </label>
      <p class="muted">The clock and now playing are set on the <b>Ambient</b> page.</p>
    </section>
  {/if}

  <section>
    <h2>Pairing</h2>
    <p class="muted">Forgetting cuts this phone off: it has to be paired again (plug it in, or scan the QR code) to connect.</p>
    <ConfirmButton label="Forget this phone" question={`Forget ${deck.name}?`} confirmLabel="Forget" onconfirm={forget} />
  </section>
{/if}

<style>
  .back {
    margin-bottom: 1rem;
  }
  header {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  header h1 {
    margin: 0;
  }
  .new {
    margin-left: 8px;
    font-weight: 600;
    color: var(--accent);
  }
  .row button {
    flex: none;
  }
  .version {
    margin: 0.3rem 0 0;
    font-size: 0.85rem;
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
  label {
    display: block;
    margin: 0.5rem 0;
  }
  select {
    margin-left: 0.3rem;
    background: var(--surface-2);
    color: inherit;
    border: 1px solid var(--line-2);
    border-radius: 6px;
    padding: 0.25rem;
  }
  .strip {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 0.75rem;
    max-width: 700px;
  }
  .strip img,
  .strip video {
    width: 56px;
    height: 56px;
    object-fit: cover;
    border-radius: 6px;
    background: var(--surface);
  }
</style>
