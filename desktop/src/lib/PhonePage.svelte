<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import AmbientPicker from "./AmbientPicker.svelte";
  import ConfirmButton from "./ConfirmButton.svelte";
  import { linkOf, linkText, type Status } from "./status";

  let { status, deckId, onback }: { status: Status; deckId: string; onback: () => void } = $props();

  const deck = $derived(status.paired.find((d) => d.id === deckId));
  const link = $derived(linkOf(status, deckId));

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
    {#if link}
      <AmbientPicker {deckId} report={status.ambient[deckId]} />
    {:else}
      <p class="muted">Connect this phone (USB, or Wi-Fi from Settings) to choose what its Ambient shows. It keeps showing its current choice meanwhile.</p>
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
</style>
