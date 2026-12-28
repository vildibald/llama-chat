<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { Board } from "./announcements.svelte";
  import { copyCode } from "./copy";
  import { render } from "./markdown";

  let { board }: { board: Board } = $props();

  $effect(() => board.watch());
</script>

<!-- Always there, so that screen readers notice what is new in it. -->
<section
  aria-label="Announcements"
  aria-live="polite"
  class={{ filled: board.items.length > 0 }}
>
  {#each board.items as item (item.id)}
    <div class={["item", item.kind]}>
      <span
        class="kind"
        role="img"
        aria-label={item.kind === "warning" ? "Warning" : "Information"}
      >
        <Icon name={item.kind} />
      </span>
      <!-- eslint-disable-next-line svelte/no-at-html-tags: markdown.ts makes it safe -->
      <div class="markdown" {@attach copyCode}>{@html render(item.text)}</div>
      <button
        class="icon"
        aria-label="Close this announcement"
        title="Close"
        onclick={() => board.close(item)}
      >
        <Icon name="close" />
      </button>
    </div>
  {/each}
</section>

<style>
  section {
    flex: none;
    max-height: 35dvh;
    overflow-y: auto;
  }

  .filled {
    display: grid;
    gap: 0.5rem;
    padding: 0.5rem;
    border-bottom: 1px solid var(--border);
  }

  .item {
    --kind: var(--info);
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 0.75rem;
    align-items: start;
    padding: 0.5rem 0.5rem 0.5rem 0.75rem;
    border: 1px solid var(--border);
    border-left: 3px solid var(--kind);
    border-radius: 6px;
    background: var(--surface);
  }

  .warning {
    --kind: var(--warning);
  }

  .kind {
    padding-top: 0.15rem;
    color: var(--kind);
  }

  .markdown {
    padding-top: 0.1rem;
  }

  .icon {
    padding: 0.15rem;
  }
</style>
