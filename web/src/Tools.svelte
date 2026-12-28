<script lang="ts">
  import Icon from "./Icon.svelte";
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

  let isOpen = $state(false);
  let root = $state<HTMLElement>();

  function toggle(): void {
    isOpen = !isOpen;
    if (isOpen) {
      void chats.loadTools();
    }
  }

  function closeOutside(event: Event): void {
    if (
      isOpen &&
      event.target instanceof Node &&
      !root?.contains(event.target)
    ) {
      isOpen = false;
    }
  }

  function press(event: KeyboardEvent): void {
    if (isOpen && event.key === "Escape") {
      isOpen = false;
      root?.querySelector("button")?.focus();
    }
  }

  const change =
    (name: string) =>
    (event: Event & { currentTarget: HTMLInputElement }): void =>
      void chat.switchTool(name, event.currentTarget.checked);
</script>

<svelte:window onpointerdown={closeOutside} onfocusin={closeOutside} />

<div class="tools" bind:this={root} onkeydown={press} role="presentation">
  <button
    type="button"
    class="icon open"
    aria-label="Tools, {count} on"
    title="Tools"
    aria-expanded={isOpen}
    onclick={toggle}
  >
    <Icon name="tools" />
    {count}
  </button>
  {#if isOpen}
    <div class="list" role="group" aria-label="Tools">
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
    </div>
  {/if}
</div>

<style>
  .open {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    font-size: 13px;
  }

  .list {
    position: absolute;
    bottom: calc(100% + 0.5rem);
    left: 0;
    z-index: 1;
    width: min(20rem, 100%);
    max-height: min(24rem, 50dvh);
    padding: 0.5rem;
    overflow-y: auto;
    border: 1px solid var(--axis);
    border-radius: 10px;
    background: var(--surface);
  }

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
