<script lang="ts">
  import type { ToolPart } from "./items";

  let { part }: { part: ToolPart } = $props();

  const state = $derived(
    part.output === null ? "running…" : part.failed ? "failed" : "done",
  );
  const input = $derived(pretty(part.arguments));
  const output = $derived(pretty(part.output ?? ""));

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
    <span class="name">{part.name}</span>
    <span class={{ failed: part.failed }}>{state}</span>
  </summary>
  <h3>Arguments</h3>
  <pre>{input}</pre>
  {#if part.output !== null}
    <h3>Result</h3>
    <pre>{output}</pre>
  {/if}
</details>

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
