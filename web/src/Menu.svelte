<script lang="ts">
  import type { Snippet } from "svelte";

  import Icon, { type IconName } from "./Icon.svelte";

  interface Props {
    /** The name of the menu. */
    name: string;
    icon: IconName;
    /** How many entries are on. */
    count: number;
    onopen: () => void;
    children: Snippet;
  }

  let { name, icon, count, onopen, children }: Props = $props();

  let isOpen = $state(false);
  let root = $state<HTMLElement>();

  function toggle(): void {
    isOpen = !isOpen;
    if (isOpen) {
      onopen();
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
</script>

<svelte:window onpointerdown={closeOutside} onfocusin={closeOutside} />

<div bind:this={root} onkeydown={press} role="presentation">
  <button
    type="button"
    class="icon open"
    aria-label="{name}, {count} on"
    title={name}
    aria-expanded={isOpen}
    onclick={toggle}
  >
    <Icon name={icon} />
    {count}
  </button>
  {#if isOpen}
    <div class="list" role="group" aria-label={name}>
      {@render children()}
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

  @media (max-width: 48rem) {
    .list {
      width: 100%;
    }
  }
</style>
