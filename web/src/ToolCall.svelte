<script lang="ts">
  import Files from "./Files.svelte";
  import type { FileInfo } from "./events";
  import type { ToolPart } from "./items";

  interface Props {
    part: ToolPart;
    onuse: (file: FileInfo) => void;
  }

  let { part, onuse }: Props = $props();

  const state = $derived(
    part.output === null ? "running…" : part.failed ? "failed" : "done",
  );
  const input = $derived(pretty(part.arguments));
  const output = $derived(pretty(part.output ?? ""));

  /** The server gives its tools names such as `docs__create`. */
  const name = $derived(part.name.replace("__", " › "));

  function pretty(text: string): string {
    try {
      return JSON.stringify(JSON.parse(text), null, 2);
    } catch {
      return text;
    }
  }
</script>

<details>
  <summary>
    <span class="name">{name}</span>
    <span class={{ failed: part.failed }}>{state}</span>
  </summary>
  <h3>Arguments</h3>
  <pre>{input}</pre>
  {#if part.output !== null}
    <h3>Result</h3>
    <pre>{output}</pre>
  {/if}
</details>
<Files files={part.files} videos={part.videos} {onuse} />

<style>
  details {
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
  }

  summary {
    color: var(--ink-2);
    font-size: 13px;
    cursor: pointer;
  }

  .name {
    margin-right: 0.5rem;
    color: var(--ink);
    font-family: ui-monospace, monospace;
  }

  .failed {
    color: var(--critical);
  }

  h3 {
    margin: 0.75rem 0 0.25rem;
    color: var(--ink-2);
    font-size: 13px;
    font-weight: 600;
  }

  pre {
    max-height: 20rem;
    margin: 0;
    overflow: auto;
    font-size: 13px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
