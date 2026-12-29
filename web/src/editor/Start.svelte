<script lang="ts">
  import { ACCEPT } from "../pictures";
  import { MAX_SIDE, type Studio } from "./studio.svelte";

  interface Props {
    studio: Studio;
    onfile: (files: Iterable<File>) => void;
  }

  let { studio, onfile }: Props = $props();
  let picker = $state<HTMLInputElement>();
  let width = $state(1024);
  let height = $state(1024);
  let isWhite = $state(true);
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
  <button class="primary" onclick={() => picker?.click()}>
    Open a picture
  </button>
  <form
    onsubmit={(event) => {
      event.preventDefault();
      void studio.create({ width, height }, isWhite ? "#ffffff" : null);
    }}
  >
    <h3>Or begin with an empty one</h3>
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
    <label class="check">
      <input type="checkbox" bind:checked={isWhite} /> White instead of transparent
    </label>
    <button>Create</button>
  </form>
</div>

<style>
  .start,
  form {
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
  h3,
  p {
    margin: 0;
  }

  h2 {
    font-size: 20px;
  }

  h3 {
    margin-top: 1.5rem;
    font-size: 15px;
  }

  p {
    color: var(--ink-2);
  }

  .sides {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.5rem;
    text-align: start;
  }

  .sides input {
    width: 100%;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .check input {
    accent-color: var(--primary);
  }
</style>
