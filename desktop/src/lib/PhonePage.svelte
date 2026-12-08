<script lang="ts">
  import { convertFileSrc, invoke } from "@tauri-apps/api/core";
  import ConfirmButton from "./ConfirmButton.svelte";
  import { linkOf, linkText, type Status } from "./status";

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

  let library = $state<Item[]>([]);
  $effect(() => {
    invoke<Item[]>("library_items").then((items) => (library = items));
  });

  /** What it shows from the PC library (drawn), and how many it shows that only the phone has. */
  const fromPc = $derived(library.filter((i) => report?.selected.includes(i.name)));
  const phoneOnly = $derived((report?.selected.length ?? 0) - fromPc.length);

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

  <section>
    <h2>Ambient</h2>
    {#if !link}
      <p class="muted">Connect this phone (USB, or Wi-Fi from Settings) to see and change what its Ambient shows. It keeps showing its current choice meanwhile.</p>
    {:else if !report}
      <p class="muted">Waiting for the phone to report its media…</p>
    {:else}
      <p class="muted">
        Showing {report.selected.length}{phoneOnly ? ` (+${phoneOnly} picked on the phone)` : ""}.
      </p>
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
    background: #222;
  }
</style>
