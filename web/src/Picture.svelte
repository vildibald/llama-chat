<script lang="ts">
  import Icon from "./Icon.svelte";
  import { fileUrl } from "./api";
  import type { FileInfo } from "./events";
  import type { PictureActions } from "./items";

  interface Props {
    file: FileInfo;
    actions?: PictureActions | undefined;
  }

  let { file, actions }: Props = $props();
  const url = $derived(fileUrl(file.id));
</script>

<figure>
  <a href={url} target="_blank"><img src={url} alt={file.name} /></a>
  <figcaption>
    {#if actions}
      <button onclick={() => actions.use(file)}>Use</button>
      <button onclick={() => actions.edit(file)}>Edit</button>
    {/if}
    <a class="button" href={url} download={file.name} aria-label="Download">
      <Icon name="download" />
    </a>
  </figcaption>
</figure>

<style>
  figure {
    width: fit-content;
    max-width: 100%;
    margin: 0;
  }

  img {
    display: block;
    max-width: 100%;
    max-height: 30rem;
    border-radius: 6px;
  }

  figcaption {
    display: flex;
    gap: 0.25rem;
    margin-top: 0.25rem;
  }

  button,
  .button {
    padding: 0.15rem 0.5rem;
    border-color: transparent;
    background: none;
    color: var(--ink-2);
    font-size: 13px;
  }

  button:hover,
  .button:hover {
    border-color: var(--axis);
    color: var(--ink);
  }
</style>
