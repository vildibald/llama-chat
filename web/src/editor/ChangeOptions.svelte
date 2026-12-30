<script lang="ts">
  import Spinner from "../Spinner.svelte";
  import type { Drawing } from "./drawing.svelte";
  import type { Studio } from "./studio.svelte";

  let { drawing, studio }: { drawing: Drawing; studio: Studio } = $props();

  const { change } = $derived(studio);
  const { options } = $derived(drawing);
  const hint = $derived(change.hint(drawing));
</script>

{#if change.result}
  <label>
    <span>Before and after</span>
    <input type="range" min="0" max="1" step="0.01" bind:value={change.split} />
  </label>
  <button
    class="primary"
    data-hint="Takes over the result and saves it as a new version. Undo brings the old picture back."
    disabled={studio.busy}
    onclick={() => studio.keep()}
  >
    Keep
  </button>
  <div class="buttons">
    <button
      data-hint="Asks the model again, with the same description."
      onclick={() => change.run(drawing)}
    >
      Try again
    </button>
    <button
      data-hint="Throws the result away. The picture stays as it was."
      onclick={() => change.discard()}
    >
      Discard
    </button>
  </div>
{:else if change.working}
  <p role="status"><Spinner /> The model is working…</p>
  <button
    data-hint="Stops the model. The picture stays as it was."
    onclick={() => change.stop()}
  >
    Cancel
  </button>
{:else}
  <label class="check">
    <input type="checkbox" bind:checked={options.removes} /> Take away from the mark
  </label>
  <button
    data-hint="Removes the whole mark. Without one, the whole picture changes."
    disabled={!drawing.marked}
    onclick={() => drawing.clearMark()}
  >
    Clear the mark
  </button>
  <form
    onsubmit={(event) => {
      event.preventDefault();
      void change.run(drawing);
    }}
  >
    <label>
      <span>Model</span>
      <select
        value={change.model("edit")}
        onchange={(event) => change.choose("edit", event.currentTarget.value)}
      >
        {#each change.models("edit") as model (model)}
          <option value={model}>{model}</option>
        {/each}
      </select>
    </label>
    <label>
      <span>What to change</span>
      <textarea rows="3" bind:value={change.prompt}></textarea>
    </label>
    <p>{hint.text}</p>
    <button
      class="primary"
      data-hint="Sends the picture to the model. You can compare the result before you keep it."
      disabled={!hint.ready}
    >
      Go
    </button>
  </form>
{/if}
{#if change.problem}
  <p role="alert">{change.problem}</p>
{/if}

<style>
  form,
  label {
    display: grid;
    gap: 0.25rem;
    min-width: 0;
  }

  form {
    gap: 0.75rem;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  input {
    margin: 0;
    padding: 0;
    accent-color: var(--primary);
  }

  textarea,
  select {
    width: 100%;
    min-width: 0;
    padding: 0.4rem 0.5rem;
    border: 1px solid var(--axis);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    /* Smaller text makes iPhones zoom in. */
    font: inherit;
    font-size: 16px;
    resize: vertical;
  }

  button {
    padding: 0.4rem 0.5rem;
  }

  .buttons {
    display: flex;
    gap: 0.5rem;
  }

  .buttons button {
    flex: 1;
  }

  p {
    margin: 0;
    color: var(--ink-2);
    font-size: 13px;
  }
</style>
