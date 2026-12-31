<script lang="ts">
  import Computers from "./Computers.svelte";
  import Menu from "./Menu.svelte";
  import type { Chats } from "./chats.svelte";

  let { chats }: { chats: Chats } = $props();
  const chat = $derived(chats.open);
  /** Whether the computers of the user are open. */
  let connecting = $state(false);
  const away = $derived(
    chats.computers.computers.filter(({ servers }) => servers.length === 0),
  );
  const isOn = (name: string): boolean => !chat.toolsOff.includes(name);
  const count = $derived(
    chats.servers
      .filter((server) => isOn(server.name))
      .flatMap((server) => server.tools)
      .filter((tool) => isOn(tool.name)).length,
  );

  const change =
    (name: string) =>
    (event: Event & { currentTarget: HTMLInputElement }): void =>
      void chat.switchTool(name, event.currentTarget.checked);
</script>

<Menu
  name="Tools"
  icon="tools"
  text={String(count)}
  label="{count} on"
  onopen={() => {
    void chats.loadTools();
    void chats.loadComputers();
  }}
>
  {#each chats.servers as server (server.name)}
    <label class="server">
      <input
        type="checkbox"
        checked={isOn(server.name)}
        onchange={change(server.name)}
      />
      {server.name}
      {#if !server.online}
        <span class="offline">not reachable</span>
      {/if}
    </label>
    {#each server.tools as tool (tool.name)}
      <label class="tool" title={tool.description}>
        <input
          type="checkbox"
          checked={isOn(server.name) && isOn(tool.name)}
          disabled={!isOn(server.name)}
          onchange={change(tool.name)}
        />
        {tool.title}
      </label>
    {/each}
  {/each}
  {#if chats.computers.enabled}
    {#each away as { id, name } (id)}
      <p class="away">
        {name}
        <span class="offline">not connected</span>
      </p>
    {/each}
    <div class="computers">
      <button type="button" onclick={() => (connecting = true)}>
        {chats.computers.computers.length > 0
          ? "Your computers"
          : "Connect a computer"}
      </button>
      <p id="about-yolo">
        In YOLO mode, the tools on your computers run without asking, in all
        conversations. Such a tool can change or delete everything that you can.
      </p>
      <label>
        <input
          type="checkbox"
          checked={chats.computers.yolo}
          aria-describedby="about-yolo"
          onchange={(event) => void chats.setYolo(event.currentTarget.checked)}
        />
        YOLO mode
      </label>
    </div>
  {/if}
</Menu>
{#if connecting}
  <Computers {chats} onclose={() => (connecting = false)} />
{/if}

<style>
  label {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.25rem;
    color: var(--ink);
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  .server {
    font-weight: 600;
  }

  .tool {
    padding-left: 1.75rem;
  }

  .away {
    display: flex;
    gap: 0.5rem;
    margin: 0;
    padding: 0.25rem 0.25rem 0.25rem 1.75rem;
    font-size: 13px;
    font-weight: 600;
  }

  .computers {
    margin-top: 0.5rem;
    padding-top: 0.5rem;
    border-top: 1px solid var(--grid);
  }

  .computers button {
    width: 100%;
    margin-bottom: 0.25rem;
    padding: 0.35rem;
    font-size: 13px;
  }

  #about-yolo {
    margin: 0.25rem;
    color: var(--ink-2);
    font-size: 13px;
  }

  .offline {
    color: var(--ink-2);
    font-weight: 400;
  }

  input {
    flex: none;
    margin: 0;
    accent-color: var(--primary);
  }
</style>
