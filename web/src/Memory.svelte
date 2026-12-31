<script lang="ts">
  import Icon from "./Icon.svelte";
  import * as api from "./api";
  import type { Chats } from "./chats.svelte";

  let { chats, onclose }: { chats: Chats; onclose: () => void } = $props();

  let memory = $state.raw<api.Memory | null>(null);
  let text = $state("");
  /** The note that is changed. */
  let editing = $state<number | null>(null);
  let changed = $state("");
  /** The note that will be deleted after another click, or all. */
  let deleting = $state<number | "all" | null>(null);
  let problem = $state("");
  let busy = $state(false);

  function open(dialog: HTMLDialogElement): void {
    dialog.showModal();
  }

  function focus(field: HTMLTextAreaElement): void {
    field.focus();
  }

  /** Runs a change and shows what there is then. */
  async function run(change?: () => Promise<void>): Promise<void> {
    busy = true;
    problem = "";
    try {
      await change?.();
    } catch (error) {
      problem = api.explain(error);
    }
    try {
      memory = await api.getMemory();
    } catch (error) {
      problem = api.explain(error);
    } finally {
      busy = false;
    }
  }

  const turn = (on: boolean): Promise<void> =>
    run(async () => {
      await api.setMemory(on);
      await chats.loadTools();
    });

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    await run(async () => {
      await api.saveNote(null, text);
      text = "";
    });
  }

  async function change(event: SubmitEvent, id: number): Promise<void> {
    event.preventDefault();
    await run(async () => {
      await api.saveNote(id, changed);
      editing = null;
    });
  }

  async function remove(id: number | null): Promise<void> {
    deleting = null;
    await run(() => api.deleteNote(id));
  }

  void run();
</script>

<dialog {@attach open} {onclose} aria-labelledby="memory-title">
  <header>
    <h2 id="memory-title">Memory</h2>
    <form method="dialog">
      <button class="icon" aria-label="Close"><Icon name="close" /></button>
    </form>
  </header>
  {#if memory}
    <label class="switch">
      <input
        type="checkbox"
        checked={memory.on}
        disabled={busy}
        aria-describedby="memory-help"
        onchange={(event) => void turn(event.currentTarget.checked)}
      />
      Use the memory
    </label>
    <p class="help" id="memory-help">
      The models save notes about you, get them in every conversation, and can
      search your earlier conversations. Only you see the notes. To leave out
      one conversation, switch off “memory” in its Tools menu.
      {#if !memory.on}
        Now nothing is noted, used or searched.
      {/if}
    </p>
    <form class="new" onsubmit={add}>
      <label for="memory-note">New note</label>
      <textarea
        id="memory-note"
        bind:value={text}
        rows="2"
        maxlength="300"
        placeholder="Such as: I work with Rust. Answer briefly."></textarea>
      <button class="primary" disabled={busy || !text.trim()}>Add</button>
    </form>
  {:else if busy}
    <p class="help" role="status">Loading…</p>
  {/if}
  {#if problem}
    <p role="alert">{problem}</p>
  {/if}
  {#if memory?.notes.length === 0}
    <p class="help">There are no notes yet.</p>
  {:else if memory}
    <ul aria-label="Notes">
      {#each memory.notes as note (note.id)}
        <li>
          {#if editing === note.id}
            <form onsubmit={(event) => change(event, note.id)}>
              <textarea
                {@attach focus}
                aria-label="Change the note"
                bind:value={changed}
                rows="2"
                maxlength="300"></textarea>
              <div class="buttons">
                <button type="button" onclick={() => (editing = null)}>
                  Cancel
                </button>
                <button class="primary" disabled={busy || !changed.trim()}>
                  Save
                </button>
              </div>
            </form>
          {:else}
            <p>{note.text}</p>
            <div class="buttons">
              {#if deleting === note.id}
                <button onclick={() => (deleting = null)}>Keep</button>
                <button
                  class="danger"
                  disabled={busy}
                  onclick={() => remove(note.id)}
                >
                  Delete for good
                </button>
              {:else}
                <button
                  onclick={() => {
                    editing = note.id;
                    changed = note.text;
                  }}
                >
                  Change
                </button>
                <button onclick={() => (deleting = note.id)}>Delete</button>
              {/if}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    <div class="buttons all">
      {#if deleting === "all"}
        <button onclick={() => (deleting = null)}>Keep them</button>
        <button class="danger" disabled={busy} onclick={() => remove(null)}>
          Delete all for good
        </button>
      {:else}
        <button onclick={() => (deleting = "all")}>Delete all notes</button>
      {/if}
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: min(36rem, calc(100vw - 2rem));
    max-height: calc(100dvh - 2rem);
    padding: 1.25rem;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--surface);
    color: var(--ink);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 40%);
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  h2 {
    margin: 0;
    font-size: 17px;
  }

  .switch {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin-top: 0.5rem;
    font-weight: 600;
    cursor: pointer;
  }

  input {
    flex: none;
    margin: 0;
    accent-color: var(--primary);
  }

  .help {
    margin: 0.25rem 0 1rem;
    color: var(--ink-2);
    font-size: 13px;
  }

  .new {
    display: grid;
    gap: 0.5rem;
    justify-items: end;
  }

  .new label {
    justify-self: start;
  }

  textarea {
    display: block;
    width: 100%;
    padding: 0.4rem 0.6rem;
    border: 1px solid var(--axis);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
    resize: vertical;
  }

  [role="alert"] {
    margin-top: 1rem;
  }

  ul {
    display: grid;
    gap: 0.5rem;
    margin: 1rem 0;
    padding: 0;
    list-style: none;
  }

  li {
    padding: 0.75rem;
    border: 1px solid var(--grid);
    border-radius: 6px;
  }

  li p {
    margin: 0 0 0.5rem;
    overflow-wrap: anywhere;
  }

  .buttons {
    display: flex;
    justify-content: end;
    gap: 0.5rem;
  }

  li form .buttons {
    margin-top: 0.5rem;
  }

  .buttons button {
    padding: 0.2rem 0.6rem;
    font-size: 13px;
  }

  .danger {
    border-color: var(--critical);
    color: var(--critical);
  }
</style>
