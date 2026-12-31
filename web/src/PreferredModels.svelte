<script lang="ts">
  import Icon from "./Icon.svelte";
  import * as api from "./api";
  import type { Chats } from "./chats.svelte";
  import type { Preferred } from "./models";

  let { chats, onclose }: { chats: Chats; onclose: () => void } = $props();

  const works: { work: keyof Preferred; name: string }[] = [
    { work: "make_image", name: "New pictures" },
    { work: "edit_image", name: "Changed pictures" },
    { work: "make_video", name: "Videos" },
  ];

  let chosen = $state<Preferred | null>(null);
  let problem = $state("");
  let busy = $state(false);

  /** With the saved one, which can be gone. */
  function choices(work: keyof Preferred, saved: string): [string, string][] {
    const able = chats.models.filter(({ can }) => can.includes(work));
    const names = able.map(({ id }): [string, string] => [id, id]);
    return !saved || able.some(({ id }) => id === saved)
      ? names
      : [[saved, `${saved} (not available)`], ...names];
  }

  function open(dialog: HTMLDialogElement): void {
    dialog.showModal();
  }

  async function run(work: () => Promise<void>): Promise<void> {
    busy = true;
    problem = "";
    try {
      await work();
    } catch (error) {
      problem = api.explain(error);
    } finally {
      busy = false;
    }
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const models = chosen;
    if (!models) {
      return;
    }
    await run(async () => {
      await api.setPreferred(models);
      await chats.loadModels();
      onclose();
    });
  }

  void run(async () => {
    chosen = await api.getPreferred();
  });
</script>

<dialog {@attach open} {onclose} aria-labelledby="preferred-title">
  <header>
    <h2 id="preferred-title">Preferred models</h2>
    <form method="dialog">
      <button class="icon" aria-label="Close"><Icon name="close" /></button>
    </form>
  </header>
  <p class="help">
    For all users, as long as they do not choose a model themselves. The chat
    model still takes another one if the user asks for it, or if its name fits
    better, such as an upscaler to upscale a picture.
  </p>
  {#if chosen}
    <form class="models" onsubmit={save}>
      {#each works as { work, name } (work)}
        <label>
          {name}
          <select bind:value={chosen[work]}>
            <option value="">None, the chat model chooses</option>
            {#each choices(work, chosen[work]) as [id, text] (id)}
              <option value={id}>{text}</option>
            {/each}
          </select>
        </label>
      {/each}
      <div class="buttons">
        <button type="button" onclick={onclose}>Cancel</button>
        <button class="primary" disabled={busy}>Save</button>
      </div>
    </form>
  {:else if busy}
    <p class="help" role="status">Loading…</p>
  {/if}
  {#if problem}
    <p role="alert">{problem}</p>
  {/if}
</dialog>

<style>
  dialog {
    width: min(30rem, calc(100vw - 2rem));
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

  .models {
    display: grid;
    gap: 0.75rem;
  }

  select {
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

  .buttons {
    display: flex;
    justify-content: end;
    gap: 0.5rem;
  }

  [role="alert"] {
    margin-top: 1rem;
  }
</style>
