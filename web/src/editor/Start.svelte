<script lang="ts">
  import Spinner from "../Spinner.svelte";
  import { SIZES } from "../models";
  import { ACCEPT } from "../pictures";
  import { MAX_SIDE } from "./change.svelte";
  import type { Studio } from "./studio.svelte";

  interface Props {
    studio: Studio;
    onfile: (files: Iterable<File>) => void;
  }

  let { studio, onfile }: Props = $props();
  let picker = $state<HTMLInputElement>();
  let dialog = $state<HTMLDialogElement>();
  const { change } = $derived(studio);
  const models = $derived(change.models("make"));

  /** Without "Any size", because an empty picture needs one. */
  const sizes = SIZES.image.filter(([size]) => size);
  let preset = $state("1024x1024");
  let width = $state(1024);
  let height = $state(1024);
  let isWhite = $state(true);
  let prompt = $state("");
  const hasPrompt = $derived(models.length > 0 && prompt.trim() !== "");

  // Nobody would see the result.
  $effect(() => () => change.stop());

  function setPreset(size: string): void {
    preset = size;
    const [x, y] = size.split("x").map(Number);
    if (x && y) {
      [width, height] = [x, y];
    }
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const size = { width, height };
    if (hasPrompt) {
      await studio.make(prompt.trim(), size);
    } else {
      await studio.create(size, isWhite ? "#ffffff" : null);
    }
  }
</script>

<div class="start">
  <h2>Edit a picture</h2>
  <p>Open one, drop it here, or paste it.</p>
  <input
    bind:this={picker}
    type="file"
    accept={ACCEPT}
    hidden
    onchange={(event) => onfile(event.currentTarget.files ?? [])}
  />
  <button
    class="primary"
    data-hint="Opens a PNG, JPEG or WebP file from this device."
    onclick={() => picker?.click()}
  >
    Open a picture
  </button>
  <button
    data-hint={models.length > 0
      ? "Begins with an empty picture, or with one that a model makes from your description."
      : "Begins with an empty picture."}
    onclick={() => dialog?.showModal()}
  >
    Create a picture
  </button>
</div>

<dialog
  bind:this={dialog}
  class="card"
  aria-labelledby="create-title"
  onclose={() => change.reset()}
>
  <h2 id="create-title">Create a picture</h2>
  <form onsubmit={submit}>
    <fieldset disabled={change.working}>
      {#if models.length > 0}
        <label>
          Description (optional)
          <textarea
            rows="3"
            placeholder="Leave it empty to begin with an empty picture."
            bind:value={prompt}></textarea>
        </label>
      {/if}
      {#if hasPrompt}
        <label>
          Model
          <select
            value={change.model("make")}
            onchange={(event) =>
              change.choose("make", event.currentTarget.value)}
          >
            {#each models as model (model)}
              <option value={model}>{model}</option>
            {/each}
          </select>
        </label>
      {/if}
      <label>
        Size
        <select
          value={preset}
          onchange={(event) => setPreset(event.currentTarget.value)}
        >
          {#each sizes as [size, name] (size)}
            <option value={size}>{name} ({size.replace("x", " × ")})</option>
          {/each}
          <option value="own">Own size</option>
        </select>
      </label>
      {#if preset === "own"}
        <div class="sides">
          <label>
            Width
            <input
              type="number"
              min="1"
              max={MAX_SIDE}
              required
              bind:value={width}
            />
          </label>
          <label>
            Height
            <input
              type="number"
              min="1"
              max={MAX_SIDE}
              required
              bind:value={height}
            />
          </label>
        </div>
      {/if}
      {#if !hasPrompt}
        <label class="check">
          <input type="checkbox" bind:checked={isWhite} /> White instead of transparent
        </label>
      {/if}
    </fieldset>
    {#if change.working}
      <p role="status"><Spinner /> The model is working…</p>
    {:else if change.problem}
      <p role="alert">{change.problem}</p>
    {/if}
    <div class="buttons">
      <button
        type="button"
        data-hint="Closes this window. A model that is working stops."
        onclick={() => dialog?.close()}
      >
        Cancel
      </button>
      <button
        class="primary"
        data-hint={hasPrompt
          ? "The model makes a picture from your description."
          : "Creates an empty picture."}
        disabled={change.working}
      >
        {hasPrompt ? "Generate" : "Create"}
      </button>
    </div>
  </form>
</dialog>

<style>
  .start,
  form,
  fieldset {
    display: grid;
    gap: 0.75rem;
  }

  .start {
    align-self: center;
    justify-self: center;
    width: min(20rem, calc(100% - 2rem));
    padding: 1rem 0;
    text-align: center;
  }

  h2,
  p {
    margin: 0;
  }

  h2 {
    font-size: 20px;
  }

  p {
    color: var(--ink-2);
  }

  dialog {
    width: min(26rem, calc(100vw - 2rem));
    color: var(--ink);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 40%);
  }

  dialog h2 {
    margin-bottom: 1rem;
    font-size: 17px;
  }

  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  label {
    display: grid;
    gap: 0.25rem;
  }

  textarea,
  select {
    width: 100%;
    padding: 0.5rem;
    border: 1px solid var(--axis);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    /* Smaller text makes iPhones zoom in. */
    font: inherit;
    font-size: 16px;
    resize: vertical;
  }

  .sides {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.5rem;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .check input {
    width: auto;
    accent-color: var(--primary);
  }

  .buttons {
    display: flex;
    justify-content: end;
    gap: 0.5rem;
  }

  .buttons button {
    width: auto;
  }
</style>
