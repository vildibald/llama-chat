<script lang="ts">
  import Icon from "./Icon.svelte";
  import Picture from "./Picture.svelte";
  import Preview from "./Preview.svelte";
  import Video from "./Video.svelte";
  import { fileUrl } from "./api";
  import type { FileInfo } from "./events";
  import type { PictureActions } from "./items";
  import { formatOf, type Format } from "./previews";

  interface Props {
    files: FileInfo[];
    /** The ids of videos. */
    videos: string[];
    actions: PictureActions;
  }

  let { files, videos, actions }: Props = $props();

  /** All others are only for downloads, see files.rs. */
  const shown = ["image/png", "image/jpeg", "image/webp", "image/gif"];
  const pictures = $derived(files.filter((file) => shown.includes(file.mime)));
  const others = $derived(
    files
      .filter((file) => !shown.includes(file.mime))
      .map((file) => ({ file, format: formatOf(file) })),
  );

  let previewed = $state<{ file: FileInfo; format: Format } | null>(null);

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

{#if pictures.length > 0}
  <div class={{ pictures: true, several: pictures.length > 1 }}>
    {#each pictures as file (file.id)}
      <!-- Models do not take GIFs. -->
      <Picture
        {file}
        actions={file.mime === "image/gif" ? undefined : actions}
      />
    {/each}
  </div>
{/if}
{#each videos as id (id)}
  <Video {id} />
{/each}
{#each others as { file, format } (file.id)}
  <div class="document">
    <a class="file" href={fileUrl(file.id)} download={file.name}>
      <Icon name="download" />
      <span class="title">{file.name}</span>
      <span class="size">{size(file.size)}</span>
    </a>
    {#if format}
      <button
        aria-label="Preview {file.name}"
        onclick={() => (previewed = { file, format })}
      >
        Preview
      </button>
    {/if}
  </div>
{/each}
{#if previewed}
  <Preview {...previewed} onclose={() => (previewed = null)} />
{/if}

<style>
  .pictures {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.75rem;
  }

  .several {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    align-items: end;
  }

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
</style>
