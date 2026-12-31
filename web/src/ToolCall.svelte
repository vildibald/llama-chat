<script lang="ts">
  import Files from "./Files.svelte";
  import Spinner from "./Spinner.svelte";
  import { toolWork, type PictureActions, type ToolPart } from "./items";

  interface Props {
    part: ToolPart;
    actions: PictureActions;
  }

  let { part, actions }: Props = $props();

  const state = $derived(
    part.output === null ? "running…" : part.failed ? "failed" : "done",
  );
  const work = $derived(toolWork(part));
  const input = $derived(pretty(part.arguments));
  const output = $derived(pretty(part.output ?? ""));

  /** The name of the skill that the call loads. */
  const skill = $derived(
    part.name === "skills__load" ? loaded(part.arguments) : null,
  );

  /** The server gives its tools names such as `docs__create`. */
  const name = $derived(
    skill === null ? part.name.replace("__", " › ") : `Skill: ${skill}`,
  );

  function loaded(text: string): string | null {
    try {
      const { name } = JSON.parse(text) as { name?: unknown };
      return typeof name === "string" ? name : null;
    } catch {
      return null;
    }
  }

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
{#if work}
  <p role="status"><Spinner /> {work}</p>
{/if}
<Files files={part.files} videos={part.videos} {actions} />
{#if part.model}
  <p class="model">Made with {part.model}</p>
{/if}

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

  p {
    margin: 0;
    color: var(--ink-2);
  }

  .model {
    font-size: 13px;
    overflow-wrap: anywhere;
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
