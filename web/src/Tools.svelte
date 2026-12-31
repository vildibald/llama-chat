<script lang="ts">
  import Menu from "./Menu.svelte";
  import type { Chats } from "./chats.svelte";

  let { chats }: { chats: Chats } = $props();
  const chat = $derived(chats.open);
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
  onopen={() => void chats.loadTools()}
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
</Menu>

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
