<script lang="ts">
  import * as api from "./api";
  import type { Chats } from "./chats.svelte";
  import * as desktop from "./desktop";

  /** The MCP servers on this computer, which the desktop app connects. */
  let { chats }: { chats: Chats } = $props();

  /** How often to look how the servers are doing. */
  const REFRESH = 1500;

  let local = $state.raw<desktop.LocalState | null>(null);
  let problem = $state("");
  let busy = $state(false);
  let removing = $state("");
  let adding = $state(false);
  let kind = $state<"command" | "address">("command");
  let name = $state("");
  let command = $state("");
  let variables = $state("");
  let address = $state("");

  /** Another device can have removed this computer. */
  const isConnected = $derived(
    chats.computers.computers.some(({ name }) => name === local?.computer),
  );

  const texts = {
    starting: "Starting",
    connected: "Connected",
    waiting: "Trying again",
    refused: "Not connected",
  };

  function explain(error: unknown): string {
    return typeof error === "string" ? error : api.explain(error);
  }

  async function look(): Promise<void> {
    try {
      local = await desktop.getState();
    } catch (error) {
      problem = explain(error);
    }
  }

  function watch(): () => void {
    void look();
    const timer = setInterval(() => void look(), REFRESH);
    return () => clearInterval(timer);
  }

  async function run(change: () => Promise<unknown>): Promise<void> {
    busy = true;
    problem = "";
    try {
      await change();
      await chats.loadComputers();
    } catch (error) {
      problem = explain(error);
      chats.checkSession(error);
    } finally {
      await look();
      busy = false;
    }
  }

  const connect = (): Promise<void> =>
    run(async () => desktop.pair(await api.addPairingCode()));

  /** What the user has written, or null if something is wrong with it. */
  function read(): desktop.NewServer | null {
    if (kind === "address") {
      return { name, url: address.trim() };
    }
    const [program, ...args] = desktop.splitCommand(command) ?? [];
    if (!program) {
      problem = "A quote in the command has no end, or the command is missing.";
      return null;
    }
    const env = desktop.readVariables(variables);
    if (!env) {
      problem = "Write each variable on a line of its own, as NAME=value.";
      return null;
    }
    return { name, command: program, args, env };
  }

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const server = read();
    if (!server) {
      return;
    }
    await run(async () => {
      if (await desktop.addServer(server)) {
        adding = false;
        name = command = variables = address = "";
      }
    });
  }

  async function toggleControl(
    box: HTMLInputElement,
    enabled: boolean,
  ): Promise<void> {
    await run(() => desktop.setControl(enabled));
    // The user can have said no to the app.
    box.checked = local?.control?.enabled ?? false;
  }

  async function remove(name: string): Promise<void> {
    removing = "";
    await run(() => desktop.removeServer(name));
  }
</script>

<section {@attach watch} aria-labelledby="this-computer">
  <h3 id="this-computer">This computer</h3>
  {#if problem}
    <p role="alert">{problem}</p>
  {/if}
  {#if local}
    {#if local.problem}
      <p role="alert">{local.problem}</p>
    {/if}
    {#if isConnected}
      <p class="help">
        It is called {local.computer}. Its servers stay connected when you close
        the window, until you quit the app.
      </p>
    {:else}
      <p class="help">
        Connect it to use the MCP servers on it in your conversations.
      </p>
      <button class="primary" disabled={busy} onclick={connect}>
        Connect this computer
      </button>
    {/if}
    {#if local.control}
      {const { enabled, obstacle } = $derived(local.control)}
      <label class="control">
        <input
          type="checkbox"
          checked={enabled}
          disabled={busy || (obstacle !== null && !enabled)}
          aria-describedby="about-control"
          onchange={(event) => toggleControl(event.currentTarget, !enabled)}
        />
        Let models use the screen, mouse and keyboard
      </label>
      <p class="help" id="about-control">
        {#if obstacle !== null}
          Not possible here: {obstacle}.
        {:else}
          You are asked in each answer. A golden border shows when a model is in
          control, and this window is hidden until it has finished.
        {/if}
      </p>
    {/if}
    {#if local.servers.length > 0}
      <ul aria-label="MCP servers on this computer">
        {#each local.servers as server (server.name)}
          <li>
            <label>
              <input
                type="checkbox"
                checked={!server.disabled}
                disabled={busy}
                onchange={() =>
                  run(() => desktop.setDisabled(server.name, !server.disabled))}
              />
              <span class="about">
                <strong>{server.name}</strong>
                <span>{server.about}</span>
                {#if server.status}
                  <span class={{ online: server.status === "connected" }}>
                    {texts[server.status]}{server.reason
                      ? `: ${server.reason}`
                      : ""}
                  </span>
                {/if}
              </span>
            </label>
            <div class="buttons">
              {#if removing === server.name}
                <button onclick={() => (removing = "")}>Keep</button>
                <button
                  class="danger"
                  disabled={busy}
                  onclick={() => remove(server.name)}
                >
                  Remove for good
                </button>
              {:else}
                <button
                  aria-label="Remove {server.name}"
                  onclick={() => (removing = server.name)}
                >
                  Remove
                </button>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
    {/if}
    {#if adding}
      <form onsubmit={add}>
        <label>
          Name
          <input bind:value={name} required placeholder="blender" />
        </label>
        <label>
          Kind
          <select bind:value={kind}>
            <option value="command">A program that the app starts</option>
            <option value="address">A server that runs already</option>
          </select>
        </label>
        {#if kind === "command"}
          <label>
            Command
            <input
              bind:value={command}
              required
              spellcheck="false"
              placeholder="uvx mcp-for-blender"
            />
          </label>
          <label>
            Variables, if it needs some
            <textarea
              bind:value={variables}
              rows="2"
              spellcheck="false"
              placeholder="NAME=value"></textarea>
          </label>
        {:else}
          <label>
            Address
            <input
              bind:value={address}
              type="url"
              required
              placeholder="http://localhost:3000/mcp"
            />
          </label>
        {/if}
        <div class="buttons">
          <button type="button" onclick={() => (adding = false)}>Cancel</button>
          <button class="primary" disabled={busy}>Add</button>
        </div>
      </form>
    {:else}
      <div class="buttons">
        <button onclick={() => (adding = true)}>Add an MCP server</button>
        <button disabled={busy} onclick={() => run(desktop.changeServer)}>
          Use another llama-chat
        </button>
      </div>
    {/if}
  {/if}
</section>

<style>
  section {
    margin-top: 1rem;
  }

  h3 {
    margin: 0;
    font-size: 15px;
  }

  .help {
    margin: 0.25rem 0 0.5rem;
    color: var(--ink-2);
    font-size: 13px;
  }

  ul {
    display: grid;
    gap: 0.5rem;
    margin: 0.5rem 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.75rem;
    border: 1px solid var(--grid);
    border-radius: 6px;
  }

  li label {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    min-width: 0;
    cursor: pointer;
  }

  .control {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    margin-top: 0.75rem;
    cursor: pointer;
  }

  .control input,
  li input {
    flex: none;
    margin: 0;
    accent-color: var(--primary);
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
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  li .buttons {
    margin-left: auto;
  }

  .buttons button {
    padding: 0.2rem 0.6rem;
    font-size: 13px;
  }

  .danger {
    border-color: var(--critical);
    color: var(--critical);
  }

  form {
    display: grid;
    gap: 0.75rem;
    margin-top: 0.5rem;
  }

  form label {
    display: grid;
    gap: 0.25rem;
    font-size: 13px;
  }

  select,
  textarea {
    padding: 0.4rem 0.6rem;
    border: 1px solid var(--axis);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
  }

  textarea {
    resize: vertical;
  }
</style>
