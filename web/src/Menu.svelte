<script lang="ts">
  import type { Snippet } from "svelte";

  import Icon, { type IconName } from "./Icon.svelte";

  interface Props {
    /** The name of the menu. */
    name: string;
    /** Without one, the button looks like a select box. */
    icon?: IconName;
    /** What the button shows: how many entries are on, or what is chosen. */
    text: string;
    /** The same for screen readers. */
    label: string;
    disabled?: boolean;
    onopen?: () => void;
    children: Snippet;
  }

  let {
    name,
    icon,
    text,
    label,
    disabled = false,
    onopen,
    children,
  }: Props = $props();

  let isOpen = $state(false);
  let root = $state<HTMLElement>();

  function toggle(): void {
    isOpen = !isOpen;
    if (isOpen) {
      onopen?.();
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

<div
  bind:this={root}
  class={{ long: !icon }}
  onkeydown={press}
  role="presentation"
>
  <button
    type="button"
    class="icon open"
    aria-label="{name}, {label}"
    title={name}
    aria-expanded={isOpen}
    {disabled}
    onclick={toggle}
  >
    {#if icon}<Icon name={icon} />{/if}
    <span>{text}</span>
    {#if !icon}<Icon name="expand" />{/if}
  </button>
  {#if isOpen}
    <div class="list" role="group" aria-label={name}>
      {@render children()}
    </div>
  {/if}
</div>

<style>
  /* Its text can be long, and gets what the other buttons leave. */
  .long {
    min-width: 0;
  }

  .open span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .open {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    max-width: 100%;
    font-size: 13px;
  }

  .open :global(svg) {
    flex: none;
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
