<script lang="ts">
  import Icon from "./Icon.svelte";

  interface Entry {
    id: string;
    name: string;
    href: string;
    busy?: boolean;
    /** Something waits for the user. */
    asking?: boolean;
  }

  interface Props {
    entries: Entry[];
    current: string | null;
    /** Such as "conversation". */
    kind: string;
    onopen: (id: string) => void;
    onrename: (id: string, name: string) => void;
    ondelete: (id: string) => void;
  }

  let { entries, current, kind, onopen, onrename, ondelete }: Props = $props();
  let renaming = $state<string | null>(null);
  let text = $state("");
  let deleting = $state.raw<Entry | null>(null);
  let dialog = $state<HTMLDialogElement>();

  function open(event: MouseEvent, id: string): void {
    // Lets the browser open other tabs and windows.
    if (event.ctrlKey || event.metaKey || event.shiftKey) {
      return;
    }
    event.preventDefault();
    onopen(id);
  }

  function rename(entry: Entry): void {
    renaming = entry.id;
    text = entry.name;
  }

  function save(): void {
    const id = renaming;
    renaming = null;
    const name = text.trim();
    const before = entries.find((entry) => entry.id === id)?.name;
    if (id !== null && name && name !== before) {
      onrename(id, name);
    }
  }

  function askToDelete(entry: Entry): void {
    deleting = entry;
    dialog?.showModal();
  }

  function remove(): void {
    if (deleting) {
      ondelete(deleting.id);
    }
    dialog?.close();
  }

  function focus(input: HTMLInputElement): void {
    input.focus();
    input.select();
  }
</script>

<ul>
  {#each entries as entry (entry.id)}
    <li class={{ current: entry.id === current }}>
      {#if renaming === entry.id}
        <input
          {@attach focus}
          bind:value={text}
          aria-label="Title"
          maxlength="200"
          onblur={save}
          onkeydown={(event) => {
            if (event.key === "Enter") {
              save();
            } else if (event.key === "Escape") {
              renaming = null;
            }
          }}
        />
      {:else}
        <a
          href={entry.href}
          title={entry.name}
          aria-current={entry.id === current ? "page" : undefined}
          onclick={(event) => open(event, entry.id)}
        >
          {entry.name}
        </a>
        {#if entry.asking}
          <span class="asking">Waits for you</span>
        {:else if entry.busy}
          <span class="running" role="img" aria-label="Is being answered"
          ></span>
        {/if}
        <span class="actions">
          <button
            class="icon"
            aria-label="Rename {entry.name}"
            onclick={() => rename(entry)}
          >
            <Icon name="edit" />
          </button>
          <button
            class="icon"
            aria-label="Delete {entry.name}"
            onclick={() => askToDelete(entry)}
          >
            <Icon name="delete" />
          </button>
        </span>
      {/if}
    </li>
  {/each}
</ul>

<dialog bind:this={dialog} class="card" aria-labelledby="delete-title">
  <h2 id="delete-title">Delete this {kind}?</h2>
  <p>“{deleting?.name ?? ""}” will be gone for good.</p>
  <div class="buttons">
    <button onclick={() => dialog?.close()}>Cancel</button>
    <button class="danger" onclick={remove}>Delete</button>
  </div>
</dialog>

<style>
  ul {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    border-radius: 6px;
  }

  li:hover,
  li:focus-within {
    background: var(--plane);
  }

  .current,
  .current:hover {
    background: var(--track);
  }

  li a {
    flex: 1;
    min-width: 0;
    padding: 0.4rem 0.75rem;
    overflow: hidden;
    color: var(--ink);
    text-decoration: none;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  li a:focus-visible {
    outline-offset: -2px;
  }

  li input {
    width: 100%;
    padding: 0.35rem 0.7rem;
  }

  /* Takes no room from the name until it is needed. */
  .actions {
    display: none;
  }

  li:hover .actions,
  li:focus-within .actions,
  .current .actions {
    display: flex;
  }

  .running {
    flex: none;
    width: 0.5rem;
    height: 0.5rem;
    margin: 0 0.5rem;
    border-radius: 50%;
    background: var(--accent);
    animation: pulse 1.2s ease-in-out infinite alternate;
  }

  .asking {
    flex: none;
    margin: 0 0.5rem;
    color: var(--accent);
    font-size: 13px;
  }

  @keyframes pulse {
    to {
      opacity: 0.25;
    }
  }

  dialog {
    width: min(24rem, calc(100vw - 2rem));
    color: var(--ink);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 40%);
  }

  h2,
  dialog p {
    margin: 0 0 1rem;
    overflow-wrap: anywhere;
  }

  h2 {
    font-size: 17px;
  }

  .buttons {
    display: flex;
    justify-content: end;
    gap: 0.5rem;
  }

  .danger {
    border-color: var(--critical);
    color: var(--critical);
  }

  @media (prefers-reduced-motion: reduce) {
    .running {
      animation: none;
    }
  }
</style>
