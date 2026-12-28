<script lang="ts">
  import Icon from "./Icon.svelte";
  import * as api from "./api";
  import { fromField, stateOf, toField } from "./schedule";

  interface Props {
    /** Something is different for the users. */
    onchange: () => void;
    onclose: () => void;
  }

  let { onchange, onclose }: Props = $props();

  let items = $state.raw<api.Announcement[] | null>(null);
  const rows = $derived(
    items?.map((item) => ({ item, state: stateOf(item, Date.now()) })) ?? [],
  );
  /** Null while a new one is written. */
  let editing = $state<number | null>(null);
  let text = $state("");
  let kind = $state<api.Draft["kind"]>("info");
  let start = $state("");
  let end = $state("");
  let deleting = $state<number | null>(null);
  let problem = $state("");
  let busy = $state(false);
  let field = $state<HTMLTextAreaElement>();

  const names = { planned: "Planned", visible: "Visible", over: "Over" };
  const format = new Intl.DateTimeFormat(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });

  function times({ starts_at, ends_at }: api.Announcement): string {
    const from = starts_at === null ? "" : `from ${format.format(starts_at)}`;
    const to = ends_at === null ? "" : `until ${format.format(ends_at)}`;
    return `${from} ${to}`.trim();
  }

  function open(dialog: HTMLDialogElement): void {
    dialog.showModal();
  }

  function edit(item: api.Announcement | null): void {
    editing = item?.id ?? null;
    text = item?.text ?? "";
    kind = item?.kind ?? "info";
    start = toField(item?.starts_at ?? null);
    end = toField(item?.ends_at ?? null);
    problem = "";
  }

  /** Runs a change and shows the new list. */
  async function run(change?: () => Promise<void>): Promise<void> {
    busy = true;
    problem = "";
    try {
      await change?.();
      items = await api.getAllAnnouncements();
    } catch (error) {
      problem = api.explain(error);
    } finally {
      busy = false;
    }
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const starts_at = fromField(start);
    const ends_at = fromField(end);
    if (starts_at !== null && ends_at !== null && ends_at <= starts_at) {
      problem = "The end has to be after the start.";
      return;
    }
    await run(async () => {
      await api.saveAnnouncement(editing, { text, kind, starts_at, ends_at });
      edit(null);
      onchange();
    });
  }

  async function remove(id: number): Promise<void> {
    deleting = null;
    await run(async () => {
      await api.deleteAnnouncement(id);
      if (editing === id) {
        edit(null);
      }
      onchange();
    });
  }

  void run();
</script>

<dialog {@attach open} {onclose} aria-labelledby="announcements-title">
  <header>
    <h2 id="announcements-title">Announcements</h2>
    <form method="dialog">
      <button class="icon" aria-label="Close"><Icon name="close" /></button>
    </form>
  </header>
  <p class="help">
    All users see them at the top of the page. Who has closed one sees it again
    after you change it.
  </p>
  <form class="editor" onsubmit={save}>
    <div class="wide">
      <label for="announcement-text">
        {editing === null ? "New announcement" : "Change the announcement"},
        with Markdown
      </label>
      <textarea
        id="announcement-text"
        bind:this={field}
        bind:value={text}
        rows="3"
        maxlength="2000"
        required></textarea>
    </div>
    <div>
      <label for="announcement-kind">Kind</label>
      <select id="announcement-kind" bind:value={kind}>
        <option value="info">Information</option>
        <option value="warning">Warning</option>
      </select>
    </div>
    <div>
      <label for="announcement-start">Start (optional)</label>
      <input id="announcement-start" type="datetime-local" bind:value={start} />
    </div>
    <div>
      <label for="announcement-end">End (optional)</label>
      <input id="announcement-end" type="datetime-local" bind:value={end} />
    </div>
    <div class="buttons wide">
      {#if editing !== null}
        <button type="button" onclick={() => edit(null)}>Cancel</button>
      {/if}
      <button class="primary" disabled={busy || !text.trim()}>
        {editing === null ? "Publish" : "Save"}
      </button>
    </div>
  </form>
  {#if problem}
    <p role="alert">{problem}</p>
  {/if}
  {#if items === null}
    {#if busy}
      <p class="help" role="status">Loading…</p>
    {/if}
  {:else if items.length === 0}
    <p class="help">There are no announcements.</p>
  {:else}
    <ul>
      {#each rows as { item, state } (item.id)}
        <li class={{ current: item.id === editing }}>
          <div class="about">
            <span class={["state", state]}>{names[state]}</span>
            {#if item.kind === "warning"}
              <span class="is-warning">Warning</span>
            {/if}
            <span>{times(item)}</span>
          </div>
          <p>{item.text}</p>
          <div class="buttons">
            {#if deleting === item.id}
              <button onclick={() => (deleting = null)}>Keep</button>
              <button
                class="danger"
                disabled={busy}
                onclick={() => remove(item.id)}
              >
                Delete for good
              </button>
            {:else}
              <button
                onclick={() => {
                  edit(item);
                  field?.focus();
                }}
              >
                Change
              </button>
              <button onclick={() => (deleting = item.id)}>Delete</button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</dialog>

<style>
  dialog {
    width: min(42rem, calc(100vw - 2rem));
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

  .help {
    margin: 0.25rem 0 1rem;
    color: var(--ink-2);
    font-size: 13px;
  }

  .editor {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 0.75rem;
  }

  .wide {
    grid-column: 1 / -1;
  }

  textarea,
  select,
  input {
    display: block;
    width: 100%;
    height: 2.5rem;
    margin-top: 0.25rem;
    padding: 0.4rem 0.6rem;
    border: 1px solid var(--axis);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
  }

  textarea {
    height: auto;
    resize: vertical;
  }

  .buttons {
    display: flex;
    justify-content: end;
    gap: 0.5rem;
  }

  [role="alert"] {
    margin-top: 1rem;
  }

  ul {
    display: grid;
    gap: 0.5rem;
    margin: 1rem 0 0;
    padding: 0;
    list-style: none;
  }

  li {
    padding: 0.75rem;
    border: 1px solid var(--grid);
    border-radius: 6px;
  }

  li.current {
    border-color: var(--accent);
  }

  li p {
    margin: 0.25rem 0 0.5rem;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  li button {
    padding: 0.2rem 0.6rem;
    font-size: 13px;
  }

  .about {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
    color: var(--ink-2);
    font-size: 13px;
  }

  .state {
    font-weight: 600;
  }

  .visible {
    color: var(--good);
  }

  .is-warning {
    color: var(--warning);
  }

  .danger {
    border-color: var(--critical);
    color: var(--critical);
  }

  @media (max-width: 36rem) {
    .editor {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
