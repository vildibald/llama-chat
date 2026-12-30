<script lang="ts">
  import Icon from "../Icon.svelte";
  import type { Studio } from "./studio.svelte";

  let { studio }: { studio: Studio } = $props();
  let isOpen = $state(false);
  let root = $state<HTMLElement>();

  /** The newest first. */
  const versions = $derived(studio.versions.toReversed());
  const time = new Intl.DateTimeFormat(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });

  const name = (index: number): string =>
    index === versions.length - 1
      ? "Original"
      : `Version ${versions.length - index}`;

  function closeOutside(event: Event): void {
    if (event.target instanceof Node && !root?.contains(event.target)) {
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

<div bind:this={root} class="root" onkeydown={press} role="presentation">
  <button
    class="icon"
    aria-label="Versions"
    data-hint="Shows all saved versions, and opens an older one."
    aria-expanded={isOpen}
    disabled={versions.length === 0}
    onclick={() => (isOpen = !isOpen)}
  >
    <Icon name="versions" />
  </button>
  {#if isOpen}
    <ul aria-label="Versions">
      {#each versions as version, index (version.id)}
        <li class={{ current: version.id === studio.version }}>
          <button
            class="open"
            data-hint="Opens this version. The others stay."
            aria-current={version.id === studio.version ? "true" : undefined}
            onclick={() => {
              isOpen = false;
              void studio.openVersion(version.id);
            }}
          >
            {name(index)}
            <small>{time.format(version.created_at)}</small>
          </button>
          {#if index < versions.length - 1}
            <button
              class="icon"
              aria-label="Delete {name(index)}"
              data-hint="Deletes this version for good."
              onclick={() => studio.deleteVersion(version.id)}
            >
              <Icon name="delete" />
            </button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .root {
    position: relative;
  }

  ul {
    position: absolute;
    top: calc(100% + 0.5rem);
    right: 0;
    z-index: 1;
    width: 15rem;
    max-height: 60dvh;
    margin: 0;
    padding: 0.35rem;
    overflow-y: auto;
    border: 1px solid var(--axis);
    border-radius: 10px;
    background: var(--surface);
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    border-radius: 6px;
  }

  .current {
    background: var(--track);
  }

  .open {
    display: grid;
    flex: 1;
    padding: 0.35rem 0.6rem;
    border-color: transparent;
    background: none;
    text-align: start;
  }

  small {
    color: var(--ink-2);
  }
</style>
