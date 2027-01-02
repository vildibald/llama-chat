<script lang="ts">
  import Icon from "./Icon.svelte";
  import ThisComputer from "./ThisComputer.svelte";
  import * as api from "./api";
  import type { Chats } from "./chats.svelte";
  import { isDesktop } from "./desktop";
  import {
    DESKTOP,
    guessSystem,
    stepsFor,
    systems,
    type System,
  } from "./computers";

  let { chats, onclose }: { chats: Chats; onclose: () => void } = $props();

  /** How often to look whether a computer has connected. */
  const REFRESH = 2000;

  let system = $state<System>(guessSystem(navigator.userAgent));
  let code = $state("");
  const steps = $derived(stepsFor(system, location.origin, code));
  let removing = $state<number | null>(null);
  let problem = $state("");
  let busy = $state(false);
  /** The command that was copied last. */
  let copied = $state("");

  const format = new Intl.DateTimeFormat(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });

  function open(dialog: HTMLDialogElement): () => void {
    dialog.showModal();
    const timer = setInterval(() => void chats.loadComputers(), REFRESH);
    return () => clearInterval(timer);
  }

  async function run(change: () => Promise<unknown>): Promise<void> {
    busy = true;
    problem = "";
    try {
      await change();
      await chats.loadComputers();
    } catch (error) {
      problem = api.explain(error);
      chats.checkSession(error);
    } finally {
      busy = false;
    }
  }

  async function remove(id: number): Promise<void> {
    removing = null;
    await run(() => api.removeComputer(id));
  }

  async function copy(command: string): Promise<void> {
    await navigator.clipboard.writeText(command);
    copied = command;
    setTimeout(() => (copied = ""), 1500);
  }

  function describe({ servers, seen_at }: api.Computer): string {
    if (servers.length > 0) {
      return servers
        .map(({ name, online }) => (online ? name : `${name} (starting)`))
        .join(", ");
    }
    return seen_at === null
      ? "Has not been connected yet"
      : `Not connected since ${format.format(seen_at)}`;
  }
</script>

{#snippet command(name: string, text: string)}
  <div class="command">
    <pre aria-label={name}>{text}</pre>
    <button onclick={() => copy(text)}>
      {copied === text ? "Copied" : "Copy"}
    </button>
  </div>
{/snippet}

<dialog {@attach open} {onclose} aria-labelledby="computers-title">
  <header>
    <h2 id="computers-title">Your computers</h2>
    <form method="dialog">
      <button class="icon" aria-label="Close"><Icon name="close" /></button>
    </form>
  </header>
  <p class="help">
    The model can work with apps on your computer that have an MCP server, such
    as Blender. Only you get their tools, and they ask before they run, except
    in YOLO mode.
  </p>
  {#if problem}
    <p role="alert">{problem}</p>
  {/if}
  {#if isDesktop}
    <ThisComputer {chats} />
  {/if}
  {#if chats.computers.computers.length > 0}
    {#if isDesktop}
      <h3>All computers</h3>
    {/if}
    <ul aria-label="Computers">
      {#each chats.computers.computers as computer (computer.id)}
        <li>
          <div class="about">
            <strong>{computer.name}</strong>
            <span
              class={{ online: computer.servers.some(({ online }) => online) }}
            >
              {describe(computer)}
            </span>
            {#if computer.allowed.length > 0}
              <span>
                Always allowed: {computer.allowed
                  .map((name) => name.replace("__", " › "))
                  .join(", ")}
              </span>
            {/if}
          </div>
          <div class="buttons">
            {#if removing === computer.id}
              <button onclick={() => (removing = null)}>Keep</button>
              <button
                class="danger"
                disabled={busy}
                onclick={() => remove(computer.id)}
              >
                Remove for good
              </button>
            {:else}
              {#if computer.allowed.length > 0}
                <button
                  disabled={busy}
                  onclick={() => run(() => api.forgetAllowed(computer.id))}
                >
                  Ask again
                </button>
              {/if}
              <button onclick={() => (removing = computer.id)}>Remove</button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
  <h3>Connect {isDesktop ? "another" : "a"} computer</h3>
  {#if !isDesktop}
    <p class="help">
      The <a href={DESKTOP} target="_blank" rel="noopener"> desktop app </a> does
      this without a terminal.
    </p>
  {/if}
  {#if code === ""}
    <p class="help">You need a terminal on that computer.</p>
    <button
      class="primary"
      disabled={busy}
      onclick={() => run(async () => (code = await api.addPairingCode()))}
    >
      Show the steps
    </button>
  {:else}
    <div class="system">
      <label for="computer-system">System of the computer</label>
      <select id="computer-system" bind:value={system}>
        {#each Object.entries(systems) as [id, { name }] (id)}
          <option value={id}>{name}</option>
        {/each}
      </select>
    </div>
    <ol>
      <li>
        Download <a href={steps.link} rel="noopener">{steps.file}</a>, and open
        a terminal in the folder where it is.
      </li>
      <li>
        Connect the computer. The code works once and for 10 minutes.
        {@render command("Connect", steps.pair)}
      </li>
      <li>
        Add an MCP server, with a name and the command that starts it. For
        Blender:
        {@render command("Add a server", steps.add)}
      </li>
      <li>
        Start it. Its tools are there as long as this runs.
        {@render command("Start", steps.run)}
      </li>
    </ol>
    <p class="help">
      More about this, and about Blender, is in the <a
        href="https://github.com/vildibald/llama-chat/blob/main/docs/computers.md"
        target="_blank"
        rel="noopener"
      >
        documentation
      </a>.
    </p>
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

  h2,
  h3 {
    margin: 0;
    font-size: 17px;
  }

  h3 {
    margin-top: 1.25rem;
    font-size: 15px;
  }

  .help {
    margin: 0.25rem 0 1rem;
    color: var(--ink-2);
    font-size: 13px;
  }

  ul {
    display: grid;
    gap: 0.5rem;
    margin: 1rem 0 0;
    padding: 0;
    list-style: none;
  }

  ul li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.75rem;
    border: 1px solid var(--grid);
    border-radius: 6px;
  }

  .about {
    display: grid;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .about span {
    color: var(--ink-2);
    font-size: 13px;
  }

  .about .online {
    color: var(--good);
  }

  .buttons {
    display: flex;
    gap: 0.5rem;
    margin-left: auto;
  }

  .buttons button,
  .command button {
    padding: 0.2rem 0.6rem;
    font-size: 13px;
  }

  .danger {
    border-color: var(--critical);
    color: var(--critical);
  }

  .system {
    margin-top: 0.5rem;
  }

  select {
    display: block;
    max-width: 100%;
    margin-top: 0.25rem;
    padding: 0.4rem 0.6rem;
    border: 1px solid var(--axis);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
  }

  ol {
    display: grid;
    gap: 0.75rem;
    margin: 1rem 0;
    padding-left: 1.25rem;
    overflow-wrap: anywhere;
  }

  .command {
    display: flex;
    align-items: start;
    gap: 0.5rem;
    margin-top: 0.25rem;
    padding: 0.5rem;
    border-radius: 6px;
    background: var(--plane);
  }

  pre {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-size: 13px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
