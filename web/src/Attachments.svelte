<script lang="ts">
  import Icon from "./Icon.svelte";
  import { getFile } from "./api";
  import type { Chat } from "./chats.svelte";
  import type { Studio } from "./editor/studio.svelte";
  import type { Attachment } from "./pictures";

  interface Props {
    chat: Chat;
    studio: Studio;
  }

  let { chat, studio }: Props = $props();

  /** The edited picture replaces the attachment. */
  function edit({ url, name, file, stored }: Attachment): void {
    const load = async (): Promise<Blob> => file ?? getFile(stored?.id ?? "");
    void studio.edit(load, name, { chat, attachment: url });
  }
</script>

<ul aria-label="Attached files">
  {#each chat.attachments as attachment, index (attachment.url)}
    <li>
      {#if attachment.isDocument}
        <div class="document">
          <Icon name="file" />
          <span>{attachment.name}</span>
        </div>
      {:else}
        <img src={attachment.url} alt={attachment.name} />
        <button
          type="button"
          class="icon edit"
          aria-label="Edit {attachment.name}"
          title="Edit"
          onclick={() => edit(attachment)}
        >
          <Icon name="edit" />
        </button>
      {/if}
      <button
        type="button"
        class="icon"
        aria-label="Remove {attachment.name}"
        title="Remove"
        onclick={() => chat.detach(index)}
      >
        <Icon name="close" />
      </button>
    </li>
  {/each}
</ul>

<style>
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    margin: 0;
    padding: 0.25rem 0.5rem;
    list-style: none;
  }

  li {
    position: relative;
  }

  img {
    display: block;
    width: 4.5rem;
    height: 4.5rem;
    border: 1px solid var(--grid);
    border-radius: 6px;
    object-fit: cover;
  }

  .document {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 0.25rem;
    width: 9rem;
    min-height: 4.5rem;
    padding: 0.4rem;
    border: 1px solid var(--grid);
    border-radius: 6px;
    color: var(--ink-2);
  }

  span {
    color: var(--ink);
    font-size: 12px;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }

  button {
    position: absolute;
    top: 0.2rem;
    right: 0.2rem;
    padding: 0.1rem;
    border-radius: 50%;
    background: var(--surface);
    color: var(--ink);
  }

  .edit {
    right: auto;
    left: 0.2rem;
  }
</style>
