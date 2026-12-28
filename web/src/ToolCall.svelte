<script lang="ts">
  import Icon from "./Icon.svelte";
  import { fileUrl } from "./api";
  import type { ToolPart } from "./items";

  let { part }: { part: ToolPart } = $props();

  const state = $derived(
    part.output === null ? "running…" : part.failed ? "failed" : "done",
  );
  const input = $derived(pretty(part.arguments));
  const output = $derived(pretty(part.output ?? ""));

  /** The server gives its tools names such as `docs__create`. */
  const name = $derived(part.name.replace("__", " › "));
  /** All others are only for downloads, see files.rs. */
  const pictures = ["image/png", "image/jpeg", "image/webp", "image/gif"];

  function size(bytes: number): string {
    const units = ["byte", "kilobyte", "megabyte"];
    const step = bytes < 1000 ? 0 : bytes < 1e6 ? 1 : 2;
    const format = new Intl.NumberFormat("en", {
      style: "unit",
      unit: units[step] ?? "byte",
      maximumFractionDigits: step === 2 ? 1 : 0,
    });
    return format.format(bytes / 1000 ** step);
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
{#each part.files as file (file.id)}
  {#if pictures.includes(file.mime)}
    <a class="picture" href={fileUrl(file.id)} target="_blank">
      <img src={fileUrl(file.id)} alt={file.name} />
    </a>
  {:else}
    <a class="file" href={fileUrl(file.id)} download={file.name}>
      <Icon name="download" />
      <span class="title">{file.name}</span>
      <span class="size">{size(file.size)}</span>
    </a>
  {/if}
{/each}

<style>
  .picture {
    width: fit-content;
    max-width: 100%;
  }

  img {
    display: block;
    max-width: 100%;
    max-height: 30rem;
    border-radius: 6px;
  }

  .file {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    width: fit-content;
    max-width: 100%;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--axis);
    border-radius: 6px;
    background: var(--surface);
    text-decoration: none;
  }

  .file:hover {
    border-color: var(--ink-2);
  }

  .title {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .size {
    flex: none;
    color: var(--ink-2);
    font-size: 13px;
  }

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
