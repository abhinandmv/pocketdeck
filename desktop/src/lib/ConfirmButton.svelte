<script lang="ts">
  /** A button that asks inside the window before doing something that can't be undone. */
  let {
    label,
    question,
    confirmLabel = label,
    onconfirm,
  }: { label: string; question: string; confirmLabel?: string; onconfirm: () => void | Promise<void> } = $props();

  let asking = $state(false);

  async function confirm() {
    asking = false;
    await onconfirm();
  }
</script>

{#if asking}
  <span class="ask" role="group" aria-label={question}>
    <span>{question}</span>
    <button class="danger" onclick={confirm}>{confirmLabel}</button>
    <button onclick={() => (asking = false)}>Cancel</button>
  </span>
{:else}
  <button class="danger" onclick={() => (asking = true)}>{label}</button>
{/if}

<style>
  .ask {
    display: inline-flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
  }
</style>
