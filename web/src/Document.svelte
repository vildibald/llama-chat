<script lang="ts">
  import Icon from "./Icon.svelte";
  import Preview from "./Preview.svelte";
  import { fileUrl } from "./api";
  import type { Attached } from "./items";
  import { formatOf } from "./previews";

  /** Without an id, the server does not have it yet. */
  let { file }: { file: Attached } = $props();
  const format = $derived(formatOf(file));
  let isPreviewed = $state(false);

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
</script>

{#snippet about(icon: "download" | "file")}
  <Icon name={icon} />
  <span class="title">{file.name}</span>
  <span class="size">{size(file.size)}</span>
{/snippet}

<div class="document">
  {#if file.id === undefined}
    <span class="file">{@render about("file")}</span>
  {:else}
    <a class="file" href={fileUrl(file.id)} download={file.name}>
      {@render about("download")}
    </a>
    {#if format}
      <button
        aria-label="Preview {file.name}"
        onclick={() => (isPreviewed = true)}
      >
        Preview
      </button>
    {/if}
  {/if}
</div>
{#if isPreviewed && format && file.id !== undefined}
  <Preview
    file={{ ...file, id: file.id }}
    {format}
    onclose={() => (isPreviewed = false)}
  />
{/if}

<style>
  .document {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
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

  a:hover {
    border-color: var(--ink-2);
  }

  /* Long names would make the icon smaller. */
  .file :global(svg) {
    flex: none;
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
</style>
