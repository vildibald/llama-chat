<script lang="ts">
  import Document from "./Document.svelte";
  import Picture from "./Picture.svelte";
  import Video from "./Video.svelte";
  import type { FileInfo } from "./events";
  import type { PictureActions } from "./items";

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
  const others = $derived(files.filter((file) => !shown.includes(file.mime)));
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
{#each others as file (file.id)}
  <Document {file} />
{/each}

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
</style>
